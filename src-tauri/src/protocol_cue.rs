use crate::protocol_client::{
  build_protocol_http_client, extract_markdown_media, fetch_media_as_data_url, ProtocolOutcome,
  ProtocolReply,
};
use crate::storage::{GroupMediaAttachment, QuotaDetail};
use futures_util::{Sink, SinkExt, StreamExt};
use serde_json::Value;
use std::collections::{BTreeMap, HashSet};
use std::future::Future;
use std::pin::Pin;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tokio_tungstenite::tungstenite::{
  client::IntoClientRequest, http::HeaderValue, Message,
};
use uuid::Uuid;

const CUE_WEB_ORIGIN: &str = "https://cue.im";
const CUE_API_ORIGIN: &str = "https://api.manus.im";
const CUE_WS_URL: &str = "wss://api.manus.im/socket.io/";
const CUE_UA: &str = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";

#[derive(Debug, Clone)]
#[allow(dead_code)]
pub struct CueIdentity {
  pub user_id: String,
  pub email: Option<String>,
  pub name: Option<String>,
  pub avatar: Option<String>,
  pub quota_text: Option<String>,
  pub quota_percent: Option<u8>,
  pub quota_detail: Option<QuotaDetail>,
}

fn gen_cue_id22() -> String {
  use rand::Rng;
  const ALPHABET: &[u8] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz";
  let mut rng = rand::thread_rng();
  (0..22)
    .map(|_| ALPHABET[rng.gen_range(0..ALPHABET.len())] as char)
    .collect()
}

fn now_ms() -> u64 {
  SystemTime::now()
    .duration_since(UNIX_EPOCH)
    .map(|d| d.as_millis() as u64)
    .unwrap_or(0)
}

/// Cue 的事件时间戳在网页端是毫秒，但接口不同分支偶尔给秒。
/// 不统一的话「发送之后的新回复」这条过滤会把真实回复当成陈年旧消息丢掉。
pub(crate) fn normalize_ts_ms(ts: u64) -> u64 {
  if ts > 0 && ts < 100_000_000_000 {
    ts.saturating_mul(1000)
  } else {
    ts
  }
}

/// 手机本地时钟与 Cue 服务端时钟可能相差几十秒（v0.6.4 真机实测：手机快 30 秒）。
/// 发送前快照成功时以服务端时间戳为下界，和手机快慢无关；
/// 快照失败只能用本地发送时间兜底时，容忍 2 分钟偏差，绝不因几秒偏差丢掉新回复。
pub(crate) const CUE_CLOCK_SKEW_TOLERANCE_MS: u64 = 120_000;
/// 2001-09-09 的 epoch 毫秒；比这小的数值不可能来自真实发送，单测里的小时间戳按旧的 5 秒处理。
const CUE_EPOCH_MS_FLOOR: u64 = 1_000_000_000_000;
const CUE_SMALL_CLOCK_TOLERANCE_MS: u64 = 5_000;

fn cue_clock_tolerance_ms(sent_at_ms: u64) -> u64 {
  if sent_at_ms >= CUE_EPOCH_MS_FLOOR {
    CUE_CLOCK_SKEW_TOLERANCE_MS
  } else {
    CUE_SMALL_CLOCK_TOLERANCE_MS
  }
}

/// 本轮「新回复」的时间下界（毫秒）。
///
/// 快照成功时用服务端自己返回的历史最大时间戳，完全不依赖手机时钟；
/// 快照失败才退回本地发送时间，并放宽到 2 分钟时钟偏差。
pub(crate) fn cue_reply_floor_ms(snapshot_ok: bool, pre_send_max_ts: u64, sent_at_ms: u64) -> u64 {
  if snapshot_ok && pre_send_max_ts > 0 {
    // 留 1 秒容差，避免服务端同秒/同毫秒排序把刚发出的这一轮也算成旧消息。
    pre_send_max_ts.saturating_sub(1_000)
  } else if sent_at_ms > 0 {
    sent_at_ms.saturating_sub(cue_clock_tolerance_ms(sent_at_ms))
  } else {
    0
  }
}

