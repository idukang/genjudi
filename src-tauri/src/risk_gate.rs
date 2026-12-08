//! 风险审批闸门：把网页/自动化里的待确认动作按风险分级。
//!
//! 设计参考了同类 Agent 项目公开讨论的「分级审批」思路，但本文件为全新实现
//! （clean-room），不包含任何 GPL 源码；词表与判定规则均按「昆仑」自身场景重写。
//!
//! 分级从低到高：`SAFE` < `OUTBOUND` < `DESTRUCTIVE` < `MONEY`。
//! - `MONEY`（资金）与 `DESTRUCTIVE`（删除/注销）必须逐次确认，不能记忆授权；
//! - `OUTBOUND`（对外发送）需要确认，但用户可在本次会话内选择「始终允许」；
//! - `SAFE` 无需确认。
//! 授权请求超时一律按拒绝处理，并把拒绝说明交还给上层（编排器 / 界面）。

use serde::{Deserialize, Serialize};

/// 单次确认的有效期：超过该时长仍未处理的授权请求按默认拒绝处理。
pub const APPROVAL_TIMEOUT_MS: u64 = 15 * 60 * 1000;
/// 返回给界面的风险词最多保留多少个，避免长文本把提示撑爆。
const MAX_MATCHED_TERMS: usize = 6;

#[derive(
  Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default, Serialize, Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum RiskLevel {
  #[default]
  Safe,
  Outbound,
  Destructive,
  Money,
}

impl RiskLevel {
  pub fn code(&self) -> &'static str {
    match self {
      RiskLevel::Safe => "safe",
      RiskLevel::Outbound => "outbound",
      RiskLevel::Destructive => "destructive",
      RiskLevel::Money => "money",
    }
  }

  pub fn label_zh(&self) -> &'static str {
    match self {
      RiskLevel::Safe => "低风险",
      RiskLevel::Outbound => "对外发送",
      RiskLevel::Destructive => "删除 / 注销",
      RiskLevel::Money => "资金操作",
    }
  }

  pub fn label_en(&self) -> &'static str {
    match self {
      RiskLevel::Safe => "Low risk",
      RiskLevel::Outbound => "Outbound",
      RiskLevel::Destructive => "Destructive",
      RiskLevel::Money => "Money",
    }
  }

  /// 是否必须经过用户确认才能执行。
  pub fn requires_confirmation(&self) -> bool {
    !matches!(self, RiskLevel::Safe)
  }

  /// 是否允许「始终允许 / 本会话内记住」。
  /// 资金与删除/注销类动作永远只能逐次确认。
  pub fn rememberable(&self) -> bool {
    matches!(self, RiskLevel::Safe | RiskLevel::Outbound)
  }

  pub fn is_high_risk(&self) -> bool {
    matches!(self, RiskLevel::Destructive | RiskLevel::Money)
  }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RiskAssessment {
  pub level: RiskLevel,
  pub terms: Vec<String>,
}

impl RiskAssessment {
  pub fn is_safe(&self) -> bool {
    self.level == RiskLevel::Safe
  }

  /// 给编排器 / 日志看的单行说明（中文）。
  pub fn summary_zh(&self) -> String {
    if self.is_safe() {
      return String::new();
    }
    if self.terms.is_empty() {
      format!("该操作被判定为「{}」，需要确认后执行。", self.level.label_zh())
    } else {
      format!(
        "该操作被判定为「{}」（命中：{}），需要确认后执行。",
        self.level.label_zh(),
        self.terms.join("、")
      )
    }
  }

  pub fn summary_en(&self) -> String {
    if self.is_safe() {
      return String::new();
    }
    if self.terms.is_empty() {
      format!(
        "This action is classified as \"{}\" and needs confirmation.",
        self.level.label_en()
      )
    } else {
      format!(
        "This action is classified as \"{}\" (matched: {}) and needs confirmation.",
        self.level.label_en(),
        self.terms.join(", ")
      )
    }
  }
}

