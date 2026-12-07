// 「更多主流 AI 平台」目录回归测试：node --test tests/web-presets.test.mjs
import assert from "node:assert/strict";
import test from "node:test";

import {
  ADDABLE_WEB_PRESETS,
  WEB_AI_PRESETS,
  WEB_PRESET_REGION_LABELS,
  validateWebPresetCatalog,
  webPresetById,
  webPresetByName,
  webPresetsByRegion,
} from "../src/web-presets.ts";

const REQUIRED_GLOBAL = [
  "claude",
  "gemini",
  "grok",
  "perplexity",
  "poe",
  "copilot",
  "huggingchat",
  "wabi",
];
const REQUIRED_CHINA = ["deepseek", "kimi", "qwen", "yuanbao", "chatglm", "yiyan", "minimax"];

test("目录覆盖需求里的国际与国内平台", () => {
  for (const id of [...REQUIRED_GLOBAL, ...REQUIRED_CHINA]) {
    assert.ok(webPresetById(id), `missing preset: ${id}`);
  }
  for (const id of REQUIRED_GLOBAL) {
    assert.equal(webPresetById(id)?.region, "global", `${id} should be global`);
  }
  for (const id of REQUIRED_CHINA) {
    assert.equal(webPresetById(id)?.region, "china", `${id} should be china`);
  }
});

test("可按区域分组，且标签中英齐全", () => {
  assert.equal(webPresetsByRegion("global").length, REQUIRED_GLOBAL.length + 1); // + Pickle 预留位
  assert.equal(webPresetsByRegion("china").length, REQUIRED_CHINA.length);
  for (const region of ["global", "china"]) {
    assert.ok(WEB_PRESET_REGION_LABELS[region].zh);
    assert.ok(WEB_PRESET_REGION_LABELS[region].en);
  }
});

test("Pickle 是预留占位，不提供外部入口", () => {
  const pickle = webPresetById("pickle");
  assert.ok(pickle, "missing pickle placeholder");
  assert.equal(pickle.reserved, true);
  assert.equal(pickle.entryUrl, "");
  assert.ok(pickle.noteZh.includes("预留"));
  assert.ok(pickle.noteEn.toLowerCase().includes("reserved"));
  assert.ok(!ADDABLE_WEB_PRESETS.some((p) => p.id === "pickle"));
});

test("目录自检无重复、无空字段、外链合规", () => {
  assert.deepEqual(validateWebPresetCatalog(), []);
  const ids = new Set(WEB_AI_PRESETS.map((p) => p.id));
  assert.equal(ids.size, WEB_AI_PRESETS.length);
  const names = new Set(WEB_AI_PRESETS.map((p) => p.name.trim().toLowerCase()));
  assert.equal(names.size, WEB_AI_PRESETS.length, "duplicate preset names break name lookup");
});

test("可添加平台的入口与登录域都在官方域名下", () => {
  for (const preset of ADDABLE_WEB_PRESETS) {
    const url = new URL(preset.entryUrl);
    assert.equal(url.protocol, "https:", `${preset.id} entry must be https`);
    const entryHost = url.hostname.toLowerCase();
    const root = entryHost.split(".").slice(-2).join(".");
    const hosts = preset.hosts.map((h) => h.toLowerCase().replace(/^\*\./, ""));
    assert.ok(
      hosts.some((h) => h === entryHost || h === root || entryHost.endsWith(`.${h}`)),
      `${preset.id} hosts should cover entry host ${entryHost}`
    );
    assert.ok(!preset.entryUrl.includes("?"), `${preset.id} entry must not carry promo params`);
  }
});

test("关键登录跳转域已放行", () => {
  const expectHosts = {
    gemini: "accounts.google.com",
    copilot: "login.microsoftonline.com",
    yiyan: "passport.baidu.com",
    yuanbao: "open.weixin.qq.com",
    perplexity: "perplexity.ai",
  };
  for (const [id, host] of Object.entries(expectHosts)) {
    const preset = webPresetById(id);
    assert.ok(preset, `missing preset ${id}`);
    const root = host.split(".").slice(-2).join(".");
    assert.ok(
      preset.hosts.some((h) => h === host || h === root),
      `${id} should allow ${host}`
    );
  }
});

test("Wabi 覆盖主域与其子域", () => {
  const wabi = webPresetById("wabi");
  assert.ok(wabi);
  assert.equal(new URL(wabi.entryUrl).hostname, "wabi.ai");
  assert.ok(wabi.hosts.includes("wabi.ai"));
});

test("按名称反查可用于给已添加站点画同款徽标", () => {
  assert.equal(webPresetByName("Claude")?.id, "claude");
  assert.equal(webPresetByName("  腾讯元宝 ")?.id, "yuanbao");
  assert.equal(webPresetByName("未知站点"), undefined);
});
