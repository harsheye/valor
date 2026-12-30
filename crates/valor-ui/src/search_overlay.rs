use crate::shell::ShellAction;
use crate::shell_state::{NavItem, ShellState};
use crate::shell_tokens::ShellTokens;
use crate::texture_cache::LruTextureCache;
use crate::view_models::{classify_media_item, MediaCategory, SeriesCardViewModel};
use egui::{
    pos2, vec2, Align2, Color32, CornerRadius, CursorIcon, FontFamily, FontId, Frame, Key,
    Pos2, Rect, RichText, Sense, Shape, Stroke, StrokeKind, Ui,
};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use valor_core::models::{HistoryEntry, MediaItem, PlaybackPosition};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SearchFilterTab {
    All,
    Series,
    Movies,
    Videos,
    Music,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedQuery {
    pub raw: String,
    pub season: Option<u32>,
    pub episode: Option<u32>,
    pub standalone_num: Option<u32>,
    pub words: Vec<String>,
    pub has_episode_intent: bool,
}

pub fn parse_search_query(raw: &str) -> ParsedQuery {
    let trimmed = raw.trim();
    let lower = trimmed.to_ascii_lowercase();
    let tokens: Vec<&str> = lower.split_whitespace().collect();

    let mut season: Option<u32> = None;
    let mut episode: Option<u32> = None;
    let mut standalone_num: Option<u32> = None;
    let mut raw_words: Vec<String> = Vec::new();
    let mut i = 0usize;

    while i < tokens.len() {
        let tok = tokens[i];
        if let Some((s, e)) = parse_se_token(tok) {
            season = Some(s);
            episode = Some(e);
            i += 1;
            continue;
        }
        if let Some(s) = parse_prefix_num(tok, "season").or_else(|| parse_short_s(tok)) {
            season = Some(s);
            i += 1;
            continue;
        }
        if let Some(e) = parse_prefix_num(tok, "episode").or_else(|| parse_prefix_num(tok, "ep")) {
            episode = Some(e);
            i += 1;
            continue;
        }
        if (tok == "ep" || tok == "episode") && i + 1 < tokens.len() {
            if let Ok(e) = tokens[i + 1].parse::<u32>() {
                episode = Some(e);
                i += 2;
                continue;
            }
        }
        if tok == "season" && i + 1 < tokens.len() {
            if let Ok(s) = tokens[i + 1].parse::<u32>() {
                season = Some(s);
                i += 2;
                continue;
            }
        }
        if let Ok(num) = tok.parse::<u32>() {
            standalone_num = Some(num);
            raw_words.push(tok.to_string());
            i += 1;
            continue;
        }
        raw_words.push(tok.to_string());
        i += 1;
    }

    let words = if raw_words.len() > 1 {
        let filtered: Vec<String> = raw_words
            .iter()
            .filter(|w| w.as_str() != "the")
            .cloned()
            .collect();
        if filtered.is_empty() {
            raw_words
        } else {
            filtered
        }
    } else {
        raw_words
    };

    let has_episode_intent = season.is_some() || episode.is_some() || standalone_num.is_some();
    ParsedQuery {
        raw: trimmed.to_string(),
        season,
        episode,
        standalone_num,
        words,
        has_episode_intent,
    }
}

fn parse_se_token(tok: &str) -> Option<(u32, u32)> {
    if let Some(rest) = tok.strip_prefix('s') {
        if let Some((s_str, e_str)) = rest.split_once('e') {
            if !s_str.is_empty() && !e_str.is_empty() {
                if let (Ok(s), Ok(e)) = (s_str.parse::<u32>(), e_str.parse::<u32>()) {
                    return Some((s, e));
                }
            }
        }
    }
    if let Some((s_str, e_str)) = tok.split_once('x') {
        if !s_str.is_empty() && !e_str.is_empty() {
            if let (Ok(s), Ok(e)) = (s_str.parse::<u32>(), e_str.parse::<u32>()) {
                return Some((s, e));
            }
        }
    }
    None
}

fn parse_short_s(tok: &str) -> Option<u32> {
    let rest = tok.strip_prefix('s')?;
    if rest.is_empty() || !rest.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    rest.parse::<u32>().ok()
}

fn parse_prefix_num(tok: &str, prefix: &str) -> Option<u32> {
    let rest = tok.strip_prefix(prefix)?;
    if rest.is_empty() || !rest.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    rest.parse::<u32>().ok()
}

pub fn word_start_matches(title: &str, words: &[String]) -> Option<Vec<(usize, usize)>> {
    if words.is_empty() {
        return Some(Vec::new());
    }
    let lower = title.to_ascii_lowercase();
    let mut word_spans: Vec<(usize, &str)> = Vec::new();
    let mut start: Option<usize> = None;
    for (idx, ch) in lower.char_indices() {
        if ch.is_alphanumeric() {
            if start.is_none() {
                start = Some(idx);
            }
        } else if let Some(s) = start.take() {
            word_spans.push((s, &lower[s..idx]));
        }
    }
    if let Some(s) = start {
        word_spans.push((s, &lower[s..]));
    }

    let mut highlights = Vec::new();
    for qw in words {
        let mut matched_span = None;
        for (byte_start, w) in &word_spans {
            if w.starts_with(qw.as_str()) {
                matched_span = Some((*byte_start, *byte_start + qw.len()));
                break;
            }
        }
        let span = matched_span?;
        highlights.push(span);
    }
    Some(merge_ranges(highlights))
}

pub fn substring_matches(title: &str, words: &[String]) -> Option<Vec<(usize, usize)>> {
    if words.is_empty() {
        return Some(Vec::new());
    }
    let lower = title.to_ascii_lowercase();
    let mut highlights = Vec::new();
    for qw in words {
        let idx = lower.find(qw.as_str())?;
        highlights.push((idx, idx + qw.len()));
    }
    Some(merge_ranges(highlights))
}

fn merge_ranges(mut ranges: Vec<(usize, usize)>) -> Vec<(usize, usize)> {
    if ranges.is_empty() {
        return ranges;
    }
    ranges.sort_by_key(|r| r.0);
    let mut merged = vec![ranges[0]];
    for r in ranges.into_iter().skip(1) {
        let last = merged.last_mut().unwrap();
        if r.0 <= last.1 {
            last.1 = last.1.max(r.1);
        } else {
            merged.push(r);
        }
    }
    merged
}

#[derive(Debug, Clone)]
pub struct MatchedEpisode<'a> {
    pub item: &'a MediaItem,
    pub season: u32,
    pub episode: u32,
    pub highlights: Vec<(usize, usize)>,
}

#[derive(Debug, Clone)]
pub struct MatchedSeries<'a> {
    pub card: &'a SeriesCardViewModel,
    pub title_highlights: Vec<(usize, usize)>,
    pub episodes: Vec<MatchedEpisode<'a>>,
    pub matched_by_episode: bool,
}

#[derive(Debug, Clone)]
pub struct MatchedItem<'a> {
    pub item: &'a MediaItem,
    pub highlights: Vec<(usize, usize)>,
}

#[derive(Debug)]
pub struct SearchResults<'a> {
    pub parsed: ParsedQuery,
    pub series: Vec<MatchedSeries<'a>>,
    pub movies: Vec<MatchedItem<'a>>,
    pub videos: Vec<MatchedItem<'a>>,
    pub used_fallback: bool,
}

pub fn execute_tree_search<'a>(
    raw_query: &str,
    series_list: &'a [SeriesCardViewModel],
    dedup_items: &'a [MediaItem],
) -> SearchResults<'a> {
    let parsed = parse_search_query(raw_query);
    let mut res = run_search_pass(&parsed, series_list, dedup_items, false);
    if res.series.is_empty() && res.movies.is_empty() && res.videos.is_empty() && !parsed.words.is_empty() {
        res = run_search_pass(&parsed, series_list, dedup_items, true);
        res.used_fallback = true;
    }
    res
}

