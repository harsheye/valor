use crate::shell::ShellAction;
use crate::shell_state::{NavItem, ShellState};
use crate::shell_tokens::ShellTokens;
use crate::view_models::{classify_media_item, MediaCategory, SeriesCardViewModel};
use egui::{
    pos2, vec2, Align, Align2, Color32, CornerRadius, CursorIcon, FontFamily, FontId, Frame, Key,
    Layout, Pos2, Rect, RichText, Sense, Stroke, StrokeKind, Ui,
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
            if let Some(hl) = match_fn(&it.title, &parsed.words) {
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
    Series {
        series_id: String,
        #[allow(dead_code)]
        title: String,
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

#[allow(clippy::too_many_arguments)]
pub fn render_search_overlay(
    ui: &mut Ui,
    window_rect: Rect,
    state: &mut ShellState,
    tokens: &ShellTokens,
    active_items: &[MediaItem],
    positions: &HashMap<String, PlaybackPosition>,
    history: &[HistoryEntry],
    action: &mut ShellAction,
) {
    let q_raw = state.search_query.trim().to_string();
    let show_empty_examples = q_raw.is_empty() && state.search_focused;
    if (q_raw.is_empty() && !show_empty_examples)
        || state.search_dropdown_dismissed
        || state.settings_modal_open
        || state.theme_modal_open
    {
        return;
    }

    let search_r: Rect = ui
        .ctx()
        .data(|d| d.get_temp(egui::Id::new("valor_search_bar_rect")))
        .unwrap_or_else(|| {
            Rect::from_min_size(
                Pos2::new(window_rect.center().x - 160.0, window_rect.top() + 8.0),
                vec2(320.0, 34.0),
            )
        });

    let modal_bounds: Option<Rect> = ui.ctx().data(|d| d.get_temp(egui::Id::new("valor_search_modal_bounds")));
    let drop_w = modal_bounds.map(|r| r.width()).unwrap_or_else(|| 640.0_f32.min((window_rect.width() - 32.0).max(300.0)));
    let drop_x = modal_bounds.map(|r| r.left()).unwrap_or_else(|| {
        (search_r.center().x - drop_w * 0.5)
            .clamp(window_rect.left() + 12.0, (window_rect.right() - drop_w - 12.0).max(12.0))
    });
    let drop_y = modal_bounds.map(|_| search_r.bottom() + 16.0)
        .unwrap_or_else(|| (search_r.max.y - 8.0).min(window_rect.bottom() - 140.0));
    let max_h = (window_rect.bottom() - drop_y - 20.0).clamp(200.0, 560.0);

    if ui.input(|i| i.key_pressed(Key::Escape)) {
        state.search_dropdown_dismissed = true;
        return;
    }

    let filter_id = egui::Id::new("valor_search_filter_tab");
    let compact_id = egui::Id::new("valor_search_compact_mode");
    let sel_idx_id = egui::Id::new("valor_search_selected_idx");
    let expanded_id = egui::Id::new("valor_search_expanded_series");
    let last_q_id = egui::Id::new("valor_search_last_query");

    let mut filter_tab: SearchFilterTab = ui
        .ctx()
        .data(|d| d.get_temp(filter_id))
        .unwrap_or(SearchFilterTab::All);
    let mut compact: bool = ui.ctx().data(|d| d.get_temp(compact_id)).unwrap_or(false);
    let mut sel_idx: usize = ui.ctx().data(|d| d.get_temp(sel_idx_id)).unwrap_or(0);
    let mut expanded: HashSet<String> = ui
        .ctx()
        .data(|d| d.get_temp(expanded_id))
        .unwrap_or_default();
    let prev_q: String = ui.ctx().data(|d| d.get_temp(last_q_id)).unwrap_or_default();

    state.ensure_library_models(active_items, positions);
    let series_list = std::sync::Arc::clone(&state.library_cache.series);
    let dedup_items = std::sync::Arc::clone(&state.library_cache.active_items);

    let results = if q_raw.is_empty() {
        SearchResults {
            parsed: parse_search_query(""),
            series: Vec::new(),
            movies: Vec::new(),
            videos: Vec::new(),
            used_fallback: false,
        }
    } else {
        execute_tree_search(&q_raw, &series_list, &dedup_items)
    };

    if prev_q != q_raw {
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
    let total_count = s_count + m_count + v_count;

    let mut flat_rows: Vec<FlatRowKind> = Vec::new();
    if matches!(filter_tab, SearchFilterTab::All | SearchFilterTab::Series) {
        for ms in &results.series {
            flat_rows.push(FlatRowKind::Series {
                series_id: ms.card.series_key.clone(),
                title: ms.card.title.clone(),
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
        for mv in &results.movies {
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

    let card_bg = tokens.content_surface;
    let row_bg = tokens.field_fill;
    let row_sel_bg = tokens.accent.gamma_multiply(0.16);
    let accent = tokens.accent;

    let area_resp = egui::Area::new(egui::Id::new("valor_global_search_dropdown"))
        .order(egui::Order::Foreground)
        .fixed_pos(Pos2::new(drop_x, drop_y))
        .show(ui.ctx(), |ui| {
            Frame::new()
                .fill(card_bg)
                .stroke(Stroke::new(1.2, accent.gamma_multiply(0.75)))
                .corner_radius(CornerRadius { nw: 0, ne: 0, sw: 14, se: 14 })
                .shadow(egui::Shadow {
                    offset: [0, 12],
                    blur: 32,
                    spread: 0,
                    color: Color32::from_black_alpha(170),
                })
                .inner_margin(egui::Margin::ZERO)
                .show(ui, |ui| {
                    ui.set_width(drop_w);

                    Frame::new()
                        .inner_margin(egui::Margin::symmetric(16, 12))
                        .show(ui, |ui| {
                            ui.set_width(drop_w - 32.0);
                            if q_raw.is_empty() {
                                ui.label(
                                    RichText::new("Search your library")
                                        .size(13.5)
                                        .strong()
                                        .color(tokens.text_primary),
                                );
                                ui.add_space(8.0);
                                ui.horizontal_wrapped(|ui| {
                                    ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
                                    ui.label(
                                        RichText::new("Try:")
                                            .size(12.0)
                                            .color(tokens.text_tertiary),
                                    );
                                    for ex in ["the", "s1e1", "ep 12", "season 1"] {
                                        let (r, resp) = ui.allocate_exact_size(
                                            vec2(62.0, 26.0),
                                            Sense::click(),
                                        );
                                        if resp.hovered() {
                                            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                                        }
                                        ui.painter().rect(
                                            r,
                                            CornerRadius::same(13),
                                            if resp.hovered() {
                                                tokens.hover_fill
                                            } else {
                                                tokens.control_track
                                            },
                                            Stroke::new(1.0, tokens.card_border),
                                            StrokeKind::Inside,
                                        );
                                        ui.painter().text(
                                            r.center(),
                                            Align2::CENTER_CENTER,
                                            ex,
                                            FontId::proportional(12.0),
                                            tokens.text_primary,
                                        );
                                        if resp.clicked() {
                                            state.search_query = ex.to_string();
                                            state.search_dropdown_dismissed = false;
                                        }
                                    }
                                });
                            } else {
                                ui.horizontal(|ui| {
                                    ui.label(
                                        RichText::new(format!("Search results for “{q_raw}”"))
                                            .size(13.0)
                                            .color(tokens.text_secondary),
                                    );
                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        ui.label(
                                            RichText::new(format!(
                                                "{total_count} result{}",
                                                if total_count == 1 { "" } else { "s" }
                                            ))
                                            .size(12.0)
                                            .color(tokens.text_tertiary),
                                        );
                                    });
                                });

                                if results.used_fallback {
                                    ui.add_space(4.0);
                                    ui.label(
                                        RichText::new("No word-start matches — showing substring matches")
                                            .size(11.5)
                                            .color(accent),
                                    );
                                }

                                ui.add_space(10.0);

                                ui.horizontal_wrapped(|ui| {
                                    ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                                    let chips = [
                                        (SearchFilterTab::All, format!("All {total_count}")),
                                        (SearchFilterTab::Series, format!("Series {s_count}")),
                                        (SearchFilterTab::Movies, format!("Movies {m_count}")),
                                        (SearchFilterTab::Videos, format!("Videos {v_count}")),
                                    ];
                                    for (tab, lbl) in chips {
                                        let active = filter_tab == tab;
                                        let font = FontId::proportional(12.0);
                                        let galley = ui.painter().layout_no_wrap(
                                            lbl.clone(),
                                            font.clone(),
                                            tokens.text_primary,
                                        );
                                        let w = galley.size().x + 22.0;
                                        let (r, resp) =
                                            ui.allocate_exact_size(vec2(w, 28.0), Sense::click());
                                        if resp.hovered() {
                                            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                                        }
                                        let fill = if active {
                                            accent
                                        } else if resp.hovered() {
                                            tokens.hover_fill
                                        } else {
                                            tokens.control_track
                                        };
                                        let fg = if active {
                                            tokens.text_on_accent
                                        } else {
                                            tokens.text_secondary
                                        };
                                        ui.painter().rect(
                                            r,
                                            CornerRadius::same(14),
                                            fill,
                                            Stroke::new(
                                                1.0,
                                                if active { accent } else { tokens.card_border },
                                            ),
                                            StrokeKind::Inside,
                                        );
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
                            }
                        });

                    if !q_raw.is_empty() {
                        ui.painter().hline(
                            ui.available_rect_before_wrap().x_range(),
                            ui.cursor().top(),
                            Stroke::new(1.0, tokens.row_divider),
                        );

                        let body_max_h = (max_h - 130.0).max(120.0);
                        let row_h = if compact { 38.0 } else { 48.0 };
                        let ep_h = if compact { 30.0 } else { 36.0 };
                        let mut row_counter = 0usize;

                        egui::ScrollArea::vertical()
                            .id_salt("valor_search_tree_scroll")
                            .max_height(body_max_h)
                            .auto_shrink([false, true])
                            .show(ui, |ui| {
                                Frame::new()
                                    .inner_margin(egui::Margin::symmetric(14, 10))
                                    .show(ui, |ui| {
                                        ui.set_width(drop_w - 28.0);
                                        if total_count == 0 {
                                            ui.add_space(16.0);
                                            ui.vertical_centered(|ui| {
                                                ui.label(
                                                    RichText::new("No matching media found")
                                                        .size(13.5)
                                                        .color(tokens.text_secondary),
                                                );
                                            });
                                            ui.add_space(16.0);
                                            return;
                                        }

                                        if matches!(
                                            filter_tab,
                                            SearchFilterTab::All | SearchFilterTab::Series
                                        ) && !results.series.is_empty()
                                        {
                                            ui.horizontal(|ui| {
                                                ui.spacing_mut().item_spacing.x = 6.0;
                                                ui.label(
                                                    RichText::new("SERIES")
                                                        .size(11.0)
                                                        .strong()
                                                        .color(accent),
                                                );
                                                ui.label(
                                                    RichText::new(format!("{s_count}"))
                                                        .size(11.0)
                                                        .color(tokens.text_tertiary),
                                                );
                                            });
                                            ui.add_space(6.0);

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

                                                let fill = if is_sel {
                                                    row_sel_bg
                                                } else if resp.hovered() {
                                                    tokens.hover_fill
                                                } else {
                                                    row_bg
                                                };
                                                let stroke = if is_sel {
                                                    Stroke::new(1.0, accent)
                                                } else {
                                                    Stroke::new(1.0, tokens.card_border)
                                                };
                                                ui.painter().rect(
                                                    r,
                                                    CornerRadius::same(10),
                                                    fill,
                                                    stroke,
                                                    StrokeKind::Inside,
                                                );

                                                let arrow_r = Rect::from_min_size(
                                                    pos2(r.min.x + 8.0, r.center().y - 12.0),
                                                    vec2(22.0, 24.0),
                                                );
                                                ui.painter().text(
                                                    arrow_r.center(),
                                                    Align2::CENTER_CENTER,
                                                    if is_exp { "⌄" } else { "›" },
                                                    FontId::proportional(14.0),
                                                    tokens.text_secondary,
                                                );

                                                let badge_sz = if compact { 24.0 } else { 30.0 };
                                                let badge_r = Rect::from_min_size(
                                                    pos2(arrow_r.max.x + 6.0, r.center().y - badge_sz * 0.5),
                                                    vec2(badge_sz, badge_sz),
                                                );
                                                ui.painter().rect_filled(
                                                    badge_r,
                                                    CornerRadius::same(6),
                                                    letter_badge_color(&ms.card.title),
                                                );
                                                let letter = ms
                                                    .card
                                                    .title
                                                    .chars()
                                                    .find(|c| c.is_alphanumeric())
                                                    .unwrap_or('S')
                                                    .to_ascii_uppercase()
                                                    .to_string();
                                                ui.painter().text(
                                                    badge_r.center(),
                                                    Align2::CENTER_CENTER,
                                                    &letter,
                                                    FontId::new(13.0, FontFamily::Proportional),
                                                    Color32::WHITE,
                                                );

                                                let meta_txt = if ms.matched_by_episode {
                                                    format!(
                                                        "{} matching episode{}",
                                                        ms.episodes.len(),
                                                        if ms.episodes.len() == 1 { "" } else { "s" }
                                                    )
                                                } else {
                                                    format!(
                                                        "{}/{} watched · {} eps",
                                                        ms.card.watched_count,
                                                        ms.card.episode_count,
                                                        ms.card.episode_count
                                                    )
                                                };
                                                let meta_galley = ui.painter().layout_no_wrap(
                                                    meta_txt,
                                                    FontId::proportional(11.5),
                                                    accent,
                                                );
                                                let meta_w = meta_galley.size().x;
                                                ui.painter().galley(
                                                    pos2(r.max.x - 14.0 - meta_w, r.center().y - meta_galley.size().y * 0.5),
                                                    meta_galley,
                                                    accent,
                                                );

                                                let title_x = badge_r.max.x + 12.0;
                                                let title_job = build_highlighted_job(
                                                    &ms.card.title,
                                                    &ms.title_highlights,
                                                    FontId::proportional(13.5),
                                                    tokens.text_primary,
                                                    accent,
                                                );
                                                let title_galley = ui.painter().layout_job(title_job);
                                                ui.painter().galley(
                                                    pos2(title_x, r.center().y - title_galley.size().y * 0.5),
                                                    title_galley,
                                                    tokens.text_primary,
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
                                                                Stroke::new(1.0, tokens.divider),
                                                            );
                                                            ui.painter().text(
                                                                pos2(sr.min.x + 38.0, sr.center().y),
                                                                Align2::LEFT_CENTER,
                                                                format!("Season {}", ep.season),
                                                                FontId::proportional(11.0),
                                                                tokens.text_tertiary,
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
                                                            Stroke::new(1.0, tokens.divider),
                                                        );
                                                        ui.painter().line_segment(
                                                            [
                                                                pos2(tree_x, er.center().y),
                                                                pos2(tree_x + 12.0, er.center().y),
                                                            ],
                                                            Stroke::new(1.0, tokens.divider),
                                                        );

                                                        let card_r = Rect::from_min_max(
                                                            pos2(tree_x + 14.0, er.top() + 2.0),
                                                            pos2(er.max.x, er.bottom() - 2.0),
                                                        );
                                                        if ep_sel || e_resp.hovered() {
                                                            ui.painter().rect(
                                                                card_r,
                                                                CornerRadius::same(7),
                                                                if ep_sel {
                                                                    row_sel_bg
                                                                } else {
                                                                    tokens.hover_fill
                                                                },
                                                                if ep_sel {
                                                                    Stroke::new(1.0, accent)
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
                                                            FontId::new(11.5, FontFamily::Monospace),
                                                            accent,
                                                        );

                                                        let ep_title_job = build_highlighted_job(
                                                            &ep.item.title,
                                                            &ep.highlights,
                                                            FontId::proportional(12.5),
                                                            tokens.text_primary,
                                                            accent,
                                                        );
                                                        let ep_galley = ui.painter().layout_job(ep_title_job);
                                                        ui.painter().galley(
                                                            pos2(
                                                                card_r.min.x + 48.0,
                                                                card_r.center().y - ep_galley.size().y * 0.5,
                                                            ),
                                                            ep_galley,
                                                            tokens.text_primary,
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

                                                        let right_x = card_r.max.x - 10.0;
                                                        if watched {
                                                            ui.painter().text(
                                                                pos2(right_x, card_r.center().y),
                                                                Align2::RIGHT_CENTER,
                                                                format!("{rt}  ✓"),
                                                                FontId::proportional(11.5),
                                                                Color32::from_rgb(0x22, 0xC5, 0x5E),
                                                            );
                                                        } else if ratio > 0.01 {
                                                            ui.painter().text(
                                                                pos2(right_x - 42.0, card_r.center().y),
                                                                Align2::RIGHT_CENTER,
                                                                &rt,
                                                                FontId::proportional(11.5),
                                                                tokens.text_tertiary,
                                                            );
                                                            let bar_r = Rect::from_min_size(
                                                                pos2(right_x - 36.0, card_r.center().y - 2.0),
                                                                vec2(36.0, 4.0),
                                                            );
                                                            ui.painter().rect_filled(
                                                                bar_r,
                                                                CornerRadius::same(2),
                                                                tokens.control_track,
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
                                                                FontId::proportional(11.5),
                                                                tokens.text_tertiary,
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
                                                ui.add_space(6.0);
                                            }
                                        }

                                        let mut render_flat_group =
                                            |heading: &str, items: &[MatchedItem<'_>]| {
                                                if items.is_empty() {
                                                    return;
                                                }
                                                ui.add_space(6.0);
                                                ui.horizontal(|ui| {
                                                    ui.spacing_mut().item_spacing.x = 6.0;
                                                    ui.label(
                                                        RichText::new(heading)
                                                            .size(11.0)
                                                            .strong()
                                                            .color(accent),
                                                    );
                                                    ui.label(
                                                        RichText::new(format!("{}", items.len()))
                                                            .size(11.0)
                                                            .color(tokens.text_tertiary),
                                                    );
                                                });
                                                ui.add_space(6.0);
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
                                                    ui.painter().rect(
                                                        r,
                                                        CornerRadius::same(10),
                                                        if is_sel {
                                                            row_sel_bg
                                                        } else if resp.hovered() {
                                                            tokens.hover_fill
                                                        } else {
                                                            row_bg
                                                        },
                                                        Stroke::new(
                                                            1.0,
                                                            if is_sel {
                                                                accent
                                                            } else {
                                                                tokens.card_border
                                                            },
                                                        ),
                                                        StrokeKind::Inside,
                                                    );
                                                    let badge_sz = if compact { 24.0 } else { 30.0 };
                                                    let badge_r = Rect::from_min_size(
                                                        pos2(r.min.x + 12.0, r.center().y - badge_sz * 0.5),
                                                        vec2(badge_sz, badge_sz),
                                                    );
                                                    ui.painter().rect_filled(
                                                        badge_r,
                                                        CornerRadius::same(6),
                                                        letter_badge_color(&mi.item.title),
                                                    );
                                                    let letter = mi
                                                        .item
                                                        .title
                                                        .chars()
                                                        .find(|c| c.is_alphanumeric())
                                                        .unwrap_or('M')
                                                        .to_ascii_uppercase()
                                                        .to_string();
                                                    ui.painter().text(
                                                        badge_r.center(),
                                                        Align2::CENTER_CENTER,
                                                        &letter,
                                                        FontId::proportional(13.0),
                                                        Color32::WHITE,
                                                    );

                                                    let title_job = build_highlighted_job(
                                                        &mi.item.title,
                                                        &mi.highlights,
                                                        FontId::proportional(13.5),
                                                        tokens.text_primary,
                                                        accent,
                                                    );
                                                    let title_galley = ui.painter().layout_job(title_job);
                                                    ui.painter().galley(
                                                        pos2(
                                                            badge_r.max.x + 12.0,
                                                            r.center().y - title_galley.size().y * 0.5,
                                                        ),
                                                        title_galley,
                                                        tokens.text_primary,
                                                    );

                                                    let rt = fmt_runtime(mi.item.duration);
                                                    ui.painter().text(
                                                        pos2(r.max.x - 14.0, r.center().y),
                                                        Align2::RIGHT_CENTER,
                                                        &rt,
                                                        FontId::proportional(11.5),
                                                        tokens.text_tertiary,
                                                    );

                                                    if resp.clicked() {
                                                        state.search_dropdown_dismissed = true;
                                                        *action = ShellAction::PlayMedia(
                                                            PathBuf::from(&mi.item.file_path),
                                                        );
                                                    }
                                                    ui.add_space(6.0);
                                                }
                                            };

                                        if matches!(
                                            filter_tab,
                                            SearchFilterTab::All | SearchFilterTab::Movies
                                        ) {
                                            render_flat_group("MOVIES", &results.movies);
                                        }
                                        if matches!(
                                            filter_tab,
                                            SearchFilterTab::All | SearchFilterTab::Videos
                                        ) {
                                            render_flat_group("VIDEOS", &results.videos);
                                        }
                                    });
                            });

                        ui.painter().hline(
                            ui.available_rect_before_wrap().x_range(),
                            ui.cursor().top(),
                            Stroke::new(1.0, tokens.row_divider),
                        );

                        Frame::new()
                            .inner_margin(egui::Margin::symmetric(16, 8))
                            .show(ui, |ui| {
                                ui.set_width(drop_w - 32.0);
                                ui.horizontal(|ui| {
                                    ui.label(
                                        RichText::new("↑↓ move  ←→ expand  Enter open  Esc close")
                                            .size(11.0)
                                            .color(tokens.text_tertiary),
                                    );
                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        ui.spacing_mut().item_spacing.x = 8.0;
                                        for (is_c, lbl) in [(true, "Compact"), (false, "Comfortable")] {
                                            let act = compact == is_c;
                                            let w = if is_c { 68.0 } else { 90.0 };
                                            let (r, resp) =
                                                ui.allocate_exact_size(vec2(w, 24.0), Sense::click());
                                            if resp.hovered() {
                                                ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                                            }
                                            ui.painter().rect(
                                                r,
                                                CornerRadius::same(6),
                                                if act {
                                                    accent
                                                } else {
                                                    tokens.control_track
                                                },
                                                Stroke::NONE,
                                                StrokeKind::Inside,
                                            );
                                            ui.painter().text(
                                                r.center(),
                                                Align2::CENTER_CENTER,
                                                lbl,
                                                FontId::proportional(11.0),
                                                if act {
                                                    tokens.text_on_accent
                                                } else {
                                                    tokens.text_secondary
                                                },
                                            );
                                            if resp.clicked() {
                                                compact = is_c;
                                            }
                                        }
                                        ui.label(
                                            RichText::new(format!("{} rows shown", flat_rows.len()))
                                                .size(11.0)
                                                .color(tokens.text_tertiary),
                                        );
                                    });
                                });
                            });
                    }
                });
        });

    if state.search_dropdown_dismissed {
        state.close_popup();
        state.search_focused = false;
    }
    ui.ctx().data_mut(|d| {
        d.insert_temp(filter_id, filter_tab);
        d.insert_temp(compact_id, compact);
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
