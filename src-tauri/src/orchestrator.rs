pub use crate::events::{EventHub, WarRoomEvent};
use crate::protocol_client::ProtocolOutcome;
use crate::protocol_muse::MuseInlineAutoApprove;
use crate::providers::call_fallback_provider;
use crate::storage::{
  Agent, AppSettings, ChatMessage, Database, DirectApprovalRequest, KilluaWorkLog, Room,
  SharedNote,
};
use chrono::Utc;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::sync::{mpsc, Semaphore};
use uuid::Uuid;

pub struct RoomRunControl {
  pub paused: AtomicBool,
  pub stopped: AtomicBool,
  pub interventions: Mutex<Vec<String>>,
}

impl RoomRunControl {
  pub fn new() -> Self {
    Self {
      paused: AtomicBool::new(false),
      stopped: AtomicBool::new(false),
      interventions: Mutex::new(Vec::new()),
    }
  }
}

pub struct OrchestratorState {
  pub controls: Mutex<HashMap<String, Arc<RoomRunControl>>>,
}

impl OrchestratorState {
  pub fn new() -> Self {
    Self {
      controls: Mutex::new(HashMap::new()),
    }
  }

  pub fn start_room(&self, room_id: &str) -> Arc<RoomRunControl> {
    let ctrl = Arc::new(RoomRunControl::new());
    if let Ok(mut guard) = self.controls.lock() {
      if let Some(old) = guard.insert(room_id.to_string(), Arc::clone(&ctrl)) {
        old.stopped.store(true, Ordering::SeqCst);
      }
    }
    ctrl
  }

  pub fn get_room(&self, room_id: &str) -> Option<Arc<RoomRunControl>> {
    self
      .controls
      .lock()
      .ok()
      .and_then(|g| g.get(room_id).cloned())
  }

  pub fn finish_room(&self, room_id: &str, ctrl: &Arc<RoomRunControl>) {
    if let Ok(mut guard) = self.controls.lock() {
      if let Some(cur) = guard.get(room_id) {
        if Arc::ptr_eq(cur, ctrl) {
          guard.remove(room_id);
        }
      }
    }
  }
}

fn emit_event(events: &EventHub, ev: WarRoomEvent) {
  events.emit(ev);
}

fn emit_ticker(events: &EventHub, text: impl Into<String>, kind: &str) {
  let ts = chrono::Local::now().format("%H:%M:%S").to_string();
  emit_event(
    events,
    WarRoomEvent::TickerLog {
      id: Uuid::new_v4().to_string(),
      timestamp: ts,
      text: text.into(),
      kind: kind.to_string(),
    },
  );
}

fn emit_pulse(events: &EventHub, from_id: &str, to_id: &str, label: &str, color: &str) {
  emit_event(
    events,
    WarRoomEvent::SignalPulse {
      id: Uuid::new_v4().to_string(),
      from_id: from_id.to_string(),
      to_id: to_id.to_string(),
      label: label.to_string(),
      color: color.to_string(),
    },
  );
}

fn emit_burst(events: &EventHub, source_id: &str, label: &str, color: &str) {
  emit_event(
    events,
    WarRoomEvent::BroadcastBurst {
      id: Uuid::new_v4().to_string(),
      source_id: source_id.to_string(),
      label: label.to_string(),
      color: color.to_string(),
    },
  );
}

fn short_bubble(text: &str, max_chars: usize) -> String {
  let single = text
    .lines()
    .map(str::trim)
    .filter(|l| !l.is_empty() && !l.starts_with('#') && !l.starts_with("```"))
    .collect::<Vec<_>>()
    .join(" ");
  let clean = if single.is_empty() {
    text.trim().to_string()
  } else {
    single
  };
  let mut clipped: String = clean.chars().take(max_chars).collect();
  if clean.chars().count() > max_chars {
    clipped.push('…');
  }
  clipped
}

async fn wait_if_paused(ctrl: &RoomRunControl) -> bool {
  while ctrl.paused.load(Ordering::SeqCst) {
    if ctrl.stopped.load(Ordering::SeqCst) {
      return false;
    }
    tokio::time::sleep(Duration::from_millis(180)).await;
  }
  !ctrl.stopped.load(Ordering::SeqCst)
}

fn drain_interventions(ctrl: &RoomRunControl) -> Vec<String> {
  if let Ok(mut guard) = ctrl.interventions.lock() {
    std::mem::take(&mut *guard)
  } else {
    Vec::new()
  }
}

fn agent_matches_tag(agent: &Agent, tag_lower: &str) -> bool {
  let clean = tag_lower.trim().trim_start_matches('@');
  if clean.is_empty() {
    return false;
  }
  let full = agent.name.to_ascii_lowercase();
  let code = agent.codename.to_ascii_lowercase();
  let first = full.split_whitespace().next().unwrap_or("");
  clean == full
    || clean == code
    || (!first.is_empty() && clean == first)
    || full.starts_with(clean)
    || clean.contains(&full)
    || (!first.is_empty() && first.len() >= 3 && clean.starts_with(first))
}

fn contains_at_token(haystack_lower: &str, token_lower: &str) -> bool {
  if token_lower.is_empty() {
    return false;
  }
  let needle = format!("@{token_lower}");
  let bytes = haystack_lower.as_bytes();
  let mut search_from = 0usize;
  while let Some(rel) = haystack_lower[search_from..].find(&needle) {
    let start = search_from + rel;
    let end = start + needle.len();
    let end_ok = end >= bytes.len()
      || !bytes[end].is_ascii_alphanumeric() && bytes[end] != b'_';
    if end_ok {
      return true;
    }
    search_from = start + 1;
  }
  false
}