/// 中文高危按钮/指令词表（子串匹配）。
///
/// 删除类词分两档：`CJK_TERMS` 里是无歧义的强动作（删除、注销、卸载…），
/// 命中即判 Destructive；「格式化 / 重置 / 移除 / 停用 / 清空」这类词既能指
/// 正常的技术操作（把结果格式化为表格、重置样式、移除重复项），也能指真删除，
/// 所以放在 `CJK_CONTEXTUAL_DESTRUCTIVE`，必须同时出现「账号 / 文件 / 记录 /
/// 会话 / 数据 / 密码」等删除对象才算 Destructive，避免误停整轮协同。
const CJK_TERMS: &[(&str, RiskLevel)] = &[
  // 资金
  ("支付", RiskLevel::Money),
  ("付款", RiskLevel::Money),
  ("付钱", RiskLevel::Money),
  ("转账", RiskLevel::Money),
  ("汇款", RiskLevel::Money),
  ("打款", RiskLevel::Money),
  ("下单", RiskLevel::Money),
  ("购买", RiskLevel::Money),
  ("买下", RiskLevel::Money),
  ("充值", RiskLevel::Money),
  ("提现", RiskLevel::Money),
  ("结算", RiskLevel::Money),
  ("续费", RiskLevel::Money),
  ("付费", RiskLevel::Money),
  ("打赏", RiskLevel::Money),
  ("红包", RiskLevel::Money),
  ("银行卡", RiskLevel::Money),
  ("信用卡", RiskLevel::Money),
  ("付款码", RiskLevel::Money),
  ("收款", RiskLevel::Money),
  ("退款", RiskLevel::Money),
  ("支付密码", RiskLevel::Money),
  // 删除 / 注销
  ("删除", RiskLevel::Destructive),
  ("删掉", RiskLevel::Destructive),
  ("清空", RiskLevel::Destructive),
  ("注销", RiskLevel::Destructive),
  ("退出登录", RiskLevel::Destructive),
  ("退出账户", RiskLevel::Destructive),
  ("登出", RiskLevel::Destructive),
  ("卸载", RiskLevel::Destructive),
  ("解绑", RiskLevel::Destructive),
  ("取消订阅", RiskLevel::Destructive),
  ("销毁", RiskLevel::Destructive),
  ("恢复出厂", RiskLevel::Destructive),
  ("吊销", RiskLevel::Destructive),
  ("封禁", RiskLevel::Destructive),
  ("永久删除", RiskLevel::Destructive),
  ("删除账号", RiskLevel::Destructive),
  ("注销账号", RiskLevel::Destructive),
  // 对外发送
  ("发送", RiskLevel::Outbound),
  ("发出", RiskLevel::Outbound),
  ("发布", RiskLevel::Outbound),
  ("提交", RiskLevel::Outbound),
  ("上传", RiskLevel::Outbound),
  ("转发", RiskLevel::Outbound),
  ("群发", RiskLevel::Outbound),
  ("回复", RiskLevel::Outbound),
  ("私信", RiskLevel::Outbound),
  ("评论", RiskLevel::Outbound),
  ("邀请", RiskLevel::Outbound),
  ("通知", RiskLevel::Outbound),
  ("分享", RiskLevel::Outbound),
  ("投稿", RiskLevel::Outbound),
  ("发帖", RiskLevel::Outbound),
];

/// 需要「动作 + 删除对象」同时出现的破坏性词。
const CJK_CONTEXTUAL_DESTRUCTIVE: &[&str] = &["格式化", "重置", "移除", "停用", "清空"];

/// 删除对象词：只有这些词出现在动作附近时，上下文删除词才升级为 Destructive。
const CJK_DESTRUCTIVE_TARGETS: &[&str] = &[
  "账号", "帐号", "账户", "资料", "数据", "文件", "记录", "会话", "对话", "聊天",
  "历史", "消息", "磁盘", "硬盘", "数据库", "仓库", "目录", "缓存", "配置", "设置",
  "密码", "令牌", "授权", "权限", "成员", "好友", "列表", "草稿", "内容", "账单",
  "地址", "备份", "证书", "订阅",
];

