use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;
use thiserror::Error;

pub const FINGERPRINT_VERSION: u8 = 0x01;
const CHUNK_SIZE: usize = 1024 * 1024;

#[derive(Error, Debug)]
pub enum FingerprintError {
    #[error("IO error while fingerprinting: {0}")]
    Io(#[from] std::io::Error),
}

fn hash_bounded_chunk<R: Read>(
    reader: &mut R,
    max_bytes: u64,
    hasher: &mut blake3::Hasher,
) -> Result<(), std::io::Error> {
    let mut take = reader.take(max_bytes);
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = take.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(())
}

pub fn compute_fingerprint<P: AsRef<Path>>(path: P) -> Result<String, FingerprintError> {
    let mut file = File::open(path)?;
    let metadata = file.metadata()?;
    let size = metadata.len();

    let mut hasher = blake3::Hasher::new();
    hasher.update(&[FINGERPRINT_VERSION]);
    hasher.update(&size.to_le_bytes());

    hash_bounded_chunk(&mut file, CHUNK_SIZE as u64, &mut hasher)?;

    if size > (2 * CHUNK_SIZE as u64) {
        let mid_offset = (size / 2).saturating_sub((CHUNK_SIZE / 2) as u64);
        file.seek(SeekFrom::Start(mid_offset))?;
        hash_bounded_chunk(&mut file, CHUNK_SIZE as u64, &mut hasher)?;
    }

    if size > (CHUNK_SIZE as u64) {
        let seek_offset = size.saturating_sub(CHUNK_SIZE as u64);
        file.seek(SeekFrom::Start(seek_offset))?;
        hash_bounded_chunk(&mut file, CHUNK_SIZE as u64, &mut hasher)?;
    }

    Ok(hasher.finalize().to_hex().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use tempfile::NamedTempFile;

    #[test]
    fn test_fingerprint_deterministic() {
        let mut f1 = NamedTempFile::new().unwrap();
        f1.write_all(b"Hello Valor Media Player Test Content 123456")
            .unwrap();
        f1.flush().unwrap();

        let fp1 = compute_fingerprint(f1.path()).unwrap();
        let fp2 = compute_fingerprint(f1.path()).unwrap();
        assert_eq!(fp1, fp2);
        assert_eq!(fp1.len(), 64);
    }

    #[test]
    fn test_fingerprint_large_file_three_chunks() {
        let mut f1 = NamedTempFile::new().unwrap();
        let chunk = vec![0xABu8; 1024 * 1024];
        f1.write_all(&chunk).unwrap();
        f1.write_all(&chunk).unwrap();
        f1.write_all(&chunk).unwrap();
        f1.flush().unwrap();

        let fp = compute_fingerprint(f1.path()).unwrap();
        assert_eq!(fp.len(), 64);
    }
}