fn parse_mentions(prompt: &str, agents: &[Agent]) -> Vec<Agent> {
  let lower = prompt.to_ascii_lowercase();
  if contains_at_token(&lower, "all")
    || contains_at_token(&lower, "semua")
    || contains_at_token(&lower, "everyone")
  {
    return agents.to_vec();
  }
  let mut matched = Vec::new();
  for agent in agents {
    let full = agent.name.to_ascii_lowercase();
    let first = full.split_whitespace().next().unwrap_or("");
    let code = agent.codename.to_ascii_lowercase();
    if contains_at_token(&lower, &full)
      || contains_at_token(&lower, &code)
      || (!first.is_empty() && contains_at_token(&lower, first))
    {
      matched.push(agent.clone());
    }
  }
  matched
}

fn parse_commander_assignments(
  commander_reply: &str,
  workers: &[Agent],
) -> Vec<(Agent, String)> {
  let mut tasks: Vec<(Agent, String)> = Vec::new();
  for line in commander_reply.lines() {
    let trimmed = line.trim().trim_start_matches(['-', '*', '•', ' ']);
    if !trimmed.starts_with('@') {
      continue;
    }
    let after_at = &trimmed[1..];
    let split_pos = after_at
      .find(':')
      .or_else(|| after_at.find('：'))
      .or_else(|| after_at.find(" - "));
    let Some(pos) = split_pos else {
      continue;
    };
    let tag = after_at[..pos].trim().to_ascii_lowercase();
    let instruction = after_at[pos..]
      .trim_start_matches([':', '：', '-', ' '])
      .trim()
      .to_string();
    if instruction.is_empty() {
      continue;
    }
    if let Some(worker) = workers.iter().find(|w| agent_matches_tag(w, &tag)) {
      if !tasks.iter().any(|(a, _)| a.id == worker.id) {
        tasks.push((worker.clone(), instruction));
      }
    }
  }
  tasks
}

/// Strictly read-only safe auto-approval policy (Tahap 8 #7):
/// Never auto-approve payments, deletions, logouts, credentials, or external writes.
fn pick_safe_muse_decision(req: &DirectApprovalRequest) -> Option<String> {
  crate::protocol_muse::pick_agent_auto_approve_decision(req)
}

fn build_shared_context_block(room: &Room, notes: &[SharedNote], settings: &AppSettings) -> String {
  let mut parts = Vec::new();
  if !room.shared_context.trim().is_empty() {
    parts.push(format!("## Room Context\n{}", room.shared_context.trim()));
  }
  if settings.inject_shared_notes {
    let pinned: Vec<&SharedNote> = notes
      .iter()
      .filter(|n| n.pinned || n.room_id.as_deref() == Some(room.id.as_str()))
      .take(4)
      .collect();
    if !pinned.is_empty() {
      let mut block = String::from("## Shared Team Memory\n");
      for n in pinned {
        let clip: String = n.content.trim().chars().take(500).collect();
        block.push_str(&format!("- **{}**: {}\n", n.title, clip));
      }
      parts.push(block);
    }
  }
  parts.join("\n\n")
}

fn build_recent_transcript(messages: &[ChatMessage], limit: usize) -> String {
  let slice = if messages.len() > limit {
    &messages[messages.len() - limit..]
  } else {
    messages
  };
  let mut out = String::new();
  for m in slice {
    let who = match m.sender_type.as_str() {
      "user" => "Owner".to_string(),
      "agent" => format!(
        "{} ({})",
        m.agent_name.as_deref().unwrap_or("Agent"),
        m.agent_role.as_deref().unwrap_or("")
      ),
      _ => "System".to_string(),
    };
    let clip: String = m.content.trim().chars().take(900).collect();
    out.push_str(&format!("[{who}]: {clip}\n\n"));
  }
  out
}