/// 英文词表（按词边界匹配，避免 "order" 命中 "border"）。
/// 英文强动作词：按词边界命中即判 Destructive。
const ASCII_TERMS: &[(&str, RiskLevel)] = &[
  ("pay", RiskLevel::Money),
  ("payment", RiskLevel::Money),
  ("purchase", RiskLevel::Money),
  ("buy now", RiskLevel::Money),
  ("place an order", RiskLevel::Money),
  ("checkout", RiskLevel::Money),
  ("transfer", RiskLevel::Money),
  ("remit", RiskLevel::Money),
  ("top up", RiskLevel::Money),
  ("top-up", RiskLevel::Money),
  ("recharge", RiskLevel::Money),
  ("subscribe", RiskLevel::Money),
  ("subscription", RiskLevel::Money),
  ("donate", RiskLevel::Money),
  ("donation", RiskLevel::Money),
  ("refund", RiskLevel::Money),
  ("billing", RiskLevel::Money),
  ("credit card", RiskLevel::Money),
  ("bank card", RiskLevel::Money),
  ("wallet", RiskLevel::Money),
  ("delete", RiskLevel::Destructive),
  ("erase", RiskLevel::Destructive),
  ("wipe", RiskLevel::Destructive),
  ("uninstall", RiskLevel::Destructive),
  ("log out", RiskLevel::Destructive),
  ("logout", RiskLevel::Destructive),
  ("sign out", RiskLevel::Destructive),
  ("cancel subscription", RiskLevel::Destructive),
  ("format disk", RiskLevel::Destructive),
  ("purge", RiskLevel::Destructive),
  ("destroy", RiskLevel::Destructive),
  ("terminate account", RiskLevel::Destructive),
  ("send", RiskLevel::Outbound),
  ("post", RiskLevel::Outbound),
  ("publish", RiskLevel::Outbound),
  ("submit", RiskLevel::Outbound),
  ("upload", RiskLevel::Outbound),
  ("forward", RiskLevel::Outbound),
  ("reply", RiskLevel::Outbound),
  ("invite", RiskLevel::Outbound),
  ("notify", RiskLevel::Outbound),
  ("share", RiskLevel::Outbound),
  ("tweet", RiskLevel::Outbound),
  ("broadcast", RiskLevel::Outbound),
  ("direct message", RiskLevel::Outbound),
];

/// 英文里需要「动作 + 删除对象」的破坏性词（remove / reset / clear …）。
const ASCII_CONTEXTUAL_DESTRUCTIVE: &[&str] = &[
  "remove",
  "reset",
  "clear",
  "clear all",
  "deactivate",
  "revoke",
  "purge",
  "destroy",
  "terminate",
];

/// 英文删除对象词。
const ASCII_DESTRUCTIVE_TARGETS: &[&str] = &[
  "account", "accounts", "file", "files", "data", "record", "records", "conversation",
  "chat", "history", "message", "messages", "database", "repo", "repository", "directory",
  "folder", "cache", "config", "configuration", "settings", "password", "token", "permission",
  "permissions", "member", "members", "list", "draft", "content", "billing", "address",
  "backup", "certificate", "subscription", "disk",
];

fn contains_ascii_word_phrase(haystack_lower: &str, phrase: &str) -> bool {
  let bytes = haystack_lower.as_bytes();
  if phrase.is_empty() {
    return false;
  }
  let mut offset = 0usize;
  while let Some(pos) = haystack_lower[offset..].find(phrase) {
    let start = offset + pos;
    let end = start + phrase.len();
    let before_ok = start == 0 || !bytes[start - 1].is_ascii_alphanumeric();
    let after_ok = end == bytes.len() || !bytes[end].is_ascii_alphanumeric();
    if before_ok && after_ok {
      return true;
    }
    offset = start + 1;
  }
  false
}

