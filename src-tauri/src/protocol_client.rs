use crate::storage::GroupMediaAttachment;
use base64::Engine as _;
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

pub const CHROME_UA: &str = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/136.0.0.0 Safari/537.36";

static PROTOCOL_CLIENT_CACHE: OnceLock<Mutex<HashMap<(String, u64), reqwest::Client>>> = OnceLock::new();

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DirectUploadAttachment {
  pub name: String,
  pub mime_type: String,
  pub data_base64: String,
  #[serde(default)]
  pub size: usize,
}

#[derive(Debug)]
pub enum ProtocolOutcome<T> {
  Ok(T),
  NeedsAuth(String),
  NeedsApproval {
    partial_text: String,
    thread_url: Option<String>,
    approval: crate::storage::DirectApprovalRequest,
  },
  FallbackWebView(String),
}

#[derive(Debug, Clone)]
pub struct ProtocolReply {
  pub text: String,
  pub media: Vec<GroupMediaAttachment>,
  pub thread_url: Option<String>,
}

pub fn build_fresh_protocol_http_client(
  proxy_url: Option<&url::Url>,
  timeout_secs: u64,
) -> Result<reqwest::Client, String> {
  let mut builder = crate::platform::new_reqwest_client_builder()
    .user_agent(CHROME_UA)
    .connect_timeout(Duration::from_secs(10))
    .timeout(Duration::from_secs(timeout_secs))
    .pool_idle_timeout(Duration::from_secs(30))
    .pool_max_idle_per_host(4)
    .tcp_keepalive(Duration::from_secs(30));

  if let Some(upstream) = proxy_url {
    let effective = crate::proxy_bridge::resolve_local_http_proxy(upstream)?;
    let proxy = reqwest::Proxy::all(effective.as_str())
      .map_err(|e| format!("构造协议代理失败: {e}"))?;
    builder = builder.proxy(proxy);
  }

  builder
    .build()
    .map_err(|e| format!("初始化协议 HTTP 客户端失败: {e}"))
}

pub fn evict_protocol_http_client(proxy_url: Option<&url::Url>) {
  let Some(upstream) = proxy_url else {
    return;
  };
  let effective = crate::proxy_bridge::resolve_local_http_proxy(upstream).ok();
  if let Some(cache) = PROTOCOL_CLIENT_CACHE.get() {
    if let Ok(mut guard) = cache.lock() {
      guard.retain(|(k, _), _| {
        k != upstream.as_str() && effective.as_ref().is_none_or(|e| k != e.as_str())
      });
    }
  }
}

pub fn classify_transport_hint(chain: &str, is_timeout: bool, is_connect: bool) -> Option<&'static str> {
  let lower = chain.to_ascii_lowercase();
  if lower.contains("503") || lower.contains("tunnel") {
    Some("代理隧道不可用，请检查账号代理或系统代理节点")
  } else if lower.contains("407") {
    Some("代理认证失败 (HTTP 407)")
  } else if is_timeout || lower.contains("timed out") || lower.contains("timeout") {
    Some("连接超时")
  } else if is_connect {
    Some("网络连接失败，请检查代理或网络")
  } else {
    None
  }
}

pub fn format_reqwest_error(err: &reqwest::Error) -> String {
  use std::error::Error as _;
  let mut parts = vec![err.to_string()];
  let mut cur = err.source();
  while let Some(src) = cur {
    let s = src.to_string();
    if !parts.last().is_some_and(|p| p == &s) {
      parts.push(s);
    }
    cur = src.source();
  }
  let chain = parts.join(": ");
  match classify_transport_hint(&chain, err.is_timeout(), err.is_connect()) {
    Some(hint) => format!("{hint} ({chain})"),
    None => chain,
  }
}

pub fn build_protocol_http_client(
  proxy_url: Option<&url::Url>,
  timeout_secs: u64,
) -> Result<reqwest::Client, String> {
  let Some(upstream) = proxy_url else {
    return build_fresh_protocol_http_client(None, timeout_secs);
  };
  let effective = crate::proxy_bridge::resolve_local_http_proxy(upstream)?;
  let cache_key = (effective.as_str().to_string(), timeout_secs);
  let cache = PROTOCOL_CLIENT_CACHE.get_or_init(|| Mutex::new(HashMap::new()));
  if let Ok(guard) = cache.lock() {
    if let Some(existing) = guard.get(&cache_key) {
      return Ok(existing.clone());
    }
  }

  let built = build_fresh_protocol_http_client(Some(upstream), timeout_secs)?;
  if let Ok(mut guard) = cache.lock() {
    if guard.len() > 32 {
      guard.clear();
    }
    guard.insert(cache_key, built.clone());
  }
  Ok(built)
}

