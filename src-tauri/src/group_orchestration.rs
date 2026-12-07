//! 多 AI 协同编排的纯逻辑：公司岗位预设、组织模板清洗、角色提示词拼装与状态推进。
//!
//! 该模块不依赖 Tauri 运行时，便于单元测试；实际的成员调用与会话调度在
//! `session_manager.rs` 中完成。

use crate::risk_gate::{self, RiskAssessment};
use crate::storage::{
  CompletedSensitiveStep, GroupOrgLayer, GroupOrgTemplate, GroupOrgTemplateStep,
  GroupOrchestrationRun, GroupOrchestrationStep, GroupOrchestrationStepStatus, GroupRolePreset,
  StepConfirmation,
};

/// 同一错误连续出现多少次即判定为卡死循环。
pub const MAX_IDENTICAL_FAILURES: u32 = 3;
/// 单轮最多保留多少条敏感动作记录（去重后）。
pub const MAX_SENSITIVE_RECORDS: usize = 24;

/// 单段上下文的字符上限，避免把超长前序输出整段塞进下一步。
pub const PRIOR_OUTPUT_CHAR_LIMIT: usize = 12_000;
/// 互评汇总时每位成员作答的字符上限。
pub const REVIEW_ANSWER_CHAR_LIMIT: usize = 6_000;
pub const MAX_ROLE_PRESETS: usize = 60;
pub const MAX_ORG_TEMPLATES: usize = 40;
pub const MAX_TEMPLATE_STEPS: usize = 12;

pub fn layer_label(layer: GroupOrgLayer) -> &'static str {
  match layer {
    GroupOrgLayer::Exec => "执行层",
    GroupOrgLayer::Review => "审核层",
    GroupOrgLayer::Lead => "决策层",
  }
}

/// 内置公司岗位：覆盖决策、产品、技术、内容、风控、成本六个方向。
pub fn default_role_presets() -> Vec<GroupRolePreset> {
  [
    ("ceo", "CEO / 决策汇总", "汇总各方意见，权衡取舍，给出最终决策与落地结论。", GroupOrgLayer::Lead),
    (
      "product",
      "产品经理 / 需求拆解",
      "把目标拆解为清晰的需求、范围、优先级与验收标准。",
      GroupOrgLayer::Exec,
    ),
    (
      "architect",
      "技术架构 / 研发实现",
      "给出技术方案、实现步骤、依赖与风险点，保证可落地。",
      GroupOrgLayer::Exec,
    ),
    (
      "growth",
      "运营内容 / 文案策划",
      "负责内容策略、表达方式、传播与用户触达角度。",
      GroupOrgLayer::Exec,
    ),
    (
      "qa",
      "风控质检 / 审校挑刺",
      "逐条挑错：事实、逻辑、合规、边界与遗漏，并给出修正建议。",
      GroupOrgLayer::Review,
    ),
    (
      "finance",
      "财务 / 成本评估",
      "评估成本、投入产出、资源占用与可持续性。",
      GroupOrgLayer::Review,
    ),
  ]
  .into_iter()
  .map(|(id, title, duty, layer)| GroupRolePreset {
    id: id.to_string(),
    title: title.to_string(),
    duty: duty.to_string(),
    layer,
  })
  .collect()
}

/// 清洗岗位预设；`seed_defaults` 为真且列表为空时返回内置岗位。
pub fn sanitize_role_presets(
  presets: Vec<GroupRolePreset>,
  seed_defaults: bool,
) -> Result<Vec<GroupRolePreset>, String> {
  let mut out: Vec<GroupRolePreset> = Vec::new();
  for preset in presets {
    let title: String = preset.title.trim().chars().take(40).collect();
    if title.is_empty() {
      continue;
    }
    let id = {
      let raw = preset.id.trim();
      if raw.is_empty() || !raw.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
      {
        format!("custom-{}", out.len() + 1)
      } else {
        raw.to_string()
      }
    };
    if out.iter().any(|p| p.id == id || p.title == title) {
      continue;
    }
    out.push(GroupRolePreset {
      id,
      title,
      duty: preset.duty.trim().chars().take(600).collect(),
      layer: preset.layer,
    });
    if out.len() >= MAX_ROLE_PRESETS {
      break;
    }
  }
  if out.is_empty() && seed_defaults {
    return Ok(default_role_presets());
  }
  Ok(out)
}