pub async fn execute_single_agent(
  app: &EventHub,
  db: &Arc<Database>,
  settings: &AppSettings,
  agent: &Agent,
  room_id: &str,
  round_num: i64,
  mode: &str,
  full_prompt: &str,
  source_node_id: &str,
) -> Result<(String, String), String> {
  let started = Instant::now();
  let msg_id = Uuid::new_v4().to_string();
  let now = Utc::now().to_rfc3339();

  emit_pulse(app, source_node_id, &agent.id, "DISPATCH", &agent.color);
  emit_event(
    app,
    WarRoomEvent::AgentState {
      agent_id: agent.id.clone(),
      state: "thinking".to_string(),
      bubble: Some(format!("Analyzing as {}…", agent.role)),
      provider_used: None,
    },
  );

  let placeholder = ChatMessage {
    id: msg_id.clone(),
    room_id: room_id.to_string(),
    sender_type: "agent".to_string(),
    agent_id: Some(agent.id.clone()),
    agent_name: Some(agent.name.clone()),
    agent_role: Some(agent.role.clone()),
    agent_color: Some(agent.color.clone()),
    content: String::new(),
    provider_used: Some("pending".to_string()),
    round_num,
    mode: Some(mode.to_string()),
    latency_ms: None,
    receipts: vec!["📥".to_string()],
    created_at: now,
  };
  let _ = db.insert_message(&placeholder);
  emit_event(
    app,
    WarRoomEvent::MessageCreated {
      message: placeholder,
    },
  );

  // Compose combined prompt with role persona for Muse native (which takes single prompt string)
  let muse_prompt = if agent.system_prompt.trim().is_empty() {
    format!(
      "[Role: {} — {} ({})]\n\n{}",
      agent.name, agent.role, agent.division, full_prompt
    )
  } else {
    format!(
      "[Identity & Role Instructions]\nName: {}\nRole: {} ({})\n{}\n\n[Discussion Input]\n{}",
      agent.name, agent.role, agent.division, agent.system_prompt.trim(), full_prompt
    )
  };

  // Channel for live streaming deltas
  let (tx, mut rx) = mpsc::unbounded_channel::<String>();
  let app_stream = app.clone();
  let msg_id_stream = msg_id.clone();
  let room_id_stream = room_id.to_string();
  let agent_id_stream = agent.id.clone();
  let stream_task = tokio::spawn(async move {
    let mut last_emit = Instant::now() - Duration::from_secs(1);
    while let Some(latest_text) = rx.recv().await {
      if last_emit.elapsed() >= Duration::from_millis(85) {
        last_emit = Instant::now();
        emit_event(
          &app_stream,
          WarRoomEvent::MessageDelta {
            message_id: msg_id_stream.clone(),
            room_id: room_id_stream.clone(),
            agent_id: agent_id_stream.clone(),
            content: latest_text.clone(),
          },
        );
        emit_event(
          &app_stream,
          WarRoomEvent::AgentState {
            agent_id: agent_id_stream.clone(),
            state: "speaking".to_string(),
            bubble: Some(short_bubble(&latest_text, 64)),
            provider_used: None,
          },
        );
      }
    }
  });

  // 1) Try Sandbox Simulation mode if explicitly enabled
  if settings.sandbox_mode {
    tokio::time::sleep(Duration::from_millis(750 + (rand::random::<u64>() % 900))).await;
    let sim = build_sandbox_reply(agent, full_prompt, mode, round_num);
    let _ = tx.send(sim.clone());
    drop(tx);
    let _ = stream_task.await;
    let latency = started.elapsed().as_millis() as i64;
    let _ = db.update_message_content(&msg_id, &sim, Some("sandbox"), Some(latency));
    let _ = db.increment_agent_messages(&agent.id);
    let receipts = db.update_message_receipts(&msg_id, "✅", false).unwrap_or_default();
    emit_event(
      app,
      WarRoomEvent::MessageCompleted {
        message_id: msg_id,
        room_id: room_id.to_string(),
        agent_id: agent.id.clone(),
        content: sim.clone(),
        provider_used: "sandbox".to_string(),
        latency_ms: latency,
        receipts,
      },
    );
    emit_event(
      app,
      WarRoomEvent::AgentState {
        agent_id: agent.id.clone(),
        state: "speaking".to_string(),
        bubble: Some(short_bubble(&sim, 60)),
        provider_used: Some("sandbox".to_string()),
      },
    );
    emit_ticker(
      app,
      format!("{} ({}) replied via Sandbox ({:.1}s)", agent.name, agent.role, latency as f64 / 1000.0),
      "reply",
    );
    return Ok((sim, "sandbox".to_string()));
  }

  // 2) Try Primary: Muse Native Protocol
  let mut muse_err: Option<String> = None;
  if let Some(acc_id) = &agent.muse_account_id {
    if let Ok(Some(acc)) = db.get_muse_account_secret(acc_id) {
      if !acc.cookie_header.trim().is_empty() {
        let proxy_parsed = crate::storage::resolve_effective_proxy(
          acc.proxy_url.as_deref(),
          settings,
        );
        let aa_flag = AtomicBool::new(settings.auto_approve_safe_tools);
        let aa_cfg = MuseInlineAutoApprove {
          enabled: &aa_flag,
          max_rounds: 16,
          pick_decision: &pick_safe_muse_decision,
        };
        let outcome = crate::tunnel_bridge::call_muse_or_tunnel(
          proxy_parsed.as_ref(),
          &acc.cookie_header,
          &muse_prompt,
          Some(tx.clone()),
          if settings.auto_approve_safe_tools { Some(&aa_cfg) } else { None },
        )
        .await;
        match outcome {
          ProtocolOutcome::Ok(reply) if !reply.text.trim().is_empty() => {
            drop(tx);
            let _ = stream_task.await;
            let latency = started.elapsed().as_millis() as i64;
            let _ = db.update_message_content(&msg_id, &reply.text, Some("muse"), Some(latency));
            let _ = db.increment_agent_messages(&agent.id);
            let _ = db.update_muse_account_status(acc_id, "authenticated", None, None, None, None, None);
            let receipts = db.update_message_receipts(&msg_id, "✅", false).unwrap_or_default();
            emit_event(
              app,
              WarRoomEvent::MessageCompleted {
                message_id: msg_id,
                room_id: room_id.to_string(),
                agent_id: agent.id.clone(),
                content: reply.text.clone(),
                provider_used: "muse".to_string(),
                latency_ms: latency,
                receipts,
              },
            );
            emit_event(
              app,
              WarRoomEvent::AgentState {
                agent_id: agent.id.clone(),
                state: "speaking".to_string(),
                bubble: Some(short_bubble(&reply.text, 64)),
                provider_used: Some("muse".to_string()),
              },
            );
            emit_ticker(
              app,
              format!("{} replied via Muse Native ({:.1}s)", agent.name, latency as f64 / 1000.0),
              "reply",
            );
            return Ok((reply.text, "muse".to_string()));
          }
          ProtocolOutcome::NeedsAuth(reason) => {
            let _ = db.update_muse_account_status(
              acc_id,
              "expired",
              None,
              None,
              None,
              None,
              Some(reason.clone()),
            );
            muse_err = Some(format!("Muse auth expired: {reason}"));
          }
          ProtocolOutcome::FallbackWebView(reason) => {
            let _ = db.update_muse_account_status(
              acc_id,
              "error",
              None,
              None,
              None,
              None,
              Some(reason.clone()),
            );
            muse_err = Some(format!("Muse protocol error: {reason}"));
          }
          ProtocolOutcome::NeedsApproval { partial_text, approval, .. } => {
            muse_err = Some(format!("Muse requested approval ({}) — partial: {}", approval.summary, partial_text));
          }
          ProtocolOutcome::Ok(_) => {
            muse_err = Some("Muse returned an empty reply".to_string());
          }
        }
      } else {
        muse_err = Some("Muse cookie belum diisi".to_string());
      }
    }
  } else {
    muse_err = Some("Agent belum terhubung ke akun Muse".to_string());
  }

  // 3) Try Fallback Provider if enabled
  if settings.auto_fallback {
    let fallback_opt = db
      .get_fallback_provider_secret(agent.fallback_provider_id.as_deref())
      .ok()
      .flatten()
      .or_else(|| db.get_fallback_provider_secret(None).ok().flatten());

    if let Some(fb) = fallback_opt {
      emit_ticker(
        app,
        format!(
          "{} switching to Fallback [{}] ({})",
          agent.name,
          fb.name,
          muse_err.as_deref().unwrap_or("Muse unavailable")
        ),
        "fallback",
      );
      emit_event(
        app,
        WarRoomEvent::AgentState {
          agent_id: agent.id.clone(),
          state: "fallback".to_string(),
          bubble: Some(format!("Fallback → {}…", fb.name)),
          provider_used: Some(format!("fallback:{}", fb.name)),
        },
      );

      let sys = format!(
        "You are {} ({}), Division: {}.\n{}",
        agent.name, agent.role, agent.division, agent.system_prompt
      );
      match call_fallback_provider(&fb, &sys, full_prompt, Some(tx.clone())).await {
        Ok(text) => {
          drop(tx);
          let _ = stream_task.await;
          let latency = started.elapsed().as_millis() as i64;
          let tag = format!("fallback:{}", fb.name);
          let _ = db.update_message_content(&msg_id, &text, Some(&tag), Some(latency));
          let _ = db.increment_agent_messages(&agent.id);
          let receipts = db.update_message_receipts(&msg_id, "✅", false).unwrap_or_default();
          emit_event(
            app,
            WarRoomEvent::MessageCompleted {
              message_id: msg_id,
              room_id: room_id.to_string(),
              agent_id: agent.id.clone(),
              content: text.clone(),
              provider_used: tag.clone(),
              latency_ms: latency,
              receipts,
            },
          );
          emit_event(
            app,
            WarRoomEvent::AgentState {
              agent_id: agent.id.clone(),
              state: "fallback".to_string(),
              bubble: Some(short_bubble(&text, 64)),
              provider_used: Some(tag),
            },
          );
          emit_ticker(
            app,
            format!("{} replied via Fallback {} ({:.1}s)", agent.name, fb.name, latency as f64 / 1000.0),
            "fallback",
          );
          return Ok((text, format!("fallback:{}", fb.name)));
        }
        Err(fb_err) => {
          muse_err = Some(format!(
            "{} | Fallback failed: {fb_err}",
            muse_err.unwrap_or_default()
          ));
        }
      }
    }
  }

  // 4) All providers failed — surface clear actionable error
  drop(tx);
  let _ = stream_task.await;
  let err_msg = format!(
    "⚠️ **{}** tidak dapat merespons: {}\n\n*Tip: Paste cookie Muse di tab Accounts, tambahkan Fallback API (OpenAI/Gemini/Ollama), atau aktifkan **Sandbox Demo Mode** di Settings untuk mencoba animasi War Room.*",
    agent.name,
    muse_err.unwrap_or_else(|| "No provider configured".to_string())
  );
  let latency = started.elapsed().as_millis() as i64;
  let _ = db.update_message_content(&msg_id, &err_msg, Some("error"), Some(latency));
  emit_event(
    app,
    WarRoomEvent::MessageCompleted {
      message_id: msg_id,
      room_id: room_id.to_string(),
      agent_id: agent.id.clone(),
      content: err_msg.clone(),
      provider_used: "error".to_string(),
      latency_ms: latency,
      receipts: vec!["📥".to_string()],
    },
  );
  emit_event(
    app,
    WarRoomEvent::AgentState {
      agent_id: agent.id.clone(),
      state: "error".to_string(),
      bubble: Some("Needs Cookie / Fallback".to_string()),
      provider_used: Some("error".to_string()),
    },
  );
  emit_ticker(app, format!("{} failed: provider not ready", agent.name), "error");
  Err(err_msg)
}