fn decode_cookie_value(raw: &str) -> String {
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

pub fn extract_cookie_value(cookie_header: &str, target_name: &str) -> Option<String> {
  for part in cookie_header.split(';') {
    let trimmed = part.trim();
    let Some((name, val)) = trimmed.split_once('=') else {
      continue;
    };
    if name.trim().eq_ignore_ascii_case(target_name) {
      let clean = val.trim().trim_matches('"');
      if !clean.is_empty() {
        return Some(decode_cookie_value(clean));
      }
    }
  }
  None
}

pub fn extract_cue_token(cookie_header: &str) -> Option<String> {
  extract_cookie_value(cookie_header, "cue_session_id")
    .or_else(|| extract_cookie_value(cookie_header, "session_id"))
}

/// 兼容查询串 / URL 片段 / 多种参数名的 Cue 回调解析，实现在 `cue_callback` 纯逻辑模块里。
pub use crate::cue_callback::extract_cue_callback_token;

pub fn extract_cue_token_from_input(raw: &str) -> Option<String> {
  let trimmed = raw.trim();
  if trimmed.is_empty() {
    return None;
  }
  if trimmed.starts_with("cue://") || trimmed.starts_with("cuedev://") {
    return extract_cue_callback_token(trimmed, None).ok();
  }
  if let Some(tok) = extract_cue_token(trimmed) {
    return Some(tok);
  }
  if !trimmed.starts_with('[')
    && !trimmed.starts_with('{')
    && !trimmed.contains('\n')
    && !trimmed.contains('\t')
    && !trimmed.contains(' ')
    && !trimmed.contains(';')
    && !trimmed.contains('=')
    && trimmed.len() >= 16
  {
    return Some(trimmed.to_string());
  }
  None
}

pub fn build_cue_cookie_specs(token: &str) -> Vec<crate::platform::ImportedCookieSpec> {
  let clean = token.trim().to_string();
  let max_age = Some(90 * 86_400);
  vec![
    crate::platform::ImportedCookieSpec {
      name: "cue_session_id".to_string(),
      value: clean.clone(),
      domain: ".cue.im".to_string(),
      path: "/".to_string(),
      secure: true,
      http_only: false,
      same_site: Some("lax".to_string()),
      max_age_secs: max_age,
    },
    crate::platform::ImportedCookieSpec {
      name: "session_id".to_string(),
      value: clean.clone(),
      domain: ".manus.im".to_string(),
      path: "/".to_string(),
      secure: true,
      http_only: false,
      same_site: Some("lax".to_string()),
      max_age_secs: max_age,
    },
    crate::platform::ImportedCookieSpec {
      name: "session_id".to_string(),
      value: clean,
      domain: "api.manus.im".to_string(),
      path: "/".to_string(),
      secure: true,
      http_only: false,
      same_site: Some("lax".to_string()),
      max_age_secs: max_age,
    },
  ]
}

pub fn extract_session_uid_from_url(raw: &str) -> Option<String> {
  let trimmed = raw.trim();
  if trimmed.is_empty() {
    return None;
  }
  if let Ok(parsed) = url::Url::parse(trimmed) {
    let segs: Vec<&str> = parsed
      .path_segments()
      .map(|s| s.filter(|p| !p.is_empty()).collect())
      .unwrap_or_default();
    if let Some(pos) = segs.iter().position(|s| *s == "chat" || *s == "session") {
      if let Some(uid) = segs.get(pos + 1) {
        if !uid.trim().is_empty() {
          return Some(uid.trim().to_string());
        }
      }
    }
    if let Some(q_uid) = parsed
      .query_pairs()
      .find(|(k, _)| k == "sessionId" || k == "sessionUid")
      .map(|(_, v)| v.trim().to_string())
      .filter(|v| !v.is_empty())
    {
      return Some(q_uid);
    }
  }
  if !trimmed.contains('/') && !trimmed.contains(':') && trimmed.len() >= 6 {
    return Some(trimmed.to_string());
  }
  None
}

fn cue_rpc_headers(cookie_header: &str, token: Option<&str>) -> reqwest::header::HeaderMap {
  let mut h = reqwest::header::HeaderMap::new();
  if !cookie_header.trim().is_empty() {
    if let Ok(v) = reqwest::header::HeaderValue::from_str(cookie_header) {
      h.insert(reqwest::header::COOKIE, v);
    }
  }
  if let Some(tok) = token.filter(|s| !s.trim().is_empty()) {
    if let Ok(v) = reqwest::header::HeaderValue::from_str(&format!("Bearer {tok}")) {
      h.insert(reqwest::header::AUTHORIZATION, v);
    }
  }
  h.insert(
    reqwest::header::ORIGIN,
    reqwest::header::HeaderValue::from_static(CUE_WEB_ORIGIN),
  );
  h.insert(
    reqwest::header::REFERER,
    reqwest::header::HeaderValue::from_static("https://cue.im/"),
  );
  h.insert(
    reqwest::header::CONTENT_TYPE,
    reqwest::header::HeaderValue::from_static("application/json"),
  );
  h.insert(
    reqwest::header::ACCEPT,
    reqwest::header::HeaderValue::from_static("application/json"),
  );
  h.insert(
    reqwest::header::USER_AGENT,
    reqwest::header::HeaderValue::from_static(CUE_UA),
  );
  h.insert(
    reqwest::header::HeaderName::from_static("connect-protocol-version"),
    reqwest::header::HeaderValue::from_static("1"),
  );
  h.insert(
    reqwest::header::HeaderName::from_static("x-product-name"),
    reqwest::header::HeaderValue::from_static("manus-agents"),
  );
  h.insert(
    reqwest::header::HeaderName::from_static("x-client-type"),
    reqwest::header::HeaderValue::from_static("web"),
  );
  h.insert(
    reqwest::header::HeaderName::from_static("x-client-locale"),
    reqwest::header::HeaderValue::from_static("zh-CN"),
  );
  if let Ok(cid) = reqwest::header::HeaderValue::from_str(&Uuid::new_v4().to_string()) {
    h.insert(reqwest::header::HeaderName::from_static("x-client-id"), cid);
  }
  h
}

async fn cue_rpc_post(
  client: &reqwest::Client,
  cookie_header: &str,
  token: Option<&str>,
  service_method: &str,
  body: Value,
) -> ProtocolOutcome<Value> {
  let url = format!("{CUE_API_ORIGIN}/{service_method}");
  let started = std::time::Instant::now();
  let resp = match client
    .post(&url)
    .headers(cue_rpc_headers(cookie_header, token))
    .json(&body)
    .send()
    .await
  {
    Ok(r) => r,
    Err(e) => {
      crate::diag::warn(
        "proto.cue.http",
        &[
          ("req", "POST"),
          ("path", service_method),
          ("status", "0"),
          ("dur_ms", started.elapsed().as_millis().to_string().as_str()),
        ],
      );
      return ProtocolOutcome::FallbackWebView(format!("Cue RPC 请求失败: {e}"));
    }
  };

  let status = resp.status();
  crate::diag::info(
    "proto.cue.http",
    &[
      ("req", "POST"),
      ("path", service_method),
      ("status", status.as_u16().to_string().as_str()),
      ("dur_ms", started.elapsed().as_millis().to_string().as_str()),
    ],
  );
  let text = resp.text().await.unwrap_or_default();
  if status.as_u16() == 401 || status.as_u16() == 403 {
    return ProtocolOutcome::NeedsAuth(format!("Cue 登录已失效 (HTTP {})", status.as_u16()));
  }

  let parsed: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
  if !status.is_success() {
    let code = parsed
      .get("code")
      .and_then(|v| v.as_str())
      .unwrap_or("");
    let msg = parsed
      .get("message")
      .and_then(|v| v.as_str())
      .unwrap_or("");
    if code == "unauthenticated" || code == "permission_denied" {
      return ProtocolOutcome::NeedsAuth(if msg.is_empty() {
        format!("Cue 认证失效 ({code})")
      } else {
        format!("Cue 认证失效: {msg}")
      });
    }
    return ProtocolOutcome::FallbackWebView(if msg.is_empty() {
      format!("Cue RPC {service_method} 返回 HTTP {}", status.as_u16())
    } else {
      format!("Cue RPC {service_method}: {msg}")
    });
  }

  ProtocolOutcome::Ok(parsed)
}

#[cfg_attr(not(any(desktop, mobile)), allow(dead_code))]
pub async fn check_session(
  proxy_url: Option<&url::Url>,
  cookie_header: &str,
) -> ProtocolOutcome<CueIdentity> {
  if cookie_header.trim().is_empty() {
    return ProtocolOutcome::NeedsAuth("缺少 Cue 登录 Cookie".to_string());
  }
  let token = extract_cue_token(cookie_header);
  let client = match build_protocol_http_client(proxy_url, 20) {
    Ok(c) => c,
    Err(e) => return ProtocolOutcome::FallbackWebView(e),
  };
  let data = match cue_rpc_post(
    &client,
    cookie_header,
    token.as_deref(),
    "user.v1.UserService/UserInfo",
    serde_json::json!({}),
  )
  .await
  {
    ProtocolOutcome::Ok(v) => v,
    ProtocolOutcome::NeedsAuth(m) => return ProtocolOutcome::NeedsAuth(m),
    ProtocolOutcome::FallbackWebView(m) => return ProtocolOutcome::FallbackWebView(m),
    ProtocolOutcome::NeedsApproval { .. } => unreachable!(),
  };

  let user_id = data
    .get("userId")
    .or_else(|| data.get("user_id"))
    .and_then(|v| v.as_str())
    .map(|s| s.trim().to_string())
    .filter(|s| !s.is_empty());
  let Some(user_id) = user_id else {
    return ProtocolOutcome::NeedsAuth("Cue 用户登录态无效".to_string());
  };

  let email = data
    .get("email")
    .and_then(|v| v.as_str())
    .map(|s| s.trim().to_lowercase())
    .filter(|s| s.contains('@'));
  let name = data
    .get("displayname")
    .or_else(|| data.get("nickname"))
    .or_else(|| data.get("firstname"))
    .and_then(|v| v.as_str())
    .map(|s| s.trim().to_string())
    .filter(|s| !s.is_empty());
  let avatar = data
    .get("avatar")
    .and_then(|v| v.as_str())
    .map(|s| s.trim().to_string())
    .filter(|s| s.starts_with("http://") || s.starts_with("https://") || s.starts_with("data:"));

  let trace = std::env::var("MAAM_CUE_TRACE").as_deref() == Ok("1");
  let credits_val = match cue_rpc_post(
    &client,
    cookie_header,
    token.as_deref(),
    "user.v1.UserService/GetAvailableCredits",
    serde_json::json!({}),
  )
  .await
  {
    ProtocolOutcome::Ok(v) => Some(v),
    _ => None,
  };
  let free_quota_val = if credits_val.is_none() {
    match cue_rpc_post(
      &client,
      cookie_header,
      token.as_deref(),
      "user.v1.UserService/GetFreeQuota",
      serde_json::json!({}),
    )
    .await
    {
      ProtocolOutcome::Ok(v) => Some(v),
      _ => None,
    }
  } else {
    None
  };
  if trace {
    crate::diag_trace!("[cue-trace] UserInfo={data}");
    if let Some(ref cv) = credits_val {
      crate::diag_trace!("[cue-trace] GetAvailableCredits={cv}");
    }
    if let Some(ref fq) = free_quota_val {
      crate::diag_trace!("[cue-trace] GetFreeQuota={fq}");
    }
  }

  let (quota_text, quota_percent, quota_detail) =
    build_cue_quota(&data, credits_val.as_ref(), free_quota_val.as_ref());

  ProtocolOutcome::Ok(CueIdentity {
    user_id,
    email,
    name,
    avatar,
    quota_text,
    quota_percent,
    quota_detail,
  })
}

fn json_num(val: &Value, keys: &[&str]) -> Option<f64> {
  for k in keys {
    if let Some(v) = val.get(*k) {
      if let Some(n) = v.as_f64() {
        return Some(n);
      }
      if let Some(s) = v.as_str() {
        if let Ok(n) = s.trim().parse::<f64>() {
          return Some(n);
        }
      }
    }
  }
  None
}

fn build_cue_quota(
  user_info: &Value,
  credits: Option<&Value>,
  free_quota: Option<&Value>,
) -> (Option<String>, Option<u8>, Option<QuotaDetail>) {
  let Some(c) = credits else {
    if let Some(fq) = free_quota {
      if let Some(left) = json_num(fq, &["leftQuota", "left_quota"]) {
        let left_i = left.max(0.0).round() as i64;
        let used_pct = if left_i <= 0 { Some(100) } else { None };
        let plan_value = if left_i <= 0 {
          "已用尽（剩余 0）".to_string()
        } else {
          format!("余 {left_i} 积分")
        };
        let detail = QuotaDetail {
          plan_label: "免费额度".to_string(),
          plan_value: plan_value.clone(),
          plan_subtext: Some(format!("剩余 {left_i}")),
          plan_used_percent: used_pct,
          extra_label: None,
          extra_value: None,
          extra_subtext: None,
          extra_used_percent: None,
        };
        return (Some(plan_value), if left_i <= 0 { Some(0) } else { None }, Some(detail));
      }
    }
    return (None, None, None);
  };
  let total = json_num(c, &["totalCredits", "total_credits"]);
  let refresh = json_num(c, &["refreshCredits", "refresh_credits"]);
  let max_refresh = json_num(c, &["maxRefreshCredits", "max_refresh_credits"]);
  let periodic = json_num(
    c,
    &[
      "periodicCredits",
      "periodic_credits",
      "proMonthlyCredits",
      "pro_monthly_credits",
    ],
  );
  let free = json_num(c, &["freeCredits", "free_credits"]);
  let addon = json_num(
    c,
    &[
      "addonCredits",
      "addon_credits",
      "eventCredits",
      "event_credits",
      "giftCardCredits",
      "gift_card_credits",
    ],
  );
  let refresh_interval = c
    .get("refreshInterval")
    .or_else(|| c.get("refresh_interval"))
    .and_then(|v| v.as_str())
    .unwrap_or("")
    .trim();
  let membership = user_info
    .get("membershipVersion")
    .or_else(|| user_info.get("membership_version"))
    .and_then(|v| v.as_str())
    .unwrap_or("")
    .trim();

  let cap_daily = max_refresh.unwrap_or(0.0).max(0.0);
  if cap_daily > 0.0 {
    let rem_daily = refresh.unwrap_or(0.0).max(0.0);
    let used_pct = (((cap_daily - rem_daily).max(0.0) / cap_daily) * 100.0)
      .round()
      .clamp(0.0, 100.0) as u8;
    let rem_pct = 100u8.saturating_sub(used_pct);
    let rem_i = rem_daily.round() as i64;
    let cap_i = cap_daily.round() as i64;
    let plan_label = if refresh_interval == "daily" {
      "每日积分".to_string()
    } else if !membership.is_empty() {
      format!("{} 积分", membership.to_ascii_uppercase())
    } else {
      "周期积分".to_string()
    };
    let extra_pool = total
      .map(|t| (t - rem_daily).max(0.0))
      .unwrap_or_else(|| {
        (free.unwrap_or(0.0) + periodic.unwrap_or(0.0) + addon.unwrap_or(0.0)).max(0.0)
      });
    let extra_i = extra_pool.round() as i64;
    let plan_value = if rem_i <= 0 {
      "已用尽（剩余 0）".to_string()
    } else {
      format!("{used_pct}%（剩余 {rem_i}）")
    };
    let (extra_label, extra_value, extra_used_percent) = if extra_i > 0 {
      (
        Some("额外积分".to_string()),
        Some(format!("余 {extra_i}")),
        None,
      )
    } else {
      (None, None, None)
    };
    let detail = QuotaDetail {
      plan_label,
      plan_value: plan_value.clone(),
      plan_subtext: Some(format!("余 {rem_i}/{cap_i} 积分")),
      plan_used_percent: Some(used_pct),
      extra_label,
      extra_value,
      extra_subtext: total.map(|t| format!("总可用 {} 积分", t.round() as i64)),
      extra_used_percent,
    };
    return (Some(plan_value), Some(rem_pct), Some(detail));
  }

  let rem_total = total
    .unwrap_or_else(|| free.unwrap_or(0.0) + periodic.unwrap_or(0.0) + addon.unwrap_or(0.0))
    .max(0.0);
  if total.is_none() && free.is_none() && periodic.is_none() && addon.is_none() {
    return (None, None, None);
  }
  let rem_i = rem_total.round() as i64;
  let plan_label = if !membership.is_empty() {
    format!("{} 积分", membership.to_ascii_uppercase())
  } else {
    "可用积分".to_string()
  };
  let (plan_value, used_pct, rem_pct) = if rem_i <= 0 {
    ("已用尽（剩余 0）".to_string(), Some(100), Some(0))
  } else {
    (format!("余 {rem_i} 积分"), None, None)
  };
  let detail = QuotaDetail {
    plan_label,
    plan_value: plan_value.clone(),
    plan_subtext: Some(format!("剩余 {rem_i} 积分")),
    plan_used_percent: used_pct,
    extra_label: None,
    extra_value: None,
    extra_subtext: None,
    extra_used_percent: None,
  };
  (Some(plan_value), rem_pct, Some(detail))
}

fn parse_cue_agent_object(a: &Value) -> Option<crate::storage::CueAgentProfile> {
  let obj = a.as_object()?;
  let session_uid = obj
    .get("sessionUid")
    .or_else(|| obj.get("session_uid"))
    .and_then(|v| v.as_str())
    .map(str::trim)
    .filter(|s| !s.is_empty())?
    .to_string();
  let agent_uid = obj
    .get("uid")
    .or_else(|| obj.get("agentUid"))
    .or_else(|| obj.get("agent_uid"))
    .or_else(|| obj.get("id"))
    .and_then(|v| v.as_str())
    .map(str::trim)
    .filter(|s| !s.is_empty())
    .unwrap_or(&session_uid)
    .to_string();
  let is_manus = obj
    .get("isManus")
    .or_else(|| obj.get("is_manus"))
    .and_then(|v| v.as_bool())
    .unwrap_or(false);
  let name = obj
    .get("name")
    .or_else(|| obj.get("displayName"))
    .or_else(|| obj.get("display_name"))
    .or_else(|| obj.get("title"))
    .and_then(|v| v.as_str())
    .map(str::trim)
    .filter(|s| !s.is_empty())
    .map(|s| s.chars().take(48).collect::<String>())
    .unwrap_or_else(|| {
      if is_manus {
        "Manus".to_string()
      } else {
        "Cue Agent".to_string()
      }
    });
  let description = obj
    .get("description")
    .or_else(|| obj.get("bio"))
    .or_else(|| obj.get("role"))
    .and_then(|v| v.as_str())
    .map(str::trim)
    .filter(|s| !s.is_empty())
    .map(|s| s.chars().take(160).collect::<String>());
  let avatar_url = obj
    .get("avatarUrl")
    .or_else(|| obj.get("avatar_url"))
    .or_else(|| obj.get("avatar"))
    .or_else(|| obj.get("iconUrl"))
    .and_then(|v| v.as_str())
    .map(str::trim)
    .filter(|s| s.starts_with("http://") || s.starts_with("https://") || s.starts_with("data:"))
    .map(ToString::to_string);
  Some(crate::storage::CueAgentProfile {
    agent_uid,
    session_uid,
    name,
    description,
    avatar_url,
    is_manus,
    is_custom: false,
    role_prompt: None,
  })
}

pub fn parse_cue_agents_list(list_val: &Value) -> Vec<crate::storage::CueAgentProfile> {
  let mut out: Vec<crate::storage::CueAgentProfile> = Vec::new();
  let mut seen_sessions = HashSet::new();
  if let Some(arr) = list_val.get("agents").and_then(|v| v.as_array()) {
    for item in arr {
      if let Some(prof) = parse_cue_agent_object(item) {
        if seen_sessions.insert(prof.agent_uid.clone()) {
          out.push(prof);
        }
      }
    }
  }
  out.sort_by_key(|p| !p.is_manus);
  out
}

pub async fn list_cue_agents(
  proxy_url: Option<&url::Url>,
  cookie_header: &str,
) -> ProtocolOutcome<Vec<crate::storage::CueAgentProfile>> {
  let token = extract_cue_token(cookie_header);
  if token.is_none() && cookie_header.trim().is_empty() {
    return ProtocolOutcome::NeedsAuth("未找到有效的 Cue 登录凭据".to_string());
  }
  let client = match build_protocol_http_client(proxy_url, 20) {
    Ok(c) => c,
    Err(e) => return ProtocolOutcome::FallbackWebView(e),
  };
  let list_val = match cue_rpc_post(
    &client,
    cookie_header,
    token.as_deref(),
    "agents.v1.AgentsService/ListAgentsV2",
    serde_json::json!({
      "agentsOffset": 0,
      "agentsLimit": 100,
      "channelsOffset": 0,
      "channelsLimit": 1
    }),
  )
  .await
  {
    ProtocolOutcome::Ok(v) => v,
    ProtocolOutcome::NeedsAuth(m) => return ProtocolOutcome::NeedsAuth(m),
    ProtocolOutcome::FallbackWebView(m) => return ProtocolOutcome::FallbackWebView(m),
    ProtocolOutcome::NeedsApproval { .. } => unreachable!(),
  };

  let mut agents = parse_cue_agents_list(&list_val);
  if agents.is_empty() {
    if let ProtocolOutcome::Ok(init_val) = cue_rpc_post(
      &client,
      cookie_header,
      token.as_deref(),
      "agents.v1.AgentsService/InitManusAgent",
      serde_json::json!({}),
    )
    .await
    {
      if let Some(prof) = init_val.get("agent").and_then(parse_cue_agent_object) {
        agents.push(prof);
      }
    }
  }
  ProtocolOutcome::Ok(agents)
}

async fn resolve_session_uid(
  client: &reqwest::Client,
  cookie_header: &str,
  token: Option<&str>,
  bound_thread_url: Option<&str>,
) -> ProtocolOutcome<(String, String)> {
  if let Some(bound) = bound_thread_url.and_then(extract_session_uid_from_url) {
    let url = format!("{CUE_WEB_ORIGIN}/chat/{bound}");
    return ProtocolOutcome::Ok((bound, url));
  }

  let list_val = match cue_rpc_post(
    client,
    cookie_header,
    token,
    "agents.v1.AgentsService/ListAgentsV2",
    serde_json::json!({
      "agentsOffset": 0,
      "agentsLimit": 100,
      "channelsOffset": 0,
      "channelsLimit": 1
    }),
  )
  .await
  {
    ProtocolOutcome::Ok(v) => v,
    ProtocolOutcome::NeedsAuth(m) => return ProtocolOutcome::NeedsAuth(m),
    ProtocolOutcome::FallbackWebView(m) => return ProtocolOutcome::FallbackWebView(m),
    ProtocolOutcome::NeedsApproval { .. } => unreachable!(),
  };

  let agents = list_val
    .get("agents")
    .and_then(|v| v.as_array())
    .cloned()
    .unwrap_or_default();
  let preferred = agents
    .iter()
    .find(|a| {
      a.get("isManus").and_then(|v| v.as_bool()).unwrap_or(false)
        && a
          .get("sessionUid")
          .and_then(|v| v.as_str())
          .map(|s| !s.trim().is_empty())
          .unwrap_or(false)
    })
    .or_else(|| {
      agents.iter().find(|a| {
        a.get("sessionUid")
          .and_then(|v| v.as_str())
          .map(|s| !s.trim().is_empty())
          .unwrap_or(false)
      })
    });

  if let Some(uid) = preferred
    .and_then(|a| a.get("sessionUid"))
    .and_then(|v| v.as_str())
    .map(|s| s.trim().to_string())
  {
    let url = format!("{CUE_WEB_ORIGIN}/chat/{uid}");
    return ProtocolOutcome::Ok((uid, url));
  }

  let init_val = match cue_rpc_post(
    client,
    cookie_header,
    token,
    "agents.v1.AgentsService/InitManusAgent",
    serde_json::json!({}),
  )
  .await
  {
    ProtocolOutcome::Ok(v) => v,
    ProtocolOutcome::NeedsAuth(m) => return ProtocolOutcome::NeedsAuth(m),
    ProtocolOutcome::FallbackWebView(m) => return ProtocolOutcome::FallbackWebView(m),
    ProtocolOutcome::NeedsApproval { .. } => unreachable!(),
  };

  if let Some(uid) = init_val
    .get("agent")
    .and_then(|a| a.get("sessionUid"))
    .and_then(|v| v.as_str())
    .map(|s| s.trim().to_string())
    .filter(|s| !s.is_empty())
  {
    let url = format!("{CUE_WEB_ORIGIN}/chat/{uid}");
    return ProtocolOutcome::Ok((uid, url));
  }

  ProtocolOutcome::FallbackWebView("Cue 未找到可用 Agent 会话".to_string())
}

#[derive(Debug, Clone)]
pub struct CueRemoteMessage {
  pub id: String,
  pub role: String,
  pub content: String,
  pub created_at_ms: u64,
  pub attachments: Vec<(String, Option<String>, Option<String>)>,
}

#[derive(Debug, Clone)]
pub struct CueSendResult {
  pub reply: ProtocolReply,
  pub last_event_id: Option<String>,
  pub user_remote_id: Option<String>,
  pub assistant_remote_id: Option<String>,
}

fn extract_event_content(ev: &serde_json::Map<String, Value>) -> String {
  let raw = ev.get("content").and_then(|v| v.as_str()).unwrap_or("");
  if !raw.is_empty() {
    return raw.to_string();
  }
  if let Some(arr) = ev.get("contents").and_then(|v| v.as_array()) {
    let mut parts = Vec::new();
    for item in arr {
      if item.get("noRender").and_then(|v| v.as_bool()).unwrap_or(false) {
        continue;
      }
      if let Some(val) = item.get("value").or_else(|| item.get("text")).and_then(|v| v.as_str()) {
        let clean = val.trim();
        if !clean.is_empty() {
          parts.push(clean);
        }
      }
    }
    if !parts.is_empty() {
      return parts.join("\n");
    }
  }
  String::new()
}

fn extract_event_attachments(
  ev: &serde_json::Map<String, Value>,
) -> Vec<(String, Option<String>, Option<String>)> {
  let mut out = Vec::new();
  let Some(atts) = ev.get("attachments").and_then(|v| v.as_array()) else {
    return out;
  };
  for att in atts {
    let url = att
      .get("publicUrl")
      .or_else(|| att.get("url"))
      .and_then(|v| v.as_str())
      .map(str::trim)
      .filter(|s| s.starts_with("http://") || s.starts_with("https://"));
    if let Some(u) = url {
      let name = att
        .get("filename")
        .or_else(|| att.get("fileName"))
        .or_else(|| att.get("name"))
        .and_then(|v| v.as_str())
        .map(str::trim)
        .map(ToString::to_string);
      let mime = att
        .get("mimeType")
        .or_else(|| att.get("contentType"))
        .and_then(|v| v.as_str())
        .map(str::trim)
        .map(ToString::to_string);
      out.push((u.to_string(), mime, name));
    }
  }
  out
}

#[derive(Debug, Default)]
pub(crate) struct CueStreamAccumulator {
  streams: BTreeMap<String, String>,
  active_order: Vec<String>,
  seen_deltas: HashSet<String>,
  seen_attachments: HashSet<String>,
  attachments: Vec<(String, Option<String>, Option<String>)>,
  expected_user_msg_id: Option<String>,
  /// 发送前会话里已存在的消息 ID。用于识别「本次发送后才出现的新消息」，
  /// 避免把上一轮的旧回复当成这一轮的答案，也避免因为等不到自己的回声而永久空转。
  known_ids: HashSet<String>,
  send_started_ms: u64,
  /// 发送前的会话快照是否取到了（true 时下界用服务端时间戳，不再依赖手机时钟）。
  snapshot_ok: bool,
  /// 发送前快照里最新一条消息的时间戳（服务端时钟，秒/毫秒已归一）。
  pre_send_max_ts: u64,
  user_msg_acked: bool,
  user_msg_ack_ts: Option<u64>,
  last_event_id: Option<String>,
  assistant_msg_ids: Vec<String>,
  seen_running: bool,
  settled: bool,
  error_msg: Option<String>,
  /// 是否因为「新消息 id 不在发送前快照里」而提前认定本轮已有回复（服务端回声 id 不一致时的兜底）。
  adhoc_ack: bool,
}

impl CueStreamAccumulator {
  fn is_known(&self, id: &str) -> bool {
    !id.is_empty() && self.known_ids.contains(id)
  }

  /// 本轮新消息的时间下界：快照成功看服务端时间，快照失败退回手机发送时间（宽限 2 分钟）。
  fn fresh_floor_ms(&self) -> u64 {
    cue_reply_floor_ms(self.snapshot_ok, self.pre_send_max_ts, self.send_started_ms)
  }

  /// 是不是发送之前就已经存在的旧事件（服务端帧可能重放、也可能晚到）。
  fn is_stale_before_send(&self, ev_ts: Option<u64>) -> bool {
    let floor = self.fresh_floor_ms();
    floor > 0 && ev_ts.is_some_and(|ts| ts < floor)
  }

  /// 一条新出现的消息：不在发送前快照里，且时间不早于本轮下界。
  fn is_fresh_after_send(&self, id: &str, ev_ts: Option<u64>) -> bool {
    if self.is_known(id) {
      return false;
    }
    match ev_ts {
      Some(ts) => ts >= self.fresh_floor_ms(),
      None => true,
    }
  }

  fn record_event_id(&mut self, ev: &serde_json::Map<String, Value>, top_id: Option<&str>) {
    if let Some(eid) = ev
      .get("id")
      .and_then(|v| v.as_str())
      .or(top_id)
      .map(str::trim)
      .filter(|s| !s.is_empty())
    {
      self.last_event_id = Some(eid.to_string());
    }
  }

  fn push_single_event(&mut self, ev: &serde_json::Map<String, Value>, top_id: Option<&str>) -> bool {
    let ev_type = ev.get("type").and_then(|v| v.as_str()).unwrap_or("");
    let ev_ts = ev
      .get("timestamp")
      .and_then(|v| v.as_u64())
      .map(normalize_ts_ms);
    let awaiting_ack = self.expected_user_msg_id.is_some() && !self.user_msg_acked;
    let stale_before_send = self.is_stale_before_send(ev_ts);
    match ev_type {
      "chatDelta" => {
        if stale_before_send {
          return false;
        }
        let delta_target = ev
          .get("targetEventId")
          .and_then(|v| v.as_str())
          .unwrap_or("");
        if awaiting_ack {
          // 还没收到自己那条消息的回声时，只放行「发送后新出现的消息」的增量；
          // 一旦出现就当成本轮的回复，避免服务端改了回声 id 时永久卡在「思考中」。
          if !self.is_fresh_after_send(delta_target, ev_ts) {
            return false;
          }
          self.user_msg_acked = true;
          self.adhoc_ack = true;
          if self.user_msg_ack_ts.is_none() {
            self.user_msg_ack_ts = ev_ts;
          }
        }
        if let (Some(ack_ts), Some(ts)) = (self.user_msg_ack_ts, ev_ts) {
          if ts < ack_ts {
            return false;
          }
        }
        let delta_id = ev.get("id").and_then(|v| v.as_str()).unwrap_or("");
        if !delta_id.is_empty() && !self.seen_deltas.insert(delta_id.to_string()) {
          return false;
        }
        let sender = ev.get("sender").and_then(|v| v.as_str()).unwrap_or("assistant");
        if sender != "assistant" {
          return false;
        }
        let target_id = ev
          .get("targetEventId")
          .and_then(|v| v.as_str())
          .unwrap_or("_default")
          .to_string();
        let chunk = ev
          .get("delta")
          .and_then(|d| d.get("content"))
          .and_then(|c| c.as_str())
          .unwrap_or("");
        if chunk.is_empty() {
          return false;
        }
        self.seen_running = true;
        self.settled = false;
        if target_id != "_default" && !self.assistant_msg_ids.contains(&target_id) {
          self.assistant_msg_ids.push(target_id.clone());
        }
        if !self.streams.contains_key(&target_id) {
          self.active_order.push(target_id.clone());
        }
        self.streams.entry(target_id).or_default().push_str(chunk);
        true
      }
      "chat" => {
        let sender = ev.get("sender").and_then(|v| v.as_str()).unwrap_or("");
        if sender == "user" {
          let ev_id = ev.get("id").and_then(|v| v.as_str()).unwrap_or("");
          if self.expected_user_msg_id.as_deref() == Some(ev_id) && !ev_id.is_empty() {
            self.user_msg_acked = true;
            if let Some(ts) = ev_ts {
              self.user_msg_ack_ts = Some(ts);
            }
            self.record_event_id(ev, top_id);
          } else if !awaiting_ack && !stale_before_send {
            self.record_event_id(ev, top_id);
          }
          return false;
        }
        if sender != "assistant" || stale_before_send {
          return false;
        }
        let pre_msg_id = ev.get("id").and_then(|v| v.as_str()).unwrap_or("");
        if awaiting_ack {
          if !self.is_fresh_after_send(pre_msg_id, ev_ts) {
            return false;
          }
          self.user_msg_acked = true;
          self.adhoc_ack = true;
          if self.user_msg_ack_ts.is_none() {
            self.user_msg_ack_ts = ev_ts;
          }
        }
        self.record_event_id(ev, top_id);
        if ev.get("noRender").and_then(|v| v.as_bool()).unwrap_or(false)
          || ev.get("userCanceled").and_then(|v| v.as_bool()).unwrap_or(false)
          || ev.get("fromSnapshot").and_then(|v| v.as_bool()).unwrap_or(false)
        {
          return false;
        }
        if let (Some(ack_ts), Some(ts)) = (self.user_msg_ack_ts, ev_ts) {
          if ts < ack_ts {
            return false;
          }
        }
        let msg_id = ev
          .get("id")
          .and_then(|v| v.as_str())
          .or(top_id)
          .unwrap_or("_default")
          .to_string();
        let content = extract_event_content(ev);
        let mut changed = false;
        if !content.is_empty() {
          self.seen_running = true;
          self.settled = false;
          if msg_id != "_default" && !self.assistant_msg_ids.contains(&msg_id) {
            self.assistant_msg_ids.push(msg_id.clone());
          }
          if !self.streams.contains_key(&msg_id) {
            self.active_order.push(msg_id.clone());
          }
          let entry = self.streams.entry(msg_id).or_default();
          if content != entry.as_str() {
            *entry = content;
            changed = true;
          }
        }
        for (u, mime, name) in extract_event_attachments(ev) {
          if self.seen_attachments.insert(u.clone()) {
            self.settled = false;
            self.attachments.push((u, mime, name));
            changed = true;
          }
        }
        if let Some(err_type) = ev.get("errorType").and_then(|v| v.as_str()) {
          if !err_type.trim().is_empty() && self.error_msg.is_none() {
            self.error_msg = Some(format!("Cue 响应异常: {err_type}"));
          }
        }
        changed
      }
      "statusUpdate" => {
        if stale_before_send {
          return false;
        }
        if awaiting_ack {
          // 运行中状态不代表本轮的回复，保持等待回声，但不要因此丢掉后续增量判断。
          return false;
        }
        self.record_event_id(ev, top_id);
        if ev.get("fromSnapshot").and_then(|v| v.as_bool()).unwrap_or(false) {
          return false;
        }
        let st = ev.get("agentStatus").and_then(|v| v.as_str()).unwrap_or("");
        if matches!(st, "running" | "thinking" | "working" | "pending") {
          self.seen_running = true;
          self.settled = false;
          return false;
        }
        if matches!(st, "stopped" | "error") {
          if let (Some(ack_ts), Some(ts)) = (self.user_msg_ack_ts, ev_ts) {
            if ts < ack_ts {
              return false;
            }
          }
          if st == "error" {
            let desc = ev
              .get("description")
              .and_then(|v| v.as_str())
              .unwrap_or("Cue 任务运行出错")
              .trim()
              .to_string();
            if !desc.is_empty() {
              self.error_msg = Some(desc);
            }
            self.settled = true;
            return true;
          }
          if self.seen_running
            || self.user_msg_acked
            || !self.streams.is_empty()
            || !self.attachments.is_empty()
          {
            self.settled = true;
            return true;
          }
          return false;
        }
        false
      }
      _ => false,
    }
  }

  pub fn push_frame(&mut self, json_payload: &Value, target_session_id: &str) -> bool {
    let Some(obj) = json_payload.as_object() else {
      return false;
    };
    if let Some(sid) = obj.get("sessionId").and_then(|v| v.as_str()) {
      if !sid.is_empty() && sid != target_session_id {
        return false;
      }
    }

    let top_type = obj.get("type").and_then(|v| v.as_str()).unwrap_or("");
    if top_type == "agent_error" {
      let msg = obj
        .get("message")
        .and_then(|v| v.as_str())
        .unwrap_or("Cue Agent 返回错误")
        .trim()
        .to_string();
      if !msg.is_empty() {
        self.error_msg = Some(msg);
      }
      self.settled = true;
      return true;
    }

    if top_type != "event" {
      return false;
    }

    let top_id = obj.get("id").and_then(|v| v.as_str());
    let Some(ev) = obj.get("event").and_then(|v| v.as_object()) else {
      return false;
    };
    let ev_type = ev.get("type").and_then(|v| v.as_str()).unwrap_or("");
    if ev_type == "eventsNotifyEventsAfter" {
      let mut any_changed = false;
      if let Some(arr) = ev
        .get("events")
        .or_else(|| ev.get("items"))
        .and_then(|v| v.as_array())
      {
        for item in arr {
          let inner_obj = item
            .get("event")
            .and_then(|v| v.as_object())
            .or_else(|| item.as_object());
          if let Some(inner) = inner_obj {
            let inner_top_id = item.get("id").and_then(|v| v.as_str());
            if self.push_single_event(inner, inner_top_id) {
              any_changed = true;
            }
          }
        }
      }
      return any_changed;
    }
    self.push_single_event(ev, top_id)
  }

  pub fn combined_text(&self) -> String {
    let parts: Vec<&str> = self
      .active_order
      .iter()
      .filter_map(|id| self.streams.get(id))
      .map(|s| s.trim())
      .filter(|s| !s.is_empty())
      .collect();
    parts.join("\n\n")
  }
}

pub(crate) fn parse_socketio_event_payload(text: &str) -> Option<(&str, Value)> {
  let rest = text.strip_prefix("42")?;
  let json_start = rest.find('[')?;
  let arr = serde_json::from_str::<Vec<Value>>(&rest[json_start..]).ok()?;
  if arr.len() >= 2 {
    let ev_name = arr[0].as_str()?;
    let ev_box = match ev_name {
      "message" => ("message", arr[1].clone()),
      _ => return None,
    };
    return Some(ev_box);
  }
  None
}

type CueWsStream = tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;

pub async fn convert_attachments_to_media(
  client: &reqwest::Client,
  cookie_header: &str,
  text: &str,
  attachments: Vec<(String, Option<String>, Option<String>)>,
) -> Vec<GroupMediaAttachment> {
  let mut media: Vec<GroupMediaAttachment> = Vec::new();
  for (url, mime, name) in attachments {
    let lower_mime = mime.as_deref().unwrap_or("").to_ascii_lowercase();
    let lower_url = url.to_ascii_lowercase();
    let kind = if lower_mime.starts_with("video/")
      || lower_url.ends_with(".mp4")
      || lower_url.ends_with(".webm")
      || lower_url.ends_with(".mov")
    {
      "video"
    } else if lower_mime.starts_with("audio/")
      || lower_url.ends_with(".mp3")
      || lower_url.ends_with(".wav")
      || lower_url.ends_with(".m4a")
    {
      "audio"
    } else {
      "image"
    };
    let final_url = if kind == "image" {
      fetch_media_as_data_url(
        client,
        "cue",
        cookie_header,
        &url,
        mime.as_deref().unwrap_or("image/png"),
        4 * 1024 * 1024,
      )
      .await
      .unwrap_or_else(|| url.clone())
    } else {
      url.clone()
    };
    media.push(GroupMediaAttachment {
      kind: kind.to_string(),
      url: final_url,
      mime_type: mime,
      name,
    });
  }
  for item in extract_markdown_media(text) {
    if !media.iter().any(|m| m.url == item.url) {
      media.push(item);
    }
  }
  media
}

async fn open_cue_socketio_ws(
  proxy_url: Option<&url::Url>,
  cookie_header: &str,
  token: Option<&str>,
  timezone: Option<&str>,
  session_uid: &str,
  last_remote_event_id: Option<&str>,
) -> ProtocolOutcome<CueWsStream> {
  let mut ws_url = url::Url::parse(CUE_WS_URL).unwrap();
  {
    let tz = timezone
      .map(str::trim)
      .filter(|s| !s.is_empty())
      .unwrap_or("Asia/Shanghai");
    let mut q = ws_url.query_pairs_mut();
    q.append_pair("EIO", "4");
    q.append_pair("transport", "websocket");
    q.append_pair("locale", "zh-CN");
    q.append_pair("tz", tz);
    q.append_pair("clientType", "web");
    q.append_pair("x-product-name", "manus-agents");
    q.append_pair("branch", "");
    q.append_pair("maxSessionSubscriptions", "16");
    q.append_pair("sessionViewUpdates", "1");
  }

  let mut req = match ws_url.as_str().into_client_request() {
    Ok(r) => r,
    Err(e) => return ProtocolOutcome::FallbackWebView(format!("Cue WS 请求构造失败: {e}")),
  };
  {
    let headers = req.headers_mut();
    if let Ok(v) = HeaderValue::from_str(cookie_header) {
      headers.insert("Cookie", v);
    }
    headers.insert("Origin", HeaderValue::from_static(CUE_WEB_ORIGIN));
    headers.insert("User-Agent", HeaderValue::from_static(CUE_UA));
  }

  let tcp_stream = match crate::proxy_bridge::connect_proxied_tcp(proxy_url, "api.manus.im", 443).await
  {
    Ok(s) => s,
    Err(e) => return ProtocolOutcome::FallbackWebView(format!("Cue WS 代理连接失败: {e}")),
  };

  let (mut ws, _) = match tokio::time::timeout(
    Duration::from_secs(15),
    tokio_tungstenite::client_async_tls(req, tcp_stream),
  )
  .await
  {
    Ok(Ok(pair)) => pair,
    Ok(Err(e)) => return ProtocolOutcome::FallbackWebView(format!("Cue WS 握手失败: {e}")),
    Err(_) => return ProtocolOutcome::FallbackWebView("Cue WS 握手超时".to_string()),
  };

  let open_deadline = Instant::now() + Duration::from_secs(10);
  loop {
    let rem = open_deadline.saturating_duration_since(Instant::now());
    if rem.is_zero() {
      return ProtocolOutcome::FallbackWebView("Cue Engine.IO open 超时".to_string());
    }
    match tokio::time::timeout(rem, ws.next()).await {
      Ok(Some(Ok(Message::Text(t)))) => {
        if t.starts_with('0') {
          break;
        }
        if t == "2" {
          let _ = ws.send(Message::Text("3".into())).await;
        }
      }
      Ok(Some(Ok(Message::Ping(p)))) => {
        let _ = ws.send(Message::Pong(p)).await;
      }
      Ok(Some(Ok(_))) => continue,
      _ => return ProtocolOutcome::FallbackWebView("Cue Engine.IO open 读取失败".to_string()),
    }
  }

  let connect_pkt = if let Some(tok) = token {
    format!("40{}", serde_json::json!({ "token": tok }))
  } else {
    "40".to_string()
  };
  if ws.send(Message::Text(connect_pkt.into())).await.is_err() {
    return ProtocolOutcome::FallbackWebView("Cue Socket.IO CONNECT 发送失败".to_string());
  }

  let ack_deadline = Instant::now() + Duration::from_secs(10);
  loop {
    let rem = ack_deadline.saturating_duration_since(Instant::now());
    if rem.is_zero() {
      return ProtocolOutcome::FallbackWebView("Cue Socket.IO CONNECT 确认超时".to_string());
    }
    match tokio::time::timeout(rem, ws.next()).await {
      Ok(Some(Ok(Message::Text(t)))) => {
        if t == "2" {
          let _ = ws.send(Message::Text("3".into())).await;
          continue;
        }
        if t.starts_with("40") {
          break;
        }
        if t.starts_with("44") {
          return ProtocolOutcome::NeedsAuth(format!("Cue Socket.IO 鉴权失败: {t}"));
        }
      }
      Ok(Some(Ok(Message::Ping(p)))) => {
        let _ = ws.send(Message::Pong(p)).await;
      }
      Ok(Some(Ok(_))) => continue,
      _ => return ProtocolOutcome::FallbackWebView("Cue Socket.IO CONNECT Ack 失败".to_string()),
    }
  }

  let last_msg_id = last_remote_event_id
    .map(str::trim)
    .filter(|s| !s.is_empty())
    .unwrap_or("new_session");
  let join_pkt = serde_json::json!([
    "message",
    {
      "id": gen_cue_id22(),
      "type": "join_session",
      "sessionId": session_uid,
      "lastMessageId": last_msg_id,
      "version": 2,
      "timestamp": now_ms()
    }
  ]);
  if ws
    .send(Message::Text(format!("42{join_pkt}").into()))
    .await
    .is_err()
  {
    return ProtocolOutcome::FallbackWebView("Cue join_session 发送失败".to_string());
  }

  ProtocolOutcome::Ok(ws)
}

pub async fn send_and_stream_reply(
  proxy_url: Option<&url::Url>,
  cookie_header: &str,
  timezone: Option<&str>,
  prompt: &str,
  bound_thread_url: Option<&str>,
  progress_tx: Option<tokio::sync::mpsc::UnboundedSender<String>>,
) -> ProtocolOutcome<ProtocolReply> {
  match send_and_stream_reply_with_meta(
    proxy_url,
    cookie_header,
    timezone,
    prompt,
    bound_thread_url,
    None,
    progress_tx,
  )
  .await
  {
    ProtocolOutcome::Ok(res) => ProtocolOutcome::Ok(res.reply),
    ProtocolOutcome::NeedsAuth(m) => ProtocolOutcome::NeedsAuth(m),
    ProtocolOutcome::FallbackWebView(m) => ProtocolOutcome::FallbackWebView(m),
    ProtocolOutcome::NeedsApproval {
      partial_text,
      thread_url,
      approval,
    } => ProtocolOutcome::NeedsApproval {
      partial_text,
      thread_url,
      approval,
    },
  }
}

pub async fn send_and_stream_reply_with_meta(
  proxy_url: Option<&url::Url>,
  cookie_header: &str,
  timezone: Option<&str>,
  prompt: &str,
  bound_thread_url: Option<&str>,
  last_remote_event_id: Option<&str>,
  progress_tx: Option<tokio::sync::mpsc::UnboundedSender<String>>,
) -> ProtocolOutcome<CueSendResult> {
  if cookie_header.trim().is_empty() {
    return ProtocolOutcome::NeedsAuth("缺少 Cue 登录 Cookie".to_string());
  }
  let token = extract_cue_token(cookie_header);
  let client = match build_protocol_http_client(proxy_url, 25) {
    Ok(c) => c,
    Err(e) => return ProtocolOutcome::FallbackWebView(e),
  };

  let (session_uid, thread_url) =
    match resolve_session_uid(&client, cookie_header, token.as_deref(), bound_thread_url).await {
      ProtocolOutcome::Ok(pair) => pair,
      ProtocolOutcome::NeedsAuth(m) => return ProtocolOutcome::NeedsAuth(m),
      ProtocolOutcome::FallbackWebView(m) => return ProtocolOutcome::FallbackWebView(m),
      ProtocolOutcome::NeedsApproval { .. } => unreachable!(),
    };
  // 发送前先快照会话里已有的消息 ID：用来区分「本轮新回复」与「上一轮旧回复」，
  // 也是 WebSocket 帧丢失时 HTTP 兼底的基准。快照失败不阻断发送。
  // v0.6.5：快照里同时取服务端自己给的最新时间戳，作为本轮新回复的下界——
  // 手机时钟比服务端快几十秒时，不再把真回复当成旧消息丢干净。
  let mut known_ids: HashSet<String> = HashSet::new();
  let mut snapshot_ok = false;
  let mut pre_send_max_ts: u64 = 0;
  match get_session_view(&client, cookie_header, token.as_deref(), &session_uid).await {
    Ok((msgs, _)) => {
      pre_send_max_ts = msgs.iter().map(|m| m.created_at_ms).max().unwrap_or(0);
      known_ids.extend(msgs.into_iter().map(|m| m.id));
      snapshot_ok = true;
    }
    Err(SessionViewError::NeedsAuth(m)) => return ProtocolOutcome::NeedsAuth(m),
    Err(SessionViewError::Other(e)) => {
      crate::diag_trace!("[cue-ws] pre-send snapshot failed: {e}");
    }
  }
  let trace = std::env::var("MAAM_CUE_TRACE").as_deref() == Ok("1");
  if trace {
    crate::diag_trace!(
      "[cue-trace] session_uid={} thread_url={} token_len={}",
      session_uid,
      thread_url,
      token.as_deref().map_or(0, |s| s.len())
    );
  }

  let mut ws = match open_cue_socketio_ws(
    proxy_url,
    cookie_header,
    token.as_deref(),
    timezone,
    &session_uid,
    last_remote_event_id,
  )
  .await
  {
    ProtocolOutcome::Ok(s) => s,
    ProtocolOutcome::NeedsAuth(m) => return ProtocolOutcome::NeedsAuth(m),
    ProtocolOutcome::FallbackWebView(m) => return ProtocolOutcome::FallbackWebView(m),
    ProtocolOutcome::NeedsApproval { .. } => unreachable!(),
  };

  let msg_id = gen_cue_id22();
  let sent_at_ms = now_ms();
  let user_msg_pkt = serde_json::json!([
    "message",
    {
      "id": msg_id,
      "type": "user_message",
      "sessionId": session_uid,
      "timestamp": sent_at_ms,
      "agentVersion": "agent",
      "messageType": "text",
      "content": prompt
    }
  ]);
  if ws
    .send(Message::Text(format!("42{user_msg_pkt}").into()))
    .await
    .is_err()
  {
    return ProtocolOutcome::FallbackWebView("Cue user_message 发送失败".to_string());
  }

  let mut acc = CueStreamAccumulator {
    expected_user_msg_id: Some(msg_id.clone()),
    send_started_ms: sent_at_ms,
    snapshot_ok,
    pre_send_max_ts,
    ..CueStreamAccumulator::default()
  };
  acc.known_ids = known_ids.clone();
  let reply_floor_ms = acc.fresh_floor_ms();
  if trace {
    crate::diag_trace!(
      "[cue-trace] reply floor={} snapshot_ok={} pre_send_max_ts={} sent_at_ms={}",
      reply_floor_ms, snapshot_ok, pre_send_max_ts, sent_at_ms
    );
  }
  // 手机上的 WebSocket 帧会丢，服务端也可能不按预期回声；每 4 秒用 HTTP 对账一次。
  // v0.6.3 的真机问题：Socket.IO 几乎不停地在推帧（"2" 心跳、别的会话的帧），
  // 旧写法只在「等帧超时」时才去对账，于是对账被心跳永久饿死，卡片一直停在「思考中」。
  // 现在对账是一条独立的 tokio::select! 分支，与心跳/帧完全解耦。
  let params = CueDriveParams {
    trace,
    ..CueDriveParams::default()
  };
  let mut poller = HttpCueReplyPoller {
    client: &client,
    known_ids: &known_ids,
    floor_ms: reply_floor_ms,
    session_uid: &session_uid,
    cookie_header,
    token: token.as_deref(),
  };
  let driven = drive_cue_reply_loop(
    &mut ws,
    &mut acc,
    &session_uid,
    progress_tx.as_ref(),
    &params,
    &mut poller,
  )
  .await;
  let mut polled_reply: Option<CueRemoteMessage> = driven.polled_reply;
  if params.trace {
    crate::diag_trace!(
      "[cue-ws] drive loop done: polls={} idle_timeout={} total_timeout={} polled={} ws_text_len={}",
      driven.poll_count,
      driven.idle_timed_out,
      driven.total_timed_out,
      polled_reply.is_some(),
      acc.combined_text().chars().count()
    );
  }

  let _ = ws.close(None).await;

  // WebSocket 无产出时的最后一道兼底：再拉一次会话，确认是否已有本轮回复。
  if polled_reply.is_none() && acc.combined_text().trim().is_empty() {
    polled_reply = poll_new_reply(
      &client,
      &known_ids,
      reply_floor_ms,
      &session_uid,
      cookie_header,
      token.as_deref(),
    )
    .await;
  }
  if let Some(found) = polled_reply {
    let media = if found.attachments.is_empty() {
      Vec::new()
    } else {
      convert_attachments_to_media(&client, cookie_header, &found.content, found.attachments).await
    };
    let assistant_remote_id = Some(found.id);
    return ProtocolOutcome::Ok(CueSendResult {
      reply: ProtocolReply {
        text: found.content,
        media,
        thread_url: Some(thread_url),
      },
      last_event_id: None,
      user_remote_id: acc.expected_user_msg_id.clone(),
      assistant_remote_id,
    });
  }

  let text = acc.combined_text();
  if text.is_empty() && acc.attachments.is_empty() {
    if let Some(err) = acc.error_msg {
      return ProtocolOutcome::FallbackWebView(err);
    }
    crate::diag_trace!(
      "[cue-ws] empty reply for session={} user_acked={} seen_running={} settled={} adhoc_ack={}",
      session_uid, acc.user_msg_acked, acc.seen_running, acc.settled, acc.adhoc_ack
    );
    return ProtocolOutcome::FallbackWebView(
      "Cue 尚未返回可见回复（可能仍在后台生成）；稍后可用「同步回复」或重新发送".to_string(),
    );
  }

  let last_event_id = acc.last_event_id.clone();
  let assistant_remote_id = acc.assistant_msg_ids.last().cloned();
  let media = convert_attachments_to_media(&client, cookie_header, &text, acc.attachments).await;

  ProtocolOutcome::Ok(CueSendResult {
    reply: ProtocolReply {
      text,
      media,
      thread_url: Some(thread_url),
    },
    last_event_id,
    user_remote_id: acc.expected_user_msg_id,
    assistant_remote_id,
  })
}

/// HTTP 对账的抽象：真机用 `HttpCueReplyPoller`（getSessionView），单测用计数桩，
/// 这样「对账会不会被心跳饿死」就能在没有网络的情况下被证明。
type CuePollFuture<'a> =
  Pin<Box<dyn Future<Output = Option<CueRemoteMessage>> + Send + 'a>>;

trait CueReplyPoller {
  fn poll_reply(&mut self) -> CuePollFuture<'_>;
}

struct HttpCueReplyPoller<'a> {
  client: &'a reqwest::Client,
  known_ids: &'a HashSet<String>,
  /// 本轮新回复的时间下界（快照成功时是服务端时钟，否则是放宽后的手机时钟）。
  floor_ms: u64,
  session_uid: &'a str,
  cookie_header: &'a str,
  token: Option<&'a str>,
}

