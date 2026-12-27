//! One opt-in share of the current direct file. Never forward client headers,
//! upstream redirects, credentials or provider errors to the receiving device.
use super::{get, header, media_agent, media_type};
use std::{
    io::{self, BufRead, BufReader, Read, Write},
    net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::Duration,
};

pub struct Link {
    pub url: String,
    address: SocketAddr,
    stop: Arc<AtomicBool>,
}

impl Drop for Link {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        let _ = TcpStream::connect_timeout(&self.address, Duration::from_millis(50));
    }
}

pub fn supported(source: &str) -> bool {
    let Ok(url) = url::Url::parse(source) else {
        return false;
    };
    matches!(url.scheme(), "http" | "https")
        && url.username().is_empty()
        && url.password().is_none()
        && !url.path().contains("/api/valor/")
        && ![".m3u8", ".mpd", ".m3u"]
            .iter()
            .any(|ext| url.path().to_ascii_lowercase().ends_with(ext))
}

impl Link {
    pub fn start(source: &str) -> Result<Self, &'static str> {
        if !supported(source) {
            return Err("Choose a direct media file.");
        }
        let (ip, mask) = valor_core::net::detect_all_local_lan_interfaces()
            .into_iter()
            .find(|(ip, mask)| ip.is_private() && !mask.is_unspecified())
            .ok_or("Connect to a private Wi-Fi or Ethernet network.")?;
        Self::bind(source, ip, mask)
            .map_err(|_| "Couldn’t start sharing. Check local network access.")
    }

    fn bind(source: &str, ip: Ipv4Addr, mask: Ipv4Addr) -> io::Result<Self> {
        let file = File::probe(source).map_err(io::Error::other)?;
        let listener = TcpListener::bind((ip, 0))?;
        let address = listener.local_addr()?;
        let mut bytes = [0; 16];
        getrandom::fill(&mut bytes).map_err(|_| io::Error::other("No random token"))?;
        let path = format!("/media/{:032x}", u128::from_be_bytes(bytes));
        let stop = Arc::new(AtomicBool::new(false));
        let share = Self {
            url: format!("http://{address}{path}"),
            address,
            stop: stop.clone(),
        };

        std::thread::Builder::new()
            .name("file-link".into())
            .spawn(move || {
                valor_core::net::serve_tcp(listener, stop.clone(), 4, move |stream| {
                    if let Ok(SocketAddr::V4(peer)) = stream.peer_addr() {
                        if (*peer.ip() & mask) == (ip & mask) {
                            let _ = serve(stream, &path, &file, &stop);
                        }
                    }
                });
            })?;
        Ok(share)
    }
}

struct File {
    agent: ureq::Agent,
    source: String,
    size: u64,
    ranges: bool,
    mime: String,
    validator: String,
}

impl File {
    fn probe(source: &str) -> Result<Self, &'static str> {
        let agent = media_agent();
        let response = match get(&agent, source, Some((0, 0)), "") {
            Err(super::RANGE) => get(&agent, source, None, "")?,
            result => result?,
        };
        let ranges = response.status() == 206;
        let total = if ranges {
            header(&response, "content-range").strip_prefix("bytes 0-0/")
        } else if response.status() == 200 {
            Some(header(&response, "content-length"))
        } else {
            None
        };
        let size = total
            .and_then(|s| s.parse::<u64>().ok())
            .filter(|n| *n > 0)
            .ok_or("Missing file size")?;
        let mime = media_type(&response);
        let mime = if mime.starts_with("video/") || mime.starts_with("audio/") {
            mime
        } else {
            "application/octet-stream".into()
        };
        let validator = header(&response, "etag");
        let validator = if validator.starts_with('"') {
            validator
        } else {
            header(&response, "last-modified")
        };
        Ok(Self {
            agent,
            source: source.to_owned(),
            size,
            ranges,
            mime,
            validator: validator.to_owned(),
        })
    }
}

