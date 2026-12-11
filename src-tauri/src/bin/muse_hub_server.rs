use muse_hub_lib::events::{EventHub, WarRoomEvent};
use muse_hub_lib::hub_bridge::{self, constant_time_eq, BridgeContext, BridgeStatus};
use muse_hub_lib::orchestrator::{self, OrchestratorState};
use muse_hub_lib::storage::{Agent, AppSettings, Database, Room, SharedNote};
use muse_hub_lib::tunnel_bridge;
use muse_hub_lib::watcher::{self, WatcherControl};
use muse_hub_lib::{
  refresh_all_quotas_db, test_account_by_id, StartDiscussionPayload, UpsertFallbackPayload,
  UpsertMuseAccountPayload,
};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio_tungstenite::tungstenite::handshake::derive_accept_key;
use tokio_tungstenite::tungstenite::protocol::Role;
use tokio_tungstenite::WebSocketStream;

const MAX_HEADER_BYTES: usize = 32 * 1024;
const MAX_BODY_BYTES: usize = 8 * 1024 * 1024;

#[derive(Clone)]
struct ServerState {
  db: Arc<Database>,
  orch: Arc<OrchestratorState>,
  events: Arc<EventHub>,
  watcher: Arc<WatcherControl>,
  bridge_ctx: BridgeContext,
  dist_dir: PathBuf,
}

#[tokio::main]
async fn main() {
  let data_dir = std::env::var("DATA_DIR")
    .map(PathBuf::from)
    .unwrap_or_else(|_| PathBuf::from("/data/workspace/muse-hub/data"));
  let dist_dir = std::env::var("DIST_DIR")
    .map(PathBuf::from)
    .unwrap_or_else(|_| PathBuf::from("/data/workspace/muse-hub/dist"));
  let host = std::env::var("HOST").unwrap_or_else(|_| "0.0.0.0".to_string());
  let port: u16 = std::env::var("PORT")
    .ok()
    .and_then(|s| s.parse().ok())
    .unwrap_or(8799);

  let db = Arc::new(Database::open(&data_dir).expect("Failed opening Muse Hub DB"));

  // Align bridge token with env HUB_BRIDGE_TOKEN if configured
  if let Ok(env_tok) = std::env::var("HUB_BRIDGE_TOKEN") {
    let trimmed = env_tok.trim().to_string();
    if !trimmed.is_empty() {
      if let Ok(mut s) = db.get_settings() {
        if s.hub_bridge_token != trimmed {
          s.hub_bridge_token = trimmed;
          let _ = db.save_settings(&s);
        }
      }
    }
  }

  let orch = Arc::new(OrchestratorState::new());
  let events = Arc::new(EventHub::new());
  let watcher = Arc::new(WatcherControl::new());
  let bridge_status = Arc::new(Mutex::new(BridgeStatus {
    local_enabled: true,
    local_listening: true,
    local_url: format!("http://{host}:{port}"),
    ..Default::default()
  }));

  let bridge_ctx = BridgeContext::new(
    Arc::clone(&events),
    Arc::clone(&db),
    Arc::clone(&orch),
    Arc::clone(&watcher),
    Arc::clone(&bridge_status),
  );

  // Start optional Muse VM backup poller + 2-Agent Nonstop YT/TT Watcher 24/7
  hub_bridge::spawn_bridge_tasks(bridge_ctx.clone(), false, false);
  watcher::spawn_watcher_loop(Arc::clone(&events), Arc::clone(&db), Arc::clone(&watcher));

  let state = ServerState {
    db,
    orch,
    events,
    watcher,
    bridge_ctx,
    dist_dir,
  };

  let bind_addr = format!("{host}:{port}");
  let listener = TcpListener::bind(&bind_addr)
    .await
    .unwrap_or_else(|e| panic!("Failed binding {bind_addr}: {e}"));
  println!("[muse-hub-server] listening on http://{bind_addr}");

  loop {
    tokio::select! {
      res = listener.accept() => {
        if let Ok((stream, _)) = res {
          let st = state.clone();
          tokio::spawn(async move {
            handle_conn(stream, st).await;
          });
        }
      }
      _ = tokio::signal::ctrl_c() => {
        println!("[muse-hub-server] shutting down gracefully");
        break;
      }
    }
  }
}