pub fn extract_markdown_media(text: &str) -> Vec<GroupMediaAttachment> {
  let mut out = Vec::new();
  let mut seen = std::collections::HashSet::new();
  let bytes = text.as_bytes();
  let mut i = 0usize;
  while i + 3 < bytes.len() {
    if bytes[i] == b'!' && bytes[i + 1] == b'[' {
      if let Some(close_bracket) = text[i + 2..].find("](") {
        let alt_start = i + 2;
        let url_start = alt_start + close_bracket + 2;
        if let Some(close_paren) = text[url_start..].find(')') {
          let alt = text[alt_start..alt_start + close_bracket].trim();
          let raw_target = text[url_start..url_start + close_paren].trim();
          let url = raw_target
            .split_whitespace()
            .next()
            .unwrap_or("")
            .trim_matches(['<', '>']);
          if (url.starts_with("https://")
            || url.starts_with("http://")
            || url.starts_with("data:image/"))
            && seen.insert(url.to_string())
          {
            let lower = url.to_ascii_lowercase();
            let kind = if lower.contains(".mp4") || lower.contains(".webm") || lower.contains(".mov") {
              "video"
            } else {
              "image"
            };
            out.push(GroupMediaAttachment {
              kind: kind.to_string(),
              url: url.to_string(),
              mime_type: None,
              name: if alt.is_empty() { None } else { Some(alt.to_string()) },
            });
          }
          i = url_start + close_paren + 1;
          continue;
        }
      }
    }
    i += 1;
  }
  out
}

/// 每个服务允许携带 Cookie 的一方域名（只含登录域名，不含素材 CDN）。
/// 素材 CDN 不需要 Cookie，因此一律不发送，避免把登录态泄露给第三方主机。
fn provider_cookie_hosts(provider: &str) -> &'static [&'static str] {
  match provider {
    "muse" => &["muse.ai", "meta.ai", "metaaivm.com", "meta.com"],
    "hark" => &["hark.com"],
    "cue" => &["cue.im", "manus.im", "manus.space"],
    "xiaodou" => &["doubao.com"],
    "dot" => &["chatgpt.com", "openai.com"],
    _ => &[],
  }
}

pub fn host_matches_domain(host: &str, domain: &str) -> bool {
  let host = host.trim().trim_end_matches('.').to_ascii_lowercase();
  let domain = domain.trim().trim_end_matches('.').to_ascii_lowercase();
  host == domain || host.ends_with(&format!(".{domain}"))
}

/// 只允许把 Cookie 发给该服务自己的登录域名（精确匹配或子域）。
pub fn cookie_allowed_for_provider(provider: &str, host: &str) -> bool {
  provider_cookie_hosts(provider)
    .iter()
    .any(|domain| host_matches_domain(host, domain))
}

fn is_private_hostname(host: &str) -> bool {
  let lower = host.trim().trim_end_matches('.').to_ascii_lowercase();
  lower == "localhost"
    || lower.ends_with(".localhost")
    || lower.ends_with(".local")
    || lower.ends_with(".internal")
    || lower.ends_with(".lan")
    || lower.ends_with(".home.arpa")
    || lower == "[::1]"
}

fn is_private_or_loopback_ip(ip: std::net::IpAddr) -> bool {
  match ip {
    std::net::IpAddr::V4(v4) => {
      v4.is_private()
        || v4.is_loopback()
        || v4.is_link_local()
        || v4.is_broadcast()
        || v4.is_documentation()
        || v4.is_unspecified()
        || v4.is_multicast()
        || v4.octets()[0] == 0
        || (v4.octets()[0] == 100 && (64..=127).contains(&v4.octets()[1]))
    }
    std::net::IpAddr::V6(v6) => {
      v6.is_loopback()
        || v6.is_unspecified()
        || v6.is_multicast()
        || v6.is_unique_local()
        || v6.is_unicast_link_local()
        || v6
          .to_ipv4_mapped()
          .is_some_and(|v4| is_private_or_loopback_ip(std::net::IpAddr::V4(v4)))
    }
  }
}

/// 素材地址只允许公网 HTTPS：拒绝明文 HTTP、内网/回环/链路本地地址与带账号密码的 URL。
pub fn validate_media_url(raw: &str) -> Result<url::Url, String> {
  let parsed = url::Url::parse(raw.trim()).map_err(|_| "素材地址非法".to_string())?;
  if parsed.scheme() != "https" {
    return Err("素材地址仅支持 HTTPS".to_string());
  }
  if !parsed.username().is_empty() || parsed.password().is_some() {
    return Err("素材地址不允许携带账号密码".to_string());
  }
  let host = parsed.host_str().ok_or_else(|| "素材地址缺少主机名".to_string())?;
  if is_private_hostname(host) {
    return Err("素材地址指向内网主机".to_string());
  }
  if let Ok(ip) = host.trim_matches(['[', ']']).parse::<std::net::IpAddr>() {
    if is_private_or_loopback_ip(ip) {
      return Err("素材地址指向内网地址".to_string());
    }
  }
  Ok(parsed)
}