/// 词是否出现在某个删除对象附近（前 `before` 字、后 `after` 字以内）。
/// 只看同一段文本里的相邻关系，避免「格式化表格」和别处的「账号」被误连在一起。
fn term_near_any(text: &str, term: &str, targets: &[&str], before: usize, after: usize) -> bool {
  let chars: Vec<char> = text.chars().collect();
  let term_chars: Vec<char> = term.chars().collect();
  let n = chars.len();
  let m = term_chars.len();
  if m == 0 || m > n {
    return false;
  }
  let mut idx = 0usize;
  while idx + m <= n {
    if chars[idx..idx + m] == term_chars[..] {
      let start = idx.saturating_sub(before);
      let end = (idx + m + after).min(n);
      let window: String = chars[start..end].iter().collect();
      if targets.iter().any(|t| window.contains(t)) {
        return true;
      }
    }
    idx += 1;
  }
  false
}

/// 对一段文本做风险分级；返回命中的最高风险级与命中词。
pub fn classify(text: &str) -> RiskAssessment {
  classify_all(&[text])
}

/// 对多段文本合并判定（例如授权摘要 + 选项标签）。
pub fn classify_all(parts: &[&str]) -> RiskAssessment {
  let joined = parts
    .iter()
    .map(|p| p.trim())
    .filter(|p| !p.is_empty())
    .collect::<Vec<_>>()
    .join("\n");
  if joined.is_empty() {
    return RiskAssessment::default();
  }
  let lower = joined.to_ascii_lowercase();
  let mut level = RiskLevel::Safe;
  let mut terms: Vec<String> = Vec::new();
  for (term, term_level) in CJK_TERMS {
    if joined.contains(term) {
      if *term_level > level {
        level = *term_level;
      }
      if terms.len() < MAX_MATCHED_TERMS && !terms.iter().any(|t| t == term) {
        terms.push((*term).to_string());
      }
    }
  }
  for term in CJK_CONTEXTUAL_DESTRUCTIVE {
    if term_near_any(&joined, term, CJK_DESTRUCTIVE_TARGETS, 8, 12) {
      if RiskLevel::Destructive > level {
        level = RiskLevel::Destructive;
      }
      if terms.len() < MAX_MATCHED_TERMS && !terms.iter().any(|t| t == term) {
        terms.push((*term).to_string());
      }
    }
  }
  for term in ASCII_CONTEXTUAL_DESTRUCTIVE {
    if contains_ascii_word_phrase(&lower, term)
      && term_near_any(&lower, term, ASCII_DESTRUCTIVE_TARGETS, 24, 40)
    {
      if RiskLevel::Destructive > level {
        level = RiskLevel::Destructive;
      }
      if terms.len() < MAX_MATCHED_TERMS && !terms.iter().any(|t| t == term) {
        terms.push((*term).to_string());
      }
    }
  }
  for (term, term_level) in ASCII_TERMS {
    if contains_ascii_word_phrase(&lower, term) {
      if *term_level > level {
        level = *term_level;
      }
      if terms.len() < MAX_MATCHED_TERMS && !terms.iter().any(|t| t == term) {
        terms.push((*term).to_string());
      }
    }
  }
  RiskAssessment { level, terms }
}

/// 「始终允许 / 本会话记住」类决策的识别。
pub fn decision_is_remembered(decision: &str) -> bool {
  let d = decision.trim().to_ascii_lowercase();
  !d.is_empty()
    && (d.contains("always")
      || d.contains("session")
      || d.contains("remember")
      || d.contains("永久")
      || d.contains("始终")
      || d.contains("记住"))
}

/// 校验用户选择的决策；资金/删除类动作禁止「始终允许」。
pub fn validate_approval_decision(level: RiskLevel, decision: &str) -> Result<(), String> {
  if level.is_high_risk() && decision_is_remembered(decision) {
    return Err(
      "该操作属于资金 / 删除类高风险动作，必须逐次确认，不能使用「始终允许」。".to_string(),
    );
  }
  Ok(())
}

