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
    }
  }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BootstrapState {
  pub agents: Vec<Agent>,
  pub muse_accounts: Vec<MuseAccountView>,
  pub fallback_providers: Vec<FallbackProviderView>,
  pub rooms: Vec<Room>,
  pub notes: Vec<SharedNote>,
  pub settings: AppSettings,
  pub db_path: String,
}

// ===== Cookie Import Normalization =====

pub fn normalize_cookie_input(raw: &str) -> String {
  let trimmed = raw.trim();
  if trimmed.is_empty() {
    return String::new();
  }

  let mut pairs: Vec<(String, String)> = Vec::new();
  let mut seen: HashMap<String, usize> = HashMap::new();

  let push_pair = |pairs: &mut Vec<(String, String)>,
                   seen: &mut HashMap<String, usize>,
                   name: String,
                   value: String| {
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
  };

  let is_allowed_domain = |dom: &str| -> bool {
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
  };

  // 1) JSON array of cookie objects (e.g. Cookie-Editor / EditThisCookie / Get cookies.txt JSON)
  if trimmed.starts_with('[') {
    if let Ok(arr) = serde_json::from_str::<Vec<serde_json::Value>>(trimmed) {
      for item in arr {
        let dom = item
          .get("domain")
          .and_then(|v| v.as_str())
          .unwrap_or_default();
        if !is_allowed_domain(dom) {
          continue;
        }
        let name = item.get("name").and_then(|v| v.as_str()).unwrap_or_default();
        let val = item.get("value").and_then(|v| v.as_str()).unwrap_or_default();
        push_pair(&mut pairs, &mut seen, name.to_string(), val.to_string());
      }
      if !pairs.is_empty() {
        return pairs
          .into_iter()
          .map(|(k, v)| format!("{k}={v}"))
          .collect::<Vec<_>>()
          .join("; ");
      }
    }
  }

  // 2) Netscape cookies.txt format (tab-separated 7 columns)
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
      if is_allowed_domain(cols[0]) {
        push_pair(
          &mut pairs,
          &mut seen,
          cols[5].to_string(),
          cols[6].to_string(),
        );
      }
    }
  }
  if parsed_netscape && !pairs.is_empty() {
    return pairs
      .into_iter()
      .map(|(k, v)| format!("{k}={v}"))
      .collect::<Vec<_>>()
      .join("; ");
  }

  // 3) Raw Cookie header (`Cookie: a=1; b=2` or `a=1; b=2`)
  let header = trimmed
    .strip_prefix("Cookie:")
    .or_else(|| trimmed.strip_prefix("cookie:"))
    .unwrap_or(trimmed)
    .trim();
  for part in header.split(';') {
    if let Some((k, v)) = part.split_once('=') {
      push_pair(&mut pairs, &mut seen, k.to_string(), v.to_string());
    }
  }

  if pairs.is_empty() {
    trimmed.to_string()
  } else {
    pairs
      .into_iter()
      .map(|(k, v)| format!("{k}={v}"))
      .collect::<Vec<_>>()
      .join("; ")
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
    Ok(db)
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

  pub fn get_bootstrap(&self) -> Result<BootstrapState, String> {
    Ok(BootstrapState {
      agents: self.list_agents()?,
      muse_accounts: self.list_muse_accounts()?,
      fallback_providers: self.list_fallback_providers()?,
      rooms: self.list_rooms()?,
      notes: self.list_notes()?,
      settings: self.get_settings()?,
      db_path: self.path.to_string_lossy().to_string(),
    })
  }
}
