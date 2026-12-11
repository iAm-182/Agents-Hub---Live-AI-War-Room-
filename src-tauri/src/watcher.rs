use crate::events::{EventHub, WarRoomEvent};
use crate::orchestrator;
use crate::storage::{Agent, ChatMessage, Database, KilluaWorkLog, WatchReport};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::process::Command;
use tokio::sync::Notify;
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct WatcherStatus {
  pub enabled: bool,
  pub nonstop: bool,
  pub running_cycle: bool,
  pub runner_active: bool,
  pub cycle_count: u64,
  pub queue_len: usize,
  pub current_video_url: Option<String>,
  pub last_cycle_at: Option<String>,
  pub last_verdict: Option<String>,
  pub last_error: Option<String>,
  pub reports_count: usize,
}

#[derive(Clone)]
pub struct WatcherControl {
  pub status: Arc<Mutex<WatcherStatus>>,
  pub manual_queue: Arc<Mutex<VecDeque<String>>>,
  pub wake: Arc<Notify>,
  pub cycle_lock: Arc<tokio::sync::Mutex<()>>,
}

impl WatcherControl {
  pub fn new() -> Self {
    Self {
      status: Arc::new(Mutex::new(WatcherStatus::default())),
      manual_queue: Arc::new(Mutex::new(VecDeque::new())),
      wake: Arc::new(Notify::new()),
      cycle_lock: Arc::new(tokio::sync::Mutex::new(())),
    }
  }

  pub fn enqueue_url(&self, raw_url: &str) -> Result<usize, String> {
    let trimmed = raw_url.trim().to_string();
    if !trimmed.starts_with("http://") && !trimmed.starts_with("https://") {
      return Err("URL video harus diawali http:// atau https://".to_string());
    }
    let len = {
      let mut q = self
        .manual_queue
        .lock()
        .map_err(|_| "Watcher queue lock poisoned".to_string())?;
      if !q.iter().any(|u| u == &trimmed) {
        q.push_back(trimmed);
      }
      q.len()
    };
    if let Ok(mut st) = self.status.lock() {
      st.queue_len = len;
    }
    self.wake.notify_one();
    Ok(len)
  }

  pub fn trigger_now(&self) {
    self.wake.notify_one();
  }

  pub fn snapshot(&self, db: &Database) -> WatcherStatus {
    let settings = db.get_settings().unwrap_or_default();
    let count = db.list_watch_reports(200).map(|v| v.len()).unwrap_or(0);
    let qlen = self.manual_queue.lock().map(|q| q.len()).unwrap_or(0);
    let mut st = self
      .status
      .lock()
      .map(|s| s.clone())
      .unwrap_or_default();
    st.enabled = settings.watcher_enabled;
    st.nonstop = settings.watcher_nonstop;
    st.queue_len = qlen;
    st.reports_count = count;
    st
  }
}

#[derive(Debug, Clone)]
struct DiscoveredVideo {
  platform: String,
  video_id: String,
  url: String,
  title: String,
  from_seed: bool,
}

#[derive(Debug, Clone)]
struct VideoProbe {
  platform: String,
  video_id: String,
  url: String,
  title: String,
  description: String,
  duration_secs: Option<i64>,
  width: Option<i64>,
  height: Option<i64>,
  views: Option<i64>,
  likes: Option<i64>,
  comments_count: Option<i64>,
  has_audio: bool,
  frames_verified: bool,
  frame_summary: String,
}

pub fn classify_video_url(raw_url: &str) -> (String, String) {
  let lower = raw_url.to_ascii_lowercase();
  if lower.contains("tiktok.com") {
    let vid = raw_url
      .split("/video/")
      .nth(1)
      .and_then(|s| s.split(['?', '/', '&']).next())
      .unwrap_or(raw_url)
      .to_string();
    return ("tiktok".to_string(), vid);
  }
  let vid = if let Some(rest) = raw_url.split("/shorts/").nth(1) {
    rest.split(['?', '/', '&']).next().unwrap_or(raw_url)
  } else if let Some(rest) = raw_url.split("v=").nth(1) {
    rest.split(['&', '#']).next().unwrap_or(raw_url)
  } else {
    raw_url.rsplit('/').next().unwrap_or(raw_url)
  };
  ("youtube".to_string(), vid.to_string())
}

pub fn parse_watch_verdict(agent_2_reply: &str) -> String {
  let first_line = agent_2_reply
    .lines()
    .map(str::trim)
    .find(|l| !l.is_empty())
    .unwrap_or("")
    .to_ascii_uppercase();
  for (tag, label) in [
    ("[NEEDS_FIX]", "NEEDS_FIX"),
    ("[PASSED]", "PASSED"),
    ("[WATCHING]", "WATCHING"),
  ] {
    if first_line.contains(tag) {
      return label.to_string();
    }
  }
  let upper = agent_2_reply.to_ascii_uppercase();
  for (tag, label) in [
    ("[NEEDS_FIX]", "NEEDS_FIX"),
    ("[PASSED]", "PASSED"),
    ("[WATCHING]", "WATCHING"),
  ] {
    if upper.contains(tag) {
      return label.to_string();
    }
  }
  if upper.contains("NEEDS_FIX") || upper.contains("TOLAK") {
    "NEEDS_FIX".to_string()
  } else if upper.contains("PASSED") || upper.contains("LOLOS") {
    "PASSED".to_string()
  } else {
    "WATCHING".to_string()
  }
}