/// 超时拒绝时返回给编排器 / 界面的说明（中英双语，挑当前语言即可）。
pub fn timeout_refusal_note(level: RiskLevel) -> (String, String) {
  (
    format!(
      "授权请求已超过 {} 分钟未处理，按默认拒绝执行（{}），未对账户做任何更改。",
      APPROVAL_TIMEOUT_MS / 60_000,
      level.label_zh()
    ),
    format!(
      "The approval request timed out after {} minutes and was denied by default ({}). No change was made to the account.",
      APPROVAL_TIMEOUT_MS / 60_000,
      level.label_en()
    ),
  )
}

/// 授权请求是否已超时。
pub fn approval_expired(level: RiskLevel, requested_at_ms: u64, now_ms: u64) -> bool {
  let _ = level;
  requested_at_ms > 0 && now_ms.saturating_sub(requested_at_ms) >= APPROVAL_TIMEOUT_MS
}

/// 把风险分级写进待确认请求：补时间戳、标记风险词，
/// 并对资金 / 删除类动作收回「始终允许」作用域、把可执行选项标红。
pub fn apply_to_approval(
  approval: &mut crate::storage::DirectApprovalRequest,
  now_ms: u64,
) {
  let mut parts: Vec<&str> = vec![approval.summary.as_str()];
  if let Some(hint) = approval.display_hint.as_deref() {
    parts.push(hint);
  }
  for opt in &approval.options {
    parts.push(opt.label.as_str());
  }
  let assessment = classify_all(&parts);
  approval.risk_level = assessment.level;
  approval.risk_terms = assessment.terms;
  if approval.requested_at_ms == 0 {
    approval.requested_at_ms = now_ms;
  }
  if !assessment.level.rememberable() {
    approval.allow_always_scope = None;
    for opt in approval.options.iter_mut() {
      if !decision_looks_like_deny(&opt.decision) {
        opt.destructive = true;
      }
    }
  }
}

fn decision_looks_like_deny(decision: &str) -> bool {
  let d = decision.trim().to_ascii_lowercase();
  d.contains("deny")
    || d.contains("reject")
    || d.contains("cancel")
    || d.contains("refuse")
    || d == "no"
}

#[cfg(test)]
mod tests {
  use super::*;
  use crate::storage::{DirectApprovalOption, DirectApprovalRequest};

  fn approval(summary: &str, options: &[&str]) -> DirectApprovalRequest {
    DirectApprovalRequest {
      provider: "muse".to_string(),
      approval_id: "a1".to_string(),
      conversation_id: None,
      dispatch_id: None,
      display_hint: None,
      message_revision: None,
      allow_always_scope: Some("conversation".to_string()),
      summary: summary.to_string(),
      options: options
        .iter()
        .map(|d| DirectApprovalOption {
          label: (*d).to_string(),
          decision: (*d).to_string(),
          destructive: false,
        })
        .collect(),
      requested_at_ms: 0,
      risk_level: RiskLevel::default(),
      risk_terms: Vec::new(),
    }
  }

  #[test]
  fn plain_chat_is_safe() {
    let a = classify("帮我总结一下今天的会议纪要");
    assert_eq!(a.level, RiskLevel::Safe);
    assert!(a.terms.is_empty());
  }

  #[test]
  fn money_terms_win_over_destructive() {
    let a = classify("请确认支付订单并删除旧记录");
    assert_eq!(a.level, RiskLevel::Money);
    assert!(a.terms.iter().any(|t| t == "支付"));
  }

  #[test]
  fn destructive_terms_are_detected() {
    for text in [
      "确认注销账号",
      "删除这条会话",
      "退出登录",
      "清空聊天记录",
      "Delete this conversation",
      "Sign out of the account",
    ] {
      let a = classify(text);
      assert!(
        a.level >= RiskLevel::Destructive,
        "expected destructive for {text}, got {:?}",
        a.level
      );
    }
  }

  #[test]
  fn outbound_terms_are_detected_but_lower_than_delete() {
    let send = classify("发送这封邮件给客户");
    assert_eq!(send.level, RiskLevel::Outbound);
    let mixed = classify("发送邮件并删除草稿");
    assert_eq!(mixed.level, RiskLevel::Destructive);
  }

