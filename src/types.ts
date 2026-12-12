export type ProviderId = string;
export type AuthState = "unknown" | "authenticated" | "logged_out";
export type ThemeMode = "system" | "light" | "dark";

export interface AccountKey {
  providerId: ProviderId;
  uuid: string;
}

export interface ProviderInfo {
  id: ProviderId;
  name: string;
  shortName: string;
  enabled: boolean;
  isCustom?: boolean;
  statusText: string;
  entryUrl: string;
  homepageUrl: string;
  callbackOrigins: string[];
  verifiedMethods: string[];
}

export type CloudSyncProvider = "webdav" | "http" | "cloudflare" | "github_gist";

export interface WebDavConfig {
  provider?: CloudSyncProvider;
  url: string;
  username: string;
  password: string;
  filename: string;
  authHeaderName?: string;
  authToken?: string;
  gistId?: string;
  slotId?: string;
  autoSyncEnabled?: boolean;
  autoPullOnStartup?: boolean;
  autoPushOnAuth?: boolean;
  autoPullOnResume?: boolean;
  autoPushIntervalMins?: number;
  autoIncludeProxy?: boolean;
  syncPassphrase?: string;
  lastSyncAtMs?: number;
  lastRemoteExportedAtMs?: number;
  lastSyncStatus?: string;
}

export interface DirectChatTopic {
  id: string;
  title: string;
  threadUrl?: string | null;
  lastRemoteEventId?: string | null;
  updatedAtMs: number;
  messages: GroupChatMessage[];
}

export interface PromptTemplate {
  id: string;
  shortcut: string;
  title: string;
  content: string;
}

export interface CustomProviderRecord {
  id: string;
  name: string;
  shortName: string;
  entryUrl: string;
  allowedHosts: string[];
  createdAtMs: number;
}

export interface NotificationClickTarget {
  kind: "direct" | "group" | "test" | string;
  providerId: string | null;
  accountUuid: string | null;
  groupId: string | null;
}

export interface RelayProxyConfig {
  enabled: boolean;
  poolId?: string | null;
  nodeId?: string | null;
  manualUrl?: string | null;
  bypassTun?: boolean;
}

export interface AppSettings {
  minimizeToTray: boolean;
  globalShortcut: string;
  autoApprove: boolean;
  isolateSameProxyKeepAlive: boolean;
  silentSyncIntervalMins: number;
  enableProtocolTransport?: boolean;
  uiZoomPercent?: number;
  replyNotificationEnabled?: boolean;
  replySoundEnabled?: boolean;
  replySoundPreset?: string;
  replySoundVolume?: number;
  replySoundCustomName?: string | null;
  replySoundCustomDataUrl?: string | null;
  notifyOnlyWhenBackground?: boolean;
  relayProxy?: RelayProxyConfig;
  webdav?: WebDavConfig;
}

export interface AiReplyNotificationPayload {
  kind: "direct" | "group" | "test";
  title: string;
  body: string;
  providerId: string | null;
  accountUuid: string | null;
  groupId: string | null;
  playSound: boolean;
  showPopup: boolean;
  onlyWhenBackground: boolean;
}

export interface ProxyTestResult {
  ok: boolean;
  latencyMs: number;
  statusCode: number | null;
  targetHost: string;
  usedProxy: boolean;
  message: string;
  exitIp?: string;
  exitLocation?: string;
  routeLabel?: string;
}

export interface QuotaDetail {
  planLabel: string;
  planValue: string;
  planSubtext: string | null;
  planUsedPercent: number | null;
  extraLabel: string | null;
  extraValue: string | null;
  extraSubtext: string | null;
  extraUsedPercent: number | null;
}

export interface SubscriptionNode {
  id: string;
  name: string;
  protocol: string;
  server: string;
  port: number;
  outbound: unknown;
  enabled: boolean;
}

export interface ProxyPool {
  id: string;
  name: string;
  proxies: string[];
  timezone: string | null;
  subscriptionUrl?: string | null;
  nodeFilter?: string | null;
  subscriptionNodes?: SubscriptionNode[];
  subscriptionUpdatedAtMs?: number | null;
  bypassTun?: boolean;
}

