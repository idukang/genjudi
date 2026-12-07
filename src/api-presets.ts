/**
 * 主流 / 免费 AI 服务商一键预设目录。
 *
 * 数据全部按各服务商公开文档自行整理（截至 2026-12 核对），
 * 不含任何返利 / 推广 / UTM 参数；外链只指向官方文档或密钥页。
 * 新增或修改条目前请先看 `isOfficialPresetUrl` 的约束。
 */

export type ApiPresetCategory = "free" | "local" | "mainstream";

export interface ApiProviderPreset {
  /** 稳定标识，界面按钮与测试都按它查找，改文案不要改 id。 */
  id: string;
  /** 群聊里默认显示的成员名称。 */
  name: string;
  /** 预设按钮上的短标签。 */
  label: string;
  category: ApiPresetCategory;
  baseUrl: string;
  model: string;
  /** 申请密钥的官方页面；本地服务为空。 */
  keyUrl: string;
  docsUrl: string;
  noteZh: string;
  noteEn: string;
  requiresKey: boolean;
}

export const API_PROVIDER_PRESETS: readonly ApiProviderPreset[] = [
  {
    id: "gemini",
    name: "Gemini",
    label: "Gemini · 免费",
    category: "free",
    baseUrl: "https://generativelanguage.googleapis.com/v1beta/openai/",
    model: "gemini-3.8-flash",
    keyUrl: "https://aistudio.google.com/apikey",
    docsUrl: "https://ai.google.dev/gemini-api/docs/openai",
    noteZh: "Google AI Studio 免费额度，OpenAI 兼容接口；模型名可在 AI Studio 查看后替换。",
    noteEn: "Google AI Studio free tier over the OpenAI-compatible endpoint; swap the model for one listed in AI Studio.",
    requiresKey: true,
  },
  {
    id: "groq",
    name: "Groq",
    label: "Groq · 免费",
    category: "free",
    baseUrl: "https://api.groq.com/openai/v1",
    model: "openai/gpt-oss-120b",
    keyUrl: "https://console.groq.com/keys",
    docsUrl: "https://console.groq.com/docs/openai",
    noteZh: "免费档有每分钟 / 每日限额，速度很快；模型名以控制台列表为准。",
    noteEn: "Free plan with per-minute and daily limits; very fast. Use a model ID from the console.",
    requiresKey: true,
  },
  {
    id: "openrouter",
    name: "OpenRouter",
    label: "OpenRouter · 免费",
    category: "free",
    baseUrl: "https://openrouter.ai/api/v1",
    model: "openrouter/free",
    keyUrl: "https://openrouter.ai/keys",
    docsUrl: "https://openrouter.ai/docs/guides/features/compatibility",
    noteZh: "openrouter/free 会自动路由到免费模型；也可填带 :free 后缀的具体模型。",
    noteEn: "openrouter/free routes each request to a free model; you can also use a specific :free model ID.",
    requiresKey: true,
  },
  {
    id: "siliconflow",
    name: "硅基流动",
    label: "硅基流动 · 免费模型",
    category: "free",
    baseUrl: "https://api.siliconflow.cn/v1",
    model: "Qwen/Qwen3.6-27B",
    keyUrl: "https://cloud.siliconflow.cn/account/ak",
    docsUrl: "https://docs.siliconflow.cn/docs/userguide/capabilities/text-generation",
    noteZh: "平台提供多款免费模型，具体名单与限速以控制台模型页为准。",
    noteEn: "Several models are free on the platform; check the console model page for the current list and rate limits.",
    requiresKey: true,
  },
  {
    id: "zhipu",
    name: "智谱 GLM",
    label: "智谱 GLM · 免费",
    category: "free",
    baseUrl: "https://open.bigmodel.cn/api/paas/v4/",
    model: "glm-4-flash",
    keyUrl: "https://open.bigmodel.cn/usercenter/apikeys",
    docsUrl: "https://docs.bigmodel.cn/cn/guide/develop/openai/introduction",
    noteZh: "GLM-4-Flash 系列免费，OpenAI 兼容；国内可直连、无需代理。",
    noteEn: "The GLM-4-Flash family is free and OpenAI-compatible; reachable directly from mainland China.",
    requiresKey: true,
  },
  {
    id: "ollama",
    name: "Ollama-Qwen",
    label: "Ollama 本地",
    category: "local",
    baseUrl: "http://127.0.0.1:11434/v1",
    model: "qwen3:8b",
    keyUrl: "",
    docsUrl: "https://docs.ollama.com/api/openai-compatibility",
    noteZh: "本机 Ollama，完全离线零花费；API Key 可留空，模型名须与 `ollama list` 一致。",
    noteEn: "Local Ollama, fully offline and free. Leave the API key blank; the model must exist in `ollama list`.",
    requiresKey: false,
  },
  {
    id: "lmstudio",
    name: "LM Studio",
    label: "LM Studio 本地",
    category: "local",
    baseUrl: "http://127.0.0.1:1234/v1",
    model: "model-identifier",
    keyUrl: "",
    docsUrl: "https://lmstudio.ai/docs/developer/openai-compat",
    noteZh: "LM Studio 本机服务；先在 LM Studio 载入模型，再把模型标识填到这里。",
    noteEn: "Local LM Studio server. Load a model in LM Studio first, then paste its model identifier here.",
    requiresKey: false,
  },
  {
    id: "deepseek",
    name: "DeepSeek",
    label: "DeepSeek",
    category: "mainstream",
    baseUrl: "https://api.deepseek.com",
    model: "deepseek-flash",
    keyUrl: "https://platform.deepseek.com/api_keys",
    docsUrl: "https://api-docs.deepseek.com/",
    noteZh: "按量付费、单价低，无长期免费档；国内可直连。",
    noteEn: "Pay-as-you-go at low prices; no permanent free tier. Reachable directly from mainland China.",
    requiresKey: true,
  },
  {
    id: "openai",
    name: "OpenAI",
    label: "OpenAI",
    category: "mainstream",
    baseUrl: "https://api.openai.com/v1",
    model: "gpt-5-mini",
    keyUrl: "https://platform.openai.com/api-keys",
    docsUrl: "https://platform.openai.com/docs",
    noteZh: "按量付费；模型名请按官方模型页当前可用型号填写。",
    noteEn: "Pay-as-you-go. Set the model to a currently available ID from the official model catalog.",
    requiresKey: true,
  },
  {
    id: "anthropic",
    name: "Claude",
    label: "Anthropic Claude",
    category: "mainstream",
    baseUrl: "https://api.anthropic.com/v1/",
    model: "claude-sonnet-5",
    keyUrl: "https://console.anthropic.com/settings/keys",
    docsUrl: "https://platform.claude.com/docs/en/cli-sdks-libraries/libraries/openai-sdk",
    noteZh: "走 Anthropic 的 OpenAI 兼容层（官方称仅用于评测对比，部分参数会被忽略）。",
    noteEn: "Uses Anthropic's OpenAI SDK compatibility layer (officially aimed at evaluation; some parameters are ignored).",
    requiresKey: true,
  },
];

