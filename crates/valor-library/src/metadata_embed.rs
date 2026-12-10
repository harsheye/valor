use std::fs::{File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::Path;

const MAX_MKV_SCAN_ELEMENTS: usize = 250_000;
const MAX_TAGS_READ_BYTES: u64 = 4 * 1024 * 1024;
const MAX_MP4_MOOV_BYTES: u64 = 64 * 1024 * 1024;

const EBML_HEADER_ID: u32 = 0x1A45_DFA3;
const SEGMENT_ID: u32 = 0x1853_8067;
const CLUSTER_ID: u32 = 0x1F43_B675;
const TAGS_ID: u32 = 0x1254_C367;
const VOID_ID: u32 = 0xEC;
const TAG_ID: u32 = 0x7373;
const TARGETS_ID: u32 = 0x63C0;
const SIMPLE_TAG_ID: u32 = 0x67C8;
const TAG_NAME_ID: u32 = 0x45A3;
const TAG_STRING_ID: u32 = 0x4487;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ContainerKind {
    Mkv,
    Mp4,
}

pub fn detect_container_kind(path: &Path) -> Option<ContainerKind> {
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    match ext.as_str() {
        "mkv" | "webm" | "mka" | "mk3d" => Some(ContainerKind::Mkv),
        "mp4" | "m4v" | "mov" => Some(ContainerKind::Mp4),
        _ => None,
    }
}

pub fn read_embedded_tmdb_id(path: &Path) -> Option<u64> {
    match detect_container_kind(path)? {
        ContainerKind::Mkv => read_mkv_tmdb_id(path),
        ContainerKind::Mp4 => read_mp4_tmdb_id(path),
    }
}

pub fn embed_tmdb_id_in_file(path: &Path, tmdb_id: u64, is_tv: bool) -> Result<bool, String> {
    if tmdb_id == 0 {
        return Ok(false);
    }
    let Some(kind) = detect_container_kind(path) else {
        return Ok(false);
    };
    if read_embedded_tmdb_id(path) == Some(tmdb_id) {
        return Ok(false);
    }
    match kind {
        ContainerKind::Mkv => embed_mkv_tmdb_id(path, tmdb_id, is_tv),
        ContainerKind::Mp4 => embed_mp4_tmdb_id(path, tmdb_id, is_tv),
    }
}

fn parse_tmdb_tag_value(raw: &str) -> Option<u64> {
    let s = raw.trim();
    if let Ok(id) = s.parse::<u64>() {
        return (id > 0).then_some(id);
    }
    for prefix in ["movie/", "tv/", "tmdb://movie/", "tmdb://tv/"] {
        if let Some(rest) = s.strip_prefix(prefix) {
            let digits = rest.split(['/', '-', '?', '#']).next().unwrap_or("");
            if let Ok(id) = digits.parse::<u64>() {
                return (id > 0).then_some(id);
            }
        }
    }
    None
}


fn read_ebml_id<R: Read>(r: &mut R) -> std::io::Result<Option<(u32, usize)>> {
    let mut first = [0u8; 1];
    if r.read(&mut first)? == 0 {
        return Ok(None);
    }
    let b0 = first[0];
    if b0 == 0 {
        return Err(std::io::Error::new(std::io::ErrorKind::InvalidData, "invalid EBML ID 0x00"));
    }
    let len = b0.leading_zeros() as usize + 1;
    if len > 4 {
        return Err(std::io::Error::new(std::io::ErrorKind::InvalidData, "EBML ID > 4 bytes"));
    }
    let mut val = b0 as u32;
    if len > 1 {
        let mut rest = [0u8; 3];
        r.read_exact(&mut rest[..len - 1])?;
        for &b in &rest[..len - 1] {
            val = (val << 8) | (b as u32);
        }
    }
    Ok(Some((val, len)))
}

fn read_ebml_size<R: Read>(r: &mut R) -> std::io::Result<(u64, bool, usize)> {
    let mut first = [0u8; 1];
    r.read_exact(&mut first)?;
    let b0 = first[0];
    if b0 == 0 {
        return Err(std::io::Error::new(std::io::ErrorKind::InvalidData, "invalid EBML size 0x00"));
    }
    let len = b0.leading_zeros() as usize + 1;
    if len > 8 {
        return Err(std::io::Error::new(std::io::ErrorKind::InvalidData, "EBML size > 8 bytes"));
    }
    let mask = if len == 8 { 0 } else { 0xFFu8 >> len };
    let mut val = (b0 & mask) as u64;
    let unknown_check_max = (1u64 << (7 * len)) - 1;
    if len > 1 {
        let mut rest = [0u8; 7];
        r.read_exact(&mut rest[..len - 1])?;
        for &b in &rest[..len - 1] {
            val = (val << 8) | (b as u64);
        }
    }
    Ok((val, val == unknown_check_max, len))
}

fn encode_ebml_id(id: u32, out: &mut Vec<u8>) {
    let bytes = id.to_be_bytes();
    let start = bytes.iter().position(|&b| b != 0).unwrap_or(3);
    out.extend_from_slice(&bytes[start..]);
}

fn encode_ebml_size_auto(size: u64, out: &mut Vec<u8>) {
    for len in 1..=8 {
        let max = (1u64 << (7 * len)) - 2;
        if size <= max {
            encode_ebml_size_fixed(size, len, out).expect("len fits");
            return;
        }
    }
}

fn encode_ebml_size_fixed(size: u64, len: usize, out: &mut Vec<u8>) -> Result<(), String> {
    if !(1..=8).contains(&len) {
        return Err("invalid EBML VINT length".into());
    }
    let max = (1u64 << (7 * len)) - 2;
    if size > max {
        return Err("size overflows EBML VINT width".into());
    }
    let marker = 1u8 << (8 - len);
    let mut buf = [0u8; 8];
    let mut v = size;
    for i in (0..len).rev() {
        buf[i] = (v & 0xFF) as u8;
        v >>= 8;
    }
    buf[0] |= marker;
    out.extend_from_slice(&buf[..len]);
    Ok(())
}

fn build_ebml_element(id: u32, payload: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(12 + payload.len());
    encode_ebml_id(id, &mut out);
    encode_ebml_size_auto(payload.len() as u64, &mut out);
    out.extend_from_slice(payload);
    out
}

fn build_mkv_tags_element(tmdb_id: u64, is_tv: bool) -> Vec<u8> {
    let targets = build_ebml_element(TARGETS_ID, &[]);

    let mut st_id_payload = Vec::new();
    st_id_payload.extend_from_slice(&build_ebml_element(TAG_NAME_ID, b"TMDB"));
    st_id_payload.extend_from_slice(&build_ebml_element(TAG_STRING_ID, tmdb_id.to_string().as_bytes()));
    let st_id = build_ebml_element(SIMPLE_TAG_ID, &st_id_payload);

    let mut st_type_payload = Vec::new();
    st_type_payload.extend_from_slice(&build_ebml_element(TAG_NAME_ID, b"TMDB_TYPE"));
    st_type_payload.extend_from_slice(&build_ebml_element(
        TAG_STRING_ID,
        if is_tv { b"tv" } else { b"movie" },
    ));
    let st_type = build_ebml_element(SIMPLE_TAG_ID, &st_type_payload);

    let mut tag_payload = Vec::new();
    tag_payload.extend_from_slice(&targets);
    tag_payload.extend_from_slice(&st_id);
    tag_payload.extend_from_slice(&st_type);
    let tag_el = build_ebml_element(TAG_ID, &tag_payload);

    build_ebml_element(TAGS_ID, &tag_el)
}

fn build_mkv_void_element(total_len: usize) -> Option<Vec<u8>> {
    if total_len < 2 {
        return None;
    }
    let size_len = if total_len - 2 <= 125 {
        1
    } else if total_len - 3 <= 16_382 {
        2
    } else if total_len - 4 <= 2_097_150 {
        3
    } else {
        4
    };
    let header_len = 1 + size_len;
    if total_len < header_len {
        return None;
    }
    let payload_len = total_len - header_len;
    let mut out = Vec::with_capacity(total_len);
    out.push(VOID_ID as u8);
    encode_ebml_size_fixed(payload_len as u64, size_len, &mut out).ok()?;
    out.resize(total_len, 0);
    Some(out)
}

struct MkvSegmentLocation {
    seg_size_pos: u64,
    seg_size_len: usize,
    seg_size: u64,
    seg_unknown: bool,
    seg_data_start: u64,
    seg_end: u64,
}

fn locate_mkv_segment(file: &mut File, file_len: u64) -> std::io::Result<Option<MkvSegmentLocation>> {
    file.seek(SeekFrom::Start(0))?;
    let Some((ebml_id, _)) = read_ebml_id(file)? else {
        return Ok(None);
    };
    if ebml_id != EBML_HEADER_ID {
        return Ok(None);
    }
    let (ebml_sz, ebml_unk, _) = read_ebml_size(file)?;
    if ebml_unk || ebml_sz > 1024 * 1024 {
        return Ok(None);
    }
    file.seek(SeekFrom::Current(ebml_sz as i64))?;

    for _ in 0..8 {
        let pos = file.stream_position()?;
        if pos >= file_len {
            break;
        }
        let Some((id, _)) = read_ebml_id(file)? else {
            break;
        };
        let size_pos = file.stream_position()?;
        let (sz, unk, sz_len) = read_ebml_size(file)?;
        let data_start = file.stream_position()?;
        if id == SEGMENT_ID {
            let end = if unk {
                file_len
            } else {
                data_start.saturating_add(sz).min(file_len)
            };
            return Ok(Some(MkvSegmentLocation {
                seg_size_pos: size_pos,
                seg_size_len: sz_len,
                seg_size: sz,
                seg_unknown: unk,
                seg_data_start: data_start,
                seg_end: end,
            }));
        }
        if unk {
            break;
        }
        file.seek(SeekFrom::Start(data_start.saturating_add(sz)))?;
    }
    Ok(None)
}

fn parse_ebml_slice_elements(mut data: &[u8]) -> Vec<(u32, &[u8])> {
    let mut out = Vec::new();
    while !data.is_empty() {
        let mut cursor = std::io::Cursor::new(data);
        let Ok(Some((id, _))) = read_ebml_id(&mut cursor) else {
            break;
        };
        let Ok((sz, unk, _)) = read_ebml_size(&mut cursor) else {
            break;
        };
        if unk {
            break;
        }
        let off = cursor.position() as usize;
        let end = off.saturating_add(sz as usize);
        if end > data.len() {
            break;
        }
        out.push((id, &data[off..end]));
        data = &data[end..];
    }
    out
}

fn extract_tmdb_from_mkv_tags(tags_payload: &[u8]) -> Option<u64> {
    for (id, payload) in parse_ebml_slice_elements(tags_payload) {
        if id == TAG_ID {
            for (cid, cpayload) in parse_ebml_slice_elements(payload) {
                if cid == SIMPLE_TAG_ID {
                    if let Some(id_val) = extract_tmdb_from_simple_tag(cpayload) {
                        return Some(id_val);
                    }
                }
            }
        }
    }
    None
}

fn extract_tmdb_from_simple_tag(simple_payload: &[u8]) -> Option<u64> {
    let mut name: Option<String> = None;
    let mut val: Option<String> = None;
    let mut nested = None;
    for (id, payload) in parse_ebml_slice_elements(simple_payload) {
        match id {
            TAG_NAME_ID => name = String::from_utf8(payload.to_vec()).ok(),
            TAG_STRING_ID => val = String::from_utf8(payload.to_vec()).ok(),
            SIMPLE_TAG_ID => {
                if nested.is_none() {
                    nested = extract_tmdb_from_simple_tag(payload);
                }
            }
            _ => {}
        }
    }
    if let Some(n) = name {
        let up = n.trim().to_ascii_uppercase();
        if up == "TMDB" || up == "TMDB_ID" {
            if let Some(v) = val {
                if let Some(parsed) = parse_tmdb_tag_value(&v) {
                    return Some(parsed);
                }
            }
        }
    }
    nested
}

fn read_mkv_tmdb_id(path: &Path) -> Option<u64> {
    let mut file = File::open(path).ok()?;
    let file_len = file.metadata().ok()?.len();
    let seg = locate_mkv_segment(&mut file, file_len).ok()??;
    file.seek(SeekFrom::Start(seg.seg_data_start)).ok()?;

    for _ in 0..MAX_MKV_SCAN_ELEMENTS {
        let pos = file.stream_position().ok()?;
        if pos >= seg.seg_end {
            break;
        }
        let Some((id, _)) = read_ebml_id(&mut file).ok()? else {
            break;
        };
        let (sz, unk, _) = read_ebml_size(&mut file).ok()?;
        if unk {
            break;
        }
        let data_pos = file.stream_position().ok()?;
        let next_pos = data_pos.saturating_add(sz);
        if next_pos > seg.seg_end {
            break;
        }
        if id == TAGS_ID && sz <= MAX_TAGS_READ_BYTES {
            let mut buf = vec![0u8; sz as usize];
            file.read_exact(&mut buf).ok()?;
            if let Some(found) = extract_tmdb_from_mkv_tags(&buf) {
                return Some(found);
            }
        } else {
            let _ = id == CLUSTER_ID;
            file.seek(SeekFrom::Start(next_pos)).ok()?;
        }
    }
    None
}

fn embed_mkv_tmdb_id(path: &Path, tmdb_id: u64, is_tv: bool) -> Result<bool, String> {
    let mut file = OpenOptions::new()
        .read(true)
        .write(true)
        .open(path)
        .map_err(|e| format!("open mkv: {e}"))?;
    let file_len = file.metadata().map_err(|e| format!("meta mkv: {e}"))?.len();
    let seg = locate_mkv_segment(&mut file, file_len)
        .map_err(|e| format!("locate segment: {e}"))?
        .ok_or_else(|| "not a valid MKV/WebM EBML Segment".to_string())?;

    let tags_bytes = build_mkv_tags_element(tmdb_id, is_tv);

    file.seek(SeekFrom::Start(seg.seg_data_start))
        .map_err(|e| format!("seek seg: {e}"))?;
    let mut void_candidate: Option<(u64, usize)> = None;
    for _ in 0..MAX_MKV_SCAN_ELEMENTS {
        let elem_start = file.stream_position().map_err(|e| format!("pos: {e}"))?;
        if elem_start >= seg.seg_end {
            break;
        }
        let Ok(Some((id, _))) = read_ebml_id(&mut file) else {
            break;
        };
        let Ok((sz, unk, _)) = read_ebml_size(&mut file) else {
            break;
        };
        if unk {
            break;
        }
        let data_pos = file.stream_position().map_err(|e| format!("pos: {e}"))?;
        let next_pos = data_pos.saturating_add(sz);
        if next_pos > seg.seg_end {
            break;
        }
        let total_elem = (next_pos - elem_start) as usize;
        if id == VOID_ID && (total_elem == tags_bytes.len() || total_elem >= tags_bytes.len() + 2) {
            void_candidate = Some((elem_start, total_elem));
            break;
        }
        file.seek(SeekFrom::Start(next_pos))
            .map_err(|e| format!("seek next: {e}"))?;
    }

    if let Some((v_start, v_len)) = void_candidate {
        let rem = v_len - tags_bytes.len();
        file.seek(SeekFrom::Start(v_start))
            .map_err(|e| format!("seek void: {e}"))?;
        file.write_all(&tags_bytes)
            .map_err(|e| format!("write tags in void: {e}"))?;
        if rem > 0 {
            if let Some(void_tail) = build_mkv_void_element(rem) {
                file.write_all(&void_tail)
                    .map_err(|e| format!("write void tail: {e}"))?;
            }
        }
        file.sync_all().map_err(|e| format!("sync mkv: {e}"))?;
        return Ok(true);
    }

    if !seg.seg_unknown {
        let max_for_width = (1u64 << (7 * seg.seg_size_len)) - 2;
        let new_seg_size = seg.seg_size.saturating_add(tags_bytes.len() as u64);
        if seg.seg_end != file_len || new_seg_size > max_for_width {
            return Ok(false);
        }
        let mut encoded_seg_size = Vec::with_capacity(seg.seg_size_len);
        encode_ebml_size_fixed(new_seg_size, seg.seg_size_len, &mut encoded_seg_size)?;

        file.seek(SeekFrom::Start(seg.seg_end))
            .map_err(|e| format!("seek eof: {e}"))?;
        file.write_all(&tags_bytes)
            .map_err(|e| format!("append tags: {e}"))?;

        file.seek(SeekFrom::Start(seg.seg_size_pos))
            .map_err(|e| format!("seek seg size: {e}"))?;
        file.write_all(&encoded_seg_size)
            .map_err(|e| format!("update seg size: {e}"))?;
    } else {
        file.seek(SeekFrom::End(0))
            .map_err(|e| format!("seek eof: {e}"))?;
        file.write_all(&tags_bytes)
            .map_err(|e| format!("append tags unknown seg: {e}"))?;
    }

    file.sync_all().map_err(|e| format!("sync mkv: {e}"))?;
    Ok(true)
}


#[derive(Debug, Clone)]
struct Mp4BoxHeader {
    start: u64,
    header_len: u64,
    total_size: u64,
    kind: [u8; 4],
}

fn read_mp4_box_header(file: &mut File, limit: u64) -> std::io::Result<Option<Mp4BoxHeader>> {
    let start = file.stream_position()?;
    if start + 8 > limit {
        return Ok(None);
    }
    let mut buf = [0u8; 8];
    file.read_exact(&mut buf)?;
    let size32 = u32::from_be_bytes([buf[0], buf[1], buf[2], buf[3]]) as u64;
    let kind = [buf[4], buf[5], buf[6], buf[7]];
    let (header_len, total_size) = if size32 == 1 {
        if start + 16 > limit {
            return Ok(None);
        }
        let mut ext = [0u8; 8];
        file.read_exact(&mut ext)?;
        (16, u64::from_be_bytes(ext))
    } else if size32 == 0 {
        (8, limit - start)
    } else {
        (8, size32)
    };
    if total_size < header_len || start.saturating_add(total_size) > limit {
        return Ok(None);
    }
    Ok(Some(Mp4BoxHeader {
        start,
        header_len,
        total_size,
        kind,
    }))
}

fn iter_mp4_slice_boxes(data: &[u8]) -> Vec<([u8; 4], usize, usize)> {
    let mut out = Vec::new();
    let mut pos = 0usize;
    while pos + 8 <= data.len() {
        let size32 = u32::from_be_bytes([data[pos], data[pos + 1], data[pos + 2], data[pos + 3]]) as usize;
        let kind = [data[pos + 4], data[pos + 5], data[pos + 6], data[pos + 7]];
        let (hdr, total) = if size32 == 1 {
            if pos + 16 > data.len() {
                break;
            }
            let s64 = u64::from_be_bytes(data[pos + 8..pos + 16].try_into().unwrap()) as usize;
            (16, s64)
        } else if size32 == 0 {
            (8, data.len() - pos)
        } else {
            (8, size32)
        };
        if total < hdr || pos.saturating_add(total) > data.len() {
            break;
        }
        out.push((kind, pos + hdr, pos + total));
        pos += total;
    }
    out
}

fn parse_mp4_ilst_tmdb_id(ilst_payload: &[u8]) -> Option<u64> {
    for (kind, s, e) in iter_mp4_slice_boxes(ilst_payload) {
        if &kind == b"----" {
            let atom_body = &ilst_payload[s..e];
            let mut mean = String::new();
            let mut name = String::new();
            let mut data_val = String::new();
            for (ck, cs, ce) in iter_mp4_slice_boxes(atom_body) {
                let slice = &atom_body[cs..ce];
                if &ck == b"mean" && slice.len() >= 4 {
                    mean = String::from_utf8_lossy(&slice[4..]).to_string();
                } else if &ck == b"name" && slice.len() >= 4 {
                    name = String::from_utf8_lossy(&slice[4..]).to_string();
                } else if &ck == b"data" && slice.len() >= 8 {
                    data_val = String::from_utf8_lossy(&slice[8..]).to_string();
                }
            }
            if (mean.eq_ignore_ascii_case("com.valor") || mean.eq_ignore_ascii_case("com.apple.iTunes"))
                && (name.eq_ignore_ascii_case("TMDB") || name.eq_ignore_ascii_case("TMDB_ID"))
            {
                if let Some(parsed) = parse_tmdb_tag_value(&data_val) {
                    return Some(parsed);
                }
            }
        }
    }
    None
}

fn read_mp4_tmdb_id(path: &Path) -> Option<u64> {
    let mut file = File::open(path).ok()?;
    let file_len = file.metadata().ok()?.len();
    file.seek(SeekFrom::Start(0)).ok()?;

    let mut pos = 0u64;
    while pos < file_len {
        file.seek(SeekFrom::Start(pos)).ok()?;
        let Some(b) = read_mp4_box_header(&mut file, file_len).ok()? else {
            break;
        };
        if &b.kind == b"moov" {
            let payload_len = b.total_size - b.header_len;
            if payload_len > MAX_MP4_MOOV_BYTES {
                return None;
            }
            let mut moov = vec![0u8; payload_len as usize];
            file.read_exact(&mut moov).ok()?;
            for (uk, us, ue) in iter_mp4_slice_boxes(&moov) {
                if &uk == b"udta" {
                    let udta = &moov[us..ue];
                    for (mk, ms, me) in iter_mp4_slice_boxes(udta) {
                        if &mk == b"meta" && me - ms >= 4 {
                            let meta_body = &udta[ms + 4..me];
                            for (ik, is, ie) in iter_mp4_slice_boxes(meta_body) {
                                if &ik == b"ilst" {
                                    if let Some(id) = parse_mp4_ilst_tmdb_id(&meta_body[is..ie]) {
                                        return Some(id);
                                    }
                                }
                            }
                        }
                    }
                }
            }
            return None;
        }
        pos = b.start + b.total_size;
    }
    None
}

fn make_mp4_box(kind: &[u8; 4], payload: &[u8]) -> Vec<u8> {
    let total = (8 + payload.len()) as u32;
    let mut out = Vec::with_capacity(8 + payload.len());
    out.extend_from_slice(&total.to_be_bytes());
    out.extend_from_slice(kind);
    out.extend_from_slice(payload);
    out
}

fn make_mp4_tmdb_freeform_atom(key: &str, val: &str) -> Vec<u8> {
    let mut mean_payload = vec![0u8; 4];
    mean_payload.extend_from_slice(b"com.valor");
    let mean_box = make_mp4_box(b"mean", &mean_payload);

    let mut name_payload = vec![0u8; 4];
    name_payload.extend_from_slice(key.as_bytes());
    let name_box = make_mp4_box(b"name", &name_payload);

    let mut data_payload = Vec::with_capacity(8 + val.len());
    data_payload.extend_from_slice(&1u32.to_be_bytes());
    data_payload.extend_from_slice(&0u32.to_be_bytes());
    data_payload.extend_from_slice(val.as_bytes());
    let data_box = make_mp4_box(b"data", &data_payload);

    let mut inner = Vec::new();
    inner.extend_from_slice(&mean_box);
    inner.extend_from_slice(&name_box);
    inner.extend_from_slice(&data_box);
    make_mp4_box(b"----", &inner)
}

fn make_mp4_hdlr_mdir() -> Vec<u8> {
    let mut payload = vec![0u8; 25];
    payload[8..12].copy_from_slice(b"mdir");
    payload[12..16].copy_from_slice(b"appl");
    make_mp4_box(b"hdlr", &payload)
}

fn rebuild_moov_with_tmdb(moov_payload: &[u8], tmdb_id: u64, is_tv: bool) -> Vec<u8> {
    let tmdb_atom = make_mp4_tmdb_freeform_atom("TMDB", &tmdb_id.to_string());
    let type_atom = make_mp4_tmdb_freeform_atom("TMDB_TYPE", if is_tv { "tv" } else { "movie" });

    let mut ilst_atoms = Vec::new();
    ilst_atoms.extend_from_slice(&tmdb_atom);
    ilst_atoms.extend_from_slice(&type_atom);

    let mut new_moov_children = Vec::with_capacity(moov_payload.len() + ilst_atoms.len() + 64);
    let mut found_udta = false;

    for (uk, us, ue) in iter_mp4_slice_boxes(moov_payload) {
        if &uk == b"udta" && !found_udta {
            found_udta = true;
            let udta_slice = &moov_payload[us..ue];
            let mut new_udta_children = Vec::with_capacity(udta_slice.len() + ilst_atoms.len() + 48);
            let mut found_meta = false;

            for (mk, ms, me) in iter_mp4_slice_boxes(udta_slice) {
                if &mk == b"meta" && !found_meta && me - ms >= 4 {
                    found_meta = true;
                    let meta_body = &udta_slice[ms + 4..me];
                    let mut new_meta_children = Vec::with_capacity(meta_body.len() + ilst_atoms.len() + 24);
                    new_meta_children.extend_from_slice(&udta_slice[ms..ms + 4]);
                    let mut found_ilst = false;

                    for (ik, is, ie) in iter_mp4_slice_boxes(meta_body) {
                        if &ik == b"ilst" && !found_ilst {
                            found_ilst = true;
                            let mut ilst_body = meta_body[is..ie].to_vec();
                            ilst_body.extend_from_slice(&ilst_atoms);
                            new_meta_children.extend_from_slice(&make_mp4_box(b"ilst", &ilst_body));
                        } else {
                            let hdr_start = is - 8;
                            new_meta_children.extend_from_slice(&meta_body[hdr_start..ie]);
                        }
                    }
                    if !found_ilst {
                        new_meta_children.extend_from_slice(&make_mp4_box(b"ilst", &ilst_atoms));
                    }
                    new_udta_children.extend_from_slice(&make_mp4_box(b"meta", &new_meta_children));
                } else {
                    new_udta_children.extend_from_slice(&udta_slice[ms - 8..me]);
                }
            }
            if !found_meta {
                let mut meta_payload = vec![0u8; 4];
                meta_payload.extend_from_slice(&make_mp4_hdlr_mdir());
                meta_payload.extend_from_slice(&make_mp4_box(b"ilst", &ilst_atoms));
                new_udta_children.extend_from_slice(&make_mp4_box(b"meta", &meta_payload));
            }
            new_moov_children.extend_from_slice(&make_mp4_box(b"udta", &new_moov_children_slice(&new_udta_children)));
        } else {
            new_moov_children.extend_from_slice(&moov_payload[us - 8..ue]);
        }
    }

    if !found_udta {
        let mut meta_payload = vec![0u8; 4];
        meta_payload.extend_from_slice(&make_mp4_hdlr_mdir());
        meta_payload.extend_from_slice(&make_mp4_box(b"ilst", &ilst_atoms));
        let meta_box = make_mp4_box(b"meta", &meta_payload);
        let udta_box = make_mp4_box(b"udta", &meta_box);
        new_moov_children.extend_from_slice(&udta_box);
    }

    make_mp4_box(b"moov", &new_moov_children)
}

fn new_moov_children_slice(buf: &[u8]) -> &[u8] {
    buf
}

fn embed_mp4_tmdb_id(path: &Path, tmdb_id: u64, is_tv: bool) -> Result<bool, String> {
    let mut file = OpenOptions::new()
        .read(true)
        .write(true)
        .open(path)
        .map_err(|e| format!("open mp4: {e}"))?;
    let file_len = file.metadata().map_err(|e| format!("meta mp4: {e}"))?.len();
    let mut boxes = Vec::new();
    let mut pos = 0u64;
    while pos < file_len {
        file.seek(SeekFrom::Start(pos))
            .map_err(|e| format!("seek mp4: {e}"))?;
        let Ok(Some(b)) = read_mp4_box_header(&mut file, file_len) else {
            break;
        };
        let next = b.start + b.total_size;
        boxes.push(b);
        pos = next;
    }

    let Some(moov_idx) = boxes.iter().position(|b| &b.kind == b"moov") else {
        return Ok(false);
    };
    let moov = boxes[moov_idx].clone();
    let payload_len = moov.total_size - moov.header_len;
    if payload_len > MAX_MP4_MOOV_BYTES {
        return Ok(false);
    }

    file.seek(SeekFrom::Start(moov.start + moov.header_len))
        .map_err(|e| format!("seek moov payload: {e}"))?;
    let mut moov_payload = vec![0u8; payload_len as usize];
    file.read_exact(&mut moov_payload)
        .map_err(|e| format!("read moov: {e}"))?;

    let new_moov = rebuild_moov_with_tmdb(&moov_payload, tmdb_id, is_tv);
    let delta = new_moov.len() as i64 - moov.total_size as i64;

    let moov_at_tail = boxes[moov_idx + 1..]
        .iter()
        .all(|b| &b.kind == b"free" || &b.kind == b"skip");
    if moov_at_tail {
        file.seek(SeekFrom::Start(moov.start))
            .map_err(|e| format!("seek moov write: {e}"))?;
        file.write_all(&new_moov)
            .map_err(|e| format!("write moov: {e}"))?;
        file.set_len(moov.start + new_moov.len() as u64)
            .map_err(|e| format!("truncate mp4: {e}"))?;
        file.sync_all().map_err(|e| format!("sync mp4: {e}"))?;
        return Ok(true);
    }

    if let Some(next_box) = boxes.get(moov_idx + 1) {
        if (&next_box.kind == b"free" || &next_box.kind == b"skip")
            && delta >= 0
            && (next_box.total_size as usize) >= (delta as usize + 8)
        {
            let rem_free = next_box.total_size - delta as u64;
            let mut free_hdr = [0u8; 8];
            free_hdr[0..4].copy_from_slice(&(rem_free as u32).to_be_bytes());
            free_hdr[4..8].copy_from_slice(b"free");

            file.seek(SeekFrom::Start(moov.start))
                .map_err(|e| format!("seek moov+free: {e}"))?;
            file.write_all(&new_moov)
                .map_err(|e| format!("write moov into free: {e}"))?;
            file.write_all(&free_hdr)
                .map_err(|e| format!("write resized free: {e}"))?;
            file.sync_all().map_err(|e| format!("sync mp4: {e}"))?;
            return Ok(true);
        }
    }

    Ok(false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn make_synthetic_mkv(with_leading_void: usize) -> Vec<u8> {
        let ebml_hdr = build_ebml_element(EBML_HEADER_ID, &[0x42, 0x86, 0x81, 0x01]);
        let mut seg_body = Vec::new();
        if with_leading_void >= 2 {
            seg_body.extend_from_slice(&build_mkv_void_element(with_leading_void).unwrap());
        }
        seg_body.extend_from_slice(&build_ebml_element(CLUSTER_ID, &[0xE7, 0x81, 0x01, 0xAA, 0xBB]));

        let mut file_bytes = Vec::new();
        file_bytes.extend_from_slice(&ebml_hdr);
        encode_ebml_id(SEGMENT_ID, &mut file_bytes);
        encode_ebml_size_fixed(seg_body.len() as u64, 8, &mut file_bytes).unwrap();
        file_bytes.extend_from_slice(&seg_body);
        file_bytes
    }

    #[test]
    fn mkv_embed_and_read_back_in_eof_append_and_idempotent() {
        let tmp = tempfile::Builder::new().suffix(".mkv").tempfile().unwrap();
        fs_write(tmp.path(), &make_synthetic_mkv(0));
        assert_eq!(read_embedded_tmdb_id(tmp.path()), None);

        let modified = embed_tmdb_id_in_file(tmp.path(), 550, false).unwrap();
        assert!(modified);
        assert_eq!(read_embedded_tmdb_id(tmp.path()), Some(550));

        let modified_again = embed_tmdb_id_in_file(tmp.path(), 550, false).unwrap();
        assert!(!modified_again);
    }

    #[test]
    fn mkv_embeds_into_leading_void_without_growing_file() {
        let tmp = tempfile::Builder::new().suffix(".mkv").tempfile().unwrap();
        let data = make_synthetic_mkv(256);
        let orig_len = data.len() as u64;
        fs_write(tmp.path(), &data);

        let modified = embed_tmdb_id_in_file(tmp.path(), 1396, true).unwrap();
        assert!(modified);
        assert_eq!(std::fs::metadata(tmp.path()).unwrap().len(), orig_len);
        assert_eq!(read_embedded_tmdb_id(tmp.path()), Some(1396));
    }

    #[test]
    fn mp4_embed_and_read_back_trailing_moov() {
        let tmp = tempfile::Builder::new().suffix(".mp4").tempfile().unwrap();
        let mut mp4 = Vec::new();
        mp4.extend_from_slice(&make_mp4_box(b"ftyp", b"isom\x00\x00\x02\x00isommp41"));
        mp4.extend_from_slice(&make_mp4_box(b"mdat", &[0x11; 64]));
        mp4.extend_from_slice(&make_mp4_box(b"moov", &make_mp4_box(b"mvhd", &[0u8; 32])));
        fs_write(tmp.path(), &mp4);

        assert_eq!(read_embedded_tmdb_id(tmp.path()), None);
        assert!(embed_tmdb_id_in_file(tmp.path(), 27205, false).unwrap());
        assert_eq!(read_embedded_tmdb_id(tmp.path()), Some(27205));
        assert!(!embed_tmdb_id_in_file(tmp.path(), 27205, false).unwrap());
    }

    #[test]
    fn mp4_embeds_into_free_padding_keeping_mdat_offset() {
        let tmp = tempfile::Builder::new().suffix(".mp4").tempfile().unwrap();
        let ftyp = make_mp4_box(b"ftyp", b"isom\x00\x00\x02\x00isommp41");
        let moov = make_mp4_box(b"moov", &make_mp4_box(b"mvhd", &[0u8; 32]));
        let free = make_mp4_box(b"free", &[0u8; 512]);
        let mdat = make_mp4_box(b"mdat", &[0xAB; 64]);
        let mdat_expected_offset = ftyp.len() + moov.len() + free.len();

        let mut mp4 = Vec::new();
        mp4.extend_from_slice(&ftyp);
        mp4.extend_from_slice(&moov);
        mp4.extend_from_slice(&free);
        mp4.extend_from_slice(&mdat);
        fs_write(tmp.path(), &mp4);

        assert!(embed_tmdb_id_in_file(tmp.path(), 603, false).unwrap());
        assert_eq!(read_embedded_tmdb_id(tmp.path()), Some(603));
        assert_eq!(std::fs::metadata(tmp.path()).unwrap().len(), mp4.len() as u64);
        let out = std::fs::read(tmp.path()).unwrap();
        assert_eq!(&out[mdat_expected_offset + 4..mdat_expected_offset + 8], b"mdat");
    }

    fn fs_write(path: &Path, data: &[u8]) {
        let mut f = File::create(path).unwrap();
        f.write_all(data).unwrap();
        f.sync_all().unwrap();
    }
}
