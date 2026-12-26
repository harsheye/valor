
use rustls::{
    client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier},
    ClientConfig, ClientConnection, RootCertStore, StreamOwned,
};
use rustls_pki_types::{CertificateDer, ServerName, UnixTime};
use std::{
    io::{Read, Write},
    net::{SocketAddr, TcpStream},
    sync::Arc,
    time::{Duration, Instant},
};

const DEFAULT_MEDIA_RECEIVER_APP_ID: &str = "CC1AD845";

#[derive(Debug)]
struct AcceptAnyLocalCert;

impl ServerCertVerifier for AcceptAnyLocalCert {
    fn verify_server_cert(
        &self,
        _end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp_response: &[u8],
        _now: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        Ok(ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        _message: &[u8],
        _cert: &CertificateDer<'_>,
        _dss: &rustls::DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        Ok(HandshakeSignatureValid::assertion())
    }

    fn verify_tls13_signature(
        &self,
        _message: &[u8],
        _cert: &CertificateDer<'_>,
        _dss: &rustls::DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        Ok(HandshakeSignatureValid::assertion())
    }

    fn supported_verify_schemes(&self) -> Vec<rustls::SignatureScheme> {
        vec![
            rustls::SignatureScheme::RSA_PKCS1_SHA256,
            rustls::SignatureScheme::ECDSA_NISTP256_SHA256,
            rustls::SignatureScheme::RSA_PSS_SHA256,
            rustls::SignatureScheme::ED25519,
        ]
    }
}

pub struct ChromecastClient {
    stream: StreamOwned<ClientConnection, TcpStream>,
    pub transport_id: String,
    pub media_session_id: Option<i64>,
    next_req_id: i64,
}

impl ChromecastClient {
    pub fn connect(ip: &str, port: u16) -> Result<Self, String> {
        let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
        let _root = RootCertStore::empty();
        let cfg = ClientConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .map_err(|e| format!("Cast TLS config error: {e}"))?
            .dangerous()
            .with_custom_certificate_verifier(Arc::new(AcceptAnyLocalCert))
            .with_no_client_auth();

        let addr: SocketAddr = format!("{ip}:{port}")
            .parse()
            .map_err(|e| format!("Invalid Chromecast address: {e}"))?;
        let tcp = TcpStream::connect_timeout(&addr, Duration::from_secs(4))
            .map_err(|e| format!("Chromecast connect failed: {e}"))?;
        let _ = tcp.set_read_timeout(Some(Duration::from_millis(900)));
        let _ = tcp.set_write_timeout(Some(Duration::from_secs(3)));

        let server_name = ServerName::try_from(ip.to_string())
            .or_else(|_| ServerName::try_from("chromecast.local".to_string()))
            .map_err(|e| format!("Invalid server name: {e}"))?;
        let conn = ClientConnection::new(Arc::new(cfg), server_name)
            .map_err(|e| format!("Cast TLS handshake init failed: {e}"))?;
        let stream = StreamOwned::new(conn, tcp);

        let mut client = Self {
            stream,
            transport_id: String::new(),
            media_session_id: None,
            next_req_id: 1,
        };
        client.send_json("receiver-0", "urn:x-cast:com.google.cast.tp.connection", r#"{"type":"CONNECT"}"#)?;
        client.launch_default_receiver()?;
        Ok(client)
    }

    fn next_id(&mut self) -> i64 {
        let id = self.next_req_id;
        self.next_req_id += 1;
        id
    }

    fn launch_default_receiver(&mut self) -> Result<(), String> {
        let req_id = self.next_id();
        let payload = format!(
            r#"{{"type":"LAUNCH","appId":"{DEFAULT_MEDIA_RECEIVER_APP_ID}","requestId":{req_id}}}"#
        );
        self.send_json("receiver-0", "urn:x-cast:com.google.cast.tp.receiver", &payload)?;

        let deadline = Instant::now() + Duration::from_secs(6);
        while Instant::now() < deadline {
            if let Ok((ns, json_txt)) = self.read_message() {
                if ns.contains("heartbeat") && json_txt.contains("PING") {
                    let _ = self.send_json(
                        "receiver-0",
                        "urn:x-cast:com.google.cast.tp.heartbeat",
                        r#"{"type":"PONG"}"#,
                    );
                } else if let Ok(val) = serde_json::from_str::<serde_json::Value>(&json_txt) {
                    if let Some(tid) = val
                        .pointer("/status/applications/0/transportId")
                        .and_then(|v| v.as_str())
                    {
                        self.transport_id = tid.to_string();
                        self.send_json(
                            tid,
                            "urn:x-cast:com.google.cast.tp.connection",
                            r#"{"type":"CONNECT"}"#,
                        )?;
                        return Ok(());
                    }
                }
            }
        }
        Err("Chromecast receiver timed out launching media app".into())
    }

    pub fn load_media(
        &mut self,
        media_url: &str,
        content_type: &str,
        title: &str,
        current_time: f64,
        subtitle_url: Option<&str>,
    ) -> Result<(), String> {
        let tid = self.transport_id.clone();
        if tid.is_empty() {
            return Err("No active Chromecast transport".into());
        }
        let req_id = self.next_id();
        let mut tracks = Vec::new();
        let mut active_tracks = Vec::new();
        if let Some(sub) = subtitle_url {
            tracks.push(serde_json::json!({
                "trackId": 1,
                "type": "TEXT",
                "trackContentId": sub,
                "trackContentType": "text/vtt",
                "name": "Subtitles",
                "subtype": "SUBTITLES"
            }));
            active_tracks.push(1);
        }
        let payload = serde_json::json!({
            "type": "LOAD",
            "requestId": req_id,
            "autoplay": true,
            "currentTime": current_time.max(0.0),
            "activeTrackIds": active_tracks,
            "media": {
                "contentId": media_url,
                "contentType": content_type,
                "streamType": "BUFFERED",
                "metadata": {
                    "metadataType": 0,
                    "title": title
                },
                "tracks": tracks
            }
        });
        self.send_json(&tid, "urn:x-cast:com.google.cast.media", &payload.to_string())?;
        let _ = self.poll_status();
        Ok(())
    }

    pub fn play(&mut self) -> Result<(), String> {
        self.send_media_cmd("PLAY", serde_json::json!({}))
    }

    pub fn pause(&mut self) -> Result<(), String> {
        self.send_media_cmd("PAUSE", serde_json::json!({}))
    }

    pub fn stop(&mut self) -> Result<(), String> {
        let tid = self.transport_id.clone();
        if !tid.is_empty() {
            let _ = self.send_media_cmd("STOP", serde_json::json!({}));
        }
        Ok(())
    }

    pub fn seek(&mut self, seconds: f64) -> Result<(), String> {
        self.send_media_cmd("SEEK", serde_json::json!({ "currentTime": seconds.max(0.0) }))
    }

    pub fn set_volume(&mut self, level_0_1: f64, muted: bool) -> Result<(), String> {
        let req_id = self.next_id();
        let payload = serde_json::json!({
            "type": "SET_VOLUME",
            "requestId": req_id,
            "volume": { "level": level_0_1.clamp(0.0, 1.0), "muted": muted }
        });
        self.send_json("receiver-0", "urn:x-cast:com.google.cast.receiver", &payload.to_string())
    }

    pub fn poll_status(&mut self) -> Option<(f64, f64, String)> {
        let tid = self.transport_id.clone();
        if tid.is_empty() {
            return None;
        }
        let req_id = self.next_id();
        let _ = self.send_json(
            &tid,
            "urn:x-cast:com.google.cast.media",
            &format!(r#"{{"type":"GET_STATUS","requestId":{req_id}}}"#),
        );
        for _ in 0..4 {
            let Ok((ns, json_txt)) = self.read_message() else {
                break;
            };
            if ns.contains("heartbeat") && json_txt.contains("PING") {
                let _ = self.send_json(
                    "receiver-0",
                    "urn:x-cast:com.google.cast.tp.heartbeat",
                    r#"{"type":"PONG"}"#,
                );
                continue;
            }
            if let Ok(val) = serde_json::from_str::<serde_json::Value>(&json_txt) {
                if val.get("type").and_then(|v| v.as_str()) == Some("MEDIA_STATUS") {
                    if let Some(st) = val.pointer("/status/0") {
                        if let Some(msid) = st.get("mediaSessionId").and_then(|v| v.as_i64()) {
                            self.media_session_id = Some(msid);
                        }
                        let pos = st.get("currentTime").and_then(|v| v.as_f64()).unwrap_or(0.0);
                        let dur = st
                            .pointer("/media/duration")
                            .and_then(|v| v.as_f64())
                            .unwrap_or(0.0);
                        let pstate = st
                            .get("playerState")
                            .and_then(|v| v.as_str())
                            .unwrap_or("IDLE")
                            .to_string();
                        return Some((pos, dur, pstate));
                    }
                }
            }
        }
        None
    }

    fn send_media_cmd(&mut self, cmd_type: &str, mut extra: serde_json::Value) -> Result<(), String> {
        let tid = self.transport_id.clone();
        let Some(msid) = self.media_session_id else {
            return Ok(());
        };
        let req_id = self.next_id();
        if let Some(obj) = extra.as_object_mut() {
            obj.insert("type".into(), serde_json::json!(cmd_type));
            obj.insert("requestId".into(), serde_json::json!(req_id));
            obj.insert("mediaSessionId".into(), serde_json::json!(msid));
        }
        self.send_json(&tid, "urn:x-cast:com.google.cast.media", &extra.to_string())
    }

    fn send_json(&mut self, dest: &str, namespace: &str, payload: &str) -> Result<(), String> {
        let msg = encode_cast_message("sender-0", dest, namespace, payload);
        let len = (msg.len() as u32).to_be_bytes();
        self.stream
            .write_all(&len)
            .and_then(|_| self.stream.write_all(&msg))
            .and_then(|_| self.stream.flush())
            .map_err(|e| format!("Cast write failed: {e}"))
    }

    fn read_message(&mut self) -> Result<(String, String), String> {
        let mut len_buf = [0u8; 4];
        self.stream
            .read_exact(&mut len_buf)
            .map_err(|e| format!("Cast read failed: {e}"))?;
        let len = u32::from_be_bytes(len_buf) as usize;
        if len > 262_144 {
            return Err("Oversized CastMessage".into());
        }
        let mut body = vec![0u8; len];
        self.stream
            .read_exact(&mut body)
            .map_err(|e| format!("Cast body read failed: {e}"))?;
        decode_cast_message(&body).ok_or_else(|| "Invalid CastMessage protobuf".into())
    }
}

pub(crate) fn encode_cast_message(src: &str, dst: &str, ns: &str, payload_utf8: &str) -> Vec<u8> {
    let mut out = Vec::new();
    out.push(0x08);
    out.push(0x00);
    push_proto_str(&mut out, 2, src);
    push_proto_str(&mut out, 3, dst);
    push_proto_str(&mut out, 4, ns);
    out.push(0x28);
    out.push(0x00);
    push_proto_str(&mut out, 6, payload_utf8);
    out
}

fn push_proto_str(out: &mut Vec<u8>, field_num: u8, s: &str) {
    out.push((field_num << 3) | 2);
    push_varint(out, s.len() as u64);
    out.extend_from_slice(s.as_bytes());
}

fn push_varint(out: &mut Vec<u8>, mut v: u64) {
    loop {
        let b = (v & 0x7F) as u8;
        v >>= 7;
        if v == 0 {
            out.push(b);
            break;
        } else {
            out.push(b | 0x80);
        }
    }
}

pub(crate) fn decode_cast_message(mut buf: &[u8]) -> Option<(String, String)> {
    let mut ns = String::new();
    let mut payload = String::new();
    while !buf.is_empty() {
        let tag = read_varint(&mut buf)?;
        let field = tag >> 3;
        let wire = tag & 0x07;
        match wire {
            0 => {
                let _ = read_varint(&mut buf)?;
            }
            2 => {
                let len = read_varint(&mut buf)? as usize;
                if buf.len() < len {
                    return None;
                }
                let slice = &buf[..len];
                buf = &buf[len..];
                if field == 4 {
                    ns = String::from_utf8_lossy(slice).to_string();
                } else if field == 6 {
                    payload = String::from_utf8_lossy(slice).to_string();
                }
            }
            _ => return None,
        }
    }
    Some((ns, payload))
}

fn read_varint(buf: &mut &[u8]) -> Option<u64> {
    let mut res = 0u64;
    let mut shift = 0u32;
    while !buf.is_empty() && shift < 64 {
        let b = buf[0];
        *buf = &buf[1..];
        res |= ((b & 0x7F) as u64) << shift;
        if (b & 0x80) == 0 {
            return Some(res);
        }
        shift += 7;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrips_castv2_protobuf_frame() {
        let raw = encode_cast_message("sender-0", "receiver-0", "urn:x-cast:com.google.cast.media", r#"{"type":"PING"}"#);
        let (ns, payload) = decode_cast_message(&raw).unwrap();
        assert_eq!(ns, "urn:x-cast:com.google.cast.media");
        assert_eq!(payload, r#"{"type":"PING"}"#);
    }
}
