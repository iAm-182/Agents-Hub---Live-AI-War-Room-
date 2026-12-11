use crate::events::{EventHub, WarRoomEvent};
use crate::orchestrator::{self, OrchestratorState};
use crate::protocol_client::ProtocolOutcome;
use crate::protocol_muse::{self, MuseInlineAutoApprove};
use crate::storage::{
  resolve_effective_proxy, ChatMessage, Database, HubSyncBundle, SharedNote,
};
use crate::watcher::WatcherControl;
use chrono::Utc;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use uuid::Uuid;

const MAX_HEADER_BYTES: usize = 16 * 1024;
const MAX_BODY_BYTES: usize = 8 * 1024 * 1024;

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct BridgeStatus {
  pub local_enabled: bool,
  pub local_listening: bool,
  pub local_url: String,
  pub local_error: Option<String>,
  pub relay_url: Option<String>,
  pub relay_connected: bool,
  pub relay_last_poll_at: Option<String>,
  pub relay_last_error: Option<String>,
  pub poller_enabled: bool,
  pub poller_active: bool,
  pub poller_last_check_at: Option<String>,
  pub poller_last_error: Option<String>,
  pub commands_handled: u64,
  pub last_command_summary: Option<String>,
  #[serde(default)]
  pub tunnel_connected: bool,
  #[serde(default)]
  pub tunnel_client: Option<String>,
}

#[derive(Clone)]
pub struct BridgeContext {
  pub events: Arc<EventHub>,
  pub db: Arc<Database>,
  pub orch: Arc<OrchestratorState>,
  pub watcher: Arc<WatcherControl>,
  pub status: Arc<Mutex<BridgeStatus>>,
}

impl BridgeContext {
  pub fn new(
    events: Arc<EventHub>,
    db: Arc<Database>,
    orch: Arc<OrchestratorState>,
    watcher: Arc<WatcherControl>,
    status: Arc<Mutex<BridgeStatus>>,
  ) -> Self {
    Self {
      events,
      db,
      orch,
      watcher,
      status,
    }
  }

  fn update_status<F: FnOnce(&mut BridgeStatus)>(&self, f: F) {
    if let Ok(mut guard) = self.status.lock() {
      f(&mut guard);
    }
  }

  fn record_command(&self, summary: impl Into<String>) {
    let text = summary.into();
    self.update_status(|s| {
      s.commands_handled = s.commands_handled.saturating_add(1);
      s.last_command_summary = Some(text.clone());
    });
  }
}

pub fn apply_room_control(
  events: &EventHub,
  orch: &OrchestratorState,
  room_id: &str,
  action: &str,
) -> Result<(), String> {
  let Some(ctrl) = orch.get_room(room_id) else {
    return Ok(());
  };
  match action {
    "pause" => {
      ctrl.paused.store(true, Ordering::SeqCst);
      events.emit(WarRoomEvent::RoundState {
        room_id: room_id.to_string(),
        running: true,
        paused: true,
        current_round: 0,
        max_rounds: 0,
        mode: "roundtable".to_string(),
      });
    }
    "resume" => {
      ctrl.paused.store(false, Ordering::SeqCst);
      events.emit(WarRoomEvent::RoundState {
        room_id: room_id.to_string(),
        running: true,
        paused: false,
        current_round: 0,
        max_rounds: 0,
        mode: "roundtable".to_string(),
      });
    }
    "stop" => {
      ctrl.stopped.store(true, Ordering::SeqCst);
      ctrl.paused.store(false, Ordering::SeqCst);
    }
    other => {
      return Err(format!("Unknown control action: {other}"));
    }
  }
  Ok(())
}

pub fn apply_room_intervention(
  events: &EventHub,
  db: &Database,
  orch: &OrchestratorState,
  room_id: &str,
  note: &str,
) -> Result<(), String> {
  if let Some(ctrl) = orch.get_room(room_id) {
    if let Ok(mut guard) = ctrl.interventions.lock() {
      guard.push(note.to_string());
    }
  }
  let settings = db.get_settings().unwrap_or_default();
  let msg = ChatMessage {
    id: Uuid::new_v4().to_string(),
    room_id: room_id.to_string(),
    sender_type: "user".to_string(),
    agent_id: None,
    agent_name: Some(format!("{} (Intervention)", settings.owner_name)),
    agent_role: Some("Live Steering".to_string()),
    agent_color: Some("#facc15".to_string()),
    content: note.to_string(),
    provider_used: Some("user".to_string()),
    round_num: 0,
    mode: Some("intervention".to_string()),
    latency_ms: None,
    receipts: vec!["👀".to_string()],
    created_at: Utc::now().to_rfc3339(),
  };
  db.insert_message(&msg)?;
  events.emit(WarRoomEvent::MessageCreated { message: msg });
  Ok(())
}

pub fn spawn_bridge_tasks(
  ctx: BridgeContext,
  enable_local_http: bool,
  enable_relay_client: bool,
) {
  if enable_local_http {
    let http_ctx = ctx.clone();
    tokio::spawn(async move {
      run_local_http_loop(http_ctx).await;
    });
  }

  if enable_relay_client {
    let relay_ctx = ctx.clone();
    tokio::spawn(async move {
      run_worker_relay_loop(relay_ctx).await;
    });
  }

  let poller_ctx = ctx;
  tokio::spawn(async move {
    run_muse_poller_loop(poller_ctx).await;
  });
}

pub fn constant_time_eq(a: &str, b: &str) -> bool {
  let ab = a.as_bytes();
  let bb = b.as_bytes();
  if ab.len() != bb.len() || ab.is_empty() {
    return false;
  }
  let mut diff = 0u8;
  for (x, y) in ab.iter().zip(bb.iter()) {
    diff |= x ^ y;
  }
  diff == 0
}

