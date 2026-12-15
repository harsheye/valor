// Analytics rail for the History page.
//
// Layout (Phase 3 target):
//   - One continuous top surface: Activity heatmap, a subtle separator, then
//     the Watch Time section with its smooth area chart.
//   - Most Watched card (3 visible rows, 62x36 thumbs, relative bars).
//   - History Tools card (icon tiles, separators, chevrons).
// All values are computed from `day_stats` / `most_watched` — nothing is
// hardcoded to the reference screenshot's example numbers.
use crate::history::data::{format_duration_short, HistoryDayStat, MostWatchedItem};
use crate::history::row::{HOVER, MUTED, TEXT};
use crate::texture_cache::LruTextureCache;
use chrono::{Datelike, Duration, Local, NaiveDate};
use egui::{pos2, vec2, Align2, Color32, CornerRadius, Rect, Sense, Stroke, StrokeKind, Ui};
use std::collections::HashMap;

pub const ACCENT: Color32 = Color32::from_rgb(0xFF, 0x30, 0x45);
pub const ACCENT_BRIGHT: Color32 = Color32::from_rgb(0xFF, 0x30, 0x45);
pub const HEAT_INACTIVE: Color32 = Color32::from_rgb(0x25, 0x25, 0x27);
pub const HEAT_LOW: Color32 = Color32::from_rgb(0x42, 0x1A, 0x21);
pub const HEAT_MEDIUM: Color32 = Color32::from_rgb(0x78, 0x23, 0x2E);
pub const HEAT_HIGH: Color32 = Color32::from_rgb(0xB7, 0x23, 0x36);
pub const HEAT_MAX: Color32 = Color32::from_rgb(0xFF, 0x30, 0x45);

// Phase 3 analytics-local palette (scoped to this rail; shared row tokens untouched).
const AN_CARD: Color32 = Color32::from_rgb(0x14, 0x14, 0x16);
const AN_BORDER: Color32 = Color32::from_rgb(0x27, 0x27, 0x2B);
const AN_SEP: Color32 = Color32::from_rgb(0x27, 0x27, 0x2B);
const AN_TILE: Color32 = Color32::from_rgb(0x20, 0x20, 0x23);
const AN_TOOLTIP_BG: Color32 = Color32::from_rgb(0x20, 0x20, 0x23);
const AN_TOOLTIP_BORDER: Color32 = Color32::from_rgb(0x30, 0x30, 0x33);
const AN_TRACK: Color32 = Color32::from_rgb(0x27, 0x27, 0x2B);
const AN_SUCCESS: Color32 = Color32::from_rgb(0x65, 0xC9, 0x90);
const AN_NEGATIVE: Color32 = Color32::from_rgb(0xEF, 0x66, 0x72);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RangeKind {
    Days7,
    #[default]
    Days30,
    Days90,
    Year,
    AllTime,
}

impl RangeKind {
    pub fn label(self) -> &'static str {
        match self {
            RangeKind::Days7 => "Last 7 days",
            RangeKind::Days30 => "Last 30 days",
            RangeKind::Days90 => "Last 90 days",
            RangeKind::Year => "Last year",
            RangeKind::AllTime => "All time",
        }
    }
    pub fn days(self) -> i64 {
        match self {
            RangeKind::Days7 => 7,
            RangeKind::Days30 => 30,
            RangeKind::Days90 => 90,
            RangeKind::Year => 365,
            // Practical cap for the "all time" window (~10 years of daily buckets).
            RangeKind::AllTime => 3650,
        }
    }
    pub fn all() -> [RangeKind; 5] {
        [
            RangeKind::Days7,
            RangeKind::Days30,
            RangeKind::Days90,
            RangeKind::Year,
            RangeKind::AllTime,
        ]
    }
}

pub enum RailOutcome {
    None,
    ToggleDay(NaiveDate),
    SelectRange(RangeKind),
    ExportHistory,
    ClearHistory,
    SyncHistory,
    OpenMostWatched(String),
}

fn r(v: f32) -> CornerRadius {
    CornerRadius::same(v.round() as u8)
}

fn font(size: f32, semi: bool) -> egui::FontId {
    // Reference typeface is Inter (neutral grotesque). Only Inter Regular is
    // bundled, so semibold requests map to the same family; callers use size
    // and colour for hierarchy.
    let _ = semi;
    egui::FontId::new(size, egui::FontFamily::Proportional)
}

fn text_w(ui: &Ui, t: &str, f: &egui::FontId) -> f32 {
    ui.ctx().fonts_mut(|fu| fu.layout_no_wrap(t.to_string(), f.clone(), TEXT).size().x)
}

fn ellipsize(ui: &Ui, text: &str, f: &egui::FontId, max_w: f32) -> String {
    if max_w < 24.0 {
        return String::new();
    }
    if text_w(ui, text, f) <= max_w {
        return text.to_string();
    }
    let chars: Vec<char> = text.chars().collect();
    let mut lo = 1usize;
    let mut hi = chars.len();
    let mut best = "…".to_string();
    while lo < hi {
        let mid = lo + (hi - lo + 1) / 2;
        let cand = format!("{}…", chars.iter().take(mid).collect::<String>());
        if text_w(ui, &cand, f) <= max_w {
            best = cand;
            lo = mid + 1;
        } else {
            hi = mid - 1;
        }
    }
    best
}