async fn run_cmd_capture(program: &str, args: &[&str], timeout_secs: u64) -> Option<String> {
  let mut cmd = Command::new(program);
  cmd.args(args);
  let fut = cmd.output();
  match tokio::time::timeout(Duration::from_secs(timeout_secs), fut).await {
    Ok(Ok(out)) if out.status.success() => {
      Some(String::from_utf8_lossy(&out.stdout).to_string())
    }
    _ => None,
  }
}

fn is_repeat_eligible(v: &DiscoveredVideo, repeat_shorts_only: bool) -> bool {
  !repeat_shorts_only || (v.platform == "youtube" && (v.url.contains("/shorts/") || v.from_seed))
}

fn parse_seed_watchlist_urls(entries: &[String]) -> Vec<DiscoveredVideo> {
  let mut out = Vec::new();
  let mut seen = HashSet::new();
  for raw in entries {
    for line in raw.lines() {
      let trimmed = line.trim();
      if trimmed.is_empty() {
        continue;
      }
      let Some(pos) = trimmed
        .find("https://")
        .or_else(|| trimmed.find("http://"))
      else {
        continue;
      };
      let url_token = trimmed[pos..]
        .split_whitespace()
        .next()
        .unwrap_or("")
        .trim_end_matches(|c: char| matches!(c, ',' | ';' | ')' | ']' | '"'))
        .to_string();
      if url_token.is_empty() {
        continue;
      }
      let (platform, video_id) = classify_video_url(&url_token);
      if video_id.is_empty() || !seen.insert(format!("{platform}:{video_id}")) {
        continue;
      }
      let prefix_title = trimmed[..pos]
        .trim()
        .trim_end_matches(|c: char| matches!(c, '—' | '-' | ':' | '–' | ' '))
        .trim();
      let cleaned_title = if let Some(dot_idx) = prefix_title.find(". ") {
        let head = &prefix_title[..dot_idx];
        if !head.is_empty() && head.chars().all(|c| c.is_ascii_digit()) {
          prefix_title[dot_idx + 2..].trim()
        } else {
          prefix_title
        }
      } else {
        prefix_title
      };
      let title = if cleaned_title.is_empty() {
        format!("Curated {platform} ({video_id})")
      } else {
        cleaned_title.to_string()
      };
      out.push(DiscoveredVideo {
        platform,
        video_id,
        url: url_token,
        title,
        from_seed: true,
      });
    }
  }
  out
}

async fn discover_feed(
  feed_url: &str,
  platform: &str,
  tiktok_base: &str,
  shorts_only: bool,
) -> Vec<DiscoveredVideo> {
  let clean = feed_url.trim();
  if clean.is_empty() {
    return Vec::new();
  }
  let mut targets = Vec::new();
  if platform == "youtube" {
    let base = clean
      .trim_end_matches('/')
      .trim_end_matches("/shorts")
      .trim_end_matches("/videos")
      .trim_end_matches('/');
    if shorts_only {
      targets.push(format!("{base}/shorts"));
    } else if !clean.contains("/shorts") && !clean.contains("/videos") {
      targets.push(format!("{base}/shorts"));
      targets.push(format!("{base}/videos"));
    } else {
      targets.push(clean.to_string());
    }
  } else {
    targets.push(clean.to_string());
  }

  let mut out = Vec::new();
  let mut seen = HashSet::new();
  for target in targets {
    let target_is_shorts = target.contains("/shorts");
    let Some(stdout) = run_cmd_capture(
      "yt-dlp",
      &[
        "--flat-playlist",
        "--dump-single-json",
        "--no-warnings",
        "--playlist-items",
        "1-60",
        &target,
      ],
      35,
    )
    .await
    else {
      continue;
    };
    let Ok(val) = serde_json::from_str::<Value>(&stdout) else {
      continue;
    };
    let Some(entries) = val.get("entries").and_then(|e| e.as_array()) else {
      continue;
    };
    for entry in entries {
      let id = entry
        .get("id")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
      if id.is_empty() || !seen.insert(id.clone()) {
        continue;
      }
      let title = entry
        .get("title")
        .and_then(|v| v.as_str())
        .unwrap_or("Untitled clip")
        .to_string();
      let url = entry
        .get("webpage_url")
        .or_else(|| entry.get("url"))
        .and_then(|v| v.as_str())
        .filter(|u| u.starts_with("http"))
        .map(ToString::to_string)
        .unwrap_or_else(|| {
          if platform == "tiktok" {
            let base = tiktok_base.trim_end_matches('/');
            format!("{base}/video/{id}")
          } else if target_is_shorts {
            format!("https://www.youtube.com/shorts/{id}")
          } else {
            format!("https://www.youtube.com/watch?v={id}")
          }
        });
      let normalized_url = if platform == "youtube" && target_is_shorts && !url.contains("/shorts/") {
        format!("https://www.youtube.com/shorts/{id}")
      } else {
        url
      };
      if platform == "youtube" && shorts_only && !normalized_url.contains("/shorts/") {
        continue;
      }
      out.push(DiscoveredVideo {
        platform: platform.to_string(),
        video_id: id,
        url: normalized_url,
        title,
        from_seed: false,
      });
    }
  }
  out
}