impl CueReplyPoller for HttpCueReplyPoller<'_> {
  fn poll_reply(&mut self) -> CuePollFuture<'_> {
    let client = self.client;
    let known_ids = self.known_ids;
    let floor_ms = self.floor_ms;
    let session_uid = self.session_uid;
    let cookie_header = self.cookie_header;
    let token = self.token;
    Box::pin(async move {
      poll_new_reply(client, known_ids, floor_ms, session_uid, cookie_header, token).await
    })
  }
}

#[derive(Debug, Clone)]
pub(crate) struct CueDriveParams {
  /// HTTP 对账的固定间隔。
  pub poll_interval: Duration,
  /// 多久没有任何「真内容变化」就认输（心跳、空对账都不算活动）。
  pub idle_timeout: Duration,
  /// 整个轮次的硬上限。
  pub total_timeout: Duration,
  /// 服务端说「停」之后再多等一会儿，收齐最后几个增量。
  pub settle_grace_with_text: Duration,
  pub settle_grace_empty: Duration,
  pub trace: bool,
}

impl Default for CueDriveParams {
  fn default() -> Self {
    Self {
      poll_interval: Duration::from_secs(4),
      idle_timeout: Duration::from_secs(90),
      total_timeout: Duration::from_secs(600),
      settle_grace_with_text: Duration::from_millis(600),
      settle_grace_empty: Duration::from_millis(800),
      trace: false,
    }
  }
}

