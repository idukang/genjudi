use crate::providers::ProviderId;
use crate::risk_gate::RiskLevel;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, HashSet};
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};
use uuid::Uuid;

pub const STORE_VERSION: u32 = 2;

fn default_true() -> bool {
  true
}

fn default_relay_hops() -> u8 {
  2
}

fn default_max_agent_hops() -> u32 {
  crate::group_delta::DEFAULT_MAX_AGENT_HOPS
}

fn default_silent_sync_interval_mins() -> u16 {
  15
}

fn default_webdav_filename() -> String {
  "genjudi-sync.genjudi".to_string()
}

fn default_auto_push_interval_mins() -> u16 {
  10
}

/// 云同步配置（WebDAV / 私有 Gist / 自建 Cloudflare 槽位 / 自定义 HTTP）。
/// 凭据只保存在本机应用数据目录里的 store 文件内，不上传、不外发；
/// 同步包本身在本地加密后才写入云端。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CloudSyncProvider {
  #[default]
  Webdav,
  Http,
  Cloudflare,
  GithubGist,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WebDavConfig {
  #[serde(default)]
  pub provider: CloudSyncProvider,
  #[serde(default)]
  pub url: String,
  #[serde(default)]
  pub username: String,
  #[serde(default)]
  pub password: String,
  #[serde(default = "default_webdav_filename")]
  pub filename: String,
  #[serde(default)]
  pub auth_header_name: String,
  #[serde(default)]
  pub auth_token: String,
  #[serde(default)]
  pub gist_id: String,
  #[serde(default)]
  pub slot_id: String,
  #[serde(default)]
  pub auto_sync_enabled: bool,
  #[serde(default = "default_true")]
  pub auto_pull_on_startup: bool,
  #[serde(default = "default_true")]
  pub auto_push_on_auth: bool,
  #[serde(default = "default_true")]
  pub auto_pull_on_resume: bool,
  #[serde(default = "default_auto_push_interval_mins")]
  pub auto_push_interval_mins: u16,
  #[serde(default)]
  pub auto_include_proxy: bool,
  #[serde(default)]
  pub sync_passphrase: String,
  #[serde(default)]
  pub last_sync_at_ms: u64,
  #[serde(default)]
  pub last_remote_exported_at_ms: u64,
  #[serde(default)]
  pub last_sync_status: String,
}

impl Default for WebDavConfig {
  fn default() -> Self {
    Self {
      provider: CloudSyncProvider::Webdav,
      url: String::new(),
      username: String::new(),
      password: String::new(),
      filename: default_webdav_filename(),
      auth_header_name: String::new(),
      auth_token: String::new(),
      gist_id: String::new(),
      slot_id: "default".to_string(),
      auto_sync_enabled: false,
      auto_pull_on_startup: true,
      auto_push_on_auth: true,
      auto_pull_on_resume: true,
      auto_push_interval_mins: default_auto_push_interval_mins(),
      auto_include_proxy: false,
      sync_passphrase: String::new(),
      last_sync_at_ms: 0,
      last_remote_exported_at_ms: 0,
      last_sync_status: String::new(),
    }
  }
}