fn build_hub_status_payload(ctx: &BridgeContext) -> Result<Value, String> {
  let settings = ctx.db.get_settings()?;
  let rooms = ctx.db.list_rooms()?;
  let agents = ctx.db.list_agents()?;
  let notes = ctx.db.list_notes()?;
  let accounts = ctx.db.list_muse_accounts()?;
  let killua_logs = ctx.db.list_killua_logs(8)?;
  let running_rooms: Vec<String> = ctx
    .orch
    .controls
    .lock()
    .map(|g| g.keys().cloned().collect())
    .unwrap_or_default();
  let mut bridge = ctx
    .status
    .lock()
    .map(|s| s.clone())
    .unwrap_or_default();
  let (t_conn, t_client) = crate::tunnel_bridge::global_tunnel().status();
  bridge.tunnel_connected = t_conn;
  bridge.tunnel_client = t_client;

  let enabled_agents: Vec<Value> = agents
    .iter()
    .filter(|a| a.enabled)
    .map(|a| {
      json!({
        "id": a.id,
        "name": a.name,
        "codename": a.codename,
        "role": a.role,
        "division": a.division,
        "isCommander": a.is_commander,
        "hasMuseAccount": a.muse_account_id.as_ref().is_some_and(|id| !id.trim().is_empty()),
        "hasFallback": a.fallback_provider_id.as_ref().is_some_and(|id| !id.trim().is_empty()),
        "messageCount": a.message_count,
      })
    })
    .collect();

  let authenticated_accounts = accounts
    .iter()
    .filter(|a| a.auth_status == "authenticated")
    .count();

  Ok(json!({
    "ok": true,
    "service": "agents-hub-bridge",
    "timestamp": Utc::now().to_rfc3339(),
    "teamName": settings.team_name,
    "ownerName": settings.owner_name,
    "sandboxMode": settings.sandbox_mode,
    "runningRooms": running_rooms,
    "rooms": rooms.iter().map(|r| json!({
      "id": r.id,
      "name": r.name,
      "mode": r.mode,
      "topic": r.topic,
      "maxRounds": r.max_rounds,
    })).collect::<Vec<_>>(),
    "agentCount": enabled_agents.len(),
    "agents": enabled_agents,
    "museAccountsTotal": accounts.len(),
    "museAccountsAuthenticated": authenticated_accounts,
    "notesCount": notes.len(),
    "recentKilluaLogs": killua_logs,
    "bridge": bridge,
  }))
}

fn resolve_room_id(db: &Database, requested: Option<&str>) -> Result<String, String> {
  let rooms = db.list_rooms()?;
  if rooms.is_empty() {
    return Err("Tidak ada channel/room di War Room".to_string());
  }
  if let Some(req) = requested.map(str::trim).filter(|s| !s.is_empty()) {
    if let Some(found) = rooms
      .iter()
      .find(|r| r.id == req || r.name.eq_ignore_ascii_case(req))
    {
      return Ok(found.id.clone());
    }
    return Err(format!("Room '{req}' tidak ditemukan"));
  }
  Ok(rooms[0].id.clone())
}

fn parse_query_params(query: &str) -> HashMap<String, String> {
  let mut out = HashMap::new();
  for pair in query.split('&') {
    if pair.trim().is_empty() {
      continue;
    }
    let (k, v) = pair.split_once('=').unwrap_or((pair, ""));
    let key = url_decode_lossy(k.trim());
    let val = url_decode_lossy(v.trim());
    out.insert(key, val);
  }
  out
}

fn url_decode_lossy(input: &str) -> String {
  let plus_fixed = input.replace('+', " ");
  let mut bytes = Vec::with_capacity(plus_fixed.len());
  let raw = plus_fixed.as_bytes();
  let mut i = 0;
  while i < raw.len() {
    if raw[i] == b'%' && i + 2 < raw.len() {
      if let Ok(hex_str) = std::str::from_utf8(&raw[i + 1..i + 3]) {
        if let Ok(val) = u8::from_str_radix(hex_str, 16) {
          bytes.push(val);
          i += 3;
          continue;
        }
      }
    }
    bytes.push(raw[i]);
    i += 1;
  }
  String::from_utf8_lossy(&bytes).to_string()
}

