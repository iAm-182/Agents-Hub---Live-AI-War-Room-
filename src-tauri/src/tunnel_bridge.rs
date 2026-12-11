use crate::protocol_client::{ProtocolOutcome, ProtocolReply};
use crate::protocol_muse::{self, MuseInlineAutoApprove};
use futures_util::{SinkExt, StreamExt};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::sync::mpsc;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::WebSocketStream;
use url::Url;
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum TunnelWireMsg {
  Hello {
    client: String,
    version: u32,
  },
  MuseExec {
    req_id: String,
    cookie_header: String,
    proxy_url: Option<String>,
    prompt: String,
    auto_approve: bool,
  },
  MuseApproveSweep {
    req_id: String,
    cookie_header: String,
    proxy_url: Option<String>,
  },
  MuseDelta {
    req_id: String,
    text: String,
  },
  MuseDone {
    req_id: String,
    outcome: String, // "ok" | "needs_auth" | "fallback"
    text: String,
    thread_url: Option<String>,
    error: Option<String>,
  },
  MuseApproveDone {
    req_id: String,
    approved: usize,
    error: Option<String>,
  },
}

enum TunnelReplyEvent {
  Delta(String),
  Done {
    outcome: String,
    text: String,
    thread_url: Option<String>,
    error: Option<String>,
  },
}

struct ActiveTunnelPeer {
  client_name: String,
  outbound_tx: mpsc::UnboundedSender<String>,
}

pub struct MuseTunnelBroker {
  peer: Mutex<Option<ActiveTunnelPeer>>,
  pending: Mutex<HashMap<String, mpsc::UnboundedSender<TunnelReplyEvent>>>,
}

static GLOBAL_TUNNEL: OnceLock<Arc<MuseTunnelBroker>> = OnceLock::new();

pub fn global_tunnel() -> Arc<MuseTunnelBroker> {
  GLOBAL_TUNNEL
    .get_or_init(|| Arc::new(MuseTunnelBroker::new()))
    .clone()
}

impl MuseTunnelBroker {
  pub fn new() -> Self {
    Self {
      peer: Mutex::new(None),
      pending: Mutex::new(HashMap::new()),
    }
  }

  pub fn status(&self) -> (bool, Option<String>) {
    self
      .peer
      .lock()
      .ok()
      .and_then(|g| g.as_ref().map(|p| (true, Some(p.client_name.clone()))))
      .unwrap_or((false, None))
  }

  pub fn is_connected(&self) -> bool {
    self.peer.lock().map(|g| g.is_some()).unwrap_or(false)
  }

  fn set_peer(&self, client_name: String, tx: mpsc::UnboundedSender<String>) {
    if let Ok(mut guard) = self.peer.lock() {
      *guard = Some(ActiveTunnelPeer {
        client_name,
        outbound_tx: tx,
      });
    }
  }

  fn clear_peer_if_same(&self, tx: &mpsc::UnboundedSender<String>) {
    if let Ok(mut guard) = self.peer.lock() {
      if let Some(ref cur) = *guard {
        if cur.outbound_tx.same_channel(tx) {
          *guard = None;
        }
      }
    }
    // Fail fast any pending waiters if tunnel dropped
    if let Ok(mut pend) = self.pending.lock() {
      if !self.is_connected() {
        for (_, sender) in pend.drain() {
          let _ = sender.send(TunnelReplyEvent::Done {
            outcome: "fallback".to_string(),
            text: String::new(),
            thread_url: None,
            error: Some("Residential Muse Exit Bridge terputus".to_string()),
          });
        }
      }
    }
  }