fn run_search_pass<'a>(
    parsed: &ParsedQuery,
    series_list: &'a [SeriesCardViewModel],
    dedup_items: &'a [MediaItem],
    substring_fallback: bool,
) -> SearchResults<'a> {
    let match_fn = if substring_fallback {
        substring_matches
    } else {
        word_start_matches
    };

    let non_num_words: Vec<String> = parsed
        .words
        .iter()
        .filter(|w| w.parse::<u32>().is_err())
        .cloned()
        .collect();

    let mut matched_series = Vec::new();
    for sc in series_list {
        let title_hit_full = if !parsed.words.is_empty() {
            match_fn(&sc.title, &parsed.words)
        } else {
            None
        };
        let title_hit_non_num = if !non_num_words.is_empty() {
            match_fn(&sc.title, &non_num_words)
        } else {
            None
        };

        let mut eps = Vec::new();
        let mut any_ep_title_hit = false;

        for ep in &sc.episodes {
            let s_num = ep.season_number.unwrap_or(1);
            let e_num = ep.episode_number.unwrap_or(0);

            if let Some(target_s) = parsed.season {
                if s_num != target_s {
                    continue;
                }
            }
            if let Some(target_e) = parsed.episode {
                if e_num != target_e {
                    continue;
                }
            }

            if parsed.season.is_some() || parsed.episode.is_some() {
                let series_ok = non_num_words.is_empty() || title_hit_non_num.is_some();
                let ep_hl = if !non_num_words.is_empty() && title_hit_non_num.is_none() {
                    match_fn(&ep.title, &non_num_words)
                } else {
                    Some(Vec::new())
                };
                if series_ok || ep_hl.is_some() {
                    eps.push(MatchedEpisode {
                        item: ep,
                        season: s_num,
                        episode: e_num,
                        highlights: ep_hl.unwrap_or_default(),
                    });
                }
                continue;
            }

            if let Some(num) = parsed.standalone_num {
                let num_matches_ep = e_num == num;
                let num_matches_series_title = title_hit_full.is_some();
                let series_matches_words =
                    non_num_words.is_empty() || title_hit_non_num.is_some();

                if non_num_words.is_empty() {
                    if num_matches_ep || num_matches_series_title {
                        eps.push(MatchedEpisode {
                            item: ep,
                            season: s_num,
                            episode: e_num,
                            highlights: Vec::new(),
                        });
                    }
                } else if series_matches_words && (num_matches_ep || num_matches_series_title) {
                    eps.push(MatchedEpisode {
                        item: ep,
                        season: s_num,
                        episode: e_num,
                        highlights: Vec::new(),
                    });
                } else if let Some(ep_hl) = match_fn(&ep.title, &parsed.words) {
                    any_ep_title_hit = true;
                    eps.push(MatchedEpisode {
                        item: ep,
                        season: s_num,
                        episode: e_num,
                        highlights: ep_hl,
                    });
                }
                continue;
            }

            if title_hit_full.is_some() {
                eps.push(MatchedEpisode {
                    item: ep,
                    season: s_num,
                    episode: e_num,
                    highlights: Vec::new(),
                });
            } else if let Some(ep_hl) = match_fn(&ep.title, &parsed.words) {
                any_ep_title_hit = true;
                eps.push(MatchedEpisode {
                    item: ep,
                    season: s_num,
                    episode: e_num,
                    highlights: ep_hl,
                });
            }
        }

        eps.sort_by_key(|e| (e.season, e.episode));

        let include_series = if parsed.has_episode_intent {
            !eps.is_empty()
        } else {
            title_hit_full.is_some() || !eps.is_empty()
        };

        if include_series {
            let hl = title_hit_full
                .or(title_hit_non_num)
                .unwrap_or_default();
            let matched_by_episode = parsed.has_episode_intent || any_ep_title_hit;
            matched_series.push(MatchedSeries {
                card: sc,
                title_highlights: hl,
                episodes: eps,
                matched_by_episode,
            });
        }
    }

    let mut matched_movies = Vec::new();
    let mut matched_videos = Vec::new();
    if parsed.season.is_none() && parsed.episode.is_none() && !parsed.words.is_empty() {
        for it in dedup_items {
            let cat = classify_media_item(it);
            if cat == MediaCategory::Series {
                continue;
            }
            if let Some(hl) = match_fn(&it.title, &parsed.words).or_else(|| {
                let name = std::path::Path::new(&it.file_path).file_stem()?.to_str()?;
                match_fn(name, &parsed.words).map(|_| Vec::new())
            }) {
                let entry = MatchedItem {
                    item: it,
                    highlights: hl,
                };
                if cat == MediaCategory::Movie {
                    matched_movies.push(entry);
                } else {
                    matched_videos.push(entry);
                }
            }
        }
    }

    SearchResults {
        parsed: parsed.clone(),
        series: matched_series,
        movies: matched_movies,
        videos: matched_videos,
        used_fallback: false,
    }
}

#[derive(Clone)]
enum FlatRowKind {
    Featured { file_path: String, start_secs: f64 },
    Series {
        series_id: String,
    },
    Episode {
        file_path: String,
    },
    Movie {
        file_path: String,
    },
    Video {
        file_path: String,
    },
}

fn build_highlighted_job(
    text: &str,
    highlights: &[(usize, usize)],
    font: FontId,
    base_col: Color32,
    accent_col: Color32,
) -> egui::text::LayoutJob {
    let mut job = egui::text::LayoutJob::default();
    let mut cursor = 0usize;
    for &(s, e) in highlights {
        let s = s.min(text.len());
        let e = e.min(text.len());
        if s > cursor && text.is_char_boundary(cursor) && text.is_char_boundary(s) {
            job.append(
                &text[cursor..s],
                0.0,
                egui::TextFormat::simple(font.clone(), base_col),
            );
        }
        if e > s && text.is_char_boundary(s) && text.is_char_boundary(e) {
            job.append(
                &text[s..e],
                0.0,
                egui::TextFormat::simple(font.clone(), accent_col),
            );
        }
        cursor = e.max(cursor);
    }
    if cursor < text.len() && text.is_char_boundary(cursor) {
        job.append(
            &text[cursor..],
            0.0,
            egui::TextFormat::simple(font, base_col),
        );
    }
    job
}

fn letter_badge_color(title: &str) -> Color32 {
    const PALETTE: [Color32; 6] = [
        Color32::from_rgb(0x2E, 0x45, 0x9E),
        Color32::from_rgb(0x8A, 0x4B, 0x1E),
        Color32::from_rgb(0x6D, 0x28, 0x9E),
        Color32::from_rgb(0x7E, 0x1D, 0x3F),
        Color32::from_rgb(0x16, 0x7A, 0x3D),
        Color32::from_rgb(0x0E, 0x6A, 0x7A),
    ];
    let hash = title
        .bytes()
        .fold(0usize, |acc, b| acc.wrapping_mul(31).wrapping_add(b as usize));
    PALETTE[hash % PALETTE.len()]
}

/// Exact palette from the reference mock: deep-red signal on near-black
/// panels. These override the skin accent inside the search modal only so
/// it matches the reference pixel-for-pixel regardless of the active skin.
pub const RED: Color32 = Color32::from_rgb(0xE9, 0x06, 0x24);
pub const RED_BRIGHT: Color32 = Color32::from_rgb(0xFF, 0x0C, 0x2B);
pub const RED_DARK: Color32 = Color32::from_rgb(0xB8, 0x04, 0x1C);
pub const PANEL_BG: Color32 = Color32::from_rgb(0x14, 0x14, 0x17);
pub const PANEL_STROKE: Color32 = Color32::from_rgb(0x2E, 0x2B, 0x30);
pub const FIELD_BG: Color32 = Color32::from_rgb(0x16, 0x15, 0x17);
pub const ROW_BG: Color32 = Color32::from_rgb(0x17, 0x16, 0x18);
pub const ROW_STROKE: Color32 = Color32::from_rgb(0x2A, 0x28, 0x2D);
pub const CHIP_BG: Color32 = Color32::from_rgb(0x1C, 0x1B, 0x1E);
pub const CHIP_STROKE: Color32 = Color32::from_rgb(0x33, 0x31, 0x35);
pub fn sel_bg() -> Color32 { Color32::from_rgba_unmultiplied(0xE9, 0x06, 0x24, 30) }
pub const HOVER_BG: Color32 = Color32::from_rgb(0x1E, 0x1D, 0x21);
pub const TRACK: Color32 = Color32::from_rgb(0x2C, 0x2A, 0x2E);
pub const SUCCESS_GREEN: Color32 = Color32::from_rgb(0x3D, 0xC8, 0x71);
pub fn backdrop() -> Color32 { Color32::from_rgba_unmultiplied(10, 2, 4, 214) }

const F_INPUT: f32 = 14.0;
const F_ROW: f32 = 13.0;
const F_META: f32 = 11.0;
const F_CHIP: f32 = 11.5;
const F_SECTION: f32 = 11.0;
const F_FOOT: f32 = 11.0;
const F_EP: f32 = 12.0;

fn semi_bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("OutfitSemiBold".into()))
}
fn medium(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("OutfitMedium".into()))
}
fn regular(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("OutfitRegular".into()))
}

fn fmt_watched_meta(watched: usize, total: usize) -> String {
    format!("{watched}/{total} watched · {total} eps")
}