pub fn default_global_shortcut() -> String {
  #[cfg(target_os = "macos")]
  {
    "CommandOrControl+Shift+M".to_string()
  }
  #[cfg(not(target_os = "macos"))]
  {
    "CommandOrControl+Shift+M".to_string()
  }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RelayProxyConfig {
  #[serde(default)]
  pub enabled: bool,
  #[serde(default)]
  pub pool_id: Option<String>,
  #[serde(default)]
  pub node_id: Option<String>,
  #[serde(default)]
  pub manual_url: Option<String>,
  #[serde(default = "default_true")]
  pub bypass_tun: bool,
}

impl Default for RelayProxyConfig {
  fn default() -> Self {
    Self {
      enabled: false,
      pool_id: None,
      node_id: None,
      manual_url: None,
      bypass_tun: true,
    }
  }
}

pub const VALID_REPLY_SOUND_PRESETS: &[&str] = &["crystal", "pop", "marimba", "piano"];

pub fn normalize_reply_sound_preset(raw: &str) -> String {
  let normalized = raw.trim().to_ascii_lowercase();
  if VALID_REPLY_SOUND_PRESETS.contains(&normalized.as_str()) {
    normalized
  } else {
    "crystal".to_string()
  }
}

fn default_reply_sound_preset() -> String {
  "crystal".to_string()
}

pub const MIN_UI_ZOOM_PERCENT: u16 = 70;
pub const MAX_UI_ZOOM_PERCENT: u16 = 150;

pub fn normalize_ui_zoom_percent(raw: u16) -> u16 {
  raw.clamp(MIN_UI_ZOOM_PERCENT, MAX_UI_ZOOM_PERCENT)
}

fn default_ui_zoom_percent() -> u16 {
  100
}

fn default_reply_sound_volume() -> u8 {
  85
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppSettings {
  #[serde(default = "default_true")]
  pub minimize_to_tray: bool,
  #[serde(default = "default_global_shortcut")]
  pub global_shortcut: String,
  #[serde(default = "default_ui_zoom_percent")]
  pub ui_zoom_percent: u16,
  #[serde(default)]
  pub auto_approve: bool,
  #[serde(default)]
  pub isolate_same_proxy_keep_alive: bool,
  #[serde(default = "default_silent_sync_interval_mins")]
  pub silent_sync_interval_mins: u16,
  #[serde(default = "default_true")]
  pub enable_protocol_transport: bool,
  #[serde(default = "default_true")]
  pub reply_notification_enabled: bool,
  #[serde(default = "default_true")]
  pub reply_sound_enabled: bool,
  #[serde(default = "default_reply_sound_preset")]
  pub reply_sound_preset: String,
  #[serde(default = "default_reply_sound_volume")]
  pub reply_sound_volume: u8,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub reply_sound_custom_name: Option<String>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub reply_sound_custom_data_url: Option<String>,
  #[serde(default)]
  pub notify_only_when_background: bool,
  #[serde(default)]
  pub relay_proxy: RelayProxyConfig,
  #[serde(default)]
  pub webdav: WebDavConfig,
}

impl Default for AppSettings {
  fn default() -> Self {
    Self {
      minimize_to_tray: true,
      global_shortcut: default_global_shortcut(),
      ui_zoom_percent: default_ui_zoom_percent(),
      auto_approve: false,
      isolate_same_proxy_keep_alive: false,
      silent_sync_interval_mins: default_silent_sync_interval_mins(),
      enable_protocol_transport: true,
      reply_notification_enabled: true,
      reply_sound_enabled: true,
      reply_sound_preset: default_reply_sound_preset(),
      reply_sound_volume: default_reply_sound_volume(),
      reply_sound_custom_name: None,
      reply_sound_custom_data_url: None,
      notify_only_when_background: false,
      relay_proxy: RelayProxyConfig::default(),
      webdav: WebDavConfig::default(),
    }
  }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountKey {
  pub provider_id: ProviderId,
  pub uuid: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct QuotaDetail {
  #[serde(default)]
  pub plan_label: String,
  #[serde(default)]
  pub plan_value: String,
  #[serde(default)]
  pub plan_subtext: Option<String>,
  #[serde(default)]
  pub plan_used_percent: Option<u8>,
  #[serde(default)]
  pub extra_label: Option<String>,
  #[serde(default)]
  pub extra_value: Option<String>,
  #[serde(default)]
  pub extra_subtext: Option<String>,
  #[serde(default)]
  pub extra_used_percent: Option<u8>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum AuthState {
  #[default]
  Unknown,
  Authenticated,
  LoggedOut,
}

fn default_sub_node_enabled() -> bool {
  true
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SubscriptionNode {
  pub id: String,
  pub name: String,
  pub protocol: String,
  pub server: String,
  pub port: u16,
  pub outbound: serde_json::Value,
  #[serde(default = "default_sub_node_enabled")]
  pub enabled: bool,
}

fn default_proxy_pool_bypass_tun() -> bool {
  true
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProxyPool {
  pub id: String,
  pub name: String,
  #[serde(default)]
  pub proxies: Vec<String>,
  #[serde(default)]
  pub timezone: Option<String>,
  #[serde(default)]
  pub subscription_url: Option<String>,
  #[serde(default)]
  pub node_filter: Option<String>,
  #[serde(default)]
  pub subscription_nodes: Vec<SubscriptionNode>,
  #[serde(default)]
  pub subscription_updated_at_ms: Option<u64>,
  #[serde(default = "default_proxy_pool_bypass_tun")]
  pub bypass_tun: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CueAgentProfile {
  pub agent_uid: String,
  pub session_uid: String,
  pub name: String,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub description: Option<String>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub avatar_url: Option<String>,
  #[serde(default)]
  pub is_manus: bool,
  #[serde(default)]
  pub is_custom: bool,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub role_prompt: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountRecord {
  pub provider_id: ProviderId,
  pub uuid: String,
  pub alias: String,
  pub created_at_ms: u64,
  #[serde(default)]
  pub auto_alias: bool,
  #[serde(default)]
  pub proxy_url: Option<String>,
  #[serde(default)]
  pub proxy_via_relay: bool,
  #[serde(default)]
  pub proxy_pool_id: Option<String>,
  #[serde(default)]
  pub proxy_pool_node_id: Option<String>,
  #[serde(default)]
  pub timezone: Option<String>,
  #[serde(default)]
  pub avatar_url: Option<String>,
  #[serde(default)]
  pub quota_text: Option<String>,
  #[serde(default)]
  pub quota_percent: Option<u8>,
  #[serde(default)]
  pub quota_detail: Option<QuotaDetail>,
  #[serde(default)]
  pub auth_state: AuthState,
  #[serde(default)]
  pub auth_updated_at_ms: u64,
  #[serde(default)]
  pub cookie_expires_at_ms: Option<u64>,
  #[serde(default)]
  pub cookie_session_only: bool,
  #[serde(default)]
  pub lightweight_chat: bool,
  #[serde(default, skip_serializing_if = "Vec::is_empty")]
  pub cue_agents: Vec<CueAgentProfile>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub active_cue_agent_uid: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConflictItem {
  pub uuid: String,
  pub providers: Vec<ProviderId>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GroupReplyStatus {
  Queued,
  Sending,
  Streaming,
  WaitingApproval,
  #[default]
  Done,
  NeedsAuth,
  Error,
}

impl GroupReplyStatus {
  /// 日志里用的短代码（`grep` 友好、不含空格）。
  pub fn code(self) -> &'static str {
    match self {
      GroupReplyStatus::Queued => "queued",
      GroupReplyStatus::Sending => "sending",
      GroupReplyStatus::Streaming => "streaming",
      GroupReplyStatus::WaitingApproval => "waiting",
      GroupReplyStatus::Done => "done",
      GroupReplyStatus::NeedsAuth => "needs_auth",
      GroupReplyStatus::Error => "error",
    }
  }
}

impl GroupWorkflowMode {
  pub fn code(self) -> &'static str {
    match self {
      GroupWorkflowMode::Parallel => "parallel",
      GroupWorkflowMode::A2aRelay => "a2a",
      GroupWorkflowMode::Review => "review",
      _ => "other",
    }
  }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GroupSharedSkill {
  pub id: String,
  pub name: String,
  #[serde(default)]
  pub description: String,
  #[serde(default)]
  pub content: String,
  #[serde(default = "default_true")]
  pub enabled: bool,
}

/// 组织层级：执行层 → 审核/质检层 → 决策汇总层。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GroupOrgLayer {
  #[default]
  Exec,
  Review,
  Lead,
}

impl GroupOrgLayer {
  pub fn as_str(&self) -> &'static str {
    match self {
      GroupOrgLayer::Exec => "exec",
      GroupOrgLayer::Review => "review",
      GroupOrgLayer::Lead => "lead",
    }
  }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GroupMemberRole {
  pub member: AccountKey,
  #[serde(default)]
  pub role: String,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub cue_agent_uid: Option<String>,
  /// 公司构架式岗位（如「产品经理」），为空时回退到 role 作为岗位名。
  #[serde(default, skip_serializing_if = "String::is_empty")]
  pub title: String,
  /// 该岗位的职责说明，会注入给对应 AI 的系统提示。
  #[serde(default, skip_serializing_if = "String::is_empty")]
  pub duty: String,
  /// 所属层级，用于协同视图按「执行 → 审核 → 决策」分层展示。
  #[serde(default)]
  pub layer: GroupOrgLayer,
}

/// 可复用的公司岗位预设（保存在本地配置，可跨群聊复用）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GroupRolePreset {
  pub id: String,
  pub title: String,
  #[serde(default)]
  pub duty: String,
  #[serde(default)]
  pub layer: GroupOrgLayer,
}

/// 组织模板中的一步：岗位 + 步骤指令（可带已绑定的成员）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GroupOrgTemplateStep {
  #[serde(default)]
  pub label: String,
  #[serde(default)]
  pub role_title: String,
  #[serde(default)]
  pub role_duty: String,
  #[serde(default)]
  pub layer: GroupOrgLayer,
  #[serde(default)]
  pub instruction: String,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub member: Option<AccountKey>,
}

/// 用户保存的「AI 公司团队」协同模板。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GroupOrgTemplate {
  pub id: String,
  pub name: String,
  #[serde(default)]
  pub description: String,
  #[serde(default)]
  pub kind: GroupOrchestrationKind,
  #[serde(default)]
  pub steps: Vec<GroupOrgTemplateStep>,
  #[serde(default)]
  pub created_at_ms: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GroupWorkflowMode {
  #[default]
  Parallel,
  Review,
  A2aRelay,
  Pipeline,
  CrossReview,
}

/// 协同编排类型：接力流水线 / 互评汇总。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GroupOrchestrationKind {
  #[default]
  Pipeline,
  CrossReview,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GroupOrchestrationRunStatus {
  #[default]
  Running,
  Paused,
  Done,
  Failed,
  Cancelled,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GroupOrchestrationStepStatus {
  #[default]
  Pending,
  Running,
  Waiting, // 互评汇总中等待同层其他成员
  /// 高风险步骤等待用户逐次确认（资金 / 删除类，或重放已成功的敏感动作）。
  AwaitingConfirmation,
  Done,
  Failed,
  Skipped,
}

/// 单步确认状态：资金 / 删除类步骤每次执行都要重新确认。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StepConfirmation {
  #[default]
  NotRequired,
  Required,
  Confirmed,
}

/// 单次协同的执行预算：防止重试 / 继续导致无限重放。
pub const DEFAULT_MAX_STEP_RUNS: u32 = 30;
pub const DEFAULT_MAX_TOTAL_CHARS: u32 = 400_000;

fn default_run_max_step_runs() -> u32 {
  DEFAULT_MAX_STEP_RUNS
}

fn default_run_max_total_chars() -> u32 {
  DEFAULT_MAX_TOTAL_CHARS
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RunBudgetState {
  #[serde(default = "default_run_max_step_runs")]
  pub max_step_runs: u32,
  #[serde(default = "default_run_max_total_chars")]
  pub max_total_chars: u32,
  #[serde(default)]
  pub step_runs: u32,
  #[serde(default)]
  pub total_chars: u32,
}

impl Default for RunBudgetState {
  fn default() -> Self {
    Self {
      max_step_runs: DEFAULT_MAX_STEP_RUNS,
      max_total_chars: DEFAULT_MAX_TOTAL_CHARS,
      step_runs: 0,
      total_chars: 0,
    }
  }
}

/// 本轮已成功的敏感动作记录：重试 / 继续时用于防止静默重放。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CompletedSensitiveStep {
  pub step_id: String,
  pub fingerprint: String,
  pub level: RiskLevel,
  #[serde(default)]
  pub label: String,
  #[serde(default)]
  pub at_ms: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GroupOrchestrationStep {
  pub id: String,
  #[serde(default)]
  pub label: String,
  #[serde(default)]
  pub role_title: String,
  #[serde(default)]
  pub role_duty: String,
  #[serde(default)]
  pub layer: GroupOrgLayer,
  pub member: AccountKey,
  #[serde(default)]
  pub instruction: String,
  #[serde(default)]
  pub message_id: String,
  #[serde(default)]
  pub status: GroupOrchestrationStepStatus,
  #[serde(default, skip_serializing_if = "String::is_empty")]
  pub output: String,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub error: Option<String>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub started_at_ms: Option<u64>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub duration_ms: Option<u64>,
  /// 本步风险分级（由指令 / 岗位职责判定）。
  #[serde(default)]
  pub risk_level: RiskLevel,
  #[serde(default, skip_serializing_if = "Vec::is_empty")]
  pub risk_terms: Vec<String>,
  /// 是否需要用户逐次确认后才能执行。
  #[serde(default)]
  pub confirmation: StepConfirmation,
  /// 本步已执行次数（含重试）。
  #[serde(default)]
  pub attempt_count: u32,
  /// 上一次失败的指纹，用于识别「同样失败反复重试」的卡死循环。
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub failure_fingerprint: Option<String>,
  #[serde(default)]
  pub failure_streak: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GroupOrchestrationRun {
  pub id: String,
  pub kind: GroupOrchestrationKind,
  #[serde(default)]
  pub title: String,
  #[serde(default)]
  pub prompt: String,
  #[serde(default)]
  pub status: GroupOrchestrationRunStatus,
  #[serde(default)]
  pub steps: Vec<GroupOrchestrationStep>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub judge_step_id: Option<String>,
  #[serde(default, skip_serializing_if = "String::is_empty")]
  pub conclusion: String,
  #[serde(default)]
  pub user_msg_id: String,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub template_name: Option<String>,
  #[serde(default)]
  pub created_at_ms: u64,
  #[serde(default)]
  pub updated_at_ms: u64,
  /// 本轮执行预算与消耗。
  #[serde(default)]
  pub budget: RunBudgetState,
  /// 本轮已成功的敏感 / 对外动作，用于防止重试时静默重放。
  #[serde(default, skip_serializing_if = "Vec::is_empty")]
  pub completed_sensitive_steps: Vec<CompletedSensitiveStep>,
  /// 被保护性暂停的原因代码：budget_steps / budget_chars / stuck_loop / awaiting_confirmation。
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub halt_code: Option<String>,
  /// 停机原因的补充说明（数字、命中词等），界面直接展示。
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub halt_detail: Option<String>,
}

/// 前端发起的协同编排请求。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GroupOrchestrationRequest {
  #[serde(default)]
  pub kind: GroupOrchestrationKind,
  #[serde(default)]
  pub title: String,
  pub prompt: String,
  #[serde(default)]
  pub steps: Vec<GroupOrchestrationStepDraft>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub template_name: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GroupOrchestrationStepDraft {
  #[serde(default)]
  pub label: String,
  #[serde(default)]
  pub role_title: String,
  #[serde(default)]
  pub role_duty: String,
  #[serde(default)]
  pub layer: GroupOrgLayer,
  pub member: AccountKey,
  #[serde(default)]
  pub instruction: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GroupThreadBinding {
  pub member: AccountKey,
  pub thread_url: String,
  #[serde(default)]
  pub updated_at_ms: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExternalAgentKind {
  OpenaiApi,
  LocalCli,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExternalAgentRecord {
  pub id: String,
  pub kind: ExternalAgentKind,
  pub name: String,
  #[serde(default)]
  pub base_url: String,
  #[serde(default)]
  pub api_key: String,
  #[serde(default)]
  pub model: String,
  #[serde(default)]
  pub command: String,
  #[serde(default)]
  pub args: Vec<String>,
  #[serde(default)]
  pub workdir: Option<String>,
  #[serde(default)]
  pub created_at_ms: u64,
}

impl ExternalAgentRecord {
  pub fn account_key(&self) -> AccountKey {
    AccountKey {
      provider_id: match self.kind {
        ExternalAgentKind::OpenaiApi => ProviderId::api(),
        ExternalAgentKind::LocalCli => ProviderId::cli(),
      },
      uuid: self.id.clone(),
    }
  }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GroupMediaAttachment {
  pub kind: String,
  pub url: String,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub mime_type: Option<String>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub name: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DirectApprovalOption {
  pub label: String,
  pub decision: String,
  #[serde(default)]
  pub destructive: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DirectApprovalRequest {
  pub provider: String,
  pub approval_id: String,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub conversation_id: Option<String>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub dispatch_id: Option<String>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub display_hint: Option<String>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub message_revision: Option<i64>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub allow_always_scope: Option<String>,
  pub summary: String,
  #[serde(default)]
  pub options: Vec<DirectApprovalOption>,
  /// 授权请求发出时间（毫秒）；超时未处理按默认拒绝。
  #[serde(default)]
  pub requested_at_ms: u64,
  /// 风险分级，见 `risk_gate`。
  #[serde(default)]
  pub risk_level: RiskLevel,
  /// 命中的风险词，供界面提示。
  #[serde(default, skip_serializing_if = "Vec::is_empty")]
  pub risk_terms: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GroupChatMessage {
  pub id: String,
  pub role: String,
  #[serde(default)]
  pub sender: Option<AccountKey>,
  #[serde(default)]
  pub sender_name: String,
  #[serde(default)]
  pub content: String,
  #[serde(default)]
  pub created_at_ms: u64,
  #[serde(default)]
  pub status: GroupReplyStatus,
  #[serde(default)]
  pub targets: Vec<AccountKey>,
  #[serde(default)]
  pub error: Option<String>,
  #[serde(default)]
  pub stage_label: Option<String>,
  #[serde(default)]
  pub hop_depth: u8,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub auto_routed_channel: Option<String>,
  #[serde(default, skip_serializing_if = "Vec::is_empty")]
  pub media: Vec<GroupMediaAttachment>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub pending_approval: Option<DirectApprovalRequest>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub remote_id: Option<String>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub started_at_ms: Option<u64>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub duration_ms: Option<u64>,
  /// 并行对比中被用户采纳为该轮结论的回复。
  #[serde(default)]
  pub adopted: bool,
}

/// 群聊成员的投递游标：记录它上次被唤醒时已经看到的最新消息。
///
/// `last_delivered_msg_id` 指向群聊 `messages` 里的一条消息 id；消息被裁剪或不存在时
/// 视为没有游标（下一次唤醒按最近窗口投递）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GroupMemberCursor {
  pub member: AccountKey,
  #[serde(default)]
  pub last_delivered_msg_id: String,
  #[serde(default)]
  pub updated_at_ms: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GroupChatRecord {
  pub id: String,
  pub name: String,
  #[serde(default)]
  pub members: Vec<AccountKey>,
  #[serde(default)]
  pub created_at_ms: u64,
  #[serde(default)]
  pub messages: Vec<GroupChatMessage>,
  #[serde(default)]
  pub shared_context: String,
  #[serde(default)]
  pub shared_skills: Vec<GroupSharedSkill>,
  #[serde(default)]
  pub member_roles: Vec<GroupMemberRole>,
  #[serde(default)]
  pub workflow_mode: GroupWorkflowMode,
  #[serde(default = "default_relay_hops")]
  pub max_relay_hops: u8,
  /// 自动接力（agent → agent）的跳数上限；达上限后暂停自动接力并留下系统说明。
  #[serde(default = "default_max_agent_hops")]
  pub max_agent_hops: u32,
  /// 每个成员各自的增量投递游标。
  #[serde(default, skip_serializing_if = "Vec::is_empty")]
  pub member_cursors: Vec<GroupMemberCursor>,
  /// 跨 AI 交接包（纯规则生成）；非空时会在本群成员的回合里作为背景资料。
  #[serde(default, skip_serializing_if = "String::is_empty")]
  pub handoff_context: String,
  #[serde(default)]
  pub thread_bindings: Vec<GroupThreadBinding>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub orchestration: Option<GroupOrchestrationRun>,
}

impl GroupChatRecord {
  /// 静默回合：把只回了 `[[NO_REPLY]]` 的占位卡片从消息列表里抽掉，不留空气泡。
  pub fn drop_silent_reply(&mut self, msg_id: &str) -> bool {
    let before = self.messages.len();
    self.messages.retain(|m| m.id != msg_id);
    self.messages.len() != before
  }

  /// 该成员上次被唤醒时已经看到的最新消息 id。
  pub fn member_cursor(&self, member: &AccountKey) -> Option<&GroupMemberCursor> {
    self.member_cursors.iter().find(|c| &c.member == member)
  }

  /// 写入 / 更新成员投递游标（成员数有上限，不会无限增长）。
  pub fn set_member_cursor(&mut self, member: &AccountKey, msg_id: String, at_ms: u64) -> bool {
    if let Some(cur) = self.member_cursors.iter_mut().find(|c| &c.member == member) {
      let changed = cur.last_delivered_msg_id != msg_id;
      cur.last_delivered_msg_id = msg_id;
      cur.updated_at_ms = at_ms;
      return changed;
    }
    self.member_cursors.push(GroupMemberCursor {
      member: member.clone(),
      last_delivered_msg_id: msg_id,
      updated_at_ms: at_ms,
    });
    true
  }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DirectChatTopic {
  pub id: String,
  pub title: String,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub thread_url: Option<String>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub last_remote_event_id: Option<String>,
  #[serde(default)]
  pub updated_at_ms: u64,
  #[serde(default)]
  pub messages: Vec<GroupChatMessage>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PromptTemplate {
  pub id: String,
  pub shortcut: String,
  pub title: String,
  pub content: String,
}

pub fn default_prompt_templates() -> Vec<PromptTemplate> {
  vec![
    PromptTemplate {
      id: "builtin-sum".to_string(),
      shortcut: "sum".to_string(),
      title: "总结核心要点".to_string(),
      content: "请用条理清晰的分点方式总结以上内容的核心结论、关键数据与待办事项：\n".to_string(),
    },
    PromptTemplate {
      id: "builtin-tr".to_string(),
      shortcut: "tr".to_string(),
      title: "中英专业翻译".to_string(),
      content: "请将以下内容自然准确地翻译为简体中文（如原文已是中文则译为地道英文），保留专业术语：\n".to_string(),
    },
    PromptTemplate {
      id: "builtin-code".to_string(),
      shortcut: "code".to_string(),
      title: "代码审查与优化".to_string(),
      content: "请审查以下代码或报错信息，指出潜在 bug、性能隐患并给出直接可运行的修改方案：\n".to_string(),
    },
    PromptTemplate {
      id: "builtin-polish".to_string(),
      shortcut: "polish".to_string(),
      title: "润色与精简表达".to_string(),
      content: "请在不改变原意的前提下润色以下文案，使表达更简洁、专业且重点突出：\n".to_string(),
    },
  ]
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CustomProviderRecord {
  pub id: ProviderId,
  pub name: String,
  pub entry_url: String,
  #[serde(default)]
  pub extra_hosts: Vec<String>,
  #[serde(default)]
  pub created_at_ms: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CueDirectChatRecord {
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub provider_id: Option<ProviderId>,
  pub account_uuid: String,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub thread_url: Option<String>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub last_remote_event_id: Option<String>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub active_topic_id: Option<String>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub active_topic_title: Option<String>,
  #[serde(default, skip_serializing_if = "Vec::is_empty")]
  pub archived_topics: Vec<DirectChatTopic>,
  #[serde(default)]
  pub messages: Vec<GroupChatMessage>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountsStoreFile {
  pub version: u32,
  pub accounts: Vec<AccountRecord>,
  pub last_committed: Option<AccountKey>,
  pub pending_cleanup: Vec<AccountKey>,
  #[serde(default)]
  pub group_chats: Vec<GroupChatRecord>,
  #[serde(default)]
  pub external_agents: Vec<ExternalAgentRecord>,
  #[serde(default)]
  pub cue_direct_chats: Vec<CueDirectChatRecord>,
  #[serde(default)]
  pub proxy_pools: Vec<ProxyPool>,
  #[serde(default)]
  pub custom_providers: Vec<CustomProviderRecord>,
  #[serde(default = "default_prompt_templates")]
  pub prompt_templates: Vec<PromptTemplate>,
  #[serde(default)]
  pub role_presets: Vec<GroupRolePreset>,
  #[serde(default)]
  pub org_templates: Vec<GroupOrgTemplate>,
  #[serde(default)]
  pub settings: AppSettings,
}

impl Default for AccountsStoreFile {
  fn default() -> Self {
    Self {
      version: STORE_VERSION,
      accounts: Vec::new(),
      custom_providers: Vec::new(),
      last_committed: None,
      pending_cleanup: Vec::new(),
      group_chats: Vec::new(),
      external_agents: Vec::new(),
      cue_direct_chats: Vec::new(),
      proxy_pools: Vec::new(),
      prompt_templates: default_prompt_templates(),
      role_presets: Vec::new(),
      org_templates: Vec::new(),
      settings: AppSettings::default(),
    }
  }
}

pub struct LoadedAccountsStore {
  pub store: AccountsStoreFile,
  pub conflicts: Vec<ConflictItem>,
  pub startup_notice: Option<String>,
}

pub fn now_ms() -> u64 {
  SystemTime::now()
    .duration_since(UNIX_EPOCH)
    .map(|d| d.as_millis() as u64)
    .unwrap_or(0)
}

pub fn normalize_uuid(raw: &str) -> Option<String> {
  Uuid::parse_str(raw.trim()).ok().map(|u| u.hyphenated().to_string())
}

pub fn detect_conflicts(accounts: &[AccountRecord]) -> Vec<ConflictItem> {
  let mut by_uuid: BTreeMap<String, Vec<ProviderId>> = BTreeMap::new();
  for acc in accounts {
    let entry = by_uuid.entry(acc.uuid.clone()).or_default();
    if !entry.contains(&acc.provider_id) {
      entry.push(acc.provider_id.clone());
    }
  }
  let mut count_by_uuid: BTreeMap<String, usize> = BTreeMap::new();
  for acc in accounts {
    *count_by_uuid.entry(acc.uuid.clone()).or_insert(0) += 1;
  }
  let mut conflicts = Vec::new();
  for (uuid, providers) in by_uuid {
    let total = count_by_uuid.get(&uuid).copied().unwrap_or(0);
    if providers.len() > 1 || total > 1 {
      conflicts.push(ConflictItem { uuid, providers });
    }
  }
  conflicts
}

fn parse_key_or_legacy_muse(val: &Value) -> Option<AccountKey> {
  if let Some(raw_uuid) = val.as_str() {
    return normalize_uuid(raw_uuid).map(|uuid| AccountKey {
      provider_id: ProviderId::muse(),
      uuid,
    });
  }
  let obj = val.as_object()?;
  let raw_uuid = obj
    .get("uuid")
    .or_else(|| obj.get("accountUuid"))
    .or_else(|| obj.get("id"))
    .and_then(|v| v.as_str())?;
  let uuid = normalize_uuid(raw_uuid)?;
  let provider_id = match obj.get("providerId").or_else(|| obj.get("provider_id")) {
    Some(v) => ProviderId::parse(v.as_str()?)?,
    None => ProviderId::muse(),
  };
  Some(AccountKey { provider_id, uuid })
}

fn migrate_from_value(root: Value) -> Result<(AccountsStoreFile, bool), String> {
  let obj = root
    .as_object()
    .ok_or_else(|| "accounts.json 根节点不是对象".to_string())?;

  let file_version = obj
    .get("version")
    .and_then(|v| v.as_u64())
    .map(|v| v as u32)
    .unwrap_or(1);

  let mut dirty = file_version < STORE_VERSION;
  let is_legacy = dirty;

  let mut custom_providers = Vec::new();
  let mut custom_provider_ids: HashSet<ProviderId> = HashSet::new();
  if let Some(arr) = obj
    .get("customProviders")
    .or_else(|| obj.get("custom_providers"))
    .and_then(|v| v.as_array())
  {
    for item in arr {
      let Some(item_obj) = item.as_object() else {
        dirty = true;
        continue;
      };
      let Some(pid) = item_obj
        .get("id")
        .and_then(|v| v.as_str())
        .and_then(ProviderId::parse)
        .filter(|id| id.is_custom())
      else {
        dirty = true;
        continue;
      };
      let name = item_obj
        .get("name")
        .and_then(|v| v.as_str())
        .map(|s| s.trim().to_string())
        .unwrap_or_default();
      let entry_url = item_obj
        .get("entryUrl")
        .or_else(|| item_obj.get("entry_url"))
        .and_then(|v| v.as_str())
        .map(|s| s.trim().to_string())
        .unwrap_or_default();
      if name.is_empty() || !entry_url.starts_with("https://") || !custom_provider_ids.insert(pid.clone()) {
        dirty = true;
        continue;
      }
      let extra_hosts = item_obj
        .get("extraHosts")
        .or_else(|| item_obj.get("extra_hosts"))
        .and_then(|v| v.as_array())
        .map(|hosts| {
          hosts
            .iter()
            .filter_map(|h| h.as_str().map(|s| s.trim().to_ascii_lowercase()))
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
        })
        .unwrap_or_default();
      let created_at_ms = item_obj
        .get("createdAtMs")
        .or_else(|| item_obj.get("created_at_ms"))
        .and_then(|v| v.as_u64())
        .unwrap_or_else(now_ms);
      custom_providers.push(CustomProviderRecord {
        id: pid,
        name,
        entry_url,
        extra_hosts,
        created_at_ms,
      });
    }
  }

  let mut accounts = Vec::new();

  if let Some(arr) = obj.get("accounts").and_then(|v| v.as_array()) {
    for item in arr {
      let item_obj = item
        .as_object()
        .ok_or_else(|| "账号条目格式错误".to_string())?;
      let raw_uuid = item_obj
        .get("uuid")
        .or_else(|| item_obj.get("id"))
        .and_then(|v| v.as_str())
        .ok_or_else(|| "账号缺少 UUID".to_string())?;
      let uuid = normalize_uuid(raw_uuid).ok_or_else(|| "账号 UUID 非法".to_string())?;
      let provider_id = match item_obj.get("providerId").or_else(|| item_obj.get("provider_id")) {
        Some(v) => {
          let s = v.as_str().ok_or_else(|| "providerId 非法".to_string())?;
          if let Some(parsed) = ProviderId::parse(s) {
            parsed
          } else {
            return Err(format!("未知服务标识: {s}"));
          }
        }
        None if is_legacy => ProviderId::muse(),
        None => return Err("新版配置账号缺少 providerId".to_string()),
      };
      if !provider_id.is_builtin() && !custom_provider_ids.contains(&provider_id) {
        dirty = true;
        continue;
      }
      let alias = item_obj
        .get("alias")
        .or_else(|| item_obj.get("name"))
        .and_then(|v| v.as_str())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| format!("账号 {}", &uuid[..8]));
      let created_at_ms = item_obj
        .get("createdAtMs")
        .or_else(|| item_obj.get("created_at_ms"))
        .and_then(|v| v.as_u64())
        .unwrap_or_else(now_ms);

      let auto_alias = item_obj
        .get("autoAlias")
        .or_else(|| item_obj.get("auto_alias"))
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
      let proxy_url = item_obj
        .get("proxyUrl")
        .or_else(|| item_obj.get("proxy_url"))
        .and_then(|v| v.as_str())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
      let timezone = item_obj
        .get("timezone")
        .or_else(|| item_obj.get("timeZone"))
        .and_then(|v| v.as_str())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
      let avatar_url = item_obj
        .get("avatarUrl")
        .or_else(|| item_obj.get("avatar_url"))
        .and_then(|v| v.as_str())
        .map(|s| s.to_string())
        .filter(|s| !s.is_empty());
      let auth_state = item_obj
        .get("authState")
        .or_else(|| item_obj.get("auth_state"))
        .and_then(|v| serde_json::from_value::<AuthState>(v.clone()).ok())
        .unwrap_or_default();
      let mut quota_detail = item_obj
        .get("quotaDetail")
        .or_else(|| item_obj.get("quota_detail"))
        .and_then(|v| serde_json::from_value::<QuotaDetail>(v.clone()).ok())
        .filter(|d| !d.plan_label.trim().is_empty() || !d.plan_value.trim().is_empty());
      let mut quota_text = item_obj
        .get("quotaText")
        .or_else(|| item_obj.get("quota_text"))
        .and_then(|v| v.as_str())
        .map(|s| s.to_string())
        .filter(|s| !s.is_empty());
      let mut quota_percent = item_obj
        .get("quotaPercent")
        .or_else(|| item_obj.get("quota_percent"))
        .and_then(|v| v.as_u64())
        .map(|n| n.min(100) as u8);
      if quota_detail.is_none() && quota_text.as_deref() == Some("剩余额度 100%") {
        quota_text = None;
        quota_percent = None;
      }
      let mut cookie_expires_at_ms = item_obj
        .get("cookieExpiresAtMs")
        .or_else(|| item_obj.get("cookie_expires_at_ms"))
        .and_then(|v| v.as_u64());
      let mut cookie_session_only = item_obj
        .get("cookieSessionOnly")
        .or_else(|| item_obj.get("cookie_session_only"))
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
      let lightweight_chat = item_obj
        .get("lightweightChat")
        .or_else(|| item_obj.get("lightweight_chat"))
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
      if cookie_expires_at_ms.is_some() {
        cookie_session_only = false;
      }
      if auth_state == AuthState::LoggedOut {
        quota_detail = None;
        quota_text = None;
        quota_percent = None;
        cookie_expires_at_ms = None;
        cookie_session_only = false;
      }

      let proxy_pool_id = item_obj
        .get("proxyPoolId")
        .or_else(|| item_obj.get("proxy_pool_id"))
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string);
      let proxy_pool_node_id = if proxy_pool_id.is_some() {
        item_obj
          .get("proxyPoolNodeId")
          .or_else(|| item_obj.get("proxy_pool_node_id"))
          .and_then(|v| v.as_str())
          .map(str::trim)
          .filter(|s| !s.is_empty())
          .map(ToString::to_string)
      } else {
        None
      };
      let proxy_via_relay = if proxy_pool_id.is_none() && proxy_url.is_some() {
        item_obj
          .get("proxyViaRelay")
          .or_else(|| item_obj.get("proxy_via_relay"))
          .and_then(|v| v.as_bool())
          .unwrap_or(false)
      } else {
        false
      };
      let cue_agents = item_obj
        .get("cueAgents")
        .or_else(|| item_obj.get("cue_agents"))
        .and_then(|v| serde_json::from_value::<Vec<CueAgentProfile>>(v.clone()).ok())
        .unwrap_or_default();
      let active_cue_agent_uid = item_obj
        .get("activeCueAgentUid")
        .or_else(|| item_obj.get("active_cue_agent_uid"))
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string);
      let auth_updated_at_ms = item_obj
        .get("authUpdatedAtMs")
        .or_else(|| item_obj.get("auth_updated_at_ms"))
        .and_then(|v| v.as_u64())
        .unwrap_or(0);

      accounts.push(AccountRecord {
        provider_id,
        uuid,
        alias,
        created_at_ms,
        auto_alias,
        proxy_url,
        proxy_via_relay,
        proxy_pool_id,
        proxy_pool_node_id,
        timezone,
        avatar_url,
        quota_text,
        quota_percent,
        quota_detail,
        auth_state,
        auth_updated_at_ms,
        cookie_expires_at_ms,
        cookie_session_only,
        lightweight_chat,
        cue_agents,
        active_cue_agent_uid,
      });
    }
  }

  let last_committed_raw = obj
    .get("lastCommitted")
    .or_else(|| obj.get("last_committed"))
    .or_else(|| obj.get("lastOpened"))
    .or_else(|| obj.get("last_opened"))
    .filter(|v| !v.is_null());
  let last_committed = last_committed_raw
    .and_then(parse_key_or_legacy_muse)
    .filter(|k| k.provider_id.is_builtin() || custom_provider_ids.contains(&k.provider_id));
  if last_committed_raw.is_some() && last_committed.is_none() {
    dirty = true;
  }

  let mut pending_cleanup = Vec::new();
  if let Some(arr) = obj
    .get("pendingCleanup")
    .or_else(|| obj.get("pending_cleanup"))
    .and_then(|v| v.as_array())
  {
    for v in arr {
      if let Some(key) = parse_key_or_legacy_muse(v)
        .filter(|k| k.provider_id.is_builtin() || custom_provider_ids.contains(&k.provider_id))
      {
        if !pending_cleanup.contains(&key) {
          pending_cleanup.push(key);
        }
      } else if !v.is_null() {
        dirty = true;
      }
    }
  }

  let mut settings = AppSettings::default();
  if let Some(settings_obj) = obj.get("settings").and_then(|v| v.as_object()) {
    if let Some(minimize) = settings_obj
      .get("minimizeToTray")
      .or_else(|| settings_obj.get("minimize_to_tray"))
      .and_then(|v| v.as_bool())
    {
      settings.minimize_to_tray = minimize;
    }
    if let Some(shortcut) = settings_obj
      .get("globalShortcut")
      .or_else(|| settings_obj.get("global_shortcut"))
      .and_then(|v| v.as_str())
    {
      settings.global_shortcut = shortcut.trim().to_string();
    }
    if let Some(auto_approve) = settings_obj
      .get("autoApprove")
      .or_else(|| settings_obj.get("auto_approve"))
      .and_then(|v| v.as_bool())
    {
      settings.auto_approve = auto_approve;
    }
    if let Some(isolate) = settings_obj
      .get("isolateSameProxyKeepAlive")
      .or_else(|| settings_obj.get("isolate_same_proxy_keep_alive"))
      .and_then(|v| v.as_bool())
    {
      settings.isolate_same_proxy_keep_alive = isolate;
    }
    if let Some(interval) = settings_obj
      .get("silentSyncIntervalMins")
      .or_else(|| settings_obj.get("silent_sync_interval_mins"))
      .and_then(|v| v.as_u64())
    {
      settings.silent_sync_interval_mins = interval.min(120) as u16;
    }
    if let Some(proto) = settings_obj
      .get("enableProtocolTransport")
      .or_else(|| settings_obj.get("enable_protocol_transport"))
      .and_then(|v| v.as_bool())
    {
      settings.enable_protocol_transport = proto;
    }
    if let Some(notif) = settings_obj
      .get("replyNotificationEnabled")
      .or_else(|| settings_obj.get("reply_notification_enabled"))
      .and_then(|v| v.as_bool())
    {
      settings.reply_notification_enabled = notif;
    }
    if let Some(sound) = settings_obj
      .get("replySoundEnabled")
      .or_else(|| settings_obj.get("reply_sound_enabled"))
      .and_then(|v| v.as_bool())
    {
      settings.reply_sound_enabled = sound;
    }
    if let Some(preset) = settings_obj
      .get("replySoundPreset")
      .or_else(|| settings_obj.get("reply_sound_preset"))
      .and_then(|v| v.as_str())
    {
      settings.reply_sound_preset = normalize_reply_sound_preset(preset);
    }
    if let Some(vol) = settings_obj
      .get("replySoundVolume")
      .or_else(|| settings_obj.get("reply_sound_volume"))
      .and_then(|v| v.as_u64())
    {
      settings.reply_sound_volume = vol.min(100) as u8;
    }
    if let Some(name) = settings_obj
      .get("replySoundCustomName")
      .or_else(|| settings_obj.get("reply_sound_custom_name"))
      .and_then(|v| v.as_str())
      .map(str::trim)
      .filter(|s| !s.is_empty())
    {
      settings.reply_sound_custom_name = Some(name.chars().take(120).collect());
    }
    if let Some(data_url) = settings_obj
      .get("replySoundCustomDataUrl")
      .or_else(|| settings_obj.get("reply_sound_custom_data_url"))
      .and_then(|v| v.as_str())
      .map(str::trim)
      .filter(|s| s.starts_with("data:audio/") && s.len() <= 2_900_000)
    {
      settings.reply_sound_custom_data_url = Some(data_url.to_string());
    }
    if settings.reply_sound_custom_data_url.is_none() {
      settings.reply_sound_custom_name = None;
    }
    if let Some(zoom) = settings_obj
      .get("uiZoomPercent")
      .or_else(|| settings_obj.get("ui_zoom_percent"))
      .and_then(|v| v.as_u64())
    {
      settings.ui_zoom_percent = normalize_ui_zoom_percent(zoom.min(u16::MAX as u64) as u16);
    }
    if let Some(bg_only) = settings_obj
      .get("notifyOnlyWhenBackground")
      .or_else(|| settings_obj.get("notify_only_when_background"))
      .and_then(|v| v.as_bool())
    {
      settings.notify_only_when_background = bg_only;
    }
    if let Some(relay_val) = settings_obj
      .get("relayProxy")
      .or_else(|| settings_obj.get("relay_proxy"))
    {
      if let Ok(parsed_relay) = serde_json::from_value::<RelayProxyConfig>(relay_val.clone()) {
        settings.relay_proxy = RelayProxyConfig {
          enabled: parsed_relay.enabled,
          pool_id: parsed_relay.pool_id.map(|s| s.trim().to_string()).filter(|s| !s.is_empty()),
          node_id: parsed_relay.node_id.map(|s| s.trim().to_string()).filter(|s| !s.is_empty()),
          manual_url: parsed_relay.manual_url.map(|s| s.trim().to_string()).filter(|s| !s.is_empty()),
          bypass_tun: parsed_relay.bypass_tun,
        };
      }
    }
    if let Some(webdav_obj) = settings_obj.get("webdav").and_then(|v| v.as_object()) {
      if let Some(u) = webdav_obj.get("url").and_then(|v| v.as_str()) {
        settings.webdav.url = u.trim().to_string();
      }
      if let Some(u) = webdav_obj.get("username").and_then(|v| v.as_str()) {
        settings.webdav.username = u.trim().to_string();
      }
      if let Some(p) = webdav_obj.get("password").and_then(|v| v.as_str()) {
        settings.webdav.password = p.to_string();
      }
      if let Some(f) = webdav_obj
        .get("filename")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
      {
        settings.webdav.filename = f.to_string();
      }
      if let Some(v) = webdav_obj
        .get("autoSyncEnabled")
        .or_else(|| webdav_obj.get("auto_sync_enabled"))
        .and_then(|v| v.as_bool())
      {
        settings.webdav.auto_sync_enabled = v;
      }
      if let Some(v) = webdav_obj
        .get("autoPullOnStartup")
        .or_else(|| webdav_obj.get("auto_pull_on_startup"))
        .and_then(|v| v.as_bool())
      {
        settings.webdav.auto_pull_on_startup = v;
      }
      if let Some(v) = webdav_obj
        .get("autoPushIntervalMins")
        .or_else(|| webdav_obj.get("auto_push_interval_mins"))
        .and_then(|v| v.as_u64())
      {
        settings.webdav.auto_push_interval_mins = v.clamp(1, 1440) as u16;
      }
      if let Some(v) = webdav_obj
        .get("autoIncludeProxy")
        .or_else(|| webdav_obj.get("auto_include_proxy"))
        .and_then(|v| v.as_bool())
      {
        settings.webdav.auto_include_proxy = v;
      }
      if let Some(v) = webdav_obj
        .get("syncPassphrase")
        .or_else(|| webdav_obj.get("sync_passphrase"))
        .and_then(|v| v.as_str())
      {
        settings.webdav.sync_passphrase = v.to_string();
      }
      if let Some(v) = webdav_obj
        .get("lastSyncAtMs")
        .or_else(|| webdav_obj.get("last_sync_at_ms"))
        .and_then(|v| v.as_u64())
      {
        settings.webdav.last_sync_at_ms = v;
      }
      if let Some(v) = webdav_obj
        .get("lastRemoteExportedAtMs")
        .or_else(|| webdav_obj.get("last_remote_exported_at_ms"))
        .and_then(|v| v.as_u64())
      {
        settings.webdav.last_remote_exported_at_ms = v;
      }
      if let Some(v) = webdav_obj
        .get("lastSyncStatus")
        .or_else(|| webdav_obj.get("last_sync_status"))
        .and_then(|v| v.as_str())
      {
        settings.webdav.last_sync_status = v.to_string();
      }
    }
  }

  let mut external_agents = Vec::new();
  let mut seen_external_ids = HashSet::new();
  if let Some(ext_arr) = obj
    .get("externalAgents")
    .or_else(|| obj.get("external_agents"))
    .and_then(|v| v.as_array())
  {
    for ext_val in ext_arr {
      let Some(ext_obj) = ext_val.as_object() else {
        dirty = true;
        continue;
      };
      let Some(kind) = ext_obj
        .get("kind")
        .and_then(|v| serde_json::from_value::<ExternalAgentKind>(v.clone()).ok())
      else {
        dirty = true;
        continue;
      };
      let raw_ext_id = ext_obj
        .get("id")
        .and_then(|v| v.as_str())
        .and_then(normalize_uuid);
      let ext_id = match raw_ext_id {
        Some(eid) if !seen_external_ids.contains(&eid) => eid,
        _ => {
          dirty = true;
          continue;
        }
      };
      let ext_name: String = ext_obj
        .get("name")
        .and_then(|v| v.as_str())
        .map(|s| s.trim().chars().take(40).collect())
        .unwrap_or_default();
      if ext_name.is_empty() {
        dirty = true;
        continue;
      }
      seen_external_ids.insert(ext_id.clone());
      let base_url = ext_obj
        .get("baseUrl")
        .or_else(|| ext_obj.get("base_url"))
        .and_then(|v| v.as_str())
        .map(|s| s.trim().to_string())
        .unwrap_or_default();
      let api_key = ext_obj
        .get("apiKey")
        .or_else(|| ext_obj.get("api_key"))
        .and_then(|v| v.as_str())
        .map(|s| s.trim().to_string())
        .unwrap_or_default();
      let model = ext_obj
        .get("model")
        .and_then(|v| v.as_str())
        .map(|s| s.trim().chars().take(120).collect())
        .unwrap_or_default();
      let command = ext_obj
        .get("command")
        .and_then(|v| v.as_str())
        .map(|s| s.trim().chars().take(260).collect())
        .unwrap_or_default();
      let args = ext_obj
        .get("args")
        .and_then(|v| v.as_array())
        .map(|arr| {
          arr
            .iter()
            .filter_map(|v| v.as_str())
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .take(24)
            .collect::<Vec<_>>()
        })
        .unwrap_or_default();
      let workdir = ext_obj
        .get("workdir")
        .and_then(|v| v.as_str())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
      let ext_created = ext_obj
        .get("createdAtMs")
        .or_else(|| ext_obj.get("created_at_ms"))
        .and_then(|v| v.as_u64())
        .unwrap_or_else(now_ms);
      external_agents.push(ExternalAgentRecord {
        id: ext_id,
        kind,
        name: ext_name,
        base_url,
        api_key,
        model,
        command,
        args,
        workdir,
        created_at_ms: ext_created,
      });
    }
  }

  let mut valid_account_keys: HashSet<(ProviderId, String)> = accounts
    .iter()
    .map(|a| (a.provider_id.clone(), a.uuid.clone()))
    .collect();
  for ext in &external_agents {
    let k = ext.account_key();
    valid_account_keys.insert((k.provider_id, k.uuid));
  }
  let mut group_chats = Vec::new();
  let mut seen_group_ids = HashSet::new();
  if let Some(arr) = obj
    .get("groupChats")
    .or_else(|| obj.get("group_chats"))
    .and_then(|v| v.as_array())
  {
    for item in arr {
      let Some(item_obj) = item.as_object() else {
        dirty = true;
        continue;
      };
      let raw_name = item_obj
        .get("name")
        .and_then(|v| v.as_str())
        .map(|s| s.trim())
        .unwrap_or("");
      if raw_name.is_empty() {
        dirty = true;
        continue;
      }
      let name: String = raw_name.chars().take(32).collect();
      let raw_id = item_obj
        .get("id")
        .and_then(|v| v.as_str())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
      let id = match raw_id {
        Some(existing) if !seen_group_ids.contains(&existing) => existing,
        _ => {
          dirty = true;
          Uuid::new_v4().hyphenated().to_string()
        }
      };
      seen_group_ids.insert(id.clone());

      let mut members = Vec::new();
      if let Some(m_arr) = item_obj.get("members").and_then(|v| v.as_array()) {
        for mv in m_arr {
          if let Some(key) = parse_key_or_legacy_muse(mv) {
            if valid_account_keys.contains(&(key.provider_id.clone(), key.uuid.clone()))
              && !members.contains(&key)
            {
              members.push(key);
            } else {
              dirty = true;
            }
          } else {
            dirty = true;
          }
        }
      }

      let created_at_ms = item_obj
        .get("createdAtMs")
        .or_else(|| item_obj.get("created_at_ms"))
        .and_then(|v| v.as_u64())
        .unwrap_or_else(now_ms);

      let mut messages = Vec::new();
      if let Some(msg_arr) = item_obj.get("messages").and_then(|v| v.as_array()) {
        for msg_val in msg_arr {
          let Some(msg_obj) = msg_val.as_object() else {
            dirty = true;
            continue;
          };
          let role = msg_obj
            .get("role")
            .and_then(|v| v.as_str())
            .map(|s| s.trim())
            .filter(|s| *s == "user" || *s == "assistant")
            .unwrap_or("assistant")
            .to_string();
          let msg_id = msg_obj
            .get("id")
            .and_then(|v| v.as_str())
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| Uuid::new_v4().hyphenated().to_string());
          let sender = msg_obj
            .get("sender")
            .filter(|v| !v.is_null())
            .and_then(parse_key_or_legacy_muse);
          let sender_name = msg_obj
            .get("senderName")
            .or_else(|| msg_obj.get("sender_name"))
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
          let content = msg_obj
            .get("content")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
          let msg_created = msg_obj
            .get("createdAtMs")
            .or_else(|| msg_obj.get("created_at_ms"))
            .and_then(|v| v.as_u64())
            .unwrap_or(created_at_ms);
          let raw_status = msg_obj
            .get("status")
            .and_then(|v| serde_json::from_value::<GroupReplyStatus>(v.clone()).ok())
            .unwrap_or(GroupReplyStatus::Done);
          let mut error = msg_obj
            .get("error")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string())
            .filter(|s| !s.is_empty());
          let status = match raw_status {
            GroupReplyStatus::Queued | GroupReplyStatus::Sending | GroupReplyStatus::Streaming => {
              dirty = true;
              if content.trim().is_empty() {
                error.get_or_insert_with(|| "上次应用退出时未完成生成".to_string());
                GroupReplyStatus::Error
              } else {
                GroupReplyStatus::Done
              }
            }
            other => other,
          };
          let mut targets = Vec::new();
          if let Some(t_arr) = msg_obj.get("targets").and_then(|v| v.as_array()) {
            for tv in t_arr {
              if let Some(k) = parse_key_or_legacy_muse(tv) {
                if !targets.contains(&k) {
                  targets.push(k);
                }
              }
            }
          }
          let stage_label = msg_obj
            .get("stageLabel")
            .or_else(|| msg_obj.get("stage_label"))
            .and_then(|v| v.as_str())
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
          let hop_depth = msg_obj
            .get("hopDepth")
            .or_else(|| msg_obj.get("hop_depth"))
            .and_then(|v| v.as_u64())
            .map(|n| n.min(8) as u8)
            .unwrap_or(0);
          let auto_routed_channel = msg_obj
            .get("autoRoutedChannel")
            .or_else(|| msg_obj.get("auto_routed_channel"))
            .and_then(|v| v.as_str())
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
          let pending_approval = msg_obj
            .get("pendingApproval")
            .or_else(|| msg_obj.get("pending_approval"))
            .and_then(|v| serde_json::from_value::<DirectApprovalRequest>(v.clone()).ok());
          let started_at_ms = msg_obj
            .get("startedAtMs")
            .or_else(|| msg_obj.get("started_at_ms"))
            .and_then(|v| v.as_u64());
          let duration_ms = msg_obj
            .get("durationMs")
            .or_else(|| msg_obj.get("duration_ms"))
            .and_then(|v| v.as_u64())
            .map(|v| v.min(86_400_000));
          let adopted = msg_obj
            .get("adopted")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
          let status = if status == GroupReplyStatus::WaitingApproval && pending_approval.is_none() {
            dirty = true;
            error.get_or_insert_with(|| "上次授权请求状态不完整".to_string());
            GroupReplyStatus::Error
          } else {
            status
          };
          messages.push(GroupChatMessage {
            id: msg_id,
            role,
            sender,
            sender_name,
            content,
            created_at_ms: msg_created,
            status,
            targets,
            error,
            stage_label,
            hop_depth,
            auto_routed_channel,
            media: Vec::new(),
            pending_approval,
            remote_id: None,
            started_at_ms,
            duration_ms,
            adopted,
          });
        }
      }
      if messages.len() > 120 {
        let excess = messages.len() - 120;
        messages.drain(..excess);
        dirty = true;
      }

      let shared_context: String = item_obj
        .get("sharedContext")
        .or_else(|| item_obj.get("shared_context"))
        .and_then(|v| v.as_str())
        .map(|s| s.trim().chars().take(8000).collect())
        .unwrap_or_default();

      let mut shared_skills = Vec::new();
      let mut seen_skill_ids = HashSet::new();
      if let Some(sk_arr) = item_obj
        .get("sharedSkills")
        .or_else(|| item_obj.get("shared_skills"))
        .and_then(|v| v.as_array())
      {
        for sk_val in sk_arr {
          if shared_skills.len() >= 30 {
            dirty = true;
            break;
          }
          let Some(sk_obj) = sk_val.as_object() else {
            dirty = true;
            continue;
          };
          let sk_name: String = sk_obj
            .get("name")
            .and_then(|v| v.as_str())
            .map(|s| s.trim().chars().take(40).collect())
            .unwrap_or_default();
          let sk_content: String = sk_obj
            .get("content")
            .and_then(|v| v.as_str())
            .map(|s| s.trim().chars().take(2000).collect())
            .unwrap_or_default();
          if sk_name.is_empty() || sk_content.is_empty() {
            dirty = true;
            continue;
          }
          let sk_desc: String = sk_obj
            .get("description")
            .and_then(|v| v.as_str())
            .map(|s| s.trim().chars().take(120).collect())
            .unwrap_or_default();
          let sk_enabled = sk_obj
            .get("enabled")
            .and_then(|v| v.as_bool())
            .unwrap_or(true);
          let raw_sk_id = sk_obj
            .get("id")
            .and_then(|v| v.as_str())
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
          let sk_id = match raw_sk_id {
            Some(existing) if !seen_skill_ids.contains(&existing) => existing,
            _ => {
              dirty = true;
              Uuid::new_v4().hyphenated().to_string()
            }
          };
          seen_skill_ids.insert(sk_id.clone());
          shared_skills.push(GroupSharedSkill {
            id: sk_id,
            name: sk_name,
            description: sk_desc,
            content: sk_content,
            enabled: sk_enabled,
          });
        }
      }

      let mut member_roles = Vec::new();
      if let Some(r_arr) = item_obj
        .get("memberRoles")
        .or_else(|| item_obj.get("member_roles"))
        .and_then(|v| v.as_array())
      {
        for r_val in r_arr {
          let Some(r_obj) = r_val.as_object() else {
            dirty = true;
            continue;
          };
          let Some(m_key) = r_obj.get("member").and_then(parse_key_or_legacy_muse) else {
            dirty = true;
            continue;
          };
          if !members.contains(&m_key)
            || member_roles
              .iter()
              .any(|mr: &GroupMemberRole| mr.member == m_key)
          {
            dirty = true;
            continue;
          }
          let role_str: String = r_obj
            .get("role")
            .and_then(|v| v.as_str())
            .map(|s| s.trim().chars().take(120).collect())
            .unwrap_or_default();
          let role_title: String = r_obj
            .get("title")
            .and_then(|v| v.as_str())
            .map(|s| s.trim().chars().take(40).collect())
            .unwrap_or_default();
          let role_duty: String = r_obj
            .get("duty")
            .and_then(|v| v.as_str())
            .map(|s| s.trim().chars().take(600).collect())
            .unwrap_or_default();
          let role_layer = r_obj
            .get("layer")
            .and_then(|v| serde_json::from_value::<GroupOrgLayer>(v.clone()).ok())
            .unwrap_or_default();
          let cue_agent_uid = r_obj
            .get("cueAgentUid")
            .or_else(|| r_obj.get("cue_agent_uid"))
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToString::to_string);
          if !role_str.is_empty()
            || cue_agent_uid.is_some()
            || !role_title.is_empty()
            || !role_duty.is_empty()
          {
            member_roles.push(GroupMemberRole {
              member: m_key,
              role: role_str,
              cue_agent_uid,
              title: role_title,
              duty: role_duty,
              layer: role_layer,
            });
          }
        }
      }

      let workflow_mode = item_obj
        .get("workflowMode")
        .or_else(|| item_obj.get("workflow_mode"))
        .and_then(|v| serde_json::from_value::<GroupWorkflowMode>(v.clone()).ok())
        .unwrap_or_default();
      let max_relay_hops = item_obj
        .get("maxRelayHops")
        .or_else(|| item_obj.get("max_relay_hops"))
        .and_then(|v| v.as_u64())
        .map(|n| n.clamp(1, 3) as u8)
        .unwrap_or_else(default_relay_hops);
      // 老群没有 max_agent_hops 字段时，沿用它自己的「接力上限」而不是一刀切默认值，
      // 避免升级静默把用户设成 2 跳的群改成 3/8 跳（v0.6.6 审计 P0-2 的第三个坑）。
      let max_agent_hops = item_obj
        .get("maxAgentHops")
        .or_else(|| item_obj.get("max_agent_hops"))
        .and_then(|v| v.as_u64())
        .map(|n| crate::group_delta::clamp_max_agent_hops(n as u32))
        .unwrap_or_else(|| crate::group_delta::clamp_max_agent_hops(max_relay_hops as u32));

      let mut member_cursors: Vec<GroupMemberCursor> = Vec::new();
      if let Some(cur_arr) = item_obj
        .get("memberCursors")
        .or_else(|| item_obj.get("member_cursors"))
        .and_then(|v| v.as_array())
      {
        for cur_val in cur_arr {
          let Some(cur_obj) = cur_val.as_object() else {
            dirty = true;
            continue;
          };
          let Some(c_key) = cur_obj.get("member").and_then(parse_key_or_legacy_muse) else {
            dirty = true;
            continue;
          };
          let last_delivered_msg_id = cur_obj
            .get("lastDeliveredMsgId")
            .or_else(|| cur_obj.get("last_delivered_msg_id"))
            .and_then(|v| v.as_str())
            .unwrap_or_default()
            .to_string();
          if !members.contains(&c_key)
            || member_cursors.iter().any(|c: &GroupMemberCursor| c.member == c_key)
          {
            dirty = true;
            continue;
          }
          let updated_at_ms = cur_obj
            .get("updatedAtMs")
            .or_else(|| cur_obj.get("updated_at_ms"))
            .and_then(|v| v.as_u64())
            .unwrap_or(0);
          member_cursors.push(GroupMemberCursor {
            member: c_key,
            last_delivered_msg_id,
            updated_at_ms,
          });
        }
      }
      let handoff_context = item_obj
        .get("handoffContext")
        .or_else(|| item_obj.get("handoff_context"))
        .and_then(|v| v.as_str())
        .map(|s| {
          crate::group_delta::truncate_utf8(s, crate::group_delta::HANDOFF_PACKET_BYTE_BUDGET)
            .0
            .to_string()
        })
        .unwrap_or_default();

      let mut thread_bindings = Vec::new();
      if let Some(tb_arr) = item_obj
        .get("threadBindings")
        .or_else(|| item_obj.get("thread_bindings"))
        .and_then(|v| v.as_array())
      {
        for tb_val in tb_arr {
          let Some(tb_obj) = tb_val.as_object() else {
            dirty = true;
            continue;
          };
          let Some(m_key) = tb_obj.get("member").and_then(parse_key_or_legacy_muse) else {
            dirty = true;
            continue;
          };
          let thread_url = tb_obj
            .get("threadUrl")
            .or_else(|| tb_obj.get("thread_url"))
            .and_then(|v| v.as_str())
            .map(|s| s.trim().to_string())
            .filter(|s| s.starts_with("https://") || s.starts_with("http://"))
            .unwrap_or_default();
          if thread_url.is_empty()
            || !members.contains(&m_key)
            || thread_bindings
              .iter()
              .any(|tb: &GroupThreadBinding| tb.member == m_key)
          {
            dirty = true;
            continue;
          }
          let updated_at_ms = tb_obj
            .get("updatedAtMs")
            .or_else(|| tb_obj.get("updated_at_ms"))
            .and_then(|v| v.as_u64())
            .unwrap_or_else(now_ms);
          thread_bindings.push(GroupThreadBinding {
            member: m_key,
            thread_url,
            updated_at_ms,
          });
        }
      }

      let mut orchestration: Option<GroupOrchestrationRun> = item_obj
        .get("orchestration")
        .filter(|v| !v.is_null())
        .and_then(|v| serde_json::from_value::<GroupOrchestrationRun>(v.clone()).ok());
      if let Some(run) = orchestration.as_mut() {
        let member_set: HashSet<(ProviderId, String)> = members
          .iter()
          .map(|m| (m.provider_id.clone(), m.uuid.clone()))
          .collect();
        let msg_ids: HashSet<&str> = messages.iter().map(|m| m.id.as_str()).collect();
        let mut valid = !run.steps.is_empty()
          && run.steps.len() <= 12
          && run
            .steps
            .iter()
            .all(|s| member_set.contains(&(s.member.provider_id.clone(), s.member.uuid.clone())));
        if valid {
          for step in run.steps.iter_mut() {
            step.label = step.label.trim().chars().take(40).collect();
            step.role_title = step.role_title.trim().chars().take(40).collect();
            step.role_duty = step.role_duty.trim().chars().take(600).collect();
            step.instruction = step.instruction.trim().chars().take(1000).collect();
            step.output = step.output.chars().take(20_000).collect();
            if step.message_id.is_empty() || !msg_ids.contains(step.message_id.as_str()) {
              valid = false;
              break;
            }
            match step.status {
              GroupOrchestrationStepStatus::Running | GroupOrchestrationStepStatus::Waiting => {
                step.status = GroupOrchestrationStepStatus::Failed;
                step.error.get_or_insert_with(|| "上次应用退出时未完成该步".to_string());
                dirty = true;
              }
              _ => {}
            }
          }
        }
        if !valid {
          dirty = true;
          orchestration = None;
        } else {
          run.prompt = run.prompt.chars().take(4000).collect();
          run.title = run.title.trim().chars().take(60).collect();
          run.conclusion = run.conclusion.chars().take(20_000).collect();
          if run.status == GroupOrchestrationRunStatus::Running {
            run.status = GroupOrchestrationRunStatus::Paused;
            dirty = true;
          }
        }
      }

      if let Some(mm) = item_obj
        .get("memberModels")
        .or_else(|| item_obj.get("member_models"))
      {
        if mm.as_array().is_some_and(|a| !a.is_empty()) {
          dirty = true;
        }
      }

      group_chats.push(GroupChatRecord {
        id,
        name,
        members,
        created_at_ms,
        messages,
        shared_context,
        shared_skills,
        member_roles,
        workflow_mode,
        max_relay_hops,
        max_agent_hops,
        member_cursors,
        handoff_context,
        thread_bindings,
        orchestration,
      });
    }
  }

  let mut cue_direct_chats = root
    .get("cueDirectChats")
    .or_else(|| root.get("cue_direct_chats"))
    .and_then(|v| serde_json::from_value::<Vec<CueDirectChatRecord>>(v.clone()).ok())
    .unwrap_or_default();
  cue_direct_chats.retain(|chat| {
    let target_pid = chat.provider_id.clone().unwrap_or_else(ProviderId::cue);
    let keep = if target_pid.is_external() {
      external_agents.iter().any(|e| {
        e.account_key()
          == AccountKey {
            provider_id: target_pid.clone(),
            uuid: chat.account_uuid.clone(),
          }
      })
    } else {
      accounts
        .iter()
        .any(|a| a.provider_id == target_pid && a.uuid == chat.account_uuid)
    };
    if !keep {
      dirty = true;
    }
    keep
  });
  for chat in &mut cue_direct_chats {
    for msg in &mut chat.messages {
      if matches!(
        msg.status,
        GroupReplyStatus::Queued | GroupReplyStatus::Sending | GroupReplyStatus::Streaming
      ) {
        dirty = true;
        if msg.content.trim().is_empty() {
          msg.error.get_or_insert_with(|| "上次应用退出时未完成生成".to_string());
          msg.status = GroupReplyStatus::Error;
        } else {
          msg.status = GroupReplyStatus::Done;
        }
      } else if msg.status == GroupReplyStatus::WaitingApproval && msg.pending_approval.is_none() {
        dirty = true;
        msg.error.get_or_insert_with(|| "上次授权请求状态不完整".to_string());
        msg.status = GroupReplyStatus::Error;
      }
    }
    if chat.messages.len() > 80 {
      let excess = chat.messages.len() - 80;
      chat.messages.drain(..excess);
      dirty = true;
    }
    for topic in &mut chat.archived_topics {
      for msg in &mut topic.messages {
        if matches!(
          msg.status,
          GroupReplyStatus::Queued | GroupReplyStatus::Sending | GroupReplyStatus::Streaming
        ) {
          dirty = true;
          if msg.content.trim().is_empty() {
            msg.error.get_or_insert_with(|| "上次应用退出时未完成生成".to_string());
            msg.status = GroupReplyStatus::Error;
          } else {
            msg.status = GroupReplyStatus::Done;
          }
        }
      }
    }
    if chat.archived_topics.len() > 30 {
      chat.archived_topics.truncate(30);
      dirty = true;
    }
  }

  let proxy_pools = root
    .get("proxyPools")
    .or_else(|| root.get("proxy_pools"))
    .and_then(|v| serde_json::from_value::<Vec<ProxyPool>>(v.clone()).ok())
    .unwrap_or_default();

  let prompt_templates = root
    .get("promptTemplates")
    .or_else(|| root.get("prompt_templates"))
    .and_then(|v| serde_json::from_value::<Vec<PromptTemplate>>(v.clone()).ok())
    .unwrap_or_else(default_prompt_templates);

  let role_presets = root
    .get("rolePresets")
    .or_else(|| root.get("role_presets"))
    .and_then(|v| serde_json::from_value::<Vec<GroupRolePreset>>(v.clone()).ok())
    .map(|presets| crate::group_orchestration::sanitize_role_presets(presets, true).unwrap_or_default())
    .unwrap_or_else(|| crate::group_orchestration::sanitize_role_presets(Vec::new(), true).unwrap_or_default());

  let org_templates = root
    .get("orgTemplates")
    .or_else(|| root.get("org_templates"))
    .and_then(|v| serde_json::from_value::<Vec<GroupOrgTemplate>>(v.clone()).ok())
    .map(|templates| crate::group_orchestration::sanitize_org_templates(templates).unwrap_or_default())
    .unwrap_or_default();

  Ok((
    AccountsStoreFile {
      version: STORE_VERSION,
      accounts,
      last_committed,
      pending_cleanup,
      group_chats,
      external_agents,
      cue_direct_chats,
      proxy_pools,
      custom_providers,
      prompt_templates,
      role_presets,
      org_templates,
      settings,
    },
    dirty,
  ))
}

/// 每次成功保存前，把当前文件轮转进 `.bak` / `.bak.1` / `.bak.2`（保留三份历史）。
fn rotate_store_backups(path: &Path) {
  if !path.exists() {
    return;
  }
  let bak = path.with_extension("json.bak");
  let bak1 = path.with_extension("json.bak.1");
  let bak2 = path.with_extension("json.bak.2");
  let _ = fs::remove_file(&bak2);
  if bak1.exists() {
    let _ = fs::rename(&bak1, &bak2);
  }
  if bak.exists() {
    let _ = fs::rename(&bak, &bak1);
  }
  // 复制而不是重命名：万一复制失败，原文件必须还在。
  let _ = fs::copy(path, &bak);
}

pub fn save_store_atomic(path: &Path, store: &AccountsStoreFile) -> Result<(), String> {
  if let Some(parent) = path.parent() {
    fs::create_dir_all(parent).map_err(|e| format!("创建配置目录失败: {e}"))?;
  }
  rotate_store_backups(path);
  let bytes = serde_json::to_vec_pretty(store).map_err(|e| format!("序列化配置失败: {e}"))?;
  let tmp_name = format!(
    ".accounts.json.tmp.{}",
    Uuid::new_v4().simple()
  );
  let tmp_path = path.with_file_name(tmp_name);

  {
    let mut file = File::create(&tmp_path).map_err(|e| format!("创建临时配置文件失败: {e}"))?;
    file
      .write_all(&bytes)
      .map_err(|e| format!("写入临时配置文件失败: {e}"))?;
    file
      .sync_all()
      .map_err(|e| format!("同步临时配置文件失败: {e}"))?;
  }

  let result = fs::rename(&tmp_path, path).map_err(|e| {
    let _ = fs::remove_file(&tmp_path);
    format!("原子替换 accounts.json 失败: {e}")
  });
  match &result {
    Ok(()) => crate::diag::info(
      "store.save",
      &[("ok", "1"), ("bytes", bytes.len().to_string().as_str())],
    ),
    Err(_) => crate::diag::error("store.save", &[("ok", "0")]),
  }
  result
}

/// 启动时回收上一次进程残留的「执行中」状态。
///
/// App 在协同执行中被杀 / 被系统回收后，存储里的 run 仍是 `Running`、
/// 步骤仍是 `Running`，之后该群新建协同一律被「已有协同流程正在执行」拒绝，
/// 除非用户自己找到暂停/清除。这里在加载时统一改成「已中断、可继续」：
/// - run → `Paused`，`haltCode = app_restarted`；
/// - 执行中的步骤 → `Failed`（点「继续」会重置为待执行）；
/// - 还在排队/生成中的回复消息 → `Error`，提示可重试。
/// 返回被回收的协同轮数，便于写入启动提示。
pub fn recover_orphan_orchestration_runs(store: &mut AccountsStoreFile) -> usize {
  let mut recovered = 0usize;
  for group in store.group_chats.iter_mut() {
    let Some(run) = group.orchestration.as_mut() else {
      continue;
    };
    if run.status != GroupOrchestrationRunStatus::Running {
      continue;
    }
    run.status = GroupOrchestrationRunStatus::Paused;
    run.halt_code = Some("app_restarted".to_string());
    run.halt_detail = Some(
      "App 上次在协同执行中被关闭，已自动暂停；可点「继续」从中断处恢复".to_string(),
    );
    for step in run.steps.iter_mut() {
      if matches!(
        step.status,
        GroupOrchestrationStepStatus::Running | GroupOrchestrationStepStatus::Waiting
      ) {
        step.status = GroupOrchestrationStepStatus::Failed;
        if step.error.is_none() {
          step.error = Some("App 在协同执行中被关闭，本步已中断，可点「继续」重新执行".to_string());
        }
      }
    }
    run.updated_at_ms = now_ms();
    recovered += 1;
  }
  // v0.6.7 / P0-3：这一步不再挂在 `recovered > 0` 上。
  // 启动时进程里不可能还有正在跑的回合，凡是还停在排队/生成中的卡片一定是上一次
  // 被系统杀掉或崩掉留下的僵尸；不清掉它会永久占着「候场中」，还会让「交接」一直
  // 被「有成员正在回复」拒绝（v0.6.6 审计 P0-3）。
  for group in store.group_chats.iter_mut() {
    for msg in group.messages.iter_mut() {
      if msg.role == "assistant"
        && matches!(
          msg.status,
          GroupReplyStatus::Queued
            | GroupReplyStatus::Sending
            | GroupReplyStatus::Streaming
            | GroupReplyStatus::WaitingApproval
        )
      {
        msg.status = GroupReplyStatus::Error;
        if msg.error.is_none() {
          msg.error = Some("上次生成已中断（App 被关闭或崩溃），可点「重试」，或点「停止」清掉这张卡".to_string());
        }
        if msg.duration_ms.is_none() {
          let start = msg.started_at_ms.unwrap_or(msg.created_at_ms);
          let now = now_ms();
          if now >= start {
            msg.duration_ms = Some(now - start);
          }
        }
      }
    }
    // 1:1 直聊同样处理。
  }
  for chat in store.cue_direct_chats.iter_mut() {
    for msg in chat.messages.iter_mut() {
      if msg.role == "assistant"
        && matches!(
          msg.status,
          GroupReplyStatus::Queued
            | GroupReplyStatus::Sending
            | GroupReplyStatus::Streaming
            | GroupReplyStatus::WaitingApproval
        )
      {
        msg.status = GroupReplyStatus::Error;
        if msg.error.is_none() {
          msg.error = Some("上次生成已中断（App 被关闭或崩溃），可点「重试」".to_string());
        }
      }
    }
  }
  recovered
}

fn parse_store_text(raw: &str) -> Result<(AccountsStoreFile, bool), String> {
  let parsed: Value = serde_json::from_str(raw).map_err(|e| format!("JSON 解析失败: {e}"))?;
  migrate_from_value(parsed).map_err(|e| format!("结构迁移失败: {e}"))
}

fn backup_candidates(path: &Path) -> Vec<PathBuf> {
  vec![
    path.with_extension("json.bak"),
    path.with_extension("json.bak.1"),
    path.with_extension("json.bak.2"),
  ]
}

/// 把一个读不出来的 `accounts.json` 改名保留下来，绝不静默覆盖。
fn preserve_corrupt_file(path: &Path) -> Option<PathBuf> {
  if !path.exists() {
    return None;
  }
  let stamp = now_ms();
  let target = path.with_file_name(format!("accounts.json.corrupt.{stamp}"));
  match fs::rename(path, &target) {
    Ok(()) => Some(target),
    Err(_) => match fs::copy(path, &target) {
      Ok(_) => Some(target),
      Err(_) => None,
    },
  }
}

fn finish_loaded(
  path: &Path,
  mut store: AccountsStoreFile,
  migrated: bool,
  persist: bool,
  extra_notice: Option<String>,
) -> LoadedAccountsStore {
  let conflicts = detect_conflicts(&store.accounts);
  if !conflicts.is_empty() {
    store.last_committed = None;
    return LoadedAccountsStore {
      store,
      conflicts,
      startup_notice: Some(join_notices(
        extra_notice,
        "检测到账号 UUID 归属冲突，已停留在管理页等待处理".to_string(),
      )),
    };
  }

  if migrated || persist {
    if let Err(err) = save_store_atomic(path, &store) {
      return LoadedAccountsStore {
        store,
        conflicts: Vec::new(),
        startup_notice: Some(join_notices(
          extra_notice,
          format!("旧版配置原子迁移写盘失败: {err}"),
        )),
      };
    }
  }

  LoadedAccountsStore {
    store,
    conflicts: Vec::new(),
    startup_notice: extra_notice,
  }
}

fn join_notices(head: Option<String>, tail: String) -> String {
  match head {
    Some(prev) if !prev.trim().is_empty() => format!("{prev}\n{tail}"),
    _ => tail,
  }
}

pub fn load_or_migrate_store(path: &Path) -> LoadedAccountsStore {
  if !path.exists() {
    // 崩溃窗口：上一次可能正好在「旧文件改名 → 新文件写回」之间被杀。
    for candidate in backup_candidates(path) {
      if let Ok(raw) = fs::read_to_string(&candidate) {
        if let Ok((store, migrated)) = parse_store_text(&raw) {
          let notice = Some(format!(
            "主配置文件缺失，已用自动备份「{}」恢复",
            candidate.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()
          ));
          return finish_loaded(path, store, migrated, true, notice);
        }
      }
    }
    return LoadedAccountsStore {
      store: AccountsStoreFile::default(),
      conflicts: Vec::new(),
      startup_notice: None,
    };
  }

  let primary = fs::read_to_string(path).map_err(|e| format!("读取 accounts.json 失败: {e}"));
  let primary = primary.and_then(|raw| parse_store_text(&raw));
  match primary {
    Ok((store, migrated)) => finish_loaded(path, store, migrated, false, None),
    Err(reason) => {
      // v0.6.7 / P0-4：先保命——把坏文件改名留档，再试自动备份，最后才回落空库。
      let preserved = preserve_corrupt_file(path);
      let preserved_note = preserved
        .as_ref()
        .map(|p| {
          format!(
            "原文件已保留为「{}」",
            p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()
          )
        })
        .unwrap_or_else(|| "原文件保留失败（可能是存储写满）".to_string());
      for candidate in backup_candidates(path) {
        let Ok(raw) = fs::read_to_string(&candidate) else {
          continue;
        };
        let Ok((store, migrated)) = parse_store_text(&raw) else {
          continue;
        };
        let notice = Some(format!(
          "配置读取失败（{reason}），已用最近一次自动备份「{}」恢复，{preserved_note}。请到设置里导出一份备份留底。",
          candidate.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()
        ));
        return finish_loaded(path, store, migrated, true, notice);
      }
      LoadedAccountsStore {
        store: AccountsStoreFile::default(),
        conflicts: Vec::new(),
        startup_notice: Some(format!(
          "配置读取失败（{reason}），自动备份也无法恢复，已进入空管理页；{preserved_note}。请不要继续添加账号，先导出该文件发给开发者。"
        )),
      }
    }
  }
}

#[cfg(test)]
mod tests {
  use super::migrate_from_value;
  use serde_json::json;

  #[test]
  fn orphan_running_orchestration_is_paused_on_startup() {
    use super::{
      recover_orphan_orchestration_runs, AccountsStoreFile, GroupChatRecord,
      GroupOrchestrationRunStatus, GroupOrchestrationStepStatus, GroupReplyStatus,
    };
    let mut store = AccountsStoreFile::default();
    let group: GroupChatRecord = serde_json::from_value(json!({
      "id": "g1",
      "name": "test",
      "orchestration": {
        "id": "run1",
        "kind": "pipeline",
        "title": "t",
        "prompt": "p",
        "status": "running",
        "steps": [
          {
            "id": "s1",
            "label": "step1",
            "roleTitle": "",
            "roleDuty": "",
            "layer": "exec",
            "member": { "providerId": "api", "uuid": "00000000-0000-4000-8000-000000000001" },
            "instruction": "do it",
            "messageId": "m1",
            "status": "running"
          }
        ],
        "conclusion": "",
        "userMsgId": "u1",
        "createdAtMs": 1,
        "updatedAtMs": 1
      },
      "messages": [
        {
          "id": "m1",
          "role": "assistant",
          "senderName": "A",
          "content": "",
          "createdAtMs": 1,
          "status": "sending"
        }
      ]
    }))
    .expect("group fixture");
    assert_eq!(
      group.orchestration.as_ref().unwrap().status,
      GroupOrchestrationRunStatus::Running
    );
    store.group_chats.push(group);

    assert_eq!(recover_orphan_orchestration_runs(&mut store), 1);
    let run = store.group_chats[0].orchestration.as_ref().unwrap();
    assert_eq!(run.status, GroupOrchestrationRunStatus::Paused);
    assert_eq!(run.halt_code.as_deref(), Some("app_restarted"));
    assert!(run.halt_detail.is_some());
    assert_eq!(run.steps[0].status, GroupOrchestrationStepStatus::Failed);
    assert!(run.steps[0].error.is_some());
    assert_eq!(store.group_chats[0].messages[0].status, GroupReplyStatus::Error);

    // 再跑一次不应重复回收。
    assert_eq!(recover_orphan_orchestration_runs(&mut store), 0);
  }

  #[test]
  fn migrate_proxy_url_accepts_camel_snake_and_malformed_types() {
    let raw = json!({
      "version": 2,
      "accounts": [
        {
          "providerId": "muse",
          "uuid": "00000000-0000-4000-8000-000000000001",
          "alias": "camel",
          "proxyUrl": " http://127.0.0.1:7890 "
        },
        {
          "providerId": "muse",
          "uuid": "00000000-0000-4000-8000-000000000002",
          "alias": "snake",
          "proxy_url": "http://127.0.0.1:8888"
        },
        {
          "providerId": "muse",
          "uuid": "00000000-0000-4000-8000-000000000003",
          "alias": "null_and_empty",
          "proxyUrl": null,
          "proxy_url": "   "
        },
        {
          "providerId": "muse",
          "uuid": "00000000-0000-4000-8000-000000000004",
          "alias": "bad_type",
          "proxyUrl": 12345
        }
      ]
    });

    let (store, _) = migrate_from_value(raw).expect("migrate should tolerate malformed proxyUrl");
    assert_eq!(store.accounts.len(), 4);
    assert_eq!(store.accounts[0].proxy_url.as_deref(), Some("http://127.0.0.1:7890"));
    assert_eq!(store.accounts[1].proxy_url.as_deref(), Some("http://127.0.0.1:8888"));
    assert_eq!(store.accounts[2].proxy_url, None);
    assert_eq!(store.accounts[3].proxy_url, None);
    assert!(store.settings.minimize_to_tray);
    assert!(!store.settings.global_shortcut.is_empty());
  }

  #[test]
  fn migrate_custom_providers_settings_and_drops_orphans() {
    let raw = json!({
      "version": 2,
      "customProviders": [
        {
          "id": "custom-abcd1234",
          "name": "Gemini",
          "entryUrl": "https://gemini.google.com/"
        }
      ],
      "lastCommitted": {
        "providerId": "custom-abcd1234",
        "uuid": "00000000-0000-4000-8000-000000000010"
      },
      "settings": {
        "minimizeToTray": false,
        "globalShortcut": "Alt+Space"
      },
      "accounts": [
        {
          "providerId": "muse",
          "uuid": "00000000-0000-4000-8000-000000000001",
          "alias": "m1"
        },
        {
          "providerId": "custom-abcd1234",
          "uuid": "00000000-0000-4000-8000-000000000010",
          "alias": "gemini1"
        },
        {
          "providerId": "custom-deleted99",
          "uuid": "00000000-0000-4000-8000-000000000011",
          "alias": "orphan"
        }
      ]
    });

    let (store, dirty) = migrate_from_value(raw).expect("custom provider store should migrate cleanly");
    assert!(dirty);
    assert_eq!(store.custom_providers.len(), 1);
    assert_eq!(store.custom_providers[0].name, "Gemini");
    assert_eq!(
      store.last_committed.as_ref().map(|k| k.provider_id.as_str()),
      Some("custom-abcd1234")
    );
    assert_eq!(store.accounts.len(), 2);
    assert_eq!(store.accounts[0].alias, "m1");
    assert_eq!(store.accounts[1].alias, "gemini1");
    assert!(!store.settings.minimize_to_tray);
    assert_eq!(store.settings.global_shortcut, "Alt+Space");
  }

  #[test]
  fn migrate_topics_templates_and_webdav_auto_sync() {
    let raw = json!({
      "version": 2,
      "accounts": [
        {
          "providerId": "cue",
          "uuid": "00000000-0000-4000-8000-000000000077",
          "alias": "c1",
          "authState": "authenticated"
        }
      ],
      "cueDirectChats": [
        {
          "accountUuid": "00000000-0000-4000-8000-000000000077",
          "activeTopicId": "t-cur",
          "activeTopicTitle": "当前话题",
          "archivedTopics": [
            {
              "id": "t-1",
              "title": "旧话题",
              "updatedAtMs": 1700000000000u64,
              "messages": [
                {
                  "id": "m1",
                  "role": "user",
                  "content": "hello",
                  "createdAtMs": 1700000000000u64,
                  "status": "done"
                }
              ]
            }
          ],
          "messages": []
        }
      ],
      "promptTemplates": [
        {
          "id": "p1",
          "shortcut": "tldr",
          "title": "一句话总结",
          "content": "请总结："
        }
      ],
      "settings": {
        "webdav": {
          "url": "https://dav.example.com/dav/",
          "autoSyncEnabled": true,
          "autoPullOnStartup": false,
          "autoPushIntervalMins": 5,
          "autoIncludeProxy": true,
          "syncPassphrase": "secret"
        }
      }
    });
    let (store, _) = migrate_from_value(raw).expect("migrate topics/templates/webdav");
    assert_eq!(store.cue_direct_chats[0].active_topic_id.as_deref(), Some("t-cur"));
    assert_eq!(store.cue_direct_chats[0].archived_topics.len(), 1);
    assert_eq!(store.prompt_templates.len(), 1);
    assert_eq!(store.prompt_templates[0].shortcut, "tldr");
    assert!(store.settings.webdav.auto_sync_enabled);
    assert!(!store.settings.webdav.auto_pull_on_startup);
    assert_eq!(store.settings.webdav.auto_push_interval_mins, 5);
    assert!(store.settings.webdav.auto_include_proxy);
    assert_eq!(store.settings.webdav.sync_passphrase, "secret");
  }

  #[test]
  fn migrate_cookie_expiry_supports_camel_snake_and_clears_logged_out() {
    let raw = json!({
      "version": 2,
      "accounts": [
        {
          "providerId": "muse",
          "uuid": "00000000-0000-4000-8000-000000000021",
          "alias": "auth_camel",
          "authState": "authenticated",
          "cookieExpiresAtMs": 1800000000000u64,
          "cookieSessionOnly": false
        },
        {
          "providerId": "muse",
          "uuid": "00000000-0000-4000-8000-000000000022",
          "alias": "session_snake",
          "auth_state": "authenticated",
          "cookie_session_only": true
        },
        {
          "providerId": "muse",
          "uuid": "00000000-0000-4000-8000-000000000023",
          "alias": "logged_out_cleared",
          "authState": "logged_out",
          "cookieExpiresAtMs": 1800000000000u64,
          "cookieSessionOnly": true
        }
      ]
    });

    let (store, _) = migrate_from_value(raw).expect("migrate cookie expiry should succeed");
    assert_eq!(store.accounts.len(), 3);
    assert_eq!(store.accounts[0].cookie_expires_at_ms, Some(1_800_000_000_000));
    assert!(!store.accounts[0].cookie_session_only);
    assert_eq!(store.accounts[1].cookie_expires_at_ms, None);
    assert!(store.accounts[1].cookie_session_only);
    assert_eq!(store.accounts[2].cookie_expires_at_ms, None);
    assert!(!store.accounts[2].cookie_session_only);
  }

  #[test]
  fn migrate_group_chats_prunes_orphans_and_recovers_inflight_messages() {
    use super::GroupReplyStatus;

    let raw = json!({
      "version": 2,
      "accounts": [
        {
          "providerId": "muse",
          "uuid": "00000000-0000-4000-8000-000000000031",
          "alias": "m1",
          "authState": "authenticated"
        }
      ],
      "groupChats": [
        {
          "id": "g1",
          "name": "研究群",
          "members": [
            { "providerId": "muse", "uuid": "00000000-0000-4000-8000-000000000031" },
            { "providerId": "muse", "uuid": "00000000-0000-4000-8000-000000000031" },
            { "providerId": "hark", "uuid": "00000000-0000-4000-8000-000000000099" }
          ],
          "sharedContext": "  使用简体中文回答  ",
          "sharedSkills": [
            {
              "id": "sk1",
              "name": "严谨校验",
              "description": "检查边界条件",
              "content": "给出结论前说明前置条件",
              "enabled": true
            }
          ],
          "memberRoles": [
            {
              "member": { "providerId": "muse", "uuid": "00000000-0000-4000-8000-000000000031" },
              "role": "主架构师"
            },
            {
              "member": { "providerId": "hark", "uuid": "00000000-0000-4000-8000-000000000099" },
              "role": "已移除成员角色"
            }
          ],
          "messages": [
            {
              "id": "m_stream_partial",
              "role": "assistant",
              "senderName": "m1",
              "content": "partial reply",
              "status": "streaming"
            },
            {
              "id": "m_sending_empty",
              "role": "assistant",
              "senderName": "m1",
              "content": "",
              "status": "sending"
            },
            {
              "id": "m_queued_empty",
              "role": "assistant",
              "senderName": "m1",
              "content": "",
              "status": "queued"
            }
          ]
        }
      ]
    });

    let (store, dirty) = migrate_from_value(raw).expect("migrate groupChats should succeed");
    assert!(dirty);
    assert_eq!(store.group_chats.len(), 1);
    let g = &store.group_chats[0];
    assert_eq!(g.members.len(), 1);
    assert_eq!(g.members[0].uuid, "00000000-0000-4000-8000-000000000031");
    assert_eq!(g.shared_context, "使用简体中文回答");
    assert_eq!(g.shared_skills.len(), 1);
    assert_eq!(g.shared_skills[0].name, "严谨校验");
    assert_eq!(g.member_roles.len(), 1);
    assert_eq!(g.member_roles[0].role, "主架构师");
    assert_eq!(g.messages.len(), 3);
    assert_eq!(g.messages[0].status, GroupReplyStatus::Done);
    assert_eq!(g.messages[1].status, GroupReplyStatus::Error);
    assert!(g.messages[1].error.is_some());
    assert_eq!(g.messages[2].status, GroupReplyStatus::Error);
  }

  #[test]
  fn migrate_external_agents_workflow_and_thread_bindings_roundtrip() {
    use super::{ExternalAgentKind, GroupWorkflowMode};

    let raw = json!({
      "version": 2,
      "accounts": [
        {
          "providerId": "muse",
          "uuid": "00000000-0000-4000-8000-000000000041",
          "alias": "m1",
          "authState": "authenticated"
        }
      ],
      "externalAgents": [
        {
          "id": "00000000-0000-4000-8000-000000000051",
          "kind": "openai_api",
          "name": "DeepSeek-R",
          "baseUrl": "https://api.deepseek.com/v1",
          "apiKey": "sk-test",
          "model": "deepseek-chat"
        },
        {
          "id": "00000000-0000-4000-8000-000000000052",
          "kind": "local_cli",
          "name": "ClaudeCLI",
          "command": "claude",
          "args": ["-p"],
          "workdir": "/tmp"
        },
        {
          "id": "invalid-id",
          "kind": "local_cli",
          "name": "BadAgent"
        }
      ],
      "groupChats": [
        {
          "id": "g_hybrid",
          "name": "混合协同群",
          "members": [
            { "providerId": "muse", "uuid": "00000000-0000-4000-8000-000000000041" },
            { "providerId": "api", "uuid": "00000000-0000-4000-8000-000000000051" },
            { "providerId": "cli", "uuid": "00000000-0000-4000-8000-000000000052" }
          ],
          "workflowMode": "review",
          "maxRelayHops": 9,
          "threadBindings": [
            {
              "member": { "providerId": "muse", "uuid": "00000000-0000-4000-8000-000000000041" },
              "threadUrl": "https://muse.ai/c/thread-123",
              "updatedAtMs": 12345
            },
            {
              "member": { "providerId": "hark", "uuid": "00000000-0000-4000-8000-000000000099" },
              "threadUrl": "https://app.hark.com/chat"
            }
          ],
          "messages": [
            {
              "id": "m1",
              "role": "assistant",
              "sender": { "providerId": "api", "uuid": "00000000-0000-4000-8000-000000000051" },
              "senderName": "DeepSeek-R",
              "content": "review ok",
              "stageLabel": "交叉评审",
              "hopDepth": 1
            }
          ]
        }
      ]
    });

    let (store, dirty) = migrate_from_value(raw).expect("migrate hybrid store should succeed");
    assert!(dirty);
    assert_eq!(store.external_agents.len(), 2);
    assert_eq!(store.external_agents[0].kind, ExternalAgentKind::OpenaiApi);
    assert_eq!(store.external_agents[1].kind, ExternalAgentKind::LocalCli);
    assert_eq!(store.group_chats.len(), 1);
    let g = &store.group_chats[0];
    assert_eq!(g.members.len(), 3);
    assert_eq!(g.workflow_mode, GroupWorkflowMode::Review);
    assert_eq!(g.max_relay_hops, 3);
    assert_eq!(g.thread_bindings.len(), 1);
    assert_eq!(g.thread_bindings[0].thread_url, "https://muse.ai/c/thread-123");
    assert_eq!(g.messages[0].stage_label.as_deref(), Some("交叉评审"));
    assert_eq!(g.messages[0].hop_depth, 1);

    let reserialized = serde_json::to_value(&store).expect("serialize store");
    let (roundtrip, dirty2) = migrate_from_value(reserialized).expect("roundtrip migrate");
    assert!(!dirty2);
    assert_eq!(roundtrip.external_agents, store.external_agents);
    assert_eq!(roundtrip.group_chats[0].workflow_mode, GroupWorkflowMode::Review);
    assert_eq!(roundtrip.group_chats[0].thread_bindings, g.thread_bindings);
    assert!(!roundtrip.settings.auto_approve);

    let with_auto = serde_json::json!({
      "version": 1,
      "accounts": [],
      "settings": { "minimizeToTray": false, "autoApprove": true }
    });
    let (migrated_auto, _) = migrate_from_value(with_auto).expect("migrate settings with autoApprove");
    assert!(!migrated_auto.settings.minimize_to_tray);
    assert!(migrated_auto.settings.auto_approve);
  }

  #[test]
  fn migrate_lightweight_chat_and_multi_provider_direct_chats() {
    let raw = json!({
      "version": 2,
      "accounts": [
        {
          "providerId": "cue",
          "uuid": "00000000-0000-4000-8000-000000000061",
          "alias": "c1",
          "authState": "authenticated"
        },
        {
          "providerId": "hark",
          "uuid": "00000000-0000-4000-8000-000000000062",
          "alias": "h1",
          "authState": "authenticated",
          "lightweightChat": true
        },
        {
          "providerId": "muse",
          "uuid": "00000000-0000-4000-8000-000000000063",
          "alias": "m1",
          "authState": "authenticated",
          "lightweight_chat": true
        }
      ],
      "cueDirectChats": [
        {
          "accountUuid": "00000000-0000-4000-8000-000000000061",
          "messages": []
        },
        {
          "providerId": "hark",
          "accountUuid": "00000000-0000-4000-8000-000000000062",
          "threadUrl": "https://app.hark.com/chat/1",
          "messages": []
        },
        {
          "providerId": "muse",
          "accountUuid": "00000000-0000-4000-8000-000000000099",
          "messages": []
        }
      ]
    });

    let (store, _) = migrate_from_value(raw).expect("migrate lightweight direct chats");
    assert!(!store.accounts[0].lightweight_chat);
    assert!(store.accounts[1].lightweight_chat);
    assert!(store.accounts[2].lightweight_chat);
    assert_eq!(store.cue_direct_chats.len(), 2);
    assert_eq!(store.cue_direct_chats[0].provider_id, None);
    assert_eq!(
      store.cue_direct_chats[1].provider_id,
      Some(crate::providers::ProviderId::hark())
    );
  }

  #[test]
  fn migrate_notification_settings_defaults_and_preserves_overrides() {
    let legacy = json!({
      "version": 2,
      "accounts": [],
      "settings": { "minimizeToTray": true }
    });
    let (migrated, _) = migrate_from_value(legacy).expect("migrate legacy settings");
    assert!(migrated.settings.reply_notification_enabled);
    assert_eq!(migrated.settings.ui_zoom_percent, 100);
    assert!(migrated.settings.reply_sound_enabled);
    assert_eq!(migrated.settings.reply_sound_preset, "crystal");
    assert_eq!(migrated.settings.reply_sound_volume, 85);
    assert!(migrated.settings.reply_sound_custom_name.is_none());
    assert!(migrated.settings.reply_sound_custom_data_url.is_none());
    assert!(!migrated.settings.notify_only_when_background);

    let custom = json!({
      "version": 2,
      "accounts": [],
      "settings": {
        "uiZoomPercent": 85,
        "replyNotificationEnabled": false,
        "replySoundEnabled": false,
        "replySoundPreset": "marimba",
        "replySoundVolume": 95,
        "replySoundCustomName": "ding.wav",
        "replySoundCustomDataUrl": "data:audio/wav;base64,AAAA",
        "notifyOnlyWhenBackground": true
      }
    });
    let (migrated_custom, _) = migrate_from_value(custom).expect("migrate custom notification settings");
    assert!(!migrated_custom.settings.reply_notification_enabled);
    assert_eq!(migrated_custom.settings.ui_zoom_percent, 85);
    assert!(!migrated_custom.settings.reply_sound_enabled);
    assert_eq!(migrated_custom.settings.reply_sound_preset, "marimba");
    assert_eq!(migrated_custom.settings.reply_sound_volume, 95);
    assert_eq!(migrated_custom.settings.reply_sound_custom_name.as_deref(), Some("ding.wav"));
    assert_eq!(
      migrated_custom.settings.reply_sound_custom_data_url.as_deref(),
      Some("data:audio/wav;base64,AAAA")
    );
    assert!(migrated_custom.settings.notify_only_when_background);

    let invalid_preset = json!({
      "version": 2,
      "accounts": [],
      "settings": {
        "replySoundPreset": "unknown-tone"
      }
    });
    let (migrated_invalid, _) = migrate_from_value(invalid_preset).expect("migrate invalid preset");
    assert_eq!(migrated_invalid.settings.reply_sound_preset, "crystal");

    let zoom_clamp = json!({
      "version": 2,
      "accounts": [],
      "settings": { "uiZoomPercent": 40 }
    });
    let (migrated_low, _) = migrate_from_value(zoom_clamp).expect("migrate low zoom");
    assert_eq!(migrated_low.settings.ui_zoom_percent, 70);
    let zoom_high = json!({
      "version": 2,
      "accounts": [],
      "settings": { "uiZoomPercent": 220 }
    });
    let (migrated_high, _) = migrate_from_value(zoom_high).expect("migrate high zoom");
    assert_eq!(migrated_high.settings.ui_zoom_percent, 150);
  }

  #[test]
  fn stale_cards_are_recovered_even_without_orchestration_runs() {
    use super::{
      recover_orphan_orchestration_runs, AccountsStoreFile, GroupChatRecord, GroupReplyStatus,
    };
    let mut store = AccountsStoreFile::default();
    let group: GroupChatRecord = serde_json::from_value(json!({
      "id": "g-plain",
      "name": "普通群",
      "messages": [
        { "id": "m1", "role": "assistant", "senderName": "A", "content": "", "createdAtMs": 1, "status": "queued" },
        { "id": "m2", "role": "assistant", "senderName": "B", "content": "", "createdAtMs": 1, "status": "streaming" },
        { "id": "m3", "role": "assistant", "senderName": "C", "content": "", "createdAtMs": 1, "status": "waiting_approval" },
        { "id": "m4", "role": "assistant", "senderName": "D", "content": "done", "createdAtMs": 1, "status": "done" }
      ]
    }))
    .expect("group fixture");
    store.group_chats.push(group);

    // 没有任何协同 run：这一版也会回收僵尸卡片（v0.6.6 里被 `if recovered > 0` 挡住了）。
    assert_eq!(recover_orphan_orchestration_runs(&mut store), 0);
    let msgs = &store.group_chats[0].messages;
    assert_eq!(msgs[0].status, GroupReplyStatus::Error);
    assert_eq!(msgs[1].status, GroupReplyStatus::Error);
    assert_eq!(msgs[2].status, GroupReplyStatus::Error);
    assert_eq!(msgs[3].status, GroupReplyStatus::Done);
    assert!(msgs[0].error.as_deref().unwrap_or_default().contains("可点「重试」"));
  }

  #[test]
  fn corrupt_store_is_preserved_and_restored_from_backup() {
    use super::{load_or_migrate_store, save_store_atomic, AccountsStoreFile};
    let dir = std::env::temp_dir().join(format!(
      "genjudi-store-recover-{}-{}",
      std::process::id(),
      super::now_ms()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("accounts.json");

    let mut store = AccountsStoreFile::default();
    store.accounts.push(serde_json::from_value(json!({
      "providerId": "cue",
      "uuid": "00000000-0000-4000-8000-00000000aa01",
      "alias": "测试号",
      "createdAtMs": 1,
      "authState": "authenticated"
    }))
    .expect("account fixture"));
    // 第一次保存：主文件；第二次保存：主文件更新 + .bak 留下上一版。
    save_store_atomic(&path, &store).unwrap();
    save_store_atomic(&path, &store).unwrap();
    assert!(path.with_extension("json.bak").exists());

    std::fs::write(&path, "{ this is not json").unwrap();
    let loaded = load_or_migrate_store(&path);
    let notice = loaded.startup_notice.unwrap_or_default();
    assert!(notice.contains("自动备份"), "notice: {notice}");
    assert_eq!(loaded.store.accounts.len(), 1, "data must survive");
    // 坏文件必须留档，不能被静默覆盖。
    let preserved = std::fs::read_dir(&dir)
      .unwrap()
      .flatten()
      .any(|e| e.file_name().to_string_lossy().starts_with("accounts.json.corrupt."));
    assert!(preserved, "corrupt file must be preserved");
    // 恢复后主文件应已经写回可用内容。
    let reborn = std::fs::read_to_string(&path).unwrap_or_default();
    assert!(reborn.contains("测试号"), "primary must be rewritten");
    let _ = std::fs::remove_dir_all(&dir);
  }
}
