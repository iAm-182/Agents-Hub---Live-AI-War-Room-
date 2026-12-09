mod crypto;
mod orchestrator;
mod protocol_client;
mod protocol_muse;
mod providers;
mod proxy_bridge;
mod storage;

use orchestrator::{OrchestratorState, WarRoomEvent};
use protocol_client::ProtocolOutcome;
use serde::{Deserialize, Serialize};
use std::sync::atomic::Ordering;
use std::sync::Arc;
use storage::{
  Agent, AppSettings, BootstrapState, ChatMessage, Database, FallbackProviderView,
  MuseAccountView, Room, SharedNote,
};
use tauri::{AppHandle, Emitter, Manager, State};

pub struct AppState {
  pub db: Arc<Database>,
  pub orchestrator: Arc<OrchestratorState>,
}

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

#[tauri::command]
fn get_bootstrap_state(state: State<'_, AppState>) -> Result<BootstrapState, String> {
  state.db.get_bootstrap()
}

#[tauri::command]
fn save_agent(state: State<'_, AppState>, agent: Agent) -> Result<Agent, String> {
  state.db.upsert_agent(agent)
}

#[tauri::command]
fn delete_agent(state: State<'_, AppState>, agent_id: String) -> Result<(), String> {
  state.db.delete_agent(&agent_id)
}

#[tauri::command]
fn reorder_agents(state: State<'_, AppState>, ordered_ids: Vec<String>) -> Result<Vec<Agent>, String> {
  state.db.reorder_agents(&ordered_ids)
}

#[tauri::command]
fn save_muse_account(
  state: State<'_, AppState>,
  payload: UpsertMuseAccountPayload,
) -> Result<MuseAccountView, String> {
  state.db.upsert_muse_account(
    payload.id,
    payload.label,
    payload.raw_cookie,
    payload.proxy_url,
  )
}

#[tauri::command]
fn delete_muse_account(state: State<'_, AppState>, account_id: String) -> Result<(), String> {
  state.db.delete_muse_account(&account_id)
}