fn find_double_crlf(buf: &[u8]) -> Option<usize> {
  buf.windows(4).position(|w| w == b"\r\n\r\n")
}

fn query_param(query: &str, key: &str) -> Option<String> {
  for pair in query.split('&') {
    let (k, v) = pair.split_once('=').unwrap_or((pair, ""));
    if k.trim() == key {
      return Some(v.trim().to_string());
    }
  }
  None
}

async fn send_json(stream: &mut TcpStream, status: u16, body: &Value) {
  let payload = serde_json::to_string(body).unwrap_or_else(|_| "{\"ok\":false}".to_string());
  send_bytes(
    stream,
    status,
    "application/json; charset=utf-8",
    payload.as_bytes(),
  )
  .await;
}

async fn send_bytes(stream: &mut TcpStream, status: u16, content_type: &str, body: &[u8]) {
  let reason = match status {
    200 => "OK",
    202 => "Accepted",
    204 => "No Content",
    400 => "Bad Request",
    401 => "Unauthorized",
    404 => "Not Found",
    413 => "Payload Too Large",
    _ => "Internal Server Error",
  };
  let head = format!(
    "HTTP/1.1 {status} {reason}\r\n\
Content-Type: {content_type}\r\n\
Content-Length: {}\r\n\
Access-Control-Allow-Origin: *\r\n\
Access-Control-Allow-Headers: Authorization, Content-Type, X-Hub-Token\r\n\
Access-Control-Allow-Methods: GET, POST, OPTIONS\r\n\
Cache-Control: no-store\r\n\
Connection: close\r\n\r\n",
    body.len()
  );
  let _ = stream.write_all(head.as_bytes()).await;
  let _ = stream.write_all(body).await;
  let _ = stream.flush().await;
}

fn mime_for_path(p: &Path) -> &'static str {
  match p
    .extension()
    .and_then(|e| e.to_str())
    .unwrap_or("")
    .to_ascii_lowercase()
    .as_str()
  {
    "html" => "text/html; charset=utf-8",
    "js" | "mjs" => "application/javascript; charset=utf-8",
    "css" => "text/css; charset=utf-8",
    "svg" => "image/svg+xml",
    "png" => "image/png",
    "jpg" | "jpeg" => "image/jpeg",
    "json" => "application/json; charset=utf-8",
    _ => "application/octet-stream",
  }
}

async fn serve_static(stream: &mut TcpStream, dist_dir: &Path, req_path: &str) {
  let clean_rel = req_path.trim_start_matches('/');
  let rel = if clean_rel.is_empty() {
    "index.html"
  } else {
    clean_rel
  };
  if rel.contains("..") {
    send_json(stream, 404, &json!({ "ok": false, "error": "Not found" })).await;
    return;
  }
  let candidate = dist_dir.join(rel);
  let target = if candidate.is_file() {
    candidate
  } else {
    let fallback = dist_dir.join("index.html");
    if !fallback.is_file() {
      send_json(
        stream,
        404,
        &json!({ "ok": false, "error": "Frontend dist/ belum ada di InstaBox" }),
      )
      .await;
      return;
    }
    fallback
  };
  match tokio::fs::read(&target).await {
    Ok(bytes) => send_bytes(stream, 200, mime_for_path(&target), &bytes).await,
    Err(e) => send_json(stream, 500, &json!({ "ok": false, "error": e.to_string() })).await,
  }
}

