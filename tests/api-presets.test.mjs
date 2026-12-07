// 预设目录的结构与安全性回归测试：`node --test tests/api-presets.test.mjs`
import assert from "node:assert/strict";
import test from "node:test";

import {
  API_PROVIDER_PRESETS,
  API_PRESET_CATEGORY_LABELS,
  isOfficialPresetUrl,
  presetById,
  presetsByCategory,
  validatePresetCatalog,
} from "../src/api-presets.ts";

test("目录覆盖任务要求的服务商", () => {
  for (const id of [
    "gemini",
    "groq",
    "openrouter",
    "ollama",
    "deepseek",
    "openai",
    "anthropic",
  ]) {
    assert.ok(presetById(id), `missing preset: ${id}`);
  }
});

test("目录自检无重复、无空字段、链接合规", () => {
  assert.deepEqual(validatePresetCatalog(), []);
  const ids = new Set(API_PROVIDER_PRESETS.map((p) => p.id));
  assert.equal(ids.size, API_PROVIDER_PRESETS.length);
  for (const preset of API_PROVIDER_PRESETS) {
    assert.ok(preset.model.trim(), `${preset.id} needs a default model`);
    assert.ok(preset.noteZh.trim() && preset.noteEn.trim(), `${preset.id} needs bilingual notes`);
  }
});

test("免费 / 本地 / 主流三类都有条目", () => {
  for (const category of ["free", "local", "mainstream"]) {
    assert.ok(presetsByCategory(category).length > 0, `empty category: ${category}`);
    assert.ok(API_PRESET_CATEGORY_LABELS[category].zh);
    assert.ok(API_PRESET_CATEGORY_LABELS[category].en);
  }
});

test("Ollama 与 LM Studio 使用本机回环地址", () => {
  assert.equal(presetById("ollama")?.baseUrl, "http://127.0.0.1:11434/v1");
  assert.equal(presetById("lmstudio")?.baseUrl, "http://127.0.0.1:1234/v1");
  assert.equal(presetById("ollama")?.requiresKey, false);
});

test("外链拒绝返利参数与非 HTTPS 远程地址", () => {
  assert.equal(isOfficialPresetUrl("https://api.openai.com/v1"), true);
  assert.equal(isOfficialPresetUrl("http://127.0.0.1:11434/v1"), true);
  assert.equal(isOfficialPresetUrl("http://example.com/v1"), false);
  assert.equal(isOfficialPresetUrl("https://openrouter.ai/?ref=abc"), false);
  assert.equal(isOfficialPresetUrl("https://example.com/?utm_source=x"), false);
  assert.equal(isOfficialPresetUrl("javascript:alert(1)"), false);
});
