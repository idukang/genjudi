//! Cue 登录回调 URL 的纯逻辑解析。
//!
//! 只依赖 `url`，不牵扯网络栈与 Tauri，便于在独立验证壳里跑单元测试。
//! 兼容三种回调落地形态：
//! - 查询串：`cue://login-success?token=...`
//! - URL 片段：`cue://login-success#token=...`（部分浏览器会保留 `#` 之后内容）
//! - 片段里再带路径：`cue://login-success#/callback?token=...`

use url::Url;

/// 回调里可能承载登录凭据的参数名，按优先级从高到低。
const TOKEN_KEYS: &[&str] = &[
  "token",
  "login_code",
  "cue_session_id",
  "session_id",
  "access_token",
];

fn percent_decode(raw: &str) -> String {
  let bytes = raw.as_bytes();
  let mut out = Vec::with_capacity(bytes.len());
  let mut i = 0;
  while i < bytes.len() {
    if bytes[i] == b'%' && i + 2 < bytes.len() {
      if let Ok(hex) = std::str::from_utf8(&bytes[i + 1..i + 3]) {
        if let Ok(val) = u8::from_str_radix(hex, 16) {
          out.push(val);
          i += 3;
          continue;
        }
      }
    }
    out.push(bytes[i]);
    i += 1;
  }
  String::from_utf8(out).unwrap_or_else(|_| raw.to_string())
}

/// 按 `&` / `=` 拆参数并做百分号还原；保留 `+`（token 里常见，不能被当作空格）。
fn parse_pairs(raw: &str, out: &mut Vec<(String, String)>) {
  for part in raw.split('&') {
    let trimmed = part.trim();
    if trimmed.is_empty() {
      continue;
    }
    let (key, value) = match trimmed.split_once('=') {
      Some((k, v)) => (k, v),
      None => (trimmed, ""),
    };
    let key = percent_decode(key.trim()).trim().to_ascii_lowercase();
    if key.is_empty() {
      continue;
    }
    let value = percent_decode(value.trim()).trim().to_string();
    out.push((key, value));
  }
}

/// 把回调 URL 展开成参数表（查询串在前，片段在后，片段里的同名参数优先）。
pub fn cue_callback_params(callback_url: &str) -> Result<Vec<(String, String)>, String> {
  let parsed = Url::parse(callback_url.trim())
    .map_err(|_| "Cue 回调地址格式无效".to_string())?;
  if !matches!(parsed.scheme(), "cue" | "cuedev") {
    return Err("Cue 回调协议不匹配".to_string());
  }
  let mut params: Vec<(String, String)> = Vec::new();
  if let Some(query) = parsed.query() {
    parse_pairs(query, &mut params);
  }
  if let Some(fragment) = parsed.fragment() {
    let body = fragment.rsplit_once('?').map(|(_, rest)| rest).unwrap_or(fragment);
    let body = body.trim_start_matches('/');
    if body.contains('=') {
      parse_pairs(body, &mut params);
    }
  }
  Ok(params)
}

fn first_value(params: &[(String, String)], keys: &[&str]) -> Option<String> {
  // 片段里的参数排在最后，倒序查找即“后者优先”。
  for (key, value) in params.iter().rev() {
    if keys.iter().any(|k| key == k) && !value.is_empty() {
      return Some(value.clone());
    }
  }
  None
}

/// 从回调 URL 中取出登录 token，并校验错误参数与 nonce（如果本次登录带了 nonce）。
pub fn extract_cue_callback_token(
  callback_url: &str,
  expected_nonce: Option<&str>,
) -> Result<String, String> {
  let params = cue_callback_params(callback_url)?;
  if let Some(err) = first_value(&params, &["error", "error_description"]) {
    return Err(format!("Cue 登录未完成: {err}"));
  }
  if let Some(expected) = expected_nonce.filter(|s| !s.is_empty()) {
    let actual = first_value(&params, &["nonce"]).unwrap_or_default();
    if actual != expected {
      return Err("Cue 登录回调 nonce 校验失败".to_string());
    }
  }
  first_value(&params, TOKEN_KEYS).ok_or_else(|| "Cue 登录回调缺少 token".to_string())
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn parses_query_token() {
    assert_eq!(
      extract_cue_callback_token("cue://oauth/desktop-callback?token=tok_xyz", None).unwrap(),
      "tok_xyz"
    );
  }

  #[test]
  fn parses_alternate_keys() {
    for key in ["login_code", "cue_session_id", "session_id", "access_token"] {
      let url = format!("cue://login-success?{key}=abc123");
      assert_eq!(
        extract_cue_callback_token(&url, None).unwrap(),
        "abc123",
        "key {key}"
      );
    }
  }

  #[test]
  fn parses_fragment_token() {
    assert_eq!(
      extract_cue_callback_token("cue://login-success#token=frag_tok", None).unwrap(),
      "frag_tok"
    );
    assert_eq!(
      extract_cue_callback_token("cuedev://auth#/callback?access_token=path_tok", None).unwrap(),
      "path_tok"
    );
  }

  #[test]
  fn fragment_wins_over_query_and_plus_is_preserved() {
    assert_eq!(
      extract_cue_callback_token("cue://x?token=old&nonce=n1#token=a+b%2Fc", Some("n1")).unwrap(),
      "a+b/c"
    );
  }

  #[test]
  fn rejects_error_nonce_mismatch_and_wrong_scheme() {
    assert!(extract_cue_callback_token("cue://x?error=access_denied", None).is_err());
    assert!(extract_cue_callback_token("cue://x?token=t&nonce=wrong", Some("right")).is_err());
    assert!(extract_cue_callback_token("hark-desktop://x?token=t", None).is_err());
    assert!(extract_cue_callback_token("not a url", None).is_err());
  }

  #[test]
  fn missing_token_is_explicit() {
    assert_eq!(
      extract_cue_callback_token("cue://login-success?nonce=n1&foo=1", None),
      Err("Cue 登录回调缺少 token".to_string())
    );
  }
}
