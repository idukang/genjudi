/**
 * 「更多主流 AI 平台」网页版预设目录。
 *
 * 这里的平台都通过 App 内置的“自定义隔离网页站点”机制接入：
 * 每家平台一条 `entryUrl`（网页对话入口）+ 一组额外放行的登录跳转域名，
 * 一键添加后会立刻生成一个待登录账号，各自使用独立的 WebView Profile，互不串号。
 *
 * 约定：
 * - 只写官方域名，不带任何返利 / 推广 / UTM 参数；
 * - `hosts` 里写登录、OAuth、静态资源需要经过的额外域名（子域名已由父域匹配）；
 * - 新增条目后跑 `node --test tests/web-presets.test.mjs`。
 */

export type WebPresetRegion = "global" | "china";

/**
 * 安卓内嵌 WebView 里实际能用的首选登录方式。
 * - phone：手机号验证码
 * - email：邮箱验证码 / 邮箱密码
 * - password：账号密码（平台自有账号）
 * - wechat_qr：页面内微信二维码（需手机装微信 App 扫码）
 * - google_system：只能用 Google 登录，安卓需到系统浏览器完成
 * - cookie：App 内无法登录，需在桌面浏览器登录后导入 Cookie
 */
export type WebPresetMobileLogin =
  | "phone"
  | "email"
  | "password"
  | "wechat_qr"
  | "google_system"
  | "cookie";

export const WEB_PRESET_MOBILE_LOGIN_LABELS: Record<
  WebPresetMobileLogin,
  { zh: string; en: string }
> = {
  phone: { zh: "手机号验证码", en: "Phone code" },
  email: { zh: "邮箱验证码 / 密码", en: "Email code / password" },
  password: { zh: "账号密码", en: "Account password" },
  wechat_qr: { zh: "微信扫码（需微信 App）", en: "WeChat QR (needs WeChat app)" },
  google_system: { zh: "Google 登录（限系统浏览器）", en: "Google (system browser only)" },
  cookie: { zh: "导入 Cookie", en: "Import cookies" },
};

export interface WebAiPreset {
  /** 稳定标识，测试与界面按它查找；改文案不要改 id。 */
  id: string;
  /** 服务名，同时作为自定义服务名与默认账号别名。 */
  name: string;
  region: WebPresetRegion;
  /** 网页对话入口（必须是 https）。 */
  entryUrl: string;
  /** 官网首页，仅供展示与“打开官网”。 */
  homepageUrl: string;
  /** 额外放行的登录 / 静态资源域名。 */
  hosts: string[];
  /** 徽标底色与文字色、展示用短标记。 */
  iconBg: string;
  iconFg: string;
  mark: string;
  noteZh: string;
  noteEn: string;
  /** 安卓 WebView 里首选、可用的登录方式（如实标注能力边界）。 */
  mobileLogin: WebPresetMobileLogin;
  /** 预留占位：不提供任何外部网页 / API 入口，界面只展示说明。 */
  reserved?: boolean;
}

export const WEB_PRESET_REGION_LABELS: Record<WebPresetRegion, { zh: string; en: string }> = {
  global: { zh: "国际主流", en: "International" },
  china: { zh: "国内主流", en: "Mainland China" },
};