async fn handle_sse(mut stream: TcpStream, state: ServerState) {
  let head = "HTTP/1.1 200 OK\r\n\
Content-Type: text/event-stream\r\n\
Cache-Control: no-cache\r\n\
Access-Control-Allow-Origin: *\r\n\
Connection: keep-alive\r\n\r\n";
  if stream.write_all(head.as_bytes()).await.is_err() {
    return;
  }
  let mut rx = state.events.subscribe();
  loop {
    tokio::select! {
      msg = rx.recv() => {
        match msg {
          Ok(ev) => {
            if let Ok(json_str) = serde_json::to_string(&ev) {
              let frame = format!("data: {json_str}\n\n");
              if stream.write_all(frame.as_bytes()).await.is_err() {
                break;
              }
            }
          }
          Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
          Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
        }
      }
      _ = tokio::time::sleep(Duration::from_secs(20)) => {
        if stream.write_all(b": ping\n\n").await.is_err() {
          break;
        }
      }
    }
  }
}

async fn handle_conn(mut stream: TcpStream, state: ServerState) {
  let mut buf = Vec::with_capacity(4096);
  let mut tmp = [0u8; 4096];
  let header_end;
  loop {
    match tokio::time::timeout(Duration::from_secs(12), stream.read(&mut tmp)).await {
      Ok(Ok(0)) | Err(_) | Ok(Err(_)) => return,
      Ok(Ok(n)) => {
        buf.extend_from_slice(&tmp[..n]);
        if let Some(pos) = find_double_crlf(&buf) {
          header_end = pos;
          break;
        }
        if buf.len() > MAX_HEADER_BYTES {
          send_json(&mut stream, 431, &json!({ "ok": false, "error": "Headers too large" })).await;
          return;
        }
      }
    }
  }

  let head_str = String::from_utf8_lossy(&buf[..header_end]);
  let mut lines = head_str.lines();
  let Some(req_line) = lines.next() else {
    return;
  };
  let mut parts = req_line.split_whitespace();
  let method = parts.next().unwrap_or("GET").to_ascii_uppercase();
  let target = parts.next().unwrap_or("/");
  let (path, query) = target.split_once('?').unwrap_or((target, ""));
  let clean_path = path.trim_end_matches('/');
  let clean_path = if clean_path.is_empty() { "/" } else { clean_path };

  if method == "OPTIONS" {
    send_bytes(&mut stream, 204, "text/plain", b"").await;
    return;
  }

  let mut content_length: usize = 0;
  let mut bearer: Option<String> = None;
  let mut sec_ws_key: Option<String> = None;
  for line in lines {
    if let Some((k, v)) = line.split_once(':') {
      let kl = k.trim().to_ascii_lowercase();
      let val = v.trim();
      if kl == "content-length" {
        content_length = val.parse().unwrap_or(0);
      } else if kl == "authorization" {
        if let Some(t) = val.strip_prefix("Bearer ").or_else(|| val.strip_prefix("bearer ")) {
          bearer = Some(t.trim().to_string());
        }
      } else if kl == "x-hub-token" && bearer.is_none() {
        bearer = Some(val.to_string());
      } else if kl == "sec-websocket-key" {
        sec_ws_key = Some(val.to_string());
      }
    }
  }
  if bearer.is_none() {
    bearer = query_param(query, "token");
  }

  if content_length > MAX_BODY_BYTES {
    send_json(&mut stream, 413, &json!({ "ok": false, "error": "Payload too large" })).await;
    return;
  }

  let body_start = header_end + 4;
  let mut body_bytes = if buf.len() > body_start {
    buf[body_start..].to_vec()
  } else {
    Vec::new()
  };
  while body_bytes.len() < content_length {
    match tokio::time::timeout(Duration::from_secs(12), stream.read(&mut tmp)).await {
      Ok(Ok(0)) | Err(_) | Ok(Err(_)) => break,
      Ok(Ok(n)) => body_bytes.extend_from_slice(&tmp[..n]),
    }
  }
  body_bytes.truncate(content_length);

  if clean_path == "/health" && method == "GET" {
    let wst = state.watcher.snapshot(&state.db);
    let (tunnel_connected, tunnel_client) = tunnel_bridge::global_tunnel().status();
    send_json(
      &mut stream,
      200,
      &json!({
        "ok": true,
        "service": "muse-hub-cloud-server",
        "hubOnline": true,
        "tunnelConnected": tunnel_connected,
        "tunnelClient": tunnel_client,
        "watcherActive": wst.runner_active,
        "watcherReports": wst.reports_count,
      }),
    )
    .await;
    return;
  }

  if !clean_path.starts_with("/api/") {
    serve_static(&mut stream, &state.dist_dir, clean_path).await;
    return;
  }

  let expected = state
    .db
    .get_settings()
    .map(|s| s.hub_bridge_token)
    .unwrap_or_default();
  if !constant_time_eq(&expected, bearer.as_deref().unwrap_or("")) {
    send_json(
      &mut stream,
      401,
      &json!({ "ok": false, "error": "Unauthorized: Bearer token salah atau kosong" }),
    )
    .await;
    return;
  }

  if clean_path == "/api/exit-tunnel" && method == "GET" {
    let Some(ws_key) = sec_ws_key else {
      send_json(
        &mut stream,
        400,
        &json!({ "ok": false, "error": "Missing Sec-WebSocket-Key header" }),
      )
      .await;
      return;
    };
    let accept = derive_accept_key(ws_key.as_bytes());
    let resp = format!(
      "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: {accept}\r\n\r\n"
    );
    if stream.write_all(resp.as_bytes()).await.is_err() {
      return;
    }
    let ws = WebSocketStream::from_raw_socket(stream, Role::Server, None).await;
    let client_name = query_param(query, "client").unwrap_or_else(|| "residential-exit".to_string());
    tunnel_bridge::handle_server_tunnel(ws, client_name).await;
    return;
  }

  if clean_path == "/api/events" && method == "GET" {
    handle_sse(stream, state).await;
    return;
  }

  let body: Value = if body_bytes.is_empty() {
    Value::Null
  } else {
    match serde_json::from_slice(&body_bytes) {
      Ok(v) => v,
      Err(e) => {
        send_json(
          &mut stream,
          400,
          &json!({ "ok": false, "error": format!("Invalid JSON: {e}") }),
        )
        .await;
        return;
      }
    }
  };

  if clean_path.starts_with("/api/hub/")
    || clean_path.starts_with("/api/watcher/")
    || clean_path.starts_with("/api/sync/")
  {
    if clean_path == "/api/watcher/clear" && method == "POST" {
      let (st, val) = match state.db.clear_watch_reports() {
        Ok(()) => (200, json!({ "ok": true })),
        Err(e) => (500, json!({ "ok": false, "error": e })),
      };
      send_json(&mut stream, st, &val).await;
      return;
    }
    let (st, val) =
      hub_bridge::execute_bridge_request(&state.bridge_ctx, &method, clean_path, query, body)
        .await;
    send_json(&mut stream, st, &val).await;
    return;
  }

  if clean_path == "/api/relay/ping" && method == "GET" {
    send_json(
      &mut stream,
      200,
      &json!({ "ok": true, "service": "muse-hub-cloud-server", "hubOnline": true }),
    )
    .await;
    return;
  }

  // Full Web UI API mirror of Tauri commands
  let (st, resp) = dispatch_ui_api(&state, &method, clean_path, body).await;
  send_json(&mut stream, st, &resp).await;
}