pub async fn execute_bridge_request(
  ctx: &BridgeContext,
  method: &str,
  path: &str,
  query: &str,
  body: Value,
) -> (u16, Value) {
  let clean_method = method.trim().to_ascii_uppercase();
  let clean_path = path.split('?').next().unwrap_or(path).trim_end_matches('/');
  let params = parse_query_params(query);

  if clean_path == "/health" && clean_method == "GET" {
    return (
      200,
      json!({
        "ok": true,
        "service": "agents-hub-bridge",
        "timestamp": Utc::now().to_rfc3339(),
      }),
    );
  }

  match (clean_method.as_str(), clean_path) {
    ("GET", "/api/hub/status") => match build_hub_status_payload(ctx) {
      Ok(val) => {
        ctx.record_command("GET /api/hub/status");
        (200, val)
      }
      Err(e) => (500, json!({ "ok": false, "error": e })),
    },

    ("GET", "/api/hub/logs") => {
      let room_req = params.get("roomId").map(String::as_str);
      let limit = params
        .get("limit")
        .and_then(|s| s.parse::<i64>().ok())
        .unwrap_or(25)
        .clamp(1, 100);
      match resolve_room_id(&ctx.db, room_req) {
        Ok(room_id) => match (
          ctx.db.list_messages(&room_id, limit),
          ctx.db.list_killua_logs(10),
        ) {
          (Ok(messages), Ok(killua_logs)) => {
            ctx.record_command(format!("GET /api/hub/logs (room={room_id})"));
            (
              200,
              json!({
                "ok": true,
                "roomId": room_id,
                "messages": messages,
                "killuaLogs": killua_logs,
              }),
            )
          }
          (Err(e), _) | (_, Err(e)) => (500, json!({ "ok": false, "error": e })),
        },
        Err(e) => (404, json!({ "ok": false, "error": e })),
      }
    }

    ("GET", "/api/hub/notes") => match ctx.db.list_notes() {
      Ok(notes) => {
        ctx.record_command("GET /api/hub/notes");
        (200, json!({ "ok": true, "notes": notes }))
      }
      Err(e) => (500, json!({ "ok": false, "error": e })),
    },

    ("POST", "/api/hub/notes") => {
      let title = body
        .get("title")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("Catatan Smiley (WA)")
        .to_string();
      let content = body
        .get("content")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .unwrap_or("")
        .to_string();
      if content.is_empty() {
        return (400, json!({ "ok": false, "error": "Field 'content' wajib diisi" }));
      }
      let now = Utc::now().to_rfc3339();
      let note = SharedNote {
        id: Uuid::new_v4().to_string(),
        room_id: body
          .get("roomId")
          .and_then(|v| v.as_str())
          .map(ToString::to_string),
        title: title.clone(),
        content,
        tags: body
          .get("tags")
          .and_then(|v| v.as_str())
          .unwrap_or("smiley,whatsapp")
          .to_string(),
        pinned: body.get("pinned").and_then(|v| v.as_bool()).unwrap_or(true),
        created_at: now.clone(),
        updated_at: now,
      };
      match ctx.db.upsert_note(note) {
        Ok(saved) => {
          ctx.record_command(format!("POST /api/hub/notes ({title})"));
          (200, json!({ "ok": true, "note": saved }))
        }
        Err(e) => (500, json!({ "ok": false, "error": e })),
      }
    }

    ("POST", "/api/hub/control") => {
      let action = body
        .get("action")
        .and_then(|v| v.as_str())
        .map(|s| s.trim().to_ascii_lowercase())
        .unwrap_or_default();
      let room_req = body.get("roomId").and_then(|v| v.as_str());
      let room_id = match resolve_room_id(&ctx.db, room_req) {
        Ok(id) => id,
        Err(e) => return (404, json!({ "ok": false, "error": e })),
      };
      match action.as_str() {
        "pause" | "resume" | "stop" => {
          if let Err(e) = apply_room_control(&ctx.events, &ctx.orch, &room_id, &action) {
            return (400, json!({ "ok": false, "error": e }));
          }
          ctx.record_command(format!("POST /api/hub/control ({action})"));
          (200, json!({ "ok": true, "roomId": room_id, "action": action }))
        }
        "intervene" => {
          let note = body
            .get("note")
            .or_else(|| body.get("message"))
            .and_then(|v| v.as_str())
            .map(str::trim)
            .unwrap_or("");
          if note.is_empty() {
            return (400, json!({ "ok": false, "error": "Field 'note' wajib diisi untuk intervene" }));
          }
          match apply_room_intervention(&ctx.events, &ctx.db, &ctx.orch, &room_id, note) {
            Ok(_) => {
              ctx.record_command("POST /api/hub/control (intervene)");
              (200, json!({ "ok": true, "roomId": room_id, "action": "intervene" }))
            }
            Err(e) => (500, json!({ "ok": false, "error": e })),
          }
        }
        _ => (
          400,
          json!({ "ok": false, "error": "action harus pause | resume | stop | intervene" }),
        ),
      }
    }

    ("POST", "/api/hub/discuss") => {
      let prompt = body
        .get("prompt")
        .or_else(|| body.get("message"))
        .and_then(|v| v.as_str())
        .map(str::trim)
        .unwrap_or("")
        .to_string();
      if prompt.is_empty() {
        return (400, json!({ "ok": false, "error": "Field 'prompt' wajib diisi" }));
      }
      let room_req = body.get("roomId").and_then(|v| v.as_str());
      let room_id = match resolve_room_id(&ctx.db, room_req) {
        Ok(id) => id,
        Err(e) => return (404, json!({ "ok": false, "error": e })),
      };
      let mode_override = body
        .get("mode")
        .and_then(|v| v.as_str())
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty());
      let max_rounds_override = body.get("maxRounds").and_then(|v| v.as_i64());
      let target_agent_ids = body
        .get("targetAgentIds")
        .and_then(|v| v.as_array())
        .map(|arr| {
          arr
            .iter()
            .filter_map(|x| x.as_str().map(ToString::to_string))
            .collect::<Vec<String>>()
        })
        .filter(|v| !v.is_empty());
      let wait_secs = body
        .get("waitSecs")
        .and_then(|v| v.as_u64())
        .unwrap_or(15)
        .clamp(0, 18);

      let started_at = Utc::now().to_rfc3339();
      let events_cl = Arc::clone(&ctx.events);
      let db_cl = Arc::clone(&ctx.db);
      let orch_cl = Arc::clone(&ctx.orch);
      let room_cl = room_id.clone();
      let mode_cl = mode_override.clone();
      let prompt_cl = prompt.clone();

      ctx.record_command(format!(
        "POST /api/hub/discuss ({})",
        prompt.chars().take(48).collect::<String>()
      ));

      let handle = tokio::spawn(async move {
        orchestrator::run_discussion(
          events_cl,
          db_cl,
          orch_cl,
          room_cl,
          prompt_cl,
          mode_cl,
          target_agent_ids,
          max_rounds_override,
        )
        .await
      });

      if wait_secs == 0 {
        return (
          202,
          json!({
            "ok": true,
            "status": "started",
            "roomId": room_id,
            "mode": mode_override,
            "startedAt": started_at,
            "hint": "Diskusi berjalan di background. Cek hasil via GET /api/hub/logs"
          }),
        );
      }

      let mut handle = handle;
      tokio::select! {
        res = &mut handle => {
          let msgs = ctx.db.list_messages(&room_id, 30).unwrap_or_default();
          let replies: Vec<ChatMessage> = msgs
            .into_iter()
            .filter(|m| m.created_at >= started_at && m.sender_type == "agent")
            .collect();
          match res {
            Ok(Ok(())) => (200, json!({
              "ok": true,
              "status": "completed",
              "roomId": room_id,
              "mode": mode_override,
              "replies": replies,
            })),
            Ok(Err(e)) => (500, json!({
              "ok": false,
              "status": "error",
              "roomId": room_id,
              "error": e,
              "partialReplies": replies,
            })),
            Err(e) => (500, json!({
              "ok": false,
              "status": "error",
              "roomId": room_id,
              "error": format!("Task panic/cancelled: {e}"),
            })),
          }
        }
        _ = tokio::time::sleep(Duration::from_secs(wait_secs)) => {
          let msgs = ctx.db.list_messages(&room_id, 20).unwrap_or_default();
          let partial: Vec<ChatMessage> = msgs
            .into_iter()
            .filter(|m| m.created_at >= started_at && m.sender_type == "agent")
            .collect();
          (202, json!({
            "ok": true,
            "status": "running",
            "roomId": room_id,
            "mode": mode_override,
            "startedAt": started_at,
            "partialReplies": partial,
            "hint": "Diskusi masih berjalan. Ambil hasil akhir via GET /api/hub/logs"
          }))
        }
      }
    }

    ("GET", "/api/watcher/status") => {
      let st = ctx.watcher.snapshot(&ctx.db);
      let reports = ctx.db.list_watch_reports(20).unwrap_or_default();
      ctx.record_command("GET /api/watcher/status");
      (
        200,
        json!({
          "ok": true,
          "status": st,
          "reports": reports,
        }),
      )
    }

    ("POST", "/api/watcher/enqueue") => {
      let url = body
        .get("url")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .unwrap_or("");
      match ctx.watcher.enqueue_url(url) {
        Ok(qlen) => {
          ctx.record_command(format!("POST /api/watcher/enqueue ({url})"));
          (200, json!({ "ok": true, "queueLen": qlen, "url": url }))
        }
        Err(e) => (400, json!({ "ok": false, "error": e })),
      }
    }

    ("POST", "/api/hub/approve-all") => {
      let settings = ctx.db.get_settings().unwrap_or_default();
      let agents = ctx.db.list_agents().unwrap_or_default();
      let mut targets: Vec<(String, String, Option<url::Url>, String)> = Vec::new();
      let mut seen_acc = std::collections::HashSet::new();
      for ag in agents.into_iter().filter(|a| a.enabled) {
        if let Some(acc_id) = ag.muse_account_id {
          if seen_acc.insert(acc_id.clone()) {
            if let Ok(Some(acc)) = ctx.db.get_muse_account_secret(&acc_id) {
              if !acc.cookie_header.trim().is_empty() {
                let p = crate::storage::resolve_effective_proxy(acc.proxy_url.as_deref(), &settings);
                targets.push((ag.name, acc_id, p, acc.cookie_header));
              }
            }
          }
        }
      }
      if let Some(owner_acc_id) = settings.owner_muse_account_id.clone() {
        if seen_acc.insert(owner_acc_id.clone()) {
          if let Ok(Some(acc)) = ctx.db.get_muse_account_secret(&owner_acc_id) {
            if !acc.cookie_header.trim().is_empty() {
              let p = crate::storage::resolve_effective_proxy(acc.proxy_url.as_deref(), &settings);
              targets.push((settings.owner_name.clone(), owner_acc_id, p, acc.cookie_header));
            }
          }
        }
      }
      let futs = targets.into_iter().map(|(name, acc_id, proxy, cookie)| async move {
        match crate::tunnel_bridge::call_muse_approve_or_tunnel(proxy.as_ref(), &cookie).await {
          Ok(n) => json!({ "agent": name, "accountId": acc_id, "approvedCount": n, "ok": true }),
          Err(e) => json!({ "agent": name, "accountId": acc_id, "approvedCount": 0, "ok": false, "error": e }),
        }
      });
      let results = futures_util::future::join_all(futs).await;
      let total: usize = results
        .iter()
        .filter_map(|v| v.get("approvedCount").and_then(|x| x.as_u64()))
        .map(|n| n as usize)
        .sum();
      ctx.record_command(format!("POST /api/hub/approve-all (total={total})"));
      (200, json!({ "ok": true, "totalApproved": total, "results": results }))
    }

    ("POST", "/api/watcher/check-now") => {
      let ev_cl = Arc::clone(&ctx.events);
      let db_cl = Arc::clone(&ctx.db);
      let w_cl = Arc::clone(&ctx.watcher);
      ctx.record_command("POST /api/watcher/check-now");
      tokio::spawn(async move {
        let _ = crate::watcher::run_single_watch_cycle(&ev_cl, &db_cl, &w_cl, true).await;
      });
      (202, json!({ "ok": true, "status": "triggered" }))
    }

    ("GET", "/api/sync/export") => {
      let include_secrets = params
        .get("includeSecrets")
        .map(|s| s == "1" || s.eq_ignore_ascii_case("true"))
        .unwrap_or(false);
      match ctx.db.export_sync_bundle("bridge", false, include_secrets) {
        Ok(bundle) => {
          ctx.record_command("GET /api/sync/export");
          (200, serde_json::to_value(bundle).unwrap_or(Value::Null))
        }
        Err(e) => (500, json!({ "ok": false, "error": e })),
      }
    }

    ("POST", "/api/sync/import") => match serde_json::from_value::<HubSyncBundle>(body) {
      Ok(bundle) => match ctx.db.merge_sync_bundle(bundle) {
        Ok(stats) => {
          ctx.record_command("POST /api/sync/import");
          (200, serde_json::to_value(stats).unwrap_or(Value::Null))
        }
        Err(e) => (500, json!({ "ok": false, "error": e })),
      },
      Err(e) => (400, json!({ "ok": false, "error": format!("Invalid HubSyncBundle: {e}") })),
    },

    _ => (
      404,
      json!({ "ok": false, "error": format!("Endpoint tidak dikenal: {clean_method} {clean_path}") }),
    ),
  }
}

