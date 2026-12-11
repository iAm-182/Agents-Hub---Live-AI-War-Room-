use crate::events::{EventHub, WarRoomEvent};
use crate::storage::{Database, HubSyncBundle, SyncMergeStats};
use chrono::Utc;
use serde_json::{json, Value};
use std::sync::Arc;
use std::time::Duration;

fn normalize_remote_base(raw: Option<&str>) -> Option<String> {
  let clean = raw.map(str::trim).filter(|s| !s.is_empty())?;
  let trimmed = clean.trim_end_matches('/');
  if trimmed.starts_with("https://") || trimmed.starts_with("http://") {
    Some(trimmed.to_string())
  } else {
    Some(format!("https://{trimmed}"))
  }
}

fn build_sync_client(timeout_secs: u64) -> Result<reqwest::Client, String> {
  reqwest::Client::builder()
    .timeout(Duration::from_secs(timeout_secs))
    .no_proxy()
    .build()
    .map_err(|e| format!("Sync HTTP client error: {e}"))
}

pub async fn sync_pull_from_remote(
  db: &Arc<Database>,
  events: &EventHub,
) -> Result<SyncMergeStats, String> {
  let settings = db.get_settings()?;
  let Some(base) = normalize_remote_base(settings.instabox_sync_url.as_deref()) else {
    return Err("URL InstaBox Sync belum dikonfigurasi".to_string());
  };
  let token = settings.hub_bridge_token.trim().to_string();
  if token.is_empty() {
    return Err("Bridge token kosong".to_string());
  }

  let client = build_sync_client(12)?;
  let url = format!("{base}/api/sync/export?includeSecrets=1");
  let resp = client
    .get(&url)
    .bearer_auth(&token)
    .send()
    .await
    .map_err(|e| format!("Gagal pull sync dari InstaBox: {e}"))?;

  if !resp.status().is_success() {
    let code = resp.status().as_u16();
    let txt = resp.text().await.unwrap_or_default();
    return Err(format!("InstaBox pull HTTP {code}: {}", txt.chars().take(160).collect::<String>()));
  }

  let mut bundle: HubSyncBundle = resp
    .json()
    .await
    .map_err(|e| format!("Parse HubSyncBundle gagal: {e}"))?;
  // Pull never overrides local active settings wholesale — merges messages, notes, logs, reports, missing agents/accounts
  bundle.authoritative = false;
  let stats = db.merge_sync_bundle(bundle)?;

  events.emit(WarRoomEvent::SyncStatusUpdated {
    state: "pulled".to_string(),
    detail: Some(format!(
      "Pulled +{} msg, {} watch reports dari InstaBox",
      stats.messages_added, stats.watch_reports_synced
    )),
    synced_at: stats.synced_at.clone(),
  });
  Ok(stats)
}

pub async fn sync_push_to_remote(
  db: &Arc<Database>,
  events: &EventHub,
  source: &str,
  authoritative: bool,
  timeout_secs: u64,
) -> Result<SyncMergeStats, String> {
  let settings = db.get_settings()?;
  let Some(base) = normalize_remote_base(settings.instabox_sync_url.as_deref()) else {
    return Err("URL InstaBox Sync belum dikonfigurasi".to_string());
  };
  let token = settings.hub_bridge_token.trim().to_string();
  if token.is_empty() {
    return Err("Bridge token kosong".to_string());
  }

  let bundle = db.export_sync_bundle(source, authoritative, true)?;
  let client = build_sync_client(timeout_secs)?;
  let url = format!("{base}/api/sync/import");
  let resp = client
    .post(&url)
    .bearer_auth(&token)
    .json(&bundle)
    .send()
    .await
    .map_err(|e| format!("Gagal push sync ke InstaBox: {e}"))?;

  if !resp.status().is_success() {
    let code = resp.status().as_u16();
    let txt = resp.text().await.unwrap_or_default();
    return Err(format!("InstaBox push HTTP {code}: {}", txt.chars().take(160).collect::<String>()));
  }

  let stats: SyncMergeStats = resp
    .json()
    .await
    .map_err(|e| format!("Parse SyncMergeStats gagal: {e}"))?;

  events.emit(WarRoomEvent::SyncStatusUpdated {
    state: "pushed".to_string(),
    detail: Some(format!(
      "Synced {} agen, {} msg, {} watch reports -> InstaBox",
      stats.agents_synced, stats.messages_added, stats.watch_reports_synced
    )),
    synced_at: stats.synced_at.clone(),
  });
  Ok(stats)
}

pub async fn sync_bidirectional_now(
  db: &Arc<Database>,
  events: &EventHub,
) -> Result<Value, String> {
  let pull_res = sync_pull_from_remote(db, events).await;
  let push_res = sync_push_to_remote(db, events, "desktop", true, 12).await?;
  Ok(json!({
    "ok": true,
    "syncedAt": Utc::now().to_rfc3339(),
    "pullOk": pull_res.is_ok(),
    "pullStats": pull_res.ok(),
    "pushStats": push_res,
  }))
}
