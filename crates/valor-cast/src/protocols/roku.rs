
use std::{
    io::{Read, Write},
    net::{SocketAddr, TcpStream},
    time::Duration,
};

pub fn roku_play_media(
    ip: &str,
    port: u16,
    media_url: &str,
    title: &str,
    format: &str,
    subtitle_url: Option<&str>,
) -> Result<(), String> {
    let sub_param = subtitle_url
        .map(|s| format!("&srt={}", url_encode(s)))
        .unwrap_or_default();
    let path = format!(
        "/input/15985?t=v&u={}&k=(null)&videoName={}&videoFormat={}{}",
        url_encode(media_url),
        url_encode(title),
        url_encode(format),
        sub_param
    );
    simple_http_post(ip, port, &path, "")
}

pub fn roku_keypress(ip: &str, port: u16, key: &str) -> Result<(), String> {
    simple_http_post(ip, port, &format!("/keypress/{key}"), "")
}

pub fn airplay_play(ip: &str, port: u16, media_url: &str, start_pos_frac: f64) -> Result<(), String> {
    let body = format!(
        "Content-Location: {media_url}\nStart-Position: {:.4}\n",
        start_pos_frac.clamp(0.0, 1.0)
    );
    simple_http_post_with_type(ip, port, "/play", "text/parameters", &body)
}

pub fn airplay_rate(ip: &str, port: u16, rate: f64) -> Result<(), String> {
    simple_http_post(ip, port, &format!("/rate?value={rate:.2}"), "")
}

pub fn airplay_scrub(ip: &str, port: u16, secs: f64) -> Result<(), String> {
    simple_http_post(ip, port, &format!("/scrub?position={secs:.3}"), "")
}

pub fn airplay_stop(ip: &str, port: u16) -> Result<(), String> {
    simple_http_post(ip, port, "/stop", "")
}

fn simple_http_post(ip: &str, port: u16, path: &str, body: &str) -> Result<(), String> {
    simple_http_post_with_type(ip, port, path, "text/plain", body)
}

fn simple_http_post_with_type(
    ip: &str,
    port: u16,
    path: &str,
    content_type: &str,
    body: &str,
) -> Result<(), String> {
    let addr: SocketAddr = format!("{ip}:{port}")
        .parse()
        .map_err(|e| format!("Invalid address: {e}"))?;
    let mut stream = TcpStream::connect_timeout(&addr, Duration::from_secs(3))
        .map_err(|e| format!("Device connect failed: {e}"))?;
    let _ = stream.set_read_timeout(Some(Duration::from_secs(3)));
    let req = format!(
        "POST {path} HTTP/1.1\r\nHost: {ip}:{port}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    stream
        .write_all(req.as_bytes())
        .map_err(|e| format!("Write failed: {e}"))?;
    let mut buf = [0u8; 512];
    let _ = stream.read(&mut buf);
    Ok(())
}

pub(crate) fn url_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}