async fn run_local_http_loop(ctx: BridgeContext) {
  let mut bound_port: u16 = 0;
  let mut listener: Option<TcpListener> = None;

  loop {
    let settings = ctx.db.get_settings().unwrap_or_default();
    if !settings.hub_bridge_enabled {
      listener = None;
      bound_port = 0;
      ctx.update_status(|s| {
        s.local_enabled = false;
        s.local_listening = false;
        s.local_error = None;
      });
      tokio::time::sleep(Duration::from_secs(2)).await;
      continue;
    }

    let port = if settings.hub_bridge_port == 0 {
      4789
    } else {
      settings.hub_bridge_port
    };
    let local_url = format!("http://127.0.0.1:{port}");

    if listener.is_none() || bound_port != port {
      listener = None;
      match TcpListener::bind(("127.0.0.1", port)).await {
        Ok(l) => {
          bound_port = port;
          listener = Some(l);
          ctx.update_status(|s| {
            s.local_enabled = true;
            s.local_listening = true;
            s.local_url = local_url.clone();
            s.local_error = None;
          });
        }
        Err(e) => {
          ctx.update_status(|s| {
            s.local_enabled = true;
            s.local_listening = false;
            s.local_url = local_url.clone();
            s.local_error = Some(format!("Gagal bind 127.0.0.1:{port}: {e}"));
          });
          tokio::time::sleep(Duration::from_secs(4)).await;
          continue;
        }
      }
    }

    let Some(ref l) = listener else {
      tokio::time::sleep(Duration::from_secs(1)).await;
      continue;
    };

    tokio::select! {
      accept_res = l.accept() => {
        if let Ok((stream, _)) = accept_res {
          let req_ctx = ctx.clone();
          tokio::spawn(async move {
            handle_http_client(stream, req_ctx).await;
          });
        }
      }
      _ = tokio::time::sleep(Duration::from_secs(2)) => {}
    }
  }
}