  pub async fn exec_muse(
    &self,
    cookie_header: &str,
    proxy_url: Option<&Url>,
    prompt: &str,
    progress_tx: Option<mpsc::UnboundedSender<String>>,
    auto_approve: bool,
  ) -> ProtocolOutcome<ProtocolReply> {
    let outbound = {
      self
        .peer
        .lock()
        .ok()
        .and_then(|g| g.as_ref().map(|p| p.outbound_tx.clone()))
    };
    let Some(outbound_tx) = outbound else {
      return ProtocolOutcome::FallbackWebView("Residential Muse Exit Bridge tidak terhubung".to_string());
    };

    let req_id = Uuid::new_v4().to_string();
    let (ev_tx, mut ev_rx) = mpsc::unbounded_channel::<TunnelReplyEvent>();
    if let Ok(mut pend) = self.pending.lock() {
      pend.insert(req_id.clone(), ev_tx);
    }

    let wire = TunnelWireMsg::MuseExec {
      req_id: req_id.clone(),
      cookie_header: cookie_header.to_string(),
      proxy_url: proxy_url.map(|u| u.as_str().to_string()),
      prompt: prompt.to_string(),
      auto_approve,
    };
    let Ok(json_str) = serde_json::to_string(&wire) else {
      if let Ok(mut pend) = self.pending.lock() {
        pend.remove(&req_id);
      }
      return ProtocolOutcome::FallbackWebView("Gagal serialisasi perintah tunnel".to_string());
    };

    if outbound_tx.send(json_str).is_err() {
      if let Ok(mut pend) = self.pending.lock() {
        pend.remove(&req_id);
      }
      return ProtocolOutcome::FallbackWebView("Residential Exit Bridge sedang offline".to_string());
    }

    let deadline = tokio::time::sleep(Duration::from_secs(180));
    tokio::pin!(deadline);

    loop {
      tokio::select! {
        ev = ev_rx.recv() => {
          match ev {
            Some(TunnelReplyEvent::Delta(text)) => {
              if let Some(ref ptx) = progress_tx {
                let _ = ptx.send(text);
              }
            }
            Some(TunnelReplyEvent::Done { outcome, text, thread_url, error }) => {
              if let Ok(mut pend) = self.pending.lock() {
                pend.remove(&req_id);
              }
              return match outcome.as_str() {
                "ok" => ProtocolOutcome::Ok(ProtocolReply {
                  text,
                  thread_url,
                  media: Vec::new(),
                }),
                "needs_auth" => ProtocolOutcome::NeedsAuth(error.unwrap_or_else(|| "Muse cookie expired".to_string())),
                _ => ProtocolOutcome::FallbackWebView(error.unwrap_or_else(|| "Exit Bridge Muse error".to_string())),
              };
            }
            None => {
              if let Ok(mut pend) = self.pending.lock() {
                pend.remove(&req_id);
              }
              return ProtocolOutcome::FallbackWebView("Exit Bridge channel tertutup".to_string());
            }
          }
        }
        _ = &mut deadline => {
          if let Ok(mut pend) = self.pending.lock() {
            pend.remove(&req_id);
          }
          return ProtocolOutcome::FallbackWebView("Timeout menunggu balasan dari Residential Exit Bridge".to_string());
        }
      }
    }
  }

  pub async fn approve_pending_muse(
    &self,
    cookie_header: &str,
    proxy_url: Option<&Url>,
  ) -> Result<usize, String> {
    let outbound = {
      self
        .peer
        .lock()
        .ok()
        .and_then(|g| g.as_ref().map(|p| p.outbound_tx.clone()))
    };
    let Some(outbound_tx) = outbound else {
      return Err("Residential Muse Exit Bridge tidak terhubung".to_string());
    };

    let req_id = Uuid::new_v4().to_string();
    let (ev_tx, mut ev_rx) = mpsc::unbounded_channel::<TunnelReplyEvent>();
    if let Ok(mut pend) = self.pending.lock() {
      pend.insert(req_id.clone(), ev_tx);
    }

    let wire = TunnelWireMsg::MuseApproveSweep {
      req_id: req_id.clone(),
      cookie_header: cookie_header.to_string(),
      proxy_url: proxy_url.map(|u| u.as_str().to_string()),
    };
    let json_str = serde_json::to_string(&wire).map_err(|e| e.to_string())?;
    if outbound_tx.send(json_str).is_err() {
      if let Ok(mut pend) = self.pending.lock() {
        pend.remove(&req_id);
      }
      return Err("Residential Exit Bridge sedang offline".to_string());
    }

    let deadline = tokio::time::sleep(Duration::from_secs(30));
    tokio::pin!(deadline);
    loop {
      tokio::select! {
        ev = ev_rx.recv() => {
          match ev {
            Some(TunnelReplyEvent::Delta(_)) => {}
            Some(TunnelReplyEvent::Done { outcome, text, error, .. }) => {
              if let Ok(mut pend) = self.pending.lock() {
                pend.remove(&req_id);
              }
              if outcome == "ok" {
                return Ok(text.trim().parse::<usize>().unwrap_or(0));
              }
              return Err(error.unwrap_or_else(|| "Muse approve sweep gagal".to_string()));
            }
            None => {
              if let Ok(mut pend) = self.pending.lock() {
                pend.remove(&req_id);
              }
              return Err("Exit Bridge channel tertutup".to_string());
            }
          }
        }
        _ = &mut deadline => {
          if let Ok(mut pend) = self.pending.lock() {
            pend.remove(&req_id);
          }
          return Err("Timeout menunggu approve sweep dari Exit Bridge".to_string());
        }
      }
    }
  }
}