#[derive(Debug, Default)]
pub(crate) struct CueDriveOutcome {
  pub polled_reply: Option<CueRemoteMessage>,
  pub idle_timed_out: bool,
  pub total_timed_out: bool,
  pub poll_count: usize,
}

/// 这条帧是否真的来自本轮会话（心跳、别的会话的帧一律不算）。
fn is_session_liveness_frame(payload: &Value, session_uid: &str) -> bool {
  if let Some(sid) = payload.get("sessionId").and_then(|v| v.as_str()) {
    if !sid.is_empty() && sid != session_uid {
      return false;
    }
  }
  if payload.get("type").and_then(|v| v.as_str()) == Some("agent_error") {
    return true;
  }
  matches!(
    payload
      .get("event")
      .and_then(|e| e.get("type"))
      .and_then(|v| v.as_str()),
    Some("chat") | Some("chatDelta") | Some("statusUpdate")
  )
}

/// 一边读 WebSocket，一边按固定间隔做 HTTP 对账。
///
/// 关键点：对账（`poll_reply`）跑在 `tokio::select!` 的独立分支上，
/// 不再依赖「等帧超时」这个前提；`biased` 让计时器优先于持续涌入的心跳帧。
/// 同理，`idle_deadline` 只在 `push_frame` 真的改写了内容或对账看到新内容时才后移，
/// 所以即使 Socket.IO 每 50ms 来一帧 `"2"`，两件兼底都照常生效。
async fn drive_cue_reply_loop<S, P>(
  ws: &mut S,
  acc: &mut CueStreamAccumulator,
  session_uid: &str,
  progress_tx: Option<&tokio::sync::mpsc::UnboundedSender<String>>,
  params: &CueDriveParams,
  poller: &mut P,
) -> CueDriveOutcome
where
  S: futures_util::Stream<Item = Result<Message, tokio_tungstenite::tungstenite::Error>>
    + Sink<Message, Error = tokio_tungstenite::tungstenite::Error>
    + Unpin
    + Send,
  P: CueReplyPoller + Send + ?Sized,
{
  let started = Instant::now();
  let total_deadline = started + params.total_timeout;
  let mut idle_deadline = started + params.idle_timeout;
  let mut settle_grace_deadline: Option<Instant> = None;
  let mut last_emitted = String::new();
  // 连续两次对账看到同一条、同样长度的回复才算稳定，避免把仍在生成中的半截内容当成终稿。
  let mut last_poll_seen: Option<(String, usize)> = None;
  let mut out = CueDriveOutcome::default();

  let mut poll_tick = tokio::time::interval(params.poll_interval);
  poll_tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
  // interval 的第一次 tick 立即就绪；先吃掉它，第一次对账才会落在 poll_interval 之后。
  let _ = poll_tick.tick().await;

  loop {
    let now = Instant::now();
    if now >= total_deadline {
      out.total_timed_out = true;
      break;
    }
    if settle_grace_deadline.is_some_and(|grace| now >= grace) {
      break;
    }
    let idle_wait = idle_deadline.saturating_duration_since(now);
    let total_wait = total_deadline.saturating_duration_since(now);
    let grace_cd = settle_grace_deadline;
    let grace_wait = async move {
      match grace_cd {
        Some(grace) => {
          tokio::time::sleep(grace.saturating_duration_since(Instant::now())).await
        }
        None => std::future::pending::<()>().await,
      }
    };

    tokio::select! {
      biased;
      _ = tokio::time::sleep(idle_wait) => {
        out.idle_timed_out = true;
        break;
      }
      _ = tokio::time::sleep(total_wait) => {
        out.total_timed_out = true;
        break;
      }
      _ = grace_wait => {
        break;
      }
      _ = poll_tick.tick() => {
        out.poll_count += 1;
        let polled = tokio::time::timeout(
          params.poll_interval + Duration::from_secs(6),
          poller.poll_reply(),
        )
        .await
        .unwrap_or(None);
        if let Some(found) = polled {
          let len = found.content.trim().chars().count();
          let key = (found.id.clone(), len);
          let stable = last_poll_seen.as_ref() == Some(&key);
          last_poll_seen = Some(key);
          // 对账真的看到了本轮回复，才算「有活动」。
          idle_deadline = Instant::now() + params.idle_timeout;
          if acc.combined_text().trim().is_empty() {
            if let Some(tx) = progress_tx {
              let _ = tx.send(found.content.clone());
            }
            last_emitted = found.content.clone();
          }
          if stable {
            crate::diag_trace!(
              "[cue-ws] http reconcile picked reply id={} len={} polls={}",
              found.id, len, out.poll_count
            );
            out.polled_reply = Some(found);
            break;
          }
        } else if params.trace {
          crate::diag_trace!("[cue-ws] http reconcile: no new reply yet (polls={})", out.poll_count);
        }
      }
      frame = ws.next() => {
        match frame {
          Some(Ok(Message::Text(t))) => {
            if params.trace {
              crate::diag_trace!("[cue-trace] ws-in: {}", &t[..t.len().min(500)]);
            }
            if t == "2" {
              // Engine.IO 心跳：必须回 "3"，但绝不能当成活动，否则 90 秒兼底永远不触发。
              let _ = ws.send(Message::Text("3".into())).await;
            } else if let Some(("message", payload)) = parse_socketio_event_payload(&t) {
              let changed = acc.push_frame(&payload, session_uid);
              // 心跳/控制帧永远不会走到这里；只有「属于本轮会话的事件」才能续命，
              // 而内容真的变了（changed）或 HTTP 对账看到新内容时才算活动。
              if is_session_liveness_frame(&payload, session_uid) {
                idle_deadline = Instant::now() + params.idle_timeout;
              }
              if changed {
                let cur = acc.combined_text();
                if !cur.is_empty() && cur != last_emitted {
                  last_emitted = cur.clone();
                  if let Some(tx) = progress_tx {
                    let _ = tx.send(cur);
                  }
                }
              }
              if acc.settled {
                if settle_grace_deadline.is_none() {
                  let empty = acc.combined_text().is_empty() && acc.attachments.is_empty();
                  let grace = if empty {
                    params.settle_grace_empty
                  } else {
                    params.settle_grace_with_text
                  };
                  settle_grace_deadline = Some(Instant::now() + grace);
                }
              } else {
                settle_grace_deadline = None;
              }
            }
            // 其余 Socket.IO 控制帧（"40"、"41"、ack、别的事件）既不是心跳也不是回复，忽略。
          }
          Some(Ok(Message::Ping(p))) => {
            let _ = ws.send(Message::Pong(p)).await;
          }
          Some(Ok(Message::Pong(_))) => {}
          Some(Ok(Message::Close(_))) | None => break,
          Some(Ok(_)) => {}
          Some(Err(e)) => {
            if params.trace {
              crate::diag_trace!("[cue-ws] ws read error: {e}");
            }
            break;
          }
        }
      }
    }
  }

  out
}