fn build_sandbox_reply(agent: &Agent, prompt: &str, mode: &str, round_num: i64) -> String {
  let topic_clip: String = prompt
    .lines()
    .find(|l| !l.trim().is_empty() && !l.starts_with('['))
    .unwrap_or(prompt)
    .trim()
    .chars()
    .take(120)
    .collect();

  if agent.is_commander && mode == "roundtable" && round_num == 1 {
    return format!(
      "**[Sandbox Commander Dispatch — Round {round_num}]**\nTopik diterima: *\"{topic_clip}\"*\n\nSaya memecah diskusi ini ke seluruh tim sesuai peran masing-masing:\n- @Nova: Petakan strategi utama, prioritas target, dan diferensiasi.\n- @Vega: Identifikasi asumsi kritis, data pendukung, dan pembanding pasar.\n- @Orion: Susun arsitektur teknis & alur data yang paling bersih.\n- @Kairo: Buat rencana eksekusi praktis & estimasi effort.\n- @Lyra: Rancang pengalaman pengguna & alur interaksi utama.\n- @Nyx: Uji kelemahan rencana ini dan tandai risiko terbesar.\n- @Pulse: Siapkan kriteria sukses & checklist keputusan."
    );
  }

  format!(
    "**[Sandbox — {} | {}]**\nMenanggapi *\"{topic_clip}\"* (Mode `{mode}`, Ronde {round_num}):\n\n1. **Sudut Pandang {}**: Fokus utama dari divisi **{}** adalah memastikan keputusan tetap tajam, terukur, dan selaras dengan konteks tim.\n2. **Rekomendasi Konkret**: Eksekusi bertahap dengan validasi cepat di iterasi awal, lalu kunci standar kualitas sebelum scale.\n3. **Catatan Lintas Tim**: Siap menerima umpan balik dari rekan lain di ronde berikutnya.",
    agent.name, agent.role, agent.role, agent.division
  )
}