export interface CueAgentProfile {
  agentUid: string;
  sessionUid: string;
  name: string;
  description?: string | null;
  avatarUrl?: string | null;
  isManus: boolean;
  isCustom?: boolean;
  rolePrompt?: string | null;
}

export interface AccountRecord {
  providerId: ProviderId;
  uuid: string;
  alias: string;
  createdAtMs: number;
  autoAlias: boolean;
  proxyUrl: string | null;
  proxyViaRelay?: boolean;
  proxyPoolId?: string | null;
  proxyPoolNodeId?: string | null;
  timezone: string | null;
  avatarUrl: string | null;
  quotaText: string | null;
  quotaPercent: number | null;
  quotaDetail: QuotaDetail | null;
  authState: AuthState;
  cookieExpiresAtMs: number | null;
  cookieSessionOnly: boolean;
  lightweightChat?: boolean;
  cueAgents?: CueAgentProfile[];
  activeCueAgentUid?: string | null;
}

export interface ConflictItem {
  uuid: string;
  providers: ProviderId[];
}

export type GroupReplyStatus =
  | "queued"
  | "sending"
  | "streaming"
  | "waiting_approval"
  | "done"
  | "needs_auth"
  | "error";

export interface GroupSharedSkill {
  id: string;
  name: string;
  description: string;
  content: string;
  enabled: boolean;
}

export interface GroupMemberRole {
  member: AccountKey;
  role: string;
  cueAgentUid?: string | null;
  /** 公司构架式岗位（如「产品经理」）。 */
  title?: string;
  /** 岗位职责，会注入给对应 AI。 */
  duty?: string;
  layer?: GroupOrgLayer;
}

export type GroupWorkflowMode =
  | "parallel"
  | "review"
  | "a2a_relay"
  | "pipeline"
  | "cross_review";

/** 公司构架层级：执行层 → 审核/质检层 → 决策汇总层。 */
export type GroupOrgLayer = "exec" | "review" | "lead";

export type GroupOrchestrationKind = "pipeline" | "cross_review";

export type GroupOrchestrationRunStatus =
  | "running"
  | "paused"
  | "done"
  | "failed"
  | "cancelled";

export type GroupOrchestrationStepStatus =
  | "pending"
  | "running"
  | "waiting"
  | "awaiting_confirmation"
  | "done"
  | "failed"
  | "skipped";

/** 风险分级：资金 > 删除/注销 > 对外发送 > 安全。 */
export type RiskLevel = "safe" | "outbound" | "destructive" | "money";

export type StepConfirmation = "not_required" | "required" | "confirmed";

export interface RunBudgetState {
  maxStepRuns: number;
  maxTotalChars: number;
  stepRuns: number;
  totalChars: number;
}

export interface CompletedSensitiveStep {
  stepId: string;
  fingerprint: string;
  level: RiskLevel;
  label: string;
  atMs: number;
}

export interface GroupRolePreset {
  id: string;
  title: string;
  duty: string;
  layer: GroupOrgLayer;
}

export interface GroupOrgTemplateStep {
  label: string;
  roleTitle: string;
  roleDuty: string;
  layer: GroupOrgLayer;
  instruction: string;
  member?: AccountKey | null;
}

export interface GroupOrgTemplate {
  id: string;
  name: string;
  description: string;
  kind: GroupOrchestrationKind;
  steps: GroupOrgTemplateStep[];
  createdAtMs?: number;
}

export interface GroupOrchestrationStep {
  id: string;
  label: string;
  roleTitle: string;
  roleDuty: string;
  layer: GroupOrgLayer;
  member: AccountKey;
  instruction: string;
  messageId: string;
  status: GroupOrchestrationStepStatus;
  output: string;
  error?: string | null;
  startedAtMs?: number | null;
  durationMs?: number | null;
  riskLevel?: RiskLevel;
  riskTerms?: string[];
  confirmation?: StepConfirmation;
  attemptCount?: number;
  failureFingerprint?: string | null;
  failureStreak?: number;
}