pub async fn handle_server_tunnel<S>(ws: WebSocketStream<S>, initial_client: String)
where
  S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
  let broker = global_tunnel();
  let (mut ws_write, mut ws_read) = ws.split();
  let (out_tx, mut out_rx) = mpsc::unbounded_channel::<String>();

  broker.set_peer(initial_client, out_tx.clone());
  println!("[muse-tunnel] residential exit bridge connected");

  let write_task = tokio::spawn(async move {
    let mut ping_interval = tokio::time::interval(Duration::from_secs(15));
    ping_interval.tick().await;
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
        _ = ping_interval.tick() => {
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
        if let Ok(msg) = serde_json::from_str::<TunnelWireMsg>(txt.as_str()) {
          match msg {
            TunnelWireMsg::Hello { client, .. } => {
              broker.set_peer(client, out_tx.clone());
            }
            TunnelWireMsg::MuseDelta { req_id, text } => {
              let sender = broker
                .pending
                .lock()
                .ok()
                .and_then(|g| g.get(&req_id).cloned());
              if let Some(tx) = sender {
                let _ = tx.send(TunnelReplyEvent::Delta(text));
              }
            }
            TunnelWireMsg::MuseDone {
              req_id,
              outcome,
              text,
              thread_url,
              error,
            } => {
              let sender = broker
                .pending
                .lock()
                .ok()
                .and_then(|mut g| g.remove(&req_id));
              if let Some(tx) = sender {
                let _ = tx.send(TunnelReplyEvent::Done {
                  outcome,
                  text,
                  thread_url,
                  error,
                });
              }
            }
            TunnelWireMsg::MuseApproveDone {
              req_id,
              approved,
              error,
            } => {
              let sender = broker
                .pending
                .lock()
                .ok()
                .and_then(|mut g| g.remove(&req_id));
              if let Some(tx) = sender {
                let _ = tx.send(TunnelReplyEvent::Done {
                  outcome: if error.is_none() { "ok".to_string() } else { "fallback".to_string() },
                  text: approved.to_string(),
                  thread_url: None,
                  error,
                });
              }
            }
            TunnelWireMsg::MuseExec { .. } | TunnelWireMsg::MuseApproveSweep { .. } => {}
          }
        }
      }
      Ok(Message::Close(_)) | Err(_) => break,
      Ok(_) => {}
    }
  }

  broker.clear_peer_if_same(&out_tx);
  drop(out_tx);
  let _ = write_task.await;
  println!("[muse-tunnel] residential exit bridge disconnected");
}

pub async fn call_muse_or_tunnel(
  proxy_url: Option<&Url>,
  cookie_header: &str,
  prompt: &str,
  progress_tx: Option<mpsc::UnboundedSender<String>>,
  auto_approve: Option<&MuseInlineAutoApprove<'_>>,
) -> ProtocolOutcome<ProtocolReply> {
  let tunnel = global_tunnel();
  if tunnel.is_connected() {
    let aa_enabled = auto_approve.map(|cfg| cfg.enabled.load(std::sync::atomic::Ordering::SeqCst)).unwrap_or(false);
    return tunnel
      .exec_muse(cookie_header, proxy_url, prompt, progress_tx, aa_enabled)
      .await;
  }
  protocol_muse::send_and_stream_reply_with_auto_approve(
    proxy_url,
    cookie_header,
    prompt,
    &[],
    progress_tx,
    auto_approve,
  )
  .await
}

pub async fn call_muse_approve_or_tunnel(
  proxy_url: Option<&Url>,
  cookie_header: &str,
) -> Result<usize, String> {
  let tunnel = global_tunnel();
  if tunnel.is_connected() {
    return tunnel.approve_pending_muse(cookie_header, proxy_url).await;
  }
  protocol_muse::poll_and_decide_pending_approvals(
    proxy_url,
    cookie_header,
    protocol_muse::pick_agent_auto_approve_decision,
  )
  .await
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn wire_msg_roundtrip_and_broker_status() {
    let msg = TunnelWireMsg::MuseExec {
      req_id: "r1".to_string(),
      cookie_header: "c=1".to_string(),
      proxy_url: None,
      prompt: "Halo".to_string(),
      auto_approve: true,
    };
    let s = serde_json::to_string(&msg).expect("serialize");
    let decoded: TunnelWireMsg = serde_json::from_str(&s).expect("deserialize");
    assert!(matches!(decoded, TunnelWireMsg::MuseExec { req_id, .. } if req_id == "r1"));

    let broker = MuseTunnelBroker::new();
    assert!(!broker.is_connected());
    assert_eq!(broker.status(), (false, None));
  }
}
