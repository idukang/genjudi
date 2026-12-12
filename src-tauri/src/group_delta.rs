//! 群聊增量投递、静默协议、接力断路器与跨 AI 交接包的纯逻辑。
//!
//! 本模块是净室实现（clean-room）：只从公开的产品描述里吸收设计意图——
//! 群聊里被唤醒的成员只看到「上次唤醒之后的新消息」、成员可用静默指令跳过发言、
//! 自动接力有跳数上限、换 AI 时把上下文整理成纯规则的交接包——具体算法、命名与
//! 实现均为本项目自行设计，没有复制任何上游源码。设计灵感来源见 README「致谢」。
//!
//! 该模块不依赖 Tauri 运行时与网络，只做字符串与预算计算，便于单元测试。

/// 群聊增量上下文（`[上次唤醒后的新消息]`）的 UTF-8 字节预算：16 KiB。
pub const DELTA_CONTEXT_BYTE_BUDGET: usize = 16 * 1024;
/// 跨 AI 交接包（`<handoff_context>`）的 UTF-8 字节预算：16 KiB。
pub const HANDOFF_PACKET_BYTE_BUDGET: usize = 16 * 1024;
/// 静默指令：被唤醒的成员只回这一句时，不产生空气泡、也不触发下一跳。
pub const NO_REPLY_TOKEN: &str = "[[NO_REPLY]]";
/// 自动接力的默认跳数上限（每个群聊可各自调整）。
///
/// v0.6.7 从 8 收回 3：8 跳 × 每跳最多 2 个目标 = 最坏 255 次模型调用，
/// 手机上表现为十几分钟一直「思考中」。真正的防线是下面的全局轮次预算。
pub const DEFAULT_MAX_AGENT_HOPS: u32 = 3;
/// 单次用户发言触发的**全局**成员调用预算（所有分叉共用，不是每条链单独算）。
pub const DEFAULT_GROUP_TURN_BUDGET: u32 = 12;
/// 自动接力跳数上限的硬上限，防止误设导致长时间自动循环。
pub const MAX_AGENT_HOPS_CAP: u32 = 24;
/// 单个回合在增量包里的正文上限（字节），超出按字符边界截断。
pub const DELTA_ITEM_BYTE_LIMIT: usize = 4 * 1024;
/// 省略条目索引里每条摘要的字节数。
pub const OMITTED_SNIPPET_BYTES: usize = 60;
/// 交接包里单个回合的正文上限（字节）。
pub const HANDOFF_TURN_BYTE_LIMIT: usize = 3 * 1024;
/// 交接包最近完整回合的默认保留条数下限（预算允许时尽量多留）。
pub const HANDOFF_RECENT_TURNS_MIN: usize = 4;

/// 把用户填的跳数收进安全区间。
pub fn clamp_max_agent_hops(raw: u32) -> u32 {
  raw.clamp(1, MAX_AGENT_HOPS_CAP)
}

/// 按 UTF-8 字符边界截断到 `max_bytes` 以内；返回 (切片, 是否截断)。
pub fn truncate_utf8(text: &str, max_bytes: usize) -> (&str, bool) {
  if text.len() <= max_bytes {
    return (text, false);
  }
  let mut end = max_bytes;
  while end > 0 && !text.is_char_boundary(end) {
    end -= 1;
  }
  (&text[..end], true)
}

/// 去掉零宽字符与大部分控制符，避免上游模型输出污染上下文。
fn strip_invisible(text: &str) -> String {
  text
    .chars()
    .filter(|c| {
      !matches!(
        c,
        '\u{200b}' | '\u{200c}' | '\u{200d}' | '\u{feff}' | '\u{2060}' | '\u{0000}'
      )
    })
    .collect()
}

/// 增量投递里的发言者类别。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeltaAuthor {
  User,
  Assistant,
}

/// 一条待投递的群聊消息（已由调用方筛掉自己发的、空的与未定型的）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeltaItem {
  /// 群聊内单调递增的序号，用于给模型和自己定位消息。
  pub seq: u64,
  pub speaker: String,
  pub author: DeltaAuthor,
  pub text: String,
}

impl DeltaItem {
  pub fn user(seq: u64, speaker: impl Into<String>, text: impl Into<String>) -> Self {
    Self {
      seq,
      speaker: speaker.into(),
      author: DeltaAuthor::User,
      text: text.into(),
    }
  }

  pub fn assistant(seq: u64, speaker: impl Into<String>, text: impl Into<String>) -> Self {
    Self {
      seq,
      speaker: speaker.into(),
      author: DeltaAuthor::Assistant,
      text: text.into(),
    }
  }
}

/// 打包结果：正文、已投递到的最大序号、折叠统计。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct DeltaPack {
  pub text: String,
  pub delivered_through: Option<u64>,
  pub included: usize,
  pub omitted: usize,
  pub truncated: bool,
}