export const WEB_AI_PRESETS: readonly WebAiPreset[] = [
  {
    id: "claude",
    mobileLogin: "email",
    name: "Claude",
    region: "global",
    entryUrl: "https://claude.ai/new",
    homepageUrl: "https://claude.ai/",
    hosts: ["anthropic.com", "claude.ai"],
    iconBg: "#D97757",
    iconFg: "#FFFFFF",
    mark: "C",
    noteZh: "Anthropic 官方网页版；支持邮箱验证码登录，Google 登录在安卓需借助系统浏览器。",
    noteEn: "Anthropic's web app; email code sign-in works in the app, Google sign-in opens the system browser on Android.",
  },
  {
    id: "gemini",
    mobileLogin: "google_system",
    name: "Gemini",
    region: "global",
    entryUrl: "https://gemini.google.com/app",
    homepageUrl: "https://gemini.google.com/",
    hosts: ["google.com", "accounts.google.com", "gstatic.com", "googleusercontent.com"],
    iconBg: "#4285F4",
    iconFg: "#FFFFFF",
    mark: "G",
    noteZh: "只能 Google 登录：安卓内嵌浏览器无法完成授权，请到系统浏览器登录后「导入 Cookie」，或改用 Gemini API 成员。",
    noteEn: "Google sign-in only; Android blocks it inside embedded WebViews. Sign in via system browser and import cookies, or use a Gemini API member.",
  },
  {
    id: "grok",
    mobileLogin: "password",
    name: "Grok",
    region: "global",
    entryUrl: "https://grok.com/",
    homepageUrl: "https://grok.com/",
    hosts: ["grok.com", "x.ai", "accounts.x.ai", "x.com", "twitter.com"],
    iconBg: "#111111",
    iconFg: "#FFFFFF",
    mark: "X",
    noteZh: "xAI 官方 Grok 网页版；可用 X 账号或邮箱登录。",
    noteEn: "xAI's Grok web app; sign in with an X account or email.",
  },
  {
    id: "perplexity",
    mobileLogin: "email",
    name: "Perplexity",
    region: "global",
    entryUrl: "https://www.perplexity.ai/",
    homepageUrl: "https://www.perplexity.ai/",
    hosts: ["perplexity.ai", "pplx.ai"],
    iconBg: "#20808D",
    iconFg: "#FFFFFF",
    mark: "P",
    noteZh: "带联网检索的问答产品；支持邮箱验证码与 Google / Apple 登录。",
    noteEn: "Search-grounded answers; email code plus Google / Apple sign-in.",
  },
  {
    id: "poe",
    mobileLogin: "email",
    name: "Poe",
    region: "global",
    entryUrl: "https://poe.com/",
    homepageUrl: "https://poe.com/",
    hosts: ["poe.com", "poecdn.net", "quora.com"],
    iconBg: "#5D5CDE",
    iconFg: "#FFFFFF",
    mark: "P",
    noteZh: "Quora 的多模型聚合聊天平台，一个账号可切换多家模型。",
    noteEn: "Quora's multi-model chat platform; one account switches between many models.",
  },
  {
    id: "copilot",
    mobileLogin: "password",
    name: "Microsoft Copilot",
    region: "global",
    entryUrl: "https://copilot.microsoft.com/",
    homepageUrl: "https://copilot.microsoft.com/",
    hosts: [
      "microsoft.com",
      "live.com",
      "login.microsoftonline.com",
      "login.live.com",
      "account.live.com",
      "msn.com",
      "bing.com",
    ],
    iconBg: "#0078D4",
    iconFg: "#FFFFFF",
    mark: "Co",
    noteZh: "微软官方 Copilot 网页版；用 Microsoft 个人账号或工作账号登录。",
    noteEn: "Microsoft's Copilot web app; sign in with a personal or work Microsoft account.",
  },
  {
    id: "huggingchat",
    mobileLogin: "email",
    name: "HuggingChat",
    region: "global",
    entryUrl: "https://huggingface.co/chat",
    homepageUrl: "https://huggingface.co/chat",
    hosts: ["huggingface.co", "hf.co", "hf.space"],
    iconBg: "#FFD21E",
    iconFg: "#111111",
    mark: "🤗",
    noteZh: "Hugging Face 开源模型聊天入口，可免费使用多家开源模型。",
    noteEn: "Hugging Face's chat for open models, free to use with many model choices.",
  },
  {
    id: "wabi",
    mobileLogin: "email",
    name: "Wabi",
    region: "global",
    entryUrl: "https://wabi.ai/",
    homepageUrl: "https://wabi.ai/",
    hosts: ["wabi.ai"],
    iconBg: "#0EA5A5",
    iconFg: "#FFFFFF",
    mark: "W",
    noteZh: "Wabi 网页版（含 wabi.ai 子域），首次打开请在独立网页里完成登录。",
    noteEn: "Wabi web app (including wabi.ai subdomains); sign in once inside its isolated page.",
  },
  {
    id: "deepseek",
    mobileLogin: "phone",
    name: "DeepSeek",
    region: "china",
    entryUrl: "https://chat.deepseek.com/",
    homepageUrl: "https://www.deepseek.com/",
    hosts: ["deepseek.com", "open.weixin.qq.com", "long.weixin.qq.com"],
    iconBg: "#4D6BFE",
    iconFg: "#FFFFFF",
    mark: "DS",
    noteZh: "深度求索官方对话页；手机号 / 微信登录，国内直连无需代理。",
    noteEn: "DeepSeek's official chat; phone or WeChat sign-in, reachable from mainland China.",
  },
  {
    id: "kimi",
    mobileLogin: "phone",
    name: "Kimi",
    region: "china",
    entryUrl: "https://www.kimi.com/",
    homepageUrl: "https://www.kimi.com/",
    hosts: ["kimi.com", "moonshot.cn", "open.weixin.qq.com"],
    iconBg: "#1F2329",
    iconFg: "#FFFFFF",
    mark: "K",
    noteZh: "月之暗面 Kimi 网页版；手机号验证码或微信扫码登录。",
    noteEn: "Moonshot's Kimi web app; phone code or WeChat QR sign-in.",
  },
  {
    id: "qwen",
    mobileLogin: "password",
    name: "通义千问 Qwen",
    region: "china",
    entryUrl: "https://chat.qwen.ai/",
    homepageUrl: "https://chat.qwen.ai/",
    hosts: ["qwen.ai", "aliyun.com", "taobao.com", "login.taobao.com", "login.alibaba.com"],
    iconBg: "#615CED",
    iconFg: "#FFFFFF",
    mark: "Q",
    noteZh: "阿里通义千问网页版；可用阿里云 / 淘宝等阿里系账号登录。",
    noteEn: "Alibaba's Qwen web app; sign in with an Alibaba Cloud or Taobao account.",
  },
  {
    id: "yuanbao",
    mobileLogin: "wechat_qr",
    name: "腾讯元宝",
    region: "china",
    entryUrl: "https://yuanbao.tencent.com/",
    homepageUrl: "https://yuanbao.tencent.com/",
    hosts: [
      "tencent.com",
      "qq.com",
      "weixin.qq.com",
      "open.weixin.qq.com",
      "ptlogin2.qq.com",
      "xui.ptlogin2.qq.com",
    ],
    iconBg: "#1E6FFF",
    iconFg: "#FFFFFF",
    mark: "元",
    noteZh: "腾讯元宝网页版；页面内微信二维码扫码（需手机装微信），或 QQ 账号密码登录。",
    noteEn: "Tencent Yuanbao web app; scan the in-page WeChat QR (WeChat app required) or sign in with a QQ password.",
  },
  {
    id: "chatglm",
    mobileLogin: "phone",
    name: "智谱清言",
    region: "china",
    entryUrl: "https://chatglm.cn/",
    homepageUrl: "https://chatglm.cn/",
    hosts: ["chatglm.cn", "zhipuai.cn", "bigmodel.cn", "open.weixin.qq.com"],
    iconBg: "#3859FF",
    iconFg: "#FFFFFF",
    mark: "智",
    noteZh: "智谱 AI 清言网页版；手机号或微信登录。",
    noteEn: "Zhipu AI's ChatGLM web app; phone or WeChat sign-in.",
  },
  {
    id: "yiyan",
    mobileLogin: "password",
    name: "文心一言",
    region: "china",
    entryUrl: "https://yiyan.baidu.com/",
    homepageUrl: "https://yiyan.baidu.com/",
    hosts: ["baidu.com", "passport.baidu.com", "wappass.baidu.com", "bdstatic.com"],
    iconBg: "#2932E1",
    iconFg: "#FFFFFF",
    mark: "文",
    noteZh: "百度文心一言网页版；用百度账号登录。",
    noteEn: "Baidu's ERNIE Bot web app; sign in with a Baidu account.",
  },
  {
    id: "minimax",
    mobileLogin: "phone",
    name: "MiniMax 海螺",
    region: "china",
    entryUrl: "https://chat.minimaxi.com/",
    homepageUrl: "https://www.minimaxi.com/",
    hosts: ["minimaxi.com", "minimax.io", "hailuoai.com"],
    iconBg: "#FF5C35",
    iconFg: "#FFFFFF",
    mark: "M",
    noteZh: "MiniMax 对话 / 海螺网页版；手机号验证码登录。",
    noteEn: "MiniMax / Hailuo web app; phone code sign-in.",
  },
  {
    id: "pickle",
    mobileLogin: "cookie",
    name: "Pickle",
    region: "global",
    entryUrl: "",
    homepageUrl: "",
    hosts: [],
    iconBg: "#6B8E23",
    iconFg: "#FFFFFF",
    mark: "🥒",
    noteZh: "预留占位 · 暂未开放外部入口",
    noteEn: "Reserved · Coming soon",
    reserved: true,
  },
];