pub fn sanitize_org_templates(
  templates: Vec<GroupOrgTemplate>,
) -> Result<Vec<GroupOrgTemplate>, String> {
  let mut out: Vec<GroupOrgTemplate> = Vec::new();
  for template in templates {
    let name: String = template.name.trim().chars().take(40).collect();
    if name.is_empty() {
      continue;
    }
    let mut steps: Vec<GroupOrgTemplateStep> = Vec::new();
    for step in template.steps {
      let instruction: String = step.instruction.trim().chars().take(1000).collect();
      let role_title: String = step.role_title.trim().chars().take(40).collect();
      if instruction.is_empty() && role_title.is_empty() {
        continue;
      }
      steps.push(GroupOrgTemplateStep {
        label: step.label.trim().chars().take(40).collect(),
        role_title,
        role_duty: step.role_duty.trim().chars().take(600).collect(),
        layer: step.layer,
        instruction,
        member: step.member,
      });
      if steps.len() >= MAX_TEMPLATE_STEPS {
        break;
      }
    }
    if steps.is_empty() {
      continue;
    }
    let id = {
      let raw = template.id.trim();
      if raw.is_empty() || !raw.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
      {
        format!("tpl-{}", out.len() + 1)
      } else {
        raw.to_string()
      }
    };
    if out.iter().any(|t| t.id == id) {
      continue;
    }
    out.push(GroupOrgTemplate {
      id,
      name,
      description: template.description.trim().chars().take(200).collect(),
      kind: template.kind,
      steps,
      created_at_ms: template.created_at_ms,
    });
    if out.len() >= MAX_ORG_TEMPLATES {
      break;
    }
  }
  Ok(out)
}

/// 岗位提示块：告诉 AI 它在这场协同中是谁、负责什么。
pub fn role_block(role_title: &str, role_duty: &str, layer: GroupOrgLayer) -> String {
  let title = role_title.trim();
  let duty = role_duty.trim();
  if title.is_empty() && duty.is_empty() {
    return String::new();
  }
  let mut lines = Vec::new();
  if title.is_empty() {
    lines.push(format!("【公司岗位】{}", layer_label(layer)));
  } else if duty.is_empty() {
    lines.push(format!("【公司岗位】{}（{}）", title, layer_label(layer)));
  } else {
    lines.push(format!("【公司岗位】{}（{}）", title, layer_label(layer)));
    lines.push(format!("【岗位职责】{}", duty));
  }
  lines.join("\n")
}

fn truncate_chars(text: &str, limit: usize) -> String {
  let count = text.chars().count();
  if count <= limit {
    return text.to_string();
  }
  let mut out: String = text.chars().take(limit).collect();
  out.push_str("\n…（内容过长，已截断）");
  out
}