export interface GroupOrchestrationRun {
  id: string;
  kind: GroupOrchestrationKind;
  title: string;
  prompt: string;
  status: GroupOrchestrationRunStatus;
  steps: GroupOrchestrationStep[];
  judgeStepId?: string | null;
  conclusion: string;
  userMsgId: string;
  templateName?: string | null;
  createdAtMs: number;
  updatedAtMs: number;
  budget?: RunBudgetState;
  completedSensitiveSteps?: CompletedSensitiveStep[];
  haltCode?: string | null;
  haltDetail?: string | null;
}

export interface GroupOrchestrationStepDraft {
  label: string;
  roleTitle: string;
  roleDuty: string;
  layer: GroupOrgLayer;
  member: AccountKey;
  instruction: string;
}

export interface GroupOrchestrationRequest {
  kind: GroupOrchestrationKind;
  title: string;
  prompt: string;
  steps: GroupOrchestrationStepDraft[];
  templateName?: string | null;
}

export interface GroupThreadBinding {
  member: AccountKey;
  threadUrl: string;
  updatedAtMs: number;
}

export type ExternalAgentKind = "openai_api" | "local_cli";

export interface ExternalAgentRecord {
  id: string;
  kind: ExternalAgentKind;
  name: string;
  baseUrl: string;
  apiKey: string;
  model: string;
  command: string;
  args: string[];
  workdir: string | null;
  createdAtMs: number;
}

export interface SiteAdapterConfig {
  id: string;
  name: string;
  hostPatterns: string[];
  composerSelectors: string[];
  sendButtonSelectors: string[];
  stopButtonSelectors: string[];
  messageListSelectors: string[];
  assistantMessageSelectors: string[];
  newChatSelectors: string[];
  newChatUrl: string | null;
  threadUrlPatterns: string[];
  transientStatusWords: string[];
  chatApiPatterns: string[];
  preferEnterSubmit: boolean;
  asyncAgent?: boolean;
}

export interface SiteAdaptersSnapshot {
  adapters: SiteAdapterConfig[];
  overridePath: string;
  hasOverrides: boolean;
  overrideJson: string;
}

export interface GroupMediaAttachment {
  kind: "image" | "video" | "file" | string;
  url: string;
  mimeType?: string | null;
  name?: string | null;
}

export interface DirectApprovalOption {
  label: string;
  decision: string;
  destructive: boolean;
}

export interface DirectApprovalRequest {
  provider: string;
  approvalId: string;
  conversationId?: string | null;
  dispatchId?: string | null;
  displayHint?: string | null;
  messageRevision?: number | null;
  summary: string;
  options: DirectApprovalOption[];
  requestedAtMs?: number;
  riskLevel?: RiskLevel;
  riskTerms?: string[];
}

export interface DirectUploadAttachment {
  name: string;
  mimeType: string;
  dataBase64: string;
  size: number;
}

export interface GroupChatMessage {
  id: string;
  role: "user" | "assistant" | string;
  sender: AccountKey | null;
  senderName: string;
  content: string;
  createdAtMs: number;
  status: GroupReplyStatus;
  targets: AccountKey[];
  error: string | null;
  stageLabel?: string | null;
  hopDepth?: number;
  autoRoutedChannel?: string | null;
  media?: GroupMediaAttachment[];
  pendingApproval?: DirectApprovalRequest | null;
  startedAtMs?: number | null;
  durationMs?: number | null;
  adopted?: boolean;
}

export interface GroupChatRecord {
  id: string;
  name: string;
  members: AccountKey[];
  createdAtMs: number;
  messages: GroupChatMessage[];
  sharedContext: string;
  sharedSkills: GroupSharedSkill[];
  memberRoles: GroupMemberRole[];
  workflowMode?: GroupWorkflowMode;
  maxRelayHops?: number;
  /** 自动接力（agent → agent @ 传递）的跳数上限，默认 8。 */
  maxAgentHops?: number;
  /** 跨 AI 交接包；非空表示这个群是从别的会话交接过来的。 */
  handoffContext?: string;
  threadBindings?: GroupThreadBinding[];
  orchestration?: GroupOrchestrationRun | null;
}

