use base64::Engine as _;
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);

pub async fn connect_proxied_tcp(
  proxy_url: Option<&url::Url>,
  target_host: &str,
  target_port: u16,
) -> Result<TcpStream, String> {
  let clean_host = target_host.trim_matches(['[', ']']);
  let Some(proxy) = proxy_url else {
    let addr = format!("{clean_host}:{target_port}");
    let stream = tokio::time::timeout(CONNECT_TIMEOUT, TcpStream::connect(&addr))
      .await
      .map_err(|_| format!("TCP connect timeout to {addr}"))?
      .map_err(|e| format!("TCP connect failed to {addr}: {e}"))?;
    let _ = stream.set_nodelay(true);
    return Ok(stream);
  };

  let proxy_host = proxy
    .host_str()
    .ok_or_else(|| "Proxy URL missing host".to_string())?;
  let proxy_port = proxy.port_or_known_default().unwrap_or(8080);
  let proxy_addr = format!("{proxy_host}:{proxy_port}");

  let mut stream = tokio::time::timeout(CONNECT_TIMEOUT, TcpStream::connect(&proxy_addr))
    .await
    .map_err(|_| format!("Proxy connect timeout ({proxy_addr})"))?
    .map_err(|e| format!("Proxy connect failed ({proxy_addr}): {e}"))?;
  let _ = stream.set_nodelay(true);

  match proxy.scheme() {
    "socks5" | "socks5h" => {
      socks5_handshake(&mut stream, proxy, clean_host, target_port).await?;
      Ok(stream)
    }
    _ => {
      http_connect_handshake(&mut stream, proxy, clean_host, target_port).await?;
      Ok(stream)
    }
  }
}

async fn http_connect_handshake(
  stream: &mut TcpStream,
  proxy: &url::Url,
  target_host: &str,
  target_port: u16,
) -> Result<(), String> {
  let mut req = format!(
    "CONNECT {target_host}:{target_port} HTTP/1.1\r\nHost: {target_host}:{target_port}\r\n"
  );
  if !proxy.username().is_empty() || proxy.password().is_some() {
    let creds = format!("{}:{}", proxy.username(), proxy.password().unwrap_or(""));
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
    let user = proxy.username().as_bytes();
    let pass = proxy.password().unwrap_or("").as_bytes();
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