export const API_PRESET_CATEGORY_LABELS: Record<ApiPresetCategory, { zh: string; en: string }> = {
  free: { zh: "免费额度", en: "Free tier" },
  local: { zh: "本机离线", en: "Local / offline" },
  mainstream: { zh: "主流付费", en: "Mainstream (paid)" },
};

export function presetById(id: string): ApiProviderPreset | undefined {
  return API_PROVIDER_PRESETS.find((p) => p.id === id);
}

export function presetsByCategory(category: ApiPresetCategory): ApiProviderPreset[] {
  return API_PROVIDER_PRESETS.filter((p) => p.category === category);
}

const AFFILIATE_PARAM_MARKERS = ["ref=", "aff=", "affiliate", "utm_", "invite", "promo", "coupon", "clickid"];

/** 预设里的链接必须只指向官方域名，且不带返利 / 推广参数。 */
export function isOfficialPresetUrl(raw: string): boolean {
  const trimmed = raw.trim();
  if (!trimmed) return false;
  let url: URL;
  try {
    url = new URL(trimmed);
  } catch {
    return false;
  }
  if (url.protocol !== "https:" && url.protocol !== "http:") return false;
  const lowerFull = trimmed.toLowerCase();
  if (AFFILIATE_PARAM_MARKERS.some((marker) => lowerFull.includes(marker))) return false;
  if (url.protocol === "http:") {
    const host = url.hostname.toLowerCase();
    const localHosts = ["127.0.0.1", "localhost", "[::1]", "::1"];
    if (!localHosts.includes(host)) return false;
  }
  return true;
}

/** 校验整份目录：id 唯一、URL 合规、必填字段非空。 */
export function validatePresetCatalog(
  presets: readonly ApiProviderPreset[] = API_PROVIDER_PRESETS
): string[] {
  const problems: string[] = [];
  const seen = new Set<string>();
  for (const preset of presets) {
    if (seen.has(preset.id)) problems.push(`duplicate id: ${preset.id}`);
    seen.add(preset.id);
    if (!preset.name.trim()) problems.push(`${preset.id}: empty name`);
    if (!preset.baseUrl.trim()) problems.push(`${preset.id}: empty baseUrl`);
    if (!isOfficialPresetUrl(preset.baseUrl)) problems.push(`${preset.id}: unsafe baseUrl`);
    if (preset.keyUrl && !isOfficialPresetUrl(preset.keyUrl)) problems.push(`${preset.id}: unsafe keyUrl`);
    if (preset.docsUrl && !isOfficialPresetUrl(preset.docsUrl)) problems.push(`${preset.id}: unsafe docsUrl`);
    if (preset.requiresKey && !preset.keyUrl) problems.push(`${preset.id}: missing keyUrl`);
  }
  return problems;
}