/** 需要在界面上展示的“可一键添加”平台（不含预留占位）。 */
export const ADDABLE_WEB_PRESETS: readonly WebAiPreset[] = WEB_AI_PRESETS.filter(
  (p) => !p.reserved
);

export function webPresetsByRegion(region: WebPresetRegion): WebAiPreset[] {
  return WEB_AI_PRESETS.filter((p) => p.region === region);
}

export function webPresetById(id: string): WebAiPreset | undefined {
  return WEB_AI_PRESETS.find((p) => p.id === id);
}

/** 按自定义服务名反查预设，用于给已添加的站点画同款徽标。 */
export function webPresetByName(name: string): WebAiPreset | undefined {
  const clean = name.trim().toLowerCase();
  if (!clean) return undefined;
  return WEB_AI_PRESETS.find((p) => p.name.trim().toLowerCase() === clean);
}

const AFFILIATE_PARAM_MARKERS = ["ref=", "aff=", "utm_", "invite", "promo", "coupon"];

function isOfficialHttpsUrl(raw: string): boolean {
  const trimmed = raw.trim();
  if (!trimmed) return false;
  if (AFFILIATE_PARAM_MARKERS.some((marker) => trimmed.toLowerCase().includes(marker))) return false;
  try {
    const url = new URL(trimmed);
    return url.protocol === "https:";
  } catch {
    return false;
  }
}