pub async fn run_discussion(
  app: Arc<EventHub>,
  db: Arc<Database>,
  orch: Arc<OrchestratorState>,
  room_id: String,
  user_prompt: String,
  mode_override: Option<String>,
  target_agent_ids: Option<Vec<String>>,
  max_rounds_override: Option<i64>,
) -> Result<(), String> {
  let rooms = db.list_rooms()?;
  let room = rooms
    .into_iter()
    .find(|r| r.id == room_id)
    .ok_or_else(|| "Room not found".to_string())?;
  let settings = db.get_settings()?;
  let all_agents: Vec<Agent> = db
    .list_agents()?
    .into_iter()
    .filter(|a| a.enabled)
    .collect();

  if all_agents.is_empty() {
    return Err("Tidak ada agent yang aktif. Aktifkan minimal 1 agent terlebih dahulu.".to_string());
  }

  let mode = mode_override.unwrap_or_else(|| room.mode.clone());
  let max_rounds = max_rounds_override.unwrap_or(room.max_rounds).clamp(1, 5);
  let session_started_at = Utc::now().to_rfc3339();
  let notes = db.list_notes().unwrap_or_default();
  let shared_block = build_shared_context_block(&room, &notes, &settings);

  // Save user message first
  let user_msg = ChatMessage {
    id: Uuid::new_v4().to_string(),
    room_id: room_id.clone(),
    sender_type: "user".to_string(),
    agent_id: None,
    agent_name: Some(settings.owner_name.clone()),
    agent_role: Some(settings.owner_title.clone()),
    agent_color: Some("#38bdf8".to_string()),
    content: user_prompt.clone(),
    provider_used: Some("user".to_string()),
    round_num: 0,
    mode: Some(mode.clone()),
    latency_ms: None,
    receipts: vec!["👀".to_string()],
    created_at: Utc::now().to_rfc3339(),
  };
  db.insert_message(&user_msg)?;
  emit_event(&app, WarRoomEvent::MessageCreated { message: user_msg });
  emit_ticker(
    &app,
    format!(
      "{} started [{}] session: \"{}\"",
      settings.owner_name,
      mode.to_uppercase(),
      short_bubble(&user_prompt, 52)
    ),
    "dispatch",
  );

  // Determine active participants
  let mentioned = parse_mentions(&user_prompt, &all_agents);
  let participants: Vec<Agent> = if let Some(ids) = target_agent_ids.filter(|v| !v.is_empty()) {
    all_agents
      .iter()
      .filter(|a| ids.contains(&a.id))
      .cloned()
      .collect()
  } else if !mentioned.is_empty() {
    mentioned
  } else {
    all_agents.clone()
  };

  let primary_node_id = participants.first().map(|a| a.id.clone());

  let ctrl = orch.start_room(&room_id);
  emit_event(
    &app,
    WarRoomEvent::RoundState {
      room_id: room_id.clone(),
      running: true,
      paused: false,
      current_round: 1,
      max_rounds,
      mode: mode.clone(),
    },
  );

  let concurrency = settings.max_concurrency.clamp(1, 20) as usize;
  let stagger_ms = settings.stagger_ms.clamp(0, 5000) as u64;

  let history = db.list_messages(&room_id, 24).unwrap_or_default();
  let transcript = build_recent_transcript(&history, 12);

  match mode.as_str() {
    "parallel" => {
      emit_burst(&app, "owner", "PARALLEL DISPATCH!", "#22d3ee");
      let sem = Arc::new(Semaphore::new(concurrency));
      let mut handles = Vec::new();
      for (idx, agent) in participants.into_iter().enumerate() {
        let app_c = app.clone();
        let db_c = Arc::clone(&db);
        let settings_c = settings.clone();
        let room_id_c = room_id.clone();
        let sem_c = Arc::clone(&sem);
        let ctrl_c = Arc::clone(&ctrl);
        let prompt_for_agent = format!(
          "{shared_block}\n\n## Recent Context\n{transcript}\n## User Prompt\n{user_prompt}\n\nRespond concisely and deeply from your specific role ({}).",
          agent.role
        );
        handles.push(tokio::spawn(async move {
          if stagger_ms > 0 && idx > 0 {
            tokio::time::sleep(Duration::from_millis(stagger_ms * idx as u64)).await;
          }
          if !wait_if_paused(&ctrl_c).await {
            return;
          }
          let _permit = sem_c.acquire_owned().await.ok();
          let _ = execute_single_agent(
            &app_c,
            &db_c,
            &settings_c,
            &agent,
            &room_id_c,
            1,
            "parallel",
            &prompt_for_agent,
            "owner",
          )
          .await;
        }));
      }
      for h in handles {
        let _ = h.await;
      }
    }

    "relay" | "debate" => {
      let is_debate = mode == "debate";
      let total_rounds = if is_debate { max_rounds } else { 1 };
      let mut chain_summary = String::new();
      let mut prev_node_id = "owner".to_string();

      for round in 1..=total_rounds {
        if !wait_if_paused(&ctrl).await {
          break;
        }
        emit_event(
          &app,
          WarRoomEvent::RoundState {
            room_id: room_id.clone(),
            running: true,
            paused: false,
            current_round: round,
            max_rounds: total_rounds,
            mode: mode.clone(),
          },
        );
        emit_burst(
          &app,
          &prev_node_id,
          &format!("{} ROUND {round}", if is_debate { "DEBATE" } else { "A2A RELAY" }),
          if is_debate { "#f97316" } else { "#a78bfa" },
        );

        let extra_user_notes = drain_interventions(&ctrl);
        if !extra_user_notes.is_empty() {
          chain_summary.push_str(&format!(
            "\n### Owner Live Intervention\n{}\n",
            extra_user_notes.join("\n")
          ));
        }

        for agent in &participants {
          if !wait_if_paused(&ctrl).await {
            break;
          }
          let step_instruction = if is_debate {
            format!(
              "{shared_block}\n\n## Topic\n{user_prompt}\n\n## Previous Team Arguments (Round {round}/{total_rounds})\n{chain_summary}\n\nReview, challenge, or build directly upon what teammates said above from your role as **{}**. Be sharp and constructive.",
              agent.role
            )
          } else {
            format!(
              "{shared_block}\n\n## Goal\n{user_prompt}\n\n## Previous Handoff Chain\n{chain_summary}\n\nContinue the relay from the previous teammate and produce your specialized output as **{}** for the next teammate.",
              agent.role
            )
          };

          if let Ok((reply, _)) = execute_single_agent(
            &app,
            &db,
            &settings,
            agent,
            &room_id,
            round,
            &mode,
            &step_instruction,
            &prev_node_id,
          )
          .await
          {
            let clip: String = reply.chars().take(1200).collect();
            chain_summary.push_str(&format!("**{} ({})**: {clip}\n\n", agent.name, agent.role));
            emit_ticker(
              &app,
              format!("{} handed off to next teammate", agent.name),
              "handoff",
            );
            prev_node_id = agent.id.clone();
          }
        }
      }
    }

    // Default: "roundtable" (Autonomous Commander / Moderator + Parallel Workers + Synthesis)
    _ => {
      let commander = all_agents
        .iter()
        .find(|a| a.is_commander)
        .or_else(|| {
          room
            .commander_agent_id
            .as_deref()
            .and_then(|cid| all_agents.iter().find(|a| a.id == cid))
        })
        .or_else(|| participants.first())
        .cloned()
        .ok_or_else(|| "No commander agent available".to_string())?;

      let workers: Vec<Agent> = participants
        .into_iter()
        .filter(|a| a.id != commander.id)
        .collect();

      let mut accumulated_round_notes = String::new();

      for round in 1..=max_rounds {
        if !wait_if_paused(&ctrl).await {
          break;
        }
        emit_event(
          &app,
          WarRoomEvent::RoundState {
            room_id: room_id.clone(),
            running: true,
            paused: false,
            current_round: round,
            max_rounds,
            mode: "roundtable".to_string(),
          },
        );

        let interventions = drain_interventions(&ctrl);
        if !interventions.is_empty() {
          accumulated_round_notes.push_str(&format!(
            "\n## Owner Live Intervention\n{}\n",
            interventions.join("\n")
          ));
        }

        // Step 1: Commander plans & dispatches tasks
        let roster_str = workers
          .iter()
          .map(|w| format!("- @{} ({} — {})", w.name, w.role, w.division))
          .collect::<Vec<_>>()
          .join("\n");

        let cmd_prompt = format!(
          "{shared_block}\n\n## Objective\n{user_prompt}\n\n## Prior Rounds Summary\n{accumulated_round_notes}\n\n## Available Team Members\n{roster_str}\n\nYou are moderating Round {round}/{max_rounds}. Break down the objective and assign focused subtasks to the relevant members.\nFormat each assignment on its own line starting with `@Name: specific task`.\nKeep your dispatch crisp so every teammate knows exactly what to contribute."
        );

        let cmd_reply = match execute_single_agent(
          &app,
          &db,
          &settings,
          &commander,
          &room_id,
          round,
          "roundtable",
          &cmd_prompt,
          if round == 1 { "owner" } else { &commander.id },
        )
        .await
        {
          Ok((txt, _)) => txt,
          Err(_) => break,
        };

        if workers.is_empty() || !wait_if_paused(&ctrl).await {
          break;
        }

        // Step 2: Parse Commander assignments (fallback to all workers if Commander didn't use @Name:)
        let assignments = {
          let parsed = parse_commander_assignments(&cmd_reply, &workers);
          if parsed.is_empty() {
            workers
              .iter()
              .map(|w| {
                (
                  w.clone(),
                  format!(
                    "Respond to the Commander's brief from your role ({}):\n{}",
                    w.role,
                    cmd_reply.chars().take(1200).collect::<String>()
                  ),
                )
              })
              .collect()
          } else {
            parsed
          }
        };

        emit_burst(
          &app,
          &commander.id,
          &format!("ROUND {round} BROADCAST!"),
          &commander.color,
        );
        emit_ticker(
          &app,
          format!(
            "{} dispatched {} teammates (Round {round}/{max_rounds})",
            commander.name,
            assignments.len()
          ),
          "dispatch",
        );

        // Step 3: Workers execute in parallel (bounded by concurrency)
        let sem = Arc::new(Semaphore::new(concurrency));
        let results: Arc<Mutex<Vec<(String, String, String)>>> = Arc::new(Mutex::new(Vec::new()));
        let mut handles = Vec::new();

        for (idx, (worker, subtask)) in assignments.into_iter().enumerate() {
          let app_c = app.clone();
          let db_c = Arc::clone(&db);
          let settings_c = settings.clone();
          let room_id_c = room_id.clone();
          let sem_c = Arc::clone(&sem);
          let ctrl_c = Arc::clone(&ctrl);
          let cmd_id = commander.id.clone();
          let results_c = Arc::clone(&results);
          let worker_prompt = format!(
            "{shared_block}\n\n## Overall Goal\n{user_prompt}\n\n## Prior Context\n{accumulated_round_notes}\n\n## Your Specific Assignment from {}\n{subtask}\n\nDeliver a sharp, substantive response from your perspective as {}.",
            commander.name, worker.role
          );

          handles.push(tokio::spawn(async move {
            if stagger_ms > 0 && idx > 0 {
              tokio::time::sleep(Duration::from_millis(stagger_ms * idx as u64)).await;
            }
            if !wait_if_paused(&ctrl_c).await {
              return;
            }
            let _permit = sem_c.acquire_owned().await.ok();
            if let Ok((reply, _)) = execute_single_agent(
              &app_c,
              &db_c,
              &settings_c,
              &worker,
              &room_id_c,
              round,
              "roundtable",
              &worker_prompt,
              &cmd_id,
            )
            .await
            {
              emit_pulse(&app_c, &worker.id, &cmd_id, "REPORT", &worker.color);
              if let Ok(mut guard) = results_c.lock() {
                guard.push((worker.name.clone(), worker.role.clone(), reply));
              }
            }
          }));
        }

        for h in handles {
          let _ = h.await;
        }

        if !wait_if_paused(&ctrl).await {
          break;
        }

        // Step 4: Commander synthesizes this round
        let gathered = results
          .lock()
          .map(|g| g.clone())
          .unwrap_or_default();
        if gathered.is_empty() {
          break;
        }

        let mut round_digest = String::new();
        for (wname, wrole, wreply) in &gathered {
          let clip: String = wreply.chars().take(900).collect();
          round_digest.push_str(&format!("### {wname} ({wrole})\n{clip}\n\n"));
        }

        let synth_prompt = if round == max_rounds {
          format!(
            "## Objective\n{user_prompt}\n\n## Team Reports (Final Round {round}/{max_rounds})\n{round_digest}\n\nSynthesize the team's inputs into a clear, decisive final plan: key consensus, resolved trade-offs, risks to watch, and concrete next steps."
          )
        } else {
          format!(
            "## Objective\n{user_prompt}\n\n## Team Reports (Round {round}/{max_rounds})\n{round_digest}\n\nSummarize the progress from Round {round}, highlight any disagreements or open questions, and frame what needs deeper debate in Round {}.",
            round + 1
          )
        };

        if let Ok((synth, _)) = execute_single_agent(
          &app,
          &db,
          &settings,
          &commander,
          &room_id,
          round,
          "roundtable",
          &synth_prompt,
          &commander.id,
        )
        .await
        {
          emit_pulse(&app, &commander.id, "owner", "SYNTHESIS", "#34d399");
          accumulated_round_notes.push_str(&format!(
            "### Round {round} Synthesis\n{}\n\n",
            synth.chars().take(1500).collect::<String>()
          ));
        }
      }
    }
  }

  orch.finish_room(&room_id, &ctrl);
  record_and_sync_killua_work_log(
    &app,
    &db,
    &settings,
    &room,
    &mode,
    &user_prompt,
    &session_started_at,
    primary_node_id.as_deref(),
  )
  .await;
  emit_event(
    &app,
    WarRoomEvent::RoundState {
      room_id: room_id.clone(),
      running: false,
      paused: false,
      current_round: 0,
      max_rounds,
      mode: mode.clone(),
    },
  );
  emit_ticker(&app, format!("Session [{mode}] completed"), "system");
  Ok(())
}

