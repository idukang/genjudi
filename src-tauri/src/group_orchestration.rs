//! 多 AI 协同编排的纯逻辑：公司岗位预设、组织模板清洗、角色提示词拼装与状态推进。
//!
//! 该模块不依赖 Tauri 运行时，便于单元测试；实际的成员调用与会话调度在
//! `session_manager.rs` 中完成。

use crate::storage::{
  GroupOrgLayer, GroupOrgTemplate, GroupOrgTemplateStep, GroupOrchestrationStep,
  GroupOrchestrationStepStatus, GroupRolePreset,
};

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

  #[test]
  fn truncation_applies_to_long_prior_output() {
    let long = "字".repeat(PRIOR_OUTPUT_CHAR_LIMIT + 10);
    let prior = vec![("步骤".to_string(), String::new(), long)];
    let prompt = build_pipeline_step_prompt("任务", "", "", GroupOrgLayer::Exec, "", &prior, 1, 2);
    assert!(prompt.contains("已截断"));
  }
}