async fn handle_http_client(mut stream: TcpStream, ctx: BridgeContext) {
  let mut buf = Vec::with_capacity(4096);
  let mut tmp = [0u8; 4096];
  let header_end;

  loop {
    match tokio::time::timeout(Duration::from_secs(10), stream.read(&mut tmp)).await {
      Ok(Ok(0)) | Err(_) | Ok(Err(_)) => return,
      Ok(Ok(n)) => {
        buf.extend_from_slice(&tmp[..n]);
        if let Some(pos) = find_double_crlf(&buf) {
          header_end = pos;
          break;
        }
        if buf.len() > MAX_HEADER_BYTES {
          let _ = send_http_json(&mut stream, 431, &json!({ "ok": false, "error": "Headers too large" })).await;
          return;
        }
      }
    }
  }

  let head_str = String::from_utf8_lossy(&buf[..header_end]);
  let mut lines = head_str.lines();
  let Some(request_line) = lines.next() else {
    return;
  };
  let mut parts = request_line.split_whitespace();
  let method = parts.next().unwrap_or("GET").to_ascii_uppercase();
  let target = parts.next().unwrap_or("/");
  let (path, query) = target.split_once('?').unwrap_or((target, ""));

  if method == "OPTIONS" {
    let resp = "HTTP/1.1 204 No Content\r\nAccess-Control-Allow-Origin: *\r\nAccess-Control-Allow-Headers: Authorization, Content-Type, X-Hub-Token\r\nAccess-Control-Allow-Methods: GET, POST, OPTIONS\r\nConnection: close\r\n\r\n";
    let _ = stream.write_all(resp.as_bytes()).await;
    return;
  }

  let mut content_length: usize = 0;
  let mut bearer_token: Option<String> = None;
  for line in lines {
    if let Some((k, v)) = line.split_once(':') {
      let key = k.trim().to_ascii_lowercase();
      let val = v.trim();
      if key == "content-length" {
        content_length = val.parse::<usize>().unwrap_or(0);
      } else if key == "authorization" {
        if let Some(t) = val.strip_prefix("Bearer ").or_else(|| val.strip_prefix("bearer ")) {
          bearer_token = Some(t.trim().to_string());
        }
      } else if key == "x-hub-token" && bearer_token.is_none() {
        bearer_token = Some(val.to_string());
      }
    }
  }

  if content_length > MAX_BODY_BYTES {
    let _ = send_http_json(&mut stream, 413, &json!({ "ok": false, "error": "Payload too large" })).await;
    return;
  }

  let body_start = header_end + 4;
  let mut body_bytes = if buf.len() > body_start {
    buf[body_start..].to_vec()
  } else {
    Vec::new()
  };
  while body_bytes.len() < content_length {
    match tokio::time::timeout(Duration::from_secs(10), stream.read(&mut tmp)).await {
      Ok(Ok(0)) | Err(_) | Ok(Err(_)) => break,
      Ok(Ok(n)) => body_bytes.extend_from_slice(&tmp[..n]),
    }
  }
  body_bytes.truncate(content_length);

  if path != "/health" {
    let expected = ctx
      .db
      .get_settings()
      .map(|s| s.hub_bridge_token)
      .unwrap_or_default();
    let provided = bearer_token.as_deref().unwrap_or("");
    if !constant_time_eq(&expected, provided) {
      let _ = send_http_json(
        &mut stream,
        401,
        &json!({ "ok": false, "error": "Unauthorized: invalid or missing Bearer token" }),
      )
      .await;
      return;
    }
  }

  let body_val = if body_bytes.is_empty() {
    Value::Null
  } else {
    match serde_json::from_slice::<Value>(&body_bytes) {
      Ok(v) => v,
      Err(e) => {
        let _ = send_http_json(
          &mut stream,
          400,
          &json!({ "ok": false, "error": format!("Invalid JSON body: {e}") }),
        )
        .await;
        return;
      }
    }
  };

  let (status_code, resp_val) = execute_bridge_request(&ctx, &method, path, query, body_val).await;
  let _ = send_http_json(&mut stream, status_code, &resp_val).await;
}

fn find_double_crlf(buf: &[u8]) -> Option<usize> {
  buf.windows(4).position(|w| w == b"\r\n\r\n")
}