fn scan_session_view_node(
  node: &Value,
  msgs: &mut BTreeMap<String, CueRemoteMessage>,
  latest_event_id: &mut Option<String>,
  latest_ts: &mut u64,
  pending_parent: bool,
) {
  match node {
    Value::Array(arr) => {
      for item in arr {
        scan_session_view_node(item, msgs, latest_event_id, latest_ts, pending_parent);
      }
    }
    Value::Object(map) => {
      let msg_status = map
        .get("messageStatus")
        .and_then(|v| v.as_str())
        .unwrap_or("");
      let is_pending = pending_parent || msg_status == "pending";
      let ev_type = map.get("type").and_then(|v| v.as_str()).unwrap_or("");
      let ev_ts = map
        .get("timestamp")
        .and_then(|v| v.as_u64())
        .map(normalize_ts_ms)
        .unwrap_or(0);
      if let Some(id) = map
        .get("id")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
      {
        if ev_type != "chatDelta" && ev_ts >= *latest_ts && ev_type != "" {
          *latest_ts = ev_ts;
          *latest_event_id = Some(id.to_string());
        }
      }
      if ev_type == "chat" && !is_pending {
        let sender = map.get("sender").and_then(|v| v.as_str()).unwrap_or("");
        let role = if sender == "user" {
          Some("user")
        } else if sender == "assistant" {
          Some("assistant")
        } else {
          None
        };
        let hidden = map.get("noRender").and_then(|v| v.as_bool()).unwrap_or(false)
          || map.get("userCanceled").and_then(|v| v.as_bool()).unwrap_or(false);
        if let (Some(role_str), Some(id)) = (
          role,
          map
            .get("id")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty()),
        ) {
          if !hidden {
            let content = extract_event_content(map);
            let attachments = extract_event_attachments(map);
            if !content.trim().is_empty() || !attachments.is_empty() {
              let replace = match msgs.get(id) {
                None => true,
                Some(prev) => {
                  content.len() > prev.content.len()
                    || attachments.len() > prev.attachments.len()
                    || ev_ts > prev.created_at_ms
                }
              };
              if replace {
                msgs.insert(
                  id.to_string(),
                  CueRemoteMessage {
                    id: id.to_string(),
                    role: role_str.to_string(),
                    content,
                    created_at_ms: ev_ts,
                    attachments,
                  },
                );
              }
            }
          }
        }
      }
      for (k, v) in map {
        if k == "turns" || k == "events" || k == "event" || k == "blocks" || k == "items" || k == "page" || k == "result" || k == "results" {
          scan_session_view_node(v, msgs, latest_event_id, latest_ts, is_pending);
        }
      }
    }
    _ => {}
  }
}

