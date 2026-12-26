use std::path::{Path, PathBuf};

pub const AUDIO_EXTENSIONS: &[&str] = &[
    "mp3","mp2","flac","wav","wave","ogg","opus","oga","m4a","alac","m4b","aac",
    "aiff","aif","aifc","wma","mka","caf","ape","wv","amr","ac3","eac3","dts",
    "tta","mpc","au","snd","dsf","dff","tak","m4r","weba","spx","aax","ra","w64",
];

/// Find the first complete S<number>E<number> pair in a media filename.
pub fn extract_episode_code(name: &str) -> Option<(u32, u32)> {
    let b = name.as_bytes();
    for (i, c) in b.iter().enumerate() {
        if !matches!(c, b's' | b'S') {
            continue;
        }
        let tail = &name[i + 1..];
        let digits = tail.bytes().take_while(u8::is_ascii_digit).count();
        if digits == 0 || !matches!(tail.as_bytes().get(digits), Some(b'e' | b'E')) {
            continue;
        }
        let rest = &tail[digits + 1..];
        let end = rest.bytes().take_while(u8::is_ascii_digit).count();
        if end == 0 {
            continue;
        }
        if let (Ok(s), Ok(e)) = (tail[..digits].parse(), rest[..end].parse()) {
            return Some((s, e));
        }
    }
    None
}

pub fn audio_mime(path: &Path) -> Option<&'static str> {
    Some(match path.extension()?.to_str()?.to_ascii_lowercase().as_str() {
        "mp3" | "mp2" => "audio/mpeg",
        "flac" => "audio/flac",
        "wav" | "wave" | "w64" => "audio/wav",
        "ogg" | "opus" | "oga" => "audio/ogg",
        "m4a" | "alac" | "m4b" | "m4r" | "aax" => "audio/mp4",
        "aac" => "audio/aac",
        "aiff" | "aif" | "aifc" => "audio/aiff",
        "wma" => "audio/x-ms-wma",
        "mka" => "audio/x-matroska",
        "caf" => "audio/x-caf",
        "amr" => "audio/amr",
        "ac3" => "audio/ac3",
        "eac3" => "audio/eac3",
        "weba" => "audio/webm",
        "ape" => "audio/x-ape",
        "wv" => "audio/x-wavpack",
        "au" | "snd" => "audio/basic",
        "spx" => "audio/ogg",
        ext if AUDIO_EXTENSIONS.contains(&ext) => "application/octet-stream",
        _ => return None,
    })
}

pub fn normalize_path(path: &Path) -> PathBuf {
    PathBuf::from(normalize_path_string(&path.to_string_lossy()))
}

pub fn normalize_path_string(path: &str) -> String {
    let mut value = path.trim().to_string();
    if cfg!(windows) {
        value = value.replace('/', "\\");
        let upper = value.to_ascii_uppercase();
        if upper.starts_with("\\\\?\\UNC\\") {
            value = format!("\\\\{}", &value[8..]);
        } else if value.starts_with("\\\\?\\") {
            value.drain(..4);
        }
        let bytes = value.as_bytes();
        if bytes.len() >= 2 && bytes[1] == b':' && bytes[0].is_ascii_alphabetic() {
            value.replace_range(0..1, &value[0..1].to_ascii_uppercase());
        }
        while value.ends_with('\\') && value.len() > 3 {
            value.pop();
        }
    } else {
        while value.ends_with('/') && value.len() > 1 {
            value.pop();
        }
    }
    value
}

pub fn paths_equal(left: &Path, right: &Path) -> bool {
    let left = normalize_path_string(&left.to_string_lossy());
    let right = normalize_path_string(&right.to_string_lossy());
    if cfg!(windows) {
        left.eq_ignore_ascii_case(&right)
    } else {
        left == right
    }
}

/// Require both the displayed path and the resolved directory to remain under the parent.
pub fn directory_in_root(path: &Path, root: &Path) -> bool {
    if !path.starts_with(root) || path.components().any(|c| matches!(c, std::path::Component::ParentDir)) || !path.is_dir() {
        return false;
    }
    match (root.canonicalize(), path.canonicalize()) {
        (Ok(parent), Ok(dir)) => dir == parent && path == root || dir != parent && dir.starts_with(parent),
        _ => false,
    }
}

pub fn path_is_within(path: &Path, root: &Path) -> bool {
    let path = normalize_path_string(&path.to_string_lossy());
    let root = normalize_path_string(&root.to_string_lossy());
    let (path, root) = if cfg!(windows) {
        (path.to_ascii_lowercase(), root.to_ascii_lowercase())
    } else {
        (path, root)
    };
    if path == root {
        return true;
    }
    path.strip_prefix(&root).is_some_and(|rest| {
        root.ends_with(std::path::MAIN_SEPARATOR)
            || rest.starts_with(std::path::MAIN_SEPARATOR)
            || (cfg!(windows) && (root.ends_with('\\') || rest.starts_with('\\')))
    })
}

pub fn natural_cmp(a: &str, b: &str) -> std::cmp::Ordering {
    let mut ai = a.chars().peekable();
    let mut bi = b.chars().peekable();
    loop {
        match (ai.peek().copied(), bi.peek().copied()) {
            (None, None) => return std::cmp::Ordering::Equal,
            (None, Some(_)) => return std::cmp::Ordering::Less,
            (Some(_), None) => return std::cmp::Ordering::Greater,
            (Some(ac), Some(bc)) if ac.is_ascii_digit() && bc.is_ascii_digit() => {
                let mut an = String::new();
                while let Some(&c) = ai.peek() {
                    if c.is_ascii_digit() {
                        an.push(c);
                        ai.next();
                    } else {
                        break;
                    }
                }
                let mut bn = String::new();
                while let Some(&c) = bi.peek() {
                    if c.is_ascii_digit() {
                        bn.push(c);
                        bi.next();
                    } else {
                        break;
                    }
                }
                let a_val = an.trim_start_matches('0');
                let b_val = bn.trim_start_matches('0');
                let ord = a_val
                    .len()
                    .cmp(&b_val.len())
                    .then_with(|| a_val.cmp(b_val))
                    .then_with(|| an.len().cmp(&bn.len()));
                if ord != std::cmp::Ordering::Equal {
                    return ord;
                }
            }
            (Some(ac), Some(bc)) => {
                ai.next();
                bi.next();
                let ord = ac.to_ascii_lowercase().cmp(&bc.to_ascii_lowercase());
                if ord != std::cmp::Ordering::Equal {
                    return ord;
                }
            }
        }
    }
}

#[test]
fn exclusion_parent_boundary() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("library");
    let child = root.join("child");
    let sibling = temp.path().join("library-other");
    std::fs::create_dir_all(&child).unwrap();
    std::fs::create_dir(&sibling).unwrap();
    assert!(directory_in_root(&root, &root));
    assert!(directory_in_root(&child, &root));
    assert!(!directory_in_root(&sibling, &root));
    assert!(!directory_in_root(&root.join("../library-other"), &root));
    assert!(!directory_in_root(temp.path(), &root));
    #[cfg(unix)]
    {
        let link = root.join("escape");
        std::os::unix::fs::symlink(&sibling, &link).unwrap();
        assert!(!directory_in_root(&link, &root));
    }
}