async fn probe_uploaded_video(url: &str) -> Result<VideoProbe, String> {
  let (fallback_platform, fallback_vid) = classify_video_url(url);
  let stdout = run_cmd_capture(
    "yt-dlp",
    &["--dump-single-json", "--no-warnings", "--no-playlist", url],
    32,
  )
  .await;

  let Some(raw) = stdout else {
    return Ok(VideoProbe {
      platform: fallback_platform,
      video_id: fallback_vid,
      url: url.to_string(),
      title: format!("Live URL ({url})"),
      description: String::new(),
      duration_secs: None,
      width: None,
      height: None,
      views: None,
      likes: None,
      comments_count: None,
      has_audio: true,
      frames_verified: false,
      frame_summary: "Metadata yt-dlp timeout/rate-limited; agent review memakai URL & riwayat ledger.".to_string(),
    });
  };

  let val: Value = serde_json::from_str(&raw).map_err(|e| format!("Parse yt-dlp JSON: {e}"))?;
  let video_id = val
    .get("id")
    .and_then(|v| v.as_str())
    .unwrap_or(&fallback_vid)
    .to_string();
  let title = val
    .get("title")
    .and_then(|v| v.as_str())
    .unwrap_or("Untitled")
    .to_string();
  let description = val
    .get("description")
    .and_then(|v| v.as_str())
    .unwrap_or("")
    .chars()
    .take(650)
    .collect::<String>();
  let duration_secs = val
    .get("duration")
    .and_then(|v| v.as_f64().map(|f| f.round() as i64).or_else(|| v.as_i64()));
  let width = val.get("width").and_then(|v| v.as_i64());
  let height = val.get("height").and_then(|v| v.as_i64());
  let views = val.get("view_count").and_then(|v| v.as_i64());
  let likes = val.get("like_count").and_then(|v| v.as_i64());
  let comments_count = val.get("comment_count").and_then(|v| v.as_i64());
  let acodec = val.get("acodec").and_then(|v| v.as_str()).unwrap_or("");
  let mut has_audio = acodec != "none";

  // Verify real frames at 25% & 75% via ffmpeg if a direct stream URL is available
  let mut frames_verified = false;
  let mut frame_summary = "Metadata live terambil dari platform.".to_string();
  if let Some(stream_url) = val.get("url").and_then(|v| v.as_str()) {
    let dur = duration_secs.unwrap_or(20).max(4);
    let t1 = ((dur as f64) * 0.25).max(1.0);
    let t2 = ((dur as f64) * 0.75).max(2.0);
    let temp_dir = std::env::temp_dir().join(format!("mh_watch_{}", Uuid::new_v4()));
    let _ = std::fs::create_dir_all(&temp_dir);
    let f25 = temp_dir.join("f25.jpg");
    let f75 = temp_dir.join("f75.jpg");
    let f25_s = f25.to_string_lossy().to_string();
    let f75_s = f75.to_string_lossy().to_string();
    let t1_s = format!("{t1:.1}");
    let t2_s = format!("{t2:.1}");

    let _ = run_cmd_capture(
      "ffmpeg",
      &["-y", "-ss", &t1_s, "-i", stream_url, "-frames:v", "1", "-q:v", "5", &f25_s],
      14,
    )
    .await;
    let _ = run_cmd_capture(
      "ffmpeg",
      &["-y", "-ss", &t2_s, "-i", stream_url, "-frames:v", "1", "-q:v", "5", &f75_s],
      14,
    )
    .await;
    let ok25 = std::fs::metadata(&f25).map(|m| m.len() > 1000).unwrap_or(false);
    let ok75 = std::fs::metadata(&f75).map(|m| m.len() > 1000).unwrap_or(false);
    frames_verified = ok25 && ok75;
    if frames_verified {
      frame_summary = format!("2 frame (25%={t1_s}s & 75%={t2_s}s) terekstrak & valid.");
    }
    if let Some(probe_out) = run_cmd_capture(
      "ffprobe",
      &["-v", "error", "-show_streams", "-select_streams", "a", "-of", "csv=p=0", stream_url],
      10,
    )
    .await
    {
      has_audio = !probe_out.trim().is_empty();
    }
    let _ = std::fs::remove_dir_all(&temp_dir);
  }

  Ok(VideoProbe {
    platform: fallback_platform,
    video_id,
    url: url.to_string(),
    title,
    description,
    duration_secs,
    width,
    height,
    views,
    likes,
    comments_count,
    has_audio,
    frames_verified,
    frame_summary,
  })
}

fn find_watcher_agents(agents: &[Agent], name_1: &str, name_2: &str) -> Option<(Agent, Agent)> {
  let enabled: Vec<Agent> = agents.iter().filter(|a| a.enabled).cloned().collect();
  if enabled.is_empty() {
    return None;
  }
  let find_one = |target: &str| -> Option<Agent> {
    let t = target.trim().to_ascii_lowercase();
    enabled
      .iter()
      .find(|a| {
        a.name.to_ascii_lowercase() == t
          || a.codename.to_ascii_lowercase() == t
          || a.name.to_ascii_lowercase().contains(&t)
      })
      .cloned()
  };

  let a1 = find_one(name_1).unwrap_or_else(|| enabled[0].clone());
  let a2 = find_one(name_2)
    .filter(|a| a.id != a1.id)
    .or_else(|| enabled.iter().find(|a| a.id != a1.id).cloned())
    .unwrap_or_else(|| a1.clone());
  Some((a1, a2))
}

