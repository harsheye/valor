use egui::{
    epaint::Mesh, text::LayoutJob, Color32, CornerRadius, FontFamily, FontId, Painter, Pos2, Rect,
    Stroke, StrokeKind, TextFormat, Ui,
};

pub mod colors {
    use egui::Color32;

    pub const BG: Color32 = Color32::from_rgb(0x0E, 0x0E, 0x0E);
    pub const CARD: Color32 = Color32::from_rgb(0x16, 0x16, 0x16);
    pub const CARD_HOVER: Color32 = Color32::from_rgb(0x1D, 0x1D, 0x1D);
    pub const BTN: Color32 = Color32::from_rgb(0x22, 0x22, 0x22);
    pub const BTN_HOVER: Color32 = Color32::from_rgb(0x2D, 0x2D, 0x2D);
    pub const BORDER: Color32 = Color32::from_rgb(0x33, 0x33, 0x33);
    pub const TEXT: Color32 = Color32::from_rgb(0xF2, 0xEF, 0xE9);
    pub const MUTED: Color32 = Color32::from_rgb(0xA9, 0xA4, 0x9A);
    pub const ACCENT: Color32 = Color32::from_rgb(0xE8, 0x88, 0x3A);
    pub const ACCENT_HOVER: Color32 = Color32::from_rgb(0xF2, 0x9A, 0x4F);
    pub const ACCENT_TEXT: Color32 = Color32::from_rgb(0x1A, 0x10, 0x05);
    pub const ACCENT_TINT_BORDER: Color32 = Color32::from_rgb(0x6D, 0x43, 0x22);
    pub const ACCENT_TINT_BG: Color32 = Color32::from_rgb(0x1D, 0x16, 0x11);
    pub const SUCCESS: Color32 = Color32::from_rgb(0x6F, 0xCF, 0x97);
    pub const WARNING: Color32 = Color32::from_rgb(0xF2, 0xB3, 0x6B);
    pub const IMDB_BG: Color32 = Color32::from_rgb(0xF5, 0xC5, 0x18);
    pub const IMDB_TEXT: Color32 = Color32::from_rgb(0x11, 0x11, 0x11);
    pub const DANGER: Color32 = Color32::from_rgb(0xE5, 0x53, 0x4B);
}

pub mod radii {
    use egui::CornerRadius;

    pub const CARD: CornerRadius = CornerRadius::same(14);
    pub const THUMB_LG: CornerRadius = CornerRadius::same(12);
    pub const THUMB: CornerRadius = CornerRadius::same(10);
    pub const ROW: CornerRadius = CornerRadius::same(10);
    pub const BTN: CornerRadius = CornerRadius::same(8);
    pub const IMDB: CornerRadius = CornerRadius::same(6);
    pub const CHIP: CornerRadius = CornerRadius::same(255);
}

pub mod metrics {
    pub const MIN_BUTTON_HEIGHT: f32 = 44.0;
    pub const FOLDER_CARD_WIDTH: f32 = 300.0;
    pub const FOLDER_MOSAIC_HEIGHT: f32 = 120.0;
    pub const VIDEO_CARD_WIDTH: f32 = 300.0;
    pub const VIDEO_THUMB_HEIGHT: f32 = 130.0;
    pub const PLAYLIST_CARD_WIDTH: f32 = 300.0;
    pub const PLAYLIST_MOSAIC_HEIGHT: f32 = 140.0;
    pub const HERO_POSTER_WIDTH: f32 = 240.0;
    pub const HERO_POSTER_HEIGHT: f32 = 360.0;
    pub const NEXT_EP_CARD_WIDTH: f32 = 300.0;
    pub const CARD_PADDING: f32 = 14.0;
    pub const SECTION_LABEL_SIZE: f32 = 12.0;
}

pub fn section_label(ui: &mut Ui, text: &str) {
    let upper = text.to_uppercase();
    let mut job = LayoutJob::default();
    job.append(
        &upper,
        0.0,
        TextFormat {
            font_id: FontId::new(metrics::SECTION_LABEL_SIZE, FontFamily::Proportional),
            color: colors::MUTED,
            extra_letter_spacing: metrics::SECTION_LABEL_SIZE * 0.08,
            ..Default::default()
        },
    );
    ui.label(job);
}

pub fn paint_focus_ring(painter: &Painter, rect: Rect, corner_radius: CornerRadius) {
    painter.rect_stroke(
        rect.expand(2.0),
        corner_radius,
        Stroke::new(2.0, colors::ACCENT),
        StrokeKind::Outside,
    );
}

