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
    let st = Stroke::new(1.6, label_color);
    p.line_segment([pos2(c.x - 3.5, c.y - 2.0), c], st);
    p.line_segment([c, pos2(c.x + 3.5, c.y - 2.0)], st);
    let mut chosen = None;
    egui::Popup::menu(&resp).show(|menu| {
        menu.set_min_width(150.0);
        for opt in RangeKind::all() {
            let mark = if opt == current { "✓ " } else { "  " };
            if menu.button(format!("{mark}{}", opt.label())).clicked() {
                chosen = Some(opt);
                menu.close();
            }
        }
    });
    chosen
}


/// Number of days to render in the heatmap for `range`, bounded by the
/// actual data span so All Time never invents empty years of cells.
fn plan_days(range: RangeKind, day_stats: &HashMap<NaiveDate, HistoryDayStat>) -> i64 {
    match range {
        RangeKind::AllTime => {
            let today = Local::now().date_naive();
            match day_stats.keys().min() {
                Some(first) => (today - *first).num_days() + 1,
                None => 7,
            }
        }
        _ => range.days(),
    }
}

fn aggregated_start(range: RangeKind, day_stats: &HashMap<NaiveDate, HistoryDayStat>, today: NaiveDate) -> NaiveDate {
    if range == RangeKind::AllTime {
        day_stats.keys().min().copied().unwrap_or(today - Duration::days(364))
    } else {
        today - Duration::days(range.days() - 1)
    }
}

fn draw_week_cell(p: &egui::Painter, rect: Rect, d: NaiveDate) {
    // Subtle inner definition on the Last-7-days strip cells.
    let _ = d;
    p.rect_stroke(rect, r(3.0), Stroke::new(1.0, Color32::from_white_alpha(18)), StrokeKind::Inside);
}