/// Roster watcher tambahan (di luar 2 lead): agen-agen yang ikut menonton dan
/// menulis verdict DI DALAM room watch, supaya room itu terdaftar sebagai chat
/// di Muse mereka dan verdict mereka masuk ledger room (bukan log lokal).
/// Daftar dibaca dari settings `watcher_roster_names` (comma-separated, cocok
/// dengan nama/codename seperti find_watcher_agents). Kalau daftar kosong,
/// semua agen aktif kecuali 2 lead dipakai sebagai roster.
fn find_watcher_roster(
  agents: &[Agent],
  roster_csv: &str,
  exclude_ids: &[String],
) -> Vec<Agent> {
  let enabled: Vec<Agent> = agents
    .iter()
    .filter(|a| a.enabled && !exclude_ids.contains(&a.id))
    .cloned()
    .collect();
  let wanted: Vec<String> = roster_csv
    .split(',')
    .map(|s| s.trim().to_ascii_lowercase())
    .filter(|s| !s.is_empty())
    .collect();
  if wanted.is_empty() {
    return enabled;
  }
  let mut out: Vec<Agent> = Vec::new();
  for name in &wanted {
    if let Some(a) = enabled.iter().find(|a| {
      a.name.to_ascii_lowercase() == *name
        || a.codename.to_ascii_lowercase() == *name
        || a.name.to_ascii_lowercase().contains(name.as_str())
    }) {
      if !out.iter().any(|x| x.id == a.id) {
        out.push(a.clone());
      }
    }
  }
  out
}

/// Satu giliran roster per siklus: prompt N roster agent berikutnya
/// (round-robin dari `cycle_count`, N = `watcher_roster_per_cycle`) di room
/// watch, minta mereka tonton 1 video terbaru dan tulis verdict di room itu.
/// Best-effort: agen yang gagal diprompt dicatat sebagai pesan sistem di room
/// dan siklus lanjut ke agen berikutnya; kegagalan roster TIDAK menggagalkan
/// siklus utama 2 lead.
async fn run_roster_coverage_pass(
  events: &Arc<EventHub>,
  db: &Arc<Database>,
  settings: &crate::storage::AppSettings,
  room_id: &str,
  cycle_count: u64,
) {
  let agents = match db.list_agents() {
    Ok(a) => a,
    Err(_) => return,
  };
  let leads = find_watcher_agents(
    &agents,
    &settings.watcher_agent_1_name,
    &settings.watcher_agent_2_name,
  );
  let exclude: Vec<String> = match leads {
    Some((a1, a2)) => vec![a1.id, a2.id],
    None => vec![],
  };
  let roster = find_watcher_roster(&agents, &settings.watcher_roster_names, &exclude);
  if roster.is_empty() {
    return;
  }
  let per_cycle = settings.watcher_roster_per_cycle.clamp(1, 10) as usize;
  let start = ((cycle_count as usize).saturating_mul(per_cycle)) % roster.len();
  let mut picked: Vec<Agent> = Vec::new();
  for i in 0..per_cycle {
    let a = roster[(start + i) % roster.len()].clone();
    if !picked.iter().any(|x| x.id == a.id) {
      picked.push(a);
    }
  }
  for agent in picked {
    let prompt = format!(
      "[SYSTEM: WATCH COVERAGE — {}]\nTugas: tonton 1 video TERBARU YouTube @KlipKlopGG (channel UCoEA-uDe6qoxrYv2NhEp0nQ) ATAU TikTok @klip.klop64 yang belum ada verdict-mu, lalu TULIS VERDICTMU DI ROOM INI dengan format exact:\n[WATCHING / NEEDS_FIX] | videoId | platform | alasan singkat | @{} | waktu WIB\nAturan: cek channel resmi dulu (jangan channel lain), jangan invent alasan, kalau cacat belum terbukti tulis WATCHING + catatan belum terverifikasi.",
      agent.name, agent.name
    );
    match orchestrator::execute_single_agent(
      events,
      db,
      settings,
      &agent,
      room_id,
      cycle_count as i64,
      "watch",
      &prompt,
      "watcher-roster",
    )
    .await
    {
      Ok(_) => {}
      Err(e) => {
        let m = ChatMessage {
          id: Uuid::new_v4().to_string(),
          room_id: room_id.to_string(),
          sender_type: "system".to_string(),
          agent_id: Some(agent.id.clone()),
          agent_name: Some("Watchdog YT+TT (24/7)".to_string()),
          agent_role: Some("Continuous Post-Upload Monitor".to_string()),
          agent_color: Some("#22d3ee".to_string()),
          content: format!(
            "[ROSTER] {} tidak bisa diprompt siklus ini: {}",
            agent.name, e
          ),
          provider_used: Some("watchdog-roster".to_string()),
          round_num: cycle_count as i64,
          mode: Some("watch".to_string()),
          latency_ms: None,
          receipts: vec!["⚠️".to_string()],
          created_at: Utc::now().to_rfc3339(),
        };
        let _ = db.insert_message(&m);
        events.emit(WarRoomEvent::MessageCreated { message: m });
      }
    }
  }
}