pub fn paint_gradient_tile(
    painter: &Painter,
    rect: Rect,
    corner_radius: CornerRadius,
    seed: &str,
) {
    let hash = seed.bytes().fold(5381u64, |acc, b| acc.wrapping_mul(33).wrapping_add(b as u64));
    let palette: [(Color32, Color32); 6] = [
        (Color32::from_rgb(46, 31, 20), Color32::from_rgb(20, 17, 15)),
        (Color32::from_rgb(33, 39, 54), Color32::from_rgb(17, 19, 25)),
        (Color32::from_rgb(42, 28, 38), Color32::from_rgb(18, 15, 19)),
        (Color32::from_rgb(27, 44, 38), Color32::from_rgb(15, 20, 18)),
        (Color32::from_rgb(48, 36, 22), Color32::from_rgb(20, 18, 16)),
        (Color32::from_rgb(36, 33, 49), Color32::from_rgb(17, 16, 22)),
    ];
    let (top_c, bot_c) = palette[(hash as usize) % palette.len()];

    painter.rect_filled(rect, corner_radius, bot_c);
    let mut mesh = Mesh::default();
    let v0 = mesh.vertices.len() as u32;
    mesh.vertices.push(egui::epaint::Vertex {
        pos: rect.left_top(),
        uv: egui::epaint::WHITE_UV,
        color: top_c,
    });
    mesh.vertices.push(egui::epaint::Vertex {
        pos: rect.right_top(),
        uv: egui::epaint::WHITE_UV,
        color: top_c,
    });
    mesh.vertices.push(egui::epaint::Vertex {
        pos: rect.right_bottom(),
        uv: egui::epaint::WHITE_UV,
        color: Color32::from_rgba_unmultiplied(top_c.r(), top_c.g(), top_c.b(), 0),
    });
    mesh.vertices.push(egui::epaint::Vertex {
        pos: rect.left_bottom(),
        uv: egui::epaint::WHITE_UV,
        color: Color32::from_rgba_unmultiplied(top_c.r(), top_c.g(), top_c.b(), 0),
    });
    mesh.indices.extend_from_slice(&[v0, v0 + 1, v0 + 2, v0, v0 + 2, v0 + 3]);
    let prev_clip = painter.clip_rect();
    painter.with_clip_rect(rect.intersect(prev_clip)).add(egui::Shape::mesh(mesh));
    painter.rect_stroke(
        rect,
        corner_radius,
        Stroke::new(1.0, colors::BORDER),
        StrokeKind::Inside,
    );
}

pub fn paint_dashed_border(
    painter: &Painter,
    rect: Rect,
    dash_len: f32,
    gap_len: f32,
    stroke: Stroke,
) {
    let edges = [
        (rect.left_top(), rect.right_top()),
        (rect.right_top(), rect.right_bottom()),
        (rect.right_bottom(), rect.left_bottom()),
        (rect.left_bottom(), rect.left_top()),
    ];
    for (a, b) in edges {
        let delta = b - a;
        let len = delta.length();
        if len <= 0.1 {
            continue;
        }
        let dir = delta / len;
        let mut t = 0.0f32;
        while t < len {
            let end = (t + dash_len).min(len);
            painter.line_segment([a + dir * t, a + dir * end], stroke);
            t += dash_len + gap_len;
        }
    }
}

pub fn format_total_duration(total_secs: f64) -> String {
    let secs = total_secs.max(0.0).round() as u64;
    let hours = secs / 3600;
    let mins = (secs % 3600) / 60;
    if hours > 0 {
        format!("{hours}h {mins}m")
    } else if mins > 0 {
        format!("{mins}m")
    } else if secs > 0 {
        format!("{secs}s")
    } else {
        "0m".to_string()
    }
}

pub fn format_air_countdown(air_date: &str) -> String {
    if air_date.trim().is_empty() {
        return String::new();
    }
    if let Ok(parsed) = chrono::NaiveDate::parse_from_str(air_date.trim(), "%Y-%m-%d") {
        let today = chrono::Local::now().date_naive();
        let diff = (parsed - today).num_days();
        if diff > 1 {
            return format!("Airs {} · in {diff} days", parsed.format("%b %d, %Y"));
        } else if diff == 1 {
            return format!("Airs {} · tomorrow", parsed.format("%b %d, %Y"));
        } else if diff == 0 {
            return format!("Airs {} · today", parsed.format("%b %d, %Y"));
        } else {
            return format!("Aired {}", parsed.format("%b %d, %Y"));
        }
    }
    format!("Airs {}", air_date.trim())
}

