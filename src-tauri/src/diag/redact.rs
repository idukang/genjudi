//! 写盘前脱敏（fail-closed）。
//!
//! 三条硬约束（与 UI 文案一致）：
//! 1. 日志只保存在本机，72 小时后自动清理；
//! 2. 模块内没有任何网络代码（见 `diag::tests::diag_module_has_no_network`）；
//! 3. **进入写队列之前**就完成脱敏：`redact()` 是最后一道，仍有敏感模式命中时整行替换。
//!
//! 设计取向：「宁可少记，不可漏记」。默认只记结构与状态迁移，
//! 需要正文时只记 `len=` 与 `sha8=`，永不落原文。

use regex::Regex;
use std::sync::OnceLock;

/// 已知厂商主机白名单：URL 里只保留这些 host，其它一律 `<host>`。
const KNOWN_HOSTS: &[&str] = &[
  "cue.im",
  "app.hark.com",
  "hark.com",
  "muse.ai",
  "museapp.ai",
  "chatgpt.com",
  "chat.openai.com",
  "claude.ai",
  "gemini.google.com",
  "aistudio.google.com",
  "kimi.com",
  "kimi.moonshot.cn",
  "deepseek.com",
  "doubao.com",
  "xiaodou.com",
  "openai.com",
  "api.openai.com",
  "anthropic.com",
  "api.anthropic.com",
  "github.com",
  "api.github.com",
  "objects.githubusercontent.com",
  "raw.githubusercontent.com",
];

const VALUE_PLACEHOLDER: &str = "<redacted>";

struct Rule {
  re: Regex,
  repl: &'static str,
}

struct Rules {
  /// 顺序敏感：URL 先走（丢掉 userinfo），再走键值类密钥。
  ordered: Vec<Rule>,
  url: Regex,
  ipv4: Regex,
  cookie: Regex,
  /// 用于 fail-closed 复检：命中任何一条就整行替换。
  detectors: Vec<Regex>,
}

fn compile(pattern: impl AsRef<str>) -> Regex {
  Regex::new(pattern.as_ref()).unwrap_or_else(|err| {
    // 静态正则在编译期就该是对的；真出错也要安全失败，不能带病运行。
    panic!("diag redaction regex is invalid: {err}")
  })
}

