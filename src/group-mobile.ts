/**
 * 手机端群聊成员的执行能力判定。
 *
 * 与 Rust 侧 `SessionManager::mobile_member_can_execute_locked` 必须保持一致：
 * 手机上没有多标签 WebView 注入，网页账号无法在群聊里自动执行，只有
 * 「OpenAI 兼容 API 成员」与「协议账号」能参与自动接力。
 *
 * 把这条规则放在独立模块里，一是前后端同一套判定、二是可以被 `node --test` 直接覆盖，
 * 避免再出现「界面写着支持网页账号、发出去才失败」的情况。
 */

/** 走原生协议、不依赖网页注入的服务（与后端 ProviderId::is_* 列表对齐）。 */
export const PROTOCOL_PROVIDER_IDS: ReadonlySet<string> = new Set([
  "cue",
  "xiaodou",
  "dot",
  "hark",
  "muse",
]);

/** 无需任何开关就必须走协议的服务。 */
const ALWAYS_PROTOCOL_PROVIDER_IDS: ReadonlySet<string> = new Set(["cue", "xiaodou", "dot"]);

export interface MemberExecutableFlags {
  providerId: string;
  /** 账号是否开启「原生轻量单聊」（Hark / Muse 会因此走协议卡片）。 */
  lightweightChat?: boolean;
  /** 设置里的全局「协议直连」开关。 */
  enableProtocolTransport?: boolean;
}

/** 非 API 成员：该账号是否走原生协议（手机端可自动执行）。 */
export function isProtocolExecutableMember(flags: MemberExecutableFlags): boolean {
  if (!PROTOCOL_PROVIDER_IDS.has(flags.providerId)) return false;
  if (ALWAYS_PROTOCOL_PROVIDER_IDS.has(flags.providerId)) return true;
  return Boolean(flags.lightweightChat) || Boolean(flags.enableProtocolTransport);
}

export interface MobileMemberFlags extends MemberExecutableFlags {
  /** 是否是 API / CLI 这类外部成员。 */
  isExternal: boolean;
  /** 外部成员的种类（仅 isExternal 为真时有意义）。 */
  externalKind?: "openai_api" | "local_cli" | null;
}

/** 手机端能否自动执行该成员的回合：OpenAI 兼容 API 成员或协议账号。 */
export function isMobileExecutableMember(flags: MobileMemberFlags): boolean {
  if (flags.isExternal) return flags.externalKind === "openai_api";
  return isProtocolExecutableMember(flags);
}

/** 手机端群聊的成员选择提示文案（桌面端保持原有的「混合协同」说法）。 */
export const MOBILE_GROUP_PICKER_HINT_TEMPLATE =
  "手机端群聊只支持协议账号（Cue / 小豆 / Dot / Hark / Muse）与 API 成员；网页账号仅桌面端群聊（已选 {0}/30）。";