/// 拼装接力流水线某一步的完整指令。
///
/// `prior` 为按顺序排列的前序产出（步骤名, 岗位, 正文），最后一项是紧邻的上一步。
pub fn build_pipeline_step_prompt(
  base_prompt: &str,
  role_title: &str,
  role_duty: &str,
  layer: GroupOrgLayer,
  instruction: &str,
  prior: &[(String, String, String)],
  step_index: usize,
  total_steps: usize,
) -> String {
  let mut sections: Vec<String> = Vec::new();
  let role = role_block(role_title, role_duty, layer);
  if !role.is_empty() {
    sections.push(format!(
      "你正在参与一场多 AI 接力协同（第 {}/{} 步）。\n{}",
      step_index + 1,
      total_steps,
      role
    ));
  } else {
    sections.push(format!(
      "你正在参与一场多 AI 接力协同（第 {}/{} 步）。",
      step_index + 1,
      total_steps
    ));
  }
  sections.push(format!("[原始任务]\n{}", base_prompt.trim()));
  if let Some((label, prev_role, text)) = prior.last() {
    let speaker = if prev_role.trim().is_empty() {
      label.trim().to_string()
    } else {
      format!("{}（{}）", label.trim(), prev_role.trim())
    };
    sections.push(format!(
      "[上一步产出 · {}]\n{}",
      speaker,
      truncate_chars(text.trim(), PRIOR_OUTPUT_CHAR_LIMIT)
    ));
  }
  if !instruction.trim().is_empty() {
    sections.push(format!("[本步要求]\n{}", instruction.trim()));
  }
  let final_note = if step_index + 1 == total_steps {
    "请只输出本步最终成果，直接可被交付使用；不要复述流程说明。"
  } else {
    "请只输出本步成果，便于下一步直接接续；不要复述流程说明。"
  };
  sections.push(final_note.to_string());
  sections.join("\n\n")
}

