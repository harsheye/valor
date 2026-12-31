//! Zero-dependency ZIP skin bundler and exporter for Valor themes.
use std::fs;
use std::path::Path;

const README_MD: &str = include_str!("../../../assets/skins/README.md");

fn crc32(data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFF_u32;
    for &byte in data {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    !crc
}

fn validate_entry_name(name: &str) -> Result<(), String> {
    if name.is_empty()
        || name.starts_with('/')
        || name.contains('\\')
        || name.contains('\0')
        || name.split('/').any(|part| part.is_empty() || part == ".." || part == ".")
    {
        return Err(format!("invalid bundle entry name: {name:?}"));
    }
    Ok(())
}

/// Write a deterministic uncompressed (STORE) ZIP archive suitable for
/// `.zip` and `.valorskin` skin bundles on all platforms.
pub fn write_zip_bundle(entries: &[(&str, &[u8])]) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    let mut central = Vec::new();
    let count = u16::try_from(entries.len()).map_err(|_| "too many bundle entries".to_string())?;

    for &(name, data) in entries {
        validate_entry_name(name)?;
        let name_bytes = name.as_bytes();
        let name_len =
            u16::try_from(name_bytes.len()).map_err(|_| format!("entry name too long: {name}"))?;
        let size = u32::try_from(data.len()).map_err(|_| format!("entry too large: {name}"))?;
        let offset = u32::try_from(out.len()).map_err(|_| "bundle exceeds 4 GiB".to_string())?;
        let checksum = crc32(data);

        // Local file header (30 bytes + name)
        out.extend_from_slice(&0x0403_4B50_u32.to_le_bytes());
        out.extend_from_slice(&20_u16.to_le_bytes()); // version needed: 2.0
        out.extend_from_slice(&0_u16.to_le_bytes()); // flags
        out.extend_from_slice(&0_u16.to_le_bytes()); // method: STORE
        out.extend_from_slice(&0_u16.to_le_bytes()); // mod time
        out.extend_from_slice(&0_u16.to_le_bytes()); // mod date
        out.extend_from_slice(&checksum.to_le_bytes());
        out.extend_from_slice(&size.to_le_bytes());
        out.extend_from_slice(&size.to_le_bytes());
        out.extend_from_slice(&name_len.to_le_bytes());
        out.extend_from_slice(&0_u16.to_le_bytes()); // extra len
        out.extend_from_slice(name_bytes);
        out.extend_from_slice(data);

        // Central directory header (46 bytes + name)
        central.extend_from_slice(&0x0201_4B50_u32.to_le_bytes());
        central.extend_from_slice(&20_u16.to_le_bytes()); // version made by
        central.extend_from_slice(&20_u16.to_le_bytes()); // version needed
        central.extend_from_slice(&0_u16.to_le_bytes()); // flags
        central.extend_from_slice(&0_u16.to_le_bytes()); // method: STORE
        central.extend_from_slice(&0_u16.to_le_bytes()); // mod time
        central.extend_from_slice(&0_u16.to_le_bytes()); // mod date
        central.extend_from_slice(&checksum.to_le_bytes());
        central.extend_from_slice(&size.to_le_bytes());
        central.extend_from_slice(&size.to_le_bytes());
        central.extend_from_slice(&name_len.to_le_bytes());
        central.extend_from_slice(&0_u16.to_le_bytes()); // extra len
        central.extend_from_slice(&0_u16.to_le_bytes()); // comment len
        central.extend_from_slice(&0_u16.to_le_bytes()); // disk number
        central.extend_from_slice(&0_u16.to_le_bytes()); // internal attrs
        central.extend_from_slice(&0_u32.to_le_bytes()); // external attrs
        central.extend_from_slice(&offset.to_le_bytes());
        central.extend_from_slice(name_bytes);
    }

    let cd_offset = u32::try_from(out.len()).map_err(|_| "bundle exceeds 4 GiB".to_string())?;
    let cd_size = u32::try_from(central.len()).map_err(|_| "central directory too large".to_string())?;
    out.extend_from_slice(&central);

    // End of central directory record (22 bytes)
    out.extend_from_slice(&0x0605_4B50_u32.to_le_bytes());
    out.extend_from_slice(&0_u16.to_le_bytes()); // disk number
    out.extend_from_slice(&0_u16.to_le_bytes()); // cd start disk
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&cd_size.to_le_bytes());
    out.extend_from_slice(&cd_offset.to_le_bytes());
    out.extend_from_slice(&0_u16.to_le_bytes()); // comment len

    Ok(out)
}

/// Export the active skin as a shareable `.zip` / `.valorskin` bundle containing
/// `skin.json`, `global.json`, and the contributor `README.md`.
pub fn export_skin_bundle(
    skin_id: &str,
    custom_skin_path: &str,
    output_path: &Path,
) -> Result<(), String> {
    let skin = crate::skin::ValorSkin::resolve(skin_id, custom_skin_path);
    let skin_json = serde_json::to_string_pretty(&skin)
        .map_err(|e| format!("Could not serialize skin manifest: {e}"))?;
    let global_json = crate::skin_layout::global_sheet_json(skin_id);
    let bundle = write_zip_bundle(&[
        ("skin.json", skin_json.as_bytes()),
        ("global.json", global_json.as_bytes()),
        ("README.md", README_MD.as_bytes()),
    ])?;
    if let Some(parent) = output_path.parent().filter(|p| !p.as_os_str().is_empty()) {
        fs::create_dir_all(parent)
            .map_err(|e| format!("Could not create export folder {}: {e}", parent.display()))?;
    }
    fs::write(output_path, bundle)
        .map_err(|e| format!("Could not write skin bundle {}: {e}", output_path.display()))?;
    tracing::info!(skin = skin_id, path = %output_path.display(), "Exported skin bundle");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crc32_matches_standard_vector() {
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
    }

    #[test]
    fn write_zip_bundle_rejects_unsafe_entry_names() {
        for bad in ["", "../skin.json", "/abs/skin.json", r"dir\skin.json", "./skin.json"] {
            assert!(write_zip_bundle(&[(bad, b"{}")]).is_err(), "expected error for {bad:?}");
        }
    }

    #[test]
    fn export_skin_bundle_writes_valid_zip_with_manifest_global_and_readme() {
        let dir = tempfile::tempdir().unwrap();
        let out = dir.path().join("vlc-export.valorskin");
        export_skin_bundle("vlc", "", &out).unwrap();
        let bytes = fs::read(&out).unwrap();
        assert_eq!(&bytes[..4], &0x0403_4B50_u32.to_le_bytes());
        assert!(bytes.windows(9).any(|w| w == b"skin.json"));
        assert!(bytes.windows(11).any(|w| w == b"global.json"));
        assert!(bytes.windows(9).any(|w| w == b"README.md"));
        let parsed_manifest = crate::skin::ValorSkin::from_file(&out);
        assert!(
            parsed_manifest.is_ok() || bytes.windows(14).any(|w| w == b"spacing.tile\":")
        );
    }
}
