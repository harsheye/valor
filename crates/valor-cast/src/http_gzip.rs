use flate2::{write::GzEncoder, Compression};
use std::io::{self, Write};

pub fn accepts_gzip(value: &str) -> bool {
    let mut wildcard = false;
    for item in value.split(',') {
        let mut parts = item.split(';').map(str::trim);
        let coding = parts.next().unwrap_or_default();
        let allowed = parts.all(|p| {
            p.split_once('=').is_some_and(|(key, value)| {
                key.trim().eq_ignore_ascii_case("q")
                    && value
                        .trim()
                        .parse::<f32>()
                        .is_ok_and(|q| q > 0.0 && q <= 1.0)
            })
        });
        if coding.eq_ignore_ascii_case("gzip") {
            return allowed;
        }
        if coding == "*" {
            wildcard = allowed;
        }
    }
    wildcard
}

pub fn compressible(mime: &str) -> bool {
    let ct = mime.to_ascii_lowercase();
    ct.starts_with("text/")
        || ["json", "mpegurl", "xml", "javascript", "x-subrip"]
            .iter()
            .any(|s| ct.contains(s))
}

/// Only for responses whose connection closes immediately after the body.
/// The peer reads to EOF, so a streaming response needs no chunk decoder.
pub fn write_response(
    mut out: impl Write,
    mut headers: String,
    mime: &str,
    body: &[u8],
    accepted: bool,
) -> io::Result<()> {
    const BLOCK: usize = 32 * 1024;
    headers.push_str("Connection: close\r\n");
    if compressible(mime) {
        headers.push_str("Vary: Accept-Encoding\r\n");
        if accepted && body.len() >= 256 {
            let mut encoder = GzEncoder::new(Vec::new(), Compression::fast());
            if body.len() > 2 * BLOCK {
                // Probe the first block before committing to the encoding.
                encoder.write_all(&body[..BLOCK])?;
                encoder.flush()?;
                if encoder.get_ref().len() < BLOCK {
                    write!(out, "{headers}Content-Encoding: gzip\r\n\r\n")?;
                    out.write_all(encoder.get_ref())?;
                    for block in body[BLOCK..].chunks(BLOCK) {
                        encoder.get_mut().clear();
                        encoder.write_all(block)?;
                        out.write_all(encoder.get_ref())?;
                    }
                    encoder.get_mut().clear();
                    return out.write_all(&encoder.finish()?);
                }
            } else {
                encoder.write_all(body)?;
                let compressed = encoder.finish()?;
                if compressed.len() < body.len() {
                    write!(
                        out,
                        "{headers}Content-Encoding: gzip\r\nContent-Length: {}\r\n\r\n",
                        compressed.len()
                    )?;
                    return out.write_all(&compressed);
                }
            }
        }
    }
    write!(out, "{headers}Content-Length: {}\r\n\r\n", body.len())?;
    out.write_all(body)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;

    #[test]
    fn negotiation() {
        assert!(accepts_gzip("GZip;q=0.5, br"));
        assert!(accepts_gzip("br, *"));
        assert!(!accepts_gzip("*, gzip;q=0"));
        assert!(!accepts_gzip("*;q=0"));
        assert!(!accepts_gzip("identity"));
    }

    #[test]
    fn response_roundtrip() {
        let catalog = (0..20000)
            .map(|i| {
                format!("{{\"id\":{i},\"title\":\"Episode {i}\",\"series\":\"Test series\"}}\n")
            })
            .collect::<String>();
        for (mime, accepted, gzip, size) in [
            ("application/json", true, true, catalog.len()),
            ("application/x-subrip", true, true, 4096),
            ("application/vnd.apple.mpegurl", true, true, 65537),
            ("application/json", false, false, catalog.len()),
            ("text/plain", true, false, 100),
            ("video/mp4", true, false, catalog.len()),
        ] {
            let mut response = Vec::new();
            let body = &catalog.as_bytes()[..size];
            write_response(
                &mut response,
                "HTTP/1.1 200 OK\r\n".into(),
                mime,
                body,
                accepted,
            )
            .unwrap();
            let end = response.windows(4).position(|w| w == b"\r\n\r\n").unwrap();
            let headers = std::str::from_utf8(&response[..end]).unwrap();
            let payload = &response[end + 4..];
            assert_eq!(headers.contains("Content-Encoding: gzip"), gzip);
            assert_eq!(
                headers.contains("Vary: Accept-Encoding"),
                compressible(mime)
            );
            if gzip && size > 65536 {
                assert!(!headers.contains("Content-Length:"));
                assert!(headers.contains("Connection: close"));
            } else {
                assert!(headers.contains(&format!("Content-Length: {}", payload.len())));
            }
            if gzip {
                println!("{mime}: {size} -> {} bytes", payload.len());
                assert!(payload.len() < size);
                let mut decoded = Vec::new();
                flate2::read::GzDecoder::new(payload)
                    .read_to_end(&mut decoded)
                    .unwrap();
                assert_eq!(decoded, body);
            } else {
                assert_eq!(payload, body);
            }
        }
    }
}
