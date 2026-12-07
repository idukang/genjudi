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
    name: "Gemini",
    region: "global",
    entryUrl: "https://gemini.google.com/app",
    homepageUrl: "https://gemini.google.com/",
    hosts: ["google.com", "accounts.google.com", "gstatic.com", "googleusercontent.com"],
    iconBg: "#4285F4",
    iconFg: "#FFFFFF",
    mark: "G",
    noteZh: "Google 官方对话页；安卓端 Google 登录会被系统策略接管，建议先登录 Google 后在 App 内切换，或导入 Cookie。",
    noteEn: "Google's chat app. Android hands Google sign-in to the system browser; sign in first or import cookies.",
  },
  {
    id: "grok",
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
    noteZh: "腾讯元宝网页版；微信扫码或 QQ 账号登录。",
    noteEn: "Tencent Yuanbao web app; WeChat QR or QQ sign-in.",
  },
  {
    id: "chatglm",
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