fn heat_color(secs: u32, max_secs: u32) -> Color32 {
    if secs == 0 {
        return HEAT_INACTIVE;
    }
    let ratio = if max_secs == 0 { 0.0 } else { secs as f32 / max_secs as f32 };
    if ratio < 0.15 {
        HEAT_LOW
    } else if ratio < 0.45 {
        HEAT_MEDIUM
    } else if ratio < 0.75 {
        HEAT_HIGH
    } else {
        HEAT_MAX
    }
}

struct HoverTip {
    rect: Rect,
    title: String,
    lines: Vec<String>,
    anchor_top: bool,
}

fn paint_tooltip(ui: &mut Ui, tip: &HoverTip, bounds: Rect) {
    let tf = font(11.5, false);
    let hf = font(11.5, true);
    let inner_w = tip
        .lines
        .iter()
        .map(|l| text_w(ui, l, &tf))
        .chain(std::iter::once(text_w(ui, &tip.title, &hf)))
        .fold(0.0f32, f32::max);
    let w = inner_w + 20.0;
    let h = 14.0 + tip.lines.len() as f32 * 16.0 + 16.0;
    let mut x = tip.rect.center().x - w * 0.5;
    x = x.clamp(bounds.min.x + 4.0, (bounds.max.x - w - 4.0).max(bounds.min.x + 4.0));
    let mut y = if tip.anchor_top {
        tip.rect.min.y - h - 6.0
    } else {
        tip.rect.max.y + 6.0
    };
    if y + h > bounds.max.y {
        y = bounds.max.y - h - 4.0;
    }
    if y < bounds.min.y {
        y = bounds.min.y + 4.0;
    }
    let tr = Rect::from_min_size(pos2(x, y), vec2(w, h));
    let p = ui.painter().clone();
    p.rect_filled(tr, r(7.0), AN_TOOLTIP_BG);
    p.rect_stroke(tr, r(7.0), Stroke::new(1.0, AN_TOOLTIP_BORDER), StrokeKind::Inside);
    let mut ly = tr.min.y + 8.0;
    p.text(pos2(tr.min.x + 10.0, ly + 7.0), Align2::LEFT_CENTER, &tip.title, hf, TEXT);
    ly += 18.0;
    for line in &tip.lines {
        p.text(pos2(tr.min.x + 10.0, ly + 7.0), Align2::LEFT_CENTER, line, tf.clone(), MUTED);
        ly += 16.0;
    }
}