async fn record_and_sync_killua_work_log(
  app: &EventHub,
  db: &Arc<Database>,
  settings: &AppSettings,
  room: &Room,
  mode: &str,
  user_prompt: &str,
  session_started_at: &str,
  commander_or_first_id: Option<&str>,
) {
  let msgs = db.list_messages(&room.id, 120).unwrap_or_default();
  let session_replies: Vec<ChatMessage> = msgs
    .into_iter()
    .filter(|m| {
      m.sender_type == "agent"
        && m.created_at.as_str() >= session_started_at
        && !m.content.trim().is_empty()
    })
    .collect();

  if session_replies.is_empty() {
    return;
  }

  let mut agents_names: Vec<String> = Vec::new();
  let mut summary_lines: Vec<String> = Vec::new();
  for m in &session_replies {
    let name = m
      .agent_name
      .clone()
      .unwrap_or_else(|| "Agent".to_string());
    if !agents_names.contains(&name) {
      agents_names.push(name.clone());
    }
    let clip: String = m.content.trim().chars().take(420).collect();
    summary_lines.push(format!("• {} [{}]: {}", name, m.provider_used.as_deref().unwrap_or("muse"), clip));
  }

  let log = KilluaWorkLog {
    id: Uuid::new_v4().to_string(),
    room_id: room.id.clone(),
    room_name: room.name.clone(),
    mode: mode.to_string(),
    prompt: user_prompt.chars().take(280).collect(),
    agents_used: agents_names.join(", "),
    summary: summary_lines.join("\n"),
    status: "local".to_string(),
    muse_thread_url: None,
    sync_error: None,
    created_at: Utc::now().to_rfc3339(),
  };

  if db.insert_killua_log(&log).is_ok() {
    if let Some(src_id) = commander_or_first_id {
      emit_pulse(app, src_id, "owner", "LAPOR", "#34d399");
    }
    emit_pulse(app, "owner", "operator", "LOG → WA", "#38bdf8");
    emit_event(app, WarRoomEvent::KilluaLogUpdated { log: log.clone() });
    emit_ticker(
      app,
      format!("{} menyimpan log pengerjaan [{}]", settings.owner_name, room.name),
      "system",
    );

    if settings.auto_sync_killua_logs {
      let _ = sync_log_entry_to_killua_muse(app, db, &log.id).await;
    }
  }
}