/// 拼装互评汇总中「独立作答」成员的指令。
pub fn build_cross_review_answer_prompt(
  base_prompt: &str,
  role_title: &str,
  role_duty: &str,
  layer: GroupOrgLayer,
  instruction: &str,
) -> String {
  let mut sections: Vec<String> = Vec::new();
  let role = role_block(role_title, role_duty, layer);
  if !role.is_empty() {
    sections.push(format!(
      "你正在参与一场多 AI 互评协同，先独立作答，稍后会有裁判 AI 交叉核对。\n{}",
      role
    ));
  } else {
    sections.push("你正在参与一场多 AI 互评协同，先独立作答，稍后会有裁判 AI 交叉核对。".to_string());
  }
  sections.push(format!("[任务]
{}", base_prompt.trim()));
  if !instruction.trim().is_empty() {
    sections.push(format!("[本轮要求]
{}", instruction.trim()));
  }
  sections.push(
    "请独立给出完整作答与关键依据，不要猜测或复述其他成员的答案；也不要提及“候选”“汇总”等流程用语。"
      .to_string(),
  );
  sections.join("\n\n")
}

/// 拼装互评汇总中「裁判 AI」的指令。
pub fn build_cross_review_prompt(
  base_prompt: &str,
  judge_title: &str,
  judge_duty: &str,
  layer: GroupOrgLayer,
  instruction: &str,
  answers: &[(String, String, String)],
) -> String {
  let mut sections: Vec<String> = Vec::new();
  let role = role_block(judge_title, judge_duty, layer);
  if !role.is_empty() {
    sections.push(format!("你在这场多 AI 协同中负责交叉核对与整合结论。\n{}", role));
  } else {
    sections.push("你在这场多 AI 协同中负责交叉核对与整合结论。".to_string());
  }
  sections.push(format!("[原始任务]\n{}", base_prompt.trim()));
  let mut answer_block = String::new();
  for (idx, (name, role_title, text)) in answers.iter().enumerate() {
    let speaker = if role_title.trim().is_empty() {
      name.trim().to_string()
    } else {
      format!("{}（{}）", name.trim(), role_title.trim())
    };
    answer_block.push_str(&format!(
      "\n### 候选 {}. {}\n{}\n",
      idx + 1,
      speaker,
      truncate_chars(text.trim(), REVIEW_ANSWER_CHAR_LIMIT)
    ));
  }
  if answers.is_empty() {
    sections.push("[各方答案]\n（暂无可用答案）".to_string());
  } else {
    sections.push(format!("[各方答案]{answer_block}"));
  }
  sections.push(
    "[汇总要求]\n请交叉核对各方答案：指出一致结论、分歧点与各自错误，再整合成一份最终结论。\
     结构建议：1) 最终结论 2) 关键依据/取舍理由 3) 需要保留的分歧或风险 4) 下一步行动项。"
      .to_string(),
  );
  if !instruction.trim().is_empty() {
    sections.push(format!("[额外要求]\n{}", instruction.trim()));
  }
  sections.join("\n\n")
}

/// 找到第一个仍需执行的步骤（待执行或失败）。
pub fn first_actionable_step(steps: &[GroupOrchestrationStep]) -> Option<usize> {
  steps.iter().position(|s| {
    matches!(
      s.status,
      GroupOrchestrationStepStatus::Pending | GroupOrchestrationStepStatus::Failed
    )
  })
}

/// FNV-1a 64 位哈希，输出 16 位十六进制串；只用于本地比对，不是安全哈希。
pub fn fnv1a_hex(parts: &[&str]) -> String {
  let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
  for part in parts {
    for byte in part.as_bytes() {
      hash ^= u64::from(*byte);
      hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash ^= 0xff;
    hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
  }
  format!("{hash:016x}")
}

/// 步骤指纹：同一成员 + 同一岗位 + 同一指令视为同一个「敏感动作」。
pub fn step_fingerprint(step: &GroupOrchestrationStep) -> String {
  fnv1a_hex(&[
    step.member.provider_id.as_str(),
    step.member.uuid.as_str(),
    step.role_title.as_str(),
    step.label.as_str(),
    step.instruction.as_str(),
  ])
}

/// 判定一个步骤的风险等级（看显示名、岗位与指令）。
pub fn assess_step_risk(step: &GroupOrchestrationStep) -> RiskAssessment {
  risk_gate::classify_all(&[
    step.label.as_str(),
    step.role_title.as_str(),
    step.role_duty.as_str(),
    step.instruction.as_str(),
  ])
}

/// 把风险分级写入步骤；资金 / 删除类步骤要求逐次确认。
///
/// 只在尚未确认过时改成 `Required`，保留用户已经点过的确认结果。
pub fn enrich_step_risk(step: &mut GroupOrchestrationStep) {
  let assessment = assess_step_risk(step);
  step.risk_level = assessment.level;
  step.risk_terms = assessment.terms;
  if assessment.level.is_high_risk() && step.confirmation == StepConfirmation::NotRequired {
    step.confirmation = StepConfirmation::Required;
  }
}

/// 检查预算；超限时返回停机代码与说明。
pub fn budget_halt(run: &GroupOrchestrationRun, next_chars: usize) -> Option<(&'static str, String)> {
  let budget = &run.budget;
  if budget.max_step_runs > 0 && budget.step_runs >= budget.max_step_runs {
    return Some((
      "budget_steps",
      format!(
        "已执行 {} 次（单轮上限 {} 次）",
        budget.step_runs, budget.max_step_runs
      ),
    ));
  }
  if budget.max_total_chars > 0 {
    let next_total = budget
      .total_chars
      .saturating_add(u32::try_from(next_chars).unwrap_or(u32::MAX));
    if next_total > budget.max_total_chars {
      return Some((
        "budget_chars",
        format!(
          "累计输入 {} / 上限 {} 字",
          budget.total_chars, budget.max_total_chars
        ),
      ));
    }
  }
  None
}

/// 记一次执行消耗。
pub fn consume_budget(run: &mut GroupOrchestrationRun, chars: usize) {
  run.budget.step_runs = run.budget.step_runs.saturating_add(1);
  let chars = u32::try_from(chars).unwrap_or(u32::MAX);
  run.budget.total_chars = run.budget.total_chars.saturating_add(chars);
}

/// 记录一次执行结果；连续同样失败达到阈值时返回停机代码与说明。
pub fn record_step_result(
  run: &mut GroupOrchestrationRun,
  idx: usize,
  success: bool,
  error: &str,
) -> Option<(&'static str, String)> {
  let Some(step) = run.steps.get_mut(idx) else {
    return None;
  };
  if success {
    step.failure_fingerprint = None;
    step.failure_streak = 0;
    return None;
  }
  let fp = fnv1a_hex(&[error.trim()]);
  if step.failure_fingerprint.as_deref() == Some(fp.as_str()) {
    step.failure_streak = step.failure_streak.saturating_add(1);
  } else {
    step.failure_fingerprint = Some(fp);
    step.failure_streak = 1;
  }
  if step.failure_streak >= MAX_IDENTICAL_FAILURES {
    return Some((
      "stuck_loop",
      format!(
        "「{}」连续 {} 次相同失败，已停止自动重试",
        step.label, step.failure_streak
      ),
    ));
  }
  None
}

/// 本轮是否已经成功执行过同一个敏感动作。
pub fn completed_sensitive_record<'a>(
  run: &'a GroupOrchestrationRun,
  step: &GroupOrchestrationStep,
) -> Option<&'a CompletedSensitiveStep> {
  if !step.risk_level.requires_confirmation() {
    return None;
  }
  let fp = step_fingerprint(step);
  run
    .completed_sensitive_steps
    .iter()
    .find(|r| r.fingerprint == fp)
}

/// 成功执行后把敏感动作记入本轮，重复指纹只保留最新一条。
pub fn remember_sensitive_step(
  run: &mut GroupOrchestrationRun,
  step: &GroupOrchestrationStep,
  at_ms: u64,
) {
  if !step.risk_level.requires_confirmation() {
    return;
  }
  let fp = step_fingerprint(step);
  run.completed_sensitive_steps.retain(|r| r.fingerprint != fp);
  run.completed_sensitive_steps.push(CompletedSensitiveStep {
    step_id: step.id.clone(),
    fingerprint: fp,
    level: step.risk_level,
    label: step.label.clone(),
    at_ms,
  });
  if run.completed_sensitive_steps.len() > MAX_SENSITIVE_RECORDS {
    let excess = run.completed_sensitive_steps.len() - MAX_SENSITIVE_RECORDS;
    run.completed_sensitive_steps.drain(0..excess);
  }
}

/// 执行前检查：高风险步骤是否还缺用户确认，或敏感动作是否会被静默重放。
///
/// 返回 `Some(说明)` 时不得执行，调用方应把本步标记为等待确认并暂停整轮。
pub fn confirmation_blocker(run: &GroupOrchestrationRun, step: &GroupOrchestrationStep) -> Option<String> {
  if step.confirmation == StepConfirmation::Required {
    return Some(format!(
      "「{}」属于{}操作，需要你逐次确认后才会执行。",
      step.label,
      step.risk_level.label_zh()
    ));
  }
  if step.confirmation == StepConfirmation::Confirmed {
    return None;
  }
  if let Some(record) = completed_sensitive_record(run, step) {
    return Some(format!(
      "「{}」本轮已成功执行过一次（{}），再次执行前需要你的确认，以免重复发送 / 扣费。",
      step.label,
      record.level.label_zh()
    ));
  }
  None
}

/// 所有步骤都已完成（或跳过）时返回真。
pub fn all_steps_settled(steps: &[GroupOrchestrationStep]) -> bool {
  !steps.is_empty()
    && steps.iter().all(|s| {
      matches!(
        s.status,
        GroupOrchestrationStepStatus::Done | GroupOrchestrationStepStatus::Skipped
      )
    })
  }

#[cfg(test)]
mod tests {
  use super::*;
  use crate::risk_gate::RiskLevel;
  use crate::storage::{AccountKey, GroupOrchestrationKind};
  use crate::providers::ProviderId;

  fn key(uuid: &str) -> AccountKey {
    AccountKey {
      provider_id: ProviderId::api(),
      uuid: uuid.to_string(),
    }
  }

  fn step(index: usize, status: GroupOrchestrationStepStatus) -> GroupOrchestrationStep {
    GroupOrchestrationStep {
      id: format!("s{index}"),
      label: format!("步骤{index}"),
      role_title: "产品经理".to_string(),
      role_duty: "拆解需求".to_string(),
      layer: GroupOrgLayer::Exec,
      member: key("550e8400-e29b-41d4-a716-446655440000"),
      instruction: format!("指令{index}"),
      message_id: format!("m{index}"),
      status,
      output: String::new(),
      error: None,
      started_at_ms: None,
      duration_ms: None,
      risk_level: RiskLevel::Safe,
      risk_terms: Vec::new(),
      confirmation: StepConfirmation::NotRequired,
      attempt_count: 0,
      failure_fingerprint: None,
      failure_streak: 0,
    }
  }

  #[test]
  fn default_presets_cover_company_layers() {
    let presets = default_role_presets();
    assert_eq!(presets.len(), 6);
    assert!(presets.iter().any(|p| p.layer == GroupOrgLayer::Lead));
    assert!(presets.iter().any(|p| p.layer == GroupOrgLayer::Review));
    assert!(presets.iter().any(|p| p.title.contains("产品经理")));
  }

  #[test]
  fn sanitize_presets_seeds_and_dedupes() {
    let empty = sanitize_role_presets(Vec::new(), true).unwrap();
    assert_eq!(empty.len(), 6);
    let kept_empty = sanitize_role_presets(Vec::new(), false).unwrap();
    assert!(kept_empty.is_empty());

    let input = vec![
      GroupRolePreset {
        id: "a".to_string(),
        title: "  产品经理  ".to_string(),
        duty: "  拆解需求  ".to_string(),
        layer: GroupOrgLayer::Exec,
      },
      GroupRolePreset {
        id: "a".to_string(),
        title: "产品经理".to_string(),
        duty: String::new(),
        layer: GroupOrgLayer::Lead,
      },
      GroupRolePreset {
        id: "b".to_string(),
        title: "  ".to_string(),
        duty: "x".to_string(),
        layer: GroupOrgLayer::Exec,
      },
    ];
    let out = sanitize_role_presets(input, false).unwrap();
    assert_eq!(out.len(), 1);
    assert_eq!(out[0].title, "产品经理");
    assert_eq!(out[0].duty, "拆解需求");
  }

  #[test]
  fn sanitize_templates_drops_empty_steps() {
    let template = GroupOrgTemplate {
      id: "t".to_string(),
      name: "立项评审会".to_string(),
      description: "描述".to_string(),
      kind: GroupOrchestrationKind::Pipeline,
      steps: vec![
        GroupOrgTemplateStep {
          label: "需求拆解".to_string(),
          role_title: "产品经理".to_string(),
          role_duty: String::new(),
          layer: GroupOrgLayer::Exec,
          instruction: "拆解".to_string(),
          member: None,
        },
        GroupOrgTemplateStep {
          label: String::new(),
          role_title: String::new(),
          role_duty: String::new(),
          layer: GroupOrgLayer::Exec,
          instruction: "   ".to_string(),
          member: None,
        },
      ],
      created_at_ms: 1,
    };
    let out = sanitize_org_templates(vec![template]).unwrap();
    assert_eq!(out.len(), 1);
    assert_eq!(out[0].steps.len(), 1);
  }

  #[test]
  fn role_block_contains_title_and_duty() {
    let block = role_block("风控质检 / 审校挑刺", "逐条挑错", GroupOrgLayer::Review);
    assert!(block.contains("风控质检 / 审校挑刺"));
    assert!(block.contains("审核层"));
    assert!(block.contains("逐条挑错"));
    assert!(role_block("", "", GroupOrgLayer::Exec).is_empty());
  }

  #[test]
  fn pipeline_prompt_carries_previous_output_and_instruction() {
    let prior = vec![(
      "需求拆解".to_string(),
      "产品经理".to_string(),
      "这是上一步的产出".to_string(),
    )];
    let prompt = build_pipeline_step_prompt(
      "做一个登山 App",
      "技术架构",
      "给出技术方案",
      GroupOrgLayer::Exec,
      "评估实现成本",
      &prior,
      1,
      3,
    );
    assert!(prompt.contains("第 2/3 步"));
    assert!(prompt.contains("【公司岗位】技术架构"));
    assert!(prompt.contains("这是上一步的产出"));
    assert!(prompt.contains("评估实现成本"));
    assert!(prompt.contains("做一个登山 App"));
    assert!(!prompt.contains("最终成果"));
  }

  #[test]
  fn pipeline_prompt_marks_final_step() {
    let prompt = build_pipeline_step_prompt(
      "任务",
      "CEO",
      "拍板",
      GroupOrgLayer::Lead,
      "给出结论",
      &[],
      2,
      3,
    );
    assert!(prompt.contains("最终成果"));
    assert!(prompt.contains("决策层"));
  }

  #[test]
  fn cross_review_prompt_lists_all_answers() {
    let answers = vec![
      ("Alice".to_string(), "产品经理".to_string(), "答案甲".to_string()),
      ("Bob".to_string(), "技术架构".to_string(), "答案乙".to_string()),
    ];
    let prompt = build_cross_review_prompt(
      "任务目标",
      "CEO / 决策汇总",
      "拍板",
      GroupOrgLayer::Lead,
      "",
      &answers,
    );
    assert!(prompt.contains("候选 1. Alice（产品经理）"));
    assert!(prompt.contains("答案乙"));
    assert!(prompt.contains("交叉核对"));
  }

  #[test]
  fn step_progress_helpers_scan_statuses() {
    let steps = vec![
      step(1, GroupOrchestrationStepStatus::Done),
      step(2, GroupOrchestrationStepStatus::Failed),
      step(3, GroupOrchestrationStepStatus::Pending),
    ];
    assert_eq!(first_actionable_step(&steps), Some(1));
    assert!(!all_steps_settled(&steps));
    let done: Vec<_> = steps
      .iter()
      .map(|s| GroupOrchestrationStep {
        status: GroupOrchestrationStepStatus::Done,
        ..s.clone()
      })
      .collect();
    assert!(all_steps_settled(&done));
    assert_eq!(first_actionable_step(&done), None);
  }

  fn run_with_steps(steps: Vec<GroupOrchestrationStep>) -> GroupOrchestrationRun {
    GroupOrchestrationRun {
      id: "run1".to_string(),
      kind: GroupOrchestrationKind::Pipeline,
      title: "测试".to_string(),
      prompt: "任务".to_string(),
      status: crate::storage::GroupOrchestrationRunStatus::Running,
      steps,
      judge_step_id: None,
      conclusion: String::new(),
      user_msg_id: "u1".to_string(),
      template_name: None,
      created_at_ms: 1,
      updated_at_ms: 1,
      budget: crate::storage::RunBudgetState::default(),
      completed_sensitive_steps: Vec::new(),
      halt_code: None,
      halt_detail: None,
    }
  }

  #[test]
  fn budget_halts_after_step_cap() {
    let mut run = run_with_steps(vec![step(1, GroupOrchestrationStepStatus::Pending)]);
    run.budget.max_step_runs = 2;
    run.budget.step_runs = 2;
    let halt = budget_halt(&run, 10).expect("should halt");
    assert_eq!(halt.0, "budget_steps");
    run.budget.step_runs = 1;
    assert!(budget_halt(&run, 10).is_none());
  }

  #[test]
  fn budget_halts_when_character_cap_would_be_exceeded() {
    let mut run = run_with_steps(vec![step(1, GroupOrchestrationStepStatus::Pending)]);
    run.budget.max_total_chars = 100;
    run.budget.total_chars = 95;
    let halt = budget_halt(&run, 10).expect("should halt");
    assert_eq!(halt.0, "budget_chars");
    assert!(budget_halt(&run, 5).is_none());
  }

  #[test]
  fn consume_budget_counts_runs_and_characters() {
    let mut run = run_with_steps(vec![step(1, GroupOrchestrationStepStatus::Pending)]);
    consume_budget(&mut run, 1_234);
    consume_budget(&mut run, 66);
    assert_eq!(run.budget.step_runs, 2);
    assert_eq!(run.budget.total_chars, 1_300);
  }

  #[test]
  fn identical_failures_trigger_stuck_loop() {
    let mut run = run_with_steps(vec![step(1, GroupOrchestrationStepStatus::Pending)]);
    assert!(record_step_result(&mut run, 0, false, "timeout").is_none());
    assert!(record_step_result(&mut run, 0, false, "timeout").is_none());
    let halt = record_step_result(&mut run, 0, false, "timeout").expect("stuck");
    assert_eq!(halt.0, "stuck_loop");
    // 不同的错误重新计数；成功会清零。
    let mut run = run_with_steps(vec![step(1, GroupOrchestrationStepStatus::Pending)]);
    assert!(record_step_result(&mut run, 0, false, "e1").is_none());
    assert!(record_step_result(&mut run, 0, false, "e2").is_none());
    assert!(record_step_result(&mut run, 0, true, "").is_none());
    assert_eq!(run.steps[0].failure_streak, 0);
    assert!(run.steps[0].failure_fingerprint.is_none());
  }

  #[test]
  fn high_risk_steps_require_confirmation() {
    let mut s = step(1, GroupOrchestrationStepStatus::Pending);
    s.instruction = "确认支付 ¥199 并删除旧订单".to_string();
    enrich_step_risk(&mut s);
    assert_eq!(s.risk_level, RiskLevel::Money);
    assert_eq!(s.confirmation, StepConfirmation::Required);

    let mut safe = step(2, GroupOrchestrationStepStatus::Pending);
    safe.instruction = "整理会议纪要".to_string();
    enrich_step_risk(&mut safe);
    assert_eq!(safe.risk_level, RiskLevel::Safe);
    assert_eq!(safe.confirmation, StepConfirmation::NotRequired);
  }

  #[test]
  fn confirmation_blocker_covers_required_and_replay() {
    let mut s = step(1, GroupOrchestrationStepStatus::Pending);
    s.instruction = "发送周报给客户".to_string();
    enrich_step_risk(&mut s);
    assert_eq!(s.risk_level, RiskLevel::Outbound);
    assert_eq!(s.confirmation, StepConfirmation::NotRequired);
    let mut run = run_with_steps(vec![s.clone()]);
    assert!(confirmation_blocker(&run, &run.steps[0]).is_none());
    remember_sensitive_step(&mut run, &s, 10);
    assert_eq!(run.completed_sensitive_steps.len(), 1);
    let blocker = confirmation_blocker(&run, &run.steps[0]).expect("replay blocker");
    assert!(blocker.contains("已成功执行过"));
    // 用户确认后放行。
    run.steps[0].confirmation = StepConfirmation::Confirmed;
    assert!(confirmation_blocker(&run, &run.steps[0]).is_none());
  }

  #[test]
  fn sensitive_records_dedupe_by_fingerprint() {
    let mut s = step(1, GroupOrchestrationStepStatus::Pending);
    s.instruction = "删除账号".to_string();
    enrich_step_risk(&mut s);
    let mut run = run_with_steps(vec![s.clone()]);
    remember_sensitive_step(&mut run, &s, 1);
    remember_sensitive_step(&mut run, &s, 2);
    assert_eq!(run.completed_sensitive_steps.len(), 1);
    assert_eq!(run.completed_sensitive_steps[0].at_ms, 2);
    assert_eq!(run.completed_sensitive_steps[0].level, RiskLevel::Destructive);
  }

  #[test]
  fn truncation_applies_to_long_prior_output() {
    let long = "字".repeat(PRIOR_OUTPUT_CHAR_LIMIT + 10);
    let prior = vec![("步骤".to_string(), String::new(), long)];
    let prompt = build_pipeline_step_prompt("任务", "", "", GroupOrgLayer::Exec, "", &prior, 1, 2);
    assert!(prompt.contains("已截断"));
  }
}
