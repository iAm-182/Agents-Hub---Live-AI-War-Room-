#![windows_subsystem = "windows"]

use futures_util::{SinkExt, StreamExt};
use muse_hub_lib::protocol_client::ProtocolOutcome;
use muse_hub_lib::protocol_muse::{self, MuseInlineAutoApprove};
use muse_hub_lib::proxy_bridge;
use muse_hub_lib::storage::{AppSettings, DirectApprovalRequest};
use muse_hub_lib::tunnel_bridge::TunnelWireMsg;
use rusqlite::{Connection, OpenFlags};
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};
use tokio::sync::mpsc;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::http::HeaderValue;
use tokio_tungstenite::tungstenite::Message;
use url::Url;

fn pick_safe_decision(req: &DirectApprovalRequest) -> Option<String> {
  protocol_muse::pick_agent_auto_approve_decision(req)
}

fn load_bridge_target() -> Option<(String, String, String)> {
  if let (Ok(u), Ok(t)) = (
    std::env::var("MUSE_HUB_URL"),
    std::env::var("HUB_BRIDGE_TOKEN"),
  ) {
    let url = u.trim().to_string();
    let tok = t.trim().to_string();
    if !url.is_empty() && !tok.is_empty() {
      let label = std::env::var("MUSE_BRIDGE_CLIENT")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "env-exit-bridge".to_string());
      return Some((url, tok, label));
    }
  }

  let data_dir = dirs::data_dir()
    .unwrap_or_else(|| PathBuf::from("."))
    .join("com.musehub.desktop");
  let db_path = data_dir.join("muse_hub.db");
  if !db_path.is_file() {
    return None;
  }
  let conn = Connection::open_with_flags(db_path, OpenFlags::SQLITE_OPEN_READ_ONLY).ok()?;
  let raw_json: String = conn
    .query_row(
      "SELECT value FROM settings WHERE key = 'app_settings'",
      [],
      |r| r.get(0),
    )
    .ok()?;
  let settings: AppSettings = serde_json::from_str(&raw_json).ok()?;
  let url = settings.instabox_sync_url?.trim().to_string();
  let tok = settings.hub_bridge_token.trim().to_string();
  if url.is_empty() || tok.is_empty() {
    return None;
  }
  Some((url, tok, "windows-residential".to_string()))
}