/// Wide 16:9 backdrop thumb. Uses the real extracted thumbnail when one is
/// ready; falls back to a darkened letter tile so rows never look empty.
fn paint_thumb(
    ui: &Ui,
    state: &ShellState,
    key: Option<&str>,
    rect: Rect,
    fingerprint: &str,
    title: &str,
    textures: &mut LruTextureCache,
) {
    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same(8), Color32::from_rgb(0x0E, 0x0D, 0x10));
    if matches!(state.settings.skin_id.as_str(), "netflix" | "vlc") {
        if let Some(tex) = crate::showcase::art(ui, state, textures, fingerprint, key, false) {
            crate::design_tokens::paint_cover_image(ui, &tex, rect, CornerRadius::same(8));
            let info = crate::title_art::info(state, fingerprint, key);
            let logo = crate::title_art::logo(ui.ctx(), state, textures, info);
            crate::title_art::paint(painter, rect, Some(&tex), logo.as_ref(), "", 0.);
            return;
        }
    }
    let path = crate::media_pages::thumbnail_path(fingerprint);
    let tex = textures.get_or_request(ui.ctx(), fingerprint, path.as_ref());
    if let Some(tex) = tex {
        egui::Image::new(egui::load::SizedTexture::from_handle(tex))
            .corner_radius(8.0)
            .paint_at(ui, rect);
    } else {
        let base = letter_badge_color(title);
        let dim = Color32::from_rgb(
            (base.r() as f32 * 0.45) as u8,
            (base.g() as f32 * 0.45) as u8,
            (base.b() as f32 * 0.45) as u8,
        );
        painter.rect_filled(rect.shrink(1.0), CornerRadius::same(7), dim);
        let letter = title
            .chars()
            .find(|c| c.is_alphanumeric())
            .unwrap_or('•')
            .to_ascii_uppercase()
            .to_string();
        painter.text(
            rect.center(),
            Align2::CENTER_CENTER,
            &letter,
            semi_bold(22.0),
            Color32::from_white_alpha(150),
        );
    }
    painter.rect_stroke(
        rect,
        CornerRadius::same(8),
        Stroke::new(1.0, Color32::from_white_alpha(18)),
        StrokeKind::Inside,
    );
}

/// Row chevron rotated -90° (closed) / 0° (open), drawn as a polyline so it
/// renders identically in every font setup.
fn paint_chevron(painter: &egui::Painter, center: Pos2, open: bool, color: Color32) {
    let pts: Vec<Pos2> = if open {
        vec![
            center + vec2(-5.0, -2.5),
            center + vec2(0.0, 2.5),
            center + vec2(5.0, -2.5),
        ]
    } else {
        vec![
            center + vec2(-2.5, -5.0),
            center + vec2(2.5, 0.0),
            center + vec2(-2.5, 5.0),
        ]
    };
    painter.add(Shape::line(pts, Stroke::new(1.8, color)));
}

/// Selected row: red border + soft red wash, like the mock's active state.
fn row_paint(painter: &egui::Painter, rect: Rect, is_sel: bool, hovered: bool, t: &ShellTokens) {
    if t.skin.id == "vlc" {
        if is_sel || hovered {
            painter.rect_filled(rect, 8, Color32::from_gray(if is_sel { 35 } else { 27 }));
        }
        painter.hline(rect.x_range(), rect.bottom(), Stroke::new(1., Color32::from_gray(40)));
        return;
    }
    let classic = t.skin.id != "netflix";
    let fill = if classic { if is_sel {t.selected_fill} else if hovered {t.hover_fill} else {t.card_fill} } else if is_sel {
        sel_bg()
    } else if hovered {
        HOVER_BG
    } else {
        ROW_BG
    };
    painter.rect_filled(rect,6,fill);
    if is_sel {
        let tick = Rect::from_center_size(rect.left_center()+vec2(1.5,0.),vec2(3.,rect.height()-14.));
        painter.rect_filled(tick,2,if classic {t.accent} else {RED});
    }
}

/// Section heading: red tick + bold uppercase label + muted count.
fn section_heading(ui: &mut Ui, t: &ShellTokens, label: &str, count: usize) {
    if t.skin.id == "vlc" { return; }
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing = vec2(8.0, 0.0);
        let (bar_r, _) = ui.allocate_exact_size(vec2(2.0, 11.0), Sense::hover());
        ui.painter()
            .rect_filled(bar_r, CornerRadius::same(2), if t.skin.id == "netflix" {RED_BRIGHT} else {t.accent});
        ui.label(RichText::new(label).font(semi_bold(F_SECTION)).color(t.text_primary));
        ui.label(
            RichText::new(format!("{count}"))
                .font(regular(F_SECTION))
                .color(t.text_secondary),
        );
    });
}

pub(crate) fn vlc_input(ui:&mut Ui, rect:Rect, id:egui::Id, value:&mut String, hint:&str)->egui::Response {
    use crate::skins::vlc::{palette,icons::draw_svg_icon};
    let tk=palette(ui).tokens;
    let focused=ui.memory(|m|m.has_focus(id));
    ui.painter().rect(rect,6,tk.bg_b2,Stroke::new(1.,if focused {tk.accent_dim}else{tk.divider_dim}),StrokeKind::Inside);
    draw_svg_icon(ui.painter(),rect.left_center()+vec2(16.,0.),18.,tk.fg_a2,"search");
    let clear=Rect::from_center_size(rect.right_center()-vec2(15.,0.),vec2(26.,26.));
    let field=Rect::from_min_max(pos2(rect.left()+36.,rect.center().y-11.),pos2(if value.is_empty(){rect.right()-6.}else{clear.left()},rect.center().y+11.));
    let mut child=ui.new_child(egui::UiBuilder::new().id_salt(id).max_rect(field));
    let mut resp=child.add_sized(field.size(),egui::TextEdit::singleline(value).id(id).frame(Frame::NONE)
        .font(regular(14.)).hint_text(egui::RichText::new(hint).color(tk.fg_a3)).align(Align2::LEFT_CENTER).text_color(tk.fg_2));
    if !value.is_empty(){
        draw_svg_icon(ui.painter(),clear.center(),16.,tk.fg_a2,"close");
        if ui.interact(clear,id.with("clear"),Sense::click()).on_hover_text("Clear search").clicked(){
            value.clear(); resp.mark_changed();resp.request_focus();
        }
    }
    if resp.changed(){ui.ctx().request_repaint();}
    resp
}

pub fn render_search_header_input(
    ui: &mut Ui,
    state: &mut ShellState,
    _tc: &ShellTokens,
    hint: &str,
    on_submit: &mut dyn FnMut(),
    on_change: &mut dyn FnMut(),
) {
    let classic = _tc.skin.id != "netflix";
    let vlc = _tc.skin.id == "vlc";
    let slot = Rect::from_min_size(
        ui.available_rect_before_wrap().min,
        vec2(ui.available_width(), if vlc { 38. } else { 36. }),
    );
    let (slot, _) = ui.allocate_exact_size(slot.size(), Sense::hover());
    if vlc {
        let resp = vlc_input(ui, slot, egui::Id::unique("centered_library_search"), &mut state.search_query, hint);
        if resp.changed() { on_change(); }
        if resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) { on_submit(); }
        ui.data_mut(|d| d.insert_temp(egui::Id::unique("valor_search_bar_rect"),slot));
        state.search_focused = resp.has_focus();
        return;
    }
    let focused = ui.memory(|m| m.has_focus(egui::Id::unique("centered_library_search")));
    if !vlc { ui.painter().rect(
        slot,
        CornerRadius::same(if vlc { 9 } else { 7 }),
        if vlc { FIELD_BG } else if classic { _tc.field_fill } else { FIELD_BG },
        Stroke::new(
            1.0,
            if vlc {
                if focused { Color32::from_gray(75) } else { PANEL_STROKE }
            } else if classic {
                if focused { _tc.accent } else { _tc.field_border }
            } else if focused {
                RED
            } else {
                PANEL_STROKE
            },
        ),
        StrokeKind::Inside,
    );
    }
    // Magnifier, left inside the field.
    let mag_c = pos2(slot.min.x + 17.0, slot.center().y - 1.0);
    let mag_col = if _tc.skin.id == "vlc" {Color32::from_rgb(141,234,209)} else if classic {_tc.accent} else if focused { RED_BRIGHT } else { Color32::WHITE };
    ui.painter().circle_stroke(mag_c, 5.5, Stroke::new(1.5, mag_col));
    ui.painter().line_segment(
        [mag_c + vec2(4.0, 4.0), mag_c + vec2(8.0, 8.0)],
        Stroke::new(1.5, mag_col),
    );
    let clear_w = if !vlc && state.search_query.is_empty() { 0.0 } else { 32.0 };
    let text_r = Rect::from_min_max(
        pos2(slot.min.x + 34.0, slot.min.y + 5.0),
        pos2(slot.max.x - clear_w - 10.0, slot.max.y - 5.0),
    );
    let resp = ui.put(
        text_r,
        egui::TextEdit::singleline(&mut state.search_query)
            .id(egui::Id::unique("centered_library_search"))
            .hint_text(hint)
            .font(if vlc { semi_bold(22.) } else { regular(F_INPUT) })
            .text_color(_tc.text_primary)
            .frame(Frame::NONE)
            .align(Align2::LEFT_CENTER)
            .desired_width(text_r.width()),
    );
    // Clear button (×) — full-height hit strip on the right edge.
    if vlc || !state.search_query.is_empty() {
        let clear_r = Rect::from_min_size(
            pos2(slot.max.x - 32.0, slot.min.y),
            vec2(32.0, slot.height()),
        );
        let cref = ui.allocate_rect(clear_r, Sense::click());
        let col = if cref.hovered() {
            Color32::WHITE
        } else {
            Color32::from_white_alpha(170)
        };
        let c = clear_r.center();
        let s = 4.5;
        ui.painter().line_segment(
            [c + vec2(-s, -s), c + vec2(s, s)],
            Stroke::new(2.0, col),
        );
        ui.painter().line_segment(
            [c + vec2(-s, s), c + vec2(s, -s)],
            Stroke::new(2.0, col),
        );
        if cref.clicked() && vlc {
            state.close_popup();
            state.search_dropdown_dismissed = true;
        } else if cref.clicked() {
            state.search_query.clear();
            on_change();
            resp.request_focus();
        }
    }
    if resp.changed() {
        on_change();
    }
    if resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
        on_submit();
    }
    // Publish the field rect so the dropdown anchors flush beneath it.
    ui.ctx()
        .data_mut(|d| d.insert_temp(egui::Id::unique("valor_search_bar_rect"), slot));
    if resp.has_focus() {
        state.search_focused = true;
    }
}

