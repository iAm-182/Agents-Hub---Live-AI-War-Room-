use base64::Engine as _;
use std::collections::HashMap;
use std::pin::Pin;
use std::sync::{Mutex, OnceLock};
use std::task::{Context, Poll};
use std::time::Duration;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, ReadBuf};
use tokio::net::{TcpListener, TcpStream};

const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);

static WEBVIEW_PROXY_BRIDGE_CACHE: OnceLock<Mutex<HashMap<String, url::Url>>> = OnceLock::new();

pub enum ProxiedStream {
  Tcp(TcpStream),
  Tls(tokio_native_tls::TlsStream<TcpStream>),
}

impl AsyncRead for ProxiedStream {
  fn poll_read(
    self: Pin<&mut Self>,
    cx: &mut Context<'_>,
    buf: &mut ReadBuf<'_>,
  ) -> Poll<std::io::Result<()>> {
    match self.get_mut() {
      ProxiedStream::Tcp(s) => Pin::new(s).poll_read(cx, buf),
      ProxiedStream::Tls(s) => Pin::new(s).poll_read(cx, buf),
    }
  }
}

impl AsyncWrite for ProxiedStream {
  fn poll_write(
    self: Pin<&mut Self>,
    cx: &mut Context<'_>,
    buf: &[u8],
  ) -> Poll<std::io::Result<usize>> {
    match self.get_mut() {
      ProxiedStream::Tcp(s) => Pin::new(s).poll_write(cx, buf),
      ProxiedStream::Tls(s) => Pin::new(s).poll_write(cx, buf),
    }
  }

  fn poll_flush(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
    match self.get_mut() {
      ProxiedStream::Tcp(s) => Pin::new(s).poll_flush(cx),
      ProxiedStream::Tls(s) => Pin::new(s).poll_flush(cx),
    }
  }

  fn poll_shutdown(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
    match self.get_mut() {
      ProxiedStream::Tcp(s) => Pin::new(s).poll_shutdown(cx),
      ProxiedStream::Tls(s) => Pin::new(s).poll_shutdown(cx),
    }
  }
}

fn connect_default_port(scheme: &str) -> u16 {
  match scheme {
    "https" => 443,
    "socks5" | "socks5h" => 1080,
    _ => 8080,
  }
}

pub async fn connect_proxied_stream(
  proxy_url: Option<&url::Url>,
  target_host: &str,
  target_port: u16,
) -> Result<ProxiedStream, String> {
  let clean_host = target_host.trim_matches(['[', ']']);
  let Some(proxy) = proxy_url else {
    let addr = format!("{clean_host}:{target_port}");
    let stream = tokio::time::timeout(CONNECT_TIMEOUT, TcpStream::connect(&addr))
      .await
      .map_err(|_| format!("TCP connect timeout to {addr}"))?
      .map_err(|e| format!("TCP connect failed to {addr}: {e}"))?;
    let _ = stream.set_nodelay(true);
    return Ok(ProxiedStream::Tcp(stream));
  };

  let proxy_host = proxy
    .host_str()
    .ok_or_else(|| "Proxy URL missing host".to_string())?;
  let proxy_port = proxy
    .port_or_known_default()
    .unwrap_or_else(|| connect_default_port(proxy.scheme()));
  let proxy_addr = format!("{proxy_host}:{proxy_port}");

  let mut stream = tokio::time::timeout(CONNECT_TIMEOUT, TcpStream::connect(&proxy_addr))
    .await
    .map_err(|_| format!("Proxy connect timeout ({proxy_addr})"))?
    .map_err(|e| format!("Proxy connect failed ({proxy_addr}): {e}"))?;
  let _ = stream.set_nodelay(true);

  match proxy.scheme() {
    "socks5" | "socks5h" => {
      socks5_handshake(&mut stream, proxy, clean_host, target_port).await?;
      Ok(ProxiedStream::Tcp(stream))
    }
    "https" => {
      let connector = native_tls::TlsConnector::new()
        .map_err(|e| format!("HTTPS proxy TLS init failed: {e}"))?;
      let tokio_tls = tokio_native_tls::TlsConnector::from(connector);
      let mut tls_stream = tokio::time::timeout(CONNECT_TIMEOUT, tokio_tls.connect(proxy_host, stream))
        .await
        .map_err(|_| format!("HTTPS proxy TLS handshake timeout ({proxy_host})"))?
        .map_err(|e| format!("HTTPS proxy TLS handshake failed ({proxy_host}): {e}"))?;
      http_connect_handshake(&mut tls_stream, proxy, clean_host, target_port).await?;
      Ok(ProxiedStream::Tls(tls_stream))
    }
    _ => {
      http_connect_handshake(&mut stream, proxy, clean_host, target_port).await?;
      Ok(ProxiedStream::Tcp(stream))
    }
  }
}

