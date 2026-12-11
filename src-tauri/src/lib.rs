pub mod crypto;
pub mod events;
pub mod hub_bridge;
pub mod orchestrator;
pub mod protocol_client;
pub mod protocol_muse;
pub mod providers;
pub mod proxy_bridge;
pub mod storage;
pub mod sync_client;
pub mod tunnel_bridge;
pub mod watcher;

use protocol_client::ProtocolOutcome;
use serde::{Deserialize, Serialize};
use storage::{Database, MuseAccountView};

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpsertMuseAccountPayload {
  pub id: Option<String>,
  pub label: String,
  pub raw_cookie: Option<String>,
  pub proxy_url: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpsertFallbackPayload {
  pub id: Option<String>,
  pub name: String,
  pub kind: String,
  pub base_url: String,
  pub model: String,
  pub api_key: Option<String>,
  pub is_default: bool,
  pub enabled: bool,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StartDiscussionPayload {
  pub room_id: String,
  pub prompt: String,
  pub mode: Option<String>,
  pub target_agent_ids: Option<Vec<String>>,
  pub max_rounds: Option<i64>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountTestResult {
  pub account: MuseAccountView,
  pub ok: bool,
  pub message: String,
}

pub async fn test_account_by_id(
  db: &Database,
  account_id: &str,
) -> Result<AccountTestResult, String> {
  let secret = db
    .get_muse_account_secret(account_id)?
    .ok_or_else(|| "Muse account not found".to_string())?;

  if secret.cookie_header.trim().is_empty() {
    db.update_muse_account_status(
      account_id,
      "expired",
      None,
      None,
      None,
      None,
      Some("Cookie kosong".to_string()),
    )?;
    let acc = db
      .list_muse_accounts()?
      .into_iter()
      .find(|a| a.id == account_id)
      .ok_or_else(|| "Account disappeared".to_string())?;
    return Ok(AccountTestResult {
      account: acc,
      ok: false,
      message: "Cookie belum diisi".to_string(),
    });
  }

  let settings = db.get_settings().unwrap_or_default();
  let proxy_parsed = storage::resolve_effective_proxy(secret.proxy_url.as_deref(), &settings);
  let auth_res = protocol_muse::auth_check(proxy_parsed.as_ref(), &secret.cookie_header).await;
  let (ok, message) = match auth_res {
    ProtocolOutcome::Ok(_) => {
      match protocol_muse::fetch_account_status(proxy_parsed.as_ref(), &secret.cookie_header).await
      {
        ProtocolOutcome::Ok(status) => {
          db.update_muse_account_status(
            account_id,
            "authenticated",
            None,
            status.quota_text.clone(),
            status.quota_percent,
            status.quota_detail.clone(),
            None,
          )?;
          (
            true,
            status
              .quota_text
              .unwrap_or_else(|| "Authenticated (Muse Native ready)".to_string()),
          )
        }
        _ => {
          db.update_muse_account_status(
            account_id,
            "authenticated",
            None,
            None,
            None,
            None,
            None,
          )?;
          (true, "Authenticated (Muse Native ready)".to_string())
        }
      }
    }
    ProtocolOutcome::NeedsAuth(reason) => {
      db.update_muse_account_status(
        account_id,
        "expired",
        None,
        None,
        None,
        None,
        Some(reason.clone()),
      )?;
      (false, format!("Auth expired: {reason}"))
    }
    ProtocolOutcome::FallbackWebView(reason) => {
      db.update_muse_account_status(
        account_id,
        "error",
        None,
        None,
        None,
        None,
        Some(reason.clone()),
      )?;
      (false, format!("Connection error: {reason}"))
    }
    ProtocolOutcome::NeedsApproval { approval, .. } => {
      db.update_muse_account_status(
        account_id,
        "authenticated",
        None,
        None,
        None,
        None,
        Some(approval.summary.clone()),
      )?;
      (true, approval.summary)
    }
  };

  let acc = db
    .list_muse_accounts()?
    .into_iter()
    .find(|a| a.id == account_id)
    .ok_or_else(|| "Account disappeared".to_string())?;
  Ok(AccountTestResult {
    account: acc,
    ok,
    message,
  })
}

pub async fn refresh_all_quotas_db(db: &Database) -> Result<Vec<MuseAccountView>, String> {
  let accounts = db.list_muse_accounts()?;
  let settings = db.get_settings().unwrap_or_default();
  for acc in accounts {
    if !acc.has_cookie {
      continue;
    }
    if let Ok(Some(secret)) = db.get_muse_account_secret(&acc.id) {
      if secret.cookie_header.trim().is_empty() {
        continue;
      }
      let proxy_parsed = storage::resolve_effective_proxy(secret.proxy_url.as_deref(), &settings);
      match protocol_muse::fetch_account_status(proxy_parsed.as_ref(), &secret.cookie_header).await
      {
        ProtocolOutcome::Ok(status) => {
          let _ = db.update_muse_account_status(
            &acc.id,
            "authenticated",
            None,
            status.quota_text,
            status.quota_percent,
            status.quota_detail,
            None,
          );
        }
        ProtocolOutcome::NeedsAuth(reason) => {
          let _ = db.update_muse_account_status(
            &acc.id,
            "expired",
            None,
            None,
            None,
            None,
            Some(reason),
          );
        }
        ProtocolOutcome::FallbackWebView(reason) => {
          let _ = db.update_muse_account_status(
            &acc.id,
            "error",
            None,
            None,
            None,
            None,
            Some(reason),
          );
        }
        ProtocolOutcome::NeedsApproval { .. } => {}
      }
    }
  }
  db.list_muse_accounts()
}

#[cfg(feature = "desktop")]
pub use desktop_app::run;

#[cfg(feature = "desktop")]
mod desktop_app {
  use super::*;
  use events::{EventHub, WarRoomEvent};
  use hub_bridge::{BridgeContext, BridgeStatus};
  use orchestrator::OrchestratorState;
  use std::sync::atomic::{AtomicBool, Ordering};
  use std::sync::{Arc, Mutex};
  use storage::{
    Agent, AppSettings, BootstrapState, ChatMessage, FallbackProviderView,
    KilluaWorkLog, NgewedSyncExportResult, NgewedSyncImportResult, Room,
    SharedNote,
  };
  use tauri::{AppHandle, Emitter, Manager, State, WebviewUrl, WebviewWindowBuilder};
  use watcher::{WatcherControl, WatcherStatus};

  pub struct AppState {
    pub db: Arc<Database>,
    pub orchestrator: Arc<OrchestratorState>,
    pub events: Arc<EventHub>,
    pub watcher: Arc<WatcherControl>,
    pub bridge_status: Arc<Mutex<BridgeStatus>>,
  }

  fn trigger_bg_sync(db: &Arc<Database>, events: &Arc<EventHub>) {
    let db_c = Arc::clone(db);
    let ev_c = Arc::clone(events);
    tauri::async_runtime::spawn(async move {
      let settings = db_c.get_settings().unwrap_or_default();
      if settings.sync_on_close && settings.instabox_sync_url.is_some() {
        let _ = sync_client::sync_push_to_remote(&db_c, &ev_c, "desktop", true, 8).await;
      }
    });
  }

#[tauri::command]
fn get_bootstrap_state(state: State<'_, AppState>) -> Result<BootstrapState, String> {
  state.db.get_bootstrap()
}

#[tauri::command]
fn save_agent(state: State<'_, AppState>, agent: Agent) -> Result<Agent, String> {
  let saved = state.db.upsert_agent(agent)?;
  trigger_bg_sync(&state.db, &state.events);
  Ok(saved)
}

#[tauri::command]
fn delete_agent(state: State<'_, AppState>, agent_id: String) -> Result<(), String> {
  state.db.delete_agent(&agent_id)?;
  trigger_bg_sync(&state.db, &state.events);
  Ok(())
}

#[tauri::command]
fn reorder_agents(state: State<'_, AppState>, ordered_ids: Vec<String>) -> Result<Vec<Agent>, String> {
  let res = state.db.reorder_agents(&ordered_ids)?;
  trigger_bg_sync(&state.db, &state.events);
  Ok(res)
}

#[tauri::command]
fn save_muse_account(
  state: State<'_, AppState>,
  payload: UpsertMuseAccountPayload,
) -> Result<MuseAccountView, String> {
  let saved = state.db.upsert_muse_account(
    payload.id,
    payload.label,
    payload.raw_cookie,
    payload.proxy_url,
  )?;
  trigger_bg_sync(&state.db, &state.events);
  Ok(saved)
}

#[tauri::command]
fn delete_muse_account(
  app: AppHandle,
  state: State<'_, AppState>,
  account_id: String,
) -> Result<(), String> {
  if let Some(win) = app.get_webview_window(&muse_browser_window_label(&account_id)) {
    let _ = win.clear_all_browsing_data();
    let _ = win.close();
  }
  let _ = std::fs::remove_dir_all(muse_webview_data_dir(&app, &account_id));
  state.db.delete_muse_account(&account_id)
}

#[tauri::command]
async fn test_muse_account(
  app: AppHandle,
  state: State<'_, AppState>,
  account_id: String,
) -> Result<AccountTestResult, String> {
  if app
    .get_webview_window(&muse_browser_window_label(&account_id))
    .is_some()
  {
    let _ = sync_cookies_from_open_muse_browser(&app, &state.db, &account_id).await;
  }
  test_account_by_id(&state.db, &account_id).await
}

#[tauri::command]
async fn refresh_all_quotas(state: State<'_, AppState>) -> Result<Vec<MuseAccountView>, String> {
  refresh_all_quotas_db(&state.db).await
}

fn muse_browser_window_label(account_id: &str) -> String {
  let clean: String = account_id
    .chars()
    .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
    .collect();
  format!("muse-browser-{}", if clean.is_empty() { "default" } else { &clean })
}

fn muse_webview_data_dir(app: &AppHandle, account_id: &str) -> std::path::PathBuf {
  let clean: String = account_id
    .chars()
    .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
    .collect();
  app
    .path()
    .app_data_dir()
    .unwrap_or_else(|_| std::env::temp_dir().join("Muse Hub"))
    .join("muse_webviews")
    .join(if clean.is_empty() { "default" } else { &clean })
}

fn muse_downloads_dir() -> std::path::PathBuf {
  dirs::download_dir()
    .or_else(|| dirs::home_dir().map(|h| h.join("Downloads")))
    .unwrap_or_else(std::env::temp_dir)
    .join("Muse Hub")
}

fn unique_download_path(dir: &std::path::Path, original: &std::path::Path) -> std::path::PathBuf {
  let file_name = original
    .file_name()
    .and_then(|n| n.to_str())
    .filter(|s| !s.trim().is_empty())
    .unwrap_or("muse-download");
  let mut candidate = dir.join(file_name);
  if !candidate.exists() {
    return candidate;
  }
  let stem = std::path::Path::new(file_name)
    .file_stem()
    .and_then(|s| s.to_str())
    .unwrap_or("muse-download");
  let ext = std::path::Path::new(file_name)
    .extension()
    .and_then(|s| s.to_str())
    .map(|e| format!(".{e}"))
    .unwrap_or_default();
  let mut idx = 1usize;
  while candidate.exists() {
    candidate = dir.join(format!("{stem} ({idx}){ext}"));
    idx += 1;
  }
  candidate
}

#[tauri::command]
fn get_muse_download_dir() -> String {
  muse_downloads_dir().to_string_lossy().to_string()
}

#[tauri::command]
fn import_ngewed_sync(
  state: State<'_, AppState>,
  raw_json: String,
  create_missing_agents: bool,
) -> Result<NgewedSyncImportResult, String> {
  state
    .db
    .import_ngewed_sync(&raw_json, create_missing_agents)
}

#[tauri::command]
fn export_ngewed_sync(state: State<'_, AppState>) -> Result<NgewedSyncExportResult, String> {
  state.db.export_ngewed_sync()
}

#[tauri::command]
async fn open_muse_browser(
  app: AppHandle,
  state: State<'_, AppState>,
  account_id: String,
) -> Result<(), String> {
  let secret = state
    .db
    .get_muse_account_secret(&account_id)?
    .ok_or_else(|| "Muse account not found".to_string())?;
  let settings = state.db.get_settings().unwrap_or_default();
  let label = muse_browser_window_label(&account_id);

  if let Some(existing) = app.get_webview_window(&label) {
    let _ = existing.unminimize();
    let _ = existing.show();
    let _ = existing.set_focus();
    return Ok(());
  }

  let data_dir = muse_webview_data_dir(&app, &account_id);
  let _ = std::fs::create_dir_all(&data_dir);

  let muse_url = url::Url::parse("https://muse.ai").map_err(|e| e.to_string())?;
  let mut builder = WebviewWindowBuilder::new(&app, &label, WebviewUrl::External(muse_url.clone()))
    .title(format!("Muse Browser — {}", secret.label))
    .inner_size(1160.0, 800.0)
    .min_inner_size(840.0, 560.0)
    .data_directory(data_dir);

  if let Some(proxy_url) = storage::resolve_effective_proxy(secret.proxy_url.as_deref(), &settings) {
    let wv_proxy = proxy_bridge::ensure_webview_proxy_url(&proxy_url).await?;
    builder = builder.proxy_url(wv_proxy);
  }

  let dl_app = app.clone();
  let acc_label_for_log = secret.label.clone();
  builder = builder.on_download(move |_webview, event| {
    match event {
      tauri::webview::DownloadEvent::Requested { url: _, destination } => {
        let dir = muse_downloads_dir();
        if std::fs::create_dir_all(&dir).is_ok() {
          let next_path = unique_download_path(&dir, destination);
          let file_name = next_path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("file")
            .to_string();
          *destination = next_path;
          let _ = dl_app.emit(
            "warroom:event",
            WarRoomEvent::TickerLog {
              id: uuid::Uuid::new_v4().to_string(),
              timestamp: chrono::Local::now().format("%H:%M:%S").to_string(),
              text: format!("[{acc_label_for_log}] Mengunduh {file_name}…"),
              kind: "system".to_string(),
            },
          );
        }
        true
      }
      tauri::webview::DownloadEvent::Finished { url: _, path, success } => {
        let file_name = path
          .as_ref()
          .and_then(|p| p.file_name())
          .and_then(|n| n.to_str())
          .unwrap_or("file")
          .to_string();
        let text = if success {
          format!("[{acc_label_for_log}] Tersimpan di Downloads/Muse Hub/{file_name}")
        } else {
          format!("[{acc_label_for_log}] Download gagal: {file_name}")
        };
        let _ = dl_app.emit(
          "warroom:event",
          WarRoomEvent::TickerLog {
            id: uuid::Uuid::new_v4().to_string(),
            timestamp: chrono::Local::now().format("%H:%M:%S").to_string(),
            text,
            kind: if success { "reply" } else { "error" }.to_string(),
          },
        );
        true
      }
      _ => true,
    }
  });

  let load_app = app.clone();
  let load_db = Arc::clone(&state.db);
  let load_acc_id = account_id.clone();
  builder = builder.on_page_load(move |_window, payload| {
    if matches!(payload.event(), tauri::webview::PageLoadEvent::Finished) {
      let host = payload.url().host_str().unwrap_or_default().to_ascii_lowercase();
      if host == "muse.ai" || host.ends_with(".muse.ai") || host == "meta.ai" || host.ends_with(".meta.ai") {
        let app_h = load_app.clone();
        let db_h = Arc::clone(&load_db);
        let acc_id = load_acc_id.clone();
        tauri::async_runtime::spawn(async move {
          tokio::time::sleep(std::time::Duration::from_millis(450)).await;
          let _ = sync_cookies_from_open_muse_browser(&app_h, &db_h, &acc_id).await;
        });
      }
    }
  });

  let win = builder.build().map_err(|e| format!("Gagal membuka Muse Browser: {e}"))?;

  let close_app = app.clone();
  let close_db = Arc::clone(&state.db);
  let close_acc_id = account_id.clone();
  let close_label = label.clone();
  let closing_once = Arc::new(AtomicBool::new(false));
  win.on_window_event(move |ev| {
    if let tauri::WindowEvent::CloseRequested { api, .. } = ev {
      if !closing_once.swap(true, Ordering::SeqCst) {
        api.prevent_close();
        let app_h = close_app.clone();
        let db_h = Arc::clone(&close_db);
        let acc_id = close_acc_id.clone();
        let win_label = close_label.clone();
        tauri::async_runtime::spawn(async move {
          let _ = sync_cookies_from_open_muse_browser(&app_h, &db_h, &acc_id).await;
          if let Some(w) = app_h.get_webview_window(&win_label) {
            let _ = w.destroy();
          }
        });
      }
    }
  });

  if !secret.cookie_header.trim().is_empty() {
    let mut injected = false;
    for part in secret.cookie_header.split(';') {
      if let Some((k, v)) = part.split_once('=') {
        let name = k.trim().to_string();
        let val = v.trim().to_string();
        if name.is_empty() || val.is_empty() {
          continue;
        }
        let cookie = tauri::webview::Cookie::build((name, val))
          .domain(".muse.ai")
          .path("/")
          .secure(true)
          .http_only(true)
          .build();
        if win.set_cookie(cookie).is_ok() {
          injected = true;
        }
      }
    }
    if injected {
      let _ = win.navigate(muse_url);
    }
  }

  Ok(())
}

async fn sync_cookies_from_open_muse_browser(
  app: &AppHandle,
  db: &Arc<Database>,
  account_id: &str,
) -> Result<usize, String> {
  let label = muse_browser_window_label(account_id);
  let win = app.get_webview_window(&label).ok_or_else(|| {
    "Muse Browser untuk akun ini belum dibuka. Klik 'Muse Browser' lalu login dulu."
      .to_string()
  })?;

  let win_clone = win.clone();
  // Read all WebView2 cookies off the main synchronous handler to prevent deadlock on Windows.
  let cookies = tauri::async_runtime::spawn_blocking(move || win_clone.cookies())
    .await
    .map_err(|e| format!("Gagal membaca cookie task: {e}"))?
    .map_err(|e| format!("Gagal mengambil cookie WebView: {e}"))?;

  let mut dedup: std::collections::HashMap<String, String> = std::collections::HashMap::new();
  let mut ordered_names: Vec<String> = Vec::new();
  for c in cookies {
    let dom = c.domain().unwrap_or("");
    if !storage::is_allowed_muse_cookie_domain(dom) {
      continue;
    }
    let name = c.name().trim().to_string();
    let val = c.value().trim().to_string();
    if name.is_empty() || val.is_empty() {
      continue;
    }
    if !dedup.contains_key(&name) {
      ordered_names.push(name.clone());
    }
    dedup.insert(name, val);
  }

  let count = ordered_names.len();
  if count == 0 {
    return Err("Belum ada cookie muse.ai/meta di browser tersebut. Login dulu di jendela Muse Browser.".to_string());
  }

  let header = ordered_names
    .into_iter()
    .filter_map(|n| dedup.get(&n).map(|v| format!("{n}={v}")))
    .collect::<Vec<_>>()
    .join("; ");

  let existing = db
    .get_muse_account_secret(account_id)?
    .ok_or_else(|| "Muse account not found".to_string())?;

  db.upsert_muse_account(
    Some(account_id.to_string()),
    existing.label,
    Some(header),
    existing.proxy_url,
  )?;

  Ok(count)
}

#[tauri::command]
async fn capture_muse_browser_cookies(
  app: AppHandle,
  state: State<'_, AppState>,
  account_id: String,
) -> Result<AccountTestResult, String> {
  sync_cookies_from_open_muse_browser(&app, &state.db, &account_id).await?;
  test_muse_account(app, state, account_id).await
}

#[tauri::command]
fn save_fallback_provider(
  state: State<'_, AppState>,
  payload: UpsertFallbackPayload,
) -> Result<FallbackProviderView, String> {
  state.db.upsert_fallback_provider(
    payload.id,
    payload.name,
    payload.kind,
    payload.base_url,
    payload.model,
    payload.api_key,
    payload.is_default,
    payload.enabled,
  )
}

#[tauri::command]
fn delete_fallback_provider(state: State<'_, AppState>, id: String) -> Result<(), String> {
  state.db.delete_fallback_provider(&id)
}

#[tauri::command]
fn save_room(state: State<'_, AppState>, room: Room) -> Result<Room, String> {
  state.db.upsert_room(room)
}

#[tauri::command]
fn delete_room(state: State<'_, AppState>, room_id: String) -> Result<(), String> {
  state.db.delete_room(&room_id)
}

#[tauri::command]
fn get_room_messages(
  state: State<'_, AppState>,
  room_id: String,
  limit: Option<i64>,
) -> Result<Vec<ChatMessage>, String> {
  state.db.list_messages(&room_id, limit.unwrap_or(150))
}

#[tauri::command]
fn clear_room_messages(state: State<'_, AppState>, room_id: String) -> Result<(), String> {
  state.db.clear_room_messages(&room_id)
}

#[tauri::command]
async fn start_discussion(
  state: State<'_, AppState>,
  payload: StartDiscussionPayload,
) -> Result<(), String> {
  let events = Arc::clone(&state.events);
  let db = Arc::clone(&state.db);
  let orch = Arc::clone(&state.orchestrator);
  tauri::async_runtime::spawn(async move {
    if let Err(err) = orchestrator::run_discussion(
      Arc::clone(&events),
      Arc::clone(&db),
      orch,
      payload.room_id,
      payload.prompt,
      payload.mode,
      payload.target_agent_ids,
      payload.max_rounds,
    )
    .await
    {
      events.emit(WarRoomEvent::TickerLog {
        id: uuid::Uuid::new_v4().to_string(),
        timestamp: chrono::Local::now().format("%H:%M:%S").to_string(),
        text: format!("Discussion error: {err}"),
        kind: "error".to_string(),
      });
    } else {
      let settings = db.get_settings().unwrap_or_default();
      if settings.sync_on_close && settings.instabox_sync_url.is_some() {
        let _ = sync_client::sync_push_to_remote(&db, &events, "desktop", false, 8).await;
      }
    }
  });
  Ok(())
}

#[tauri::command]
fn control_roundtable(
  state: State<'_, AppState>,
  room_id: String,
  action: String, // "pause" | "resume" | "stop"
) -> Result<(), String> {
  hub_bridge::apply_room_control(&state.events, &state.orchestrator, &room_id, &action)
}

#[tauri::command]
fn intervene_roundtable(
  state: State<'_, AppState>,
  room_id: String,
  note: String,
) -> Result<(), String> {
  hub_bridge::apply_room_intervention(&state.events, &state.db, &state.orchestrator, &room_id, &note)
}

#[tauri::command]
fn toggle_message_receipt(
  state: State<'_, AppState>,
  room_id: String,
  message_id: String,
  emoji: String,
) -> Result<Vec<String>, String> {
  let receipts = state.db.update_message_receipts(&message_id, &emoji, true)?;
  state.events.emit(WarRoomEvent::MessageReceiptUpdated {
    message_id,
    room_id,
    receipts: receipts.clone(),
  });
  Ok(receipts)
}

#[tauri::command]
fn save_shared_note(state: State<'_, AppState>, note: SharedNote) -> Result<SharedNote, String> {
  let saved = state.db.upsert_note(note)?;
  trigger_bg_sync(&state.db, &state.events);
  Ok(saved)
}

#[tauri::command]
fn delete_shared_note(state: State<'_, AppState>, id: String) -> Result<(), String> {
  state.db.delete_note(&id)?;
  trigger_bg_sync(&state.db, &state.events);
  Ok(())
}

#[tauri::command]
async fn sync_killua_log(
  state: State<'_, AppState>,
  log_id: String,
) -> Result<KilluaWorkLog, String> {
  orchestrator::sync_log_entry_to_killua_muse(&state.events, &state.db, &log_id).await
}

#[tauri::command]
fn clear_killua_logs(state: State<'_, AppState>) -> Result<(), String> {
  state.db.clear_killua_logs()
}

#[tauri::command]
fn save_settings(state: State<'_, AppState>, mut settings: AppSettings) -> Result<AppSettings, String> {
  if settings.hub_bridge_token.trim().is_empty() {
    settings.hub_bridge_token = state.db.ensure_hub_bridge_token()?;
  }
  state.db.save_settings(&settings)?;
  trigger_bg_sync(&state.db, &state.events);
  Ok(settings)
}

#[tauri::command]
fn get_bridge_status(state: State<'_, AppState>) -> Result<BridgeStatus, String> {
  state
    .bridge_status
    .lock()
    .map(|s| s.clone())
    .map_err(|_| "Bridge status lock poisoned".to_string())
}

#[tauri::command]
fn regenerate_bridge_token(state: State<'_, AppState>) -> Result<AppSettings, String> {
  let _ = state.db.regenerate_hub_bridge_token()?;
  state.db.get_settings()
}

#[tauri::command]
async fn test_relay_connection(
  state: State<'_, AppState>,
  relay_url: String,
) -> Result<serde_json::Value, String> {
  let token = state.db.ensure_hub_bridge_token()?;
  hub_bridge::test_relay_connection(&relay_url, &token).await
}

#[tauri::command]
async fn sync_with_instabox(state: State<'_, AppState>) -> Result<serde_json::Value, String> {
  sync_client::sync_bidirectional_now(&state.db, &state.events).await
}

#[tauri::command]
fn get_watcher_status(state: State<'_, AppState>) -> Result<WatcherStatus, String> {
  Ok(state.watcher.snapshot(&state.db))
}

#[tauri::command]
async fn run_watcher_now(state: State<'_, AppState>) -> Result<Option<storage::WatchReport>, String> {
  watcher::run_single_watch_cycle(&state.events, &state.db, &state.watcher, true).await
}

#[tauri::command]
fn enqueue_watch_url(state: State<'_, AppState>, url: String) -> Result<usize, String> {
  state.watcher.enqueue_url(&url)
}

#[tauri::command]
fn clear_watch_reports(state: State<'_, AppState>) -> Result<(), String> {
  state.db.clear_watch_reports()
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
  tauri::Builder::default()
    .setup(|app| {
      let data_dir = app
        .path()
        .app_data_dir()
        .unwrap_or_else(|_| {
          dirs::data_dir()
            .unwrap_or_else(|| std::path::PathBuf::from("."))
            .join("Muse Hub")
        });
      let db = Arc::new(Database::open(&data_dir).expect("Failed to initialize Muse Hub SQLite database"));
      let orchestrator = Arc::new(OrchestratorState::new());
      let events = Arc::new(EventHub::new());
      let watcher = Arc::new(WatcherControl::new());
      let bridge_status = Arc::new(Mutex::new(BridgeStatus::default()));

      // Forward EventHub broadcasts to Tauri WebView
      let mut rx = events.subscribe();
      let emit_handle = app.handle().clone();
      tauri::async_runtime::spawn(async move {
        loop {
          match rx.recv().await {
            Ok(ev) => {
              let _ = emit_handle.emit("warroom:event", ev);
            }
            Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
            Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
          }
        }
      });

      // Pull updates from InstaBox on desktop startup cleanly
      let pull_db = Arc::clone(&db);
      let pull_ev = Arc::clone(&events);
      tauri::async_runtime::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_secs(2)).await;
        let _ = sync_client::sync_pull_from_remote(&pull_db, &pull_ev).await;
      });

      // Sync on desktop window close (blocking flush up to 6s so closing Desktop pushes latest DB -> InstaBox)
      if let Some(main_win) = app.get_webview_window("main") {
        let sync_done = Arc::new(AtomicBool::new(false));
        let win_cl = main_win.clone();
        let db_cl = Arc::clone(&db);
        let ev_cl = Arc::clone(&events);
        main_win.on_window_event(move |ev| {
          if let tauri::WindowEvent::CloseRequested { api, .. } = ev {
            if sync_done.load(Ordering::SeqCst) {
              return;
            }
            let settings = db_cl.get_settings().unwrap_or_default();
            if !settings.sync_on_close
              || settings
                .instabox_sync_url
                .as_deref()
                .map(str::trim)
                .unwrap_or("")
                .is_empty()
            {
              return;
            }
            api.prevent_close();
            sync_done.store(true, Ordering::SeqCst);
            let win_finish = win_cl.clone();
            let db_push = Arc::clone(&db_cl);
            let ev_push = Arc::clone(&ev_cl);
            tauri::async_runtime::spawn(async move {
              let _ = tokio::time::timeout(
                std::time::Duration::from_secs(6),
                async {
                  let _ = sync_client::sync_push_to_remote(&db_push, &ev_push, "desktop", true, 5).await;
                  hub_bridge::notify_relay_offline(&db_push).await;
                },
              )
              .await;
              let _ = win_finish.close();
            });
          }
        });
      }

      let bridge_ctx = BridgeContext::new(
        Arc::clone(&events),
        Arc::clone(&db),
        Arc::clone(&orchestrator),
        Arc::clone(&watcher),
        Arc::clone(&bridge_status),
      );
      tauri::async_runtime::spawn(async move {
        hub_bridge::spawn_bridge_tasks(bridge_ctx, true, true);
      });

      app.manage(AppState {
        db,
        orchestrator,
        events,
        watcher,
        bridge_status,
      });
      Ok(())
    })
    .invoke_handler(tauri::generate_handler![
      get_bootstrap_state,
      save_agent,
      delete_agent,
      reorder_agents,
      save_muse_account,
      delete_muse_account,
      test_muse_account,
      refresh_all_quotas,
      import_ngewed_sync,
      export_ngewed_sync,
      open_muse_browser,
      capture_muse_browser_cookies,
      get_muse_download_dir,
      save_fallback_provider,
      delete_fallback_provider,
      save_room,
      delete_room,
      get_room_messages,
      clear_room_messages,
      start_discussion,
      control_roundtable,
      intervene_roundtable,
      toggle_message_receipt,
      save_shared_note,
      delete_shared_note,
      sync_killua_log,
      clear_killua_logs,
      save_settings,
      get_bridge_status,
      regenerate_bridge_token,
      test_relay_connection,
      sync_with_instabox,
      get_watcher_status,
      run_watcher_now,
      enqueue_watch_url,
      clear_watch_reports,
    ])
    .run(tauri::generate_context!())
    .expect("error while running Muse Hub");
}
}