function normalizeHost(raw: string): string {
  return raw
    .trim()
    .toLowerCase()
    .replace(/^https?:\/\//, "")
    .replace(/^(\*\.)+/, "")
    .split("/")[0]
    .trim();
}

/** 校验整份目录：id 唯一、外链合规、可添加平台字段完整。 */
export function validateWebPresetCatalog(
  presets: readonly WebAiPreset[] = WEB_AI_PRESETS
): string[] {
  const problems: string[] = [];
  const seen = new Set<string>();
  for (const preset of presets) {
    if (seen.has(preset.id)) problems.push(`duplicate id: ${preset.id}`);
    seen.add(preset.id);
    if (!preset.name.trim()) problems.push(`${preset.id}: empty name`);
    if (!preset.noteZh.trim() || !preset.noteEn.trim()) problems.push(`${preset.id}: missing notes`);
    if (!Object.hasOwn(WEB_PRESET_MOBILE_LOGIN_LABELS, preset.mobileLogin)) {
      problems.push(`${preset.id}: bad mobileLogin ${preset.mobileLogin}`);
    }
    if (preset.reserved) continue;
    if (!isOfficialHttpsUrl(preset.entryUrl)) problems.push(`${preset.id}: unsafe entryUrl`);
    if (!isOfficialHttpsUrl(preset.homepageUrl)) problems.push(`${preset.id}: unsafe homepageUrl`);
    if (preset.hosts.length === 0) problems.push(`${preset.id}: no hosts`);
    for (const host of preset.hosts) {
      const clean = normalizeHost(host);
      if (!clean || clean === "*" || !clean.includes(".")) {
        problems.push(`${preset.id}: bad host ${host}`);
      }
    }
    if (!preset.mark.trim()) problems.push(`${preset.id}: empty mark`);
  }
  return problems;
}