/// Returns a WebView2-compatible proxy URL: if `upstream` uses `https://` TLS or
/// carries auth credentials, starts a tiny local loopback CONNECT relay once per
/// upstream URL so WebView2 never hits `http://` scheme mismatch or 407 prompts.
pub async fn ensure_webview_proxy_url(upstream: &url::Url) -> Result<url::Url, String> {
  let needs_bridge = upstream.scheme() == "https"
    || !upstream.username().is_empty()
    || upstream.password().is_some();
  if !needs_bridge {
    return Ok(upstream.clone());
  }

  let key = upstream.as_str().to_string();
  let cache = WEBVIEW_PROXY_BRIDGE_CACHE.get_or_init(|| Mutex::new(HashMap::new()));
  if let Ok(guard) = cache.lock() {
    if let Some(existing) = guard.get(&key) {
      return Ok(existing.clone());
    }
  }

  let listener = TcpListener::bind("127.0.0.1:0")
    .await
    .map_err(|e| format!("Failed binding local WebView proxy bridge: {e}"))?;
  let local_addr = listener
    .local_addr()
    .map_err(|e| format!("Failed reading local proxy port: {e}"))?;
  let local_url = url::Url::parse(&format!("http://127.0.0.1:{}", local_addr.port()))
    .map_err(|e| e.to_string())?;

  let upstream_owned = upstream.clone();
  tokio::spawn(async move {
    loop {
      let Ok((mut client, _)) = listener.accept().await else {
        break;
      };
      let up = upstream_owned.clone();
      tokio::spawn(async move {
        let _ = relay_webview_client(&mut client, &up).await;
      });
    }
  });

  if let Ok(mut guard) = cache.lock() {
    guard.insert(key, local_url.clone());
  }
  Ok(local_url)
}