pub fn parse_session_view_messages(root: &Value) -> (Vec<CueRemoteMessage>, Option<String>) {
  let mut by_id: BTreeMap<String, CueRemoteMessage> = BTreeMap::new();
  let mut latest_event_id: Option<String> = None;
  let mut latest_ts: u64 = 0;
  scan_session_view_node(root, &mut by_id, &mut latest_event_id, &mut latest_ts, false);
  let mut list: Vec<CueRemoteMessage> = by_id.into_values().collect();
  list.sort_by(|a, b| {
    a.created_at_ms
      .cmp(&b.created_at_ms)
      .then_with(|| a.id.cmp(&b.id))
  });
  (list, latest_event_id)
}

pub async fn fetch_session_messages(
  proxy_url: Option<&url::Url>,
  cookie_header: &str,
  bound_thread_url: Option<&str>,
) -> ProtocolOutcome<(String, String, Vec<CueRemoteMessage>, Option<String>)> {
  if cookie_header.trim().is_empty() {
    return ProtocolOutcome::NeedsAuth("缺少 Cue 登录 Cookie".to_string());
  }
  let token = extract_cue_token(cookie_header);
  let client = match build_protocol_http_client(proxy_url, 20) {
    Ok(c) => c,
    Err(e) => return ProtocolOutcome::FallbackWebView(e),
  };

  let (session_uid, thread_url) =
    match resolve_session_uid(&client, cookie_header, token.as_deref(), bound_thread_url).await {
      ProtocolOutcome::Ok(pair) => pair,
      ProtocolOutcome::NeedsAuth(m) => return ProtocolOutcome::NeedsAuth(m),
      ProtocolOutcome::FallbackWebView(m) => return ProtocolOutcome::FallbackWebView(m),
      ProtocolOutcome::NeedsApproval { .. } => unreachable!(),
    };

  match get_session_view(&client, cookie_header, token.as_deref(), &session_uid).await {
    Ok((msgs, latest_event_id)) => {
      ProtocolOutcome::Ok((session_uid, thread_url, msgs, latest_event_id))
    }
    Err(SessionViewError::NeedsAuth(m)) => ProtocolOutcome::NeedsAuth(m),
    Err(SessionViewError::Other(m)) => ProtocolOutcome::FallbackWebView(m),
  }
}

pub(crate) enum SessionViewError {
  NeedsAuth(String),
  Other(String),
}

/// 拉取某个会话的消息列表（HTTP getSessionView，不依赖 WebSocket）。
///
/// iOS / Android 上的 WebSocket 帧会丢或延迟，群聊里 Cue 的回复不能只靠 WS，
/// 这条 HTTP 路径是「回复已经生成但没有回显到界面」时的兼底。
async fn get_session_view(
  client: &reqwest::Client,
  cookie_header: &str,
  token: Option<&str>,
  session_uid: &str,
) -> Result<(Vec<CueRemoteMessage>, Option<String>), SessionViewError> {
  let mut last_err = None;
  for suffix in ["&layout=events", ""] {
    let url = format!(
      "{CUE_API_ORIGIN}/api/chat/getSessionView?sessionId={session_uid}&type=private{suffix}"
    );
    let started = std::time::Instant::now();
    let resp = match client
      .get(&url)
      .headers(cue_rpc_headers(cookie_header, token))
      .send()
      .await
    {
      Ok(r) => r,
      Err(e) => {
        crate::diag::warn(
          "proto.cue.http",
          &[
            ("req", "GET"),
            ("path", "getSessionView"),
            ("status", "0"),
            ("dur_ms", started.elapsed().as_millis().to_string().as_str()),
          ],
        );
        last_err = Some(format!("Cue 会话拉取失败: {e}"));
        continue;
      }
    };
    let status = resp.status();
    crate::diag::debug(
      "proto.cue.http",
      &[
        ("req", "GET"),
        ("path", "getSessionView"),
        ("status", status.as_u16().to_string().as_str()),
        ("dur_ms", started.elapsed().as_millis().to_string().as_str()),
      ],
    );
    if status.as_u16() == 401 || status.as_u16() == 403 {
      return Err(SessionViewError::NeedsAuth(format!(
        "Cue 登录已失效 (HTTP {})",
        status.as_u16()
      )));
    }
    let text = resp.text().await.unwrap_or_default();
    if !status.is_success() {
      last_err = Some(format!("Cue getSessionView HTTP {}", status.as_u16()));
      continue;
    }
    let Ok(parsed) = serde_json::from_str::<Value>(&text) else {
      last_err = Some("Cue getSessionView JSON 无效".to_string());
      continue;
    };
    let (msgs, latest_event_id) = parse_session_view_messages(&parsed);
    if !msgs.is_empty() || suffix.is_empty() {
      return Ok((msgs, latest_event_id));
    }
  }

  Err(SessionViewError::Other(
    last_err.unwrap_or_else(|| "Cue getSessionView 请求失败".to_string()),
  ))
}

/// 从会话快照里挑出「本次发送后新出现的」最新一条 assistant 消息。
///
/// `known_ids` 是发送前会话中已存在的消息 ID；`since_ms` 是本次发送的时间。
/// 只要服务端把回复写进了会话（哪怕 WebSocket 没推过来），这里就能捞到。
/// v0.6.5：`since_ms` 是手机本地时钟，宽容 2 分钟偏差（手机快 30 秒也能认出新回复）。
/// 发送路径统一走 `pick_new_assistant_reply_after`（下界可能来自服务端快照），这条保留给单测与旧调用点。
#[allow(dead_code)]
pub fn pick_new_assistant_reply(
  known_ids: &HashSet<String>,
  since_ms: u64,
  msgs: &[CueRemoteMessage],
) -> Option<CueRemoteMessage> {
  pick_new_assistant_reply_after(known_ids, cue_reply_floor_ms(false, 0, since_ms), msgs)
}

/// 同上，但下界由调用方给：快照成功时传服务端时间戳（`cue_reply_floor_ms(true, ..)`）。
pub fn pick_new_assistant_reply_after(
  known_ids: &HashSet<String>,
  floor_ms: u64,
  msgs: &[CueRemoteMessage],
) -> Option<CueRemoteMessage> {
  msgs
    .iter()
    .filter(|m| m.role == "assistant")
    .filter(|m| !known_ids.contains(m.id.trim()))
    .filter(|m| m.created_at_ms == 0 || m.created_at_ms >= floor_ms)
    .filter(|m| !m.content.trim().is_empty() || !m.attachments.is_empty())
    .max_by(|a, b| {
      a.created_at_ms
        .cmp(&b.created_at_ms)
        .then_with(|| a.id.cmp(&b.id))
    })
    .cloned()
}

/// HTTP 对账：拉一次会话快照，看看有没有本轮的新回复。
async fn poll_new_reply(
  client: &reqwest::Client,
  known_ids: &HashSet<String>,
  floor_ms: u64,
  session_uid: &str,
  cookie_header: &str,
  token: Option<&str>,
) -> Option<CueRemoteMessage> {
  match get_session_view(client, cookie_header, token, session_uid).await {
    Ok((msgs, _)) => pick_new_assistant_reply_after(known_ids, floor_ms, &msgs),
    Err(_) => None,
  }
}

#[allow(dead_code)]
pub enum CueListenerOutcome {
  Stopped,
  NeedsAuth(String),
  Disconnected(String),
}

