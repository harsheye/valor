//! Direct streams historically used their full URL as the playback key.
//! Keep stable links compatible, but never persist known temporary credentials.
const TEMP: &str = "temporary-stream:";

pub fn is_network(key: &str) -> bool {
    key.starts_with(TEMP)
        || key.split_once("://").is_some_and(|(scheme, _)| {
            matches!(
                scheme.to_ascii_lowercase().as_str(),
                "http" | "https" | "rtsp" | "rtmp"
            )
        })
}

pub fn reusable(link: &str) -> bool {
    if !is_network(link) || link.starts_with(TEMP) {
        return false;
    }
    let Ok(url) = url::Url::parse(link) else {
        return false;
    };
    let Some(host) = url.host_str() else {
        return false;
    };
    if !url.username().is_empty()
        || url.password().is_some()
        || host == "video-downloads.googleusercontent.com"
        || host == "googlevideo.com"
        || host.ends_with(".googlevideo.com")
        || url.path().contains("/api/valor/stream/")
    {
        return false;
    }
    !url.query_pairs().any(|(key, _)| {
        matches!(
            key.to_ascii_lowercase().as_str(),
            "exp"
                | "expire"
                | "expires"
                | "expiry"
                | "expires_at"
                | "expires_in"
                | "se"
                | "token"
                | "access_token"
                | "auth"
                | "api_key"
                | "x-plex-token"
                | "hdnts"
                | "hdnea"
                | "sig"
                | "signature"
                | "policy"
                | "x-amz-signature"
                | "x-amz-expires"
                | "x-goog-signature"
                | "x-goog-expires"
        )
    })
}

/// Keep signed URLs and local paths out of preference keys.
pub fn playback_key(identity: &[u8]) -> String {
    format!("vlc_file_v1:{}", blake3::hash(identity))
}

pub fn key(link: &str) -> String {
    if reusable(link) {
        link.to_owned()
    } else {
        format!("{TEMP}{}", blake3::hash(link.as_bytes()))
    }
}

#[test]
fn preserves_stable_links_and_omits_temporary_secrets() {
    let stable = "https://example.org/movie?id=23&lang=en";
    assert_eq!(key(stable), stable);
    for link in [
        "https://example.org/movie?X-Amz-Expires=60",
        "https://example.org/?%65xpire=1",
        "rtsp://user:secret@example.org/feed",
        "https://video-downloads.googleusercontent.com/secret",
        "https://example.org/?sig=secret",
    ] {
        assert!(!reusable(link));
        assert!(key(link).starts_with(TEMP));
        assert!(!key(link).contains("secret"));
    }
}