fn build_telemetry_watch_audit(
  probe: &VideoProbe,
  agent_name: &str,
  prev_views_txt: &str,
  is_gate: bool,
  reason_hint: &str,
) -> String {
  let text_blob = format!("{} {}", probe.title, probe.description).to_ascii_lowercase();
  let has_hashtag = text_blob.contains('#');
  let has_motionklip = text_blob.contains("#motionklip");
  let is_windah = text_blob.contains("windah") || text_blob.contains("gta");
  let ratio_tag = match (probe.width, probe.height) {
    (Some(w), Some(h)) if h > w => format!("9:16 portrait ({w}x{h})"),
    (Some(w), Some(h)) if w > h => format!("16:9 landscape ({w}x{h})"),
    _ => "resolusi default".to_string(),
  };
  let dur_txt = probe
    .duration_secs
    .map(|d| format!("{d}s"))
    .unwrap_or_else(|| "-".to_string());
  let views = probe.views.unwrap_or(0);
  let likes = probe.likes.unwrap_or(0);
  let comments = probe.comments_count.unwrap_or(0);

  if !is_gate {
    let tag_note = if is_windah && !has_motionklip {
      "Perhatian: klip gaming/Windah belum menampilkan #MotionKlip paling depan."
    } else if !has_hashtag {
      "Perhatian: belum ada hashtag terdeteksi di judul/deskripsi."
    } else {
      "Hashtag terdeteksi pada metadata tayang."
    };
    return format!(
      "[Audit Telemetri {} — Watchdog 24/7]\n\
1. Platform: {} | Durasi: {} | Format: {} | Audio: {}\n\
2. Tagging: {}\n\
3. Traksi Live: {} views{}, {} likes, {} komentar. Frame check: {}\n\
4. Catatan fallback: {} (tambahkan Fallback API di Settings bila butuh narasi AI di cloud).",
      agent_name,
      probe.platform.to_uppercase(),
      dur_txt,
      ratio_tag,
      if probe.has_audio { "OK" } else { "NO_AUDIO" },
      tag_note,
      views,
      prev_views_txt,
      likes,
      comments,
      probe.frame_summary,
      reason_hint.lines().next().unwrap_or("Muse VM fallback")
    );
  }

  let verdict_tag = if !probe.has_audio {
    "[NEEDS_FIX]"
  } else if probe.duration_secs.is_none() && probe.views.is_none() {
    "[WATCHING]"
  } else if is_windah && !has_motionklip {
    "[WATCHING]"
  } else if views > 0 {
    "[PASSED]"
  } else {
    "[WATCHING]"
  };

  format!(
    "{verdict_tag} QA Gate {agent_name} ({} | {dur_txt} | {ratio_tag}): Audio={}, Views={views}, Likes={likes}, Komentar={comments}. {}",
    probe.platform.to_uppercase(),
    if probe.has_audio { "OK" } else { "HILANG" },
    if verdict_tag == "[NEEDS_FIX]" {
      "Segera periksa audio oleh @Kali sebelum dorong promosi."
    } else if verdict_tag == "[WATCHING]" {
      "Masuk rotasi pantau nonstop untuk cek pertumbuhan views & komentar."
    } else {
      "Layak tayang & lolos pengecekan live."
    }
  )
}

fn emit_ticker(events: &EventHub, text: impl Into<String>, kind: &str) {
  events.emit(WarRoomEvent::TickerLog {
    id: Uuid::new_v4().to_string(),
    timestamp: chrono::Local::now().format("%H:%M:%S").to_string(),
    text: text.into(),
    kind: kind.to_string(),
  });
}