impl DeltaPack {
  pub fn is_empty(&self) -> bool {
    self.text.trim().is_empty()
  }
}

/// 单条增量消息的渲染行（不含正文截断标记）。
fn render_delta_line(item: &DeltaItem, body: &str) -> String {
  let speaker = item.speaker.trim();
  match item.author {
    DeltaAuthor::User => {
      if speaker.is_empty() || speaker == "我" {
        format!("- #{} 我问：{}", item.seq, body)
      } else {
        format!("- #{} {speaker}问：{}", item.seq, body)
      }
    }
    DeltaAuthor::Assistant => {
      if speaker.is_empty() {
        format!("- #{} 某成员：{}", item.seq, body)
      } else {
        format!("- #{} {speaker}：{}", item.seq, body)
      }
    }
  }
}

/// 把未读消息打包成一段受字节预算约束的增量上下文。
///
/// 规则：从最新往回装满预算；装不下的较早消息折叠成一行摘要索引（再放不下就只报条数），
/// 并明确告诉模型「更早的内容已折叠」，避免它以为自己看到了全部历史。
pub fn pack_delta(items: &[DeltaItem], budget_bytes: usize) -> DeltaPack {
  let budget = budget_bytes.max(256);
  if items.is_empty() {
    return DeltaPack::default();
  }

  // 先按单项上限截断正文，避免一条超长输出把整包吃掉。
  let bodies: Vec<(String, bool)> = items
    .iter()
    .map(|it| {
      let cleaned = strip_invisible(it.text.trim());
      let (cut, truncated) = truncate_utf8(&cleaned, DELTA_ITEM_BYTE_LIMIT);
      (cut.to_string(), truncated)
    })
    .collect();

  let render_full = |idx: usize| -> String {
    let (body, truncated) = &bodies[idx];
    let mut line = render_delta_line(&items[idx], body);
    if *truncated {
      line.push_str(" …（本条过长，已截断）");
    }
    line
  };

  // 1) 先给表头留一点固定额度，从最新往回挑正文。
  let header_reserve = 96.min(budget / 4);
  let body_budget = budget - header_reserve;
  let mut picked_idx: Vec<usize> = Vec::new();
  let mut used = 0usize;
  let mut truncated = false;
  for idx in (0..items.len()).rev() {
    let cost = render_full(idx).len() + 1;
    if !picked_idx.is_empty() && used + cost > body_budget {
      break;
    }
    used += cost;
    truncated |= bodies[idx].1;
    picked_idx.push(idx);
  }
  picked_idx.reverse();

  // 2) 更早的消息折叠成一行摘要（放不下就只报条数）。
  let mut index_lines: Vec<String> = Vec::new();
  let omitted_total = items.len().saturating_sub(picked_idx.len());
  if omitted_total > 0 {
    let index_budget = body_budget.saturating_sub(used);
    let first_included = picked_idx.first().copied().unwrap_or(items.len());
    let mut index_used = 0usize;
    for item in items.iter().take(first_included) {
      let snippet_raw = strip_invisible(item.text.trim());
      let (snippet, _) = truncate_utf8(&snippet_raw, OMITTED_SNIPPET_BYTES);
      let speaker = if item.speaker.trim().is_empty() {
        "某成员".to_string()
      } else {
        item.speaker.trim().to_string()
      };
      let line = format!("- #{} {speaker}：{snippet}…", item.seq);
      if index_used + line.len() + 1 > index_budget {
        break;
      }
      index_used += line.len() + 1;
      index_lines.push(line);
    }
  }

  // 3) 拼装并确保不超预算：先丢最旧的索引行，再丢最旧的正文行，最后硬截断。
  let mut included_idx: Vec<usize> = picked_idx.clone();
  let mut body_lines: Vec<String> = picked_idx.iter().map(|idx| render_full(*idx)).collect();
  let build = |body: &[String], index: &[String]| -> String {
    let omitted = items.len().saturating_sub(body.len());
    let mut out = String::new();
    if omitted > 0 {
      out.push_str(&format!(
        "（上次唤醒后共 {} 条新消息；较早的 {omitted} 条已折叠，完整原文不在本次上下文里）\n",
        items.len()
      ));
      if !index.is_empty() {
        out.push_str("折叠索引：\n");
        for line in index {
          out.push_str(line);
          out.push('\n');
        }
      }
      if index.len() < omitted {
        out.push_str(&format!("- 另有 {} 条更早消息未展开\n", omitted - index.len()));
      }
    } else {
      out.push_str(&format!("（上次唤醒后共 {} 条新消息）\n", items.len()));
    }
    for line in body {
      out.push_str(line);
      out.push('\n');
    }
    out
  };

  loop {
    let mut text = build(&body_lines, &index_lines);
    let fits = text.len() <= budget;
    let last_resort = body_lines.len() <= 1 && index_lines.is_empty();
    if fits || last_resort {
      if !fits {
        let marker = " …（已截断）";
        let (cut, _) = truncate_utf8(&text, budget.saturating_sub(marker.len()));
        text = format!("{cut}{marker}");
        if text.len() > budget {
          let (hard, _) = truncate_utf8(&text, budget);
          text = hard.to_string();
        }
        truncated = true;
      }
      return DeltaPack {
        delivered_through: included_idx.last().map(|idx| items[*idx].seq),
        text,
        included: included_idx.len(),
        omitted: items.len().saturating_sub(included_idx.len()),
        truncated,
      };
    }
    if !index_lines.is_empty() {
      index_lines.pop();
      continue;
    }
    body_lines.remove(0);
    included_idx.remove(0);
  }
}


