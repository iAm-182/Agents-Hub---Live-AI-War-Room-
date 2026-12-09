use crate::storage::FallbackProviderSecret;
use futures_util::StreamExt;
use serde_json::{json, Value};
use std::time::Duration;
use tokio::sync::mpsc::UnboundedSender;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ProviderId(&'static str);

impl ProviderId {
  pub fn muse() -> Self {
    Self("muse")
  }

  pub fn as_str(&self) -> &'static str {
    self.0
  }
}

pub async fn call_fallback_provider(
  provider: &FallbackProviderSecret,
  system_prompt: &str,
  user_prompt: &str,
  progress_tx: Option<UnboundedSender<String>>,
) -> Result<String, String> {
  let client = reqwest::Client::builder()
    .connect_timeout(Duration::from_secs(15))
    .timeout(Duration::from_secs(120))
    .build()
    .map_err(|e| format!("Fallback HTTP client error: {e}"))?;

  if provider.kind == "gemini" {
    return call_gemini_native(&client, provider, system_prompt, user_prompt, progress_tx).await;
  }

  // OpenAI-compatible chat completions (works with OpenAI, OpenRouter, DeepSeek, Groq, Ollama, Gemini OpenAI endpoint)
  let base = provider.base_url.trim().trim_end_matches('/');
  let url = if base.ends_with("/chat/completions") {
    base.to_string()
  } else {
    format!("{base}/chat/completions")
  };

  let mut messages = Vec::new();
  if !system_prompt.trim().is_empty() {
    messages.push(json!({ "role": "system", "content": system_prompt }));
  }
  messages.push(json!({ "role": "user", "content": user_prompt }));

  let body = json!({
    "model": provider.model,
    "messages": messages,
    "stream": true,
    "temperature": 0.7
  });

  let mut req = client
    .post(&url)
    .header(reqwest::header::CONTENT_TYPE, "application/json")
    .json(&body);

  if !provider.api_key.trim().is_empty() {
    req = req.header(
      reqwest::header::AUTHORIZATION,
      format!("Bearer {}", provider.api_key.trim()),
    );
  }

  let resp = req
    .send()
    .await
    .map_err(|e| format!("Fallback request failed ({}): {e}", provider.name))?;

  let status = resp.status();
  if !status.is_success() {
    let err_body = resp.text().await.unwrap_or_default();
    let clip: String = err_body.chars().take(300).collect();
    return Err(format!("Fallback HTTP {status} ({}): {clip}", provider.name));
  }

  let mut full_text = String::new();
  let mut line_buf = String::new();
  let mut stream = resp.bytes_stream();

  while let Some(chunk_res) = stream.next().await {
    let chunk = chunk_res.map_err(|e| format!("Fallback stream read error: {e}"))?;
    let s = String::from_utf8_lossy(&chunk);
    line_buf.push_str(&s);

    while let Some(nl_pos) = line_buf.find('\n') {
      let line = line_buf[..nl_pos].trim().to_string();
      line_buf.drain(..=nl_pos);

      if line.is_empty() || line.starts_with(':') {
        continue;
      }
      if let Some(data) = line.strip_prefix("data:") {
        let payload = data.trim();
        if payload == "[DONE]" {
          break;
        }
        if let Ok(v) = serde_json::from_str::<Value>(payload) {
          let delta = v
            .get("choices")
            .and_then(|c| c.get(0))
            .and_then(|c| c.get("delta"))
            .and_then(|d| d.get("content"))
            .and_then(|t| t.as_str())
            .or_else(|| {
              v.get("choices")
                .and_then(|c| c.get(0))
                .and_then(|c| c.get("message"))
                .and_then(|m| m.get("content"))
                .and_then(|t| t.as_str())
            });
          if let Some(piece) = delta {
            if !piece.is_empty() {
              full_text.push_str(piece);
              if let Some(tx) = &progress_tx {
                let _ = tx.send(full_text.clone());
              }
            }
          }
        }
      } else if line.starts_with('{') {
        // Non-SSE JSON response fallback
        if let Ok(v) = serde_json::from_str::<Value>(&line) {
          if let Some(content) = v
            .get("choices")
            .and_then(|c| c.get(0))
            .and_then(|c| c.get("message"))
            .and_then(|m| m.get("content"))
            .and_then(|t| t.as_str())
          {
            full_text.push_str(content);
            if let Some(tx) = &progress_tx {
              let _ = tx.send(full_text.clone());
            }
          }
        }
      }
    }
  }

  // Flush any trailing non-SSE JSON body
  let trailing = line_buf.trim();
  if full_text.is_empty() && trailing.starts_with('{') {
    if let Ok(v) = serde_json::from_str::<Value>(trailing) {
      if let Some(content) = v
        .get("choices")
        .and_then(|c| c.get(0))
        .and_then(|c| c.get("message"))
        .and_then(|m| m.get("content"))
        .and_then(|t| t.as_str())
      {
        full_text.push_str(content);
      }
    }
  }

  if full_text.trim().is_empty() {
    Err(format!("Fallback provider '{}' returned empty reply", provider.name))
  } else {
    Ok(full_text)
  }
}

async fn call_gemini_native(
  client: &reqwest::Client,
  provider: &FallbackProviderSecret,
  system_prompt: &str,
  user_prompt: &str,
  progress_tx: Option<UnboundedSender<String>>,
) -> Result<String, String> {
  let base = if provider.base_url.trim().is_empty() {
    "https://generativelanguage.googleapis.com/v1beta"
  } else {
    provider.base_url.trim().trim_end_matches('/')
  };
  let url = format!(
    "{base}/models/{}:generateContent?key={}",
    provider.model.trim(),
    provider.api_key.trim()
  );

  let mut body = json!({
    "contents": [{ "role": "user", "parts": [{ "text": user_prompt }] }]
  });
  if !system_prompt.trim().is_empty() {
    body["systemInstruction"] = json!({ "parts": [{ "text": system_prompt }] });
  }

  let resp = client
    .post(&url)
    .json(&body)
    .send()
    .await
    .map_err(|e| format!("Gemini request failed: {e}"))?;
  let status = resp.status();
  let txt = resp.text().await.unwrap_or_default();
  if !status.is_success() {
    let clip: String = txt.chars().take(300).collect();
    return Err(format!("Gemini HTTP {status}: {clip}"));
  }
  let v: Value = serde_json::from_str(&txt).map_err(|e| format!("Gemini JSON parse error: {e}"))?;
  let reply = v
    .get("candidates")
    .and_then(|c| c.get(0))
    .and_then(|c| c.get("content"))
    .and_then(|c| c.get("parts"))
    .and_then(|p| p.as_array())
    .map(|parts| {
      parts
        .iter()
        .filter_map(|p| p.get("text").and_then(|t| t.as_str()))
        .collect::<Vec<_>>()
        .join("")
    })
    .unwrap_or_default();

  if reply.trim().is_empty() {
    return Err("Gemini returned empty response".to_string());
  }
  if let Some(tx) = &progress_tx {
    let _ = tx.send(reply.clone());
  }
  Ok(reply)
}