async fn send_http_json(stream: &mut TcpStream, status: u16, body: &Value) -> std::io::Result<()> {
  let reason = match status {
    200 => "OK",
    202 => "Accepted",
    400 => "Bad Request",
    401 => "Unauthorized",
    404 => "Not Found",
    413 => "Payload Too Large",
    431 => "Request Header Fields Too Large",
    _ => "Internal Server Error",
  };
  let payload = serde_json::to_string(body).unwrap_or_else(|_| "{\"ok\":false}".to_string());
  let headers = format!(
    "HTTP/1.1 {status} {reason}\r\n\
Content-Type: application/json; charset=utf-8\r\n\
Content-Length: {}\r\n\
Access-Control-Allow-Origin: *\r\n\
Access-Control-Allow-Headers: Authorization, Content-Type, X-Hub-Token\r\n\
Connection: close\r\n\r\n",
    payload.len()
  );
  stream.write_all(headers.as_bytes()).await?;
  stream.write_all(payload.as_bytes()).await?;
  stream.flush().await
}

fn normalize_relay_base(raw: Option<&str>) -> Option<String> {
  let clean = raw.map(str::trim).filter(|s| !s.is_empty())?;
  let trimmed = clean.trim_end_matches('/');
  if trimmed.starts_with("https://") || trimmed.starts_with("http://") {
    Some(trimmed.to_string())
  } else {
    Some(format!("https://{trimmed}"))
  }
}

async fn run_worker_relay_loop(ctx: BridgeContext) {
  let client = reqwest::Client::builder()
    .timeout(Duration::from_secs(30))
    .no_proxy()
    .build()
    .unwrap_or_else(|_| reqwest::Client::new());

  let mut last_heartbeat = Instant::now() - Duration::from_secs(60);

  loop {
    let settings = ctx.db.get_settings().unwrap_or_default();
    let Some(relay_base) = normalize_relay_base(settings.hub_relay_url.as_deref()) else {
      ctx.update_status(|s| {
        s.relay_url = None;
        s.relay_connected = false;
        s.relay_last_error = None;
      });
      tokio::time::sleep(Duration::from_secs(3)).await;
      continue;
    };

    let token = settings.hub_bridge_token.clone();
    if token.trim().is_empty() {
      ctx.update_status(|s| {
        s.relay_url = Some(relay_base.clone());
        s.relay_connected = false;
        s.relay_last_error = Some("Bridge token kosong".to_string());
      });
      tokio::time::sleep(Duration::from_secs(3)).await;
      continue;
    }

    if last_heartbeat.elapsed() >= Duration::from_secs(18) {
      if let Ok(snapshot) = build_hub_status_payload(&ctx) {
        let hb_url = format!("{relay_base}/api/relay/heartbeat");
        let _ = client
          .post(&hb_url)
          .bearer_auth(&token)
          .json(&snapshot)
          .send()
          .await;
      }
      last_heartbeat = Instant::now();
    }

    let poll_url = format!("{relay_base}/api/relay/poll?wait=18");
    match client.get(&poll_url).bearer_auth(&token).send().await {
      Ok(resp) if resp.status().is_success() => {
        let now_str = Utc::now().to_rfc3339();
        ctx.update_status(|s| {
          s.relay_url = Some(relay_base.clone());
          s.relay_connected = true;
          s.relay_last_poll_at = Some(now_str);
          s.relay_last_error = None;
        });

        if let Ok(payload) = resp.json::<Value>().await {
          if let Some(job) = payload.get("job").filter(|j| !j.is_null()) {
            let job_id = job
              .get("id")
              .and_then(|v| v.as_str())
              .unwrap_or("")
              .to_string();
            let method = job
              .get("method")
              .and_then(|v| v.as_str())
              .unwrap_or("GET")
              .to_string();
            let path = job
              .get("path")
              .and_then(|v| v.as_str())
              .unwrap_or("/api/hub/status")
              .to_string();
            let query = job
              .get("query")
              .and_then(|v| v.as_str())
              .unwrap_or("")
              .to_string();
            let body = job.get("body").cloned().unwrap_or(Value::Null);

            if !job_id.is_empty() {
              let exec_ctx = ctx.clone();
              let cl_client = client.clone();
              let cl_base = relay_base.clone();
              let cl_token = token.clone();
              tokio::spawn(async move {
                let (status, result_body) =
                  execute_bridge_request(&exec_ctx, &method, &path, &query, body).await;
                let res_url = format!("{cl_base}/api/relay/result");
                let _ = cl_client
                  .post(&res_url)
                  .bearer_auth(&cl_token)
                  .json(&json!({
                    "id": job_id,
                    "status": status,
                    "body": result_body,
                  }))
                  .send()
                  .await;
              });
            }
          }
        }
      }
      Ok(resp) => {
        let code = resp.status().as_u16();
        let text = resp.text().await.unwrap_or_default();
        ctx.update_status(|s| {
          s.relay_url = Some(relay_base.clone());
          s.relay_connected = false;
          s.relay_last_error = Some(format!("Relay HTTP {code}: {}", text.chars().take(120).collect::<String>()));
        });
        tokio::time::sleep(Duration::from_secs(5)).await;
      }
      Err(e) => {
        ctx.update_status(|s| {
          s.relay_url = Some(relay_base.clone());
          s.relay_connected = false;
          s.relay_last_error = Some(format!("Relay unreachable: {e}"));
        });
        tokio::time::sleep(Duration::from_secs(5)).await;
      }
    }
  }
}

pub async fn test_relay_connection(relay_url: &str, token: &str) -> Result<Value, String> {
  let Some(base) = normalize_relay_base(Some(relay_url)) else {
    return Err("Relay URL kosong".to_string());
  };
  let client = reqwest::Client::builder()
    .timeout(Duration::from_secs(12))
    .no_proxy()
    .build()
    .map_err(|e| format!("HTTP client error: {e}"))?;
  let url = format!("{base}/api/relay/ping");
  let resp = client
    .get(&url)
    .bearer_auth(token.trim())
    .send()
    .await
    .map_err(|e| format!("Gagal konek ke Relay: {e}"))?;
  let status = resp.status().as_u16();
  let val = resp
    .json::<Value>()
    .await
    .unwrap_or_else(|_| json!({ "ok": false }));
  if (200..300).contains(&status) {
    Ok(val)
  } else {
    let err = val
      .get("error")
      .and_then(|v| v.as_str())
      .unwrap_or("Relay auth/endpoint error");
    Err(format!("Relay HTTP {status}: {err}"))
  }
}