/// 判断一段回复是否「只有静默指令」：允许外面包代码围栏、反引号、引号或句末标点。
pub fn is_no_reply_directive(text: &str) -> bool {
  let cleaned = normalize_directive_text(text);
  !cleaned.is_empty() && cleaned.eq_ignore_ascii_case(NO_REPLY_TOKEN)
}

/// 去掉包裹与句末标点后的正文，用于比较是否为纯静默指令。
fn normalize_directive_text(text: &str) -> String {
  let mut s = strip_invisible(text).trim().to_string();
  loop {
    let before = s.clone();
    s = s.trim().to_string();
    for fence in ["```", "`", "\"", "'", "“", "”", "「", "」"] {
      if s.len() >= fence.len() * 2 && s.starts_with(fence) && s.ends_with(fence) {
        s = s[fence.len()..s.len() - fence.len()].trim().to_string();
      }
    }
    // 代码围栏里常见的语言标记行：```text\n[[NO_REPLY]]\n```
    if let Some(rest) = s.strip_prefix("text\n") {
      s = rest.trim().to_string();
    }
    s = s
      .trim_end_matches(['.', '。', ',', '，', '!', '！', ';', '；'])
      .trim()
      .to_string();
    if s == before {
      break;
    }
  }
  s
}

/// 把正文里的静默指令剔除；只剩指令时返回空串。
pub fn strip_no_reply_directive(text: &str) -> String {
  if is_no_reply_directive(text) {
    return String::new();
  }
  let mut out = String::with_capacity(text.len());
  let mut idx = 0usize;
  let token_len = NO_REPLY_TOKEN.len();
  while idx < text.len() {
    let rest = &text[idx..];
    if rest.len() >= token_len
      && rest.is_char_boundary(token_len)
      && rest[..token_len].eq_ignore_ascii_case(NO_REPLY_TOKEN)
    {
      idx += token_len;
      continue;
    }
    let ch = rest.chars().next().unwrap_or_default();
    out.push(ch);
    idx += ch.len_utf8();
  }
  let cleaned: Vec<&str> = out
    .lines()
    .map(str::trim)
    .filter(|line| !line.is_empty())
    .collect();
  cleaned.join("\n").trim().to_string()
}

/// 自动接力的推进结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RelayDecision {
  /// 还能继续自动接力。
  Relay,
  /// 已达上限：暂停自动接力，并由系统在群里留下说明。
  Pause { notice: String },
}

/// 从全局预算里扣一次成员调用；返回 `false` 表示预算已用尽。
pub fn consume_turn_budget(budget: &std::sync::atomic::AtomicU32) -> bool {
  budget
    .fetch_update(
      std::sync::atomic::Ordering::SeqCst,
      std::sync::atomic::Ordering::SeqCst,
      |v| v.checked_sub(1),
    )
    .is_ok()
}

/// 接力断路器：`hop_depth` 是当前这一跳的深度（用户发言后第一跳为 0）。
pub fn relay_decision(hop_depth: u32, max_agent_hops: u32) -> RelayDecision {
  relay_decision_with_budget(hop_depth, max_agent_hops, DEFAULT_GROUP_TURN_BUDGET)
}

/// 接力断路器（带全局预算）：跳数到顶 **或** 本轮成员调用预算用尽都要停。
pub fn relay_decision_with_budget(
  hop_depth: u32,
  max_agent_hops: u32,
  budget_left: u32,
) -> RelayDecision {
  if budget_left == 0 {
    return RelayDecision::Pause {
      notice: format!(
        "本轮自动接力的成员调用预算已用完（共 {} 次），已暂停自动接力，等你决定下一步。\n可以：直接发消息继续，或在正文 @ 指定成员再发一次。",
        DEFAULT_GROUP_TURN_BUDGET
      ),
    };
  }
  let cap = clamp_max_agent_hops(max_agent_hops);
  if hop_depth < cap {
    return RelayDecision::Relay;
  }
  RelayDecision::Pause {
    notice: format!(
      "自动接力已达上限（{cap} 跳），已暂停自动接力，等你决定下一步。\n可以：直接发消息继续，或在正文 @ 指定成员再发一次；需要更长自动接力时点「接力上限」调整。"
    ),
  }
}

