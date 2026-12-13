
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    io::{Read, Write},
    net::{IpAddr, Ipv4Addr, SocketAddr, TcpStream, UdpSocket},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum CastProtocol {
    Dlna,
    Chromecast,
    Roku,
    AirPlay,
    WebReceiver,
}

impl CastProtocol {
    pub fn label(self) -> &'static str {
        match self {
            Self::Dlna => "DLNA",
            Self::Chromecast => "Chromecast",
            Self::Roku => "Roku",
            Self::AirPlay => "AirPlay",
            Self::WebReceiver => "Web / TV Browser",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CastDevice {
    pub id: String,
    pub name: String,
    pub ip: String,
    pub port: u16,
    pub protocol: CastProtocol,
    pub manufacturer: String,
    pub model: String,
    pub descriptor_url: Option<String>,
    pub av_transport_url: Option<String>,
    pub rendering_control_url: Option<String>,
    pub capabilities: String,
    pub manual: bool,
    pub last_seen_epoch: u64,
}

fn now_epoch() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

pub fn local_ipv4_for_lan() -> Option<Ipv4Addr> {
    valor_core::net::detect_primary_lan_ip()
}

pub fn manual_device(ip: &str, name: Option<&str>, protocol: CastProtocol) -> CastDevice {
    let clean_ip = ip.trim().to_string();
    let default_port = match protocol {
        CastProtocol::Chromecast => 8009,
        CastProtocol::Roku => 8060,
        CastProtocol::AirPlay => 7000,
        CastProtocol::Dlna => 1400,
        CastProtocol::WebReceiver => 0,
    };
    let label = name
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned)
        .unwrap_or_else(|| format!("{} ({})", protocol.label(), clean_ip));
    CastDevice {
        id: format!("manual-{}-{clean_ip}", protocol.label().to_lowercase()),
        name: label,
        ip: clean_ip,
        port: default_port,
        protocol,
        manufacturer: "Manual".into(),
        model: protocol.label().into(),
        descriptor_url: None,
        av_transport_url: None,
        rendering_control_url: None,
        capabilities: "manual".into(),
        manual: true,
        last_seen_epoch: now_epoch(),
    }
}

pub fn discover_lan_devices(timeout: Duration) -> Vec<CastDevice> {
    let mut found: HashMap<String, CastDevice> = HashMap::new();
    let bind_ip = local_ipv4_for_lan().unwrap_or(Ipv4Addr::UNSPECIFIED);

    let ssdp_handle = std::thread::spawn(move || discover_ssdp(bind_ip, timeout));
    let mdns_handle = std::thread::spawn(move || discover_mdns(bind_ip, timeout));

    if let Ok(list) = ssdp_handle.join() {
        for dev in list {
            found.insert(dev.id.clone(), dev);
        }
    }
    if let Ok(list) = mdns_handle.join() {
        for dev in list {
            found.insert(dev.id.clone(), dev);
        }
    }

    let mut devices: Vec<CastDevice> = found.into_values().collect();
    devices.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    devices
}

fn discover_ssdp(bind_ip: Ipv4Addr, timeout: Duration) -> Vec<CastDevice> {
    let Ok(sock) = UdpSocket::bind(SocketAddr::from((bind_ip, 0))) else {
        return Vec::new();
    };
    let _ = sock.set_read_timeout(Some(Duration::from_millis(250)));
    let multicast = SocketAddr::from((Ipv4Addr::new(239, 255, 255, 250), 1900));

    let targets = [
        "urn:schemas-upnp-org:device:MediaRenderer:1",
        "urn:schemas-upnp-org:service:AVTransport:1",
        "roku:ecp",
        "urn:dial-multiscreen-org:service:dial:1",
    ];
    for st in targets {
        let req = format!(
            "M-SEARCH * HTTP/1.1\r\nHOST: 239.255.255.250:1900\r\nMAN: \"ssdp:discover\"\r\nMX: 2\r\nST: {st}\r\nUSER-AGENT: Valor/1.0 UPnP/1.1\r\n\r\n"
        );
        let _ = sock.send_to(req.as_bytes(), multicast);
    }

    let deadline = Instant::now() + timeout;
    let mut seen_locations: HashMap<String, (String, String, String)> = HashMap::new();
    let mut buf = [0u8; 4096];
    while Instant::now() < deadline {
        match sock.recv_from(&mut buf) {
            Ok((n, _peer)) => {
                let txt = String::from_utf8_lossy(&buf[..n]);
                if let Some((loc, st, server, usn)) = parse_ssdp_headers(&txt) {
                    let key = if usn.is_empty() { loc.clone() } else { usn };
                    seen_locations.entry(loc).or_insert((st, server, key));
                }
            }
            Err(_) => {}
        }
    }

    // Resolve descriptors concurrently, keeping the number of outstanding
    // requests bounded even on networks with many UPnP responders.
    let pending = std::sync::Mutex::new(seen_locations.into_iter());
    let result = std::sync::Mutex::new(Vec::new());
    std::thread::scope(|scope| {
        for _ in 0..4 {
            scope.spawn(|| loop {
                let next = pending.lock().unwrap().next();
                let Some((loc, (st, server, usn))) = next else { break };
                let roku = st.eq_ignore_ascii_case("roku:ecp") || loc.contains(":8060");
                let device = roku.then(|| probe_roku_descriptor(&loc, &usn))
                    .flatten().or_else(|| probe_upnp_descriptor(&loc, &st, &server, &usn));
                if let Some(device) = device { result.lock().unwrap().push(device); }
            });
        }
    });
    result.into_inner().unwrap()
}

pub(crate) fn parse_ssdp_headers(raw: &str) -> Option<(String, String, String, String)> {
    let mut loc = None;
    let mut st = String::new();
    let mut server = String::new();
    let mut usn = String::new();
    for line in raw.lines() {
        let Some((k, v)) = line.split_once(':') else {
            continue;
        };
        let key = k.trim().to_ascii_lowercase();
        let val = v.trim();
        match key.as_str() {
            "location" => loc = Some(val.to_string()),
            "st" | "nt" => st = val.to_string(),
            "server" => server = val.to_string(),
            "usn" => usn = val.to_string(),
            _ => {}
        }
    }
    loc.map(|l| (l, st, server, usn))
}

fn probe_roku_descriptor(loc: &str, usn: &str) -> Option<CastDevice> {
    let (ip, port, _) = parse_http_url(loc)?;
    let info_xml = http_get_text(ip.as_str(), port, "/query/device-info", Duration::from_secs(2))?;
    let name = extract_xml_tag(&info_xml, "friendly-device-name")
        .or_else(|| extract_xml_tag(&info_xml, "user-device-name"))
        .or_else(|| extract_xml_tag(&info_xml, "model-name"))
        .unwrap_or_else(|| format!("Roku ({ip})"));
    let model = extract_xml_tag(&info_xml, "model-name").unwrap_or_else(|| "Roku".into());
    Some(CastDevice {
        id: format!("roku-{}", if usn.is_empty() { ip.as_str() } else { usn }),
        name,
        ip,
        port,
        protocol: CastProtocol::Roku,
        manufacturer: "Roku".into(),
        model,
        descriptor_url: Some(loc.to_string()),
        av_transport_url: None,
        rendering_control_url: None,
        capabilities: "hls,mp4,mkv".into(),
        manual: false,
        last_seen_epoch: now_epoch(),
    })
}

fn probe_upnp_descriptor(loc: &str, st: &str, server: &str, usn: &str) -> Option<CastDevice> {
    let (ip, port, path) = parse_http_url(loc)?;
    let xml = http_get_text(&ip, port, &path, Duration::from_secs(2))?;
    let is_renderer = st.contains("MediaRenderer")
        || st.contains("AVTransport")
        || xml.contains("AVTransport")
        || xml.contains("MediaRenderer");
    if !is_renderer {
        return None;
    }
    let name = extract_xml_tag(&xml, "friendlyName").unwrap_or_else(|| format!("DLNA ({ip})"));
    let manufacturer = extract_xml_tag(&xml, "manufacturer").unwrap_or_default();
    let model = extract_xml_tag(&xml, "modelName").unwrap_or_else(|| server.to_string());
    let av_ctrl = extract_service_control_url(&xml, "AVTransport", &ip, port, &path);
    let rc_ctrl = extract_service_control_url(&xml, "RenderingControl", &ip, port, &path);
    let id_seed = extract_xml_tag(&xml, "UDN").unwrap_or_else(|| usn.to_string());
    Some(CastDevice {
        id: format!("dlna-{}", if id_seed.is_empty() { ip.as_str() } else { id_seed.as_str() }),
        name,
        ip,
        port,
        protocol: CastProtocol::Dlna,
        manufacturer,
        model,
        descriptor_url: Some(loc.to_string()),
        av_transport_url: av_ctrl,
        rendering_control_url: rc_ctrl,
        capabilities: "dlna,avtransport".into(),
        manual: false,
        last_seen_epoch: now_epoch(),
    })
}

pub(crate) fn extract_xml_tag(xml: &str, tag: &str) -> Option<String> {
    let open = format!("<{tag}>");
    let open_space = format!("<{tag} ");
    let close = format!("</{tag}>");
    let start_pos = xml
        .find(&open)
        .map(|i| i + open.len())
        .or_else(|| {
            let p = xml.find(&open_space)?;
            let gt = xml[p..].find('>')?;
            Some(p + gt + 1)
        })?;
    let end_rel = xml[start_pos..].find(&close)?;
    let val = xml[start_pos..start_pos + end_rel].trim();
    if val.is_empty() {
        None
    } else {
        Some(decode_xml_entities(val))
    }
}

fn decode_xml_entities(s: &str) -> String {
    s.replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
}

fn extract_service_control_url(
    xml: &str,
    service_needle: &str,
    ip: &str,
    port: u16,
    base_path: &str,
) -> Option<String> {
    let mut rest = xml;
    while let Some(s_idx) = rest.find("<service>") {
        let block = &rest[s_idx..];
        let end_idx = block.find("</service>").unwrap_or(block.len());
        let svc = &block[..end_idx];
        if svc.contains(service_needle) {
            if let Some(ctrl) = extract_xml_tag(svc, "controlURL") {
                return Some(resolve_relative_url(ip, port, base_path, &ctrl));
            }
        }
        rest = &block[end_idx..];
    }
    None
}

fn resolve_relative_url(ip: &str, port: u16, base_path: &str, ctrl: &str) -> String {
    if ctrl.starts_with("http://") || ctrl.starts_with("https://") {
        return ctrl.to_string();
    }
    if ctrl.starts_with('/') {
        return format!("http://{ip}:{port}{ctrl}");
    }
    let dir = base_path.rsplit_once('/').map(|(d, _)| d).unwrap_or("");
    format!("http://{ip}:{port}{dir}/{ctrl}")
}

pub(crate) fn parse_http_url(url: &str) -> Option<(String, u16, String)> {
    let trimmed = url.trim();
    let without_scheme = trimmed
        .strip_prefix("http://")
        .or_else(|| trimmed.strip_prefix("https://"))?;
    let (host_port, path) = match without_scheme.find('/') {
        Some(idx) => (&without_scheme[..idx], &without_scheme[idx..]),
        None => (without_scheme, "/"),
    };
    let (host, port) = if let Some((h, p)) = host_port.rsplit_once(':') {
        (h.to_string(), p.parse::<u16>().unwrap_or(80))
    } else {
        (host_port.to_string(), 80)
    };
    Some((host, port, path.to_string()))
}

pub(crate) fn http_get_text(host: &str, port: u16, path: &str, timeout: Duration) -> Option<String> {
    let addr: SocketAddr = format!("{host}:{port}").parse().ok()?;
    let mut stream = TcpStream::connect_timeout(&addr, timeout).ok()?;
    let _ = stream.set_read_timeout(Some(timeout));
    let _ = stream.set_write_timeout(Some(timeout));
    let req = format!(
        "GET {path} HTTP/1.1\r\nHost: {host}:{port}\r\nConnection: close\r\nUser-Agent: Valor/1.0\r\n\r\n"
    );
    stream.write_all(req.as_bytes()).ok()?;
    let mut resp = Vec::new();
    let mut chunk = [0u8; 4096];
    while let Ok(n) = stream.read(&mut chunk) {
        if n == 0 {
            break;
        }
        resp.extend_from_slice(&chunk[..n]);
        if resp.len() > 262_144 {
            break;
        }
    }
    let text = String::from_utf8_lossy(&resp);
    let (_, body) = text.split_once("\r\n\r\n")?;
    Some(body.to_string())
}


fn discover_mdns(bind_ip: Ipv4Addr, timeout: Duration) -> Vec<CastDevice> {
    let Ok(sock) = UdpSocket::bind(SocketAddr::from((bind_ip, 0))) else {
        return Vec::new();
    };
    let _ = sock.set_read_timeout(Some(Duration::from_millis(200)));
    let multicast = SocketAddr::from((Ipv4Addr::new(224, 0, 0, 251), 5353));

    for service in [
        "_googlecast._tcp.local",
        "_airplay._tcp.local",
        "_ecp-roku._tcp.local",
        "_amzn-wplay._tcp.local",
    ] {
        let pkt = encode_mdns_ptr_query(service);
        let _ = sock.send_to(&pkt, multicast);
    }

    let deadline = Instant::now() + timeout;
    let mut services: HashMap<String, MdnsServiceRecord> = HashMap::new();
    let mut host_ips: HashMap<String, Ipv4Addr> = HashMap::new();
    let mut buf = [0u8; 4096];
    while Instant::now() < deadline {
        match sock.recv_from(&mut buf) {
            Ok((n, peer)) => {
                parse_mdns_packet(&buf[..n], peer.ip(), &mut services, &mut host_ips);
            }
            Err(_) => {}
        }
    }

    let mut out = Vec::new();
    for (svc_name, rec) in services {
        let ip = rec
            .target_host
            .as_deref()
            .and_then(|h| host_ips.get(h).copied())
            .or(rec.fallback_ip);
        let Some(ip) = ip else {
            continue;
        };
        let lower = svc_name.to_ascii_lowercase();
        let (proto, prefix, default_port) = if lower.contains("_googlecast._tcp") {
            (CastProtocol::Chromecast, "chromecast-", 8009)
        } else if lower.contains("_ecp-roku._tcp") {
            (CastProtocol::Roku, "roku-", 8060)
        } else if lower.contains("_airplay._tcp") {
            let model_low = rec.txt.get("model").map(|s| s.to_ascii_lowercase()).unwrap_or_default();
            if !model_low.contains("appletv") && !model_low.contains("webos") {
                if !rec.txt.get("features").is_some_and(|f| !f.is_empty()) {
                    continue;
                }
            }
            (CastProtocol::AirPlay, "airplay-", 7000)
        } else {
            continue;
        };
        let fn_name = rec
            .txt
            .get("fn")
            .cloned()
            .or_else(|| svc_name.split('.').next().map(|s| s.to_string()))
            .unwrap_or_else(|| format!("{} ({ip})", proto.label()));
        let model = rec
            .txt
            .get("md")
            .or_else(|| rec.txt.get("model"))
            .cloned()
            .unwrap_or_else(|| proto.label().into());
        let id_suffix = rec
            .txt
            .get("id")
            .or_else(|| rec.txt.get("deviceid"))
            .cloned()
            .unwrap_or_else(|| ip.to_string());
        out.push(CastDevice {
            id: format!("{prefix}{id_suffix}"),
            name: fn_name,
            ip: ip.to_string(),
            port: if rec.port > 0 { rec.port } else { default_port },
            protocol: proto,
            manufacturer: proto.label().into(),
            model,
            descriptor_url: None,
            av_transport_url: None,
            rendering_control_url: None,
            capabilities: rec.txt.get("ca").cloned().unwrap_or_default(),
            manual: false,
            last_seen_epoch: now_epoch(),
        });
    }
    out
}

#[derive(Default)]
struct MdnsServiceRecord {
    target_host: Option<String>,
    fallback_ip: Option<Ipv4Addr>,
    port: u16,
    txt: HashMap<String, String>,
}

pub(crate) fn encode_mdns_ptr_query(name: &str) -> Vec<u8> {
    let mut pkt = vec![
        0x00, 0x00,
        0x00, 0x00,
        0x00, 0x01,
        0x00, 0x00,
        0x00, 0x00,
        0x00, 0x00,
    ];
    for label in name.trim_end_matches('.').split('.') {
        let bytes = label.as_bytes();
        pkt.push(bytes.len().min(63) as u8);
        pkt.extend_from_slice(&bytes[..bytes.len().min(63)]);
    }
    pkt.push(0x00);
    pkt.extend_from_slice(&[0x00, 0x0C]);
    pkt.extend_from_slice(&[0x00, 0x01]);
    pkt
}

fn read_dns_name(pkt: &[u8], mut off: usize) -> Option<(String, usize)> {
    let mut labels = Vec::new();
    let mut jumped = false;
    let mut end_off = off;
    let mut hops = 0;
    while off < pkt.len() && hops < 32 {
        hops += 1;
        let len = pkt[off];
        if len == 0 {
            if !jumped {
                end_off = off + 1;
            }
            return Some((labels.join("."), end_off));
        }
        if (len & 0xC0) == 0xC0 {
            if off + 1 >= pkt.len() {
                return None;
            }
            let ptr = (((len as usize) & 0x3F) << 8) | (pkt[off + 1] as usize);
            if !jumped {
                end_off = off + 2;
            }
            off = ptr;
            jumped = true;
            continue;
        }
        let l = len as usize;
        off += 1;
        if off + l > pkt.len() {
            return None;
        }
        labels.push(String::from_utf8_lossy(&pkt[off..off + l]).to_string());
        off += l;
    }
    None
}

fn parse_mdns_packet(
    pkt: &[u8],
    peer_ip: IpAddr,
    services: &mut HashMap<String, MdnsServiceRecord>,
    host_ips: &mut HashMap<String, Ipv4Addr>,
) {
    if pkt.len() < 12 {
        return;
    }
    let qdcount = u16::from_be_bytes([pkt[4], pkt[5]]) as usize;
    let ancount = u16::from_be_bytes([pkt[6], pkt[7]]) as usize;
    let nscount = u16::from_be_bytes([pkt[8], pkt[9]]) as usize;
    let arcount = u16::from_be_bytes([pkt[10], pkt[11]]) as usize;
    let mut off = 12;

    for _ in 0..qdcount {
        let Some((_, next)) = read_dns_name(pkt, off) else {
            return;
        };
        if next + 4 > pkt.len() {
            return;
        }
        off = next + 4;
    }

    let fallback_v4 = match peer_ip {
        IpAddr::V4(v4) => Some(v4),
        IpAddr::V6(_) => None,
    };

    for _ in 0..(ancount + nscount + arcount) {
        let Some((name, next)) = read_dns_name(pkt, off) else {
            break;
        };
        if next + 10 > pkt.len() {
            break;
        }
        let rtype = u16::from_be_bytes([pkt[next], pkt[next + 1]]);
        let rdlength = u16::from_be_bytes([pkt[next + 8], pkt[next + 9]]) as usize;
        let rdata_off = next + 10;
        if rdata_off + rdlength > pkt.len() {
            break;
        }
        let rdata = &pkt[rdata_off..rdata_off + rdlength];
        match rtype {
            1 if rdlength == 4 => {
                let ip = Ipv4Addr::new(rdata[0], rdata[1], rdata[2], rdata[3]);
                host_ips.insert(name.to_ascii_lowercase(), ip);
            }
            12 => {
                if let Some((ptr_target, _)) = read_dns_name(pkt, rdata_off) {
                    let rec = services.entry(ptr_target).or_default();
                    if rec.fallback_ip.is_none() {
                        rec.fallback_ip = fallback_v4;
                    }
                }
            }
            16 => {
                let rec = services.entry(name).or_default();
                if rec.fallback_ip.is_none() {
                    rec.fallback_ip = fallback_v4;
                }
                let mut i = 0;
                while i < rdata.len() {
                    let slen = rdata[i] as usize;
                    i += 1;
                    if i + slen > rdata.len() {
                        break;
                    }
                    let kv = String::from_utf8_lossy(&rdata[i..i + slen]);
                    if let Some((k, v)) = kv.split_once('=') {
                        rec.txt.insert(k.to_string(), v.to_string());
                    }
                    i += slen;
                }
            }
            33 if rdlength >= 6 => {
                let port = u16::from_be_bytes([rdata[4], rdata[5]]);
                if let Some((target, _)) = read_dns_name(pkt, rdata_off + 6) {
                    let rec = services.entry(name).or_default();
                    rec.port = port;
                    rec.target_host = Some(target.to_ascii_lowercase());
                    if rec.fallback_ip.is_none() {
                        rec.fallback_ip = fallback_v4;
                    }
                }
            }
            _ => {}
        }
        off = rdata_off + rdlength;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_ssdp_and_upnp_descriptor() {
        let ssdp = "HTTP/1.1 200 OK\r\nLOCATION: http://192.168.1.45:1400/xml/device.xml\r\nST: urn:schemas-upnp-org:device:MediaRenderer:1\r\nUSN: uuid:tv-123\r\nSERVER: Linux UPnP/1.0\r\n\r\n";
        let parsed = parse_ssdp_headers(ssdp).unwrap();
        assert_eq!(parsed.0, "http://192.168.1.45:1400/xml/device.xml");
        assert_eq!(parsed.3, "uuid:tv-123");

        let xml = r#"<root><device><friendlyName>Living Room &amp; TV</friendlyName><manufacturer>LG</manufacturer><modelName>OLED C3</modelName><serviceList><service><serviceType>urn:schemas-upnp-org:service:AVTransport:1</serviceType><controlURL>/AVTransport/control</controlURL></service></serviceList></device></root>"#;
        assert_eq!(
            extract_xml_tag(xml, "friendlyName").as_deref(),
            Some("Living Room & TV")
        );
        assert_eq!(
            extract_service_control_url(xml, "AVTransport", "192.168.1.45", 1400, "/xml/device.xml").as_deref(),
            Some("http://192.168.1.45:1400/AVTransport/control")
        );
    }

    #[test]
    fn encodes_mdns_ptr_query() {
        let pkt = encode_mdns_ptr_query("_googlecast._tcp.local");
        assert_eq!(&pkt[4..6], &[0x00, 0x01]);
        assert!(pkt.windows(b"_googlecast".len()).any(|w| w == b"_googlecast"));
    }
}