fn rules() -> &'static Rules {
  static RULES: OnceLock<Rules> = OnceLock::new();
  RULES.get_or_init(|| {
    let ordered = vec![
      // 显式 Bearer 凭证
      Rule {
        re: compile(r"(?i)\bbearer\s+[A-Za-z0-9._~+/=-]{8,}"),
        repl: "bearer <redacted>",
      },
      // 键值类密钥：authorization: Bearer xxx / cookie=a=b / api_key = "xxx"
      Rule {
        re: compile(
          r#"(?i)\b(bearer|token|authorization|cookie|set-cookie|password|passwd|pwd|secret|api[-_]?key|access[-_]?token|refresh[-_]?token|session[-_]?id|sessionid|nonce|state|otp|verification[-_]?code|passcode)\b["']?(\s*[:=]\s*)(?:"[^"]+"|'[^']+'|[^\s"'&,;]+)"#,
        ),
        repl: "${1}${2}<redacted>",
      },
      // 各家模型 / 平台 Key 形态
      Rule {
        re: compile(r"\bsk-(?:proj-)?[A-Za-z0-9_-]{10,}"),
        repl: "<key>",
      },
      Rule {
        re: compile(r"\bAIza[0-9A-Za-z_\-]{30,}"),
        repl: "<key>",
      },
      Rule {
        re: compile(r"\bgh[pousr]_[A-Za-z0-9]{20,}"),
        repl: "<key>",
      },
      Rule {
        re: compile(r"\bgithub_pat_[A-Za-z0-9_]{20,}"),
        repl: "<key>",
      },
      Rule {
        re: compile(r"\bxox[baprs]-[A-Za-z0-9-]{10,}"),
        repl: "<key>",
      },
      Rule {
        re: compile(r"\bAKIA[0-9A-Z]{16}\b"),
        repl: "<key>",
      },
      Rule {
        re: compile(r"\bglpat-[A-Za-z0-9_-]{16,}"),
        repl: "<key>",
      },
      // JWT
      Rule {
        re: compile(r"\beyJ[A-Za-z0-9_-]{8,}\.[A-Za-z0-9_-]{8,}\.[A-Za-z0-9_-]{4,}"),
        repl: "<jwt>",
      },
      // 邮箱
      Rule {
        re: compile(r"[A-Za-z0-9._%+\-]+@[A-Za-z0-9.\-]+\.[A-Za-z]{2,24}"),
        repl: "<email>",
      },
      // 手机号（含 +86 / +1 与空格、横线、括号分隔）
      Rule {
        re: compile(r"(?:\+\d{1,3}[\s.\-]?)?(?:\(\d{2,4}\)[\s.\-]?)?\d{3,4}[\s.\-]\d{3,4}(?:[\s.\-]\d{2,4})?"),
        repl: "<phone>",
      },
      Rule {
        re: compile(r"\b1[3-9]\d{9}\b"),
        repl: "<phone>",
      },
      // 本地路径（含用户名）
      Rule {
        re: compile(r#"/data/(?:user|data|app|misc)/[^\s"'<>]*"#),
        repl: "<path>",
      },
      Rule {
        re: compile(r#"/(?:storage|sdcard|mnt/media_rw)/[^\s"'<>]*"#),
        repl: "<path>",
      },
      Rule {
        re: compile(r#"/(?:Users|home|root)/[^\s"'<>]*"#),
        repl: "<path>",
      },
      Rule {
        re: compile(r#"[A-Za-z]:\\{1,2}(?:Users|Documents and Settings)\\{1,2}[^\s"'<>]*"#),
        repl: "<path>",
      },
      // 账号 UUID：只保留前 6 位，便于同一个账号在日志里被认出来
      Rule {
        re: compile(
          r"\b[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}\b",
        ),
        repl: "${0}",
      },
    ];
    let ipv4 = compile(r"\b(?:\d{1,3}\.){3}\d{1,3}(?::\d{1,5})?\b");
    let url = compile(r#"(?i)\bhttps?://[^\s"'<>]+"#);
    let cookie = compile(
      r#"(?i)(?:[A-Za-z0-9_\-]{1,32}=[^\s;,"']{6,120};\s*)+[A-Za-z0-9_\-]{1,32}=[^\s;,"']{6,120}"#,
    );
    let detectors = vec![
      compile(r"(?i)\b(bearer|token|authorization|cookie|password|passwd|secret|api[-_]?key|access[-_]?token|refresh[-_]?token)\b\s*[:=]\s*[^\s<]"),
      compile(r"\bsk-(?:proj-)?[A-Za-z0-9_-]{10,}"),
      compile(r"\beyJ[A-Za-z0-9_-]{8,}\.[A-Za-z0-9_-]{8,}\."),
      compile(r"[A-Za-z0-9._%+\-]+@[A-Za-z0-9.\-]+\.[A-Za-z]{2,}"),
      compile(r"(?i)\bhttps?://[^\s<]*@"),
      compile(r"/data/(?:user|data)/[^\s<]"),
    ];
    Rules {
      ordered,
      url,
      ipv4,
      cookie,
      detectors,
    }
  })
}

fn is_known_host(host: &str) -> bool {
  let h = host.trim_matches('.').to_ascii_lowercase();
  KNOWN_HOSTS
    .iter()
    .any(|known| h == *known || h.ends_with(&format!(".{known}")))
}

fn mask_url(raw: &str) -> String {
  let cleaned = raw.trim_end_matches(|c: char| matches!(c, '.' | ',' | ')' | ']' | '"' | '\'' | ';'));
  match url::Url::parse(cleaned) {
    Ok(parsed) => {
      let host = parsed.host_str().unwrap_or_default().to_ascii_lowercase();
      if host.is_empty() || !is_known_host(&host) {
        return "<host>".to_string();
      }
      // path / query / fragment 一律丢弃；userinfo 更不可能出现。
      if parsed.path().is_empty() || parsed.path() == "/" {
        format!("{}://{}", parsed.scheme(), host)
      } else {
        format!("{}://{}/<path>", parsed.scheme(), host)
      }
    }
    Err(_) => "<url>".to_string(),
  }
}

fn mask_ipv4(caps: &regex::Captures<'_>) -> String {
  let raw = caps.get(0).map(|m| m.as_str()).unwrap_or_default();
  let host = raw.split(':').next().unwrap_or_default();
  // 本机回环地址没有身份信息，保留可读性。
  if host == "127.0.0.1" || host == "0.0.0.0" {
    return raw.to_string();
  }
  "<ip>".to_string()
}

fn mask_uuid(caps: &regex::Captures<'_>) -> String {
  let raw = caps.get(0).map(|m| m.as_str()).unwrap_or_default();
  let head: String = raw.chars().take(6).collect();
  format!("{head}…")
}

/// 对一段自由文本做脱敏；输出里不会残留敏感原串。
pub fn redact(input: &str) -> String {
  if input.is_empty() {
    return String::new();
  }
  let rules = rules();
  // 先消掉换行 / 制表 / 其它控制字符：日志是一行一个事件，绝不允许注入第二行。
  let normalized: String = input
    .chars()
    .map(|c| if c.is_control() { ' ' } else { c })
    .collect();
  let input = normalized.as_str();
  // URL 先处理（顺带丢掉 userinfo / query / fragment）。
  let mut out = rules
    .url
    .replace_all(input, |caps: &regex::Captures<'_>| mask_url(&caps[0]))
    .into_owned();
  // 整段 Cookie 串（a=b; c=d 且像会话）
  out = rules
    .cookie
    .replace_all(&out, |caps: &regex::Captures<'_>| {
      let raw = caps.get(0).map(|m| m.as_str()).unwrap_or_default();
      let lower = raw.to_ascii_lowercase();
      if lower.contains("session") || lower.contains("token") || lower.contains("auth") || lower.contains("sid=") {
        "<cookie>".to_string()
      } else {
        raw.to_string()
      }
    })
    .into_owned();
  for rule in rules.ordered.iter() {
    if rule.repl == "${0}" {
      out = rule
        .re
        .replace_all(&out, |caps: &regex::Captures<'_>| mask_uuid(caps))
        .into_owned();
      continue;
    }
    out = rule.re.replace_all(&out, rule.repl).into_owned();
  }
  out = rules
    .ipv4
    .replace_all(&out, |caps: &regex::Captures<'_>| mask_ipv4(caps))
    .into_owned();
  // IPv6：只处理带 `::` 或方括号的形式，避免把 `12:34` 之类当地址。
  {
    let re = ipv6_regex();
    out = re
      .replace_all(&out, |caps: &regex::Captures<'_>| {
        let raw = caps.get(0).map(|m| m.as_str()).unwrap_or_default();
        if raw.contains("::") {
          "<ip>".to_string()
        } else {
          raw.to_string()
        }
      })
      .into_owned();
  }
  out
}

static IPV6: OnceLock<Regex> = OnceLock::new();

fn ipv6_regex() -> &'static Regex {
  IPV6.get_or_init(|| {
    compile(r"(?:\[[0-9a-fA-F:]{4,64}\](?::\d{1,5})?|(?:[0-9a-fA-F]{1,4}:){2,7}[0-9a-fA-F]{0,4})")
  })
}

/// 脱敏后仍然命中敏感形态 → 说明有一类是规则没覆盖的，整行作废。
pub fn contains_sensitive(input: &str) -> bool {
  rules().detectors.iter().any(|re| re.is_match(input))
}

/// 把应用私有目录前缀整段替换掉（`/data/user/0/<pkg>/files` 之类）。
pub fn strip_prefixes(mut text: String, prefixes: &[String]) -> String {
  for prefix in prefixes {
    let trimmed = prefix.trim();
    if trimmed.len() < 4 {
      continue;
    }
    if text.contains(trimmed) {
      text = text.replace(trimmed, "<data>");
    }
  }
  text
}

/// 前 8 位 sha256，用于在不记录正文的前提下把两段文本对上。
pub fn sha8(input: &str) -> String {
  use sha2::{Digest, Sha256};
  let mut hasher = Sha256::new();
  hasher.update(input.as_bytes());
  let digest = hasher.finalize();
  digest.iter().take(4).map(|b| format!("{b:02x}")).collect()
}

/// 把值收敛到行内安全字符集：`[A-Za-z0-9._:/=+-]`，其它字符替换成 `_`。
pub fn sanitize_value(raw: &str, max_chars: usize) -> String {
  let mut out = String::with_capacity(raw.len().min(max_chars));
  for ch in raw.chars().take(max_chars) {
    let keep = ch.is_ascii_alphanumeric()
      || matches!(ch, '.' | '_' | ':' | '/' | '=' | '+' | '-' | '<' | '>' | '…');
    out.push(if keep { ch } else { '_' });
  }
  if raw.chars().count() > max_chars {
    out.push('…');
  }
  out
}

/// 行内不允许出现换行 / 控制字符（防日志注入）。
pub fn sanitize_module(raw: &str) -> String {
  let mut out = String::with_capacity(raw.len().min(64));
  for ch in raw.chars().take(64) {
    let keep = ch.is_ascii_alphanumeric() || matches!(ch, '.' | '_' | ':' | '-' | '/');
    out.push(if keep { ch } else { '_' });
  }
  out
}

/// 按 UTF-8 字符边界把一行截到 `max_bytes` 以内，超长补 `…`。
pub fn truncate_line(line: &str, max_bytes: usize) -> String {
  if line.len() <= max_bytes {
    return line.to_string();
  }
  let mut end = max_bytes;
  while end > 0 && !line.is_char_boundary(end) {
    end -= 1;
  }
  format!("{}…", &line[..end])
}

#[cfg(test)]
mod tests {
  use super::*;

  fn assert_gone(raw: &str, secrets: &[&str]) {
    let out = redact(raw);
    for secret in secrets {
      assert!(
        !out.contains(secret),
        "secret {secret:?} survived redaction: {out}"
      );
    }
    assert!(!out.contains('\n'), "redaction must not introduce newlines");
  }

  /// 造一个「看起来像真 Key」的样例：前后缀在源码里分开写，
  /// 避免仓库的 secret scanning 把测试语料误判成泄漏。
  fn fake(prefix: &str, body: &str) -> String {
    format!("{prefix}{body}")
  }

  #[test]
  fn redact_corpus_masks_every_secret_family() {
    // 30 条对抗样例：每一类都必须被吃掉。
    let openai_like = fake("sk-", "proj-abcdefghijklmnop1234567890");
    let anthropic_like = fake("sk-", "ant-api03_abcdefghijklmn");
    let google_like = fake("AI", "zaSyC0ffee1234567890abcdefghijklmno");
    let github_pat = fake("gh", "p_abcdefghijklmnopqrstuvwxyz0123456789");
    let github_fine = fake("github_", "pat_11ABCDEFG0123456789_abcdefghijklmnop");
    let slack_like = fake("xox", "b-123456789012-abcdefghijklmn");
    let aws_like = fake("AKIA", "IOSFODNN7EXAMPLE");
    let gitlab_like = fake("gl", "pat-abcdefghijklmnop1234");
    let jwt_like = fake(
      "eyJhbGciOiJIUzI1NiJ9.",
      "eyJzdWIiOiIxMjM0NTY3ODkwIn0.dBjftJeZ4CVPmB92K27uhbUJU1p1r_wW1gFWFOEjXk",
    );

    assert_gone(
      "调用失败 Authorization: Bearer abcDEF123456tokenvalue 后重试",
      &["abcDEF123456tokenvalue"],
    );
    assert_gone(&format!("api_key={openai_like}"), &["proj-abcdefghijklmnop"]);
    assert_gone(&format!("key {anthropic_like} 非法"), &["ant-api03_abcdef"]);
    assert_gone("cookie: sid=abcdef123456; token=zzzz9999", &["zzzz9999"]);
    assert_gone(&format!("jwt {jwt_like}"), &["eyJhbGciOiJIUzI1NiJ9"]);
    assert_gone(&format!("google {google_like}"), &["zaSyC0ffee"]);
    assert_gone(&format!("token {github_pat}"), &["p_abcdefghijklmnopqrstuvwxyz"]);
    assert_gone(&format!("token {github_fine}"), &["pat_11ABCDEFG0123456789"]);
    assert_gone(&format!("token {slack_like}"), &["123456789012-abcdefghijklmn"]);
    assert_gone(&format!("token {aws_like}"), &["IOSFODNN7EXAMPLE"]);
    assert_gone("邮箱 hellen@example.com 收不到", &["hellen@example.com"]);
    assert_gone("手机 +1 262-682-0690 打不通", &["262-682-0690"]);
    assert_gone("手机 13800138000 打不通", &["13800138000"]);
    assert_gone("代理 http://proxy.example.net:8080/path?x=1 失败", &["proxy.example.net"]);
    assert_gone(
      "地址 http://user:pass@api.openai.com/v1/chat?key=1 超时",
      &["pass@", "key=1"],
    );
    assert_gone(
      "路径 /data/user/0/com.idukang.genjudi/files/accounts.json 损坏",
      &["/data/user/0"],
    );
    assert_gone("路径 /storage/emulated/0/Download/x.txt", &["/storage/emulated"]);
    assert_gone("路径 /Users/hellen/Library/x", &["hellen"]);
    assert_gone(r"路径 C:\Users\hellen\AppData\Local\x", &["hellen"]);
    assert_gone(
      "uuid 3f2a1bcd-1111-4222-8333-444455556666 已登录",
      &["3f2a1bcd-1111"],
    );
    assert_gone("password=hunter2 保存失败", &["hunter2"]);
    assert_gone("session_id: abcdefghijk 过期", &["abcdefghijk"]);
    assert_gone("otp=123456 验证码", &["otp=123456"]);
    assert_gone("nonce_mismatch state=abc123", &["abc123"]);
    assert_gone("{\"token\":\"abcdefghij\"}", &["abcdefghij"]);
    assert_gone("https://chatgpt.com/c/abc-123", &["abc-123"]);
    assert_gone("IP 203.0.113.9:7890 拒绝连接", &["203.0.113.9"]);
    assert_gone("IP [2001:db8::1]:443 拒绝连接", &["2001:db8"]);
    assert_gone(&format!("token {gitlab_like}"), &["pat-abcdefghijklmnop"]);
    assert_gone("passwd = \"pa55w0rd\"", &["pa55w0rd"]);
  }

  #[test]
  fn redact_keeps_harmless_structure_readable() {
    let out = redact("group.turn gid=g-3f2a1b mid=m-91c2d4 st=sending->streaming dur=812 c=1200");
    assert_eq!(
      out,
      "group.turn gid=g-3f2a1b mid=m-91c2d4 st=sending->streaming dur=812 c=1200"
    );
    let local = redact("listen=127.0.0.1:7890 route=direct");
    assert!(local.contains("127.0.0.1:7890"));
  }

  #[test]
  fn redact_unicode_boundary_never_panics() {
    let raw = "中文🙂".repeat(400);
    let line = truncate_line(&raw, 1024);
    assert!(line.len() <= 1024 + "…".len());
    assert!(line.is_char_boundary(line.len() - "…".len()));
    let out = redact(&raw);
    assert_eq!(out.len(), raw.len());
  }

  #[test]
  fn redact_line_injection_stays_one_line() {
    let raw = "msg=ok\n2026-12-12T00:00:00.000Z | E | fake.module | x=1";
    let out = redact(raw);
    assert!(!out.contains('\n'));
    let value = sanitize_value(raw, 96);
    assert!(!value.contains('\n'));
  }

  #[test]
  fn redact_fail_closed_detector_catches_unknown_leak() {
    // 脱敏完成后不应再命中任何 detector。
    let cleaned = redact("Authorization: Bearer abcDEF1234567890");
    assert!(!contains_sensitive(&cleaned), "still sensitive: {cleaned}");
    // 反过来：原始串一定命中，因此整行替换逻辑有效。
    assert!(contains_sensitive("token=abcdefghijk"));
    assert!(contains_sensitive("sk-abcdefghijklmnop"));
    assert!(contains_sensitive("a@b.com"));
  }

  #[test]
  fn sha8_is_stable_and_short() {
    let a = sha8("hello");
    let b = sha8("hello");
    assert_eq!(a, b);
    assert_eq!(a.len(), 8);
    assert_ne!(sha8("hello"), sha8("hello!"));
  }

  #[test]
  fn value_charset_and_length_are_bounded() {
    let v = sanitize_value("a\"b\nc d", 32);
    assert_eq!(v, "a_b_c_d");
    let long = sanitize_value(&"x".repeat(300), 96);
    assert!(long.chars().count() <= 97);
  }

  #[test]
  fn prefixes_are_stripped_before_redaction() {
    let text = "/data/user/0/com.idukang.genjudi/files/accounts.json".to_string();
    let out = strip_prefixes(text, &["/data/user/0/com.idukang.genjudi/files".to_string()]);
    assert_eq!(out, "<data>/accounts.json");
  }
}
