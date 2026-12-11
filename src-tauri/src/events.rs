use crate::storage::{ChatMessage, KilluaWorkLog, WatchReport};
use serde::{Deserialize, Serialize};
use tokio::sync::broadcast;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum WarRoomEvent {
  SignalPulse {
    id: String,
    from_id: String,
    to_id: String,
    label: String,
    color: String,
  },
  BroadcastBurst {
    id: String,
    source_id: String,
    label: String,
    color: String,
  },
  AgentState {
    agent_id: String,
    state: String, // "idle" | "thinking" | "speaking" | "fallback" | "error"
    bubble: Option<String>,
    provider_used: Option<String>,
  },
  MessageCreated {
    message: ChatMessage,
  },
  MessageDelta {
    message_id: String,
    room_id: String,
    agent_id: String,
    content: String,
  },
  MessageCompleted {
    message_id: String,
    room_id: String,
    agent_id: String,
    content: String,
    provider_used: String,
    latency_ms: i64,
    receipts: Vec<String>,
  },
  MessageReceiptUpdated {
    message_id: String,
    room_id: String,
    receipts: Vec<String>,
  },
  TickerLog {
    id: String,
    timestamp: String,
    text: String,
    kind: String, // "dispatch" | "reply" | "handoff" | "fallback" | "error" | "system"
  },
  RoundState {
    room_id: String,
    running: bool,
    paused: bool,
    current_round: i64,
    max_rounds: i64,
    mode: String,
  },
  KilluaLogUpdated {
    log: KilluaWorkLog,
  },
  WatchReportUpdated {
    report: WatchReport,
  },
  SyncStatusUpdated {
    state: String,
    detail: Option<String>,
    synced_at: String,
  },
}

#[derive(Clone)]
pub struct EventHub {
  tx: broadcast::Sender<WarRoomEvent>,
}

impl EventHub {
  pub fn new() -> Self {
    let (tx, _) = broadcast::channel(512);
    Self { tx }
  }

  pub fn emit(&self, ev: WarRoomEvent) {
    let _ = self.tx.send(ev);
  }

  pub fn subscribe(&self) -> broadcast::Receiver<WarRoomEvent> {
    self.tx.subscribe()
  }
}

impl Default for EventHub {
  fn default() -> Self {
    Self::new()
  }
}