#[tauri::command]
async fn test_muse_account(
  state: State<'_, AppState>,
  account_id: String,
) -> Result<AccountTestResult, String> {
  let secret = state
    .db
    .get_muse_account_secret(&account_id)?
    .ok_or_else(|| "Muse account not found".to_string())?;

  if secret.cookie_header.trim().is_empty() {
    state.db.update_muse_account_status(
      &account_id,
      "expired",
      None,
      None,
      None,
      None,
      Some("Cookie kosong".to_string()),
    )?;
    let acc = state
      .db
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

  let proxy_parsed = secret
    .proxy_url
    .as_deref()
    .and_then(|s| url::Url::parse(s).ok());

  let auth_res = protocol_muse::auth_check(proxy_parsed.as_ref(), &secret.cookie_header).await;
  let (ok, message) = match auth_res {
    ProtocolOutcome::Ok(_) => {
      // Fetch quota status as well
      match protocol_muse::fetch_account_status(proxy_parsed.as_ref(), &secret.cookie_header).await
      {
        ProtocolOutcome::Ok(status) => {
          state.db.update_muse_account_status(
            &account_id,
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
          state.db.update_muse_account_status(
            &account_id,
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
      state.db.update_muse_account_status(
        &account_id,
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
      state.db.update_muse_account_status(
        &account_id,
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
      state.db.update_muse_account_status(
        &account_id,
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

  let acc = state
    .db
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

#[tauri::command]
async fn refresh_all_quotas(state: State<'_, AppState>) -> Result<Vec<MuseAccountView>, String> {
  let accounts = state.db.list_muse_accounts()?;
  for acc in accounts {
    if !acc.has_cookie {
      continue;
    }
    if let Ok(Some(secret)) = state.db.get_muse_account_secret(&acc.id) {
      if secret.cookie_header.trim().is_empty() {
        continue;
      }
      let proxy_parsed = secret
        .proxy_url
        .as_deref()
        .and_then(|s| url::Url::parse(s).ok());
      if let ProtocolOutcome::Ok(status) =
        protocol_muse::fetch_account_status(proxy_parsed.as_ref(), &secret.cookie_header).await
      {
        let _ = state.db.update_muse_account_status(
          &acc.id,
          "authenticated",
          None,
          status.quota_text,
          status.quota_percent,
          status.quota_detail,
          None,
        );
      }
    }
  }
  state.db.list_muse_accounts()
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
  app: AppHandle,
  state: State<'_, AppState>,
  payload: StartDiscussionPayload,
) -> Result<(), String> {
  let db = Arc::clone(&state.db);
  let orch = Arc::clone(&state.orchestrator);
  tauri::async_runtime::spawn(async move {
    if let Err(err) = orchestrator::run_discussion(
      app.clone(),
      db,
      orch,
      payload.room_id,
      payload.prompt,
      payload.mode,
      payload.target_agent_ids,
      payload.max_rounds,
    )
    .await
    {
      let _ = app.emit(
        "warroom:event",
        WarRoomEvent::TickerLog {
          id: uuid::Uuid::new_v4().to_string(),
          timestamp: chrono::Local::now().format("%H:%M:%S").to_string(),
          text: format!("Discussion error: {err}"),
          kind: "error".to_string(),
        },
      );
    }
  });
  Ok(())
}

#[tauri::command]
fn control_roundtable(
  app: AppHandle,
  state: State<'_, AppState>,
  room_id: String,
  action: String, // "pause" | "resume" | "stop"
) -> Result<(), String> {
  let Some(ctrl) = state.orchestrator.get_room(&room_id) else {
    return Ok(());
  };
  match action.as_str() {
    "pause" => {
      ctrl.paused.store(true, Ordering::SeqCst);
      let _ = app.emit(
        "warroom:event",
        WarRoomEvent::RoundState {
          room_id: room_id.clone(),
          running: true,
          paused: true,
          current_round: 0,
          max_rounds: 0,
          mode: "roundtable".to_string(),
        },
      );
    }
    "resume" => {
      ctrl.paused.store(false, Ordering::SeqCst);
      let _ = app.emit(
        "warroom:event",
        WarRoomEvent::RoundState {
          room_id: room_id.clone(),
          running: true,
          paused: false,
          current_round: 0,
          max_rounds: 0,
          mode: "roundtable".to_string(),
        },
      );
    }
    "stop" => {
      ctrl.stopped.store(true, Ordering::SeqCst);
      ctrl.paused.store(false, Ordering::SeqCst);
    }
    _ => {}
  }
  Ok(())
}

#[tauri::command]
fn intervene_roundtable(
  app: AppHandle,
  state: State<'_, AppState>,
  room_id: String,
  note: String,
) -> Result<(), String> {
  if let Some(ctrl) = state.orchestrator.get_room(&room_id) {
    if let Ok(mut guard) = ctrl.interventions.lock() {
      guard.push(note.clone());
    }
  }
  let settings = state.db.get_settings().unwrap_or_default();
  let msg = ChatMessage {
    id: uuid::Uuid::new_v4().to_string(),
    room_id: room_id.clone(),
    sender_type: "user".to_string(),
    agent_id: None,
    agent_name: Some(format!("{} (Intervention)", settings.owner_name)),
    agent_role: Some("Live Steering".to_string()),
    agent_color: Some("#facc15".to_string()),
    content: note,
    provider_used: Some("user".to_string()),
    round_num: 0,
    mode: Some("intervention".to_string()),
    latency_ms: None,
    receipts: vec!["👀".to_string()],
    created_at: chrono::Utc::now().to_rfc3339(),
  };
  state.db.insert_message(&msg)?;
  let _ = app.emit("warroom:event", WarRoomEvent::MessageCreated { message: msg });
  Ok(())
}

#[tauri::command]
fn toggle_message_receipt(
  app: AppHandle,
  state: State<'_, AppState>,
  room_id: String,
  message_id: String,
  emoji: String,
) -> Result<Vec<String>, String> {
  let receipts = state.db.update_message_receipts(&message_id, &emoji, true)?;
  let _ = app.emit(
    "warroom:event",
    WarRoomEvent::MessageReceiptUpdated {
      message_id,
      room_id,
      receipts: receipts.clone(),
    },
  );
  Ok(receipts)
}

#[tauri::command]
fn save_shared_note(state: State<'_, AppState>, note: SharedNote) -> Result<SharedNote, String> {
  state.db.upsert_note(note)
}

#[tauri::command]
fn delete_shared_note(state: State<'_, AppState>, id: String) -> Result<(), String> {
  state.db.delete_note(&id)
}

#[tauri::command]
fn save_settings(state: State<'_, AppState>, settings: AppSettings) -> Result<AppSettings, String> {
  state.db.save_settings(&settings)?;
  Ok(settings)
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
      let db = Database::open(&data_dir).expect("Failed to initialize Muse Hub SQLite database");
      app.manage(AppState {
        db: Arc::new(db),
        orchestrator: Arc::new(OrchestratorState::new()),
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
      save_settings,
    ])
    .run(tauri::generate_context!())
    .expect("error while running Muse Hub");
}