fn res_json<T: serde::Serialize>(res: Result<T, String>) -> (u16, Value) {
  match res {
    Ok(v) => (200, serde_json::to_value(v).unwrap_or(Value::Null)),
    Err(e) => (400, json!({ "error": e })),
  }
}

async fn dispatch_ui_api(
  state: &ServerState,
  method: &str,
  path: &str,
  body: Value,
) -> (u16, Value) {
  match (method, path) {
    ("GET", "/api/bootstrap") => res_json(state.db.get_bootstrap()),
    ("POST", "/api/agents/save") => match serde_json::from_value::<Agent>(body) {
      Ok(a) => res_json(state.db.upsert_agent(a)),
      Err(e) => (400, json!({ "error": e.to_string() })),
    },
    ("POST", "/api/agents/delete") => {
      let id = body.get("agentId").and_then(|v| v.as_str()).unwrap_or("");
      res_json(state.db.delete_agent(id).map(|_| json!({ "ok": true })))
    }
    ("POST", "/api/agents/reorder") => {
      let ids: Vec<String> = body
        .get("orderedIds")
        .and_then(|v| serde_json::from_value(v.clone()).ok())
        .unwrap_or_default();
      res_json(state.db.reorder_agents(&ids))
    }
    ("POST", "/api/accounts/save") => match serde_json::from_value::<UpsertMuseAccountPayload>(body)
    {
      Ok(p) => res_json(
        state
          .db
          .upsert_muse_account(p.id, p.label, p.raw_cookie, p.proxy_url),
      ),
      Err(e) => (400, json!({ "error": e.to_string() })),
    },
    ("POST", "/api/accounts/delete") => {
      let id = body.get("accountId").and_then(|v| v.as_str()).unwrap_or("");
      res_json(state.db.delete_muse_account(id).map(|_| json!({ "ok": true })))
    }
    ("POST", "/api/accounts/test") => {
      let id = body.get("accountId").and_then(|v| v.as_str()).unwrap_or("");
      res_json(test_account_by_id(&state.db, id).await)
    }
    ("POST", "/api/accounts/refresh-quotas") => res_json(refresh_all_quotas_db(&state.db).await),
    ("POST", "/api/accounts/import-sync") => {
      let raw = body.get("rawJson").and_then(|v| v.as_str()).unwrap_or("");
      let create = body
        .get("createMissingAgents")
        .and_then(|v| v.as_bool())
        .unwrap_or(true);
      res_json(state.db.import_ngewed_sync(raw, create))
    }
    ("GET", "/api/accounts/export-sync") => res_json(state.db.export_ngewed_sync()),
    ("POST", "/api/fallbacks/save") => match serde_json::from_value::<UpsertFallbackPayload>(body) {
      Ok(p) => res_json(state.db.upsert_fallback_provider(
        p.id,
        p.name,
        p.kind,
        p.base_url,
        p.model,
        p.api_key,
        p.is_default,
        p.enabled,
      )),
      Err(e) => (400, json!({ "error": e.to_string() })),
    },
    ("POST", "/api/fallbacks/delete") => {
      let id = body.get("id").and_then(|v| v.as_str()).unwrap_or("");
      res_json(state.db.delete_fallback_provider(id).map(|_| json!({ "ok": true })))
    }
    ("POST", "/api/rooms/save") => match serde_json::from_value::<Room>(body) {
      Ok(r) => res_json(state.db.upsert_room(r)),
      Err(e) => (400, json!({ "error": e.to_string() })),
    },
    ("POST", "/api/rooms/delete") => {
      let id = body.get("roomId").and_then(|v| v.as_str()).unwrap_or("");
      res_json(state.db.delete_room(id).map(|_| json!({ "ok": true })))
    }
    ("POST", "/api/rooms/messages") => {
      let id = body.get("roomId").and_then(|v| v.as_str()).unwrap_or("");
      let limit = body.get("limit").and_then(|v| v.as_i64()).unwrap_or(150);
      res_json(state.db.list_messages(id, limit))
    }
    ("POST", "/api/rooms/clear") => {
      let id = body.get("roomId").and_then(|v| v.as_str()).unwrap_or("");
      res_json(state.db.clear_room_messages(id).map(|_| json!({ "ok": true })))
    }
    ("POST", "/api/discuss") => match serde_json::from_value::<StartDiscussionPayload>(body) {
      Ok(p) => {
        let ev = Arc::clone(&state.events);
        let db = Arc::clone(&state.db);
        let orch = Arc::clone(&state.orch);
        tokio::spawn(async move {
          if let Err(err) = orchestrator::run_discussion(
            Arc::clone(&ev),
            db,
            orch,
            p.room_id,
            p.prompt,
            p.mode,
            p.target_agent_ids,
            p.max_rounds,
          )
          .await
          {
            ev.emit(WarRoomEvent::TickerLog {
              id: uuid::Uuid::new_v4().to_string(),
              timestamp: chrono::Local::now().format("%H:%M:%S").to_string(),
              text: format!("Discussion error: {err}"),
              kind: "error".to_string(),
            });
          }
        });
        (200, json!({ "ok": true }))
      }
      Err(e) => (400, json!({ "error": e.to_string() })),
    },
    ("POST", "/api/control") => {
      let room_id = body.get("roomId").and_then(|v| v.as_str()).unwrap_or("");
      let action = body.get("action").and_then(|v| v.as_str()).unwrap_or("");
      res_json(
        hub_bridge::apply_room_control(&state.events, &state.orch, room_id, action)
          .map(|_| json!({ "ok": true })),
      )
    }
    ("POST", "/api/intervene") => {
      let room_id = body.get("roomId").and_then(|v| v.as_str()).unwrap_or("");
      let note = body.get("note").and_then(|v| v.as_str()).unwrap_or("");
      res_json(
        hub_bridge::apply_room_intervention(&state.events, &state.db, &state.orch, room_id, note)
          .map(|_| json!({ "ok": true })),
      )
    }
    ("POST", "/api/receipts") => {
      let room_id = body
        .get("roomId")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
      let message_id = body
        .get("messageId")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
      let emoji = body.get("emoji").and_then(|v| v.as_str()).unwrap_or("");
      match state.db.update_message_receipts(&message_id, emoji, true) {
        Ok(receipts) => {
          state.events.emit(WarRoomEvent::MessageReceiptUpdated {
            message_id,
            room_id,
            receipts: receipts.clone(),
          });
          (200, serde_json::to_value(receipts).unwrap_or(Value::Null))
        }
        Err(e) => (400, json!({ "error": e })),
      }
    }
    ("POST", "/api/notes/save") => match serde_json::from_value::<SharedNote>(body) {
      Ok(n) => res_json(state.db.upsert_note(n)),
      Err(e) => (400, json!({ "error": e.to_string() })),
    },
    ("POST", "/api/notes/delete") => {
      let id = body.get("id").and_then(|v| v.as_str()).unwrap_or("");
      res_json(state.db.delete_note(id).map(|_| json!({ "ok": true })))
    }
    ("POST", "/api/killua/sync") => {
      let id = body.get("logId").and_then(|v| v.as_str()).unwrap_or("");
      res_json(orchestrator::sync_log_entry_to_killua_muse(&state.events, &state.db, id).await)
    }
    ("POST", "/api/killua/clear") => {
      res_json(state.db.clear_killua_logs().map(|_| json!({ "ok": true })))
    }
    ("POST", "/api/settings/save") => match serde_json::from_value::<AppSettings>(body) {
      Ok(mut s) => {
        if s.hub_bridge_token.trim().is_empty() {
          if let Ok(t) = state.db.ensure_hub_bridge_token() {
            s.hub_bridge_token = t;
          }
        }
        res_json(state.db.save_settings(&s).map(|_| s))
      }
      Err(e) => (400, json!({ "error": e.to_string() })),
    },
    ("GET", "/api/bridge/status") => {
      let mut st = state
        .bridge_ctx
        .status
        .lock()
        .map(|s| s.clone())
        .unwrap_or_default();
      let (tc, tclient) = tunnel_bridge::global_tunnel().status();
      st.tunnel_connected = tc;
      st.tunnel_client = tclient;
      res_json::<BridgeStatus>(Ok(st))
    }
    _ => (404, json!({ "error": format!("Unknown API route: {method} {path}") })),
  }
}