pub fn clean_episode_title_fallback(file_path: &str, ep_num: u32) -> String {
    let stem = std::path::Path::new(file_path)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or(file_path);

    let after_marker = slice_after_episode_marker(stem).unwrap_or(stem);
    let stripped = strip_release_junk(after_marker);
    let cleaned = stripped
        .replace(['.', '_'], " ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .trim_matches(|c: char| c == '-' || c == '·' || c.is_whitespace())
        .to_string();

    let year_only = after_marker != stem
        && cleaned.trim_matches(['(', ')', '[', ']']).parse::<u16>()
            .is_ok_and(|year| (1900..=2099).contains(&year));
    if cleaned.is_empty() || year_only {
        format!("Episode {ep_num}")
    } else {
        cleaned
    }
}

fn slice_after_episode_marker(stem: &str) -> Option<&str> {
    let bytes = stem.as_bytes();
    let len = bytes.len();
    for i in 0..len {
        if (bytes[i] == b's' || bytes[i] == b'S') && i + 3 < len && bytes[i + 1].is_ascii_digit() {
            let mut j = i + 1;
            while j < len && bytes[j].is_ascii_digit() {
                j += 1;
            }
            if j < len && (bytes[j] == b'e' || bytes[j] == b'E') && j + 1 < len && bytes[j + 1].is_ascii_digit() {
                let mut k = j + 1;
                while k < len && bytes[k].is_ascii_digit() {
                    k += 1;
                }
                if k + 2 < len
                    && (bytes[k] == b'-' || bytes[k] == b'e' || bytes[k] == b'E')
                    && (bytes[k + 1] == b'e' || bytes[k + 1] == b'E' || bytes[k + 1].is_ascii_digit())
                {
                    let mut m = k + 1;
                    if bytes[m] == b'e' || bytes[m] == b'E' {
                        m += 1;
                    }
                    if m < len && bytes[m].is_ascii_digit() {
                        while m < len && bytes[m].is_ascii_digit() {
                            m += 1;
                        }
                        k = m;
                    }
                }
                while k < len && matches!(bytes[k], b'.' | b'_' | b' ' | b'-') {
                    k += 1;
                }
                if k < len {
                    return Some(&stem[k..]);
                }
                return Some("");
            }
        }
    }
    None
}

fn strip_release_junk(raw: &str) -> &str {
    let tokens = [
        "2160p", "1080p", "720p", "480p", "576p", "4k", "uhd", "bluray", "bdrip", "brrip",
        "web-dl", "webdl", "webrip", "web", "hdtv", "dvdrip", "remux", "hevc", "h265", "h.265",
        "x265", "x264", "h264", "h.264", "av1", "10bit", "hdr", "hdr10", "dv", "dolby", "atmos",
        "truehd", "dts", "ddp", "dd+", "dd5", "aac", "ac3", "flac", "repack", "proper", "internal",
        "multi", "dual", "hindi", "english", "eng", "4khdhub", "hdhub", "yts", "rarbg", "ettv",
        "eztv", "amzn", "nf", "dsnp", "hmax", "atvp",
    ];

    let lower = raw.to_lowercase();
    let mut earliest = raw.len();

    for pat in tokens {
        let mut search_from = 0;
        while let Some(rel_idx) = lower[search_from..].find(pat) {
            let idx = search_from + rel_idx;
            let before_ok = idx == 0
                || !lower.as_bytes()[idx - 1].is_ascii_alphanumeric();
            let after_idx = idx + pat.len();
            let after_ok = after_idx >= lower.len()
                || !lower.as_bytes()[after_idx].is_ascii_alphanumeric();
            if before_ok && after_ok && idx < earliest {
                earliest = idx;
                break;
            }
            search_from = idx + 1;
        }
    }

    if let Some(bracket) = raw.find(['[', '(']) {
        if bracket < earliest {
            earliest = bracket;
        }
    }

    &raw[..earliest]
}

pub fn paint_cover_image(
    ui: &Ui,
    tex: &egui::TextureHandle,
    rect: Rect,
    corner_radius: CornerRadius,
) {
    let tex_size = tex.size_vec2();
    let uv = if tex_size.x > 0.0 && tex_size.y > 0.0 && rect.width() > 0.0 && rect.height() > 0.0 {
        let target_ratio = rect.width() / rect.height();
        let src_ratio = tex_size.x / tex_size.y;
        if src_ratio > target_ratio {
            let uv_w = target_ratio / src_ratio;
            let margin = (1.0 - uv_w) * 0.5;
            Rect::from_min_max(Pos2::new(margin, 0.0), Pos2::new(1.0 - margin, 1.0))
        } else {
            let uv_h = src_ratio / target_ratio;
            let margin = (1.0 - uv_h) * 0.5;
            Rect::from_min_max(Pos2::new(0.0, margin), Pos2::new(1.0, 1.0 - margin))
        }
    } else {
        Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0))
    };

    egui::Image::new(egui::load::SizedTexture::from_handle(tex))
        .uv(uv)
        .corner_radius(corner_radius)
        .paint_at(ui, rect);
}

#[cfg(test)]
mod tests {
    use super::clean_episode_title_fallback;

    #[test]
    fn strips_release_group_junk_after_sxxexx() {
        let title = clean_episode_title_fallback(
            "F:\\Shows\\Trinity.S01E01.The.Boat.Comes.First.2160p.WEB-DL.x265-4kHdHub.Com.mkv",
            1,
        );
        assert_eq!(title, "The Boat Comes First");
    }

    #[test]
    fn falls_back_to_episode_number_when_no_ep_title() {
        assert_eq!(
            clean_episode_title_fallback("[MkvDrama.Org]Vigilante.S01E01.2023.1080p.DSNP.WEB-DL.DDP5.1.H264-APEX.mkv", 1),
            "Episode 1"
        );
        let title = clean_episode_title_fallback("Trinity.S01E04.1080p.WEBRip.x264.mp4", 4);
        assert_eq!(title, "Episode 4");
    }
}