export interface CueDirectChatRecord {
  providerId?: ProviderId | null;
  accountUuid: string;
  threadUrl?: string | null;
  activeTopicId?: string | null;
  activeTopicTitle?: string | null;
  archivedTopics?: DirectChatTopic[];
  messages: GroupChatMessage[];
}

export interface AccountPageError {
  providerId: ProviderId;
  uuid: string;
  message: string;
}

export interface ManagerSnapshot {
  platform: string;
  providers: ProviderInfo[];
  accounts: AccountRecord[];
  selectedProviderId: ProviderId;
  activeAccount: AccountKey | null;
  switchingAccount: AccountKey | null;
  warmAccounts: AccountKey[];
  lastCommitted: AccountKey | null;
  pendingCleanup: AccountKey[];
  conflicts: ConflictItem[];
  notice: string | null;
  modalActive: boolean;
  settings: AppSettings;
  globalShortcutActive: boolean;
  globalShortcutError: string | null;
  groupChats: GroupChatRecord[];
  activeGroupId: string | null;
  externalAgents: ExternalAgentRecord[];
  cueDirectChats?: CueDirectChatRecord[];
  proxyPools?: ProxyPool[];
  accountErrors?: AccountPageError[];
  cueBrowserWaitingUuid?: string | null;
  harkBrowserWaitingUuid?: string | null;
  dotBrowserWaitingUuid?: string | null;
  dotOauthAuthorizeUrl?: string | null;
  officialRelayUrl?: string | null;
  protocolCaptureEnabled?: boolean;
  customProviders?: CustomProviderRecord[];
  promptTemplates?: PromptTemplate[];
  rolePresets?: GroupRolePreset[];
  orgTemplates?: GroupOrgTemplate[];
}

export interface UpdateCheckResult {
  currentVersion: string;
  latestVersion: string;
  hasUpdate: boolean;
  releaseNotes: string;
  pubDate: string | null;
  downloadUrl: string | null;
  sha256: string | null;
  filename: string | null;
  size: number | null;
  releasePageUrl: string;
}

export interface UpdateProgressEvent {
  stage: string;
  downloaded: number;
  total: number | null;
  percent: number | null;
  message: string;
}

export interface InstallUpdateOutcome {
  status: string;
  message: string;
}

export interface DownloadNoticeEvent {
  id: number;
  filename: string;
  status: "started" | "completed" | "failed";
  error?: string | null;
}

export interface ExportSyncBundleResponse {
  filename: string;
  savedPath: string | null;
  downloadId: number | null;
  bundleJson: string;
  accountCount: number;
  cookieAccountCount: number;
}

export interface SyncImportSummary {
  addedAccounts: number;
  updatedAccounts: number;
  importedCookieAccounts: number;
  skippedCookieAccounts: number;
  mergedGroups: number;
  mergedExternalAgents: number;
}

export interface ImportSyncBundleResponse {
  snapshot: ManagerSnapshot;
  summary: SyncImportSummary;
}

export interface LanSyncShareInfo {
  mode?: "lan" | "relay";
  relayUrl?: string | null;
  address: string;
  passphrase: string;
  syncUri: string;
  qrSvg: string;
  expiresAtMs: number;
  maxDownloads: number;
  accountCount: number;
  cookieAccountCount: number;
}

export interface ScanQrResult {
  content: string;
  cancelled: boolean;
}

export interface CloudSyncTestResult {
  ok: boolean;
  remoteUrl: string;
  fileExists: boolean;
  resolvedGistId?: string | null;
  message: string;
}

export interface CloudSyncPushResult {
  remoteUrl: string;
  resolvedGistId?: string | null;
  accountCount: number;
  cookieAccountCount: number;
  sizeBytes: number;
}

export interface CloudSyncConfigQrResult {
  configUri: string;
  qrSvg: string;
}

export interface WebDavTestResult {
  ok: boolean;
  remoteUrl: string;
  fileExists: boolean;
  message: string;
}

export interface WebDavPushResult {
  remoteUrl: string;
  accountCount: number;
  cookieAccountCount: number;
  sizeBytes: number;
}