pub async fn run_single_watch_cycle(
  events: &Arc<EventHub>,
  db: &Arc<Database>,
  ctrl: &WatcherControl,
  force_now: bool,
) -> Result<Option<WatchReport>, String> {
  let _guard = ctrl.cycle_lock.lock().await;
  let settings = db.get_settings()?;
  if !settings.watcher_enabled && !force_now {
    return Ok(None);
  }

  let agents = db.list_agents()?;
  let Some((agent_1, agent_2)) = find_watcher_agents(
    &agents,
    &settings.watcher_agent_1_name,
    &settings.watcher_agent_2_name,
  ) else {
    return Err("Tidak ada agen aktif untuk menjalankan 2-Agent Watchdog".to_string());
  };

  if let Ok(mut st) = ctrl.status.lock() {
    st.running_cycle = true;
    st.last_error = None;
  }

  // 1. Check manual queue first
  let mut picked: Option<(String, Option<String>)> = {
    ctrl
      .manual_queue
      .lock()
      .ok()
      .and_then(|mut q| q.pop_front().map(|u| (u, None)))
  };

  // 2. Otherwise discover YouTube + TikTok live feeds
  let existing_reports = db.list_watch_reports(200).unwrap_or_default();
  let report_by_id: HashMap<String, WatchReport> = existing_reports
    .iter()
    .map(|r| (r.id.clone(), r.clone()))
    .collect();

  if picked.is_none() {
    let mut discovered = parse_seed_watchlist_urls(&settings.watcher_seed_urls);
    let mut seen_keys: HashSet<String> = discovered
      .iter()
      .map(|v| format!("{}:{}", v.platform, v.video_id))
      .collect();

    let mut live_feed = discover_feed(
      &settings.watcher_youtube_url,
      "youtube",
      "",
      settings.watcher_shorts_only,
    )
    .await;
    live_feed.extend(
      discover_feed(
        &settings.watcher_tiktok_url,
        "tiktok",
        &settings.watcher_tiktok_url,
        false,
      )
      .await,
    );
    for v in live_feed {
      if seen_keys.insert(format!("{}:{}", v.platform, v.video_id)) {
        discovered.push(v);
      }
    }

    // Priority A: Brand-new uploaded video not seen yet
    if let Some(new_vid) = discovered
      .iter()
      .find(|v| !report_by_id.contains_key(&format!("{}:{}", v.platform, v.video_id)))
    {
      picked = Some((new_vid.url.clone(), Some(new_vid.title.clone())));
    } else if settings.watcher_nonstop {
      // Priority B: Continuous nonstop repeat rotation (restricted to YT Shorts when watcher_repeat_shorts_only=true)
      let min_cooldown_secs = if force_now {
        60
      } else {
        (settings.watcher_interval_secs as i64).max(300) * 2
      };
      let now_ts = Utc::now();
      let mut oldest: Option<(&DiscoveredVideo, i64)> = None;
      for v in &discovered {
        if !is_repeat_eligible(v, settings.watcher_repeat_shorts_only) {
          continue;
        }
        let key = format!("{}:{}", v.platform, v.video_id);
        let age_secs = report_by_id
          .get(&key)
          .and_then(|r| DateTime::parse_from_rfc3339(&r.last_checked_at).ok())
          .map(|dt| (now_ts - dt.with_timezone(&Utc)).num_seconds())
          .unwrap_or(i64::MAX);
        if age_secs >= min_cooldown_secs {
          match oldest {
            Some((_, best_age)) if age_secs <= best_age => {}
            _ => oldest = Some((v, age_secs)),
          }
        }
      }
      if let Some((v, _)) = oldest {
        picked = Some((v.url.clone(), Some(v.title.clone())));
      }
    }
  }

  let Some((target_url, hint_title)) = picked else {
    if let Ok(mut st) = ctrl.status.lock() {
      st.running_cycle = false;
      st.cycle_count = st.cycle_count.saturating_add(1);
      st.current_video_url = None;
      st.last_cycle_at = Some(Utc::now().to_rfc3339());
    }
    return Ok(None);
  };

  if let Ok(mut st) = ctrl.status.lock() {
    st.current_video_url = Some(target_url.clone());
  }
  emit_ticker(
    events,
    format!(
      "Watchdog 2-Agen ({} & {}) memeriksa video: {}",
      agent_1.name,
      agent_2.name,
      hint_title.as_deref().unwrap_or(&target_url)
    ),
    "dispatch",
  );

  let probe = match probe_uploaded_video(&target_url).await {
    Ok(p) => p,
    Err(e) => {
      if let Ok(mut st) = ctrl.status.lock() {
        st.running_cycle = false;
        st.current_video_url = None;
        st.last_error = Some(e.clone());
      }
      return Err(e);
    }
  };

  let report_id = format!("{}:{}", probe.platform, probe.video_id);
  let prev = report_by_id.get(&report_id);
  let check_count = prev.map(|p| p.check_count + 1).unwrap_or(1);
  let prev_views_txt = prev
    .and_then(|p| p.views)
    .map(|v| format!(" (sebelumnya {v} views)"))
    .unwrap_or_default();

  let room = db.ensure_watch_room()?;
  let sys_msg = ChatMessage {
    id: Uuid::new_v4().to_string(),
    room_id: room.id.clone(),
    sender_type: "user".to_string(),
    agent_id: None,
    agent_name: Some("Watchdog YT+TT (24/7)".to_string()),
    agent_role: Some("Continuous Post-Upload Monitor".to_string()),
    agent_color: Some("#22d3ee".to_string()),
    content: format!(
      "[WATCH CYCLE #{check_count}] {}\nJudul: {}\nURL: {}\nDurasi: {:?}s | Resolusi: {:?}x{:?} | Views: {:?}{} | Likes: {:?} | Komentar: {:?}\nAudio: {} | Frames: {}",
      probe.platform.to_uppercase(),
      probe.title,
      probe.url,
      probe.duration_secs,
      probe.width,
      probe.height,
      probe.views,
      prev_views_txt,
      probe.likes,
      probe.comments_count,
      if probe.has_audio { "OK" } else { "NO_AUDIO" },
      probe.frame_summary
    ),
    provider_used: Some("watchdog".to_string()),
    round_num: check_count,
    mode: Some("watch".to_string()),
    latency_ms: None,
    receipts: vec!["📺".to_string()],
    created_at: Utc::now().to_rfc3339(),
  };
  let _ = db.insert_message(&sys_msg);
  events.emit(WarRoomEvent::MessageCreated { message: sys_msg });

  let telemetry = json!({
    "platform": probe.platform,
    "videoId": probe.video_id,
    "url": probe.url,
    "title": probe.title,
    "description": probe.description,
    "durationSecs": probe.duration_secs,
    "resolution": format!("{}x{}", probe.width.unwrap_or(0), probe.height.unwrap_or(0)),
    "views": probe.views,
    "likes": probe.likes,
    "commentsCount": probe.comments_count,
    "hasAudio": probe.has_audio,
    "framesVerified": probe.frames_verified,
    "frameCheck": probe.frame_summary,
    "checkCount": check_count,
  });

  let p1 = format!(
    "[SYSTEM: POST-UPLOAD WATCHDOG — AGENT 1 ({})]\n\
Tugas: Tonton & audit klip yang SUDAH terupload ke YouTube/TikTok Klip Klop ini secara objektif.\n\
Data Live Video:\n{}\n\n\
Cek ringkas (4 poin):\n\
1. Kesesuaian judul/caption/hashtag (#MotionKlip paling depan untuk Windah, hashtag relevan untuk cerita).\n\
2. Indikasi payoff visual, audio, & kualitas frame ({}).\n\
3. Sinyal performa views/likes/komentar saat ini{} & kemungkinan duplikat/anomaly.\n\
4. Catatan kritis untuk QA Gate {}.",
    agent_1.name,
    serde_json::to_string_pretty(&telemetry).unwrap_or_default(),
    probe.frame_summary,
    prev_views_txt,
    agent_2.name
  );

  let (a1_reply, _) = match orchestrator::execute_single_agent(
    events,
    db,
    &settings,
    &agent_1,
    &room.id,
    check_count,
    "watch",
    &p1,
    "operator",
  )
  .await
  {
    Ok(r) => r,
    Err(e) => {
      let fallback_txt = build_telemetry_watch_audit(
        &probe,
        &agent_1.name,
        &prev_views_txt,
        false,
        &e,
      );
      let m = ChatMessage {
        id: Uuid::new_v4().to_string(),
        room_id: room.id.clone(),
        sender_type: "agent".to_string(),
        agent_id: Some(agent_1.id.clone()),
        agent_name: Some(agent_1.name.clone()),
        agent_role: Some(agent_1.role.clone()),
        agent_color: Some(agent_1.color.clone()),
        content: fallback_txt.clone(),
        provider_used: Some("watchdog-telemetry".to_string()),
        round_num: check_count,
        mode: Some("watch".to_string()),
        latency_ms: None,
        receipts: vec!["📡".to_string()],
        created_at: Utc::now().to_rfc3339(),
      };
      let _ = db.insert_message(&m);
      events.emit(WarRoomEvent::MessageCreated { message: m });
      (fallback_txt, "watchdog-telemetry".to_string())
    }
  };

  let p2 = format!(
    "[SYSTEM: POST-UPLOAD WATCHDOG — AGENT 2 FINAL QA ({})]\n\
Tugas: Berikan verdict QC akhir atas video yang SUDAH tayang di {} ini berdasarkan data live + hasil audit {}.\n\n\
Data Live Video:\n{}\n\n\
Audit {}:\n{}\n\n\
WAJIB mulai jawaban dengan salah satu tag exact: [PASSED], [WATCHING], atau [NEEDS_FIX].\n\
- [PASSED]: format (9:16/16:9), audio, hashtag, & kualitas siap dorong monetisasi.\n\
- [WATCHING]: video normal, terus pantau perkembangan views/retensi/komentar di siklus berikutnya.\n\
- [NEEDS_FIX]: sebutkan masalah fatal (audio hilang, rasio salah, salah hashtag, dead/error) & instruksi revisi untuk @Kali.",
    agent_2.name,
    probe.platform.to_uppercase(),
    agent_1.name,
    serde_json::to_string_pretty(&telemetry).unwrap_or_default(),
    agent_1.name,
    a1_reply
  );

  let (a2_reply, _) = match orchestrator::execute_single_agent(
    events,
    db,
    &settings,
    &agent_2,
    &room.id,
    check_count,
    "watch",
    &p2,
    &agent_1.id,
  )
  .await
  {
    Ok(r) => r,
    Err(e) => {
      let fallback_txt = build_telemetry_watch_audit(
        &probe,
        &agent_2.name,
        &prev_views_txt,
        true,
        &e,
      );
      let m = ChatMessage {
        id: Uuid::new_v4().to_string(),
        room_id: room.id.clone(),
        sender_type: "agent".to_string(),
        agent_id: Some(agent_2.id.clone()),
        agent_name: Some(agent_2.name.clone()),
        agent_role: Some(agent_2.role.clone()),
        agent_color: Some(agent_2.color.clone()),
        content: fallback_txt.clone(),
        provider_used: Some("watchdog-telemetry".to_string()),
        round_num: check_count,
        mode: Some("watch".to_string()),
        latency_ms: None,
        receipts: vec!["✅".to_string()],
        created_at: Utc::now().to_rfc3339(),
      };
      let _ = db.insert_message(&m);
      events.emit(WarRoomEvent::MessageCreated { message: m });
      (fallback_txt, "watchdog-telemetry".to_string())
    }
  };

  let verdict = parse_watch_verdict(&a2_reply);
  let now = Utc::now().to_rfc3339();
  let report = WatchReport {
    id: report_id,
    platform: probe.platform.clone(),
    video_id: probe.video_id.clone(),
    url: probe.url.clone(),
    title: probe.title.clone(),
    duration_secs: probe.duration_secs,
    width: probe.width,
    height: probe.height,
    views: probe.views,
    likes: probe.likes,
    comments_count: probe.comments_count,
    has_audio: probe.has_audio,
    frames_verified: probe.frames_verified,
    agent_1_name: agent_1.name.clone(),
    agent_1_notes: a1_reply.chars().take(600).collect(),
    agent_2_name: agent_2.name.clone(),
    agent_2_notes: a2_reply.chars().take(600).collect(),
    verdict: verdict.clone(),
    check_count,
    last_checked_at: now.clone(),
    created_at: prev.map(|p| p.created_at.clone()).unwrap_or(now.clone()),
  };
  db.upsert_watch_report(&report)?;
  events.emit(WarRoomEvent::WatchReportUpdated {
    report: report.clone(),
  });
  emit_ticker(
    events,
    format!(
      "Watchdog [{}]: {} ({} views) — {} & {}",
      verdict,
      report.title.chars().take(42).collect::<String>(),
      report.views.unwrap_or(0),
      agent_1.name,
      agent_2.name
    ),
    if verdict == "NEEDS_FIX" { "error" } else { "reply" },
  );

  // Sync to SMILEY / Killua log on first check OR NEEDS_FIX alert
  if check_count == 1 || verdict == "NEEDS_FIX" {
    let klog = KilluaWorkLog {
      id: Uuid::new_v4().to_string(),
      room_id: room.id.clone(),
      room_name: room.name.clone(),
      mode: "watch_24x7".to_string(),
      prompt: format!("[{} {}] {}", verdict, report.platform.to_uppercase(), report.title),
      agents_used: format!("{}, {}", agent_1.name, agent_2.name),
      summary: format!(
        "URL: {}\nViews: {} | Likes: {} | Komentar: {}\nVerdict {}: {}",
        report.url,
        report.views.unwrap_or(0),
        report.likes.unwrap_or(0),
        report.comments_count.unwrap_or(0),
        verdict,
        report.agent_2_notes.chars().take(320).collect::<String>()
      ),
      status: "local".to_string(),
      muse_thread_url: None,
      sync_error: None,
      created_at: Utc::now().to_rfc3339(),
    };
    if db.insert_killua_log(&klog).is_ok() {
      events.emit(WarRoomEvent::KilluaLogUpdated { log: klog.clone() });
      if settings.auto_sync_killua_logs {
        let _ = orchestrator::sync_log_entry_to_killua_muse(events, db, &klog.id).await;
      }
    }
  }

  if let Ok(mut st) = ctrl.status.lock() {
    st.running_cycle = false;
    st.cycle_count = st.cycle_count.saturating_add(1);
    st.current_video_url = None;
    st.last_cycle_at = Some(Utc::now().to_rfc3339());
    st.last_verdict = Some(verdict);
    st.last_error = None;
  }

  // Roster coverage: daftarkan room watch ke watcher roster (round-robin)
  // supaya room ini terdaftar sebagai chat di Muse tiap watcher dan verdict
  // mereka masuk ledger room. Best-effort, tidak menggagalkan siklus.
  let cycle_no = ctrl
    .status
    .lock()
    .map(|st| st.cycle_count)
    .unwrap_or(0);
  run_roster_coverage_pass(events, db, &settings, &room.id, cycle_no).await;

  Ok(Some(report))
}