fn card_frame(ui: &mut Ui, rect: Rect) -> egui::Painter {
    let p = ui.painter().clone();
    p.rect_filled(rect, r(11.0), AN_CARD);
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
/// compact height (heading + month labels + 7 rows + date labels);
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

/// Immutable geometry computed from the available card width. Recomputed
/// only when width/range/data-window changes (cheap pure math, no DB work).
#[derive(Debug, Clone, Copy)]
pub struct HeatPlan {
    pub cell: f32,
    pub gap: f32,
    pub pitch: f32,
    pub cols: usize,
    pub grid_w: f32,
    pub grid_h: f32,
    pub aggregated: bool,
    /// Days per column when aggregated (7 = one week per column; larger
    /// values bucket multiple weeks so long histories always fit).
    pub bucket_days: i64,
}

/// Plan calendar cells for `days` ending `today` inside `avail_w`
/// (already excluding padding and the weekday gutter).
/// - target cell 12-14px, gap 3.5px, minimum readable cell 9px
/// - if the full daily calendar cannot fit at >=9px, aggregate into
///   weekly buckets (labelled as such; never silently truncated daily data)
pub fn plan_heatmap(days: i64, avail_w: f32, today: NaiveDate) -> HeatPlan {
    if days <= 7 {
        // Dedicated compact strip: cells stretch across the width.
        let gap = 3.5;
        let offset = (today - Duration::days(days - 1)).weekday().num_days_from_monday() as i64;
        let cols = ((days + offset + 6) / 7).max(1) as usize;
        let cell = ((avail_w - gap * (cols as f32 - 1.0)) / cols as f32).clamp(9.0, 22.0);
        let pitch = cell + gap;
        return HeatPlan { cell, gap, pitch, cols, grid_w: pitch * cols as f32 - gap, grid_h: cell, aggregated: false, bucket_days: 1 };
    }
    let gap = 3.5;
    let offset = (today - Duration::days(days - 1)).weekday().num_days_from_monday() as i64;
    let cols = ((days + offset + 6) / 7) as usize;
    let fit = (avail_w - gap * (cols as f32 - 1.0).max(0.0)) / cols.max(1) as f32;
    if fit >= 9.0 {
        let cell = fit.min(14.0);
        let pitch = cell + gap;
        HeatPlan { cell, gap, pitch, cols, grid_w: pitch * cols as f32 - gap, grid_h: pitch * 7.0 - gap, aggregated: false, bucket_days: 1 }
    } else {
        // True time-bucketing: bucket_days grows until the column count
        // fits at a readable >=9px cell. Data is never dropped — each
        // column sums its whole bucket (tooltip shows the bucket range).
        let weeks = ((days + offset + 6) / 7) as i64;
        let max_cols = (((avail_w + gap) / (9.0 + gap)).floor() as i64).max(1);
        let bucket_weeks = ((weeks + max_cols - 1) / max_cols).max(1);
        let bucket_days = bucket_weeks * 7;
        let cells = ((weeks + bucket_weeks - 1) / bucket_weeks).max(1) as usize;
        let cell = (((avail_w - gap * (cells as f32 - 1.0)) / cells as f32).clamp(9.0, 14.0)).min(14.0);
        let pitch = cell + gap;
        HeatPlan { cell, gap, pitch, cols: cells, grid_w: pitch * cells as f32 - gap, grid_h: pitch * 7.0 - gap, aggregated: true, bucket_days }
    }
}

/// Collision-free label placement: measure each candidate, keep it only if
/// it does not overlap the previous kept label (with a small gap).
fn labels_fit(ui: &Ui, candidates: &[(f32, String)], font: &egui::FontId, right_edge: f32) -> Vec<(f32, String)> {
    let mut kept: Vec<(f32, String)> = Vec::new();
    let mut last_end = f32::NEG_INFINITY;
    for (x, lab) in candidates {
        let w = text_w(ui, lab, font);
        if *x + w > right_edge + 1.0 { continue; }
        if *x >= last_end + 6.0 {
            kept.push((*x, lab.clone()));
            last_end = *x + w;
        }
    }
    kept
}

/// Monotone (Fritsch–Carlson) cubic interpolation through `values`.
/// Shape-preserving: no overshoot beyond neighbouring data points, no negative
/// values, flat segments stay flat. Returns sampled (x, value) pairs.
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
    let days = range.days();
    let end = today;
    // Heatmap renders at most one year of cells; longer ranges (All time)
    // still cover every day in the chart/totals via day_stats.
    let heat_days = days.min(365);
    let start = today - Duration::days(days - 1);
    let heat_start = today - Duration::days(heat_days - 1);

    // =====================================================================
    // Shared top surface: Activity + separator + Watch Time
    // =====================================================================
    let hm_h = heatmap_height(range);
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

    let grid_top = top_rect.min.y + 42.0;
    let gutter = 27.0;
    let grid_x0 = inner_x + gutter;
    let is_week = range == RangeKind::Days7;
    let render_days = plan_days(range, day_stats).max(1);
    let plan = plan_heatmap(render_days, inner_r - grid_x0, today);
    let cell = plan.cell;
    let _gap = plan.gap;
    let pitch_w = plan.pitch;
    let pitch_y = plan.pitch;
    let cols = plan.cols;
    let grid_w = plan.grid_w;
    let grid_h = plan.grid_h;
    let avail_w = grid_w;
    let heat_start_eff = if plan.aggregated { aggregated_start(range, day_stats, today) } else { heat_start };
    let max_secs = day_stats
        .values()
        .filter(|st| st.date >= heat_start_eff && st.date <= end)
        .map(|st| if plan.aggregated { st.watch_secs } else { st.watch_secs })
        .max()
        .unwrap_or(0);
    let wf = font(10.0, false);
    if is_week {
        // Dedicated Last-7-days strip: one wide column per day, weekday on
        // top, date below. No empty calendar grid.
        let mut hover_tip_local: Option<HoverTip> = None;
        let strip_top = grid_top + 2.0;
        for i in 0..days.max(0) {
            let d = today - Duration::days(days - 1 - i);
            let cx = grid_x0 + i as f32 * pitch_w;
            let cell_rect = Rect::from_min_size(pos2(cx, strip_top), vec2(cell, cell));
            let secs = day_stats.get(&d).map(|st| st.watch_secs).unwrap_or(0);
            let fill = heat_color(secs, max_secs.max(1));
            let resp = ui.allocate_rect(cell_rect, Sense::click());
            p.rect_filled(cell_rect, r(3.0), fill);
            draw_week_cell(&p, cell_rect, d);
            let is_sel = selected_day == Some(d);
            let is_drag = resp.hovered();
            if is_sel {
                p.rect_stroke(cell_rect.expand(1.5), r(4.0), Stroke::new(2.0, TEXT), StrokeKind::Outside);
            } else if is_drag {
                p.rect_stroke(cell_rect.expand(1.0), r(4.0), Stroke::new(1.5, MUTED), StrokeKind::Outside);
            }
            if is_drag {
                let sess = day_stats.get(&d).map(|st| st.session_count).unwrap_or(0);
                hover_tip_local = Some(HoverTip {
                    rect: cell_rect,
                    title: d.format("%a %d %b %Y").to_string(),
                    lines: vec![
                        format!("Watch time  {}", format_duration_short(secs)),
                        format!("Sessions  {sess}"),
                    ],
                    anchor_top: true,
                });
            }
            if resp.clicked() {
                outcome = RailOutcome::ToggleDay(d);
            }
            // weekday + date labels under each cell
            let ccx = cx + cell * 0.5;
            p.text(pos2(ccx, strip_top + cell + 10.0), Align2::CENTER_CENTER, d.format("%a").to_string(), wf.clone(), MUTED);
            p.text(pos2(ccx, strip_top + cell + 24.0), Align2::CENTER_CENTER, d.format("%d %b").to_string(), wf.clone(), MUTED);
        }
        if let Some(tip) = &hover_tip_local {
            paint_tooltip(ui, &tip, top_rect);
        }
    } else {
        for (row, label) in ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"].iter().enumerate() {
            let cy = grid_top + row as f32 * pitch_y + cell * 0.5;
            p.text(pos2(inner_x, cy), Align2::LEFT_CENTER, label, wf.clone(), MUTED);
        }
        let mut month_candidates: Vec<(f32, String)> = Vec::new();
        let offset = heat_start_eff.weekday().num_days_from_monday() as i64;
        let first_monday = heat_start_eff - Duration::days(offset);
        let mut last_month: Option<u32> = None;
        for col in 0..cols {
            let col_mon = first_monday + Duration::days(col as i64 * 7);
            for wd in 0..7i64 {
                let d = col_mon + Duration::days(wd);
                if d < heat_start_eff || d > end { continue; }
                if last_month != Some(d.month()) {
                    last_month = Some(d.month());
                    month_candidates.push((grid_x0 + col as f32 * pitch_w, d.format("%b").to_string()));
                }
                break;
            }
        }
        for (lx, lab) in labels_fit(ui, &month_candidates, &wf, inner_r) {
            p.text(pos2(lx, grid_top - 9.0), Align2::LEFT_CENTER, &lab, wf.clone(), MUTED);
        }
        if plan.aggregated {
            p.text(pos2(inner_r, grid_top - 9.0), Align2::RIGHT_CENTER, if plan.bucket_days > 7 { "aggregated" } else { "weekly" }, wf.clone(), MUTED);
        }
        let mut hover_tip: Option<HoverTip> = None;
        let grid_rect = Rect::from_min_max(
            pos2(grid_x0, grid_top),
            pos2(grid_x0 + pitch_w * cols as f32, grid_top + grid_h),
        );
        let _grid_resp = ui.allocate_rect(grid_rect, Sense::hover());
        let pointer = ui.input(|i| i.pointer.hover_pos());
        let mut drag_day: Option<NaiveDate> = None;
        if let Some(pos) = pointer {
            if grid_rect.contains(pos) {
                let col = (((pos.x - grid_x0) / pitch_w).floor() as i64).clamp(0, cols as i64 - 1) as usize;
                let row = (((pos.y - grid_top) / pitch_y).floor() as i64).clamp(0, 6) as usize;
                let d = if plan.aggregated {
                    heat_start_eff + Duration::days((col as i64) * plan.bucket_days + row as i64)
                } else {
                    first_monday + Duration::days((col as i64) * 7 + row as i64)
                };
                if d >= heat_start_eff && d <= end {
                    drag_day = Some(d);
                }
            }
        }
        let dragging = ui.input(|i| i.pointer.button_pressed(egui::PointerButton::Primary));
        // Aggregated columns run vertically by weekday WITHIN each bucket:
        // column c covers bucket_days starting at bucket_start(c), row wd
        // is bucket_start + wd*7 .. +6d summed per weekday strip. Simpler and
        // honest: each cell sums its 7-day weekday strip inside the bucket.
        let bucket_start = |col: usize| -> NaiveDate {
            heat_start_eff + Duration::days((col as i64) * plan.bucket_days)
        };
        let cell_secs = |col: usize, wd: usize| -> (u32, u32) {
            if plan.aggregated {
                let mut secs = 0u32;
                let mut sess = 0u32;
                let mut d = bucket_start(col) + Duration::days(wd as i64);
                while d < bucket_start(col) + Duration::days(plan.bucket_days) {
                    if d <= end {
                        if let Some(st) = day_stats.get(&d) {
                            secs = secs.saturating_add(st.watch_secs);
                            sess = sess.saturating_add(st.session_count);
                        }
                    }
                    d = d + Duration::days(7);
                }
                (secs, sess)
            } else {
                let d = first_monday + Duration::days((col as i64) * 7 + wd as i64);
                (
                    day_stats.get(&d).map(|st| st.watch_secs).unwrap_or(0),
                    day_stats.get(&d).map(|st| st.session_count).unwrap_or(0),
                )
            }
        };
        let agg_max = if plan.aggregated {
            let mut m = 1u32;
            for col in 0..cols {
                for wd in 0..7usize { m = m.max(cell_secs(col, wd).0); }
            }
            m
        } else { max_secs.max(1) };
        for col in 0..cols {
            for wd in 0..7usize {
                let d = if plan.aggregated {
                    bucket_start(col) + Duration::days(wd as i64)
                } else {
                    first_monday + Duration::days((col as i64) * 7 + wd as i64)
                };
                if !plan.aggregated && (d < heat_start_eff || d > end) { continue; }
                if plan.aggregated && d > end { continue; }
                let cx = grid_x0 + col as f32 * pitch_w;
                let cy = grid_top + wd as f32 * pitch_y;
                let cell_rect = Rect::from_min_size(pos2(cx, cy), vec2(cell, cell));
                let (secs, sess) = cell_secs(col, wd);
                p.rect_filled(cell_rect, r(2.5), heat_color(secs, agg_max));
                let is_drag = drag_day == Some(d);
                let is_sel = selected_day == Some(d);
                if is_sel {
                    p.rect_stroke(cell_rect.expand(1.0), r(3.0), Stroke::new(2.0, TEXT), StrokeKind::Outside);
                } else if is_drag {
                    p.rect_stroke(cell_rect.expand(1.0), r(3.0), Stroke::new(1.5, MUTED), StrokeKind::Outside);
                }
                if is_drag && !dragging {
                    hover_tip = Some(HoverTip {
                        rect: cell_rect,
                        title: if plan.aggregated {
                            let a = bucket_start(col);
                            let b = (a + Duration::days(plan.bucket_days - 1)).min(end);
                            if plan.bucket_days <= 7 {
                                format!("{} – {}", a.format("%d %b %Y"), b.format("%d %b %Y"))
                            } else {
                                format!("{} – {} (weekly)", a.format("%d %b %Y"), b.format("%d %b %Y"))
                            }
                        } else {
                            d.format("%a %d %b %Y").to_string()
                        },
                        lines: vec![
                            format!("Watch time  {}", format_duration_short(secs)),
                            format!("Sessions  {sess}"),
                        ],
                        anchor_top: true,
                    });
                }
            }
        }
        if dragging {
            if let Some(d) = drag_day {
                outcome = RailOutcome::ToggleDay(d);
            }
        }
        // Date anchors: collision-checked (month transitions + endpoints
        // preferred). Never draw every week and rely on clipping.
        let marker_y = grid_top + grid_h + 10.0;
        let mf = font(10.0, false);
        let mut date_candidates: Vec<(f32, String)> = Vec::new();
        let mut prev_month: Option<u32> = None;
        for col in 0..cols {
            let mon = first_monday + Duration::days(col as i64 * 7);
            let anchor = if mon < heat_start_eff { heat_start_eff } else { mon };
            if anchor > end { continue; }
            let is_month_start = prev_month != Some(anchor.month()) && anchor.day() <= 7;
            let is_endpoint = col == 0 || col + 1 == cols;
            if is_month_start || is_endpoint {
                date_candidates.push((grid_x0 + col as f32 * pitch_w, anchor.format("%d %b").to_string()));
            }
            prev_month = Some(anchor.month());
        }
        if date_candidates.is_empty() {
            date_candidates.push((grid_x0, heat_start_eff.format("%d %b").to_string()));
            date_candidates.push((grid_x0 + (avail_w - 1.0).max(0.0), end.format("%d %b").to_string()));
        }
        let kept = labels_fit(ui, &date_candidates, &mf, inner_r);
        for (i, (mx, lab)) in kept.iter().enumerate() {
            let align = if i == 0 { Align2::LEFT_CENTER } else if i + 1 == kept.len() { Align2::RIGHT_CENTER } else { Align2::LEFT_CENTER };
            let px = if matches!(align, Align2::RIGHT_CENTER) { *mx + text_w(ui, lab, &mf) } else { *mx };
            p.text(pos2(px, marker_y), align, lab, mf.clone(), MUTED);
        }
        if let Some(tip) = &hover_tip {
            paint_tooltip(ui, &tip, top_rect);
        }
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
    let (dtxt, dcol) = if show_delta { delta_label(cur_secs, prev_secs) } else { (format!("since {}", aggregated_start(range, day_stats, today).format("%b %Y")), MUTED) };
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
    let span_days = if range == RangeKind::AllTime { plan_days(range, day_stats).max(1) } else { days };
    let target_points = (chart_w / 5.0).ceil().max(7.0) as i64;
    let bucket: i64 = if span_days <= target_points { 1 } else { ((span_days + target_points - 1) / target_points).max(1) };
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
            inner_x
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
    let st = Stroke::new(1.7, MUTED);
    p.line_segment([pos2(c.x - 3.0, c.y - 5.0), pos2(c.x + 3.0, c.y)], st);
    p.line_segment([pos2(c.x + 3.0, c.y), pos2(c.x - 3.0, c.y + 5.0)], st);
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
        ToolKind::Clear => {
            p.line_segment([pos2(c.x - 5.0, c.y - 4.0), pos2(c.x + 5.0, c.y - 4.0)], s);
            p.line_segment([pos2(c.x - 3.5, c.y - 4.0), pos2(c.x - 2.5, c.y + 7.0)], s);
            p.line_segment([pos2(c.x + 3.5, c.y - 4.0), pos2(c.x + 2.5, c.y + 7.0)], s);
            p.line_segment([pos2(c.x - 2.5, c.y + 7.0), pos2(c.x + 2.5, c.y + 7.0)], s);
            p.line_segment([pos2(c.x, c.y - 7.0), pos2(c.x, c.y - 4.0)], s);
        }
        ToolKind::Sync => {
            p.line_segment([pos2(c.x - 6.0, c.y - 2.0), pos2(c.x + 2.0, c.y - 2.0)], s);
            p.line_segment([pos2(c.x - 2.0, c.y - 5.5), pos2(c.x + 2.0, c.y - 2.0)], s);
            p.line_segment([pos2(c.x - 2.0, c.y + 1.5), pos2(c.x + 2.0, c.y - 2.0)], s);
            p.line_segment([pos2(c.x + 6.0, c.y + 2.0), pos2(c.x - 2.0, c.y + 2.0)], s);
            p.line_segment([pos2(c.x + 2.0, c.y + 5.5), pos2(c.x - 2.0, c.y + 2.0)], s);
            p.line_segment([pos2(c.x + 2.0, c.y - 1.5), pos2(c.x - 2.0, c.y + 2.0)], s);
        }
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
        let initial = m.title.chars().find(|c| c.is_alphanumeric()).unwrap_or('?').to_string();
        p.text(rect.center(), Align2::CENTER_CENTER, initial, font(13.0, true), Color32::from_white_alpha(110));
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
        assert_eq!(most_height(0), 68.0);
        assert_eq!(most_height(1), 36.0 + 38.0 + 12.0);
        assert_eq!(most_height(5), most_height(3));
    }
}