fn fmt_runtime(secs: f64) -> String {
    let mins = (secs / 60.0).round() as u64;
    if mins >= 60 {
        format!("{}h {}m", mins / 60, mins % 60)
    } else if mins > 0 {
        format!("{mins}m")
    } else {
        "—".to_string()
    }
}

// The input and results live on separate layers. Share one clock so typing
// during the reveal keeps the two surfaces attached without restarting it.
pub(crate) fn opening(ui: &Ui, reduced: bool) -> f32 {
    crate::motion::popup(ui, egui::Id::unique("search_surface_open"), reduced)
}

#[allow(clippy::too_many_arguments)]
pub fn render_search_overlay(
    ui: &mut Ui,
    window_rect: Rect,
    state: &mut ShellState,
    _tokens: &ShellTokens,
    active_items: &[MediaItem],
    positions: &HashMap<String, PlaybackPosition>,
    history: &[HistoryEntry],
    textures: &mut LruTextureCache,
    action: &mut ShellAction,
) {
    // Modal-gated themes (Default family + Netflix): the anchored
    // dropdown only paints as the continuation of the centered modal
    // card. Inline typing can no longer summon it under the titlebar.
    if (_tokens.search_dropdown_modal_gated || _tokens.skin.id == "vlc")
        && state.active_popup != Some(crate::shell_state::ActivePopupMenu::SmallSearch)
    {
        return;
    }
    let q_raw = state.search_query.trim().to_string();
    if q_raw.is_empty() && (_tokens.skin.id!="vlc" || state.active_popup!=Some(crate::shell_state::ActivePopupMenu::SmallSearch)) {
        ui.ctx().data_mut(|d| d.remove::<String>(egui::Id::unique("valor_search_last_query")));
        return;
    }
    if state.search_dropdown_dismissed
        || (state.in_settings() && _tokens.skin.id != "vlc")
        || state.theme_modal_open
    {
        return;
    }

    let search_r: Rect = ui
        .ctx()
        .data(|d| d.get_temp(egui::Id::unique("valor_search_bar_rect")))
        .unwrap_or_else(|| {
            Rect::from_min_size(
                Pos2::new(window_rect.center().x - 160.0, window_rect.top() + 8.0),
                vec2(320.0, 34.0),
            )
        });

    let modal_bounds: Option<Rect> = if state.active_popup == Some(crate::shell_state::ActivePopupMenu::SmallSearch) {
        ui.ctx().data(|d| d.get_temp(egui::Id::unique("valor_search_modal_bounds")))
    } else {
        None
    };
    let drop_w = modal_bounds.map(|r| r.width()).unwrap_or_else(|| 640.0_f32.min((window_rect.width() - 32.0).max(300.0)));
    let drop_x = modal_bounds.map(|r| r.left()).unwrap_or_else(|| {
        (search_r.center().x - drop_w * 0.5)
            .clamp(window_rect.left() + 12.0, (window_rect.right() - drop_w - 12.0).max(12.0))
    });
    // Modal mode: the dropdown continues the search card directly (the
    // card's bottom corners open up and this surface takes over), so it
    // starts flush under the input. Standalone mode: anchored drop.
    let drop_y = modal_bounds.map(|r| if _tokens.skin.id == "vlc" { r.top() } else { search_r.bottom() + 9.0 })
        .unwrap_or_else(|| (search_r.max.y - 8.0).min(window_rect.bottom() - 140.0));
    let max_h = (window_rect.bottom() - drop_y - 20.0).clamp(150.0, if _tokens.skin.id == "vlc" { 560. } else { 450. });

    if ui.input(|i| i.key_pressed(Key::Escape)) {
        state.search_dropdown_dismissed = true;
        return;
    }

    let filter_id = egui::Id::unique("valor_search_filter_tab");
    let sel_idx_id = egui::Id::unique("valor_search_selected_idx");
    let expanded_id = egui::Id::unique("valor_search_expanded_series");
    let last_q_id = egui::Id::unique("valor_search_last_query");

    let mut filter_tab: SearchFilterTab = ui
        .ctx()
        .data(|d| d.get_temp(filter_id))
        .unwrap_or(SearchFilterTab::All);
    let mut sel_idx: usize = ui.ctx().data(|d| d.get_temp(sel_idx_id)).unwrap_or(0);
    let mut expanded: HashSet<String> = ui
        .ctx()
        .data(|d| d.get_temp(expanded_id))
        .unwrap_or_default();
    let prev_q: String = ui.ctx().data(|d| d.get_temp(last_q_id)).unwrap_or_default();

    state.ensure_library_models(active_items, positions);
    let series_list = std::sync::Arc::clone(&state.library_cache.series);
    let dedup_items = std::sync::Arc::clone(&state.library_cache.active_items);

    let mut results = execute_tree_search(&q_raw, &series_list, &dedup_items);
    if q_raw.is_empty() {
        let mut seen=HashSet::new();
        for item in dedup_items.iter().filter(|m|!m.is_missing) {
            let category=classify_media_item(item);
            if category==MediaCategory::Series || !seen.insert(item.title.to_lowercase()) {continue;}
            let group=if category==MediaCategory::Movie {&mut results.movies} else {&mut results.videos};
            if group.len()<8 {group.push(MatchedItem{item,highlights:Vec::new()});}
        }
        results.series=series_list.iter().take(6).map(|card|MatchedSeries{
            card, title_highlights:Vec::new(), episodes:Vec::new(),matched_by_episode:false
        }).collect();
    }

    if prev_q != q_raw {
        if prev_q.is_empty() || _tokens.skin.id == "vlc" { filter_tab = SearchFilterTab::All; }
        sel_idx = 0;
        expanded.clear();
        for ms in &results.series {
            if ms.matched_by_episode {
                expanded.insert(ms.card.series_key.clone());
            }
        }
        ui.ctx().data_mut(|d| d.insert_temp(last_q_id, q_raw.clone()));
    }

    let s_count = results.series.len();
    let m_count = results.movies.len();
    let v_count = results.videos.len();
    let words = q_raw.split_whitespace().map(str::to_lowercase).collect::<Vec<_>>();
    let audio: Vec<_> = state.music_search.iter().take(if q_raw.is_empty(){6}else{usize::MAX}).filter(|(name,_)| {
        let name=name.to_lowercase();
        words.iter().all(|word|name.contains(word))
    }).cloned().collect();
    let total_count = s_count + m_count + v_count + audio.len();

    let mut flat_rows: Vec<FlatRowKind> = Vec::new();
    let featured = _tokens.skin.id == "vlc" && !q_raw.is_empty() && matches!(filter_tab, SearchFilterTab::All | SearchFilterTab::Movies) && !results.movies.is_empty();
    if featured {
        let item = results.movies[0].item;
        flat_rows.push(FlatRowKind::Featured {
            file_path: item.file_path.clone(),
            start_secs: positions.get(&item.fingerprint).filter(|p| !p.completed).map_or(0., |p| p.position_secs),
        });
    }
    if matches!(filter_tab, SearchFilterTab::All | SearchFilterTab::Series) {
        for ms in &results.series {
            flat_rows.push(FlatRowKind::Series {
                series_id: ms.card.series_key.clone(),
            });
            if expanded.contains(&ms.card.series_key) {
                for ep in &ms.episodes {
                    flat_rows.push(FlatRowKind::Episode {
                        file_path: ep.item.file_path.clone(),
                    });
                }
            }
        }
    }
    if matches!(filter_tab, SearchFilterTab::All | SearchFilterTab::Movies) {
        for mv in results.movies.iter().skip(usize::from(featured)) {
            flat_rows.push(FlatRowKind::Movie {
                file_path: mv.item.file_path.clone(),
            });
        }
    }
    if matches!(filter_tab, SearchFilterTab::All | SearchFilterTab::Videos) {
        for vd in &results.videos {
            flat_rows.push(FlatRowKind::Video {
                file_path: vd.item.file_path.clone(),
            });
        }
    }

    if matches!(filter_tab,SearchFilterTab::All | SearchFilterTab::Music) {
        flat_rows.extend(audio.iter().map(|(_,path)|FlatRowKind::Video{file_path:path.clone()}));
    }

    if !flat_rows.is_empty() {
        sel_idx = sel_idx.min(flat_rows.len() - 1);
    } else {
        sel_idx = 0;
    }

    if !flat_rows.is_empty() {
        let mut activate_selected = false;
        let mut expand_dir: Option<bool> = None;
        ui.input(|i| {
            if i.key_pressed(Key::ArrowDown) {
                sel_idx = (sel_idx + 1).min(flat_rows.len() - 1);
            } else if i.key_pressed(Key::ArrowUp) {
                sel_idx = sel_idx.saturating_sub(1);
            } else if i.key_pressed(Key::ArrowRight) {
                expand_dir = Some(true);
            } else if i.key_pressed(Key::ArrowLeft) {
                expand_dir = Some(false);
            } else if i.key_pressed(Key::Enter) {
                activate_selected = true;
            }
        });
        if let Some(open) = expand_dir {
            if let Some(FlatRowKind::Series { series_id, .. }) = flat_rows.get(sel_idx) {
                if open {
                    expanded.insert(series_id.clone());
                } else {
                    expanded.remove(series_id);
                }
            }
        }
        if activate_selected {
            if let Some(row) = flat_rows.get(sel_idx) {
                match row {
                    FlatRowKind::Featured { file_path, start_secs } => {
                        state.search_dropdown_dismissed = true;
                        *action = ShellAction::PlayMediaFromMiniBar { path: file_path.into(), start_secs: *start_secs, audio_only: false };
                    }
                    FlatRowKind::Series { series_id, .. } => {
                        state.selected_nav = NavItem::Library;
                        state.selected_folder = None;
                        state.selected_series = Some(series_id.clone());
                        state.search_dropdown_dismissed = true;
                        *action = ShellAction::SelectNav(NavItem::Library);
                    }
                    FlatRowKind::Episode { file_path }
                    | FlatRowKind::Movie { file_path }
                    | FlatRowKind::Video { file_path } => {
                        state.search_dropdown_dismissed = true;
                        *action = ShellAction::PlayMedia(PathBuf::from(file_path));
                    }
                }
            }
        }
    }

    let classic = _tokens.skin.id != "netflix";
    let vlc = _tokens.skin.id == "vlc";
    let accent = if vlc {crate::skins::vlc::palette(ui).tokens.accent_main} else if classic {_tokens.accent} else {RED};
    let highlight = if vlc {accent} else if classic {_tokens.accent} else {RED_BRIGHT};
    let ink = if classic {_tokens.text_primary} else {Color32::WHITE};
    let card_bg = if vlc {crate::skins::vlc::palette(ui).tokens.bg_a3} else if classic {_tokens.card_fill} else {PANEL_BG};

    let area_resp = egui::Area::new(egui::Id::unique("valor_global_search_dropdown"))
        .order(egui::Order::Foreground)
        .fade_in(modal_bounds.is_none() && !state.settings_reduce_motion)
        .constrain(modal_bounds.is_none())
        .fixed_pos(Pos2::new(drop_x, drop_y))
        .show(ui.ctx(), |ui| {
            if modal_bounds.is_some() {
                ui.multiply_opacity(0.18 + 0.82 * opening(ui, state.settings_reduce_motion));
            }
            Frame::new()
                .fill(card_bg)
                .stroke(Stroke::new(1.0, if classic {_tokens.divider_strong} else {PANEL_STROKE}))
                .corner_radius(if vlc { CornerRadius::same(6) } else { CornerRadius { nw: 0, ne: 0, sw: 12, se: 12 } })
                .shadow(egui::Shadow {
                    offset: [0, 6],
                    blur: 20,
                    spread: 0,
                    color: Color32::from_black_alpha(160),
                })
                .inner_margin(egui::Margin::ZERO)
                .show(ui, |ui| {
                    ui.set_width(drop_w - 2.);
                    ui.spacing_mut().item_spacing.y = 2.;
                    if vlc {
                        let tk = crate::skins::vlc::palette(ui).tokens;
                        Frame::new().inner_margin(egui::Margin::symmetric(10, 8)).show(ui, |ui| {
                            ui.set_width(drop_w - 22.);
                            let mut changed = false;
                            render_search_header_input(ui, state, _tokens, "Search movies, shows, videos or music…", &mut || {}, &mut || changed = true);
                            if changed {
                                state.search_dropdown_dismissed = false;
                                *action = ShellAction::Search(state.search_query.clone());
                            }
                            if state.request_search_focus {
                                ui.memory_mut(|m| m.request_focus(egui::Id::unique("centered_library_search")));
                                state.request_search_focus = false;
                                state.search_focused = true;
                            }
                        });
                        ui.painter().hline(ui.max_rect().x_range(),ui.cursor().top(),Stroke::new(1.,tk.divider_dim));
                    }

                    Frame::new()
                        .inner_margin(egui::Margin::symmetric(10, 5))
                        .show(ui, |ui| {
                            ui.set_width(drop_w - 22.0);
                            ui.horizontal_wrapped(|ui| {
                                ui.spacing_mut().item_spacing = vec2(4.0, 3.0);
                                let chips = if vlc {
                                    [
                                        (SearchFilterTab::All, format!("All {total_count}")),
                                        (SearchFilterTab::Movies, format!("Movies {m_count}")),
                                        (SearchFilterTab::Series, format!("Series {s_count}")),
                                        (SearchFilterTab::Videos, format!("Videos {v_count}")),
                                        (SearchFilterTab::Music, format!("Music {}", audio.len())),
                                    ]
                                } else {
                                    [
                                        (SearchFilterTab::All, format!("All ({total_count})")),
                                        (SearchFilterTab::Series, format!("Series ({s_count})")),
                                        (SearchFilterTab::Movies, format!("Movies ({m_count})")),
                                        (SearchFilterTab::Videos, format!("Videos ({v_count})")),
                                        (SearchFilterTab::Music, format!("Music ({})",audio.len())),
                                    ]
                                };
                                let mut chip_slots: Vec<(SearchFilterTab, String, Rect, egui::Response, bool)> = Vec::with_capacity(chips.len());
                                let mut chip_active_rect = None;
                                for (tab, lbl) in chips {
                                    let active = filter_tab == tab;
                                    let font = if active { semi_bold(F_CHIP) } else { medium(F_CHIP) };
                                    let galley = ui.painter().layout_no_wrap(
                                        lbl.clone(),
                                        font,
                                        ink,
                                    );
                                    let w = galley.size().x + if vlc { 22.0 } else { 14.0 };
                                    let (r, resp) =
                                        ui.allocate_exact_size(vec2(w, if vlc { 28.0 } else { 24.0 }), Sense::click());
                                    if resp.hovered() {
                                        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                                    }
                                    if active {
                                        chip_active_rect = Some(r);
                                    }
                                    chip_slots.push((tab, lbl, r, resp, active));
                                }
                                if !vlc {
                                    if let Some(glide_r) = crate::ui_helpers::arke_glide_rect(
                                        ui,
                                        egui::Id::unique("valor_search_chip_glide"),
                                        Some(filter_tab),
                                        chip_active_rect,
                                        state.settings_reduce_motion,
                                    ) {
                                        ui.painter().rect(
                                            glide_r,
                                            CornerRadius::same(7),
                                            accent,
                                            Stroke::new(1.0, accent),
                                            StrokeKind::Inside,
                                        );
                                    }
                                }
                                for (tab, lbl, r, resp, active) in chip_slots {
                                    let fill = if vlc {
                                        if active {
                                            crate::skins::vlc::palette(ui).tokens.bg_accent_bright
                                        } else if resp.hovered() {
                                            HOVER_BG
                                        } else {
                                            Color32::TRANSPARENT
                                        }
                                    } else if resp.hovered() && !active {
                                        if classic {_tokens.hover_fill} else {HOVER_BG}
                                    } else {
                                        if classic {_tokens.field_fill} else {CHIP_BG}
                                    };
                                    let fg = if vlc {
                                        if active { accent } else { _tokens.text_secondary }
                                    } else if active {
                                        if classic {_tokens.text_on_accent} else {ink}
                                    } else {
                                        if classic {_tokens.text_secondary} else {Color32::from_white_alpha(210)}
                                    };
                                    let font = if active { semi_bold(F_CHIP) } else { medium(F_CHIP) };
                                    if vlc || !active {
                                        ui.painter().rect(
                                            r,
                                            CornerRadius::same(if vlc { 5 } else { 7 }),
                                            fill,
                                            if vlc && !active { Stroke::new(1.0, Color32::from_gray(58)) } else { Stroke::NONE },
                                            StrokeKind::Inside,
                                        );
                                    }
                                    ui.painter().text(
                                        r.center(),
                                        Align2::CENTER_CENTER,
                                        &lbl,
                                        font,
                                        fg,
                                    );
                                    if resp.clicked() {
                                        filter_tab = tab;
                                        sel_idx = 0;
                                    }
                                }
                            });
                        });

                    ui.painter().hline(
                        ui.available_rect_before_wrap().x_range(),
                        ui.cursor().top(),
                        Stroke::new(1.0, ROW_STROKE.gamma_multiply(0.7)),
                    );

                    let mut feature_height = 0.;
                    if featured {
                        if let Some(top) = results.movies.first() {
                            let item = top.item;
                            let (outer, _) = ui.allocate_exact_size(vec2(ui.available_width(), 188.), Sense::hover());
                            let rect = outer.shrink2(vec2(12., 8.));
                            let response = ui.interact(rect, ui.scope_id().with("vlc_search_hero"), Sense::click())
                                .on_hover_cursor(CursorIcon::PointingHand);
                            let art = crate::showcase::art(ui, state, textures, &item.fingerprint, None, false);
                            if let Some(art) = art {
                                crate::design_tokens::paint_cover_image(ui, &art, rect, CornerRadius::same(5));
                            } else {
                                ui.painter().rect_filled(rect, 5, crate::skins::vlc::palette(ui).tokens.bg_a4);
                            }
                            let mut mesh = egui::Mesh::default();
                            for (p, a) in [
                                (rect.left_top(), 240u8),
                                (rect.right_top(), 35u8),
                                (rect.right_bottom(), 45u8),
                                (rect.left_bottom(), 245u8),
                            ] {
                                mesh.colored_vertex(p, Color32::from_black_alpha(a));
                            }
                            mesh.add_triangle(0, 1, 2);
                            mesh.add_triangle(0, 2, 3);
                            ui.painter().add(mesh);

                            let mut job = egui::text::LayoutJob::simple_singleline(item.title.clone(), semi_bold(30.), Color32::WHITE);
                            job.wrap = egui::text::TextWrapping::truncate_at_width(rect.width()-40.);
                            let title_g = ui.painter().layout_job(job);
                            ui.painter().galley(rect.min + vec2(20., 20.), title_g, Color32::WHITE);

                            let start = positions.get(&item.fingerprint).filter(|p| !p.completed).map_or(0., |p| p.position_secs);
                            let mut meta_parts = vec!["Movie".to_string()];
                            if let Some(h) = item.height {
                                meta_parts.push(if h >= 2160 { "4K".into() } else { format!("{h}p") });
                            }
                            if start > 0. && item.duration > start {
                                let mins = ((item.duration - start) / 60.).ceil() as u64;
                                meta_parts.push(format!("{mins} min left"));
                            } else if item.duration > 0. {
                                meta_parts.push(crate::view_models::format_duration_compact(item.duration));
                            }
                            let meta_g = ui.painter().layout_no_wrap(meta_parts.join("  ·  "), regular(12.5), Color32::from_gray(195));
                            ui.painter().galley(rect.min + vec2(20., 67.), meta_g, Color32::from_gray(195));

                            let mut controls = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_size(rect.min + vec2(20.,108.),vec2(114.,32.))));
                            let play = crate::skins::vlc::components::button(&mut controls,&crate::skins::vlc::palette(ui).tokens,114.,Some("play"),if start>0. {"Resume"} else {"Play"},true).clicked();
                            if play || response.clicked() {
                                state.close_popup();
                                state.search_dropdown_dismissed = true;
                                *action = ShellAction::PlayMediaFromMiniBar { path: item.file_path.clone().into(), start_secs: start, audio_only: false };
                            }
                            feature_height = outer.height();
                        }
                    }
                    let body_max_h = (max_h - 86.0 - feature_height).max(100.0);
                    let row_h = if vlc { 62.0 } else { 40.0 };
                    let ep_h = 30.0;
                    let mut row_counter = usize::from(feature_height > 0.);

                    egui::ScrollArea::vertical()
                        .id_salt("valor_search_tree_scroll")
                        .max_height(body_max_h)
                        .auto_shrink([false, true])
                        .show(ui, |ui| {
                            Frame::new()
                                .inner_margin(egui::Margin::symmetric(10, 3))
                                .show(ui, |ui| {
                                    ui.set_width(drop_w - 22.0);
                                    if total_count == 0 {
                                        ui.add_space(3.);
                                        ui.vertical_centered(|ui| {
                                            ui.label(
                                                RichText::new("No matching media found")
                                                    .font(regular(12.5))
                                                    .color(if classic {_tokens.text_secondary} else {Color32::from_white_alpha(170)}),
                                            );
                                        });
                                        ui.add_space(3.);
                                        return;
                                    }

                                    if matches!(
                                        filter_tab,
                                        SearchFilterTab::All | SearchFilterTab::Series
                                    ) && !results.series.is_empty()
                                    {
                                        section_heading(ui, _tokens, "SERIES", s_count);
                                        ui.add_space(3.);

                                        for ms in &results.series {
                                            let cur_idx = row_counter;
                                            row_counter += 1;
                                            let is_sel = cur_idx == sel_idx;
                                            let is_exp = expanded.contains(&ms.card.series_key);

                                            let (r, resp) = ui.allocate_exact_size(
                                                vec2(ui.available_width(), row_h),
                                                Sense::click(),
                                            );
                                            if resp.hovered() {
                                                ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                                            }

                                            row_paint(ui.painter(), r, is_sel, resp.hovered(), _tokens);

                                            let arrow_c = pos2(r.min.x + 22.0, r.center().y);
                                            paint_chevron(
                                                ui.painter(),
                                                arrow_c,
                                                is_exp,
                                                if is_exp {
                                                    highlight
                                                } else {
                                                    if classic {_tokens.text_secondary} else {Color32::from_white_alpha(190)}
                                                },
                                            );
                                            let arrow_r = Rect::from_center_size(arrow_c, vec2(28.0, 28.0));

                                            // Wide 16:9 backdrop thumb (reference rows are ~76×44).
                                            let thumb_w = if vlc { 92.0 } else { 50.0 };
                                            let thumb_h = thumb_w * 9.0 / 16.0;
                                            let thumb_r = Rect::from_min_size(
                                                pos2(arrow_r.max.x + 8.0, r.center().y - thumb_h * 0.5),
                                                vec2(thumb_w, thumb_h),
                                            );
                                            let thumb_fp = ms.episodes.first().map(|e| e.item.fingerprint.clone())
                                                .unwrap_or_else(|| ms.card.primary_fingerprint.clone());
                                            paint_thumb(ui, state, Some(&ms.card.series_key), thumb_r, &thumb_fp, &ms.card.title, textures);

                                            let title_x = thumb_r.max.x + 9.0;

                                            // Right meta block: watched counter on top,
                                            // progress track beneath (series rows only).
                                            let meta_txt = if ms.matched_by_episode {
                                                format!(
                                                    "{} matching episode{}",
                                                    ms.episodes.len(),
                                                    if ms.episodes.len() == 1 { "" } else { "s" }
                                                )
                                            } else {
                                                fmt_watched_meta(ms.card.watched_count, ms.card.episode_count)
                                            };
                                            let meta_font = regular(F_META);
                                            let meta_galley = ui.painter().layout_no_wrap(
                                                meta_txt,
                                                meta_font,
                                                ink,
                                            );
                                            let meta_w = meta_galley.size().x;
                                            let prog_frac = if ms.card.episode_count > 0 {
                                                (ms.card.progress).clamp(0.0, 1.0)
                                            } else {
                                                0.0
                                            };
                                            let meta_cy = if ms.matched_by_episode {
                                                r.center().y
                                            } else {
                                                r.center().y - 5.0
                                            };
                                            ui.painter().galley(
                                                pos2(r.max.x - 18.0 - meta_w, meta_cy - meta_galley.size().y * 0.5),
                                                meta_galley,
                                                ink,
                                            );
                                            if !ms.matched_by_episode {
                                                let bar_w = meta_w.max(84.0);
                                                let bar_r = Rect::from_min_size(
                                                    pos2(r.max.x - 18.0 - bar_w, meta_cy + 12.0),
                                                    vec2(bar_w, 3.0),
                                                );
                                                ui.painter().rect_filled(
                                                    bar_r,
                                                    CornerRadius::same(3),
                                                    TRACK,
                                                );
                                                if prog_frac > 0.005 {
                                                    let fill_r = Rect::from_min_size(
                                                        bar_r.min,
                                                        vec2(bar_r.width() * prog_frac, bar_r.height()),
                                                    );
                                                    ui.painter().rect_filled(
                                                        fill_r,
                                                        CornerRadius::same(3),
                                                        accent,
                                                    );
                                                }
                                            }

                                            let mut title_job = build_highlighted_job(
                                                &ms.card.title,
                                                &ms.title_highlights,
                                                semi_bold(F_ROW),
                                                ink,
                                                highlight,
                                            );
                                            title_job.wrap = egui::text::TextWrapping::truncate_at_width((r.right()-title_x-meta_w.max(84.)-28.).max(30.));
                                            let title_galley = ui.painter().layout_job(title_job);
                                            ui.painter().galley(
                                                pos2(title_x, r.center().y - title_galley.size().y * 0.5),
                                                title_galley,
                                                ink,
                                            );

                                            if resp.clicked() {
                                                let clicked_arrow = resp
                                                    .interact_pointer_pos()
                                                    .map(|p| arrow_r.expand(6.0).contains(p))
                                                    .unwrap_or(false);
                                                if clicked_arrow {
                                                    if is_exp {
                                                        expanded.remove(&ms.card.series_key);
                                                    } else {
                                                        expanded.insert(ms.card.series_key.clone());
                                                    }
                                                } else {
                                                    state.selected_nav = NavItem::Library;
                                                    state.selected_folder = None;
                                                    state.selected_series = Some(ms.card.series_key.clone());
                                                    state.search_dropdown_dismissed = true;
                                                    *action = ShellAction::SelectNav(NavItem::Library);
                                                }
                                            }

                                            if is_exp {
                                                let mut last_season: Option<u32> = None;
                                                for ep in &ms.episodes {
                                                    if last_season != Some(ep.season) {
                                                        last_season = Some(ep.season);
                                                        ui.add_space(4.0);
                                                        let sr = ui
                                                            .allocate_exact_size(
                                                                vec2(ui.available_width(), 20.0),
                                                                Sense::hover(),
                                                            )
                                                            .0;
                                                        ui.painter().line_segment(
                                                            [
                                                                pos2(sr.min.x + 24.0, sr.top()),
                                                                pos2(sr.min.x + 24.0, sr.bottom()),
                                                            ],
                                                            Stroke::new(1.0, ROW_STROKE.gamma_multiply(0.7)),
                                                        );
                                                        ui.painter().text(
                                                            pos2(sr.min.x + 38.0, sr.center().y),
                                                            Align2::LEFT_CENTER,
                                                            format!("Season {}", ep.season),
                                                            regular(12.5),
                                                            if classic {_tokens.text_secondary} else {Color32::from_white_alpha(150)},
                                                        );
                                                    }

                                                    let ep_idx = row_counter;
                                                    row_counter += 1;
                                                    let ep_sel = ep_idx == sel_idx;

                                                    let (er, e_resp) = ui.allocate_exact_size(
                                                        vec2(ui.available_width(), ep_h),
                                                        Sense::click(),
                                                    );
                                                    if e_resp.hovered() {
                                                        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                                                    }
                                                    let tree_x = er.min.x + 24.0;
                                                    ui.painter().line_segment(
                                                        [
                                                            pos2(tree_x, er.top()),
                                                            pos2(tree_x, er.bottom()),
                                                        ],
                                                        Stroke::new(1.0, ROW_STROKE.gamma_multiply(0.7)),
                                                    );
                                                    ui.painter().line_segment(
                                                        [
                                                            pos2(tree_x, er.center().y),
                                                            pos2(tree_x + 12.0, er.center().y),
                                                        ],
                                                        Stroke::new(1.0, ROW_STROKE.gamma_multiply(0.7)),
                                                    );

                                                    let card_r = Rect::from_min_max(
                                                        pos2(tree_x + 14.0, er.top() + 2.0),
                                                        pos2(er.max.x, er.bottom() - 2.0),
                                                    );
                                                    if ep_sel || e_resp.hovered() {
                                                        ui.painter().rect(
                                                            card_r,
                                                            CornerRadius::same(7),
                                                            if ep_sel { if classic {_tokens.selected_fill} else {sel_bg()} } else { if classic {_tokens.hover_fill} else {HOVER_BG} },
                                                            if ep_sel {
                                                                Stroke::new(1.2, accent)
                                                            } else {
                                                                Stroke::NONE
                                                            },
                                                            StrokeKind::Inside,
                                                        );
                                                    }

                                                    let enum_txt = format!("E{}", ep.episode);
                                                    ui.painter().text(
                                                        pos2(card_r.min.x + 10.0, card_r.center().y),
                                                        Align2::LEFT_CENTER,
                                                        &enum_txt,
                                                        FontId::new(12.5, FontFamily::Name("JetBrainsMono".into())),
                                                        highlight,
                                                    );

                                                    let mut ep_title_job = build_highlighted_job(
                                                        &ep.item.title,
                                                        &ep.highlights,
                                                        regular(F_EP),
                                                        ink,
                                                        highlight,
                                                    );
                                                    ep_title_job.wrap = egui::text::TextWrapping::truncate_at_width((card_r.width()-180.).max(30.));
                                                    let ep_galley = ui.painter().layout_job(ep_title_job);
                                                    ui.painter().galley(
                                                        pos2(
                                                            card_r.min.x + 52.0,
                                                            card_r.center().y - ep_galley.size().y * 0.5,
                                                        ),
                                                        ep_galley,
                                                        ink,
                                                    );

                                                    let rt = fmt_runtime(ep.item.duration);
                                                    let pos_entry = positions.get(&ep.item.fingerprint);
                                                    let dur = ep.item.duration.max(
                                                        pos_entry.map(|p| p.duration_secs).unwrap_or(0.0),
                                                    );
                                                    let watched = pos_entry
                                                        .map(|p| {
                                                            p.completed
                                                                || (dur > 1.0 && p.position_secs / dur >= 0.95)
                                                        })
                                                        .unwrap_or(false)
                                                        || history
                                                            .iter()
                                                            .any(|h| {
                                                                h.current_item_fingerprint
                                                                    == ep.item.fingerprint
                                                                    && h.progress_ratio >= 0.95
                                                            });
                                                    let ratio = pos_entry
                                                        .and_then(|p| {
                                                            if dur > 1.0 && p.position_secs > 1.0 {
                                                                Some((p.position_secs / dur).clamp(0.0, 1.0))
                                                            } else {
                                                                None
                                                            }
                                                        })
                                                        .unwrap_or(0.0);

                                                    let right_x = card_r.max.x - 12.0;
                                                    if watched {
                                                        ui.painter().text(
                                                            pos2(right_x, card_r.center().y),
                                                            Align2::RIGHT_CENTER,
                                                            format!("{rt}  ✓"),
                                                            regular(12.5),
                                                            SUCCESS_GREEN,
                                                        );
                                                    } else if ratio > 0.01 {
                                                        ui.painter().text(
                                                            pos2(right_x - 48.0, card_r.center().y),
                                                            Align2::RIGHT_CENTER,
                                                            &rt,
                                                            regular(12.5),
                                                            if classic {_tokens.text_secondary} else {Color32::from_white_alpha(170)},
                                                        );
                                                        let bar_r = Rect::from_min_size(
                                                            pos2(right_x - 42.0, card_r.center().y - 2.0),
                                                            vec2(42.0, 4.0),
                                                        );
                                                        ui.painter().rect_filled(
                                                            bar_r,
                                                            CornerRadius::same(2),
                                                            TRACK,
                                                        );
                                                        let fill_r = Rect::from_min_size(
                                                            bar_r.min,
                                                            vec2(bar_r.width() * ratio as f32, 4.0),
                                                        );
                                                        ui.painter().rect_filled(
                                                            fill_r,
                                                            CornerRadius::same(2),
                                                            accent,
                                                        );
                                                    } else {
                                                        ui.painter().text(
                                                            pos2(right_x, card_r.center().y),
                                                            Align2::RIGHT_CENTER,
                                                            &rt,
                                                            regular(12.5),
                                                            if classic {_tokens.text_secondary} else {Color32::from_white_alpha(170)},
                                                        );
                                                    }

                                                    if e_resp.clicked() {
                                                        state.search_dropdown_dismissed = true;
                                                        *action = ShellAction::PlayMedia(
                                                            PathBuf::from(&ep.item.file_path),
                                                        );
                                                    }
                                                }
                                            }
                                            ui.add_space(3.);
                                        }
                                    }

                                    let mut render_flat_group =
                                        |heading: &str,
                                         items: &[MatchedItem<'_>],
                                         textures: &mut LruTextureCache| {
                                            if items.is_empty() {
                                                return;
                                            }
                                            ui.add_space(3.);
                                            section_heading(ui, _tokens, heading, items.len());
                                            ui.add_space(3.);
                                            for mi in items {
                                                let cur_idx = row_counter;
                                                row_counter += 1;
                                                let is_sel = cur_idx == sel_idx;
                                                let (r, resp) = ui.allocate_exact_size(
                                                    vec2(ui.available_width(), row_h),
                                                    Sense::click(),
                                                );
                                                if resp.hovered() {
                                                    ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                                                }
                                                row_paint(ui.painter(), r, is_sel, resp.hovered(), _tokens);
                                                // Movies/Videos: thumb starts near the
                                                // row's left edge (no chevron column).
                                                let thumb_w = if vlc { 92.0 } else { 50.0 };
                                                let thumb_h = thumb_w * 9.0 / 16.0;
                                                let thumb_r = Rect::from_min_size(
                                                    pos2(r.min.x + 14.0, r.center().y - thumb_h * 0.5),
                                                    vec2(thumb_w, thumb_h),
                                                );
                                                paint_thumb(ui, state, None, thumb_r, &mi.item.fingerprint, &mi.item.title, textures);

                                                let mut title_job = build_highlighted_job(
                                                    &mi.item.title,
                                                    &mi.highlights,
                                                    semi_bold(F_ROW),
                                                    ink,
                                                    highlight,
                                                );
                                                title_job.wrap = egui::text::TextWrapping::truncate_at_width((r.right()-thumb_r.right()-96.).max(30.));
                                                let title_galley = ui.painter().layout_job(title_job);
                                                ui.painter().galley(
                                                    pos2(
                                                        thumb_r.max.x + 9.0,
                                                        r.center().y - title_galley.size().y * 0.5,
                                                    ),
                                                    title_galley,
                                                    ink,
                                                );

                                                let rt = fmt_runtime(mi.item.duration);
                                                ui.painter().text(
                                                    pos2(r.max.x - 18.0, r.center().y),
                                                    Align2::RIGHT_CENTER,
                                                    &rt,
                                                    regular(F_META),
                                                    if classic {_tokens.text_secondary} else {Color32::from_white_alpha(190)},
                                                );

                                                if resp.clicked() {
                                                    state.search_dropdown_dismissed = true;
                                                    *action = ShellAction::PlayMedia(
                                                        PathBuf::from(&mi.item.file_path),
                                                    );
                                                }
                                                ui.add_space(3.);
                                            }
                                        };

                                    if matches!(
                                        filter_tab,
                                        SearchFilterTab::All | SearchFilterTab::Movies
                                    ) {
                                        render_flat_group("MOVIES", &results.movies[usize::from(feature_height > 0.)..], textures);
                                    }
                                    if matches!(
                                        filter_tab,
                                        SearchFilterTab::All | SearchFilterTab::Videos
                                    ) {
                                        render_flat_group("VIDEOS", &results.videos, textures);
                                    }
                                    if !audio.is_empty() && matches!(filter_tab, SearchFilterTab::All | SearchFilterTab::Music) {
                                        ui.add_space(3.);
                                        section_heading(ui, _tokens,"MUSIC",audio.len());
                                        for (title,path) in &audio {
                                            let (r,resp)=ui.allocate_exact_size(vec2(ui.available_width(),row_h),Sense::click());
                                            row_paint(ui.painter(),r,row_counter==sel_idx,resp.hovered(),_tokens);
                                            row_counter+=1;
                                            crate::icons::paint_asset(ui.painter(),Rect::from_center_size(r.left_center()+vec2(30.,0.),vec2(24.,24.)),"music-note-simple",_tokens.accent);
                                            ui.painter().with_clip_rect(r.shrink(6.)).text(r.left_center()+vec2(56.,0.),Align2::LEFT_CENTER,title,semi_bold(F_ROW),ink);
                                            if resp.on_hover_cursor(CursorIcon::PointingHand).clicked(){
                                                state.search_dropdown_dismissed=true;
                                                *action=ShellAction::PlayMedia(PathBuf::from(path));
                                            }
                                            ui.add_space(3.);
                                        }
                                    }
                                });
                        });

                    ui.painter().hline(
                        ui.available_rect_before_wrap().x_range(),
                        ui.cursor().top(),
                        Stroke::new(1.0, ROW_STROKE.gamma_multiply(0.7)),
                    );

                    let (footer,_) = ui.allocate_exact_size(vec2(drop_w-2.,25.),Sense::hover());
                    ui.painter().text(footer.left_center()+vec2(12.,0.),Align2::LEFT_CENTER,
                        "↑↓  Move      Enter  Open      ←→  Expand", regular(F_FOOT), Color32::from_gray(170));
                    ui.painter().text(footer.right_center()-vec2(12.,0.),Align2::RIGHT_CENTER,
                        "Esc  Close", regular(F_FOOT), Color32::from_gray(170));
                });
        });

    if state.search_dropdown_dismissed {
        state.close_popup();
        state.search_focused = false;
    }
    ui.ctx().data_mut(|d| {
        d.insert_temp(egui::Id::unique("search_result_bottom"), area_resp.response.rect.bottom());
        d.insert_temp(filter_id, filter_tab);
        d.insert_temp(sel_idx_id, sel_idx);
        d.insert_temp(expanded_id, expanded);
    });

    if state.active_popup != Some(crate::shell_state::ActivePopupMenu::SmallSearch)
        && ui.input(|i| i.pointer.any_click()) {
        if let Some(pos) = ui.input(|i| i.pointer.interact_pos()) {
            if !area_resp.response.rect.contains(pos) && !search_r.contains(pos) {
                state.search_dropdown_dismissed = true;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mk_item(title: &str, season: Option<u32>, ep: Option<u32>, path: &str) -> MediaItem {
        let now = chrono::Utc::now();
        MediaItem {
            peer_metadata: None,
            id: format!("id_{title}_{season:?}_{ep:?}"),
            file_path: path.to_string(),
            title: title.to_string(),
            size_bytes: 1000,
            duration: 1800.0,
            width: Some(1920),
            height: Some(1080),
            video_codec: Some("h264".into()),
            audio_codec: Some("aac".into()),
            is_hdr: false,
            fingerprint: format!("fp_{title}_{season:?}_{ep:?}"),
            series_id: None,
            season_number: season,
            episode_number: ep,
            is_missing: false,
            created_at: now,
            updated_at: now,
        }
    }

    fn mk_series(title: &str, eps: Vec<MediaItem>) -> SeriesCardViewModel {
        let total = eps.len();
        SeriesCardViewModel {
            series_key: format!("ser_{title}"),
            title: title.to_string(),
            year: None,
            season_count: 1,
            episode_count: total,
            watched_count: 0,
            is_completed: false,
            is_new: false,
            is_unidentified: false,
            progress: 0.0,
            next_episode_text: None,
            next_episode_item: None,
            primary_fingerprint: String::new(),
            primary_file_path: String::new(),
            created_at: chrono::Utc::now(),
            last_watched_at: None,
            episodes: eps,
        }
    }

    #[test]
    fn word_prefix_and_episode_search_rules() {
        let s1 = mk_series(
            "The Perfect Lie",
            vec![mk_item("Pilot", Some(1), Some(1), "s1e1.mkv"), mk_item("Truth", Some(1), Some(12), "s1e12.mkv")],
        );
        let s2 = mk_series(
            "The Perfect Husband",
            vec![mk_item("Vows", Some(2), Some(5), "s2e5.mkv"), mk_item("Twelfth", Some(1), Some(12), "s1e12b.mkv")],
        );
        let s3 = mk_series(
            "Theory of Everything",
            vec![mk_item("Big Bang", Some(1), Some(1), "t1.mkv")],
        );
        let s4 = mk_series(
            "12 12 12",
            vec![mk_item("Hour One", Some(1), Some(1), "12_1.mkv")],
        );
        let series = vec![s1, s2, s3, s4];

        let r_the = execute_tree_search("the", &series, &[]);
        assert_eq!(r_the.series.len(), 3);

        let r_perf12 = execute_tree_search("perfect 12", &series, &[]);
        assert_eq!(r_perf12.series.len(), 2);
        assert_eq!(r_perf12.series[0].episodes[0].episode, 12);

        let r_s2e5 = execute_tree_search("s2e5", &series, &[]);
        assert_eq!(r_s2e5.series.len(), 1);
        assert_eq!(r_s2e5.series[0].card.title, "The Perfect Husband");

        let r_2x5 = execute_tree_search("2x5", &series, &[]);
        assert_eq!(r_2x5.series.len(), 1);

        let r_12 = execute_tree_search("12", &series, &[]);
        assert!(r_12.series.iter().any(|s| s.card.title == "12 12 12"));
        assert!(r_12.series.iter().any(|s| s.card.title == "The Perfect Lie"));
    }
}