async fn relay_webview_client(client: &mut TcpStream, upstream: &url::Url) -> Result<(), String> {
  let _ = client.set_nodelay(true);
  let mut buf = Vec::with_capacity(2048);
  let mut tmp = [0u8; 1024];
  let head_end;
  loop {
    let n = tokio::time::timeout(Duration::from_secs(10), client.read(&mut tmp))
      .await
      .map_err(|_| "Local proxy read timeout".to_string())?
      .map_err(|e| e.to_string())?;
    if n == 0 {
      return Err("Client closed".to_string());
    }
    buf.extend_from_slice(&tmp[..n]);
    if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
      head_end = pos + 4;
      break;
    }
    if buf.len() > 32_768 {
      return Err("Request header too large".to_string());
    }
  }

  let head_str = std::str::from_utf8(&buf[..head_end]).unwrap_or_default();
  let first_line = head_str.lines().next().unwrap_or_default();
  let mut parts = first_line.split_whitespace();
  let method = parts.next().unwrap_or_default();
  let target = parts.next().unwrap_or_default();

  if method.eq_ignore_ascii_case("CONNECT") {
    let (host, port) = if let Some((h, p)) = target.rsplit_once(':') {
      (h.trim_matches(['[', ']']), p.parse::<u16>().unwrap_or(443))
    } else {
      (target.trim_matches(['[', ']']), 443)
    };
    let mut remote = match connect_proxied_stream(Some(upstream), host, port).await {
      Ok(s) => s,
      Err(e) => {
        let _ = client
          .write_all(format!("HTTP/1.1 502 Bad Gateway\r\n\r\n{e}").as_bytes())
          .await;
        return Err(e);
      }
    };
    client
      .write_all(b"HTTP/1.1 200 Connection established\r\n\r\n")
      .await
      .map_err(|e| e.to_string())?;
    if head_end < buf.len() {
      remote
        .write_all(&buf[head_end..])
        .await
        .map_err(|e| e.to_string())?;
    }
    let _ = tokio::io::copy_bidirectional(client, &mut remote).await;
    Ok(())
  } else if let Ok(req_url) = url::Url::parse(target) {
    let host = req_url.host_str().unwrap_or_default();
    let port = req_url.port_or_known_default().unwrap_or(80);
    let mut remote = connect_proxied_stream(Some(upstream), host, port).await?;
    remote.write_all(&buf).await.map_err(|e| e.to_string())?;
    let _ = tokio::io::copy_bidirectional(client, &mut remote).await;
    Ok(())
  } else {
    let _ = client
      .write_all(b"HTTP/1.1 400 Bad Request\r\n\r\n")
      .await;
    Err("Unsupported proxy request".to_string())
  }
}

fn decode_percent_userinfo(raw: &str) -> String {
  let bytes = raw.as_bytes();
  let mut out = Vec::with_capacity(bytes.len());
  let mut i = 0;
  while i < bytes.len() {
    if bytes[i] == b'%' && i + 2 < bytes.len() {
      if let Ok(hex_str) = std::str::from_utf8(&bytes[i + 1..i + 3]) {
        if let Ok(val) = u8::from_str_radix(hex_str, 16) {
          out.push(val);
          i += 3;
          continue;
        }
      }
    }
    out.push(bytes[i]);
    i += 1;
  }
  String::from_utf8_lossy(&out).into_owned()
}

async fn http_connect_handshake<S: AsyncRead + AsyncWrite + Unpin>(
  stream: &mut S,
  proxy: &url::Url,
  target_host: &str,
  target_port: u16,
) -> Result<(), String> {
  let mut req = format!(
    "CONNECT {target_host}:{target_port} HTTP/1.1\r\nHost: {target_host}:{target_port}\r\n"
  );
  if !proxy.username().is_empty() || proxy.password().is_some() {
    let user = decode_percent_userinfo(proxy.username());
    let pass = proxy.password().map(decode_percent_userinfo).unwrap_or_default();
    let creds = format!("{user}:{pass}");
    let b64 = base64::engine::general_purpose::STANDARD.encode(creds);
    req.push_str(&format!("Proxy-Authorization: Basic {b64}\r\n"));
  }
  req.push_str("\r\n");

  stream
    .write_all(req.as_bytes())
    .await
    .map_err(|e| format!("Proxy CONNECT write failed: {e}"))?;

  let mut buf = Vec::with_capacity(1024);
  let mut chunk = [0u8; 512];
  loop {
    let n = tokio::time::timeout(CONNECT_TIMEOUT, stream.read(&mut chunk))
      .await
      .map_err(|_| "Proxy CONNECT response timeout".to_string())?
      .map_err(|e| format!("Proxy CONNECT read failed: {e}"))?;
    if n == 0 {
      return Err("Proxy closed connection during CONNECT".to_string());
    }
    buf.extend_from_slice(&chunk[..n]);
    if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
      let head = std::str::from_utf8(&buf[..pos]).unwrap_or_default();
      let status_line = head.lines().next().unwrap_or_default();
      let code = status_line
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse::<u16>().ok())
        .unwrap_or(0);
      if !(200..300).contains(&code) {
        return Err(format!("Proxy rejected CONNECT: {status_line}"));
      }
      return Ok(());
    }
    if buf.len() > 16_384 {
      return Err("Proxy response header too large".to_string());
    }
  }
}