pub fn spawn_watcher_loop(
  events: Arc<EventHub>,
  db: Arc<Database>,
  ctrl: Arc<WatcherControl>,
) {
  if let Ok(mut st) = ctrl.status.lock() {
    st.runner_active = true;
  }

  tokio::spawn(async move {
    // Brief settle delay on boot
    tokio::time::sleep(Duration::from_secs(4)).await;
    loop {
      let settings = db.get_settings().unwrap_or_default();
      let has_manual = ctrl
        .manual_queue
        .lock()
        .map(|q| !q.is_empty())
        .unwrap_or(false);

      if settings.watcher_enabled || has_manual {
        if let Err(err) = run_single_watch_cycle(&events, &db, &ctrl, has_manual).await {
          if let Ok(mut st) = ctrl.status.lock() {
            st.running_cycle = false;
            st.current_video_url = None;
            st.last_error = Some(err);
          }
        }
      }

      let interval = settings.watcher_interval_secs.clamp(25, 3600);
      tokio::select! {
        _ = ctrl.wake.notified() => {}
        _ = tokio::time::sleep(Duration::from_secs(interval)) => {}
      }
    }
  });
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn classify_and_verdict_parsing() {
    assert_eq!(
      classify_video_url("https://www.youtube.com/shorts/abcDEF123"),
      ("youtube".to_string(), "abcDEF123".to_string())
    );
    assert_eq!(
      classify_video_url("https://www.tiktok.com/@klip.klop64/video/7717169120906611974?is_from_webapp=1"),
      ("tiktok".to_string(), "7717169120906611974".to_string())
    );
    assert_eq!(parse_watch_verdict("[PASSED] Resolusi 9:16 aman."), "PASSED");
    assert_eq!(parse_watch_verdict("[NEEDS_FIX] @Kali subtitle kepotong."), "NEEDS_FIX");
    assert_eq!(parse_watch_verdict("[WATCHING] Pantau 24 jam lagi."), "WATCHING");
    assert_eq!(
      parse_watch_verdict("[WATCHING]\nFormat aman; NEEDS_FIX hanya jika audio mati."),
      "WATCHING"
    );

    let yt_short = DiscoveredVideo {
      platform: "youtube".into(),
      video_id: "abc".into(),
      url: "https://www.youtube.com/shorts/abc".into(),
      title: "Short".into(),
      from_seed: false,
    };
    let yt_long = DiscoveredVideo {
      platform: "youtube".into(),
      video_id: "xyz".into(),
      url: "https://www.youtube.com/watch?v=xyz".into(),
      title: "Long".into(),
      from_seed: false,
    };
    let tt = DiscoveredVideo {
      platform: "tiktok".into(),
      video_id: "999".into(),
      url: "https://www.tiktok.com/@klip.klop64/video/999".into(),
      title: "TT".into(),
      from_seed: false,
    };
    assert!(is_repeat_eligible(&yt_short, true));
    assert!(!is_repeat_eligible(&yt_long, true));
    assert!(!is_repeat_eligible(&tt, true));
    assert!(is_repeat_eligible(&tt, false));

    let seeds = parse_seed_watchlist_urls(&[
      "1. defuse standoff — https://www.youtube.com/shorts/zPX-cLz2FdY".to_string(),
      "9. windah gerakan tiktok — https://www.youtube.com/watch?v=Ui-n0VfqFQQ".to_string(),
      "1. defuse standoff — https://www.tiktok.com/@klip.klop64/video/7717144505098571015".to_string(),
    ]);
    assert_eq!(seeds.len(), 3);
    assert_eq!(seeds[0].title, "defuse standoff");
    assert_eq!(seeds[0].video_id, "zPX-cLz2FdY");
    assert!(is_repeat_eligible(&seeds[1], true));
    assert!(!is_repeat_eligible(&seeds[2], true));
  }
}
