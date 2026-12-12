// 前端诊断客户端。
//
// 只做三件事：把「出了什么事」压成一行结构化事件、按模块限速去重、
// 通过白名单命令 diag_log_event 交给后端同一个脱敏 writer。
// 不记录输入内容、不记录消息正文、不上报任何地方。
import { invoke } from "@tauri-apps/api/core";

type FieldValue = string | number | boolean;

const DEDUPE_MS = 5000;
const RATE_LIMIT_PER_SEC = 200;
const SLOW_INVOKE_MS = 1000;
const SLOW_RENDER_MS = 50;
const ACTION_TRAIL_MAX = 20;

let installed = false;
let composing = false;
let rateWindowStart = 0;
let rateWindowCount = 0;
let emitDisabled = false;
let emitFailures = 0;
const lastEmitAt = new Map<string, number>();
const actionTrail: string[] = [];

function toFieldValue(value: unknown): string {
  if (typeof value === "string") return value;
  if (typeof value === "number" || typeof value === "boolean") return String(value);
  if (value instanceof Error) return value.message;
  if (value === null || value === undefined) return "";
  try {
    return String(value);
  } catch {
    return "";
  }
}

function shouldEmit(key: string): boolean {
  const now = Date.now();
  if (now - rateWindowStart >= 1000) {
    rateWindowStart = now;
    rateWindowCount = 0;
  }
  if (rateWindowCount >= RATE_LIMIT_PER_SEC) return false;
  const last = lastEmitAt.get(key) ?? 0;
  if (now - last < DEDUPE_MS) return false;
  if (lastEmitAt.size > 200) lastEmitAt.clear();
  lastEmitAt.set(key, now);
  rateWindowCount += 1;
  return true;
}

/** 发一条前端事件；任何失败都静默吞掉（日志不能影响主流程）。 */
export function diagEvent(
  level: "error" | "warn" | "info" | "debug",
  module: string,
  fields: Record<string, FieldValue> = {}
): void {
  if (emitDisabled) return;
  const key = `${level}|${module}`;
  if (!shouldEmit(key)) return;
  const payload: Record<string, string> = {};
  for (const [k, v] of Object.entries(fields)) {
    payload[k] = toFieldValue(v);
  }
  void invoke("diag_log_event", { level, module, fields: payload })
    .then(() => {
      emitFailures = 0;
    })
    .catch(() => {
      emitFailures += 1;
      // 启动早期偶尔一次失败不应让整场会话都没有日志；连续 3 次才彻底停掉。
      if (emitFailures >= 3) emitDisabled = true;
    });
}

export function diagImeComposing(): boolean {
  return composing;
}

/** 最近 20 条用户动作面包屑（只记元素 id / data-* 动作名，不记输入内容）。 */
export function diagNoteAction(label: string): void {
  actionTrail.push(label);
  if (actionTrail.length > ACTION_TRAIL_MAX) actionTrail.shift();
  diagEvent("info", "ui.action", { action: label });
}

export function diagNoteRender(ms: number, count: number): void {
  if (ms < SLOW_RENDER_MS) return;
  diagEvent("info", "ui.render", { ms: Math.round(ms), n: count });
}

/** 慢命令（>1s）才记，避免把日志刷满。 */
export function diagNoteInvoke(name: string, ms: number, ok: boolean): void {
  if (ms < SLOW_INVOKE_MS) return;
  diagEvent(ok ? "info" : "warn", "ui.invoke", {
    name,
    dur_ms: Math.round(ms),
    ok: ok ? "1" : "0",
  });
}

function describeElement(el: Element | null): string {
  if (!el) return "unknown";
  const withData = el.closest<HTMLElement>("[data-action], [data-mobile-tab], [data-tab]");
  if (withData) {
    const action = withData.dataset.action;
    if (action) return action.slice(0, 48);
    if (withData.dataset.mobileTab) return `mobile-tab:${withData.dataset.mobileTab}`;
    if (withData.dataset.tab) return `tab:${withData.dataset.tab}`;
  }
  const id = (el as HTMLElement).id;
  if (id) return `#${id}`.slice(0, 48);
  const cls = (el as HTMLElement).className;
  if (typeof cls === "string" && cls.trim()) {
    return cls.trim().split(/\s+/).slice(0, 2).join(".").slice(0, 48);
  }
  return el.tagName.toLowerCase();
}

/** 装上全局错误捕获、输入法组词状态与动作面包屑。只装一次。 */
export function diagInstall(): void {
  if (installed) return;
  installed = true;

  window.addEventListener("error", (event) => {
    diagEvent("error", "ui.error", {
      msg: toFieldValue(event.message),
      src: toFieldValue(event.filename),
      line: event.lineno ?? 0,
    });
  });

  window.addEventListener("unhandledrejection", (event) => {
    diagEvent("error", "ui.error", {
      msg: toFieldValue(event.reason),
      src: "unhandledrejection",
    });
  });

  document.addEventListener(
    "compositionstart",
    () => {
      composing = true;
      diagEvent("debug", "ui.ime", { event: "composition_start" });
    },
    true
  );
  document.addEventListener(
    "compositionend",
    () => {
      composing = false;
      diagEvent("debug", "ui.ime", { event: "composition_end" });
      if (typeof onCompositionIdle === "function") onCompositionIdle();
    },
    true
  );

  document.addEventListener(
    "click",
    (event) => {
      const target = event.target as Element | null;
      if (!target) return;
      diagNoteAction(describeElement(target));
    },
    true
  );
}

/** 组词结束时由主模块挂上来的「补一次渲染」回调。 */
let onCompositionIdle: (() => void) | null = null;

export function diagSetCompositionIdleHandler(handler: () => void): void {
  onCompositionIdle = handler;
}