fn serve(mut stream: TcpStream, path: &str, file: &File, stop: &AtomicBool) -> io::Result<()> {
    stream.set_read_timeout(Some(Duration::from_secs(5)))?;
    stream.set_write_timeout(Some(Duration::from_secs(5)))?;
    let mut request = BufReader::new((&stream).take(16384));
    let mut line = String::new();
    request.read_line(&mut line)?;
    let mut fields = line.split_whitespace();
    let method = fields.next().unwrap_or_default();
    let target = fields.next().unwrap_or_default();
    let embed = target.split('?').next() == Some(EMBED_PATH);
    let readable = matches!(method, "GET" | "HEAD");
    let valid = readable && target == path;
    let watch = target.strip_prefix("/watch/").and_then(|slug| {
        let (style, token) = slug.split_at_checked(1)?;
        (matches!(style, "v" | "o") && Some(token) == path.strip_prefix("/media/"))
            .then_some(style == "v")
    });
    let head = method == "HEAD";
    let mut range = None;
    loop {
        line.clear();
        if request.read_line(&mut line)? == 0 || stop.load(Ordering::Acquire) {
            return Ok(());
        }
        if line.trim().is_empty() {
            break;
        }
        if let Some((key, value)) = line.split_once(':') {
            if key.eq_ignore_ascii_case("range") {
                range = Some(value.trim().to_owned());
            }
        }
    }
    if readable && embed {
        return serve_embed(&mut stream, head);
    }
    if let Some(cinema) = watch.filter(|_| readable) {
        return serve_watch(&mut stream, path, cinema, false, head);
    }
    if !valid {
        return stream.write_all(
            b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
        );
    }
    let fail = b"HTTP/1.1 502 Bad Gateway\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
    let size = file.size;
    let requested = if let Some(value) = range.filter(|_| file.ranges) {
        let Some(bounds) = crate::remote_zip::bounds(&value, size) else {
            return write!(stream,"HTTP/1.1 416 Range Not Satisfiable\r\nContent-Range: bytes */{size}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
        };
        Some(bounds)
    } else {
        None
    };
    let content_range = requested.map(|(a, b)| format!("bytes {a}-{b}/{size}"));
    let body = if head {
        None
    } else {
        let Ok(data) = get(&file.agent, &file.source, requested, &file.validator) else {
            return stream.write_all(fail);
        };
        let valid = match &content_range {
            Some(expected) => data.status() == 206 && header(&data, "content-range") == expected,
            None => {
                data.status() == 200 && header(&data, "content-length").parse::<u64>() == Ok(size)
            }
        };
        if !valid {
            return stream.write_all(fail);
        }
        Some(data)
    };
    if stop.load(Ordering::Acquire) {
        return Ok(());
    }
    if let Some(value) = content_range {
        write!(
            stream,
            "HTTP/1.1 206 Partial Content\r\nContent-Range: {value}\r\n"
        )?;
    } else {
        stream.write_all(b"HTTP/1.1 200 OK\r\n")?;
    }
    if file.ranges {
        stream.write_all(b"Accept-Ranges: bytes\r\n")?;
    }
    let len = requested.map_or(size, |(a, b)| b - a + 1);
    write!(stream,"Content-Type: {}\r\nContent-Length: {len}\r\nCache-Control: no-store\r\nAccess-Control-Allow-Origin: *\r\nConnection: close\r\n\r\n",file.mime)?;
    if let Some(mut response) = body {
        let mut reader = response.body_mut().as_reader().take(len);
        let mut buf = [0; 65536];
        while !stop.load(Ordering::Acquire) {
            let n = reader.read(&mut buf)?;
            if n == 0 || stop.load(Ordering::Acquire) {
                break;
            }
            stream.write_all(&buf[..n])?;
        }
    }
    Ok(())
}

/// A stable alias for a configured file rule. This is only a locator. The
/// server must still check the rule and authorize the file on each request.
pub fn watch_path(rule_id: &str, cinema: bool) -> String {
    let digest = blake3::hash(rule_id.as_bytes()).to_hex();
    let style = if cinema { 'v' } else { 'o' };
    format!("/watch/{style}{}", &digest[..12])
}

impl Link {
    pub fn watch_url(&self, cinema: bool) -> String {
        // Temporary shares rely on the full random capability for access.
        let style = if cinema { 'v' } else { 'o' };
        self.url.replace("/media/", &format!("/watch/{style}"))
    }
}

pub const EMBED_PATH: &str = "/watch/embed";

/// Only the static player is public. Its video requests go through the
/// normal share authorization and range handling on this same listener.
pub fn serve_embed(stream: &mut TcpStream, head: bool) -> io::Result<()> {
    let player = include_bytes!("../../assets/watch.html.gz");
    write!(stream, "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Encoding: gzip\r\nContent-Length: {}\r\nCache-Control: no-cache\r\nReferrer-Policy: no-referrer\r\nContent-Security-Policy: frame-ancestors 'self'\r\nConnection: close\r\n\r\n", player.len())?;
    if !head {
        stream.write_all(player)?;
    }
    Ok(())
}

/// Resolve both resources against the address the viewer actually used.
pub fn serve_watch(
    stream: &mut TcpStream,
    path: &str,
    cinema: bool,
    protected: bool,
    head: bool,
) -> io::Result<()> {
    let source = if protected {
        // Browser authentication stays on the local origin.
        let src = url::Url::parse(&format!("http://localhost{path}")).map_err(io::Error::other)?;
        format!(r#"<video controls playsinline src="{}"></video>"#, src.path())
    } else {
        let src = embed_url(path, cinema);
        format!(r#"<iframe title="VALOR" src="{src}" allow="autoplay; fullscreen; picture-in-picture" allowfullscreen></iframe>"#)
    };
    let page = format!(r#"<!doctype html><html lang="en"><head><meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1">
<title>Watch on VALOR</title><style>
html,body,iframe,video{{display:block;margin:0;width:100%;height:100%;border:0;background:#000}}
</style></head><body>{source}</body></html>"#);
    write!(stream, "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nCache-Control: no-store\r\nReferrer-Policy: no-referrer\r\nContent-Security-Policy: default-src 'none'; style-src 'unsafe-inline'; frame-src 'self'; media-src 'self'; frame-ancestors 'none'\r\nConnection: close\r\n\r\n", page.len())?;
    if !head {
        stream.write_all(page.as_bytes())?;
    }
    Ok(())
}

pub fn embed_url(path: &str, cinema: bool) -> String {
    let theme = if cinema {
        "valor-crimson"
    } else {
        "oled-black"
    };
    let fragment = url::form_urlencoded::Serializer::new(String::new())
        .append_pair("url", path)
        .finish();
    format!("{EMBED_PATH}?theme={theme}#{fragment}")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request(link: &Link, method: &str, range: &str) -> String {
        let mut client = TcpStream::connect(link.address).unwrap();
        client
            .set_read_timeout(Some(Duration::from_secs(3)))
            .unwrap();
        let path = url::Url::parse(&link.url).unwrap();
        write!(
            client,
            "{method} {} HTTP/1.1\r\nHost: {}\r\n{range}\r\n",
            path.path(),
            link.address
        )
        .unwrap();
        let mut response = String::new();
        client.read_to_string(&mut response).unwrap();
        response
    }

    #[test]
    fn single_file_seeks_and_revocation() {
        exercise_link(|source| {
            Link::bind(source, Ipv4Addr::LOCALHOST, Ipv4Addr::BROADCAST).unwrap()
        });
    }

    #[test]
    #[ignore = "opens a temporary listener on a private LAN for six synthetic bytes"]
    fn private_interface_round_trip() {
        exercise_link(|source| Link::start(source).unwrap());
    }

    fn exercise_link(start: impl FnOnce(&str) -> Link) {
        let origin = TcpListener::bind("127.0.0.1:0").unwrap();
        let source = format!(
            "http://{}/movie.mp4?private=secret",
            origin.local_addr().unwrap()
        );
        let worker = std::thread::spawn(move || {
            for (status, range, body) in [
                ("206 Partial Content", "Content-Range: bytes 0-0/6\r\n", "a"),
                (
                    "206 Partial Content",
                    "Content-Range: bytes 2-4/6\r\n",
                    "cde",
                ),
                ("200 OK", "", "abcdef"),
            ] {
                let (mut socket, _) = origin.accept().unwrap();
                let mut headers = BufReader::new(&socket).lines();
                assert!(headers
                    .next()
                    .unwrap()
                    .unwrap()
                    .starts_with("GET /movie.mp4?private=secret "));
                for line in headers {
                    if line.unwrap().is_empty() {
                        break;
                    }
                }
                write!(socket,"HTTP/1.1 {status}\r\n{range}Content-Length: {}\r\nContent-Type: video/mp4\r\nSet-Cookie: secret\r\nConnection: close\r\n\r\n{body}",body.len()).unwrap();
            }
        });
        let mut link = start(&source);
        assert!(!link.url.contains("secret"));
        let direct = url::Url::parse(&link.url).unwrap();
        let embedded = embed_url(direct.path(), true);
        assert!(embedded.starts_with("/watch/embed?theme=valor-crimson#url=%2Fmedia%2F"));
        let original = link.url.clone();
        link.url = format!("http://{}{EMBED_PATH}?theme=valor-crimson", link.address);
        let headers = request(&link, "HEAD", "");
        assert!(headers.starts_with("HTTP/1.1 200 OK"));
        assert!(headers.contains("Content-Encoding: gzip"));
        assert!(headers.ends_with("\r\n\r\n"));
        link.url = original.clone();
        link.url = link.watch_url(true);
        let page = request(&link, "GET", "");
        assert!(page.contains(embedded.as_str()) && !page.contains("private=secret"));
        link.url = original;
        let head = request(&link, "HEAD", "");
        assert!(
            head.contains("Content-Length: 6")
                && head.contains("Accept-Ranges: bytes")
                && head.ends_with("\r\n\r\n")
        );
        assert!(request(&link, "GET", "Range: bytes=6-\r\n").starts_with("HTTP/1.1 416"));
        let part = request(&link, "GET", "Range: bytes=2-4\r\n");
        assert!(
            part.starts_with("HTTP/1.1 206")
                && part.ends_with("\r\n\r\ncde")
                && !part.contains("secret")
        );
        assert!(request(&link, "GET", "").ends_with("\r\n\r\nabcdef"));
        worker.join().unwrap();
        link.url.push('x');
        assert!(request(&link, "GET", "").starts_with("HTTP/1.1 404"));
        let addr = link.address;
        drop(link);
        for _ in 0..50 {
            if TcpStream::connect(addr).is_err() {
                return;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        panic!("listener remained open")
    }

    #[test]
    fn excludes_playlists_and_authenticated_server_routes() {
        for url in [
            "https://server/file.m3u8?x=1",
            "https://server/api/valor/stream/movie",
            "http://user:password@server/video",
            "rtsp://server/live",
        ] {
            assert!(!supported(url));
        }
    }
}