pub async fn fetch_media_as_data_url(
  client: &reqwest::Client,
  provider: &str,
  cookie_header: &str,
  media_url: &str,
  fallback_mime: &str,
  max_bytes: usize,
) -> Option<String> {
  let parsed = validate_media_url(media_url).ok()?;
  let initial_host = parsed.host_str().unwrap_or("").to_string();
  let mut req = client.get(parsed);
  // 只有该服务自己的登录域名才带上 Cookie，第三方 CDN 一律不带。
  if !cookie_header.trim().is_empty() && cookie_allowed_for_provider(provider, &initial_host) {
    req = req.header(reqwest::header::COOKIE, cookie_header);
  }
  let resp = req.send().await.ok()?;
  if !resp.status().is_success() {
    return None;
  }
  // 重定向后同样要落到公网 HTTPS 主机，防止被引导到内网地址。
  let final_url = resp.url().clone();
  let final_host = final_url.host_str().unwrap_or("").to_string();
  if final_url.scheme() != "https"
    || is_private_hostname(&final_host)
    || final_host.parse::<std::net::IpAddr>().is_ok_and(is_private_or_loopback_ip)
  {
    return None;
  }
  let content_type = resp
    .headers()
    .get(reqwest::header::CONTENT_TYPE)
    .and_then(|v| v.to_str().ok())
    .map(|s| s.split(';').next().unwrap_or(s).trim().to_string())
    .filter(|s| !s.is_empty())
    .unwrap_or_else(|| fallback_mime.to_string());
  if let Some(len) = resp.content_length() {
    if len as usize > max_bytes {
      return None;
    }
  }
  let bytes = resp.bytes().await.ok()?;
  if bytes.is_empty() || bytes.len() > max_bytes {
    return None;
  }
  let b64 = base64::engine::general_purpose::STANDARD.encode(&bytes);
  Some(format!("data:{content_type};base64,{b64}"))
}

#[cfg(test)]
mod tests {
  use super::*;


  #[test]
  fn cookie_only_for_first_party_provider_hosts() {
    assert!(cookie_allowed_for_provider("cue", "cue.im"));
    assert!(cookie_allowed_for_provider("cue", "www.cue.im"));
    assert!(cookie_allowed_for_provider("muse", "muse.ai"));
    assert!(cookie_allowed_for_provider("dot", "chatgpt.com"));
    assert!(!cookie_allowed_for_provider("cue", "evil.example.com"));
    assert!(!cookie_allowed_for_provider("cue", "cue.im.evil.com"));
    assert!(!cookie_allowed_for_provider("muse", "cue.im"));
    assert!(!cookie_allowed_for_provider("custom-abc123", "cue.im"));
  }

  #[test]
  fn media_url_requires_https() {
    assert!(validate_media_url("https://cdn.example.com/a.png").is_ok());
    assert!(validate_media_url("http://cdn.example.com/a.png").is_err());
    assert!(validate_media_url("file:///etc/passwd").is_err());
    assert!(validate_media_url("https://user:pass@cdn.example.com/a.png").is_err());
  }

  #[test]
  fn media_url_rejects_private_and_internal_targets() {
    for url in [
      "https://127.0.0.1/a.png",
      "https://127.1.2.3/a.png",
      "https://10.0.0.5/a.png",
      "https://192.168.1.10/a.png",
      "https://172.16.0.9/a.png",
      "https://169.254.169.254/latest/meta-data",
      "https://[::1]/a.png",
      "https://[fd00::1]/a.png",
      "https://localhost/a.png",
      "https://router.local/a.png",
      "https://printer.internal/a.png",
      "https://100.64.0.1/a.png",
    ] {
      assert!(validate_media_url(url).is_err(), "should reject {url}");
    }
  }
  #[test]
  fn extract_markdown_media_deduplicates_and_classifies() {
    let md = "看图 ![img](https://cdn.example.com/a.png) 和 ![vid](https://cdn.example.com/b.mp4) 以及重复 ![dup](https://cdn.example.com/a.png)";
    let list = extract_markdown_media(md);
    assert_eq!(list.len(), 2);
    assert_eq!(list[0].kind, "image");
    assert_eq!(list[0].url, "https://cdn.example.com/a.png");
    assert_eq!(list[1].kind, "video");
  }

  #[test]
  fn classify_transport_hint_identifies_proxy_tunnel_and_timeout() {
    assert_eq!(
      classify_transport_hint("hyper::Error(Connect, TunnelUnsuccessful): 503", false, true),
      Some("代理隧道不可用，请检查账号代理或系统代理节点")
    );
    assert_eq!(
      classify_transport_hint("proxy authentication required: 407", false, true),
      Some("代理认证失败 (HTTP 407)")
    );
    assert_eq!(
      classify_transport_hint("operation timed out", true, false),
      Some("连接超时")
    );
    assert_eq!(
      classify_transport_hint("connection refused", false, true),
      Some("网络连接失败，请检查代理或网络")
    );
    assert_eq!(classify_transport_hint("unexpected eof", false, false), None);
  }
}