/// Compact transparent period selector ("Last 30 days ⌄"). Hover gets a subtle
/// dark surface; there is no permanent border or button chrome.
fn range_dropdown(ui: &mut Ui, rect: Rect, current: RangeKind) -> Option<RangeKind> {
    let resp = ui.allocate_rect(rect, Sense::click());
    let p = ui.painter().clone();
    if resp.hovered() {
        p.rect_filled(rect, r(6.0), Color32::from_rgb(0x1F, 0x1F, 0x22));
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let f = font(11.5, false);
    let label_color = if resp.hovered() { TEXT } else { MUTED };
    p.text(
        pos2(rect.max.x - 16.0, rect.center().y),
        Align2::RIGHT_CENTER,
        current.label(),
        f.clone(),
        label_color,
    );
    let c = pos2(rect.max.x - 8.0, rect.center().y);
    crate::icons::paint_asset(&p, Rect::from_center_size(c, vec2(18., 18.)), "caret-down", label_color);
    let mut chosen = None;
    super::netflix::history_menu(&resp).show(|menu| {
        menu.set_min_width(150.0);
        for opt in RangeKind::all() {
            if super::netflix::menu_item(menu, "clock-counter-clockwise", opt.label(), opt == current) {
                chosen = Some(opt);
                menu.close();
            }
        }
    });
    chosen
}


/// Number of days to render in the heatmap for `range`, bounded by the
/// actual data span so All Time never invents empty years of cells.
pub(super) fn activity_days(range: RangeKind, stats: &HashMap<NaiveDate, HistoryDayStat>, today: NaiveDate) -> i64 {
    if range == RangeKind::AllTime {
        stats.keys().min().map_or(1, |first| (today - *first).num_days() + 1).max(1)
    } else {
        range.days()
    }
}

pub(super) fn activity_height(days: i64) -> f32 {
    heatmap_height(if days <= 7 { RangeKind::Days7 } else { RangeKind::Days30 })
}

fn card_frame(ui: &mut Ui, rect: Rect) -> egui::Painter {
    let p = ui.painter().clone();
    super::row::paint_rounded_h_gradient(&p, rect, r(11.), Color32::from_rgb(35, 25, 34), AN_CARD);
    p.rect_stroke(rect, r(11.0), Stroke::new(1.0, AN_BORDER), StrokeKind::Inside);
    p
}

pub fn rail_card_height(range: RangeKind, most_count: usize, has_trakt: bool) -> f32 {
    heatmap_height(range)
        + chart_height()
        + 12.0
        + most_height(most_count)
        + 12.0
        + tools_height(has_trakt)
}

/// Content-driven Activity height. Standard calendar ranges share one
/// compact height (heading + 7 rows + date labels);
/// Last 7 days uses a dedicated horizontal strip and is shorter.
pub fn heatmap_height(range: RangeKind) -> f32 {
    match range {
        RangeKind::Days7 => 118.0,
        _ => 188.0,
    }
}

/// Watch Time section: heading + value + comparison + 84px chart.
pub fn chart_height() -> f32 {
    178.0
}

pub fn most_height(count: usize) -> f32 {
    let visible = count.min(3);
    if visible == 0 {
        return 72.0;
    }
    // header (36) + rows (44h 16:9 thumbs, 8 gap) + bottom pad (12)
    36.0 + visible as f32 * 44.0 + (visible - 1) as f32 * 8.0 + 12.0
}

pub fn tools_height(_has_trakt: bool) -> f32 {
    // header (34) + 3 rows (52 pitch) + bottom pad (12)
    34.0 + 3.0 * 52.0 + 12.0
}

/// Columns cover whole Monday-aligned weeks. Short ranges use a single row.
#[derive(Debug, Clone, Copy)]
pub struct HeatPlan {
    pub cols: usize,
    pub pitch: f32,
    pub bucket_days: i64,
}

pub fn plan_heatmap(days: i64, width: f32, today: NaiveDate) -> HeatPlan {
    let days = days.max(1);
    let (cols, bucket_days) = if days <= 7 {
        (days, 1)
    } else {
        let start = today - Duration::days(days - 1);
        let offset = start.weekday().num_days_from_monday() as i64;
        let weeks = (offset + days + 6) / 7;
        let capacity = ((width + 3.) / 12.).floor().max(1.) as i64;
        let group = (weeks + capacity - 1) / capacity;
        ((weeks + group - 1) / group, group * 7)
    };
    HeatPlan { cols: cols as usize, pitch: (width + 3.) / cols as f32, bucket_days }
}

fn monotone_samples(values: &[f32], x_of: impl Fn(usize) -> f32) -> Vec<egui::Pos2> {
    let n = values.len();
    if n == 0 {
        return Vec::new();
    }
    if n == 1 {
        return vec![pos2(x_of(0), values[0].max(0.0))];
    }
    if n == 2 {
        return vec![pos2(x_of(0), values[0].max(0.0)), pos2(x_of(1), values[1].max(0.0))];
    }
    let dx = (x_of(1) - x_of(0)).max(f32::EPSILON);
    let secant: Vec<f32> = (0..n - 1).map(|i| (values[i + 1] - values[i]) / dx).collect();
    let mut m = vec![0.0f32; n];
    m[0] = secant[0];
    m[n - 1] = secant[n - 2];
    for i in 1..n - 1 {
        let (d0, d1) = (secant[i - 1], secant[i]);
        if d0 * d1 <= 0.0 {
            m[i] = 0.0;
        } else {
            m[i] = 2.0 / (1.0 / d0 + 1.0 / d1);
        }
    }
    const SAMPLES: usize = 8;
    let mut out: Vec<egui::Pos2> = Vec::with_capacity((n - 1) * SAMPLES + 1);
    for i in 0..n - 1 {
        let (v0, v1) = (values[i], values[i + 1]);
        let (m0, m1) = (m[i] * dx, m[i + 1] * dx);
        for s in 0..SAMPLES {
            let t = s as f32 / SAMPLES as f32;
            let t2 = t * t;
            let t3 = t2 * t;
            let h00 = 2.0 * t3 - 3.0 * t2 + 1.0;
            let h10 = t3 - 2.0 * t2 + t;
            let h01 = -2.0 * t3 + 3.0 * t2;
            let h11 = t3 - t2;
            let v = (h00 * v0 + h10 * m0 + h01 * v1 + h11 * m1).max(0.0);
            out.push(pos2(x_of(i) + t * dx, v));
        }
    }
    out.push(pos2(x_of(n - 1), values[n - 1].max(0.0)));
    out
}

#[allow(clippy::too_many_arguments)]
pub fn render_analytics_panel(
    ui: &mut Ui,
    textures: &mut LruTextureCache,
    rect: Rect,
    day_stats: &HashMap<NaiveDate, HistoryDayStat>,
    most_watched: &[MostWatchedItem],
    range: RangeKind,
    selected_day: Option<NaiveDate>,
    trakt_connected: bool,
    _scale: f32,
) -> RailOutcome {
    let mut outcome = RailOutcome::None;
    let pad = 14.0;
    let inner_x = rect.min.x + pad;
    let inner_r = rect.max.x - pad;
    let today = Local::now().date_naive();
    let days = activity_days(range, day_stats, today);
    let end = today;
    let start = today - Duration::days(days - 1);

    // =====================================================================
    // Shared top surface: Activity + separator + Watch Time
    // =====================================================================
    let hm_h = activity_height(days);
    let wt_h = chart_height();
    let top_h = hm_h + wt_h;
    let top_rect = Rect::from_min_size(pos2(rect.min.x, rect.min.y), vec2(rect.width(), top_h));
    card_frame(ui, top_rect);
    let p = ui.painter().clone();

    // ----- Activity -----
    p.text(
        pos2(inner_x, top_rect.min.y + 20.0),
        Align2::LEFT_CENTER,
        "Activity",
        font(16.0, true),
        TEXT,
    );
    let dd_rect = Rect::from_min_size(pos2(inner_r - 104.0, top_rect.min.y + 9.0), vec2(104.0, 22.0));
    if let Some(sel) = range_dropdown(ui, dd_rect, range) {
        outcome = RailOutcome::SelectRange(sel);
    }

    let strip = days <= 7;
    let grid_x = inner_x + if strip { 0. } else { 29. };
    let grid_y = top_rect.top() + if strip { 38. } else { 40. };
    let plan = plan_heatmap(days, inner_r - grid_x, today);
    let origin = if strip { start } else { start - Duration::days(start.weekday().num_days_from_monday() as i64) };
    let rows = if strip { 1 } else { 7 };
    let mut cells = Vec::with_capacity(plan.cols * rows);
    let mut peak = 1;
    for col in 0..plan.cols {
        for row in 0..rows {
            let first = origin + Duration::days(col as i64 * plan.bucket_days + row as i64);
            let mut date = first;
            let mut secs = 0u32;
            let mut sessions = 0u32;
            let mut dates = Vec::new();
            while date <= end && (date - first).num_days() < plan.bucket_days {
                if date >= start {
                    dates.push(date);
                    if let Some(stat) = day_stats.get(&date) {
                        secs = secs.saturating_add(stat.watch_secs);
                        sessions = sessions.saturating_add(stat.session_count);
                    }
                }
                date += Duration::days(7);
            }
            if !dates.is_empty() {
                peak = peak.max(secs);
                cells.push((col, row, dates, secs, sessions));
            }
        }
    }

    let small = font(10., false);
    if !strip {
        for (row, day) in ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"].iter().enumerate() {
            p.text(pos2(inner_x, grid_y + 7. + row as f32 * 17.), Align2::LEFT_CENTER, day, small.clone(), MUTED);
        }
        let y = grid_y + 132.;
        let left = p.text(pos2(grid_x, y), Align2::LEFT_CENTER, start.format("%d %b %y").to_string(), small.clone(), MUTED);
        let right = p.text(pos2(inner_r, y), Align2::RIGHT_CENTER, end.format("%d %b %y").to_string(), small.clone(), MUTED);
        let weeks = plan.bucket_days / 7;
        let label = if weeks > 1 { format!("{weeks} wk / col") } else { "Weekly".to_owned() };
        if text_w(ui, &label, &small) + 12. <= right.left() - left.right() {
            p.text(pos2((left.right() + right.left()) * 0.5, y), Align2::CENTER_CENTER, label, small.clone(), MUTED);
        }
    }
    let mut tip = None;
    for (col, row, dates, secs, sessions) in cells {
        let day = dates[0];
        let x = grid_x + col as f32 * plan.pitch;
        let y = grid_y + row as f32 * 17.;
        let tile = Rect::from_min_size(pos2(x, y), vec2(plan.pitch - 3., if strip { 64. } else { 14. }));
        let single = dates.len() == 1;
        let resp = ui.interact(tile, ui.id().with(("history_activity", day)), if single { Sense::click() } else { Sense::hover() });
        let fill = heat_color(secs, peak);
        if strip {
            let shade = super::row::lerp_color(AN_CARD, fill, 0.48);
            super::row::paint_rounded_h_gradient(&p, tile, r(7.), shade, fill);
        } else {
            p.rect_filled(tile, r(3.), fill);
        }
        if days == 1 {
            let left = x + 13.;
            p.text(pos2(left, y + 21.), Align2::LEFT_CENTER, day.format("%a, %d %b %Y").to_string(),
                font(13., true), TEXT);
            let label = if sessions == 1 { "1 session".to_owned() } else { format!("{sessions} sessions") };
            p.text(pos2(left, y + 43.), Align2::LEFT_CENTER, label, font(11., false), TEXT);
            p.text(pos2(tile.right() - 13., tile.center().y), Align2::RIGHT_CENTER,
                format_duration_short(secs), font(18., true), TEXT);
        } else if strip {
            let cx = tile.center().x;
            let color = if secs > 0 { Color32::WHITE } else { MUTED };
            p.text(pos2(cx, y + 13.), Align2::CENTER_CENTER, day.format("%a").to_string(), small.clone(), color);
            p.text(pos2(cx, y + 32.), Align2::CENTER_CENTER, day.format("%d").to_string(), font(16., true), TEXT);
            p.text(pos2(cx, y + 51.), Align2::CENTER_CENTER, day.format("%b").to_string(), small.clone(), color);
        }
        let selected = selected_day.is_some_and(|d| dates.contains(&d));
        if selected || resp.hovered() {
            p.rect_stroke(tile, r(if strip { 7. } else { 3. }), Stroke::new(if selected { 2. } else { 1. }, TEXT), StrokeKind::Inside);
        }
        if resp.hovered() {
            if single { ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand); }
            let title = if single { day.format("%a %d %b %Y").to_string() } else {
                format!("{}s · {} – {}", day.format("%a"), day.format("%d %b %y"), dates.last().unwrap().format("%d %b %y"))
            };
            tip = Some(HoverTip { rect: tile, title, lines: vec![
                format!("Watch time  {}", format_duration_short(secs)), format!("Sessions  {sessions}")
            ], anchor_top: row > 3 });
        }
        if single && resp.clicked() { outcome = RailOutcome::ToggleDay(day); }
    }

    // ----- Separator between Activity and Watch Time -----
    let wt_top = top_rect.min.y + hm_h;
    let wt_rect = Rect::from_min_size(pos2(top_rect.min.x, wt_top), vec2(top_rect.width(), wt_h));
    p.line_segment(
        [pos2(inner_x, wt_top + 0.5), pos2(inner_r, wt_top + 0.5)],
        Stroke::new(1.0, AN_SEP),
    );

    // ----- Watch Time -----
    p.text(
        pos2(inner_x, wt_top + 20.0),
        Align2::LEFT_CENTER,
        "Watch Time",
        font(16.0, true),
        TEXT,
    );
    let dd2 = Rect::from_min_size(pos2(inner_r - 104.0, wt_top + 9.0), vec2(104.0, 22.0));
    if let Some(sel) = range_dropdown(ui, dd2, range) {
        outcome = RailOutcome::SelectRange(sel);
    }

    let secs_in = |from: NaiveDate, to: NaiveDate| -> u32 {
        day_stats
            .values()
            .filter(|st| st.date >= from && st.date <= to)
            .map(|st| st.watch_secs)
            .sum()
    };
    let (cur_secs, prev_secs, show_delta) = if range == RangeKind::AllTime {
        let first = day_stats.keys().min().copied().unwrap_or(today);
        (secs_in(first, end), 0, false)
    } else {
        (secs_in(start, end), secs_in(start - Duration::days(days), start - Duration::days(1)), true)
    };
    p.text(
        pos2(inner_x, wt_top + 44.0),
        Align2::LEFT_CENTER,
        format_duration_short(cur_secs),
        font(25.0, true),
        TEXT,
    );
    let (dtxt, dcol) = if show_delta {
        delta_label(cur_secs, prev_secs)
    } else if day_stats.is_empty() {
        ("No activity yet".to_owned(), MUTED)
    } else {
        (format!("Since {}", start.format("%d %b %Y")), MUTED)
    };
    if !dtxt.is_empty() {
        p.text(
            pos2(inner_x, wt_top + 66.0),
            Align2::LEFT_CENTER,
            dtxt,
            font(11.5, false),
            dcol,
        );
    }

    // Chart points: daily, or weekly buckets for very long ranges so "All
    // time" stays renderable. Values are accumulated watch seconds (already
    // seek/replay-safe in the snapshot builder) — never playback position.
    let chart_w = (inner_r - inner_x).max(1.0);
    let target_points = (chart_w / 5.0).ceil().max(7.0) as i64;
    let bucket: i64 = if days <= target_points { 1 } else { ((days + target_points - 1) / target_points).max(1) };
    let mut points: Vec<(NaiveDate, u32)> = Vec::new();
    {
        let mut d = start;
        while d <= end {
            let bucket_end = (d + Duration::days(bucket - 1)).min(end);
            let secs: u32 = (0..bucket)
                .map(|i| day_stats.get(&(d + Duration::days(i))).map(|st| st.watch_secs).unwrap_or(0))
                .sum();
            points.push((d, secs));
            d = bucket_end + Duration::days(1);
        }
    }
    if points.is_empty() {
        points.push((today, 0));
    }

    let chart_top = wt_top + 80.0;
    let chart_bot = wt_rect.max.y - 10.0;
    let chart_h = (chart_bot - chart_top).max(20.0);
    let max_v = points.iter().map(|(_, v)| *v).max().unwrap_or(0).max(1) as f32;
    let n = points.len();
    let x_of = |i: usize| -> f32 {
        if n <= 1 {
            (inner_x + inner_r) * 0.5
        } else {
            inner_x + (i as f32 / (n - 1) as f32) * (inner_r - inner_x)
        }
    };
    let y_of = |v: f32| chart_bot - (v.max(0.0) / max_v) * chart_h;

    p.line_segment([pos2(inner_x, chart_bot + 0.5), pos2(inner_r, chart_bot + 0.5)], Stroke::new(1.0, AN_SEP));
    let values: Vec<f32> = points.iter().map(|(_, v)| *v as f32).collect();
    let sampled = monotone_samples(&values, &x_of);
    let line_pts: Vec<egui::Pos2> = sampled.iter().map(|s| pos2(s.x, y_of(s.y))).collect();

    // Gradient area fill following the curve (3-row strips: strong under the
    // curve, fainter mid-way, ~transparent at the baseline).
    if line_pts.len() >= 2 {
        let mut mesh = egui::epaint::Mesh::default();
        let top_c = Color32::from_rgba_unmultiplied(0xFF, 0x30, 0x45, 84);
        let mid_c = Color32::from_rgba_unmultiplied(0xFF, 0x30, 0x45, 38);
        let bot_c = Color32::from_rgba_unmultiplied(0xFF, 0x30, 0x45, 4);
        for pair in line_pts.windows(2) {
            let (a, b) = (pair[0], pair[1]);
            let am = pos2(a.x, a.y + (chart_bot - a.y) * 0.55);
            let bm = pos2(b.x, b.y + (chart_bot - b.y) * 0.55);
            let ab = pos2(a.x, chart_bot);
            let bb = pos2(b.x, chart_bot);
            let base = mesh.vertices.len() as u32;
            for (pos, color) in [(a, top_c), (b, top_c), (bm, mid_c), (am, mid_c), (ab, bot_c), (bb, bot_c)] {
                mesh.vertices.push(egui::epaint::Vertex { pos, uv: egui::epaint::WHITE_UV, color });
            }
            mesh.indices.extend_from_slice(&[
                base, base + 1, base + 2, base, base + 2, base + 3,
                base + 3, base + 2, base + 5, base + 3, base + 5, base + 4,
            ]);
        }
        let clip = p.clip_rect();
        let chart_clip = Rect::from_min_max(pos2(inner_x, chart_top - 4.0), pos2(inner_r, chart_bot + 1.0));
        p.with_clip_rect(wt_rect.intersect(clip).intersect(chart_clip)).add(egui::Shape::mesh(mesh));
        p.add(egui::Shape::line(line_pts.clone(), Stroke::new(2.2, ACCENT)));
    }

    if n == 1 && points[0].1 > 0 {
        let center = x_of(0);
        let bar = Rect::from_min_max(pos2(center - 17., y_of(values[0])), pos2(center + 17., chart_bot));
        super::row::paint_rounded_v_gradient(&p, bar, r(5.), ACCENT, HEAT_MEDIUM);
    }
    if let Some(tip) = tip { paint_tooltip(ui, &tip, top_rect); }

    // Hover: nearest data point, subtle guide + dot + compact tooltip.
    let chart_rect = Rect::from_min_max(pos2(inner_x, chart_top), pos2(inner_r, chart_bot));
    if let Some(pos) = ui.input(|i| i.pointer.hover_pos()) {
        if chart_rect.contains(pos) && n >= 1 {
            let frac = ((pos.x - inner_x) / (inner_r - inner_x).max(1.0)).clamp(0.0, 1.0);
            let idx = if n <= 1 { 0 } else { (frac * (n - 1) as f32).round() as usize };
            let idx = idx.min(n - 1);
            let (d, secs) = points[idx];
            let pt = pos2(x_of(idx), y_of(secs as f32));
            p.line_segment(
                [pos2(pt.x, chart_top), pos2(pt.x, chart_bot)],
                Stroke::new(1.0, Color32::from_white_alpha(60)),
            );
            p.circle_filled(pt, 3.5, ACCENT);
            p.circle_stroke(pt, 3.5, Stroke::new(1.5, AN_CARD));
            let title = if bucket > 1 {
                let bend = (d + Duration::days(bucket - 1)).min(end);
                format!("{} – {}", d.format("%d %b %Y"), bend.format("%d %b %Y"))
            } else {
                d.format("%d %B %Y").to_string()
            };
            let tip = HoverTip {
                rect: Rect::from_center_size(pt, vec2(8.0, 8.0)),
                title,
                lines: vec![format!("Watch time:  {}", format_duration_short(secs))],
                anchor_top: true,
            };
            paint_tooltip(ui, &tip, top_rect);
        }
    }

    // =====================================================================
    // Most Watched
    // =====================================================================
    let mw_h = most_height(most_watched.len());
    let mw_rect = Rect::from_min_size(
        pos2(rect.min.x, top_rect.max.y + 10.0),
        vec2(rect.width(), mw_h),
    );
    card_frame(ui, mw_rect);
    let p = ui.painter().clone();
    p.text(
        pos2(inner_x, mw_rect.min.y + 20.0),
        Align2::LEFT_CENTER,
        "Most Watched",
        font(16.0, true),
        TEXT,
    );
    let dd3 = Rect::from_min_size(pos2(inner_r - 104.0, mw_rect.min.y + 9.0), vec2(104.0, 22.0));
    if let Some(sel) = range_dropdown(ui, dd3, range) {
        outcome = RailOutcome::SelectRange(sel);
    }

    if most_watched.is_empty() {
        p.text(
            pos2(inner_x, mw_rect.min.y + 46.0),
            Align2::LEFT_CENTER,
            "Nothing watched yet — your top titles will appear here.",
            font(11.5, false),
            MUTED,
        );
    } else {
        // Relative metric: each item's accumulated watch time normalised
        // against the top item in the selected period (not a completion %).
        // Zero-watch items cannot appear here (filtered upstream), and a zero
        // ratio draws no fill — no artificial minimum.
        let max_w = most_watched.iter().map(|m| m.watched_secs).max().unwrap_or(1).max(1) as f32;
        let mut ry = mw_rect.min.y + 36.0;
        for m in most_watched.iter().take(3) {
            let row_h = 44.0;
            let row_rect = Rect::from_min_size(pos2(inner_x, ry), vec2(inner_r - inner_x, row_h));
            let resp = ui.allocate_rect(row_rect, Sense::click());
            if resp.hovered() {
                p.rect_filled(row_rect, r(8.0), HOVER);
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            // Thumbnail spans the text + bar block (62x36).
            let trect = Rect::from_min_size(pos2(row_rect.min.x, ry + 1.0), vec2(78.0, 44.0));
            paint_small_thumb(ui, textures, trect, m);
            let tx = trect.max.x + 11.0;
            let title_f = font(12.5, true);
            let dur_f = font(11.5, false);
            let dur = format_duration_short(m.watched_secs);
            let dur_w = text_w(ui, &dur, &dur_f);
            let title_max = (inner_r - dur_w - 10.0 - tx).max(30.0);
            let title_disp = ellipsize(ui, &m.title, &title_f, title_max);
            p.text(pos2(tx, ry + 10.0), Align2::LEFT_CENTER, title_disp, title_f, TEXT);
            p.text(pos2(inner_r, ry + 10.0), Align2::RIGHT_CENTER, &dur, dur_f, MUTED);
            // Relative progress indicator directly beneath title/duration.
            let bw = (inner_r - tx).max(20.0);
            let bar_rect = Rect::from_min_size(pos2(tx, ry + 27.0), vec2(bw, 5.0));
            p.rect_filled(bar_rect, r(2.5), AN_TRACK);
            let ratio = if max_w > 0.0 { m.watched_secs as f32 / max_w } else { 0.0 };
            if ratio > 0.0 {
                let fw = bw * ratio.clamp(0.0, 1.0);
                p.rect_filled(Rect::from_min_size(bar_rect.min, vec2(fw, 5.0)), r(2.5), ACCENT);
            }
            let resp = resp.on_hover_text(&m.title);
            if resp.clicked() && !m.fingerprint.is_empty() {
                outcome = RailOutcome::OpenMostWatched(m.fingerprint.clone());
            }
            ry += row_h + 8.0;
        }
    }

    // =====================================================================
    // History Tools
    // =====================================================================
    let th_h = tools_height(trakt_connected);
    let th_rect = Rect::from_min_size(
        pos2(rect.min.x, mw_rect.max.y + 10.0),
        vec2(rect.width(), th_h),
    );
    card_frame(ui, th_rect);
    let p = ui.painter().clone();
    p.text(
        pos2(inner_x, th_rect.min.y + 20.0),
        Align2::LEFT_CENTER,
        "History Tools",
        font(16.0, true),
        TEXT,
    );
    let tools: Vec<(&str, &str, ToolKind)> = vec![
        ("Export History", "Save as JSON, CSV or TXT", ToolKind::Export),
        ("Clear History", "Remove all watch records", ToolKind::Clear),
        ("Merge/Sync History", "Sync from other devices", ToolKind::Sync),
    ];
    let mut ty = th_rect.min.y + 34.0;
    let row_h = 52.0;
    for (i, (title, desc, kind)) in tools.iter().enumerate() {
        let row_rect = Rect::from_min_size(pos2(inner_x, ty), vec2(inner_r - inner_x, row_h));
        let resp = ui.allocate_rect(row_rect, Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
        if resp.hovered() {
            p.rect_filled(row_rect, r(8.0), HOVER);
        }
        // Icon tile with subtle square background.
        let tile = Rect::from_min_size(pos2(row_rect.min.x, row_rect.center().y - 16.0), vec2(32.0, 32.0));
        p.rect_filled(tile, r(7.0), AN_TILE);
        p.rect_stroke(tile, r(7.0), Stroke::new(1.0, AN_SEP), StrokeKind::Inside);
        draw_tool_icon(&p, tile.center(), *kind);
        let tx2 = tile.max.x + 11.0;
        p.text(pos2(tx2, row_rect.min.y + 17.0), Align2::LEFT_CENTER, *title, font(12.5, true), TEXT);
        p.text(pos2(tx2, row_rect.min.y + 34.0), Align2::LEFT_CENTER, *desc, font(11.0, false), MUTED);
        draw_chev_right(&p, pos2(row_rect.max.x - 8.0, row_rect.center().y));
        if resp.clicked() {
            outcome = match kind {
                ToolKind::Export => RailOutcome::ExportHistory,
                ToolKind::Clear => RailOutcome::ClearHistory,
                ToolKind::Sync => RailOutcome::SyncHistory,
            };
        }
        ty += row_h;
        if i + 1 < tools.len() {
            p.line_segment(
                [pos2(inner_x, ty + 0.5), pos2(inner_r, ty + 0.5)],
                Stroke::new(1.0, AN_SEP),
            );
        }
    }

    outcome
}

#[derive(Clone, Copy)]
enum ToolKind {
    Export,
    Clear,
    Sync,
}

fn draw_chev_right(p: &egui::Painter, c: egui::Pos2) {
    crate::icons::paint_asset(p, Rect::from_center_size(c, vec2(18., 18.)), "caret-right", MUTED);
}

fn draw_tool_icon(p: &egui::Painter, c: egui::Pos2, kind: ToolKind) {
    let s = Stroke::new(1.6, MUTED);
    match kind {
        ToolKind::Export => {
            p.line_segment([pos2(c.x, c.y - 7.0), pos2(c.x, c.y + 4.0)], s);
            p.line_segment([pos2(c.x - 3.5, c.y + 0.5), pos2(c.x, c.y + 5.0)], s);
            p.line_segment([pos2(c.x + 3.5, c.y + 0.5), pos2(c.x, c.y + 5.0)], s);
            p.line_segment([pos2(c.x - 6.0, c.y + 7.0), pos2(c.x + 6.0, c.y + 7.0)], s);
        }
        ToolKind::Clear => { crate::icons::paint_asset(p, Rect::from_center_size(c, vec2(19., 19.)), "trash", MUTED); }
        ToolKind::Sync => { crate::icons::paint_asset(p, Rect::from_center_size(c, vec2(19., 19.)), "arrows-clockwise", MUTED); }
    }
}

fn paint_small_thumb(ui: &mut Ui, textures: &mut LruTextureCache, rect: Rect, m: &MostWatchedItem) {
    let mut tex: Option<egui::TextureHandle> = None;
    if let Some(p) = m.backdrop_path.as_ref().or(m.poster_path.as_ref()) {
        tex = textures.get_or_request(ui.ctx(), &format!("{}:art", m.fingerprint), Some(p)).cloned();
    }
    if tex.is_none() {
        if let Some(p) = &m.thumbnail_path {
            tex = textures.get_or_request(ui.ctx(), &format!("history-thumb:{}", m.fingerprint), Some(p)).cloned();
        }
    }
    let p = ui.painter().clone();
    if let Some(h) = tex {
        let ts = h.size_vec2();
        let (a, b) = if ts.x > 0.0 && ts.y > 0.0 {
            let tr = rect.width() / rect.height();
            let sr = ts.x / ts.y;
            if sr > tr {
                let mg = (1.0 - tr / sr) * 0.5;
                (pos2(mg, 0.0), pos2(1.0 - mg, 1.0))
            } else {
                let mg = (1.0 - sr / tr) * 0.5;
                (pos2(0.0, mg), pos2(1.0, 1.0 - mg))
            }
        } else {
            (pos2(0.0, 0.0), pos2(1.0, 1.0))
        };
        egui::Image::new(egui::load::SizedTexture::from_handle(&h))
            .uv(Rect::from_min_max(a, b))
            .corner_radius(r(5.0))
            .paint_at(ui, rect);
    } else {
        // Dark neutral fallback — never a bright placeholder.
        p.rect_filled(rect, r(5.0), Color32::from_rgb(0x1E, 0x1E, 0x22));
        p.rect_stroke(rect, r(5.0), Stroke::new(1.0, AN_BORDER), StrokeKind::Inside);
        crate::icons::paint_asset(&p, Rect::from_center_size(rect.center(), vec2(21., 21.)), "image", MUTED);
    }
}

/// Period comparison label. A percentage is only shown when the previous
/// period is non-zero; otherwise the change is mathematically undefined and
/// we fall back to "New vs previous period".
pub fn delta_label(cur: u32, prev: u32) -> (String, Color32) {
    if prev == 0 {
        if cur == 0 {
            return (String::new(), MUTED);
        }
        return ("↑ New vs previous period".to_string(), AN_SUCCESS);
    }
    let diff = cur as i64 - prev as i64;
    if diff == 0 {
        return ("→ Same vs previous period".to_string(), MUTED);
    }
    let pct = ((diff.abs() as f64 / prev as f64) * 100.0).round() as i64;
    if diff > 0 {
        (format!("↑ +{pct}% vs previous period"), AN_SUCCESS)
    } else {
        (format!("↓ -{pct}% vs previous period"), AN_NEGATIVE)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn activity_fits_and_covers_each_date_window() {
        for offset in 0..7 {
            let today = NaiveDate::from_ymd_opt(2026, 12, 14 + offset).unwrap();
            for days in [1, 7, 8, 30, 90, 365, 4000] {
                let plan = plan_heatmap(days, 249., today);
                let start = today - Duration::days(days - 1);
                let lead = if days <= 7 { 0 } else { start.weekday().num_days_from_monday() as i64 };
                assert!(plan.cols as i64 * plan.bucket_days >= days + lead);
                assert!((plan.pitch * plan.cols as f32 - 252.).abs() < 0.001);
                assert!(plan.pitch >= 12.);
                if days <= 7 { assert_eq!(plan.cols, days as usize); }
            }
        }
    }

    #[test]
    fn activity_labels_stay_inside_their_section() {
        let ctx = egui::Context::default();
        let mut textures = LruTextureCache::new();
        let today = Local::now().date_naive();
        for range in RangeKind::all() {
            for span in [1, 7, 30, 365, 1460] {
                let date = today - Duration::days(span - 1);
                let stats = HashMap::from([(date, HistoryDayStat { date, watch_secs: 800, session_count: 1 })]);
                let height = activity_height(activity_days(range, &stats, today));
                let mut output = ctx.run_ui(egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(300., 950.))),
                    ..Default::default()
                }, |ui| {
                    render_analytics_panel(ui, &mut textures, ui.max_rect(), &stats, &[], range, None, false, 1.);
                });
                output.textures_delta.clear();
                let mut labels = Vec::new();
                for shape in output.shapes {
                    if let egui::Shape::Text(text) = shape.shape {
                        if text.pos.y >= height { continue; }
                        let bounds = Rect::from_min_size(text.pos, text.galley.size());
                        assert!(bounds.bottom() < height && bounds.left() >= 0. && bounds.right() <= 300.);
                        assert!(labels.iter().all(|prev: &Rect| !prev.intersects(bounds)),
                            "{range:?}, {span} days: {}", text.galley.text());
                        labels.push(bounds);
                    }
                }
                assert!(labels.len() >= 5);
            }
        }
    }

    #[test]
    fn delta_label_handles_zero_previous() {
        assert_eq!(delta_label(0, 0).0, "");
        assert_eq!(delta_label(600, 0).0, "↑ New vs previous period");
        assert_eq!(delta_label(1500, 1000).0, "↑ +50% vs previous period");
        assert_eq!(delta_label(500, 1000).0, "↓ -50% vs previous period");
        assert_eq!(delta_label(1000, 1000).0, "→ Same vs previous period");
    }

    #[test]
    fn monotone_samples_preserve_flat_and_stay_in_range() {
        let values = [0.0f32, 0.0, 10.0, 10.0, 3.0, 0.0];
        let pts = monotone_samples(&values, |i| i as f32 * 10.0);
        assert!(pts.iter().all(|p| p.y >= 0.0));
        assert!(pts.iter().all(|p| p.y <= 10.0 + f32::EPSILON));
        assert!(pts.iter().take(9).all(|p| p.y == 0.0));
        assert_eq!(*pts.last().unwrap(), pos2(50.0, 0.0));
    }

    #[test]
    fn monotone_samples_two_points_passthrough() {
        let pts = monotone_samples(&[5.0, 9.0], |i| i as f32);
        assert_eq!(pts, vec![pos2(0.0, 5.0), pos2(1.0, 9.0)]);
    }

    #[test]
    fn most_height_caps_at_three_rows() {
        assert_eq!(most_height(0), 72.0);
        assert_eq!(most_height(1), 36.0 + 44.0 + 12.0);
        assert_eq!(most_height(5), most_height(3));
    }
}