/// 交接包里的一个完整回合。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HandoffTurn {
  pub seq: u64,
  pub speaker: String,
  pub is_user: bool,
  pub text: String,
}

/// 交接包结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HandoffPacket {
  pub text: String,
  pub included_turns: usize,
  pub omitted_turns: usize,
  pub bytes: usize,
  pub truncated: bool,
}

/// 交接包必须剔除的厂商私有字段名（工具调用 id、推理签名等）。
const VENDOR_KEYS: &[&str] = &[
  "tool_call_id",
  "tool_calls",
  "tool_call",
  "tool_use_id",
  "function_call",
  "reasoning_content",
  "reasoning",
  "signature",
  "signature_delta",
  "encrypted_content",
  "thinking",
  "call_id",
  "response_id",
  "previous_response_id",
];

fn is_vendor_key(key: &str) -> bool {
  let k = key.trim().trim_matches('"').to_ascii_lowercase();
  VENDOR_KEYS.iter().any(|v| *v == k)
}

/// 跳过一段 JSON 值（字符串 / 对象 / 数组 / 标量），返回新的字节位置。
fn skip_json_value(bytes: &[u8], mut idx: usize) -> usize {
  let len = bytes.len();
  while idx < len && (bytes[idx] as char).is_ascii_whitespace() {
    idx += 1;
  }
  if idx >= len {
    return idx;
  }
  match bytes[idx] {
    b'"' => {
      idx += 1;
      while idx < len {
        match bytes[idx] {
          b'\\' => idx += 2,
          b'"' => {
            idx += 1;
            break;
          }
          _ => idx += 1,
        }
      }
      idx
    }
    b'{' | b'[' => {
      let mut depth = 0usize;
      let mut in_str = false;
      while idx < len {
        let c = bytes[idx];
        if in_str {
          if c == b'\\' {
            idx += 2;
            continue;
          }
          if c == b'"' {
            in_str = false;
          }
          idx += 1;
          continue;
        }
        match c {
          b'"' => {
            in_str = true;
            idx += 1;
          }
          b'{' | b'[' => {
            depth += 1;
            idx += 1;
          }
          b'}' | b']' => {
            depth = depth.saturating_sub(1);
            idx += 1;
            if depth == 0 {
              break;
            }
          }
          _ => idx += 1,
        }
      }
      idx
    }
    _ => {
      while idx < len {
        let c = bytes[idx] as char;
        if c == ',' || c == '}' || c == ']' || c == '\n' {
          break;
        }
        idx += 1;
      }
      idx
    }
  }
}

/// 把 `"key": value` 整段剔除（只对这些厂商私有键生效），返回新文本。
fn strip_keyed_values(text: &str) -> String {
  let bytes = text.as_bytes();
  let len = bytes.len();
  let mut out = String::with_capacity(text.len());
  let mut idx = 0usize;
  while idx < len {
    if bytes[idx] == b'"' {
      // 读 key
      let key_start = idx + 1;
      let mut cursor = key_start;
      let mut closed = None;
      while cursor < len {
        if bytes[cursor] == b'\\' {
          cursor += 2;
          continue;
        }
        if bytes[cursor] == b'"' {
          closed = Some(cursor);
          break;
        }
        cursor += 1;
      }
      if let Some(key_end) = closed {
        let key = &text[key_start..key_end];
        let mut after = key_end + 1;
        while after < len && (bytes[after] as char).is_ascii_whitespace() {
          after += 1;
        }
        if after < len && bytes[after] == b':' && is_vendor_key(key) {
          let mut value_end = skip_json_value(bytes, after + 1);
          while value_end < len && (bytes[value_end] as char).is_ascii_whitespace() {
            value_end += 1;
          }
          if value_end < len && bytes[value_end] == b',' {
            value_end += 1;
          }
          idx = value_end;
          continue;
        }
      }
    }
    let ch = text[idx..].chars().next().unwrap_or_default();
    out.push(ch);
    idx += ch.len_utf8();
  }
  out
}