pub async fn sync_log_entry_to_killua_muse(
  app: &EventHub,
  db: &Arc<Database>,
  log_id: &str,
) -> Result<KilluaWorkLog, String> {
  let log = db
    .get_killua_log(log_id)?
    .ok_or_else(|| "Killua log entry not found".to_string())?;
  let settings = db.get_settings().unwrap_or_default();
  let Some(owner_acc_id) = settings.owner_muse_account_id.as_deref() else {
    return Ok(log);
  };
  let Some(secret) = db.get_muse_account_secret(owner_acc_id)? else {
    return Ok(log);
  };
  if secret.cookie_header.trim().is_empty() {
    // No Muse cookie configured for Killua yet — keep cleanly as local log
    return Ok(log);
  }

  let proxy_parsed = crate::storage::resolve_effective_proxy(secret.proxy_url.as_deref(), &settings);
  let archive_prompt = format!(
    "[ARCHIVE LOG PENGERJAAN — LOG-ONLY MODE]\n\
Aturan: Akun {} ini hanya menyimpan arsip log pengerjaan Agents Hub untuk diteruskan/dibaca Operator via WhatsApp.\n\
JANGAN mengeksekusi tugas baru atau membalas panjang; cukup simpan dan balas 1 baris: \"LOG TERCATAT\".\n\n\
Channel: #{}\n\
Mode: {}\n\
Waktu: {}\n\
Agen: {}\n\
Instruksi: {}\n\n\
Ringkasan Hasil:\n{}",
    settings.owner_name,
    log.room_name,
    log.mode.to_uppercase(),
    log.created_at,
    log.agents_used,
    log.prompt,
    log.summary
  );

  let aa_flag = AtomicBool::new(false);
  let aa_cfg = MuseInlineAutoApprove {
    enabled: &aa_flag,
    max_rounds: 0,
    pick_decision: &pick_safe_muse_decision,
  };

  let outcome = crate::tunnel_bridge::call_muse_or_tunnel(
    proxy_parsed.as_ref(),
    &secret.cookie_header,
    &archive_prompt,
    None,
    Some(&aa_cfg),
  )
  .await;

  let updated = match outcome {
    ProtocolOutcome::Ok(reply) => {
      let _ = db.update_muse_account_status(owner_acc_id, "authenticated", None, None, None, None, None);
      emit_ticker(
        app,
        format!("Log pengerjaan tersinkron ke Muse {} (WA Log Hub)", settings.owner_name),
        "reply",
      );
      db.update_killua_log_sync(log_id, "synced_muse", reply.thread_url, None)?
        .unwrap_or(log)
    }
    ProtocolOutcome::NeedsAuth(reason) => {
      let msg = format!("Muse Killua expired: {reason}");
      emit_ticker(app, msg.clone(), "error");
      db.update_killua_log_sync(log_id, "sync_error", None, Some(msg))?
        .unwrap_or(log)
    }
    ProtocolOutcome::FallbackWebView(reason) => {
      let msg = format!("Sync Killua gagal: {reason}");
      emit_ticker(app, msg.clone(), "error");
      db.update_killua_log_sync(log_id, "sync_error", None, Some(msg))?
        .unwrap_or(log)
    }
    ProtocolOutcome::NeedsApproval { approval, .. } => {
      let msg = format!("Muse Killua butuh approval: {}", approval.summary);
      db.update_killua_log_sync(log_id, "sync_error", None, Some(msg))?
        .unwrap_or(log)
    }
  };

  emit_event(app, WarRoomEvent::KilluaLogUpdated { log: updated.clone() });
  Ok(updated)
}
