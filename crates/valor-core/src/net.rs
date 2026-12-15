use std::net::{Ipv4Addr, UdpSocket};

#[derive(Debug, Clone, PartialEq, Eq)]
struct InterfaceCandidate {
    name: String,
    ip: Ipv4Addr,
    mask: Ipv4Addr,
    has_gateway: bool,
    score: i32,
}

fn is_virtual_adapter_name(name_lower: &str) -> bool {
    const VIRTUAL_KEYWORDS: [&str; 12] = [
        "vethernet",
        "wsl",
        "hyper-v",
        "vmware",
        "virtualbox",
        "docker",
        "cloudflare",
        "warp",
        "tailscale",
        "zerotier",
        "bluetooth",
        "loopback",
    ];
    VIRTUAL_KEYWORDS.iter().any(|kw| name_lower.contains(kw))
}

fn score_interface(name: &str, ip: Ipv4Addr, mask: Ipv4Addr, has_gateway: bool) -> i32 {
    let octets = ip.octets();
    let name_lower = name.to_ascii_lowercase();
    let mut score = 0i32;

    if is_virtual_adapter_name(&name_lower) {
        score -= 200;
    } else {
        score += 100;
    }

    if has_gateway {
        score += 120;
    }

    if mask == Ipv4Addr::new(255, 255, 255, 255) {
        score -= 80;
    }

    if octets[0] == 192 && octets[1] == 168 {
        score += 60;
    } else if octets[0] == 10 {
        score += 50;
    } else if octets[0] == 172 && (16..=31).contains(&octets[1]) {
        score += 20;
    }

    if name_lower.contains("wi-fi") || name_lower.contains("wifi") || name_lower.contains("ethernet") {
        score += 30;
    }

    score
}

fn parse_ipv4_from_line(line: &str) -> Option<Ipv4Addr> {
    let after_colon = line.split_once(':')?.1.trim();
    let cleaned = after_colon.split('(').next()?.trim();
    cleaned.parse::<Ipv4Addr>().ok()
}

pub fn parse_ipconfig_interfaces(output: &str) -> Vec<(Ipv4Addr, Ipv4Addr)> {
    let mut candidates: Vec<InterfaceCandidate> = Vec::new();
    let mut current_name = String::new();
    let mut current_ip: Option<Ipv4Addr> = None;
    let mut current_mask: Option<Ipv4Addr> = None;
    let mut current_gateway = false;
    let mut media_disconnected = false;

    let flush = |name: &str,
                 ip_opt: Option<Ipv4Addr>,
                 mask_opt: Option<Ipv4Addr>,
                 has_gw: bool,
                 disconnected: bool,
                 out: &mut Vec<InterfaceCandidate>| {
        if disconnected {
            return;
        }
        if let Some(ip) = ip_opt {
            if ip.is_loopback() || ip.is_unspecified() || (ip.octets()[0] == 169 && ip.octets()[1] == 254) {
                return;
            }
            let mask = mask_opt.unwrap_or(Ipv4Addr::new(255, 255, 255, 0));
            let score = score_interface(name, ip, mask, has_gw);
            out.push(InterfaceCandidate {
                name: name.to_string(),
                ip,
                mask,
                has_gateway: has_gw,
                score,
            });
        }
    };

    for raw_line in output.lines() {
        let trimmed = raw_line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let is_header = !raw_line.starts_with(' ') && !raw_line.starts_with('\t') && trimmed.ends_with(':');
        if is_header {
            flush(
                &current_name,
                current_ip,
                current_mask,
                current_gateway,
                media_disconnected,
                &mut candidates,
            );
            current_name = trimmed.trim_end_matches(':').to_string();
            current_ip = None;
            current_mask = None;
            current_gateway = false;
            media_disconnected = false;
            continue;
        }

        let lower = trimmed.to_ascii_lowercase();
        if lower.starts_with("media state") && lower.contains("disconnected") {
            media_disconnected = true;
        } else if lower.starts_with("ipv4 address") || lower.starts_with("ip address") {
            if let Some(ip) = parse_ipv4_from_line(trimmed) {
                current_ip = Some(ip);
            }
        } else if lower.starts_with("subnet mask") {
            if let Some(mask) = parse_ipv4_from_line(trimmed) {
                current_mask = Some(mask);
            }
        } else if lower.starts_with("default gateway") {
            if let Some((_, val)) = trimmed.split_once(':') {
                if !val.trim().is_empty() {
                    current_gateway = true;
                }
            }
        }
    }

    flush(
        &current_name,
        current_ip,
        current_mask,
        current_gateway,
        media_disconnected,
        &mut candidates,
    );

    candidates.sort_by(|a, b| b.score.cmp(&a.score).then_with(|| a.ip.cmp(&b.ip)));
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    for c in candidates {
        if seen.insert(c.ip) {
            out.push((c.ip, c.mask));
        }
    }
    out
}

#[cfg(any(target_os = "macos", test))]
fn mac_interfaces(output: &str) -> Vec<(Ipv4Addr, Ipv4Addr)> {
    let mut results = Vec::new();
    for line in output.lines() {
        let mut parts = line.split_whitespace();
        if parts.next() != Some("inet") {continue;}
        let Some(ip) = parts.next().and_then(|s| s.parse::<Ipv4Addr>().ok()) else {continue};
        if !ip.is_private() || parts.next() != Some("netmask") {continue;}
        let Some(mask) = parts.next().and_then(|s| u32::from_str_radix(s.trim_start_matches("0x"),16).ok()) else {continue};
        if parts.next() != Some("broadcast") || mask == 0 || mask == u32::MAX {continue;}
        results.push((ip,Ipv4Addr::from(mask)));
    }
    results
}