pub async fn notify_relay_offline(db: &Database) {
  let Ok(settings) = db.get_settings() else {
    return;
  };
  let Some(relay_base) = normalize_relay_base(settings.hub_relay_url.as_deref()) else {
    return;
  };
  let token = settings.hub_bridge_token.trim().to_string();
  if token.is_empty() {
    return;
  }
  if let Ok(client) = reqwest::Client::builder()
    .timeout(Duration::from_secs(3))
    .no_proxy()
    .build()
  {
    let _ = client
      .post(format!("{relay_base}/api/relay/offline"))
      .bearer_auth(token)
      .json(&json!({ "offline": true }))
      .send()
      .await;
  }
}

pub fn parse_slash_command(raw: &str) -> Option<(String, String, String, Value)> {
  let trimmed = raw.trim();
  let rest = if let Some(r) = trimmed.strip_prefix("/hub") {
    r.trim()
  } else if let Some(r) = trimmed.strip_prefix("[HUB_CMD]") {
    r.trim()
  } else if let Some(r) = trimmed.strip_prefix("[hub_cmd]") {
    r.trim()
  } else {
    return None;
  };
  if rest.is_empty() {
    return Some(("GET".into(), "/api/hub/status".into(), String::new(), Value::Null));
  }

  let (cmd_raw, arg_raw) = match rest.split_once(char::is_whitespace) {
    Some((c, a)) => (c.trim(), a.trim()),
    None => (rest.trim(), ""),
  };
  let cmd = cmd_raw.to_ascii_lowercase();

  match cmd.as_str() {
    "status" | "ping" => Some(("GET".into(), "/api/hub/status".into(), String::new(), Value::Null)),
    "logs" | "history" => Some((
      "GET".into(),
      "/api/hub/logs".into(),
      "limit=12".into(),
      Value::Null,
    )),
    "notes" if arg_raw.is_empty() => {
      Some(("GET".into(), "/api/hub/notes".into(), String::new(), Value::Null))
    }
    "note" => {
      let (title, content) = arg_raw
        .split_once('|')
        .map(|(t, c)| (t.trim(), c.trim()))
        .unwrap_or(("Catatan Smiley (WA)", arg_raw));
      if content.is_empty() {
        return None;
      }
      Some((
        "POST".into(),
        "/api/hub/notes".into(),
        String::new(),
        json!({ "title": title, "content": content, "pinned": true }),
      ))
    }
    "pause" | "resume" | "stop" => Some((
      "POST".into(),
      "/api/hub/control".into(),
      String::new(),
      json!({ "action": cmd }),
    )),
    "watch" => {
      if arg_raw.is_empty() {
        Some((
          "GET".into(),
          "/api/watcher/status".into(),
          String::new(),
          Value::Null,
        ))
      } else {
        Some((
          "POST".into(),
          "/api/watcher/enqueue".into(),
          String::new(),
          json!({ "url": arg_raw }),
        ))
      }
    }
    "intervene" => {
      if arg_raw.is_empty() {
        return None;
      }
      Some((
        "POST".into(),
        "/api/hub/control".into(),
        String::new(),
        json!({ "action": "intervene", "note": arg_raw }),
      ))
    }
    "discuss" | "ask" => {
      if arg_raw.is_empty() {
        return None;
      }
      Some((
        "POST".into(),
        "/api/hub/discuss".into(),
        String::new(),
        json!({ "prompt": arg_raw, "waitSecs": 18 }),
      ))
    }
    "roundtable" | "parallel" | "debate" | "relay" => {
      if arg_raw.is_empty() {
        return None;
      }
      Some((
        "POST".into(),
        "/api/hub/discuss".into(),
        String::new(),
        json!({ "prompt": arg_raw, "mode": cmd, "waitSecs": 18 }),
      ))
    }
    _ => Some((
      "POST".into(),
      "/api/hub/discuss".into(),
      String::new(),
      json!({ "prompt": rest, "waitSecs": 18 }),
    )),
  }
}

fn format_bridge_reply_for_muse(path: &str, status: u16, body: &Value) -> String {
  let ok = (200..300).contains(&status);
  if !ok {
    let err = body
      .get("error")
      .and_then(|v| v.as_str())
      .unwrap_or("Unknown error");
    return format!("[HUB REPLY — ERROR {status}]\n{err}");
  }

  let summary = match path {
    "/api/hub/status" => {
      let team = body.get("teamName").and_then(|v| v.as_str()).unwrap_or("Agents Hub");
      let count = body.get("agentCount").and_then(|v| v.as_u64()).unwrap_or(0);
      let authed = body
        .get("museAccountsAuthenticated")
        .and_then(|v| v.as_u64())
        .unwrap_or(0);
      let running = body
        .get("runningRooms")
        .and_then(|v| v.as_array())
        .map(|a| a.len())
        .unwrap_or(0);
      format!(
        "[HUB STATUS]\nTeam: {team}\nAgen Aktif: {count}\nAkun Muse Auth: {authed}\nDiskusi Berjalan: {running}"
      )
    }
    "/api/hub/discuss" => {
      let st = body.get("status").and_then(|v| v.as_str()).unwrap_or("started");
      let arr = body
        .get("replies")
        .or_else(|| body.get("partialReplies"))
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();
      if arr.is_empty() {
        format!("[HUB DISCUSS — {st}]\nDiskusi sedang berjalan. Kirim `/hub logs` beberapa detik lagi untuk cek balasan.")
      } else {
        let mut lines = vec![format!("[HUB DISCUSS — {st}]")];
        for m in arr.iter().take(6) {
          let name = m.get("agentName").and_then(|v| v.as_str()).unwrap_or("Agent");
          let content = m.get("content").and_then(|v| v.as_str()).unwrap_or("");
          let short: String = content.chars().take(420).collect();
          lines.push(format!("- **{name}**: {short}"));
        }
        lines.join("\n")
      }
    }
    "/api/hub/logs" => {
      let msgs = body
        .get("messages")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();
      let mut lines = vec!["[HUB RECENT LOGS]".to_string()];
      for m in msgs.iter().rev().take(6).rev() {
        let name = m.get("agentName").and_then(|v| v.as_str()).unwrap_or("User");
        let content = m.get("content").and_then(|v| v.as_str()).unwrap_or("");
        let short: String = content.chars().take(280).collect();
        lines.push(format!("- **{name}**: {short}"));
      }
      lines.join("\n")
    }
    _ => format!(
      "[HUB REPLY]\n{}",
      serde_json::to_string_pretty(body).unwrap_or_default()
    ),
  };

  summary.chars().take(3400).collect()
}

