// 手机端群聊成员判定回归测试：node --experimental-strip-types --test tests/group-mobile.test.mjs
//
// 这组测试守的是 v0.6.3 修复的那个坑：界面曾经把网页账号也当成手机上能参与群聊的成员，
// 结果发出去必然「发送受阻」。判定规则必须与 Rust 侧 mobile_member_can_execute_locked 一致。
import assert from "node:assert/strict";
import test from "node:test";

import {
  MOBILE_GROUP_PICKER_HINT_TEMPLATE,
  PROTOCOL_PROVIDER_IDS,
  isMobileExecutableMember,
  isProtocolExecutableMember,
} from "../src/group-mobile.ts";

test("协议服务清单与后端保持一致", () => {
  assert.deepEqual([...PROTOCOL_PROVIDER_IDS].sort(), ["cue", "dot", "hark", "muse", "xiaodou"]);
});

test("Cue / 小豆 / Dot 永远可执行（不依赖协议直连开关）", () => {
  for (const providerId of ["cue", "xiaodou", "dot"]) {
    assert.equal(isProtocolExecutableMember({ providerId }), true, providerId);
    assert.equal(
      isMobileExecutableMember({ providerId, isExternal: false, enableProtocolTransport: false }),
      true,
      providerId
    );
  }
});

test("Hark / Muse 需要「轻量单聊」或全局「协议直连」", () => {
  for (const providerId of ["hark", "muse"]) {
    assert.equal(isProtocolExecutableMember({ providerId }), false, providerId);
    assert.equal(
      isProtocolExecutableMember({ providerId, enableProtocolTransport: true }),
      true,
      providerId
    );
    assert.equal(isProtocolExecutableMember({ providerId, lightweightChat: true }), true, providerId);
    assert.equal(
      isMobileExecutableMember({ providerId, isExternal: false, enableProtocolTransport: false }),
      false,
      providerId
    );
    assert.equal(
      isMobileExecutableMember({ providerId, isExternal: false, enableProtocolTransport: true }),
      true,
      providerId
    );
  }
});

test("网页账号（Gemini / Wabi / 智谱清言 / Poe / 自定义）在手机端不可执行", () => {
  for (const providerId of ["gemini", "wabi", "chatglm", "poe", "custom-1"]) {
    assert.equal(isProtocolExecutableMember({ providerId, enableProtocolTransport: true }), false);
    assert.equal(
      isMobileExecutableMember({ providerId, isExternal: false, enableProtocolTransport: true }),
      false,
      providerId
    );
  }
});

test("外部成员：只有 OpenAI 兼容 API 可执行，本地 CLI 不行", () => {
  assert.equal(
    isMobileExecutableMember({ providerId: "api", isExternal: true, externalKind: "openai_api" }),
    true
  );
  assert.equal(
    isMobileExecutableMember({ providerId: "cli", isExternal: true, externalKind: "local_cli" }),
    false
  );
  assert.equal(isMobileExecutableMember({ providerId: "api", isExternal: true }), false);
});

test("提示文案如实写明手机端只支持协议账号与 API 成员", () => {
  assert.match(MOBILE_GROUP_PICKER_HINT_TEMPLATE, /Cue/);
  assert.match(MOBILE_GROUP_PICKER_HINT_TEMPLATE, /API 成员/);
  assert.match(MOBILE_GROUP_PICKER_HINT_TEMPLATE, /仅桌面端群聊/);
  assert.doesNotMatch(MOBILE_GROUP_PICKER_HINT_TEMPLATE, /混合协同/);
  assert.ok(MOBILE_GROUP_PICKER_HINT_TEMPLATE.includes("{0}"));
});