async fn socks5_handshake(
  stream: &mut TcpStream,
  proxy: &url::Url,
  target_host: &str,
  target_port: u16,
) -> Result<(), String> {
  let has_auth = !proxy.username().is_empty() || proxy.password().is_some();
  let greeting: &[u8] = if has_auth {
    &[0x05, 0x02, 0x00, 0x02]
  } else {
    &[0x05, 0x01, 0x00]
  };
  stream
    .write_all(greeting)
    .await
    .map_err(|e| format!("SOCKS5 greeting write failed: {e}"))?;

  let mut resp = [0u8; 2];
  stream
    .read_exact(&mut resp)
    .await
    .map_err(|e| format!("SOCKS5 greeting read failed: {e}"))?;
  if resp[0] != 0x05 {
    return Err("Invalid SOCKS5 version".to_string());
  }

  if resp[1] == 0x02 {
    let user_decoded = decode_percent_userinfo(proxy.username());
    let pass_decoded = proxy.password().map(decode_percent_userinfo).unwrap_or_default();
    let user = user_decoded.as_bytes();
    let pass = pass_decoded.as_bytes();
    let mut auth = Vec::with_capacity(3 + user.len() + pass.len());
    auth.push(0x01);
    auth.push(user.len().min(255) as u8);
    auth.extend_from_slice(&user[..user.len().min(255)]);
    auth.push(pass.len().min(255) as u8);
    auth.extend_from_slice(&pass[..pass.len().min(255)]);
    stream
      .write_all(&auth)
      .await
      .map_err(|e| format!("SOCKS5 auth write failed: {e}"))?;
    let mut auth_resp = [0u8; 2];
    stream
      .read_exact(&mut auth_resp)
      .await
      .map_err(|e| format!("SOCKS5 auth read failed: {e}"))?;
    if auth_resp[1] != 0x00 {
      return Err("SOCKS5 authentication rejected".to_string());
    }
  } else if resp[1] != 0x00 {
    return Err(format!("SOCKS5 unsupported auth method: {}", resp[1]));
  }

  let host_bytes = target_host.as_bytes();
  let mut req = Vec::with_capacity(7 + host_bytes.len());
  req.extend_from_slice(&[0x05, 0x01, 0x00, 0x03, host_bytes.len().min(255) as u8]);
  req.extend_from_slice(&host_bytes[..host_bytes.len().min(255)]);
  req.extend_from_slice(&target_port.to_be_bytes());
  stream
    .write_all(&req)
    .await
    .map_err(|e| format!("SOCKS5 connect write failed: {e}"))?;

  let mut head = [0u8; 4];
  stream
    .read_exact(&mut head)
    .await
    .map_err(|e| format!("SOCKS5 connect read failed: {e}"))?;
  if head[1] != 0x00 {
    return Err(format!("SOCKS5 connect failed (code {})", head[1]));
  }
  match head[3] {
    0x01 => {
      let mut skip = [0u8; 6];
      stream.read_exact(&mut skip).await.map_err(|e| e.to_string())?;
    }
    0x03 => {
      let mut len = [0u8; 1];
      stream.read_exact(&mut len).await.map_err(|e| e.to_string())?;
      let mut skip = vec![0u8; len[0] as usize + 2];
      stream.read_exact(&mut skip).await.map_err(|e| e.to_string())?;
    }
    0x04 => {
      let mut skip = [0u8; 18];
      stream.read_exact(&mut skip).await.map_err(|e| e.to_string())?;
    }
    _ => {}
  }
  Ok(())
}
