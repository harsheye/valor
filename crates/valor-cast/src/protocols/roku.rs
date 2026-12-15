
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

pub fn check_airplay_access(ip: &str, port: u16) -> Result<(), String> {
    let addr = format!("{ip}:{port}").parse().map_err(|_| "Invalid AirPlay address")?;
    let timeout = Duration::from_secs(2);
    let mut socket = TcpStream::connect_timeout(&addr, timeout)
        .map_err(|e| format!("Cannot connect to AirPlay: {e}"))?;
    socket.set_read_timeout(Some(timeout)).map_err(|e| e.to_string())?;
    socket.set_write_timeout(Some(timeout)).map_err(|e| e.to_string())?;
    write!(socket, "GET /server-info HTTP/1.1\r\nHost: {ip}:{port}\r\nAccept: application/x-apple-binary-plist\r\nConnection: close\r\n\r\n")
        .map_err(|e| e.to_string())?;
    match receiver_status(socket) {
        // Some older video receivers implement /play but not /server-info.
        Err(e) if e.contains("HTTP 404") || e.contains("HTTP 405") => Ok(()),
        result => result,
    }
}

pub fn airplay_play(ip: &str, port: u16, media_url: &str, start_pos_frac: f64) -> Result<(), String> {
    let body = format!(
        "Content-Location: {media_url}\nStart-Position: {:.4}\n",
        start_pos_frac.clamp(0.0, 1.0)
    );
    simple_http_post_with_type(ip, port, "/play", "text/parameters", &body)
}

pub fn airplay_position(ip: &str, port: u16) -> Option<(f64,f64)> {
    let addr = format!("{ip}:{port}").parse().ok()?;
    let timeout = Duration::from_millis(900);
    let mut stream = TcpStream::connect_timeout(&addr,timeout).ok()?;
    stream.set_read_timeout(Some(timeout)).ok()?;
    stream.set_write_timeout(Some(timeout)).ok()?;
    write!(stream,"GET /scrub HTTP/1.1\r\nHost: {ip}:{port}\r\nConnection: close\r\n\r\n").ok()?;
    let mut buf = [0; 8192];
    let mut used = 0;
    let deadline = std::time::Instant::now()+timeout;
    while used < buf.len() && std::time::Instant::now()<deadline {
        let n = stream.read(&mut buf[used..]).ok()?;
        if n==0 {break;}
        used+=n;
        if buf[used-1]==b'\n' {
            if let Some(status)=parse_position(&buf[..used]) {return Some(status);}
        }
    }
    parse_position(&buf[..used])
}

fn parse_position(data: &[u8]) -> Option<(f64,f64)> {
    let (head,body)=std::str::from_utf8(data).ok()?.split_once("\r\n\r\n")?;
    if head.split_whitespace().nth(1)? != "200" {return None;}
    let number=|name:&str| body.lines().find_map(|line|{
        let (k,v)=line.split_once(':')?;
        k.eq_ignore_ascii_case(name).then(||v.trim().parse::<f64>().ok()).flatten()
    });
    let (p,d)=(number("position")?,number("duration")?);
    (p.is_finite() && p>=0. && d.is_finite() && d>0. && p<=d).then_some((p,d))
}

#[test]
fn airplay_denial_is_detected_before_media_is_sent() {
    use std::io::{BufReader,BufRead};
    let listener=std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port=listener.local_addr().unwrap().port();
    let task=std::thread::spawn(move || {
        let (mut stream,_)=listener.accept().unwrap();
        let mut lines=BufReader::new(&stream).lines();
        assert_eq!(lines.next().unwrap().unwrap(),"GET /server-info HTTP/1.1");
        for line in lines {if line.unwrap().is_empty(){break;}}
        stream.write_all(b"HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\n\r\n").unwrap();
    });
    assert!(check_airplay_access("127.0.0.1",port).unwrap_err().contains("403"));
    task.join().unwrap();
}

#[test]
fn airplay_requires_real_position() {
    assert_eq!(parse_position(b"HTTP/1.1 200 OK\r\n\r\nduration: 42\nposition: 3.5\n"),Some((3.5,42.)));
    assert!(parse_position(b"HTTP/1.1 200 OK\r\n\r\n").is_none());
    assert!(parse_position(b"HTTP/1.1 403 Forbidden\r\n\r\nduration: 42\nposition: 1").is_none());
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
    receiver_status(stream)
}

fn receiver_status(stream: impl Read) -> Result<(), String> {
    use std::io::{BufRead, BufReader};
    let mut line = String::new();
    BufReader::new(stream.take(1024)).read_line(&mut line)
        .map_err(|e| format!("No response from receiver: {e}"))?;
    let mut parts = line.split_whitespace();
    if !parts.next().is_some_and(|s| s.starts_with("HTTP/")) {
        return Err("Receiver did not return an HTTP status.".into());
    }
    match parts.next().and_then(|s| s.parse::<u16>().ok()) {
        Some(200..=299) => Ok(()),
        Some(code @ (401 | 403 | 470)) => Err(format!("Access denied (HTTP {code}). Check receiver permissions. Valor cannot complete PIN pairing.")),
        Some(code) => Err(format!("Receiver rejected playback (HTTP {code}). Try another receiver.")),
        None => Err("Invalid receiver status.".into()),
    }
}

#[test]
fn rejected_playback_is_not_reported_as_playing() {
    assert!(receiver_status(&b"HTTP/1.1 200 OK\r\n"[..]).is_ok());
    assert!(receiver_status(&b"HTTP/1.1 403 Forbidden\r\n"[..]).is_err());
    assert!(receiver_status(&b""[..]).is_err());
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