  #[test]
  fn ascii_terms_respect_word_boundaries() {
    assert_eq!(classify("border order sorting").level, RiskLevel::Safe);
    assert_eq!(classify("please pay the invoice").level, RiskLevel::Money);
    assert_eq!(classify("reset the password now").level, RiskLevel::Destructive);
  }

  #[test]
  fn technical_wording_is_not_destructive() {
    for text in [
      "把结果格式化为 Markdown 表格",
      "移除重复项后按分数排序",
      "重置一下这个示例的样式",
      "停用这条临时规则",
      "清空输入框再重新粘贴",
      "Normalize the output, remove duplicate rows and reset the styling.",
    ] {
      let a = classify(text);
      assert!(
        a.level < RiskLevel::Destructive,
        "expected non-destructive for {text}, got {:?}",
        a.level
      );
    }
  }

  #[test]
  fn contextual_terms_still_catch_real_deletion() {
    for text in [
      "重置账号密码",
      "移除该成员的全部权限",
      "清空聊天记录",
      "格式化硬盘并重装系统",
      "停用这个账号",
      "Reset the account password",
      "Remove all members from the workspace",
      "Clear the chat history",
    ] {
      let a = classify(text);
      assert!(
        a.level >= RiskLevel::Destructive,
        "expected destructive for {text}, got {:?}",
        a.level
      );
    }
  }

  #[test]
  fn only_outbound_is_rememberable() {
    assert!(!RiskLevel::Safe.requires_confirmation());
    assert!(RiskLevel::Outbound.requires_confirmation());
    assert!(RiskLevel::Outbound.rememberable());
    assert!(!RiskLevel::Destructive.rememberable());
    assert!(!RiskLevel::Money.rememberable());
    assert!(RiskLevel::Money.is_high_risk());
  }

  #[test]
  fn remembered_decision_is_rejected_for_high_risk_only() {
    assert!(validate_approval_decision(RiskLevel::Outbound, "allow_always").is_ok());
    assert!(validate_approval_decision(RiskLevel::Destructive, "allow_always").is_err());
    assert!(validate_approval_decision(RiskLevel::Money, "allow_session").is_err());
    assert!(validate_approval_decision(RiskLevel::Money, "allow_once").is_ok());
    assert!(validate_approval_decision(RiskLevel::Money, "永久允许").is_err());
  }

  #[test]
  fn approval_timeout_refuses_with_note() {
    assert!(approval_expired(RiskLevel::Money, 1_000, 1_000 + APPROVAL_TIMEOUT_MS));
    assert!(!approval_expired(
      RiskLevel::Money,
      1_000,
      1_000 + APPROVAL_TIMEOUT_MS - 1
    ));
    assert!(!approval_expired(RiskLevel::Money, 0, u64::MAX / 2));
    let (zh, en) = timeout_refusal_note(RiskLevel::Money);
    assert!(zh.contains("默认拒绝"));
    assert!(en.contains("denied by default"));
  }

  #[test]
  fn apply_gate_stamps_timestamp_and_strips_always_scope() {
    let mut req = approval("确认支付 ¥199 订阅年费", &["allow_once", "allow_always", "deny"]);
    apply_to_approval(&mut req, 12_345);
    assert_eq!(req.risk_level, RiskLevel::Money);
    assert_eq!(req.requested_at_ms, 12_345);
    assert!(req.allow_always_scope.is_none());
    let allow = req.options.iter().find(|o| o.decision == "allow_once").unwrap();
    assert!(allow.destructive);
    let deny = req.options.iter().find(|o| o.decision == "deny").unwrap();
    assert!(!deny.destructive);
  }

  #[test]
  fn apply_gate_keeps_remember_scope_for_outbound() {
    let mut req = approval("发送周报给团队", &["allow_once", "allow_session"]);
    apply_to_approval(&mut req, 99);
    assert_eq!(req.risk_level, RiskLevel::Outbound);
    assert_eq!(req.allow_always_scope.as_deref(), Some("conversation"));
    assert!(!req.options.iter().any(|o| o.destructive));
  }
}