/// 清掉上游模型/协议里带进来的私有痕迹：工具调用 id、推理签名、特殊控制 token。
pub fn strip_vendor_artifacts(text: &str) -> String {
  // 1) `<|...|>` 形式的控制 token（ChatML 等）
  let mut without_tokens = String::with_capacity(text.len());
  let mut idx = 0usize;
  let bytes = text.as_bytes();
  while idx < bytes.len() {
    if idx + 1 < bytes.len() && bytes[idx] == b'<' && bytes[idx + 1] == b'|' {
      if let Some(rel_end) = text[idx..].find("|>") {
        let end = idx + rel_end + 2;
        idx = end;
        continue;
      }
    }
    let ch = text[idx..].chars().next().unwrap_or_default();
    without_tokens.push(ch);
    idx += ch.len_utf8();
  }

  // 2) `"工具字段": 值` 整段剔除
  let without_keys = strip_keyed_values(&without_tokens);

  // 3) 裸的工具调用 id：call_xxxxxxxx / toolu_xxxxxxxx
  let mut cleaned = String::with_capacity(without_keys.len());
  let mut rest = without_keys.as_str();
  while !rest.is_empty() {
    let hit = ["call_", "toolu_"]
      .iter()
      .filter_map(|p| rest.find(p).map(|pos| (pos, *p)))
      .min_by_key(|(pos, _)| *pos);
    let Some((pos, prefix)) = hit else {
      cleaned.push_str(rest);
      break;
    };
    let mut end = pos + prefix.len();
    let tail = &rest[end..];
    let run = tail
      .char_indices()
      .take_while(|(_, c)| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
      .map(|(i, c)| i + c.len_utf8())
      .last()
      .unwrap_or(0);
    if run < 8 {
      // 不像真的 id，原样保留这个前缀。
      cleaned.push_str(&rest[..pos + prefix.len()]);
      rest = &rest[pos + prefix.len()..];
      continue;
    }
    end += run;
    cleaned.push_str(&rest[..pos]);
    rest = &rest[end..];
  }

  // 4) 收尾：去掉零宽字符与多余空行
  let normalized = strip_invisible(&cleaned);
  let mut lines: Vec<String> = Vec::new();
  let mut blank_run = 0usize;
  for line in normalized.lines() {
    let trimmed = line.trim_end();
    if trimmed.trim().is_empty() {
      blank_run += 1;
      if blank_run > 1 {
        continue;
      }
      lines.push(String::new());
    } else {
      blank_run = 0;
      lines.push(trimmed.to_string());
    }
  }
  lines.join("\n").trim().to_string()
}

/// 构造跨 AI 交接包：原始目标 + 最新方案/结论 + 尾部完整回合 + 中段折叠索引。
///
/// 全程纯规则、不调用任何模型，结果受 `budget_bytes` 约束。
pub fn build_handoff_packet(
  goal: &str,
  plan: Option<&str>,
  turns: &[HandoffTurn],
  budget_bytes: usize,
) -> HandoffPacket {
  let budget = budget_bytes.max(512);
  let goal_clean = strip_vendor_artifacts(goal);
  let plan_clean = plan
    .map(strip_vendor_artifacts)
    .filter(|p| !p.trim().is_empty());

  // 逐步累加的区间，最后再拼；先算固定部分占用。
  let mut fixed = String::new();
  fixed.push_str("<handoff_context>\n");
  let (goal_body, goal_cut) = truncate_utf8(&goal_clean, budget / 3);
  fixed.push_str("[原始目标]\n");
  fixed.push_str(goal_body.trim());
  if goal_cut {
    fixed.push_str("\n…（原始目标过长，已截断）");
  }
  fixed.push('\n');

  if let Some(plan_text) = plan_clean.as_ref() {
    let (plan_body, plan_cut) = truncate_utf8(plan_text, budget / 4);
    fixed.push_str("\n[当前方案 / 结论]\n");
    fixed.push_str(plan_body.trim());
    if plan_cut {
      fixed.push_str("\n…（方案内容过长，已截断）");
    }
    fixed.push('\n');
  }

  let footer = "\n[交接说明]\n以上是切换 AI 时由客户端按固定规则整理的历史交接包（未调用任何模型）。\
请在理解现状的基础上继续推进这个任务；如果需要更早的细节，请先说明你缺什么，不要假装看过被省略的内容。\n</handoff_context>";

  let index_allowance = (budget / 6).max(160);
  let reserve = fixed.len() + footer.len() + index_allowance + 96;
  let turn_budget = budget.saturating_sub(reserve.min(budget.saturating_sub(256)));

  // 从尾部往前装完整回合。
  let mut included: Vec<usize> = Vec::new();
  let mut used = 0usize;
  let mut truncated = false;
  for idx in (0..turns.len()).rev() {
    let turn = &turns[idx];
    let cleaned = strip_vendor_artifacts(&turn.text);
    let (body, cut) = truncate_utf8(cleaned.trim(), HANDOFF_TURN_BYTE_LIMIT);
    let speaker = if turn.speaker.trim().is_empty() {
      "某成员"
    } else {
      turn.speaker.trim()
    };
    let who = if turn.is_user {
      format!("{speaker}（用户）")
    } else {
      speaker.to_string()
    };
    let mut line = format!("### #{}. {who}\n{}\n", turn.seq, body.trim());
    if cut {
      line.push_str("…（本回合过长，已截断）\n");
      truncated = true;
    }
    if used + line.len() > turn_budget {
      if included.is_empty() && turn_budget > 256 {
        included.push(idx);
        truncated = true;
      }
      break;
    }
    used += line.len();
    included.push(idx);
  }
  included.reverse();

  let omitted_count = turns.len().saturating_sub(included.len());

  let mut out = fixed;
  if omitted_count > 0 {
    out.push_str(&format!(
      "\n[中间回合索引]\n共 {} 个回合；其中 {} 个较早回合只保留索引：\n",
      turns.len(),
      omitted_count
    ));
    let first_included = included.first().copied().unwrap_or(turns.len());
    let mut index_bytes = 0usize;
    let mut indexed = 0usize;
    for turn in turns.iter().take(first_included) {
      let cleaned = strip_vendor_artifacts(&turn.text);
      let (snippet, _) = truncate_utf8(cleaned.trim(), OMITTED_SNIPPET_BYTES);
      let speaker = if turn.speaker.trim().is_empty() {
        "某成员"
      } else {
        turn.speaker.trim()
      };
      let line = format!("- #{}. {speaker}：{snippet}…\n", turn.seq);
      if index_bytes + line.len() > index_allowance {
        break;
      }
      index_bytes += line.len();
      indexed += 1;
      out.push_str(&line);
    }
    if indexed < omitted_count {
      out.push_str(&format!(
        "- 另有 {} 个更早回合未展开\n",
        omitted_count - indexed
      ));
    }
  }
  if !included.is_empty() {
    out.push_str("\n[最近完整回合]\n");
    for idx in &included {
      let turn = &turns[*idx];
      let cleaned = strip_vendor_artifacts(&turn.text);
      let (body, _) = truncate_utf8(cleaned.trim(), HANDOFF_TURN_BYTE_LIMIT);
      let speaker = if turn.speaker.trim().is_empty() {
        "某成员"
      } else {
        turn.speaker.trim()
      };
      let who = if turn.is_user {
        format!("{speaker}（用户）")
      } else {
        speaker.to_string()
      };
      out.push_str(&format!("### #{}. {who}\n{}\n", turn.seq, body.trim()));
    }
  }
  out.push_str(footer);

  // 兜底：整包按预算硬截断（保留表头与交接说明，宁可少内容也不超预算）。
  if out.len() > budget {
    let note = "\n…（交接包超出预算，已截断）\n";
    let reserve = footer.len() + note.len();
    let (head, _) = truncate_utf8(&out, budget.saturating_sub(reserve));
    out = format!("{head}{note}{footer}");
    truncated = true;
    if out.len() > budget {
      let (hard, _) = truncate_utf8(&out, budget);
      out = hard.to_string();
    }
  }

  HandoffPacket {
    bytes: out.len(),
    text: out,
    included_turns: included.len(),
    omitted_turns: omitted_count,
    truncated,
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  fn item(seq: u64, who: &str, text: &str) -> DeltaItem {
    DeltaItem::assistant(seq, who, text)
  }

  #[test]
  fn hops_are_clamped_into_safe_range() {
    assert_eq!(clamp_max_agent_hops(0), 1);
    assert_eq!(clamp_max_agent_hops(8), 8);
    assert_eq!(clamp_max_agent_hops(999), MAX_AGENT_HOPS_CAP);
    assert_eq!(clamp_max_agent_hops(DEFAULT_MAX_AGENT_HOPS), 3);
  }

  #[test]
  fn relay_stops_at_max_agent_hops_with_clear_notice() {
    assert_eq!(relay_decision(0, 8), RelayDecision::Relay);
    assert_eq!(relay_decision(7, 8), RelayDecision::Relay);
    match relay_decision(8, 8) {
      RelayDecision::Pause { notice } => {
        assert!(notice.contains("自动接力已达上限（8 跳）"));
        assert!(notice.contains("暂停自动接力"));
        assert!(notice.contains("接力上限"));
      }
      other => panic!("expected pause, got {other:?}"),
    }
    // 误设 0 也被收成 1 跳，不会无限循环。
    assert!(matches!(relay_decision(1, 0), RelayDecision::Pause { .. }));
  }

  #[test]
  fn delta_pack_keeps_everything_when_it_fits() {
    let items = vec![
      DeltaItem::user(1, "我", "先定目标"),
      item(2, "甲", "我来拆需求"),
      item(3, "乙", "我补风险"),
    ];
    let pack = pack_delta(&items, DELTA_CONTEXT_BYTE_BUDGET);
    assert_eq!(pack.included, 3);
    assert_eq!(pack.omitted, 0);
    assert_eq!(pack.delivered_through, Some(3));
    assert!(!pack.truncated);
    assert!(pack.text.contains("#2 甲：我来拆需求"));
    assert!(pack.text.contains("#3 乙：我补风险"));
    assert!(pack.text.len() <= DELTA_CONTEXT_BYTE_BUDGET);
    // 顺序必须是从旧到新，模型读起来才是时间线。
    let pos1 = pack.text.find("先定目标").unwrap();
    let pos3 = pack.text.find("我补风险").unwrap();
    assert!(pos1 < pos3);
  }

  #[test]
  fn delta_pack_folds_old_unread_into_index_within_budget() {
    let mut items = Vec::new();
    for seq in 1..=60u64 {
      items.push(item(seq, "成员", &format!("第 {seq} 条：{}", "内容".repeat(40))));
    }
    let budget = 2048;
    let pack = pack_delta(&items, budget);
    assert!(pack.text.len() <= budget, "pack {} > {}", pack.text.len(), budget);
    assert!(pack.omitted > 0, "should fold older messages");
    assert_eq!(pack.included + pack.omitted, items.len());
    assert_eq!(pack.delivered_through, Some(60));
    assert!(pack.text.contains("已折叠"));
    assert!(pack.text.contains("折叠索引") || pack.text.contains("更早消息"));
    // 最新的那条必须在正文里。
    assert!(pack.text.contains("第 60 条"));
  }

  #[test]
  fn delta_pack_truncates_a_single_huge_message() {
    let items = vec![item(1, "长文", &"很长的内容".repeat(4000))];
    let pack = pack_delta(&items, 1024);
    assert!(pack.text.len() <= 1024);
    assert!(pack.truncated);
    assert!(pack.text.contains("已截断"));
    assert_eq!(pack.delivered_through, Some(1));
  }

  #[test]
  fn delta_pack_empty_input_is_empty() {
    let pack = pack_delta(&[], DELTA_CONTEXT_BYTE_BUDGET);
    assert!(pack.is_empty());
    assert_eq!(pack.delivered_through, None);
  }

  #[test]
  fn delta_pack_never_splits_a_multibyte_char() {
    let items = vec![item(1, "甲", &"汉".repeat(2000))];
    let pack = pack_delta(&items, 500);
    assert!(pack.text.len() <= 500);
    // 能正常 &str 说明没有断在字符中间。
    assert!(pack.text.chars().count() > 0);
  }

  #[test]
  fn no_reply_directive_recognises_wrapped_variants() {
    for text in [
      "[[NO_REPLY]]",
      "  [[NO_REPLY]]  ",
      "```text\n[[NO_REPLY]]\n```",
      "\n\n[[no_reply]]\n",
      "`[[NO_REPLY]]`",
      "[[NO_REPLY]].",
    ] {
      assert!(is_no_reply_directive(text), "should be directive: {text:?}");
    }
    for text in [
      "",
      "[[NO_REPLY]] 之后再补充一下",
      "好的，我明白了",
      "NO_REPLY",
    ] {
      assert!(!is_no_reply_directive(text), "should not be directive: {text:?}");
    }
  }

  #[test]
  fn strip_no_reply_directive_drops_token_but_keeps_content() {
    assert_eq!(strip_no_reply_directive("[[NO_REPLY]]"), "");
    assert_eq!(
      strip_no_reply_directive("结论如下：可行。\n[[NO_REPLY]]"),
      "结论如下：可行。"
    );
    assert_eq!(
      strip_no_reply_directive("先说结论 [[no_reply]] 再补依据"),
      "先说结论  再补依据"
    );
  }

  #[test]
  fn vendor_artifacts_are_stripped() {
    let raw = "下一步先改 UI。\n{\"tool_call_id\":\"call_abc123456789\",\"content\":\"保留这段\"}\n<|im_start|>assistant\n\"reasoning_content\": \"我私下想了很多\"\n后记：保持简洁。";
    let cleaned = strip_vendor_artifacts(raw);
    assert!(!cleaned.contains("tool_call_id"));
    assert!(!cleaned.contains("call_abc123456789"));
    assert!(!cleaned.contains("reasoning_content"));
    assert!(!cleaned.contains("我私下想了很多"));
    assert!(!cleaned.contains("<|im_start|>"));
    assert!(cleaned.contains("下一步先改 UI。"));
    assert!(cleaned.contains("保留这段"));
    assert!(cleaned.contains("后记：保持简洁。"));
  }

  #[test]
  fn vendor_strip_keeps_ordinary_json() {
    let raw = "{\"name\":\"昆仑\",\"version\":\"0.6.6\"}";
    assert_eq!(strip_vendor_artifacts(raw), raw);
  }

  fn turns(n: usize) -> Vec<HandoffTurn> {
    (1..=n)
      .map(|i| HandoffTurn {
        seq: i as u64,
        speaker: if i % 2 == 1 { "我".to_string() } else { format!("AI{i}") },
        is_user: i % 2 == 1,
        text: format!("第 {i} 轮：{}", "讨论内容".repeat(20)),
      })
      .collect()
  }

  #[test]
  fn handoff_packet_carries_goal_plan_and_recent_turns() {
    let all = turns(12);
    let packet = build_handoff_packet(
      "把昆仑的多 AI 群聊做成真协同",
      Some("已定：先修增量投递，再做交接包"),
      &all,
      HANDOFF_PACKET_BYTE_BUDGET,
    );
    assert!(packet.text.starts_with("<handoff_context>"));
    assert!(packet.text.trim_end().ends_with("</handoff_context>"));
    assert!(packet.text.contains("[原始目标]"));
    assert!(packet.text.contains("真协同"));
    assert!(packet.text.contains("[当前方案 / 结论]"));
    assert!(packet.text.contains("增量投递"));
    assert!(packet.text.contains("[最近完整回合]"));
    assert!(packet.text.contains("第 12 轮"));
    assert!(packet.text.len() <= HANDOFF_PACKET_BYTE_BUDGET);
    assert_eq!(packet.bytes, packet.text.len());
  }

  #[test]
  fn handoff_packet_respects_budget_and_indexes_omitted_middle() {
    let mut all = turns(40);
    for turn in all.iter_mut() {
      turn.text = format!("{}第 {} 轮", "很长的讨论内容".repeat(120), turn.seq);
    }
    let packet = build_handoff_packet("目标", None, &all, 6 * 1024);
    assert!(packet.text.len() <= 6 * 1024, "size {}", packet.text.len());
    assert!(packet.omitted_turns > 0);
    assert!(packet.text.contains("[中间回合索引]"));
    assert!(packet.included_turns + packet.omitted_turns == all.len());
    assert!(packet.text.contains("第 40 轮"));
  }

  #[test]
  fn handoff_packet_strips_vendor_traces() {
    let all = vec![
      HandoffTurn {
        seq: 1,
        speaker: "我".to_string(),
        is_user: true,
        text: "目标：修好群聊".to_string(),
      },
      HandoffTurn {
        seq: 2,
        speaker: "Cue".to_string(),
        is_user: false,
        text: "改法在这里。\n{\"tool_call_id\":\"call_zzz999888777\",\"reasoning_content\":\"内部推理不外传\"}\n收尾。"
          .to_string(),
      },
    ];
    let packet = build_handoff_packet("修好群聊", None, &all, HANDOFF_PACKET_BYTE_BUDGET);
    assert!(!packet.text.contains("tool_call_id"));
    assert!(!packet.text.contains("内部推理不外传"));
    assert!(!packet.text.contains("call_zzz999888777"));
    assert!(packet.text.contains("改法在这里。"));
  }

  #[test]
  fn handoff_packet_works_without_turns() {
    let packet = build_handoff_packet("只有一个目标", None, &[], HANDOFF_PACKET_BYTE_BUDGET);
    assert!(packet.text.contains("[原始目标]"));
    assert_eq!(packet.included_turns, 0);
    assert_eq!(packet.omitted_turns, 0);
    assert!(packet.text.contains("[交接说明]"));
  }

  #[test]
  fn global_turn_budget_stops_at_twelve() {
    let budget = std::sync::atomic::AtomicU32::new(DEFAULT_GROUP_TURN_BUDGET);
    let mut taken = 0;
    while consume_turn_budget(&budget) {
      taken += 1;
      assert!(taken <= 64, "budget counter must terminate");
    }
    assert_eq!(taken, DEFAULT_GROUP_TURN_BUDGET as usize);
    assert_eq!(taken, 12);
  }

  #[test]
  fn relay_pauses_when_global_budget_is_exhausted() {
    match relay_decision_with_budget(0, 3, 0) {
      RelayDecision::Pause { notice } => {
        assert!(notice.contains("预算已用完"), "notice: {notice}");
      }
      RelayDecision::Relay => panic!("exhausted budget must pause the relay"),
    }
    assert_eq!(relay_decision_with_budget(0, 3, 4), RelayDecision::Relay);
    assert!(matches!(
      relay_decision_with_budget(3, 3, 4),
      RelayDecision::Pause { .. }
    ));
  }

  #[test]
  fn default_hops_are_back_to_three() {
    assert_eq!(DEFAULT_MAX_AGENT_HOPS, 3);
    assert_eq!(clamp_max_agent_hops(DEFAULT_MAX_AGENT_HOPS), 3);
  }
}