pub async fn run_cue_session_listener(
  proxy_url: Option<&url::Url>,
  cookie_header: &str,
  timezone: Option<&str>,
  bound_thread_url: Option<&str>,
  last_remote_event_id: Option<&str>,
  mut cancel_rx: tokio::sync::watch::Receiver<bool>,
  event_tx: tokio::sync::mpsc::UnboundedSender<(String, Option<String>, Vec<CueRemoteMessage>)>,
) -> CueListenerOutcome {
  if cookie_header.trim().is_empty() {
    return CueListenerOutcome::NeedsAuth("缺少 Cue 登录 Cookie".to_string());
  }
  let token = extract_cue_token(cookie_header);
  let client = match build_protocol_http_client(proxy_url, 20) {
    Ok(c) => c,
    Err(e) => return CueListenerOutcome::Disconnected(e),
  };

  let (session_uid, thread_url) =
    match resolve_session_uid(&client, cookie_header, token.as_deref(), bound_thread_url).await {
      ProtocolOutcome::Ok(pair) => pair,
      ProtocolOutcome::NeedsAuth(m) => return CueListenerOutcome::NeedsAuth(m),
      ProtocolOutcome::FallbackWebView(m) => return CueListenerOutcome::Disconnected(m),
      ProtocolOutcome::NeedsApproval { .. } => unreachable!(),
    };

  let mut ws = match open_cue_socketio_ws(
    proxy_url,
    cookie_header,
    token.as_deref(),
    timezone,
    &session_uid,
    last_remote_event_id,
  )
  .await
  {
    ProtocolOutcome::Ok(s) => s,
    ProtocolOutcome::NeedsAuth(m) => return CueListenerOutcome::NeedsAuth(m),
    ProtocolOutcome::FallbackWebView(m) => return CueListenerOutcome::Disconnected(m),
    ProtocolOutcome::NeedsApproval { .. } => unreachable!(),
  };

  let mut acc = CueStreamAccumulator::default();
  let mut emitted_sigs: std::collections::HashMap<String, (usize, usize)> =
    std::collections::HashMap::new();
  let mut delta_ts: std::collections::HashMap<String, u64> = std::collections::HashMap::new();
  let mut last_activity = Instant::now();

  loop {
    if *cancel_rx.borrow() {
      let _ = ws.close(None).await;
      return CueListenerOutcome::Stopped;
    }
    tokio::select! {
      _ = cancel_rx.changed() => {
        if *cancel_rx.borrow() {
          let _ = ws.close(None).await;
          return CueListenerOutcome::Stopped;
        }
      }
      frame = tokio::time::timeout(Duration::from_secs(35), ws.next()) => {
        match frame {
          Ok(Some(Ok(Message::Text(t)))) => {
            last_activity = Instant::now();
            if t == "2" {
              let _ = ws.send(Message::Text("3".into())).await;
              continue;
            }
            if let Some(("message", payload)) = parse_socketio_event_payload(&t) {
              let mut direct_msgs: BTreeMap<String, CueRemoteMessage> = BTreeMap::new();
              let mut latest_id = acc.last_event_id.clone();
              let mut latest_ts = 0u64;
              if let Some(sid) = payload.get("sessionId").and_then(|v| v.as_str()) {
                if !sid.is_empty() && sid != session_uid {
                  continue;
                }
              }
              if let Some(ev) = payload.get("event").and_then(|v| v.as_object()) {
                if ev.get("type").and_then(|v| v.as_str()) == Some("chatDelta") {
                  if let (Some(tid), Some(ts)) = (
                    ev.get("targetEventId").and_then(|v| v.as_str()),
                    ev.get("timestamp").and_then(|v| v.as_u64()),
                  ) {
                    delta_ts.entry(tid.to_string()).or_insert(ts);
                  }
                }
              }
              acc.push_frame(&payload, &session_uid);
              if let Some(id) = acc.last_event_id.as_ref() {
                latest_id = Some(id.clone());
              }
              scan_session_view_node(&payload, &mut direct_msgs, &mut latest_id, &mut latest_ts, false);

              let mut out_batch: Vec<CueRemoteMessage> = Vec::new();
              for (_, msg) in direct_msgs {
                if msg.role == "assistant" {
                  let sig = (msg.content.len(), msg.attachments.len());
                  if emitted_sigs.get(&msg.id) != Some(&sig) {
                    emitted_sigs.insert(msg.id.clone(), sig);
                    out_batch.push(msg);
                  }
                }
              }
              if acc.settled {
                for id in &acc.active_order {
                  if id == "_default" || emitted_sigs.contains_key(id) {
                    continue;
                  }
                  if let Some(txt) = acc.streams.get(id) {
                    let clean = txt.trim();
                    if !clean.is_empty() {
                      emitted_sigs.insert(id.clone(), (clean.len(), 0));
                      out_batch.push(CueRemoteMessage {
                        id: id.clone(),
                        role: "assistant".to_string(),
                        content: clean.to_string(),
                        created_at_ms: delta_ts.get(id).copied().unwrap_or_else(now_ms),
                        attachments: Vec::new(),
                      });
                    }
                  }
                }
                acc.streams.clear();
                acc.active_order.clear();
                acc.settled = false;
              }
              if !out_batch.is_empty() {
                if event_tx.send((thread_url.clone(), latest_id, out_batch)).is_err() {
                  let _ = ws.close(None).await;
                  return CueListenerOutcome::Stopped;
                }
              }
            }
          }
          Ok(Some(Ok(Message::Ping(p)))) => {
            last_activity = Instant::now();
            let _ = ws.send(Message::Pong(p)).await;
          }
          Ok(Some(Ok(Message::Pong(_)))) => {
            last_activity = Instant::now();
          }
          Ok(Some(Ok(Message::Close(_)))) | Ok(None) => {
            return CueListenerOutcome::Disconnected("Cue WS 已关闭".to_string());
          }
          Ok(Some(Ok(_))) => {}
          Ok(Some(Err(e))) => {
            return CueListenerOutcome::Disconnected(format!("Cue WS 读取出错: {e}"));
          }
          Err(_) => {
            if last_activity.elapsed() >= Duration::from_secs(90) {
              let _ = ws.close(None).await;
              return CueListenerOutcome::Disconnected("Cue WS 心跳超时".to_string());
            }
          }
        }
      }
    }
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn extracts_session_id_cookie_and_uid_from_url() {
    assert_eq!(
      extract_cue_token("foo=1; cue_session_id=tok_cue%3D1; bar=2").as_deref(),
      Some("tok_cue=1")
    );
    assert_eq!(
      extract_cue_token("foo=1; session_id=tok_abc123; bar=2").as_deref(),
      Some("tok_abc123")
    );
    assert_eq!(
      extract_cue_callback_token(
        "cue://oauth/desktop-callback?token=tok_xyz&nonce=n123",
        Some("n123")
      )
      .unwrap(),
      "tok_xyz"
    );
    assert!(
      extract_cue_callback_token("cue://oauth/desktop-callback?token=tok_xyz&nonce=wrong", Some("n123")).is_err()
    );
    assert_eq!(
      extract_cue_token_from_input("eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9.abc.def").as_deref(),
      Some("eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9.abc.def")
    );
    assert_eq!(
      extract_session_uid_from_url("https://cue.im/chat/sess_987").as_deref(),
      Some("sess_987")
    );
    assert_eq!(
      extract_session_uid_from_url("sess_987").as_deref(),
      Some("sess_987")
    );
  }

  #[test]
  fn parses_socketio_message_and_accumulates_deltas() {
    let delta_pkt = r#"42["message",{"type":"event","sessionId":"s1","event":{"type":"chatDelta","id":"d1","targetEventId":"m1","sender":"assistant","delta":{"content":"Hello"}}}]"#;
    let (_, val1) = parse_socketio_event_payload(delta_pkt).unwrap();
    let delta_pkt2 = r#"42["message",{"type":"event","sessionId":"s1","event":{"type":"chatDelta","id":"d2","targetEventId":"m1","sender":"assistant","delta":{"content":" Cue"}}}]"#;
    let (_, val2) = parse_socketio_event_payload(delta_pkt2).unwrap();
    let done_pkt = r#"42["message",{"type":"event","sessionId":"s1","event":{"type":"statusUpdate","agentStatus":"stopped"}}]"#;
    let (_, val3) = parse_socketio_event_payload(done_pkt).unwrap();

    let mut acc = CueStreamAccumulator::default();
    assert!(acc.push_frame(&val1, "s1"));
    assert!(!acc.push_frame(&val1, "s1"));
    assert!(acc.push_frame(&val2, "s1"));
    assert_eq!(acc.combined_text(), "Hello Cue");
    assert!(acc.push_frame(&val3, "s1"));
    assert!(acc.settled);
  }

  #[test]
  fn ignores_waiting_snapshot_and_stale_status_updates() {
    // 时间戳用真实 epoch 毫秒：v0.6.4 起 `normalize_ts_ms` 会把<1e11 的数值当秒放大，
    // 旧夹具里的 1500/2000 会被放大成 1.5e6/2e6，断言随之失真。
    let base = 1_765_000_000_000u64;
    let mut acc = CueStreamAccumulator {
      expected_user_msg_id: Some("u1".to_string()),
      ..CueStreamAccumulator::default()
    };
    let ack = serde_json::json!({
      "type": "event",
      "sessionId": "s1",
      "event": { "type": "chat", "id": "u1", "sender": "user", "timestamp": base, "content": "hi" }
    });
    assert!(!acc.push_frame(&ack, "s1"));
    assert!(acc.user_msg_acked);
    assert_eq!(acc.user_msg_ack_ts, Some(base));

    let stale_stop = serde_json::json!({
      "type": "event",
      "sessionId": "s1",
      "event": { "type": "statusUpdate", "id": "st0", "agentStatus": "stopped", "timestamp": base - 500 }
    });
    assert!(!acc.push_frame(&stale_stop, "s1"));
    assert!(!acc.settled);

    let snapshot_stop = serde_json::json!({
      "type": "event",
      "sessionId": "s1",
      "event": { "type": "statusUpdate", "id": "st1", "agentStatus": "stopped", "fromSnapshot": true, "timestamp": base + 100 }
    });
    assert!(!acc.push_frame(&snapshot_stop, "s1"));
    assert!(!acc.settled);

    let waiting = serde_json::json!({
      "type": "event",
      "sessionId": "s1",
      "event": { "type": "statusUpdate", "id": "st2", "agentStatus": "waiting", "timestamp": base + 200 }
    });
    assert!(!acc.push_frame(&waiting, "s1"));
    assert!(!acc.settled);

    let notify = serde_json::json!({
      "type": "event",
      "sessionId": "s1",
      "event": {
        "type": "eventsNotifyEventsAfter",
        "events": [
          { "type": "chat", "id": "a1", "sender": "assistant", "timestamp": base + 300, "content": "详细结果已送达" }
        ]
      }
    });
    assert!(acc.push_frame(&notify, "s1"));
    assert_eq!(acc.combined_text(), "详细结果已送达");

    let real_stop = serde_json::json!({
      "type": "event",
      "sessionId": "s1",
      "event": { "type": "statusUpdate", "id": "st3", "agentStatus": "stopped", "timestamp": base + 400 }
    });
    assert!(acc.push_frame(&real_stop, "s1"));
    assert!(acc.settled);
    assert_eq!(acc.last_event_id.as_deref(), Some("st3"));
  }

  #[test]
  fn parses_session_view_events_and_turns_deduped_sorted() {
    let payload = serde_json::json!({
      "status": "ready",
      "events": [
        { "id": "m2", "type": "chat", "sender": "assistant", "timestamp": 200, "content": "还没完全整理完。" },
        { "id": "m2", "type": "chat", "sender": "assistant", "timestamp": 200, "content": "还没完全整理完。" },
        { "id": "m_hid", "type": "chat", "sender": "assistant", "timestamp": 250, "noRender": true, "content": "internal" },
        { "id": "m1", "type": "chat", "sender": "user", "timestamp": 100, "content": "看完了吗" }
      ],
      "turns": [
        {
          "events": [
            { "id": "m3", "type": "chat", "sender": "assistant", "timestamp": 300, "content": "整理完毕的详细结果" }
          ]
        }
      ]
    });
    let (msgs, latest) = parse_session_view_messages(&payload);
    assert_eq!(msgs.len(), 3);
    assert_eq!(msgs[0].id, "m1");
    assert_eq!(msgs[1].id, "m2");
    assert_eq!(msgs[2].id, "m3");
    assert_eq!(latest.as_deref(), Some("m3"));
  }

  #[test]
  fn parses_list_agents_v2_profiles() {
    let payload = serde_json::json!({
      "agents": [
        {
          "uid": "ag-research",
          "sessionUid": "sess-research",
          "name": "调研助手",
          "description": "负责深挖资料",
          "isManus": false
        },
        {
          "uid": "ag-manus",
          "sessionUid": "sess-manus",
          "name": "Manus 主角",
          "isManus": true
        },
        {
          "uid": "ag-empty",
          "sessionUid": "   ",
          "name": "无效"
        }
      ]
    });
    let list = parse_cue_agents_list(&payload);
    assert_eq!(list.len(), 2);
    assert!(list[0].is_manus);
    assert_eq!(list[0].agent_uid, "ag-manus");
    assert_eq!(list[1].agent_uid, "ag-research");
    assert_eq!(list[1].description.as_deref(), Some("负责深挖资料"));
  }

  #[test]
  fn ignores_replayed_history_before_user_msg_ack() {
    // 真实 epoch 毫秒；历史帧放在 2 分钟宽限之外，才代表「更早的历史重放」。
    let base = 1_765_000_000_000u64;
    let mut acc = CueStreamAccumulator {
      expected_user_msg_id: Some("u_new".to_string()),
      send_started_ms: base,
      ..CueStreamAccumulator::default()
    };

    // Snapshot / history replay pushed right after join_session("new_session") before user_msg ack
    let replay = serde_json::json!({
      "type": "event",
      "sessionId": "s1",
      "event": {
        "type": "eventsNotifyEventsAfter",
        "events": [
          { "type": "chat", "id": "old_a1", "sender": "assistant", "timestamp": base - 190_000, "content": "历史回复 A" },
          { "type": "chat", "id": "old_a2", "sender": "assistant", "timestamp": base - 180_000, "content": "历史回复 B" },
          { "type": "statusUpdate", "id": "old_st", "agentStatus": "stopped", "timestamp": base - 179_000 }
        ]
      }
    });
    assert!(!acc.push_frame(&replay, "s1"));
    assert_eq!(acc.combined_text(), "");
    assert!(!acc.settled);
    assert!(acc.last_event_id.is_none());

    // Actual ack of newly sent user message
    let ack = serde_json::json!({
      "type": "event",
      "sessionId": "s1",
      "event": { "type": "chat", "id": "u_new", "sender": "user", "timestamp": base + 100, "content": "你好" }
    });
    assert!(!acc.push_frame(&ack, "s1"));
    assert!(acc.user_msg_acked);

    // Current turn reply after ack
    let delta = serde_json::json!({
      "type": "event",
      "sessionId": "s1",
      "event": {
        "type": "chatDelta",
        "id": "d_new",
        "targetEventId": "a_new",
        "sender": "assistant",
        "timestamp": base + 9_000,
        "delta": { "content": "新角色当前回复" }
      }
    });
    assert!(acc.push_frame(&delta, "s1"));
    assert_eq!(acc.combined_text(), "新角色当前回复");
  }

  fn remote_msg(id: &str, role: &str, ts: u64, content: &str) -> CueRemoteMessage {
    CueRemoteMessage {
      id: id.to_string(),
      role: role.to_string(),
      content: content.to_string(),
      created_at_ms: ts,
      attachments: Vec::new(),
    }
  }

  #[test]
  fn picks_only_new_assistant_reply_after_send() {
    let mut known: HashSet<String> = HashSet::new();
    known.insert("old_a".to_string());
    let msgs = vec![
      remote_msg("old_a", "assistant", 10_000, "上一轮的答案"),
      remote_msg("old_u", "user", 20_000, "上一轮提问"),
      remote_msg("new_u", "user", 50_000, "本轮提问"),
      remote_msg("new_a", "assistant", 61_000, "本轮答案"),
    ];
    let picked = pick_new_assistant_reply(&known, 50_000, &msgs).expect("should pick new reply");
    assert_eq!(picked.id, "new_a");
    assert_eq!(picked.content, "本轮答案");
  }

  #[test]
  fn pick_ignores_known_ids_empty_and_stale_rows() {
    let mut known: HashSet<String> = HashSet::new();
    known.insert("old_a".to_string());
    known.insert("blank_a".to_string());
    let msgs = vec![
      remote_msg("old_a", "assistant", 99_000, "旧回复但时间较新"),
      remote_msg("blank_a", "assistant", 99_500, "   "),
      remote_msg("stale_a", "assistant", 1_000, "很久以前的回复"),
      remote_msg("new_u", "user", 100_000, "本轮提问"),
    ];
    assert!(pick_new_assistant_reply(&known, 100_000, &msgs).is_none());
  }

  #[test]
  fn pick_prefers_latest_when_multiple_new_replies() {
    let known: HashSet<String> = HashSet::new();
    let msgs = vec![
      remote_msg("a1", "assistant", 51_000, "第一段"),
      remote_msg("a2", "assistant", 58_000, "第二段（更新）"),
    ];
    let picked = pick_new_assistant_reply(&known, 50_000, &msgs).unwrap();
    assert_eq!(picked.id, "a2");
  }

  #[test]
  fn new_message_id_bypasses_missing_echo() {
    // 服务端没有按预期回声（user_msg_acked 永远为 false）时，
    // 只要出现发送前不存在的消息，也要能收到它的内容。
    let mut acc = CueStreamAccumulator {
      expected_user_msg_id: Some("u_local".to_string()),
      send_started_ms: 50_000,
      ..CueStreamAccumulator::default()
    };
    acc.known_ids.insert("old_a".to_string());

    let stale = serde_json::json!({
      "type": "event",
      "sessionId": "s1",
      "event": { "type": "chat", "id": "old_a", "sender": "assistant", "timestamp": 40_000, "content": "旧回复" }
    });
    assert!(!acc.push_frame(&stale, "s1"));
    assert_eq!(acc.combined_text(), "");

    let fresh = serde_json::json!({
      "type": "event",
      "sessionId": "s1",
      "event": { "type": "chat", "id": "a_fresh", "sender": "assistant", "timestamp": 55_000, "content": "本轮回复" }
    });
    assert!(acc.push_frame(&fresh, "s1"));
    assert_eq!(acc.combined_text(), "本轮回复");
    assert!(acc.user_msg_acked);
    assert!(acc.adhoc_ack);
  }

  #[test]
  fn fresh_chat_delta_already_in_known_ids_stays_blocked() {
    let mut acc = CueStreamAccumulator {
      expected_user_msg_id: Some("u_local".to_string()),
      send_started_ms: 50_000,
      ..CueStreamAccumulator::default()
    };
    acc.known_ids.insert("a_old".to_string());
    let delta = serde_json::json!({
      "type": "event",
      "sessionId": "s1",
      "event": {
        "type": "chatDelta",
        "id": "d_old",
        "targetEventId": "a_old",
        "sender": "assistant",
        "timestamp": 55_000,
        "delta": { "content": "旧消息还在输出" }
      }
    });
    assert!(!acc.push_frame(&delta, "s1"));
    assert_eq!(acc.combined_text(), "");
    assert!(!acc.user_msg_acked);
  }

  // ---- v0.6.4：HTTP 对账不能被 Socket.IO 心跳饿死 ----
  use std::pin::Pin;
  use std::sync::atomic::{AtomicUsize, Ordering as AtomicOrdering};
  use std::sync::{Arc, Mutex};
  use std::task::{Context, Poll};
  use tokio_tungstenite::tungstenite::Error as WsError;

  /// 无网络的假 WebSocket：帧从 channel 来，发出去的帧记在 `sent` 里。
  struct MockCueSocket {
    rx: tokio::sync::mpsc::UnboundedReceiver<Result<Message, WsError>>,
    sent: Arc<Mutex<Vec<String>>>,
  }

  impl futures_util::Stream for MockCueSocket {
    type Item = Result<Message, WsError>;

    fn poll_next(
      mut self: Pin<&mut Self>,
      cx: &mut Context<'_>,
    ) -> Poll<Option<Self::Item>> {
      self.rx.poll_recv(cx)
    }
  }

  impl Sink<Message> for MockCueSocket {
    type Error = WsError;

    fn poll_ready(
      self: Pin<&mut Self>,
      _cx: &mut Context<'_>,
    ) -> Poll<Result<(), Self::Error>> {
      Poll::Ready(Ok(()))
    }

    fn start_send(mut self: Pin<&mut Self>, item: Message) -> Result<(), Self::Error> {
      if let Message::Text(t) = &item {
        self.sent.lock().unwrap().push(t.to_string());
      }
      Ok(())
    }

    fn poll_flush(
      self: Pin<&mut Self>,
      _cx: &mut Context<'_>,
    ) -> Poll<Result<(), Self::Error>> {
      Poll::Ready(Ok(()))
    }

    fn poll_close(
      self: Pin<&mut Self>,
      _cx: &mut Context<'_>,
    ) -> Poll<Result<(), Self::Error>> {
      Poll::Ready(Ok(()))
    }
  }

  /// 计数桩：第几次对账才开始返回指定的回复。
  struct CountingPoller {
    calls: Arc<AtomicUsize>,
    reply: Option<CueRemoteMessage>,
    ready_from_call: usize,
  }

  impl CueReplyPoller for CountingPoller {
    fn poll_reply(&mut self) -> CuePollFuture<'_> {
      let n = self.calls.fetch_add(1, AtomicOrdering::SeqCst) + 1;
      let out = if n >= self.ready_from_call {
        self.reply.clone()
      } else {
        None
      };
      Box::pin(async move { out })
    }
  }

  fn spawn_mock_frames(
    sent: Arc<Mutex<Vec<String>>>,
    every: Duration,
    frames: Vec<String>,
    rounds: usize,
  ) -> (MockCueSocket, tokio::task::JoinHandle<()>) {
    let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
    let handle = tokio::spawn(async move {
      let mut ticker = tokio::time::interval(every);
      ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
      for _ in 0..rounds {
        ticker.tick().await;
        for f in &frames {
          if tx.send(Ok(Message::Text(f.clone().into()))).is_err() {
            return;
          }
        }
      }
    });
    (MockCueSocket { rx, sent }, handle)
  }

  fn sample_reply() -> CueRemoteMessage {
    CueRemoteMessage {
      id: "a_new".to_string(),
      role: "assistant".to_string(),
      content: "又碰面啦，晚上好呀，Angela 😊".to_string(),
      created_at_ms: now_ms(),
      attachments: Vec::new(),
    }
  }

  #[tokio::test]
  async fn http_reconcile_fires_while_heartbeat_frames_never_stop() {
    let sent = Arc::new(Mutex::new(Vec::new()));
    // 复现 v0.6.3 真机：服务端每 20ms 就推一帧 "2" 心跳，ws.next() 永远马上返回。
    let (mut ws, pump) = spawn_mock_frames(
      sent.clone(),
      Duration::from_millis(20),
      vec!["2".to_string()],
      250,
    );

    let calls = Arc::new(AtomicUsize::new(0));
    let mut poller = CountingPoller {
      calls: calls.clone(),
      reply: None,
      ready_from_call: usize::MAX,
    };
    let mut acc = CueStreamAccumulator {
      send_started_ms: now_ms(),
      ..CueStreamAccumulator::default()
    };
    let params = CueDriveParams {
      poll_interval: Duration::from_millis(300),
      idle_timeout: Duration::from_millis(1_600),
      total_timeout: Duration::from_secs(10),
      settle_grace_with_text: Duration::from_millis(50),
      settle_grace_empty: Duration::from_millis(50),
      trace: false,
    };

    let out = tokio::time::timeout(
      Duration::from_secs(6),
      drive_cue_reply_loop(&mut ws, &mut acc, "s1", None, &params, &mut poller),
    )
    .await
    .expect("driver must not hang on heartbeat frames");
    let _ = pump.abort();

    // 心跳每秒 50 帧，但对账必须照常每 300ms 跑一次；1.6 秒内至少 4 次。
    let polls = calls.load(AtomicOrdering::SeqCst);
    assert!(polls >= 4, "HTTP 对账被心跳饿死，只跑了 {polls} 次");
    // 而且心跳不能续命：没有真内容就应在 idle_timeout 兜底结束。
    assert!(out.idle_timed_out, "心跳不能让 90 秒兜底失效");
    assert!(out.polled_reply.is_none());
    // 心跳依旧要回 "3"，否则服务端会断连。
    assert!(
      sent.lock().unwrap().iter().any(|t| t.as_str() == "3"),
      "必须回应 Socket.IO 心跳"
    );
  }

  #[tokio::test]
  async fn session_status_frames_keep_a_long_turn_alive_and_still_poll() {
    let sent = Arc::new(Mutex::new(Vec::new()));
    // 真正的 Cue 会话状态帧（本会话的 statusUpdate running）应算活动，不能 90 秒就认输。
    let status = serde_json::json!([
      "message",
      {
        "type": "event",
        "sessionId": "s1",
        "event": { "type": "statusUpdate", "agentStatus": "running" }
      }
    ]);
    let (mut ws, pump) = spawn_mock_frames(
      sent,
      Duration::from_millis(100),
      vec!["2".to_string(), format!("42{status}")],
      100,
    );
    let calls = Arc::new(AtomicUsize::new(0));
    let mut poller = CountingPoller {
      calls: calls.clone(),
      reply: None,
      ready_from_call: usize::MAX,
    };
    let mut acc = CueStreamAccumulator::default();
    let params = CueDriveParams {
      poll_interval: Duration::from_millis(300),
      idle_timeout: Duration::from_millis(500),
      total_timeout: Duration::from_millis(1_200),
      settle_grace_with_text: Duration::from_millis(50),
      settle_grace_empty: Duration::from_millis(50),
      trace: false,
    };
    let out = tokio::time::timeout(
      Duration::from_secs(5),
      drive_cue_reply_loop(&mut ws, &mut acc, "s1", None, &params, &mut poller),
    )
    .await
    .expect("driver must end at total_timeout");
    let _ = pump.abort();
    assert!(out.total_timed_out, "长任务应由总上限收尾，而不是被空闲兜底误杀");
    assert!(!out.idle_timed_out, "本会话的状态帧必须算活动");
    assert!(calls.load(AtomicOrdering::SeqCst) >= 2, "长任务期间对账不能停");
  }

  #[tokio::test]
  async fn http_reconcile_returns_reply_even_when_ws_only_sends_pings() {
    let sent = Arc::new(Mutex::new(Vec::new()));
    let (mut ws, pump) = spawn_mock_frames(
      sent,
      Duration::from_millis(20),
      vec!["2".to_string()],
      250,
    );
    let calls = Arc::new(AtomicUsize::new(0));
    let mut poller = CountingPoller {
      calls: calls.clone(),
      reply: Some(sample_reply()),
      ready_from_call: 2,
    };
    let mut acc = CueStreamAccumulator {
      send_started_ms: now_ms(),
      ..CueStreamAccumulator::default()
    };
    let params = CueDriveParams {
      poll_interval: Duration::from_millis(120),
      idle_timeout: Duration::from_secs(5),
      total_timeout: Duration::from_secs(10),
      settle_grace_with_text: Duration::from_millis(50),
      settle_grace_empty: Duration::from_millis(50),
      trace: false,
    };
    let started = Instant::now();
    let out = tokio::time::timeout(
      Duration::from_secs(5),
      drive_cue_reply_loop(&mut ws, &mut acc, "s1", None, &params, &mut poller),
    )
    .await
    .expect("driver must surface the HTTP reply");
    let _ = pump.abort();
    let found = out.polled_reply.expect("HTTP 对账应拿到本轮回复");
    assert_eq!(found.content, "又碰面啦，晚上好呀，Angela 😊");
    // 三次对账（第一、二次看到同一条同长度）就应定稿，按 120ms 间隔远快于 8 秒。
    assert!(started.elapsed() < Duration::from_secs(2));
    assert_eq!(calls.load(AtomicOrdering::SeqCst), 3);
  }

  #[tokio::test]
  async fn ws_stream_close_ends_the_drive_loop() {
    let sent = Arc::new(Mutex::new(Vec::new()));
    let (mut ws, pump) = spawn_mock_frames(sent, Duration::from_secs(5), vec![], 1);
    let calls = Arc::new(AtomicUsize::new(0));
    let mut poller = CountingPoller {
      calls,
      reply: None,
      ready_from_call: usize::MAX,
    };
    let mut acc = CueStreamAccumulator::default();
    let out = tokio::time::timeout(
      Duration::from_secs(3),
      drive_cue_reply_loop(
        &mut ws,
        &mut acc,
        "s1",
        None,
        &CueDriveParams::default(),
        &mut poller,
      ),
    )
    .await
    .expect("closed socket must end the loop");
    let _ = pump.abort();
    assert!(!out.idle_timed_out && !out.total_timed_out);
  }

  #[test]
  fn normalize_ts_ms_accepts_seconds_and_milliseconds() {
    assert_eq!(normalize_ts_ms(1_700_000_000), 1_700_000_000_000);
    assert_eq!(normalize_ts_ms(1_700_000_000_123), 1_700_000_000_123);
    assert_eq!(normalize_ts_ms(0), 0);
  }

  #[test]
  fn session_view_in_seconds_still_counts_as_new_reply() {
    let sent_at_ms = 1_700_000_100_000u64;
    let view = serde_json::json!({
      "turns": [{ "events": [
        { "id": "a_old", "type": "chat", "sender": "assistant", "timestamp": 1_700_000_000u64, "content": "上一轮" },
        { "id": "a_new", "type": "chat", "sender": "assistant", "timestamp": 1_700_000_120u64, "content": "又碰面啦" }
      ] }]
    });
    let (msgs, _) = parse_session_view_messages(&view);
    let mut known = HashSet::new();
    known.insert("a_old".to_string());
    let picked = pick_new_assistant_reply(&known, sent_at_ms, &msgs).expect("应认出秒级时间戳的新回复");
    assert_eq!(picked.id, "a_new");
  }

  // ---- v0.6.5：手机时钟比 Cue 服务端快时，不再双向丢消息 ----

  /// 真机场景：手机时钟快 30 秒。服务端回复的时间戳比「本地发送时间」早 27 秒，
  /// 旧逻辑（2s/5s 容忍）会把它当旧消息丢光；现在 WS 与 HTTP 对账都要能接住。
  #[test]
  fn phone_clock_30s_ahead_keeps_reply_over_ws_and_http() {
    let server_send_ts = 1_765_000_000_000u64;
    let phone_send_ts = server_send_ts + 30_000;
    let reply_ts = server_send_ts + 11_000;

    // 1) HTTP 对账：快照里上一轮回复仍在，本轮回复时间早于手机发送时间
    let msgs = vec![
      remote_msg("a_prev", "assistant", server_send_ts - 120_000, "上一轮回复"),
      remote_msg("u_prev", "user", server_send_ts - 60_000, "上一轮提问"),
      remote_msg("a_now", "assistant", reply_ts, "收到，测试消息看到了 😊"),
    ];
    let mut known = HashSet::new();
    known.insert("a_prev".to_string());
    let picked = pick_new_assistant_reply(&known, phone_send_ts, &msgs)
      .expect("手机快 30 秒也必须认出本轮回复");
    assert_eq!(picked.id, "a_now");

    // 2) WebSocket 增量：同样不能被「发送时间」过滤掉
    let mut acc = CueStreamAccumulator {
      expected_user_msg_id: Some("u_local".to_string()),
      send_started_ms: phone_send_ts,
      snapshot_ok: false,
      ..CueStreamAccumulator::default()
    };
    acc.known_ids = known;
    let delta = serde_json::json!({
      "type": "event",
      "sessionId": "s1",
      "event": {
        "type": "chatDelta",
        "id": "d1",
        "targetEventId": "a_now",
        "sender": "assistant",
        "timestamp": reply_ts + 500,
        "delta": { "content": "收到，测试消息看到了 😊" }
      }
    });
    assert!(acc.push_frame(&delta, "s1"));
    assert_eq!(acc.combined_text(), "收到，测试消息看到了 😊");
    assert!(acc.user_msg_acked);
  }

  /// 快照成功时下界用服务端时间戳：哪怕手机快 5 分钟、且快照里漏了一条旧 id，
  /// 旧事件依然被挡在外面，本轮新回复照旧进来。
  #[test]
  fn snapshot_floor_uses_server_clock_not_phone_clock() {
    let server_now = 1_765_000_000_000u64;
    let phone_now = server_now + 300_000; // 手机快 5 分钟
    let mut acc = CueStreamAccumulator {
      expected_user_msg_id: Some("u_local".to_string()),
      send_started_ms: phone_now,
      snapshot_ok: true,
      pre_send_max_ts: server_now,
      ..CueStreamAccumulator::default()
    };
    acc.known_ids.insert("a_prev".to_string());

    let ghost = serde_json::json!({
      "type": "event",
      "sessionId": "s1",
      "event": { "type": "chat", "id": "a_ghost", "sender": "assistant", "timestamp": server_now - 40_000, "content": "更早的回复" }
    });
    assert!(!acc.push_frame(&ghost, "s1"));
    assert_eq!(acc.combined_text(), "");

    let fresh = serde_json::json!({
      "type": "event",
      "sessionId": "s1",
      "event": { "type": "chat", "id": "a_now", "sender": "assistant", "timestamp": server_now + 2_000, "content": "本轮回复" }
    });
    assert!(acc.push_frame(&fresh, "s1"));
    assert_eq!(acc.combined_text(), "本轮回复");

    // 快照下界同样适用于 HTTP 对账
    let msgs = vec![
      remote_msg("a_prev", "assistant", server_now - 5_000, "上一轮"),
      remote_msg("a_now", "assistant", server_now + 2_000, "本轮回复"),
    ];
    let known: HashSet<String> = ["a_prev".to_string()].into_iter().collect();
    let floor = cue_reply_floor_ms(true, server_now, phone_now);
    let picked = pick_new_assistant_reply_after(&known, floor, &msgs).expect("新回复要在快照下界之上");
    assert_eq!(picked.id, "a_now");
  }

  #[test]
  fn snapshot_failure_widens_local_clock_tolerance_to_2min() {
    // 快照失败 → 退回手机时钟，容忍 120 秒；90 秒的偏差仍能接住。
    let server_send_ts = 1_765_000_000_000u64;
    let phone_send_ts = server_send_ts + 90_000;
    let floor = cue_reply_floor_ms(false, 0, phone_send_ts);
    assert_eq!(floor, phone_send_ts - CUE_CLOCK_SKEW_TOLERANCE_MS);
    let msgs = vec![remote_msg("a_now", "assistant", server_send_ts + 5_000, "迟到但有效的回复")];
    let known: HashSet<String> = HashSet::new();
    assert!(pick_new_assistant_reply_after(&known, floor, &msgs).is_some());
  }
}
