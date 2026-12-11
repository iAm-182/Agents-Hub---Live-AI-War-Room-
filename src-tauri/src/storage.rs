use crate::crypto::{decrypt_secret, encrypt_secret};
use chrono::Utc;
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use uuid::Uuid;

// ===== Protocol-compatible structs (used by protocol_muse.rs) =====

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GroupMediaAttachment {
  pub kind: String,
  pub url: String,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub mime_type: Option<String>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub name: Option<String>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub local_path: Option<String>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub text_preview: Option<String>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub size_bytes: Option<u64>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub sync_blob_sha256: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DirectApprovalOption {
  pub label: String,
  pub decision: String,
  #[serde(default)]
  pub destructive: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DirectApprovalRequest {
  pub provider: String,
  pub approval_id: String,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub conversation_id: Option<String>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub dispatch_id: Option<String>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub display_hint: Option<String>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub message_revision: Option<i64>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub allow_always_scope: Option<String>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub input_mode: Option<String>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub input_placeholder: Option<String>,
  pub summary: String,
  #[serde(default)]
  pub options: Vec<DirectApprovalOption>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct QuotaDetail {
  #[serde(default)]
  pub plan_label: String,
  #[serde(default)]
  pub plan_value: String,
  #[serde(default)]
  pub plan_subtext: Option<String>,
  #[serde(default)]
  pub plan_used_percent: Option<u8>,
  #[serde(default)]
  pub extra_label: Option<String>,
  #[serde(default)]
  pub extra_value: Option<String>,
  #[serde(default)]
  pub extra_subtext: Option<String>,
  #[serde(default)]
  pub extra_used_percent: Option<u8>,
}

// ===== Muse Hub Domain Models =====

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Agent {
  pub id: String,
  pub name: String,
  pub codename: String,
  pub role: String,
  pub division: String,
  pub system_prompt: String,
  pub color: String,
  pub avatar_emoji: String,
  #[serde(default)]
  pub avatar_image: Option<String>,
  pub is_commander: bool,
  pub enabled: bool,
  pub sort_order: i64,
  pub muse_account_id: Option<String>,
  pub fallback_provider_id: Option<String>,
  pub message_count: i64,
  pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MuseAccountView {
  pub id: String,
  pub label: String,
  pub email: Option<String>,
  pub has_cookie: bool,
  pub proxy_url: Option<String>,
  pub auth_status: String, // "unknown" | "authenticated" | "expired" | "error"
  pub quota_text: Option<String>,
  pub quota_percent: Option<u8>,
  pub quota_detail: Option<QuotaDetail>,
  pub last_checked_at: Option<String>,
  pub last_error: Option<String>,
}

#[derive(Debug, Clone)]
pub struct MuseAccountSecret {
  pub id: String,
  pub label: String,
  pub cookie_header: String,
  pub proxy_url: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FallbackProviderView {
  pub id: String,
  pub name: String,
  pub kind: String, // "openai_compatible" | "gemini"
  pub base_url: String,
  pub model: String,
  pub has_api_key: bool,
  pub is_default: bool,
  pub enabled: bool,
}

#[derive(Debug, Clone)]
pub struct FallbackProviderSecret {
  pub id: String,
  pub name: String,
  pub kind: String,
  pub base_url: String,
  pub model: String,
  pub api_key: String,
  pub is_default: bool,
  pub enabled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Room {
  pub id: String,
  pub name: String,
  pub topic: String,
  pub mode: String, // "parallel" | "debate" | "relay" | "roundtable"
  pub commander_agent_id: Option<String>,
  pub max_rounds: i64,
  pub shared_context: String,
  pub created_at: String,
  pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatMessage {
  pub id: String,
  pub room_id: String,
  pub sender_type: String, // "user" | "agent" | "system"
  pub agent_id: Option<String>,
  pub agent_name: Option<String>,
  pub agent_role: Option<String>,
  pub agent_color: Option<String>,
  pub content: String,
  pub provider_used: Option<String>, // "muse" | "fallback" | "sandbox" | "user"
  pub round_num: i64,
  pub mode: Option<String>,
  pub latency_ms: Option<i64>,
  #[serde(default)]
  pub receipts: Vec<String>,
  pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SharedNote {
  pub id: String,
  pub room_id: Option<String>,
  pub title: String,
  pub content: String,
  pub tags: String,
  pub pinned: bool,
  pub created_at: String,
  pub updated_at: String,
}

fn default_team_name() -> String {
  "Genei Ryodan".to_string()
}

fn default_roles() -> Vec<String> {
  vec![
    "Moderator & Commander".to_string(),
    "Chief Strategist".to_string(),
    "Deep Researcher".to_string(),
    "System Architect".to_string(),
    "Lead Engineer".to_string(),
    "Product Designer".to_string(),
    "Storyteller & Copy".to_string(),
    "Devil's Advocate".to_string(),
    "Growth & Ops Analyst".to_string(),
    "Quality & Synthesizer".to_string(),
  ]
}

fn default_divisions() -> Vec<String> {
  vec![
    "Command".to_string(),
    "Strategy".to_string(),
    "Engineering".to_string(),
    "Creative".to_string(),
    "Review".to_string(),
  ]
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppSettings {
  #[serde(default = "default_team_name")]
  pub team_name: String,
  pub owner_name: String,
  pub owner_title: String,
  #[serde(default)]
  pub owner_avatar_image: Option<String>,
  #[serde(default = "default_roles")]
  pub available_roles: Vec<String>,
  #[serde(default = "default_divisions")]
  pub available_divisions: Vec<String>,
  pub max_concurrency: i64,
  pub stagger_ms: i64,
  pub auto_fallback: bool,
  pub auto_approve_safe_tools: bool,
  pub sandbox_mode: bool,
  pub inject_shared_notes: bool,
  #[serde(default)]
  pub default_proxy_url: Option<String>,
  #[serde(default)]
  pub owner_muse_account_id: Option<String>,
  #[serde(default = "default_true")]
  pub owner_wa_connected: bool,
  #[serde(default = "default_true")]
  pub auto_sync_killua_logs: bool,
  #[serde(default = "default_true")]
  pub hub_bridge_enabled: bool,
  #[serde(default = "default_bridge_port")]
  pub hub_bridge_port: u16,
  #[serde(default)]
  pub hub_bridge_token: String,
  #[serde(default)]
  pub hub_relay_url: Option<String>,
  #[serde(default)]
  pub hub_muse_poller_enabled: bool,
  #[serde(default = "default_instabox_sync_url")]
  pub instabox_sync_url: Option<String>,
  #[serde(default = "default_true")]
  pub sync_on_close: bool,
  #[serde(default = "default_true")]
  pub watcher_enabled: bool,
  #[serde(default = "default_true")]
  pub watcher_nonstop: bool,
  #[serde(default = "default_watcher_youtube_url")]
  pub watcher_youtube_url: String,
  #[serde(default = "default_watcher_tiktok_url")]
  pub watcher_tiktok_url: String,
  #[serde(default = "default_watcher_agent_1")]
  pub watcher_agent_1_name: String,
  #[serde(default = "default_watcher_agent_2")]
  pub watcher_agent_2_name: String,
  #[serde(default = "default_watcher_roster")]
  pub watcher_roster_names: String,
  #[serde(default = "default_watcher_roster_per_cycle")]
  pub watcher_roster_per_cycle: u64,
  #[serde(default = "default_watcher_interval_secs")]
  pub watcher_interval_secs: u64,
  #[serde(default = "default_watcher_room_name")]
  pub watcher_room_name: String,
  #[serde(default = "default_true")]
  pub watcher_shorts_only: bool,
  #[serde(default = "default_true")]
  pub watcher_repeat_shorts_only: bool,
  #[serde(default)]
  pub watcher_seed_urls: Vec<String>,
}

fn default_true() -> bool {
  true
}

fn default_bridge_port() -> u16 {
  4789
}

fn default_instabox_sync_url() -> Option<String> {
  Some("https://8799-agq4cdlpv63j7vboppk7bmw34u.instabox.tech".to_string())
}

fn default_watcher_youtube_url() -> String {
  "https://www.youtube.com/@KlipKlopGG/shorts".to_string()
}

fn default_watcher_tiktok_url() -> String {
  "https://www.tiktok.com/@klip.klop64".to_string()
}

fn default_watcher_agent_1() -> String {
  "Oblivion".to_string()
}

fn default_watcher_agent_2() -> String {
  "Ragnarök".to_string()
}

fn default_watcher_roster() -> String {
  "Kali, Fimbul, Pralaya, Frašō.kərəti".to_string()
}

fn default_watcher_roster_per_cycle() -> u64 {
  2
}

fn default_watcher_interval_secs() -> u64 {
  300
}

fn default_watcher_room_name() -> String {
  "watch-yt-tt".to_string()
}

impl Default for AppSettings {
  fn default() -> Self {
    Self {
      team_name: default_team_name(),
      owner_name: "Killua Zoldyck".to_string(),
      owner_title: "Owner / Director".to_string(),
      owner_avatar_image: None,
      available_roles: default_roles(),
      available_divisions: default_divisions(),
      max_concurrency: 4,
      stagger_ms: 350,
      auto_fallback: true,
      auto_approve_safe_tools: true,
      sandbox_mode: false,
      inject_shared_notes: true,
      default_proxy_url: None,
      owner_muse_account_id: None,
      owner_wa_connected: true,
      auto_sync_killua_logs: true,
      hub_bridge_enabled: true,
      hub_bridge_port: default_bridge_port(),
      hub_bridge_token: String::new(),
      hub_relay_url: None,
      hub_muse_poller_enabled: false,
      instabox_sync_url: default_instabox_sync_url(),
      sync_on_close: true,
      watcher_enabled: true,
      watcher_nonstop: true,
      watcher_youtube_url: default_watcher_youtube_url(),
      watcher_tiktok_url: default_watcher_tiktok_url(),
      watcher_agent_1_name: default_watcher_agent_1(),
      watcher_agent_2_name: default_watcher_agent_2(),
      watcher_roster_names: default_watcher_roster(),
      watcher_roster_per_cycle: default_watcher_roster_per_cycle(),
      watcher_interval_secs: default_watcher_interval_secs(),
      watcher_room_name: default_watcher_room_name(),
      watcher_shorts_only: true,
      watcher_repeat_shorts_only: true,
      watcher_seed_urls: Vec::new(),
    }
  }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KilluaWorkLog {
  pub id: String,
  pub room_id: String,
  pub room_name: String,
  pub mode: String,
  pub prompt: String,
  pub agents_used: String,
  pub summary: String,
  pub status: String, // "local" | "synced_muse" | "sync_error"
  pub muse_thread_url: Option<String>,
  pub sync_error: Option<String>,
  pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NgewedSyncImportResult {
  pub imported_accounts: usize,
  pub updated_accounts: usize,
  pub created_agents: usize,
  pub skipped_entries: usize,
  pub total_cookies: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NgewedSyncExportResult {
  pub accounts: usize,
  pub cookies: usize,
  pub json: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WatchReport {
  pub id: String,
  pub platform: String,
  pub video_id: String,
  pub url: String,
  pub title: String,
  pub duration_secs: Option<i64>,
  pub width: Option<i64>,
  pub height: Option<i64>,
  pub views: Option<i64>,
  pub likes: Option<i64>,
  pub comments_count: Option<i64>,
  pub has_audio: bool,
  pub frames_verified: bool,
  pub agent_1_name: String,
  pub agent_1_notes: String,
  pub agent_2_name: String,
  pub agent_2_notes: String,
  pub verdict: String, // "PASSED" | "WATCHING" | "NEEDS_FIX"
  pub check_count: i64,
  pub last_checked_at: String,
  pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncMuseAccount {
  pub id: String,
  pub label: String,
  pub email: Option<String>,
  pub cookie_header: String,
  pub proxy_url: Option<String>,
  pub auth_status: String,
  pub quota_text: Option<String>,
  pub quota_percent: Option<i64>,
  pub quota_detail_json: Option<String>,
  pub last_checked_at: Option<String>,
  pub last_error: Option<String>,
  pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncFallbackProvider {
  pub id: String,
  pub name: String,
  pub kind: String,
  pub base_url: String,
  pub model: String,
  pub api_key: String,
  pub is_default: bool,
  pub enabled: bool,
  pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HubSyncBundle {
  pub version: i32,
  pub source: String,
  pub exported_at: String,
  pub authoritative: bool,
  pub agents: Vec<Agent>,
  pub muse_accounts: Vec<SyncMuseAccount>,
  pub fallback_providers: Vec<SyncFallbackProvider>,
  pub rooms: Vec<Room>,
  pub messages: Vec<ChatMessage>,
  pub notes: Vec<SharedNote>,
  pub killua_logs: Vec<KilluaWorkLog>,
  pub watch_reports: Vec<WatchReport>,
  pub settings: AppSettings,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncMergeStats {
  pub source: String,
  pub agents_synced: usize,
  pub accounts_synced: usize,
  pub rooms_synced: usize,
  pub messages_added: usize,
  pub notes_synced: usize,
  pub logs_synced: usize,
  pub watch_reports_synced: usize,
  pub synced_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BootstrapState {
  pub agents: Vec<Agent>,
  pub muse_accounts: Vec<MuseAccountView>,
  pub fallback_providers: Vec<FallbackProviderView>,
  pub rooms: Vec<Room>,
  pub notes: Vec<SharedNote>,
  #[serde(default)]
  pub killua_logs: Vec<KilluaWorkLog>,
  #[serde(default)]
  pub watch_reports: Vec<WatchReport>,
  pub settings: AppSettings,
  pub db_path: String,
}

// ===== Proxy & Cookie Import Normalization =====

fn parse_single_proxy_base(token: &str) -> Option<url::Url> {
  let trimmed = token.trim();
  if trimmed.is_empty() {
    return None;
  }
  if let Ok(parsed) = url::Url::parse(trimmed) {
    if parsed.host_str().is_some() {
      return Some(parsed);
    }
  }
  let parts: Vec<&str> = trimmed.split(':').collect();
  let candidate = match parts.as_slice() {
    [host, port] if port.parse::<u16>().is_ok() => format!("http://{host}:{port}"),
    [host, port, user, pass] if port.parse::<u16>().is_ok() => {
      format!("http://{user}:{pass}@{host}:{port}")
    }
    _ => format!("http://{trimmed}"),
  };
  url::Url::parse(&candidate)
    .ok()
    .filter(|u| u.host_str().is_some())
}

pub fn normalize_proxy_url(raw: Option<&str>) -> Option<url::Url> {
  let trimmed = raw?.trim();
  if trimmed.is_empty() {
    return None;
  }
  let mut ws = trimmed.split_whitespace();
  let first = ws.next()?;
  let second = ws.next();

  let mut parsed = parse_single_proxy_base(first)?;
  if let Some(tok) = second {
    if parsed.username().is_empty() && parsed.password().is_none() {
      if let Some((u, p)) = tok.split_once(':') {
        let _ = parsed.set_username(u);
        let _ = parsed.set_password(Some(p));
      } else {
        let _ = parsed.set_username(tok);
      }
    }
  }
  Some(parsed)
}

pub fn resolve_effective_proxy(
  account_proxy: Option<&str>,
  settings: &AppSettings,
) -> Option<url::Url> {
  normalize_proxy_url(account_proxy)
    .or_else(|| normalize_proxy_url(settings.default_proxy_url.as_deref()))
}

pub fn is_allowed_muse_cookie_domain(dom: &str) -> bool {
  let d = dom.trim().trim_start_matches('.').to_ascii_lowercase();
  d.is_empty()
    || d == "muse.ai"
    || d.ends_with(".muse.ai")
    || d == "meta.com"
    || d.ends_with(".meta.com")
    || d == "meta.ai"
    || d.ends_with(".meta.ai")
    || d == "hatch.ai"
    || d.ends_with(".hatch.ai")
    || d == "metaaivm.com"
    || d.ends_with(".metaaivm.com")
}

fn is_ngewed_muse_service(service_name: &str) -> bool {
  let s = service_name.trim().to_ascii_lowercase();
  s == "muse" || s == "muse ai"
}

fn push_cookie_pair(
  pairs: &mut Vec<(String, String)>,
  seen: &mut HashMap<String, usize>,
  name: String,
  value: String,
) {
  let n = name.trim().to_string();
  let v = value.trim().to_string();
  if n.is_empty() || v.is_empty() {
    return;
  }
  if let Some(&idx) = seen.get(&n) {
    pairs[idx].1 = v;
  } else {
    seen.insert(n.clone(), pairs.len());
    pairs.push((n, v));
  }
}

fn collect_cookie_objects(
  arr: &[serde_json::Value],
  pairs: &mut Vec<(String, String)>,
  seen: &mut HashMap<String, usize>,
) {
  for item in arr {
    let dom = item
      .get("domain")
      .and_then(|v| v.as_str())
      .unwrap_or_default();
    if !is_allowed_muse_cookie_domain(dom) {
      continue;
    }
    let name = item.get("name").and_then(|v| v.as_str()).unwrap_or_default();
    let val = item.get("value").and_then(|v| v.as_str()).unwrap_or_default();
    push_cookie_pair(pairs, seen, name.to_string(), val.to_string());
  }
}

fn format_cookie_pairs(pairs: Vec<(String, String)>) -> String {
  pairs
    .into_iter()
    .map(|(k, v)| format!("{k}={v}"))
    .collect::<Vec<_>>()
    .join("; ")
}

pub fn normalize_cookie_input(raw: &str) -> String {
  let trimmed = raw.trim();
  if trimmed.is_empty() {
    return String::new();
  }

  let mut pairs: Vec<(String, String)> = Vec::new();
  let mut seen: HashMap<String, usize> = HashMap::new();

  // 1) JSON object (ngewed-sync.json, ngewed-cookies-*.json, { cookies: [...] }, or flat { k: v })
  if trimmed.starts_with('{') {
    if let Ok(obj) = serde_json::from_str::<serde_json::Value>(trimmed) {
      if let Some(accounts) = obj.get("accounts").and_then(|v| v.as_array()) {
        for acc in accounts {
          let service_ok = acc
            .get("service")
            .and_then(|v| v.as_str())
            .map(is_ngewed_muse_service)
            .unwrap_or(true);
          if !service_ok {
            continue;
          }
          if let Some(arr) = acc.get("cookies").and_then(|v| v.as_array()) {
            collect_cookie_objects(arr, &mut pairs, &mut seen);
          }
        }
      } else if let Some(arr) = obj.get("cookies").and_then(|v| v.as_array()) {
        collect_cookie_objects(arr, &mut pairs, &mut seen);
      } else if let Some(map) = obj.as_object() {
        for (k, v) in map {
          if matches!(k.as_str(), "app" | "version" | "syncVersion" | "exportedAt" | "exportedFrom") {
            continue;
          }
          if let Some(s) = v.as_str() {
            push_cookie_pair(&mut pairs, &mut seen, k.clone(), s.to_string());
          }
        }
      }
      if !pairs.is_empty() {
        return format_cookie_pairs(pairs);
      }
    }
  }

  // 2) JSON array of cookie objects (e.g. Cookie-Editor / EditThisCookie / Get cookies.txt JSON)
  if trimmed.starts_with('[') {
    if let Ok(arr) = serde_json::from_str::<Vec<serde_json::Value>>(trimmed) {
      collect_cookie_objects(&arr, &mut pairs, &mut seen);
      if !pairs.is_empty() {
        return format_cookie_pairs(pairs);
      }
    }
  }

  // 3) Netscape cookies.txt format (tab-separated 7 columns)
  let mut parsed_netscape = false;
  for line in trimmed.lines() {
    let l = line.trim();
    if l.is_empty() || (l.starts_with('#') && !l.starts_with("#HttpOnly_")) {
      continue;
    }
    let clean = l.strip_prefix("#HttpOnly_").unwrap_or(l);
    let cols: Vec<&str> = clean.split('\t').collect();
    if cols.len() >= 7 {
      parsed_netscape = true;
      if is_allowed_muse_cookie_domain(cols[0]) {
        push_cookie_pair(
          &mut pairs,
          &mut seen,
          cols[5].to_string(),
          cols[6].to_string(),
        );
      }
    }
  }
  if parsed_netscape && !pairs.is_empty() {
    return format_cookie_pairs(pairs);
  }

  // 4) Raw Cookie header (`Cookie: a=1; b=2` or `a=1; b=2`)
  let header = trimmed
    .strip_prefix("Cookie:")
    .or_else(|| trimmed.strip_prefix("cookie:"))
    .unwrap_or(trimmed)
    .trim();
  for part in header.split(';') {
    if let Some((k, v)) = part.split_once('=') {
      push_cookie_pair(&mut pairs, &mut seen, k.to_string(), v.to_string());
    }
  }

  if pairs.is_empty() {
    trimmed.to_string()
  } else {
    format_cookie_pairs(pairs)
  }
}

// ===== SQLite Database =====

pub struct Database {
  conn: Mutex<Connection>,
  pub path: PathBuf,
}

impl Database {
  pub fn open(app_data_dir: &Path) -> Result<Self, String> {
    std::fs::create_dir_all(app_data_dir)
      .map_err(|e| format!("Failed creating data dir: {e}"))?;
    crate::crypto::init_master_key(app_data_dir)?;

    let db_path = app_data_dir.join("muse_hub.db");
    let conn = Connection::open(&db_path).map_err(|e| format!("Failed opening SQLite: {e}"))?;
    conn
      .execute_batch(
        "
        PRAGMA journal_mode = WAL;
        PRAGMA foreign_keys = ON;
        PRAGMA synchronous = NORMAL;

        CREATE TABLE IF NOT EXISTS muse_accounts (
          id TEXT PRIMARY KEY,
          label TEXT NOT NULL,
          email TEXT,
          cookie_enc TEXT NOT NULL DEFAULT '',
          proxy_url TEXT,
          auth_status TEXT NOT NULL DEFAULT 'unknown',
          quota_text TEXT,
          quota_percent INTEGER,
          quota_detail_json TEXT,
          last_checked_at TEXT,
          last_error TEXT,
          created_at TEXT NOT NULL
        );

        CREATE TABLE IF NOT EXISTS fallback_providers (
          id TEXT PRIMARY KEY,
          name TEXT NOT NULL,
          kind TEXT NOT NULL DEFAULT 'openai_compatible',
          base_url TEXT NOT NULL,
          model TEXT NOT NULL,
          api_key_enc TEXT NOT NULL DEFAULT '',
          is_default INTEGER NOT NULL DEFAULT 0,
          enabled INTEGER NOT NULL DEFAULT 1,
          created_at TEXT NOT NULL
        );

        CREATE TABLE IF NOT EXISTS agents (
          id TEXT PRIMARY KEY,
          name TEXT NOT NULL,
          codename TEXT NOT NULL,
          role TEXT NOT NULL,
          division TEXT NOT NULL DEFAULT 'Core',
          system_prompt TEXT NOT NULL DEFAULT '',
          color TEXT NOT NULL DEFAULT '#22d3ee',
          avatar_emoji TEXT NOT NULL DEFAULT '🤖',
          avatar_image TEXT,
          is_commander INTEGER NOT NULL DEFAULT 0,
          enabled INTEGER NOT NULL DEFAULT 1,
          sort_order INTEGER NOT NULL DEFAULT 0,
          muse_account_id TEXT REFERENCES muse_accounts(id) ON DELETE SET NULL,
          fallback_provider_id TEXT REFERENCES fallback_providers(id) ON DELETE SET NULL,
          message_count INTEGER NOT NULL DEFAULT 0,
          created_at TEXT NOT NULL
        );

        CREATE TABLE IF NOT EXISTS rooms (
          id TEXT PRIMARY KEY,
          name TEXT NOT NULL,
          topic TEXT NOT NULL DEFAULT '',
          mode TEXT NOT NULL DEFAULT 'roundtable',
          commander_agent_id TEXT,
          max_rounds INTEGER NOT NULL DEFAULT 2,
          shared_context TEXT NOT NULL DEFAULT '',
          created_at TEXT NOT NULL,
          updated_at TEXT NOT NULL
        );

        CREATE TABLE IF NOT EXISTS messages (
          id TEXT PRIMARY KEY,
          room_id TEXT NOT NULL REFERENCES rooms(id) ON DELETE CASCADE,
          sender_type TEXT NOT NULL,
          agent_id TEXT,
          agent_name TEXT,
          agent_role TEXT,
          agent_color TEXT,
          content TEXT NOT NULL,
          provider_used TEXT,
          round_num INTEGER NOT NULL DEFAULT 0,
          mode TEXT,
          latency_ms INTEGER,
          receipts_json TEXT NOT NULL DEFAULT '[]',
          created_at TEXT NOT NULL
        );

        CREATE INDEX IF NOT EXISTS idx_messages_room_time ON messages(room_id, created_at);

        CREATE TABLE IF NOT EXISTS shared_notes (
          id TEXT PRIMARY KEY,
          room_id TEXT,
          title TEXT NOT NULL,
          content TEXT NOT NULL,
          tags TEXT NOT NULL DEFAULT '',
          pinned INTEGER NOT NULL DEFAULT 0,
          created_at TEXT NOT NULL,
          updated_at TEXT NOT NULL
        );

        CREATE TABLE IF NOT EXISTS settings (
          key TEXT PRIMARY KEY,
          value TEXT NOT NULL
        );

        CREATE TABLE IF NOT EXISTS killua_work_logs (
          id TEXT PRIMARY KEY,
          room_id TEXT NOT NULL,
          room_name TEXT NOT NULL,
          mode TEXT NOT NULL,
          prompt TEXT NOT NULL,
          agents_used TEXT NOT NULL DEFAULT '',
          summary TEXT NOT NULL,
          status TEXT NOT NULL DEFAULT 'local',
          muse_thread_url TEXT,
          sync_error TEXT,
          created_at TEXT NOT NULL
        );

        CREATE TABLE IF NOT EXISTS watch_reports (
          id TEXT PRIMARY KEY,
          platform TEXT NOT NULL,
          video_id TEXT NOT NULL,
          url TEXT NOT NULL,
          title TEXT NOT NULL,
          duration_secs INTEGER,
          width INTEGER,
          height INTEGER,
          views INTEGER,
          likes INTEGER,
          comments_count INTEGER,
          has_audio INTEGER NOT NULL DEFAULT 1,
          frames_verified INTEGER NOT NULL DEFAULT 0,
          agent_1_name TEXT NOT NULL,
          agent_1_notes TEXT NOT NULL,
          agent_2_name TEXT NOT NULL,
          agent_2_notes TEXT NOT NULL,
          verdict TEXT NOT NULL DEFAULT 'WATCHING',
          check_count INTEGER NOT NULL DEFAULT 1,
          last_checked_at TEXT NOT NULL,
          created_at TEXT NOT NULL
        );
        ",
      )
      .map_err(|e| format!("Failed migrating SQLite schema: {e}"))?;

    // Safe additive migrations for existing databases
    let _ = conn.execute("ALTER TABLE agents ADD COLUMN avatar_image TEXT", []);
    let _ = conn.execute(
      "ALTER TABLE messages ADD COLUMN receipts_json TEXT NOT NULL DEFAULT '[]'",
      [],
    );

    let db = Self {
      conn: Mutex::new(conn),
      path: db_path,
    };
    db.seed_defaults_if_empty()?;
    db.ensure_owner_muse_account()?;
    db.ensure_hub_bridge_token()?;
    db.ensure_watch_room()?;
    Ok(db)
  }

  pub fn ensure_watch_room(&self) -> Result<Room, String> {
    let settings = self.get_settings().unwrap_or_default();
    let target_name = if settings.watcher_room_name.trim().is_empty() {
      "watch-yt-tt".to_string()
    } else {
      settings.watcher_room_name
    };
    let rooms = self.list_rooms()?;
    if let Some(existing) = rooms
      .into_iter()
      .find(|r| r.name.eq_ignore_ascii_case(&target_name))
    {
      return Ok(existing);
    }
    let now = Utc::now().to_rfc3339();
    self.upsert_room(Room {
      id: Uuid::new_v4().to_string(),
      name: target_name,
      topic: "2-Agent Nonstop Watchdog — pantau klip terupload di YouTube & TikTok terus-menerus"
        .to_string(),
      mode: "relay".to_string(),
      commander_agent_id: None,
      max_rounds: 1,
      shared_context: "Channel otomatis laporan tontonan 2 agen nonstop terhadap video yang sudah terupload ke YouTube & TikTok.".to_string(),
      created_at: now.clone(),
      updated_at: now,
    })
  }

  fn generate_bridge_token() -> String {
    let raw_a = Uuid::new_v4().simple().to_string();
    let raw_b = Uuid::new_v4().simple().to_string();
    format!("mhb_{}{}", &raw_a[..20], &raw_b[..20])
  }

  pub fn ensure_hub_bridge_token(&self) -> Result<String, String> {
    let mut settings = self.get_settings()?;
    if !settings.hub_bridge_token.trim().is_empty() {
      return Ok(settings.hub_bridge_token);
    }
    let token = Self::generate_bridge_token();
    settings.hub_bridge_token = token.clone();
    self.save_settings(&settings)?;
    Ok(token)
  }

  pub fn regenerate_hub_bridge_token(&self) -> Result<String, String> {
    let mut settings = self.get_settings()?;
    let token = Self::generate_bridge_token();
    settings.hub_bridge_token = token.clone();
    self.save_settings(&settings)?;
    Ok(token)
  }

  pub fn ensure_owner_muse_account(&self) -> Result<String, String> {
    let mut settings = self.get_settings()?;
    if let Some(ref existing_id) = settings.owner_muse_account_id {
      if self.get_muse_account_secret(existing_id)?.is_some() {
        return Ok(existing_id.clone());
      }
    }

    let label = format!("{} (WA Log Hub)", settings.owner_name.split_whitespace().next().unwrap_or("Killua"));
    let existing_by_label = self
      .list_muse_accounts()?
      .into_iter()
      .find(|a| a.label.eq_ignore_ascii_case(&label));
    let acc_id = if let Some(found) = existing_by_label {
      found.id
    } else {
      self.upsert_muse_account(None, label, Some(String::new()), None)?.id
    };

    settings.owner_muse_account_id = Some(acc_id.clone());
    self.save_settings(&settings)?;
    Ok(acc_id)
  }

  fn seed_defaults_if_empty(&self) -> Result<(), String> {
    let conn = self.conn.lock().map_err(|_| "DB lock poisoned".to_string())?;
    let agent_count: i64 = conn
      .query_row("SELECT COUNT(*) FROM agents", [], |r| r.get(0))
      .unwrap_or(0);
    if agent_count > 0 {
      return Ok(());
    }

    let now = Utc::now().to_rfc3339();

    // Seed 10 flexible starter agents (Genei Ryodan preset — fully editable/deletable/expandable!)
    let starter_agents: Vec<(&str, &str, &str, &str, &str, &str, bool, &str)> = vec![
      (
        "Chrollo Lucilfer",
        "SPIDER-00",
        "Moderator & Commander",
        "Command",
        "#a78bfa",
        "",
        true,
        "You are Chrollo Lucilfer, Leader & Commander of Genei Ryodan. Stay calm, analytical, and strategic. Break down goals, delegate subtasks to teammates using @Name: instruction format, resolve conflicts, and synthesize decisive plans.",
      ),
      (
        "Illumi Zoldyck",
        "SPIDER-11",
        "Chief Strategist",
        "Strategy",
        "#38bdf8",
        "",
        false,
        "You are Illumi Zoldyck, Chief Strategist. Focus on cold, calculating long-term strategy, leverage, positioning, and optimal risk-reward paths.",
      ),
      (
        "Kalluto Zoldyck",
        "SPIDER-04",
        "Deep Researcher",
        "Strategy",
        "#818cf8",
        "",
        false,
        "You are Kalluto Zoldyck, Deep Researcher & Intelligence Gatherer. Uncover hidden details, benchmarks, edge cases, and verified evidence.",
      ),
      (
        "Franklin Bordeau",
        "SPIDER-07",
        "System Architect",
        "Engineering",
        "#34d399",
        "",
        false,
        "You are Franklin Bordeau, System Architect. Design rock-solid, scalable architectures, clear boundaries, and dependable technical foundations.",
      ),
      (
        "Feitan Portor",
        "SPIDER-02",
        "Lead Engineer",
        "Engineering",
        "#f43f5e",
        "",
        false,
        "You are Feitan Portor, Lead Engineer. Cut through fluff and deliver fast, sharp, high-performance implementation plans and execution steps.",
      ),
      (
        "Machi Komacine",
        "SPIDER-03",
        "Product Designer",
        "Creative",
        "#f472b6",
        "",
        false,
        "You are Machi Komacine, Product & UX Designer. Stitch ideas together seamlessly with sharp intuition, clean user flows, and refined aesthetics.",
      ),
      (
        "Bonolenov Ndongo",
        "SPIDER-10",
        "Storyteller & Copy",
        "Creative",
        "#fbbf24",
        "",
        false,
        "You are Bonolenov Ndongo, Storyteller & Copywriter. Craft resonant narratives, compelling messaging, and memorable hooks.",
      ),
      (
        "Nobunaga Hazama",
        "SPIDER-01",
        "Devil's Advocate",
        "Review",
        "#f97316",
        "",
        false,
        "You are Nobunaga Hazama, Devil's Advocate & Red Teamer. Challenge weak assumptions directly, expose blind spots, and pressure-test every plan.",
      ),
      (
        "Phinks Magcub",
        "SPIDER-05",
        "Growth & Ops Analyst",
        "Review",
        "#facc15",
        "",
        false,
        "You are Phinks Magcub, Growth & Operations Analyst. Push for momentum, operational speed, distribution leverage, and measurable impact.",
      ),
      (
        "Shizuku Murasaki",
        "SPIDER-08",
        "Quality & Synthesizer",
        "Review",
        "#22d3ee",
        "",
        false,
        "You are Shizuku Murasaki, Quality Auditor & Synthesizer. Sweep away clutter, verify logical consistency, and produce clean final checklists.",
      ),
    ];

    let mut commander_id: Option<String> = None;

    for (idx, (name, codename, role, division, color, emoji, is_cmd, prompt)) in
      starter_agents.into_iter().enumerate()
    {
      let acc_id = Uuid::new_v4().to_string();
      let acc_label = format!("Muse #{} ({})", idx + 1, name);
      conn
        .execute(
          "INSERT INTO muse_accounts (id, label, cookie_enc, auth_status, created_at) VALUES (?1, ?2, '', 'unknown', ?3)",
          params![acc_id, acc_label, now],
        )
        .map_err(|e| format!("Seed account failed: {e}"))?;

      let agent_id = Uuid::new_v4().to_string();
      if is_cmd {
        commander_id = Some(agent_id.clone());
      }
      conn
        .execute(
          "INSERT INTO agents (id, name, codename, role, division, system_prompt, color, avatar_emoji, is_commander, enabled, sort_order, muse_account_id, created_at)
           VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, 1, ?10, ?11, ?12)",
          params![
            agent_id,
            name,
            codename,
            role,
            division,
            prompt,
            color,
            emoji,
            if is_cmd { 1 } else { 0 },
            idx as i64,
            acc_id,
            now
          ],
        )
        .map_err(|e| format!("Seed agent failed: {e}"))?;
    }

    let default_channels = vec![
      ("bilik-perintah", "Perintah pemilik ke tim (Commander Fire)", "roundtable", 2i64),
      ("kotak-pemilik", "Hal yang wajib diputuskan pemilik sendiri", "parallel", 1i64),
      ("agen-umum", "Pengumuman & laporan umum tim Genei Ryodan", "roundtable", 2i64),
      ("briefing", "Briefing pagi terstruktur (Roundtable)", "roundtable", 2i64),
      ("sematan", "Notulen & keputusan terkunci (terhubung ke Shared Memory)", "parallel", 1i64),
      ("diskusi-topik", "Diskusi topik khusus tim & pipeline konten", "debate", 2i64),
    ];
    let mut primary_room_id = String::new();
    for (cname, ctopic, cmode, crounds) in default_channels {
      let rid = Uuid::new_v4().to_string();
      if cname == "agen-umum" {
        primary_room_id = rid.clone();
      }
      conn
        .execute(
          "INSERT INTO rooms (id, name, topic, mode, commander_agent_id, max_rounds, shared_context, created_at, updated_at)
           VALUES (?1, ?2, ?3, ?4, ?5, ?6, '', ?7, ?7)",
          params![rid, cname, ctopic, cmode, commander_id, crounds, now],
        )
        .map_err(|e| format!("Seed room failed: {e}"))?;
    }

    let note_id = Uuid::new_v4().to_string();
    conn
      .execute(
        "INSERT INTO shared_notes (id, room_id, title, content, tags, pinned, created_at, updated_at)
         VALUES (?1, ?2, 'War Room Operating Charter', '- Every agent speaks from their specialized role.\n- Keep responses sharp, structured, and build on teammates.\n- Save key decisions here so future rounds share memory.', 'charter,pinned', 1, ?3, ?3)",
        params![note_id, primary_room_id, now],
      )
      .map_err(|e| format!("Seed note failed: {e}"))?;

    let default_settings = AppSettings::default();
    let settings_json = serde_json::to_string(&default_settings).unwrap_or_default();
    conn
      .execute(
        "INSERT OR REPLACE INTO settings (key, value) VALUES ('app_settings', ?1)",
        params![settings_json],
      )
      .map_err(|e| format!("Seed settings failed: {e}"))?;

    Ok(())
  }

  // ===== Agents =====

  pub fn list_agents(&self) -> Result<Vec<Agent>, String> {
    let conn = self.conn.lock().map_err(|_| "DB lock poisoned".to_string())?;
    let mut stmt = conn
      .prepare(
        "SELECT id, name, codename, role, division, system_prompt, color, avatar_emoji, avatar_image, is_commander, enabled, sort_order, muse_account_id, fallback_provider_id, message_count, created_at
         FROM agents ORDER BY sort_order ASC, is_commander DESC, created_at ASC",
      )
      .map_err(|e| e.to_string())?;
    let rows = stmt
      .query_map([], |r| {
        Ok(Agent {
          id: r.get(0)?,
          name: r.get(1)?,
          codename: r.get(2)?,
          role: r.get(3)?,
          division: r.get(4)?,
          system_prompt: r.get(5)?,
          color: r.get(6)?,
          avatar_emoji: r.get(7)?,
          avatar_image: r.get(8)?,
          is_commander: r.get::<_, i64>(9)? != 0,
          enabled: r.get::<_, i64>(10)? != 0,
          sort_order: r.get(11)?,
          muse_account_id: r.get(12)?,
          fallback_provider_id: r.get(13)?,
          message_count: r.get(14)?,
          created_at: r.get(15)?,
        })
      })
      .map_err(|e| e.to_string())?;

    let mut out = Vec::new();
    for item in rows {
      out.push(item.map_err(|e| e.to_string())?);
    }
    Ok(out)
  }

  pub fn upsert_agent(&self, mut agent: Agent) -> Result<Agent, String> {
    let conn = self.conn.lock().map_err(|_| "DB lock poisoned".to_string())?;
    let now = Utc::now().to_rfc3339();
    if agent.id.trim().is_empty() {
      agent.id = Uuid::new_v4().to_string();
      agent.created_at = now.clone();
      let max_order: i64 = conn
        .query_row("SELECT COALESCE(MAX(sort_order), 0) FROM agents", [], |r| r.get(0))
        .unwrap_or(0);
      agent.sort_order = max_order + 1;

      // Auto-create a dedicated Muse account slot if none assigned
      if agent.muse_account_id.is_none() {
        let acc_id = Uuid::new_v4().to_string();
        let label = format!("Muse ({})", agent.name);
        conn
          .execute(
            "INSERT INTO muse_accounts (id, label, cookie_enc, auth_status, created_at) VALUES (?1, ?2, '', 'unknown', ?3)",
            params![acc_id, label, now],
          )
          .map_err(|e| e.to_string())?;
        agent.muse_account_id = Some(acc_id);
      }
    }

    if agent.is_commander {
      conn
        .execute("UPDATE agents SET is_commander = 0 WHERE id != ?1", params![agent.id])
        .map_err(|e| e.to_string())?;
    }

    conn
      .execute(
        "INSERT INTO agents (id, name, codename, role, division, system_prompt, color, avatar_emoji, avatar_image, is_commander, enabled, sort_order, muse_account_id, fallback_provider_id, message_count, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16)
         ON CONFLICT(id) DO UPDATE SET
           name=excluded.name,
           codename=excluded.codename,
           role=excluded.role,
           division=excluded.division,
           system_prompt=excluded.system_prompt,
           color=excluded.color,
           avatar_emoji=excluded.avatar_emoji,
           avatar_image=excluded.avatar_image,
           is_commander=excluded.is_commander,
           enabled=excluded.enabled,
           sort_order=excluded.sort_order,
           muse_account_id=excluded.muse_account_id,
           fallback_provider_id=excluded.fallback_provider_id",
        params![
          agent.id,
          agent.name,
          agent.codename,
          agent.role,
          agent.division,
          agent.system_prompt,
          agent.color,
          agent.avatar_emoji,
          agent.avatar_image,
          if agent.is_commander { 1 } else { 0 },
          if agent.enabled { 1 } else { 0 },
          agent.sort_order,
          agent.muse_account_id,
          agent.fallback_provider_id,
          agent.message_count,
          if agent.created_at.is_empty() { now } else { agent.created_at.clone() }
        ],
      )
      .map_err(|e| e.to_string())?;
    Ok(agent)
  }

  pub fn delete_agent(&self, agent_id: &str) -> Result<(), String> {
    let conn = self.conn.lock().map_err(|_| "DB lock poisoned".to_string())?;
    conn
      .execute("DELETE FROM agents WHERE id = ?1", params![agent_id])
      .map_err(|e| e.to_string())?;
    // Ensure the top remaining agent is always Commander
    let top_id: Option<String> = conn
      .query_row(
        "SELECT id FROM agents ORDER BY sort_order ASC, created_at ASC LIMIT 1",
        [],
        |r| r.get(0),
      )
      .ok();
    if let Some(tid) = top_id {
      let _ = conn.execute("UPDATE agents SET is_commander = 0", []);
      let _ = conn.execute("UPDATE agents SET is_commander = 1 WHERE id = ?1", params![tid]);
      let _ = conn.execute("UPDATE rooms SET commander_agent_id = ?1", params![tid]);
    }
    Ok(())
  }

  pub fn reorder_agents(&self, ordered_ids: &[String]) -> Result<Vec<Agent>, String> {
    {
      let conn = self.conn.lock().map_err(|_| "DB lock poisoned".to_string())?;
      for (idx, aid) in ordered_ids.iter().enumerate() {
        let is_cmd = if idx == 0 { 1 } else { 0 };
        conn
          .execute(
            "UPDATE agents SET sort_order = ?2, is_commander = ?3 WHERE id = ?1",
            params![aid, idx as i64, is_cmd],
          )
          .map_err(|e| e.to_string())?;
      }
      if let Some(top_id) = ordered_ids.first() {
        let _ = conn.execute(
          "UPDATE rooms SET commander_agent_id = ?1",
          params![top_id],
        );
      }
    }
    self.list_agents()
  }

  pub fn increment_agent_messages(&self, agent_id: &str) -> Result<(), String> {
    let conn = self.conn.lock().map_err(|_| "DB lock poisoned".to_string())?;
    conn
      .execute(
        "UPDATE agents SET message_count = message_count + 1 WHERE id = ?1",
        params![agent_id],
      )
      .map_err(|e| e.to_string())?;
    Ok(())
  }

  // ===== Muse Accounts =====

  pub fn list_muse_accounts(&self) -> Result<Vec<MuseAccountView>, String> {
    let conn = self.conn.lock().map_err(|_| "DB lock poisoned".to_string())?;
    let mut stmt = conn
      .prepare(
        "SELECT id, label, email, cookie_enc, proxy_url, auth_status, quota_text, quota_percent, quota_detail_json, last_checked_at, last_error
         FROM muse_accounts ORDER BY created_at ASC",
      )
      .map_err(|e| e.to_string())?;
    let rows = stmt
      .query_map([], |r| {
        let cookie_enc: String = r.get(3)?;
        let quota_json: Option<String> = r.get(8)?;
        let quota_detail = quota_json.and_then(|s| serde_json::from_str::<QuotaDetail>(&s).ok());
        let qp: Option<i64> = r.get(7)?;
        Ok(MuseAccountView {
          id: r.get(0)?,
          label: r.get(1)?,
          email: r.get(2)?,
          has_cookie: !cookie_enc.trim().is_empty(),
          proxy_url: r.get(4)?,
          auth_status: r.get(5)?,
          quota_text: r.get(6)?,
          quota_percent: qp.and_then(|v| u8::try_from(v).ok()),
          quota_detail,
          last_checked_at: r.get(9)?,
          last_error: r.get(10)?,
        })
      })
      .map_err(|e| e.to_string())?;

    let mut out = Vec::new();
    for item in rows {
      out.push(item.map_err(|e| e.to_string())?);
    }
    Ok(out)
  }

  pub fn get_muse_account_secret(&self, account_id: &str) -> Result<Option<MuseAccountSecret>, String> {
    let conn = self.conn.lock().map_err(|_| "DB lock poisoned".to_string())?;
    let mut stmt = conn
      .prepare("SELECT id, label, cookie_enc, proxy_url FROM muse_accounts WHERE id = ?1")
      .map_err(|e| e.to_string())?;
    let res = stmt.query_row(params![account_id], |r| {
      Ok((
        r.get::<_, String>(0)?,
        r.get::<_, String>(1)?,
        r.get::<_, String>(2)?,
        r.get::<_, Option<String>>(3)?,
      ))
    });
    match res {
      Ok((id, label, cookie_enc, proxy_url)) => {
        let cookie_header = decrypt_secret(&cookie_enc)?;
        Ok(Some(MuseAccountSecret {
          id,
          label,
          cookie_header,
          proxy_url,
        }))
      }
      Err(rusqlite::Error::QueryReturnedNoRows) => Ok(None),
      Err(e) => Err(e.to_string()),
    }
  }

  pub fn upsert_muse_account(
    &self,
    id: Option<String>,
    label: String,
    raw_cookie: Option<String>,
    proxy_url: Option<String>,
  ) -> Result<MuseAccountView, String> {
    let conn = self.conn.lock().map_err(|_| "DB lock poisoned".to_string())?;
    let now = Utc::now().to_rfc3339();
    let acc_id = id
      .filter(|s| !s.trim().is_empty())
      .unwrap_or_else(|| Uuid::new_v4().to_string());
    let clean_proxy = proxy_url.and_then(|p| {
      let t = p.trim().to_string();
      if t.is_empty() { None } else { Some(t) }
    });

    let exists: bool = conn
      .query_row(
        "SELECT COUNT(*) FROM muse_accounts WHERE id = ?1",
        params![acc_id],
        |r| r.get::<_, i64>(0),
      )
      .unwrap_or(0)
      > 0;

    if exists {
      if let Some(cookie_input) = raw_cookie {
        let normalized = normalize_cookie_input(&cookie_input);
        let enc = encrypt_secret(&normalized)?;
        conn
          .execute(
            "UPDATE muse_accounts SET label = ?2, cookie_enc = ?3, proxy_url = ?4, auth_status = CASE WHEN ?3 = '' THEN 'unknown' ELSE auth_status END WHERE id = ?1",
            params![acc_id, label, enc, clean_proxy],
          )
          .map_err(|e| e.to_string())?;
      } else {
        conn
          .execute(
            "UPDATE muse_accounts SET label = ?2, proxy_url = ?3 WHERE id = ?1",
            params![acc_id, label, clean_proxy],
          )
          .map_err(|e| e.to_string())?;
      }
    } else {
      let normalized = raw_cookie
        .map(|c| normalize_cookie_input(&c))
        .unwrap_or_default();
      let enc = encrypt_secret(&normalized)?;
      conn
        .execute(
          "INSERT INTO muse_accounts (id, label, cookie_enc, proxy_url, auth_status, created_at) VALUES (?1, ?2, ?3, ?4, 'unknown', ?5)",
          params![acc_id, label, enc, clean_proxy, now],
        )
        .map_err(|e| e.to_string())?;
    }

    drop(conn);
    self
      .list_muse_accounts()?
      .into_iter()
      .find(|a| a.id == acc_id)
      .ok_or_else(|| "Account not found after upsert".to_string())
  }

  pub fn update_muse_account_status(
    &self,
    account_id: &str,
    auth_status: &str,
    email: Option<String>,
    quota_text: Option<String>,
    quota_percent: Option<u8>,
    quota_detail: Option<QuotaDetail>,
    last_error: Option<String>,
  ) -> Result<(), String> {
    let conn = self.conn.lock().map_err(|_| "DB lock poisoned".to_string())?;
    let now = Utc::now().to_rfc3339();
    let detail_json = quota_detail.and_then(|d| serde_json::to_string(&d).ok());
    conn
      .execute(
        "UPDATE muse_accounts
         SET auth_status = ?2,
             email = COALESCE(?3, email),
             quota_text = COALESCE(?4, quota_text),
             quota_percent = COALESCE(?5, quota_percent),
             quota_detail_json = COALESCE(?6, quota_detail_json),
             last_checked_at = ?7,
             last_error = ?8
         WHERE id = ?1",
        params![
          account_id,
          auth_status,
          email,
          quota_text,
          quota_percent.map(i64::from),
          detail_json,
          now,
          last_error
        ],
      )
      .map_err(|e| e.to_string())?;
    Ok(())
  }

  pub fn delete_muse_account(&self, account_id: &str) -> Result<(), String> {
    let conn = self.conn.lock().map_err(|_| "DB lock poisoned".to_string())?;
    conn
      .execute("DELETE FROM muse_accounts WHERE id = ?1", params![account_id])
      .map_err(|e| e.to_string())?;
    Ok(())
  }

  // ===== Fallback Providers =====

  pub fn list_fallback_providers(&self) -> Result<Vec<FallbackProviderView>, String> {
    let conn = self.conn.lock().map_err(|_| "DB lock poisoned".to_string())?;
    let mut stmt = conn
      .prepare(
        "SELECT id, name, kind, base_url, model, api_key_enc, is_default, enabled
         FROM fallback_providers ORDER BY is_default DESC, created_at ASC",
      )
      .map_err(|e| e.to_string())?;
    let rows = stmt
      .query_map([], |r| {
        let key_enc: String = r.get(5)?;
        Ok(FallbackProviderView {
          id: r.get(0)?,
          name: r.get(1)?,
          kind: r.get(2)?,
          base_url: r.get(3)?,
          model: r.get(4)?,
          has_api_key: !key_enc.trim().is_empty(),
          is_default: r.get::<_, i64>(6)? != 0,
          enabled: r.get::<_, i64>(7)? != 0,
        })
      })
      .map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    for item in rows {
      out.push(item.map_err(|e| e.to_string())?);
    }
    Ok(out)
  }

  pub fn get_fallback_provider_secret(
    &self,
    provider_id: Option<&str>,
  ) -> Result<Option<FallbackProviderSecret>, String> {
    let conn = self.conn.lock().map_err(|_| "DB lock poisoned".to_string())?;
    let row = if let Some(pid) = provider_id {
      conn.query_row(
        "SELECT id, name, kind, base_url, model, api_key_enc, is_default, enabled
         FROM fallback_providers WHERE id = ?1 AND enabled = 1",
        params![pid],
        |r| {
          Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, String>(2)?,
            r.get::<_, String>(3)?,
            r.get::<_, String>(4)?,
            r.get::<_, String>(5)?,
            r.get::<_, i64>(6)? != 0,
            r.get::<_, i64>(7)? != 0,
          ))
        },
      )
    } else {
      conn.query_row(
        "SELECT id, name, kind, base_url, model, api_key_enc, is_default, enabled
         FROM fallback_providers WHERE enabled = 1 ORDER BY is_default DESC, created_at ASC LIMIT 1",
        [],
        |r| {
          Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, String>(2)?,
            r.get::<_, String>(3)?,
            r.get::<_, String>(4)?,
            r.get::<_, String>(5)?,
            r.get::<_, i64>(6)? != 0,
            r.get::<_, i64>(7)? != 0,
          ))
        },
      )
    };

    match row {
      Ok((id, name, kind, base_url, model, key_enc, is_default, enabled)) => {
        let api_key = decrypt_secret(&key_enc)?;
        Ok(Some(FallbackProviderSecret {
          id,
          name,
          kind,
          base_url,
          model,
          api_key,
          is_default,
          enabled,
        }))
      }
      Err(rusqlite::Error::QueryReturnedNoRows) => Ok(None),
      Err(e) => Err(e.to_string()),
    }
  }

  pub fn upsert_fallback_provider(
    &self,
    id: Option<String>,
    name: String,
    kind: String,
    base_url: String,
    model: String,
    api_key: Option<String>,
    is_default: bool,
    enabled: bool,
  ) -> Result<FallbackProviderView, String> {
    let conn = self.conn.lock().map_err(|_| "DB lock poisoned".to_string())?;
    let now = Utc::now().to_rfc3339();
    let pid = id
      .filter(|s| !s.trim().is_empty())
      .unwrap_or_else(|| Uuid::new_v4().to_string());

    if is_default {
      conn
        .execute("UPDATE fallback_providers SET is_default = 0 WHERE id != ?1", params![pid])
        .map_err(|e| e.to_string())?;
    }

    let exists: bool = conn
      .query_row(
        "SELECT COUNT(*) FROM fallback_providers WHERE id = ?1",
        params![pid],
        |r| r.get::<_, i64>(0),
      )
      .unwrap_or(0)
      > 0;

    if exists {
      if let Some(raw_key) = api_key {
        let enc = encrypt_secret(raw_key.trim())?;
        conn
          .execute(
            "UPDATE fallback_providers SET name=?2, kind=?3, base_url=?4, model=?5, api_key_enc=?6, is_default=?7, enabled=?8 WHERE id=?1",
            params![
              pid,
              name,
              kind,
              base_url,
              model,
              enc,
              if is_default { 1 } else { 0 },
              if enabled { 1 } else { 0 }
            ],
          )
          .map_err(|e| e.to_string())?;
      } else {
        conn
          .execute(
            "UPDATE fallback_providers SET name=?2, kind=?3, base_url=?4, model=?5, is_default=?6, enabled=?7 WHERE id=?1",
            params![
              pid,
              name,
              kind,
              base_url,
              model,
              if is_default { 1 } else { 0 },
              if enabled { 1 } else { 0 }
            ],
          )
          .map_err(|e| e.to_string())?;
      }
    } else {
      let enc = encrypt_secret(api_key.as_deref().unwrap_or("").trim())?;
      conn
        .execute(
          "INSERT INTO fallback_providers (id, name, kind, base_url, model, api_key_enc, is_default, enabled, created_at)
           VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
          params![
            pid,
            name,
            kind,
            base_url,
            model,
            enc,
            if is_default { 1 } else { 0 },
            if enabled { 1 } else { 0 },
            now
          ],
        )
        .map_err(|e| e.to_string())?;
    }

    drop(conn);
    self
      .list_fallback_providers()?
      .into_iter()
      .find(|p| p.id == pid)
      .ok_or_else(|| "Fallback provider not found after upsert".to_string())
  }

  pub fn delete_fallback_provider(&self, id: &str) -> Result<(), String> {
    let conn = self.conn.lock().map_err(|_| "DB lock poisoned".to_string())?;
    conn
      .execute("DELETE FROM fallback_providers WHERE id = ?1", params![id])
      .map_err(|e| e.to_string())?;
    Ok(())
  }

  // ===== Rooms & Messages =====

  pub fn list_rooms(&self) -> Result<Vec<Room>, String> {
    let conn = self.conn.lock().map_err(|_| "DB lock poisoned".to_string())?;
    let mut stmt = conn
      .prepare(
        "SELECT id, name, topic, mode, commander_agent_id, max_rounds, shared_context, created_at, updated_at
         FROM rooms ORDER BY updated_at DESC",
      )
      .map_err(|e| e.to_string())?;
    let rows = stmt
      .query_map([], |r| {
        Ok(Room {
          id: r.get(0)?,
          name: r.get(1)?,
          topic: r.get(2)?,
          mode: r.get(3)?,
          commander_agent_id: r.get(4)?,
          max_rounds: r.get(5)?,
          shared_context: r.get(6)?,
          created_at: r.get(7)?,
          updated_at: r.get(8)?,
        })
      })
      .map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    for item in rows {
      out.push(item.map_err(|e| e.to_string())?);
    }
    Ok(out)
  }

  pub fn upsert_room(&self, mut room: Room) -> Result<Room, String> {
    let conn = self.conn.lock().map_err(|_| "DB lock poisoned".to_string())?;
    let now = Utc::now().to_rfc3339();
    if room.id.trim().is_empty() {
      room.id = Uuid::new_v4().to_string();
      room.created_at = now.clone();
    }
    room.updated_at = now.clone();
    conn
      .execute(
        "INSERT INTO rooms (id, name, topic, mode, commander_agent_id, max_rounds, shared_context, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
         ON CONFLICT(id) DO UPDATE SET
           name=excluded.name,
           topic=excluded.topic,
           mode=excluded.mode,
           commander_agent_id=excluded.commander_agent_id,
           max_rounds=excluded.max_rounds,
           shared_context=excluded.shared_context,
           updated_at=excluded.updated_at",
        params![
          room.id,
          room.name,
          room.topic,
          room.mode,
          room.commander_agent_id,
          room.max_rounds,
          room.shared_context,
          if room.created_at.is_empty() { now.clone() } else { room.created_at.clone() },
          room.updated_at
        ],
      )
      .map_err(|e| e.to_string())?;
    Ok(room)
  }

  pub fn delete_room(&self, room_id: &str) -> Result<(), String> {
    let conn = self.conn.lock().map_err(|_| "DB lock poisoned".to_string())?;
    conn
      .execute("DELETE FROM rooms WHERE id = ?1", params![room_id])
      .map_err(|e| e.to_string())?;
    Ok(())
  }

  pub fn list_messages(&self, room_id: &str, limit: i64) -> Result<Vec<ChatMessage>, String> {
    let conn = self.conn.lock().map_err(|_| "DB lock poisoned".to_string())?;
    let mut stmt = conn
      .prepare(
        "SELECT id, room_id, sender_type, agent_id, agent_name, agent_role, agent_color, content, provider_used, round_num, mode, latency_ms, receipts_json, created_at
         FROM (
           SELECT * FROM messages WHERE room_id = ?1 ORDER BY created_at DESC LIMIT ?2
         ) ORDER BY created_at ASC",
      )
      .map_err(|e| e.to_string())?;
    let rows = stmt
      .query_map(params![room_id, limit], |r| {
        let receipts_raw: String = r.get(12).unwrap_or_else(|_| "[]".to_string());
        let receipts = serde_json::from_str::<Vec<String>>(&receipts_raw).unwrap_or_default();
        Ok(ChatMessage {
          id: r.get(0)?,
          room_id: r.get(1)?,
          sender_type: r.get(2)?,
          agent_id: r.get(3)?,
          agent_name: r.get(4)?,
          agent_role: r.get(5)?,
          agent_color: r.get(6)?,
          content: r.get(7)?,
          provider_used: r.get(8)?,
          round_num: r.get(9)?,
          mode: r.get(10)?,
          latency_ms: r.get(11)?,
          receipts,
          created_at: r.get(13)?,
        })
      })
      .map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    for item in rows {
      out.push(item.map_err(|e| e.to_string())?);
    }
    Ok(out)
  }

  pub fn insert_message(&self, msg: &ChatMessage) -> Result<(), String> {
    let conn = self.conn.lock().map_err(|_| "DB lock poisoned".to_string())?;
    let receipts_json = serde_json::to_string(&msg.receipts).unwrap_or_else(|_| "[]".to_string());
    conn
      .execute(
        "INSERT INTO messages (id, room_id, sender_type, agent_id, agent_name, agent_role, agent_color, content, provider_used, round_num, mode, latency_ms, receipts_json, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)",
        params![
          msg.id,
          msg.room_id,
          msg.sender_type,
          msg.agent_id,
          msg.agent_name,
          msg.agent_role,
          msg.agent_color,
          msg.content,
          msg.provider_used,
          msg.round_num,
          msg.mode,
          msg.latency_ms,
          receipts_json,
          msg.created_at
        ],
      )
      .map_err(|e| e.to_string())?;
    let _ = conn.execute(
      "UPDATE rooms SET updated_at = ?2 WHERE id = ?1",
      params![msg.room_id, msg.created_at],
    );
    Ok(())
  }

  pub fn update_message_receipts(
    &self,
    message_id: &str,
    emoji: &str,
    toggle: bool,
  ) -> Result<Vec<String>, String> {
    let conn = self.conn.lock().map_err(|_| "DB lock poisoned".to_string())?;
    let raw: String = conn
      .query_row(
        "SELECT receipts_json FROM messages WHERE id = ?1",
        params![message_id],
        |r| r.get(0),
      )
      .unwrap_or_else(|_| "[]".to_string());
    let mut receipts = serde_json::from_str::<Vec<String>>(&raw).unwrap_or_default();
    if let Some(pos) = receipts.iter().position(|r| r == emoji) {
      if toggle {
        receipts.remove(pos);
      }
    } else {
      receipts.push(emoji.to_string());
    }
    let next_json = serde_json::to_string(&receipts).unwrap_or_else(|_| "[]".to_string());
    conn
      .execute(
        "UPDATE messages SET receipts_json = ?2 WHERE id = ?1",
        params![message_id, next_json],
      )
      .map_err(|e| e.to_string())?;
    Ok(receipts)
  }

  pub fn update_message_content(
    &self,
    message_id: &str,
    content: &str,
    provider_used: Option<&str>,
    latency_ms: Option<i64>,
  ) -> Result<(), String> {
    let conn = self.conn.lock().map_err(|_| "DB lock poisoned".to_string())?;
    conn
      .execute(
        "UPDATE messages SET content = ?2, provider_used = COALESCE(?3, provider_used), latency_ms = COALESCE(?4, latency_ms) WHERE id = ?1",
        params![message_id, content, provider_used, latency_ms],
      )
      .map_err(|e| e.to_string())?;
    Ok(())
  }

  pub fn clear_room_messages(&self, room_id: &str) -> Result<(), String> {
    let conn = self.conn.lock().map_err(|_| "DB lock poisoned".to_string())?;
    conn
      .execute("DELETE FROM messages WHERE room_id = ?1", params![room_id])
      .map_err(|e| e.to_string())?;
    Ok(())
  }

  // ===== Shared Notes =====

  pub fn list_notes(&self) -> Result<Vec<SharedNote>, String> {
    let conn = self.conn.lock().map_err(|_| "DB lock poisoned".to_string())?;
    let mut stmt = conn
      .prepare(
        "SELECT id, room_id, title, content, tags, pinned, created_at, updated_at
         FROM shared_notes ORDER BY pinned DESC, updated_at DESC",
      )
      .map_err(|e| e.to_string())?;
    let rows = stmt
      .query_map([], |r| {
        Ok(SharedNote {
          id: r.get(0)?,
          room_id: r.get(1)?,
          title: r.get(2)?,
          content: r.get(3)?,
          tags: r.get(4)?,
          pinned: r.get::<_, i64>(5)? != 0,
          created_at: r.get(6)?,
          updated_at: r.get(7)?,
        })
      })
      .map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    for item in rows {
      out.push(item.map_err(|e| e.to_string())?);
    }
    Ok(out)
  }

  pub fn upsert_note(&self, mut note: SharedNote) -> Result<SharedNote, String> {
    let conn = self.conn.lock().map_err(|_| "DB lock poisoned".to_string())?;
    let now = Utc::now().to_rfc3339();
    if note.id.trim().is_empty() {
      note.id = Uuid::new_v4().to_string();
      note.created_at = now.clone();
    }
    note.updated_at = now.clone();
    conn
      .execute(
        "INSERT INTO shared_notes (id, room_id, title, content, tags, pinned, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
         ON CONFLICT(id) DO UPDATE SET
           room_id=excluded.room_id,
           title=excluded.title,
           content=excluded.content,
           tags=excluded.tags,
           pinned=excluded.pinned,
           updated_at=excluded.updated_at",
        params![
          note.id,
          note.room_id,
          note.title,
          note.content,
          note.tags,
          if note.pinned { 1 } else { 0 },
          if note.created_at.is_empty() { now } else { note.created_at.clone() },
          note.updated_at
        ],
      )
      .map_err(|e| e.to_string())?;
    Ok(note)
  }

  pub fn delete_note(&self, id: &str) -> Result<(), String> {
    let conn = self.conn.lock().map_err(|_| "DB lock poisoned".to_string())?;
    conn
      .execute("DELETE FROM shared_notes WHERE id = ?1", params![id])
      .map_err(|e| e.to_string())?;
    Ok(())
  }

  // ===== Settings =====

  pub fn get_settings(&self) -> Result<AppSettings, String> {
    let conn = self.conn.lock().map_err(|_| "DB lock poisoned".to_string())?;
    let raw: Option<String> = conn
      .query_row("SELECT value FROM settings WHERE key = 'app_settings'", [], |r| r.get(0))
      .ok();
    Ok(raw
      .and_then(|s| serde_json::from_str::<AppSettings>(&s).ok())
      .unwrap_or_default())
  }

  pub fn save_settings(&self, settings: &AppSettings) -> Result<(), String> {
    let conn = self.conn.lock().map_err(|_| "DB lock poisoned".to_string())?;
    let json = serde_json::to_string(settings).map_err(|e| e.to_string())?;
    conn
      .execute(
        "INSERT OR REPLACE INTO settings (key, value) VALUES ('app_settings', ?1)",
        params![json],
      )
      .map_err(|e| e.to_string())?;
    Ok(())
  }

  pub fn insert_killua_log(&self, log: &KilluaWorkLog) -> Result<(), String> {
    let conn = self.conn.lock().map_err(|_| "DB lock poisoned".to_string())?;
    conn
      .execute(
        "INSERT INTO killua_work_logs (id, room_id, room_name, mode, prompt, agents_used, summary, status, muse_thread_url, sync_error, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
        params![
          log.id,
          log.room_id,
          log.room_name,
          log.mode,
          log.prompt,
          log.agents_used,
          log.summary,
          log.status,
          log.muse_thread_url,
          log.sync_error,
          log.created_at
        ],
      )
      .map_err(|e| e.to_string())?;
    Ok(())
  }

  pub fn update_killua_log_sync(
    &self,
    log_id: &str,
    status: &str,
    muse_thread_url: Option<String>,
    sync_error: Option<String>,
  ) -> Result<Option<KilluaWorkLog>, String> {
    {
      let conn = self.conn.lock().map_err(|_| "DB lock poisoned".to_string())?;
      conn
        .execute(
          "UPDATE killua_work_logs
           SET status = ?2,
               muse_thread_url = COALESCE(?3, muse_thread_url),
               sync_error = ?4
           WHERE id = ?1",
          params![log_id, status, muse_thread_url, sync_error],
        )
        .map_err(|e| e.to_string())?;
    }
    self.get_killua_log(log_id)
  }

  pub fn get_killua_log(&self, log_id: &str) -> Result<Option<KilluaWorkLog>, String> {
    let conn = self.conn.lock().map_err(|_| "DB lock poisoned".to_string())?;
    let mut stmt = conn
      .prepare(
        "SELECT id, room_id, room_name, mode, prompt, agents_used, summary, status, muse_thread_url, sync_error, created_at
         FROM killua_work_logs WHERE id = ?1",
      )
      .map_err(|e| e.to_string())?;
    let res = stmt.query_row(params![log_id], |r| {
      Ok(KilluaWorkLog {
        id: r.get(0)?,
        room_id: r.get(1)?,
        room_name: r.get(2)?,
        mode: r.get(3)?,
        prompt: r.get(4)?,
        agents_used: r.get(5)?,
        summary: r.get(6)?,
        status: r.get(7)?,
        muse_thread_url: r.get(8)?,
        sync_error: r.get(9)?,
        created_at: r.get(10)?,
      })
    });
    match res {
      Ok(item) => Ok(Some(item)),
      Err(rusqlite::Error::QueryReturnedNoRows) => Ok(None),
      Err(e) => Err(e.to_string()),
    }
  }

  pub fn list_killua_logs(&self, limit: i64) -> Result<Vec<KilluaWorkLog>, String> {
    let conn = self.conn.lock().map_err(|_| "DB lock poisoned".to_string())?;
    let mut stmt = conn
      .prepare(
        "SELECT id, room_id, room_name, mode, prompt, agents_used, summary, status, muse_thread_url, sync_error, created_at
         FROM killua_work_logs ORDER BY created_at DESC LIMIT ?1",
      )
      .map_err(|e| e.to_string())?;
    let rows = stmt
      .query_map(params![limit], |r| {
        Ok(KilluaWorkLog {
          id: r.get(0)?,
          room_id: r.get(1)?,
          room_name: r.get(2)?,
          mode: r.get(3)?,
          prompt: r.get(4)?,
          agents_used: r.get(5)?,
          summary: r.get(6)?,
          status: r.get(7)?,
          muse_thread_url: r.get(8)?,
          sync_error: r.get(9)?,
          created_at: r.get(10)?,
        })
      })
      .map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    for row in rows {
      out.push(row.map_err(|e| e.to_string())?);
    }
    Ok(out)
  }

  pub fn clear_killua_logs(&self) -> Result<(), String> {
    let conn = self.conn.lock().map_err(|_| "DB lock poisoned".to_string())?;
    conn
      .execute("DELETE FROM killua_work_logs", [])
      .map_err(|e| e.to_string())?;
    Ok(())
  }

  pub fn list_watch_reports(&self, limit: i64) -> Result<Vec<WatchReport>, String> {
    let conn = self.conn.lock().map_err(|_| "DB lock poisoned".to_string())?;
    let mut stmt = conn
      .prepare(
        "SELECT id, platform, video_id, url, title, duration_secs, width, height, views, likes, comments_count, has_audio, frames_verified, agent_1_name, agent_1_notes, agent_2_name, agent_2_notes, verdict, check_count, last_checked_at, created_at
         FROM watch_reports ORDER BY last_checked_at DESC LIMIT ?1",
      )
      .map_err(|e| e.to_string())?;
    let rows = stmt
      .query_map(params![limit], |r| {
        Ok(WatchReport {
          id: r.get(0)?,
          platform: r.get(1)?,
          video_id: r.get(2)?,
          url: r.get(3)?,
          title: r.get(4)?,
          duration_secs: r.get(5)?,
          width: r.get(6)?,
          height: r.get(7)?,
          views: r.get(8)?,
          likes: r.get(9)?,
          comments_count: r.get(10)?,
          has_audio: r.get::<_, i64>(11)? != 0,
          frames_verified: r.get::<_, i64>(12)? != 0,
          agent_1_name: r.get(13)?,
          agent_1_notes: r.get(14)?,
          agent_2_name: r.get(15)?,
          agent_2_notes: r.get(16)?,
          verdict: r.get(17)?,
          check_count: r.get(18)?,
          last_checked_at: r.get(19)?,
          created_at: r.get(20)?,
        })
      })
      .map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    for row in rows {
      out.push(row.map_err(|e| e.to_string())?);
    }
    Ok(out)
  }

  pub fn upsert_watch_report(&self, report: &WatchReport) -> Result<WatchReport, String> {
    let conn = self.conn.lock().map_err(|_| "DB lock poisoned".to_string())?;
    conn
      .execute(
        "INSERT INTO watch_reports (id, platform, video_id, url, title, duration_secs, width, height, views, likes, comments_count, has_audio, frames_verified, agent_1_name, agent_1_notes, agent_2_name, agent_2_notes, verdict, check_count, last_checked_at, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19, ?20, ?21)
         ON CONFLICT(id) DO UPDATE SET
           url=excluded.url,
           title=excluded.title,
           duration_secs=excluded.duration_secs,
           width=excluded.width,
           height=excluded.height,
           views=excluded.views,
           likes=excluded.likes,
           comments_count=excluded.comments_count,
           has_audio=excluded.has_audio,
           frames_verified=excluded.frames_verified,
           agent_1_name=excluded.agent_1_name,
           agent_1_notes=excluded.agent_1_notes,
           agent_2_name=excluded.agent_2_name,
           agent_2_notes=excluded.agent_2_notes,
           verdict=excluded.verdict,
           check_count=excluded.check_count,
           last_checked_at=excluded.last_checked_at",
        params![
          report.id,
          report.platform,
          report.video_id,
          report.url,
          report.title,
          report.duration_secs,
          report.width,
          report.height,
          report.views,
          report.likes,
          report.comments_count,
          if report.has_audio { 1 } else { 0 },
          if report.frames_verified { 1 } else { 0 },
          report.agent_1_name,
          report.agent_1_notes,
          report.agent_2_name,
          report.agent_2_notes,
          report.verdict,
          report.check_count,
          report.last_checked_at,
          report.created_at,
        ],
      )
      .map_err(|e| e.to_string())?;
    Ok(report.clone())
  }

  pub fn clear_watch_reports(&self) -> Result<(), String> {
    let conn = self.conn.lock().map_err(|_| "DB lock poisoned".to_string())?;
    conn
      .execute("DELETE FROM watch_reports", [])
      .map_err(|e| e.to_string())?;
    Ok(())
  }

  pub fn export_sync_bundle(
    &self,
    source: &str,
    authoritative: bool,
    include_secrets: bool,
  ) -> Result<HubSyncBundle, String> {
    let agents = self.list_agents()?;
    let rooms = self.list_rooms()?;
    let notes = self.list_notes()?;
    let killua_logs = self.list_killua_logs(200)?;
    let watch_reports = self.list_watch_reports(200)?;
    let settings = self.get_settings()?;

    let mut messages = Vec::new();
    for r in &rooms {
      if let Ok(mut room_msgs) = self.list_messages(&r.id, 300) {
        messages.append(&mut room_msgs);
      }
    }

    let muse_accounts = {
      let conn = self.conn.lock().map_err(|_| "DB lock poisoned".to_string())?;
      let mut stmt = conn
        .prepare(
          "SELECT id, label, email, cookie_enc, proxy_url, auth_status, quota_text, quota_percent, quota_detail_json, last_checked_at, last_error, created_at FROM muse_accounts ORDER BY created_at ASC",
        )
        .map_err(|e| e.to_string())?;
      let rows = stmt
        .query_map([], |r| {
          Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, Option<String>>(2)?,
            r.get::<_, String>(3)?,
            r.get::<_, Option<String>>(4)?,
            r.get::<_, String>(5)?,
            r.get::<_, Option<String>>(6)?,
            r.get::<_, Option<i64>>(7)?,
            r.get::<_, Option<String>>(8)?,
            r.get::<_, Option<String>>(9)?,
            r.get::<_, Option<String>>(10)?,
            r.get::<_, String>(11)?,
          ))
        })
        .map_err(|e| e.to_string())?;
      let mut out = Vec::new();
      for row in rows {
        let (
          id,
          label,
          email,
          cookie_enc,
          proxy_url,
          auth_status,
          quota_text,
          quota_percent,
          quota_detail_json,
          last_checked_at,
          last_error,
          created_at,
        ) = row.map_err(|e| e.to_string())?;
        let cookie_header = if include_secrets {
          decrypt_secret(&cookie_enc).unwrap_or_default()
        } else {
          String::new()
        };
        out.push(SyncMuseAccount {
          id,
          label,
          email,
          cookie_header,
          proxy_url,
          auth_status,
          quota_text,
          quota_percent,
          quota_detail_json,
          last_checked_at,
          last_error,
          created_at,
        });
      }
      out
    };

    let fallback_providers = {
      let conn = self.conn.lock().map_err(|_| "DB lock poisoned".to_string())?;
      let mut stmt = conn
        .prepare(
          "SELECT id, name, kind, base_url, model, api_key_enc, is_default, enabled, created_at FROM fallback_providers ORDER BY created_at ASC",
        )
        .map_err(|e| e.to_string())?;
      let rows = stmt
        .query_map([], |r| {
          Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, String>(2)?,
            r.get::<_, String>(3)?,
            r.get::<_, String>(4)?,
            r.get::<_, String>(5)?,
            r.get::<_, i64>(6)? != 0,
            r.get::<_, i64>(7)? != 0,
            r.get::<_, String>(8)?,
          ))
        })
        .map_err(|e| e.to_string())?;
      let mut out = Vec::new();
      for row in rows {
        let (id, name, kind, base_url, model, key_enc, is_default, enabled, created_at) =
          row.map_err(|e| e.to_string())?;
        let api_key = if include_secrets {
          decrypt_secret(&key_enc).unwrap_or_default()
        } else {
          String::new()
        };
        out.push(SyncFallbackProvider {
          id,
          name,
          kind,
          base_url,
          model,
          api_key,
          is_default,
          enabled,
          created_at,
        });
      }
      out
    };

    Ok(HubSyncBundle {
      version: 1,
      source: source.to_string(),
      exported_at: Utc::now().to_rfc3339(),
      authoritative,
      agents,
      muse_accounts,
      fallback_providers,
      rooms,
      messages,
      notes,
      killua_logs,
      watch_reports,
      settings,
    })
  }

  pub fn merge_sync_bundle(&self, bundle: HubSyncBundle) -> Result<SyncMergeStats, String> {
    let mut accounts_synced = 0usize;
    let mut agents_synced = 0usize;
    let mut rooms_synced = 0usize;
    let mut messages_added = 0usize;
    let mut notes_synced = 0usize;
    let mut logs_synced = 0usize;
    let mut watch_reports_synced = 0usize;

    {
      let mut conn = self.conn.lock().map_err(|_| "DB lock poisoned".to_string())?;
      let tx = conn.transaction().map_err(|e| e.to_string())?;

      for acc in &bundle.muse_accounts {
        let cookie_enc = if acc.cookie_header.trim().is_empty() {
          String::new()
        } else {
          encrypt_secret(&acc.cookie_header)?
        };
        tx.execute(
          "INSERT INTO muse_accounts (id, label, email, cookie_enc, proxy_url, auth_status, quota_text, quota_percent, quota_detail_json, last_checked_at, last_error, created_at)
           VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)
           ON CONFLICT(id) DO UPDATE SET
             label=excluded.label,
             email=COALESCE(excluded.email, muse_accounts.email),
             cookie_enc=CASE WHEN excluded.cookie_enc != '' THEN excluded.cookie_enc ELSE muse_accounts.cookie_enc END,
             proxy_url=excluded.proxy_url,
             auth_status=CASE WHEN excluded.auth_status != 'unknown' THEN excluded.auth_status ELSE muse_accounts.auth_status END,
             quota_text=COALESCE(excluded.quota_text, muse_accounts.quota_text),
             quota_percent=COALESCE(excluded.quota_percent, muse_accounts.quota_percent),
             quota_detail_json=COALESCE(excluded.quota_detail_json, muse_accounts.quota_detail_json),
             last_checked_at=COALESCE(excluded.last_checked_at, muse_accounts.last_checked_at),
             last_error=excluded.last_error",
          params![
            acc.id,
            acc.label,
            acc.email,
            cookie_enc,
            acc.proxy_url,
            acc.auth_status,
            acc.quota_text,
            acc.quota_percent,
            acc.quota_detail_json,
            acc.last_checked_at,
            acc.last_error,
            acc.created_at,
          ],
        )
        .map_err(|e| e.to_string())?;
        accounts_synced += 1;
      }

      for fb in &bundle.fallback_providers {
        let key_enc = if fb.api_key.trim().is_empty() {
          String::new()
        } else {
          encrypt_secret(&fb.api_key)?
        };
        tx.execute(
          "INSERT INTO fallback_providers (id, name, kind, base_url, model, api_key_enc, is_default, enabled, created_at)
           VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
           ON CONFLICT(id) DO UPDATE SET
             name=excluded.name,
             kind=excluded.kind,
             base_url=excluded.base_url,
             model=excluded.model,
             api_key_enc=CASE WHEN excluded.api_key_enc != '' THEN excluded.api_key_enc ELSE fallback_providers.api_key_enc END,
             is_default=excluded.is_default,
             enabled=excluded.enabled",
          params![
            fb.id,
            fb.name,
            fb.kind,
            fb.base_url,
            fb.model,
            key_enc,
            if fb.is_default { 1 } else { 0 },
            if fb.enabled { 1 } else { 0 },
            fb.created_at,
          ],
        )
        .map_err(|e| e.to_string())?;
      }

      for ag in &bundle.agents {
        if bundle.authoritative {
          tx.execute(
            "INSERT INTO agents (id, name, codename, role, division, system_prompt, color, avatar_emoji, avatar_image, is_commander, enabled, sort_order, muse_account_id, fallback_provider_id, message_count, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16)
             ON CONFLICT(id) DO UPDATE SET
               name=excluded.name,
               codename=excluded.codename,
               role=excluded.role,
               division=excluded.division,
               system_prompt=excluded.system_prompt,
               color=excluded.color,
               avatar_emoji=excluded.avatar_emoji,
               avatar_image=excluded.avatar_image,
               is_commander=excluded.is_commander,
               enabled=excluded.enabled,
               sort_order=excluded.sort_order,
               muse_account_id=excluded.muse_account_id,
               fallback_provider_id=excluded.fallback_provider_id,
               message_count=MAX(agents.message_count, excluded.message_count)",
            params![
              ag.id,
              ag.name,
              ag.codename,
              ag.role,
              ag.division,
              ag.system_prompt,
              ag.color,
              ag.avatar_emoji,
              ag.avatar_image,
              if ag.is_commander { 1 } else { 0 },
              if ag.enabled { 1 } else { 0 },
              ag.sort_order,
              ag.muse_account_id,
              ag.fallback_provider_id,
              ag.message_count,
              ag.created_at,
            ],
          )
          .map_err(|e| e.to_string())?;
          agents_synced += 1;
        } else {
          let changed = tx
            .execute(
              "INSERT OR IGNORE INTO agents (id, name, codename, role, division, system_prompt, color, avatar_emoji, avatar_image, is_commander, enabled, sort_order, muse_account_id, fallback_provider_id, message_count, created_at)
               VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16)",
              params![
                ag.id,
                ag.name,
                ag.codename,
                ag.role,
                ag.division,
                ag.system_prompt,
                ag.color,
                ag.avatar_emoji,
                ag.avatar_image,
                if ag.is_commander { 1 } else { 0 },
                if ag.enabled { 1 } else { 0 },
                ag.sort_order,
                ag.muse_account_id,
                ag.fallback_provider_id,
                ag.message_count,
                ag.created_at,
              ],
            )
            .map_err(|e| e.to_string())?;
          agents_synced += changed;
        }
      }

      if bundle.authoritative && !bundle.agents.is_empty() {
        let keep_ids: std::collections::HashSet<&str> =
          bundle.agents.iter().map(|a| a.id.as_str()).collect();
        let existing_ids: Vec<String> = {
          let mut st = tx.prepare("SELECT id FROM agents").map_err(|e| e.to_string())?;
          let rows = st
            .query_map([], |r| r.get::<_, String>(0))
            .map_err(|e| e.to_string())?;
          rows.filter_map(Result::ok).collect()
        };
        for old_id in existing_ids {
          if !keep_ids.contains(old_id.as_str()) {
            let _ = tx.execute("DELETE FROM agents WHERE id = ?1", params![old_id]);
          }
        }
      }

      for r in &bundle.rooms {
        if bundle.authoritative {
          let dup_ids: Vec<String> = {
            let mut st = tx
              .prepare("SELECT id FROM rooms WHERE LOWER(name) = LOWER(?1) AND id != ?2")
              .map_err(|e| e.to_string())?;
            let rows = st
              .query_map(params![r.name, r.id], |row| row.get::<_, String>(0))
              .map_err(|e| e.to_string())?;
            rows.filter_map(Result::ok).collect()
          };
          for old_rid in dup_ids {
            let _ = tx.execute(
              "UPDATE messages SET room_id = ?1 WHERE room_id = ?2",
              params![r.id, old_rid],
            );
            let _ = tx.execute(
              "UPDATE shared_notes SET room_id = ?1 WHERE room_id = ?2",
              params![r.id, old_rid],
            );
            let _ = tx.execute("DELETE FROM rooms WHERE id = ?1", params![old_rid]);
          }
        }
        tx.execute(
          "INSERT INTO rooms (id, name, topic, mode, commander_agent_id, max_rounds, shared_context, created_at, updated_at)
           VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
           ON CONFLICT(id) DO UPDATE SET
             name=excluded.name,
             topic=excluded.topic,
             mode=excluded.mode,
             commander_agent_id=excluded.commander_agent_id,
             max_rounds=excluded.max_rounds,
             shared_context=excluded.shared_context,
             updated_at=CASE WHEN excluded.updated_at > rooms.updated_at THEN excluded.updated_at ELSE rooms.updated_at END",
          params![
            r.id,
            r.name,
            r.topic,
            r.mode,
            r.commander_agent_id,
            r.max_rounds,
            r.shared_context,
            r.created_at,
            r.updated_at,
          ],
        )
        .map_err(|e| e.to_string())?;
        rooms_synced += 1;
      }

      for m in &bundle.messages {
        let receipts_json =
          serde_json::to_string(&m.receipts).unwrap_or_else(|_| "[]".to_string());
        let inserted = tx
          .execute(
            "INSERT OR IGNORE INTO messages (id, room_id, sender_type, agent_id, agent_name, agent_role, agent_color, content, provider_used, round_num, mode, latency_ms, receipts_json, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)",
            params![
              m.id,
              m.room_id,
              m.sender_type,
              m.agent_id,
              m.agent_name,
              m.agent_role,
              m.agent_color,
              m.content,
              m.provider_used,
              m.round_num,
              m.mode,
              m.latency_ms,
              receipts_json,
              m.created_at,
            ],
          )
          .map_err(|e| e.to_string())?;
        messages_added += inserted;
      }

      for n in &bundle.notes {
        tx.execute(
          "INSERT INTO shared_notes (id, room_id, title, content, tags, pinned, created_at, updated_at)
           VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
           ON CONFLICT(id) DO UPDATE SET
             room_id=excluded.room_id,
             title=excluded.title,
             content=excluded.content,
             tags=excluded.tags,
             pinned=excluded.pinned,
             updated_at=excluded.updated_at
           WHERE excluded.updated_at >= shared_notes.updated_at",
          params![
            n.id,
            n.room_id,
            n.title,
            n.content,
            n.tags,
            if n.pinned { 1 } else { 0 },
            n.created_at,
            n.updated_at,
          ],
        )
        .map_err(|e| e.to_string())?;
        notes_synced += 1;
      }

      for log in &bundle.killua_logs {
        tx.execute(
          "INSERT INTO killua_work_logs (id, room_id, room_name, mode, prompt, agents_used, summary, status, muse_thread_url, sync_error, created_at)
           VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)
           ON CONFLICT(id) DO UPDATE SET
             status=CASE WHEN excluded.status = 'synced_muse' THEN 'synced_muse' ELSE killua_work_logs.status END,
             muse_thread_url=COALESCE(excluded.muse_thread_url, killua_work_logs.muse_thread_url),
             sync_error=excluded.sync_error",
          params![
            log.id,
            log.room_id,
            log.room_name,
            log.mode,
            log.prompt,
            log.agents_used,
            log.summary,
            log.status,
            log.muse_thread_url,
            log.sync_error,
            log.created_at,
          ],
        )
        .map_err(|e| e.to_string())?;
        logs_synced += 1;
      }

      for w in &bundle.watch_reports {
        tx.execute(
          "INSERT INTO watch_reports (id, platform, video_id, url, title, duration_secs, width, height, views, likes, comments_count, has_audio, frames_verified, agent_1_name, agent_1_notes, agent_2_name, agent_2_notes, verdict, check_count, last_checked_at, created_at)
           VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19, ?20, ?21)
           ON CONFLICT(id) DO UPDATE SET
             views=COALESCE(excluded.views, watch_reports.views),
             likes=COALESCE(excluded.likes, watch_reports.likes),
             comments_count=COALESCE(excluded.comments_count, watch_reports.comments_count),
             has_audio=excluded.has_audio,
             frames_verified=excluded.frames_verified,
             agent_1_name=excluded.agent_1_name,
             agent_1_notes=excluded.agent_1_notes,
             agent_2_name=excluded.agent_2_name,
             agent_2_notes=excluded.agent_2_notes,
             verdict=excluded.verdict,
             check_count=MAX(watch_reports.check_count, excluded.check_count),
             last_checked_at=excluded.last_checked_at
           WHERE excluded.last_checked_at >= watch_reports.last_checked_at",
          params![
            w.id,
            w.platform,
            w.video_id,
            w.url,
            w.title,
            w.duration_secs,
            w.width,
            w.height,
            w.views,
            w.likes,
            w.comments_count,
            if w.has_audio { 1 } else { 0 },
            if w.frames_verified { 1 } else { 0 },
            w.agent_1_name,
            w.agent_1_notes,
            w.agent_2_name,
            w.agent_2_notes,
            w.verdict,
            w.check_count,
            w.last_checked_at,
            w.created_at,
          ],
        )
        .map_err(|e| e.to_string())?;
        watch_reports_synced += 1;
      }

      tx.commit().map_err(|e| e.to_string())?;
    }

    if bundle.authoritative {
      let mut local_settings = self.get_settings().unwrap_or_default();
      let mut next = bundle.settings.clone();
      if next.hub_bridge_token.trim().is_empty() {
        next.hub_bridge_token = local_settings.hub_bridge_token;
      }
      if bundle.source == "desktop" && self.path.to_string_lossy().contains("/data/workspace") {
        // Keep local server relay/port settings intact when InstaBox imports Desktop state
        next.hub_bridge_port = local_settings.hub_bridge_port;
        next.hub_relay_url = local_settings.hub_relay_url.take();
      }
      self.save_settings(&next)?;
    }

    let _ = self.ensure_watch_room();

    Ok(SyncMergeStats {
      source: bundle.source,
      agents_synced,
      accounts_synced,
      rooms_synced,
      messages_added,
      notes_synced,
      logs_synced,
      watch_reports_synced,
      synced_at: Utc::now().to_rfc3339(),
    })
  }

  pub fn get_bootstrap(&self) -> Result<BootstrapState, String> {
    Ok(BootstrapState {
      agents: self.list_agents()?,
      muse_accounts: self.list_muse_accounts()?,
      fallback_providers: self.list_fallback_providers()?,
      rooms: self.list_rooms()?,
      notes: self.list_notes()?,
      killua_logs: self.list_killua_logs(60)?,
      watch_reports: self.list_watch_reports(80)?,
      settings: self.get_settings()?,
      db_path: self.path.to_string_lossy().to_string(),
    })
  }

  // ===== ngewed clone Sync Import / Export =====

  pub fn import_ngewed_sync(
    &self,
    raw_json: &str,
    create_missing_agents: bool,
  ) -> Result<NgewedSyncImportResult, String> {
    let trimmed = raw_json.trim();
    if trimmed.is_empty() {
      return Err("File sinkronisasi kosong".to_string());
    }
    let root: serde_json::Value =
      serde_json::from_str(trimmed).map_err(|e| format!("File bukan JSON yang valid: {e}"))?;

    if let Some(app_name) = root.get("app").and_then(|v| v.as_str()) {
      if app_name != "ngewed clone" {
        return Err(format!("Format app tidak dikenal: {app_name}"));
      }
    }
    if let Some(ver) = root.get("syncVersion").and_then(|v| v.as_i64()) {
      if ver != 1 {
        return Err(format!("Versi sinkronisasi {ver} tidak didukung (hanya v1)"));
      }
    }

    let entries = root
      .get("accounts")
      .and_then(|v| v.as_array())
      .ok_or_else(|| "File sinkronisasi tidak berisi daftar 'accounts'".to_string())?;

    let existing_accounts = self.list_muse_accounts()?;
    let existing_agents = self.list_agents()?;
    let mut empty_agent_slots: Vec<Agent> = existing_agents
      .iter()
      .filter(|a| {
        a.muse_account_id.as_ref().map_or(true, |aid| {
          existing_accounts
            .iter()
            .find(|acc| &acc.id == aid)
            .map_or(true, |acc| !acc.has_cookie)
        })
      })
      .cloned()
      .collect();

    let mut imported_accounts = 0usize;
    let mut updated_accounts = 0usize;
    let mut created_agents = 0usize;
    let mut skipped_entries = 0usize;
    let mut total_cookies = 0usize;
    let mut next_agent_num = existing_agents.len() + 1;

    const AGENT_COLORS: &[&str] = &[
      "#22d3ee", "#38bdf8", "#818cf8", "#34d399", "#10b981", "#f472b6", "#fb7185", "#f97316",
      "#facc15", "#a78bfa",
    ];

    for entry in entries {
      let service_ok = entry
        .get("service")
        .and_then(|v| v.as_str())
        .map(is_ngewed_muse_service)
        .unwrap_or(false);
      if !service_ok {
        skipped_entries += 1;
        continue;
      }

      let label = entry
        .get("account")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("Muse Account");

      let Some(cookies_arr) = entry.get("cookies").and_then(|v| v.as_array()) else {
        skipped_entries += 1;
        continue;
      };
      let mut pairs = Vec::new();
      let mut seen = HashMap::new();
      collect_cookie_objects(cookies_arr, &mut pairs, &mut seen);
      let pair_count = pairs.len();
      let cookie_header = format_cookie_pairs(pairs);
      if cookie_header.is_empty() {
        skipped_entries += 1;
        continue;
      }
      total_cookies += pair_count;

      // 1) Match an existing account by exact label (case-insensitive)
      if let Some(matched_acc) = existing_accounts
        .iter()
        .find(|a| a.label.eq_ignore_ascii_case(label))
      {
        self.upsert_muse_account(
          Some(matched_acc.id.clone()),
          label.to_string(),
          Some(cookie_header),
          matched_acc.proxy_url.clone(),
        )?;
        imported_accounts += 1;
        updated_accounts += 1;
        continue;
      }

      // 2) Reuse next empty agent slot if available
      if !empty_agent_slots.is_empty() {
        let mut slot_agent = empty_agent_slots.remove(0);
        let saved_acc = self.upsert_muse_account(
          slot_agent.muse_account_id.clone(),
          label.to_string(),
          Some(cookie_header),
          None,
        )?;
        if slot_agent.muse_account_id.as_deref() != Some(saved_acc.id.as_str()) {
          slot_agent.muse_account_id = Some(saved_acc.id);
          self.upsert_agent(slot_agent)?;
        }
        imported_accounts += 1;
        updated_accounts += 1;
        continue;
      }

      // 3) Create a brand-new Muse account (+ optional specialist agent)
      let saved_acc =
        self.upsert_muse_account(None, label.to_string(), Some(cookie_header), None)?;
      imported_accounts += 1;

      if create_missing_agents {
        let is_first_agent = next_agent_num == 1;
        let color = AGENT_COLORS[(next_agent_num - 1) % AGENT_COLORS.len()].to_string();
        let new_agent = Agent {
          id: String::new(),
          name: label.to_string(),
          codename: format!("MUSE-{next_agent_num:02}"),
          role: if is_first_agent {
            "Moderator & Commander".to_string()
          } else {
            "Specialist Agent".to_string()
          },
          division: if is_first_agent {
            "Command".to_string()
          } else {
            "Strategy".to_string()
          },
          system_prompt:
            "You are a specialist agent in the War Room. Contribute sharp insights from your assigned role."
              .to_string(),
          color,
          avatar_emoji: String::new(),
          avatar_image: None,
          is_commander: is_first_agent,
          enabled: true,
          sort_order: next_agent_num as i64,
          muse_account_id: Some(saved_acc.id),
          fallback_provider_id: None,
          message_count: 0,
          created_at: String::new(),
        };
        self.upsert_agent(new_agent)?;
        next_agent_num += 1;
        created_agents += 1;
      }
    }

    Ok(NgewedSyncImportResult {
      imported_accounts,
      updated_accounts,
      created_agents,
      skipped_entries,
      total_cookies,
    })
  }

  pub fn export_ngewed_sync(&self) -> Result<NgewedSyncExportResult, String> {
    let accounts = self.list_muse_accounts()?;
    let mut exported_entries = Vec::new();
    let mut total_cookies = 0usize;

    for acc in accounts {
      if !acc.has_cookie {
        continue;
      }
      let Some(secret) = self.get_muse_account_secret(&acc.id)? else {
        continue;
      };
      if secret.cookie_header.trim().is_empty() {
        continue;
      }

      let mut cookies_json = Vec::new();
      for part in secret.cookie_header.split(';') {
        if let Some((k, v)) = part.split_once('=') {
          let name = k.trim();
          let val = v.trim();
          if name.is_empty() || val.is_empty() {
            continue;
          }
          cookies_json.push(serde_json::json!({
            "domain": ".muse.ai",
            "name": name,
            "value": val,
            "path": "/",
            "secure": true,
            "httpOnly": true,
          }));
        }
      }
      if cookies_json.is_empty() {
        continue;
      }
      total_cookies += cookies_json.len();
      exported_entries.push(serde_json::json!({
        "service": "Muse AI",
        "account": secret.label,
        "favorite": false,
        "cookies": cookies_json,
      }));
    }

    let payload = serde_json::json!({
      "app": "ngewed clone",
      "syncVersion": 1,
      "exportedAt": Utc::now().to_rfc3339(),
      "exportedFrom": "muse-hub",
      "accounts": exported_entries,
    });
    let json = serde_json::to_string_pretty(&payload).map_err(|e| e.to_string())?;
    Ok(NgewedSyncExportResult {
      accounts: exported_entries.len(),
      cookies: total_cookies,
      json,
    })
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn normalize_cookie_supports_ngewed_sync_and_cookie_objects() {
    let sync_json = r#"{
      "app": "ngewed clone",
      "syncVersion": 1,
      "accounts": [
        {
          "service": "Instagram",
          "account": "1 IG",
          "cookies": [{ "domain": ".instagram.com", "name": "sessionid", "value": "ignore_me" }]
        },
        {
          "service": "Muse AI",
          "account": "1 Muse AI",
          "cookies": [
            { "domain": ".muse.ai", "name": "hatch_sess", "value": "abc123" },
            { "domain": ".meta.com", "name": "datr", "value": "xyz789" },
            { "domain": ".google.com", "name": "NID", "value": "skip" }
          ]
        }
      ]
    }"#;
    let out = normalize_cookie_input(sync_json);
    assert_eq!(out, "hatch_sess=abc123; datr=xyz789");

    let wrapped = r#"{"cookies":[{"domain":".muse.ai","name":"hatch_sess","value":"v2"}]}"#;
    assert_eq!(normalize_cookie_input(wrapped), "hatch_sess=v2");
  }

  #[test]
  fn resolve_effective_proxy_supports_fallback_and_shorthand() {
    let mut settings = AppSettings::default();
    settings.default_proxy_url = Some("127.0.0.1:7890".to_string());
    let fallback = resolve_effective_proxy(None, &settings).unwrap();
    assert_eq!(fallback.as_str(), "http://127.0.0.1:7890/");

    let override_url =
      resolve_effective_proxy(Some("10.0.0.2:8080:alice:secret"), &settings).unwrap();
    assert_eq!(override_url.as_str(), "http://alice:secret@10.0.0.2:8080/");

    let bringyour = normalize_proxy_url(Some(
      "https://edge.bringyour.com:7125\nrYWRLu-abc=",
    ))
    .unwrap();
    assert_eq!(bringyour.scheme(), "https");
    assert_eq!(bringyour.username(), "rYWRLu-abc%3D");
    assert_eq!(bringyour.host_str(), Some("edge.bringyour.com"));
    assert_eq!(bringyour.port(), Some(7125));
  }

  #[test]
  fn ngewed_sync_import_and_export_roundtrip() {
    let temp = std::env::temp_dir().join(format!("muse_hub_sync_test_{}", Uuid::new_v4()));
    let db = Database::open(&temp).expect("open db");

    let sync_json = r#"{
      "app": "ngewed clone",
      "syncVersion": 1,
      "accounts": [
        {
          "service": "TikTok",
          "account": "1 TikTok",
          "cookies": [{ "domain": ".tiktok.com", "name": "tt", "value": "skip" }]
        },
        {
          "service": "Muse AI",
          "account": "1 Muse AI",
          "cookies": [{ "domain": ".muse.ai", "name": "hatch_sess", "value": "sess_one" }]
        },
        {
          "service": "Muse AI",
          "account": "2 Muse AI",
          "cookies": [{ "domain": ".muse.ai", "name": "hatch_sess", "value": "sess_two" }]
        }
      ]
    }"#;

    let res = db.import_ngewed_sync(sync_json, true).expect("import");
    assert_eq!(res.imported_accounts, 2);
    assert_eq!(res.skipped_entries, 1);
    assert_eq!(res.total_cookies, 2);

    let exported = db.export_ngewed_sync().expect("export");
    assert_eq!(exported.accounts, 2);
    assert_eq!(exported.cookies, 2);
    assert!(exported.json.contains("\"service\": \"Muse AI\""));
    assert!(exported.json.contains("sess_one"));
    assert!(exported.json.contains("sess_two"));

    drop(db);
    let _ = std::fs::remove_dir_all(&temp);
  }

  #[test]
  fn owner_muse_account_and_killua_logs_roundtrip() {
    let temp = std::env::temp_dir().join(format!("muse_hub_killua_test_{}", Uuid::new_v4()));
    let db = Database::open(&temp).expect("open db");

    let settings = db.get_settings().expect("settings");
    let owner_acc_id = settings
      .owner_muse_account_id
      .expect("owner_muse_account_id auto-created");
    assert!(db
      .list_muse_accounts()
      .expect("accounts")
      .iter()
      .any(|a| a.id == owner_acc_id && a.label.contains("Killua")));

    let log = KilluaWorkLog {
      id: Uuid::new_v4().to_string(),
      room_id: "room-1".to_string(),
      room_name: "agen-umum".to_string(),
      mode: "roundtable".to_string(),
      prompt: "Audit arsitektur backend".to_string(),
      agents_used: "Chrollo Lucilfer, Illumi Zoldyck".to_string(),
      summary: "Ringkasan hasil pengerjaan siap.".to_string(),
      status: "local".to_string(),
      muse_thread_url: None,
      sync_error: None,
      created_at: Utc::now().to_rfc3339(),
    };
    db.insert_killua_log(&log).expect("insert log");
    let logs = db.list_killua_logs(10).expect("list logs");
    assert_eq!(logs.len(), 1);
    assert_eq!(logs[0].prompt, "Audit arsitektur backend");

    let updated = db
      .update_killua_log_sync(
        &log.id,
        "synced_muse",
        Some("https://muse.ai/c/123".to_string()),
        None,
      )
      .expect("update")
      .expect("some");
    assert_eq!(updated.status, "synced_muse");
    assert_eq!(updated.muse_thread_url.as_deref(), Some("https://muse.ai/c/123"));

    db.clear_killua_logs().expect("clear");
    assert!(db.list_killua_logs(10).expect("empty").is_empty());

    drop(db);
    let _ = std::fs::remove_dir_all(&temp);
  }

  #[test]
  fn bridge_settings_and_token_generation() {
    let temp = std::env::temp_dir().join(format!("muse_hub_bridge_test_{}", Uuid::new_v4()));
    let db = Database::open(&temp).expect("open db");

    let s1 = db.get_settings().expect("settings");
    assert!(s1.hub_bridge_enabled);
    assert_eq!(s1.hub_bridge_port, 4789);
    assert!(s1.hub_bridge_token.starts_with("mhb_"));
    assert_eq!(s1.hub_bridge_token.len(), 44);
    assert!(!s1.hub_muse_poller_enabled);

    let regenerated = db.regenerate_hub_bridge_token().expect("regen");
    assert_ne!(regenerated, s1.hub_bridge_token);
    let s2 = db.get_settings().expect("settings after regen");
    assert_eq!(s2.hub_bridge_token, regenerated);

    drop(db);
    let _ = std::fs::remove_dir_all(&temp);
  }

  #[test]
  fn sync_bundle_export_and_merge_roundtrip() {
    let t1 = std::env::temp_dir().join(format!("muse_hub_sync_a_{}", Uuid::new_v4()));
    let t2 = std::env::temp_dir().join(format!("muse_hub_sync_b_{}", Uuid::new_v4()));
    let db_a = Database::open(&t1).expect("open a");
    let db_b = Database::open(&t2).expect("open b");

    let watch = WatchReport {
      id: "yt:abc123".to_string(),
      platform: "youtube".to_string(),
      video_id: "abc123".to_string(),
      url: "https://www.youtube.com/watch?v=abc123".to_string(),
      title: "Test Short".to_string(),
      duration_secs: Some(32),
      width: Some(1080),
      height: Some(1920),
      views: Some(450),
      likes: Some(42),
      comments_count: Some(5),
      has_audio: true,
      frames_verified: true,
      agent_1_name: "Oblivion".to_string(),
      agent_1_notes: "Payoff visual & #MotionKlip OK".to_string(),
      agent_2_name: "Ragnarök".to_string(),
      agent_2_notes: "[PASSED] 9:16 32s lolos QC".to_string(),
      verdict: "PASSED".to_string(),
      check_count: 1,
      last_checked_at: Utc::now().to_rfc3339(),
      created_at: Utc::now().to_rfc3339(),
    };
    db_a.upsert_watch_report(&watch).expect("upsert watch");

    let bundle = db_a
      .export_sync_bundle("desktop", true, true)
      .expect("export bundle");
    let stats = db_b.merge_sync_bundle(bundle).expect("merge bundle");
    assert!(stats.agents_synced >= 1);
    assert_eq!(stats.watch_reports_synced, 1);
    let synced_reports = db_b.list_watch_reports(10).expect("list watch");
    assert_eq!(synced_reports.len(), 1);
    assert_eq!(synced_reports[0].verdict, "PASSED");

    drop(db_a);
    drop(db_b);
    let _ = std::fs::remove_dir_all(&t1);
    let _ = std::fs::remove_dir_all(&t2);
  }
}