async fn run_once(base_url: &str, token: &str, client_name: &str) -> Result<(), String> {
  let clean_base = base_url.trim().trim_end_matches('/');
  let ws_base = if let Some(rest) = clean_base.strip_prefix("https://") {
    format!("wss://{rest}")
  } else if let Some(rest) = clean_base.strip_prefix("http://") {
    format!("ws://{rest}")
  } else {
    format!("wss://{clean_base}")
  };

  let full_url = format!("{ws_base}/api/exit-tunnel?client={client_name}");
  let parsed = Url::parse(&full_url).map_err(|e| format!("Invalid tunnel URL: {e}"))?;
  let host = parsed
    .host_str()
    .ok_or_else(|| "Tunnel URL missing host".to_string())?
    .to_string();
  let port = parsed.port_or_known_default().unwrap_or(443);

  let tcp_stream = proxy_bridge::connect_proxied_stream(None, &host, port)
    .await
    .map_err(|e| format!("Connect TCP gagal: {e}"))?;

  let mut req = full_url
    .as_str()
    .into_client_request()
    .map_err(|e| format!("Build WS request: {e}"))?;
  let auth_val = HeaderValue::from_str(&format!("Bearer {token}"))
    .map_err(|e| format!("Auth header invalid: {e}"))?;
  req.headers_mut().insert("Authorization", auth_val);

  let (ws_stream, _) = tokio::time::timeout(
    Duration::from_secs(15),
    tokio_tungstenite::client_async_tls(req, tcp_stream),
  )
  .await
  .map_err(|_| "WebSocket handshake timeout".to_string())?
  .map_err(|e| format!("WebSocket TLS handshake error: {e}"))?;

  let (mut ws_write, mut ws_read) = ws_stream.split();
  let (out_tx, mut out_rx) = mpsc::unbounded_channel::<String>();

  if let Ok(hello) = serde_json::to_string(&TunnelWireMsg::Hello {
    client: client_name.to_string(),
    version: 1,
  }) {
    let _ = out_tx.send(hello);
  }

  let writer_task = tokio::spawn(async move {
    let mut ping_iv = tokio::time::interval(Duration::from_secs(15));
    ping_iv.tick().await;
    loop {
      tokio::select! {
        msg = out_rx.recv() => {
          match msg {
            Some(txt) => {
              if ws_write.send(Message::Text(txt.into())).await.is_err() {
                break;
              }
            }
            None => break,
          }
        }
        _ = ping_iv.tick() => {
          if ws_write.send(Message::Ping(Vec::new().into())).await.is_err() {
            break;
          }
        }
      }
    }
  });

  while let Some(frame) = ws_read.next().await {
    match frame {
      Ok(Message::Text(txt)) => {
        match serde_json::from_str::<TunnelWireMsg>(txt.as_str()) {
          Ok(TunnelWireMsg::MuseExec {
            req_id,
            cookie_header,
            proxy_url,
            prompt,
            auto_approve,
          }) => {
            let reply_tx = out_tx.clone();
            tokio::spawn(async move {
              let (dtx, mut drx) = mpsc::unbounded_channel::<String>();
              let req_id_d = req_id.clone();
              let delta_tx = reply_tx.clone();
              let delta_task = tokio::spawn(async move {
                let mut last = Instant::now() - Duration::from_secs(1);
                while let Some(text) = drx.recv().await {
                  if last.elapsed() >= Duration::from_millis(120) {
                    last = Instant::now();
                    if let Ok(wire) = serde_json::to_string(&TunnelWireMsg::MuseDelta {
                      req_id: req_id_d.clone(),
                      text,
                    }) {
                      let _ = delta_tx.send(wire);
                    }
                  }
                }
              });

              let parsed_proxy = proxy_url.as_deref().and_then(|u| Url::parse(u).ok());
              let aa_flag = AtomicBool::new(auto_approve);
              let aa_cfg = MuseInlineAutoApprove {
                enabled: &aa_flag,
                max_rounds: 16,
                pick_decision: &pick_safe_decision,
              };

              let outcome = protocol_muse::send_and_stream_reply_with_auto_approve(
                parsed_proxy.as_ref(),
                &cookie_header,
                &prompt,
                &[],
                Some(dtx),
                if auto_approve { Some(&aa_cfg) } else { None },
              )
              .await;
              let _ = delta_task.await;

              let done_msg = match outcome {
                ProtocolOutcome::Ok(r) => TunnelWireMsg::MuseDone {
                  req_id,
                  outcome: "ok".to_string(),
                  text: r.text,
                  thread_url: r.thread_url,
                  error: None,
                },
                ProtocolOutcome::NeedsAuth(reason) => TunnelWireMsg::MuseDone {
                  req_id,
                  outcome: "needs_auth".to_string(),
                  text: String::new(),
                  thread_url: None,
                  error: Some(reason),
                },
                ProtocolOutcome::FallbackWebView(reason) => TunnelWireMsg::MuseDone {
                  req_id,
                  outcome: "fallback".to_string(),
                  text: String::new(),
                  thread_url: None,
                  error: Some(reason),
                },
                ProtocolOutcome::NeedsApproval {
                  partial_text,
                  approval,
                  ..
                } => TunnelWireMsg::MuseDone {
                  req_id,
                  outcome: "fallback".to_string(),
                  text: partial_text,
                  thread_url: None,
                  error: Some(format!("Approval needed: {}", approval.summary)),
                },
              };
              if let Ok(wire) = serde_json::to_string(&done_msg) {
                let _ = reply_tx.send(wire);
              }
            });
          }
          Ok(TunnelWireMsg::MuseApproveSweep {
            req_id,
            cookie_header,
            proxy_url,
          }) => {
            let reply_tx = out_tx.clone();
            tokio::spawn(async move {
              let parsed_proxy = proxy_url.as_deref().and_then(|u| Url::parse(u).ok());
              let msg = match protocol_muse::poll_and_decide_pending_approvals(
                parsed_proxy.as_ref(),
                &cookie_header,
                pick_safe_decision,
              )
              .await
              {
                Ok(n) => TunnelWireMsg::MuseApproveDone {
                  req_id,
                  approved: n,
                  error: None,
                },
                Err(e) => TunnelWireMsg::MuseApproveDone {
                  req_id,
                  approved: 0,
                  error: Some(e),
                },
              };
              if let Ok(wire) = serde_json::to_string(&msg) {
                let _ = reply_tx.send(wire);
              }
            });
          }
          _ => {}
        }
      }
      Ok(Message::Ping(p)) => {
        let _ = p;
      }
      Ok(Message::Close(_)) | Err(_) => break,
      Ok(_) => {}
    }
  }

  drop(out_tx);
  let _ = writer_task.await;
  Ok(())
}

#[tokio::main]
async fn main() {
  loop {
    if let Some((url, tok, label)) = load_bridge_target() {
      let _ = run_once(&url, &tok, &label).await;
    }
    tokio::select! {
      _ = tokio::time::sleep(Duration::from_secs(4)) => {}
      _ = tokio::signal::ctrl_c() => break,
    }
  }
}