pub fn detect_all_local_lan_interfaces() -> Vec<(Ipv4Addr, Ipv4Addr)> {
    #[cfg(target_os = "macos")]
    if let Ok(out) = std::process::Command::new("/sbin/ifconfig").arg("-a").output() {
        let interfaces = mac_interfaces(&String::from_utf8_lossy(&out.stdout));
        if !interfaces.is_empty() {return interfaces;}
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        if let Ok(out) = std::process::Command::new("ipconfig")
            .creation_flags(CREATE_NO_WINDOW)
            .output()
        {
            if out.status.success() {
                let text = String::from_utf8_lossy(&out.stdout);
                let parsed = parse_ipconfig_interfaces(&text);
                if !parsed.is_empty() {
                    return parsed;
                }
            }
        }
    }

    if let Ok(sock) = UdpSocket::bind("0.0.0.0:0") {
        if sock.connect("8.8.8.8:80").is_ok() {
            if let Ok(addr) = sock.local_addr() {
                if let std::net::IpAddr::V4(v4) = addr.ip() {
                    if !v4.is_loopback() && !v4.is_unspecified() {
                        return vec![(v4, Ipv4Addr::new(255, 255, 255, 0))];
                    }
                }
            }
        }
    }

    Vec::new()
}

pub fn detect_primary_lan_ip() -> Option<Ipv4Addr> {
    detect_all_local_lan_interfaces()
        .into_iter()
        .next()
        .map(|(ip, _)| ip)
}

pub fn directed_broadcast(ip: Ipv4Addr, mask: Ipv4Addr) -> Option<Ipv4Addr> {
    if mask == Ipv4Addr::new(255, 255, 255, 255) || mask == Ipv4Addr::UNSPECIFIED {
        return None;
    }
    let ip_u = u32::from(ip);
    let mask_u = u32::from(mask);
    Some(Ipv4Addr::from(ip_u | !mask_u))
}

/// The listener sleeps in accept until a connection or a shutdown wakeup
/// arrives. A bounded queue keeps a burst of segments from spawning threads.
pub fn serve_tcp(
    listener: std::net::TcpListener,
    stop: std::sync::Arc<std::sync::atomic::AtomicBool>,
    workers: usize,
    handle: impl Fn(std::net::TcpStream) + Send + Sync + 'static,
) {
    use std::sync::{atomic::Ordering, mpsc, Arc};
    let (tx, rx) = mpsc::sync_channel::<std::net::TcpStream>(workers * 2);
    let rx = Arc::new(parking_lot::Mutex::new(rx));
    let handler = Arc::new(handle);
    for _ in 0..workers {
        let (queue, handler, stopping) = (rx.clone(), handler.clone(), stop.clone());
        std::thread::spawn(move || loop {
            let received = queue.lock().recv();
            let Ok(stream) = received else { break };
            if stopping.load(Ordering::Acquire) { break; }
            let _ = stream.set_nodelay(true);
            handler(stream);
        });
    }
    drop(rx);
    while !stop.load(Ordering::Acquire) {
        match listener.accept() {
            Ok((stream, _)) => {
                if stop.load(Ordering::Acquire) { break; }
                if let Err(e) = tx.try_send(stream) {
                    use std::io::Write;
                    let mut stream = match e {
                        mpsc::TrySendError::Full(s) => s,
                        mpsc::TrySendError::Disconnected(_) => break,
                    };
                    let _ = stream.set_write_timeout(Some(std::time::Duration::from_millis(100)));
                    let _ = stream.write_all(b"HTTP/1.1 503 Busy\r\nRetry-After: 1\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(_) => break,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mac_lan_uses_real_netmask_without_tunnel_or_loopback() {
        let ips = super::mac_interfaces("inet 127.0.0.1 netmask 0xff000000\ninet 10.1.1.1 --> 10.1.1.1 netmask 0xffffffff\ninet 192.168.3.22 netmask 0xfffffe00 broadcast 192.168.3.255");
        assert_eq!(ips, vec![("192.168.3.22".parse().unwrap(),"255.255.254.0".parse().unwrap())]);
    }

    #[test]
    fn prefers_physical_wifi_over_warp_tailscale_and_wsl() {
        let sample = "\
Windows IP Configuration

Unknown adapter Tailscale:

   IPv4 Address. . . . . . . . . . . : 100.101.102.101
   Subnet Mask . . . . . . . . . . . : 255.255.255.255
   Default Gateway . . . . . . . . . : 

Unknown adapter CloudflareWARP:

   IPv4 Address. . . . . . . . . . . : 172.16.0.2
   Subnet Mask . . . . . . . . . . . : 255.255.255.255
   Default Gateway . . . . . . . . . : 

Wireless LAN adapter WiFi 2:

   IPv4 Address. . . . . . . . . . . : 192.168.2.10
   Subnet Mask . . . . . . . . . . . : 255.255.255.0
   Default Gateway . . . . . . . . . : 192.168.2.1

Ethernet adapter vEthernet (WSL (Hyper-V firewall)):

   IPv4 Address. . . . . . . . . . . : 172.30.240.1
   Subnet Mask . . . . . . . . . . . : 255.255.240.0
   Default Gateway . . . . . . . . . : 
";
        let ifaces = parse_ipconfig_interfaces(sample);
        assert_eq!(ifaces[0], (Ipv4Addr::new(192, 168, 2, 10), Ipv4Addr::new(255, 255, 255, 0)));
        assert_eq!(ifaces.len(), 4);
        assert_eq!(
            directed_broadcast(ifaces[0].0, ifaces[0].1),
            Some(Ipv4Addr::new(192, 168, 2, 255))
        );
    }
}