fn no_safe_approval(_: &crate::storage::DirectApprovalRequest) -> Option<String> {
  None
}

async fn run_muse_poller_loop(ctx: BridgeContext) {
  let mut active_account_id: Option<String> = None;
  let mut seen_ids: HashSet<String> = HashSet::new();
  let mut initialized_baseline = false;

  loop {
    let settings = ctx.db.get_settings().unwrap_or_default();
    if !settings.hub_muse_poller_enabled {
      initialized_baseline = false;
      seen_ids.clear();
      active_account_id = None;
      ctx.update_status(|s| {
        s.poller_enabled = false;
        s.poller_active = false;
        s.poller_last_error = None;
      });
      tokio::time::sleep(Duration::from_secs(3)).await;
      continue;
    }

    let Some(owner_acc_id) = settings.owner_muse_account_id.clone() else {
      ctx.update_status(|s| {
        s.poller_enabled = true;
        s.poller_active = false;
        s.poller_last_error = Some("Owner Muse Account (Smiley/Killua) belum dipilih".to_string());
      });
      tokio::time::sleep(Duration::from_secs(5)).await;
      continue;
    };

    if active_account_id.as_deref() != Some(owner_acc_id.as_str()) {
      active_account_id = Some(owner_acc_id.clone());
      seen_ids.clear();
      initialized_baseline = false;
    }

    let secret_opt = ctx
      .db
      .get_muse_account_secret(&owner_acc_id)
      .ok()
      .flatten()
      .filter(|s| !s.cookie_header.trim().is_empty());

    let Some(secret) = secret_opt else {
      ctx.update_status(|s| {
        s.poller_enabled = true;
        s.poller_active = false;
        s.poller_last_error = Some("Cookie Muse untuk Smiley/Killua belum diisi".to_string());
      });
      tokio::time::sleep(Duration::from_secs(6)).await;
      continue;
    };

    let proxy = resolve_effective_proxy(secret.proxy_url.as_deref(), &settings);
    match protocol_muse::fetch_chat_history(proxy.as_ref(), &secret.cookie_header, 15).await {
      ProtocolOutcome::Ok(msgs) => {
        let now_str = Utc::now().to_rfc3339();
        ctx.update_status(|s| {
          s.poller_enabled = true;
          s.poller_active = true;
          s.poller_last_check_at = Some(now_str);
          s.poller_last_error = None;
        });

        if !initialized_baseline {
          for m in &msgs {
            seen_ids.insert(m.id.clone());
          }
          initialized_baseline = true;
        } else {
          let mut pending_cmds = Vec::new();
          for m in msgs {
            if seen_ids.insert(m.id.clone()) && m.role == "user" {
              if let Some(parsed) = parse_slash_command(&m.content) {
                pending_cmds.push(parsed);
              }
            }
          }

          for (method, path, query, body) in pending_cmds {
            let (st, resp_val) = execute_bridge_request(&ctx, &method, &path, &query, body).await;
            let reply_text = format_bridge_reply_for_muse(&path, st, &resp_val);
            let aa_flag = AtomicBool::new(false);
            let aa_cfg = MuseInlineAutoApprove {
              enabled: &aa_flag,
              max_rounds: 0,
              pick_decision: &no_safe_approval,
            };
            let _ = protocol_muse::send_and_stream_reply_with_auto_approve(
              proxy.as_ref(),
              &secret.cookie_header,
              &reply_text,
              &[],
              None,
              Some(&aa_cfg),
            )
            .await;
          }
        }
      }
      ProtocolOutcome::NeedsAuth(reason) | ProtocolOutcome::FallbackWebView(reason) => {
        ctx.update_status(|s| {
          s.poller_enabled = true;
          s.poller_active = false;
          s.poller_last_error = Some(reason);
        });
      }
      ProtocolOutcome::NeedsApproval { .. } => {}
    }

    tokio::time::sleep(Duration::from_secs(12)).await;
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn parse_slash_command_variants() {
    let (m, p, _, _) = parse_slash_command("/hub status").expect("status");
    assert_eq!(m, "GET");
    assert_eq!(p, "/api/hub/status");

    let (m, p, _, b) = parse_slash_command("/hub debate Audit API payment gateway").expect("debate");
    assert_eq!(m, "POST");
    assert_eq!(p, "/api/hub/discuss");
    assert_eq!(b["mode"], "debate");
    assert_eq!(b["prompt"], "Audit API payment gateway");

    let (m, p, _, b) = parse_slash_command("[HUB_CMD] note API URL | https://relay.example").expect("note");
    assert_eq!(m, "POST");
    assert_eq!(p, "/api/hub/notes");
    assert_eq!(b["title"], "API URL");
    assert_eq!(b["content"], "https://relay.example");

    assert!(parse_slash_command("halo apa kabar").is_none());
  }

  #[test]
  fn constant_time_token_compare() {
    assert!(constant_time_eq("mhb_abc123", "mhb_abc123"));
    assert!(!constant_time_eq("mhb_abc123", "mhb_abc124"));
    assert!(!constant_time_eq("", ""));
  }
}
