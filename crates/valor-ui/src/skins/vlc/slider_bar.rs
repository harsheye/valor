//! Port of `vlc-redesign-ref/modules/gui/qt/player/qml/SliderBar.qml`.
//!
//! Draws the recessed pill seek track, progress fill (or seeded/peak waveform
//! for audio), chapter tick marks with auto-hide and snapping, buffering bounce
//! indicator, bookmark ticks, subtitle cue bands, playhead handle, mouse-wheel
//! jump, and pointing tooltip with chapter name.

use super::*;
use egui::{pos2, vec2};
use std::time::{Duration, Instant};

#[test]
fn vlc_catalog_timeline_seek() {
    let snap = valor_player::PlayerSnapshot { token: 7, duration_secs: 100., ..Default::default() };
    let tokens = crate::shell_tokens::ShellTokens::from_skin_id("vlc");
    let mut st = crate::player_ui::PlayerUiState::default();
    let mut commands = Vec::new();
    let mut send = |cmd| commands.push(cmd);
    let mut c = PlayerController::new(&snap, &tokens, None, &mut st, None, &mut send);
    for exact in [false, true] {
        c.ui_state_mut().vlc_preferences.precise_seek = exact;
        timeline_seek(&mut c, 15.);
    }
    timeline_seek(&mut c, f64::NAN);
    use valor_player::PlayerCommand::Seek;
    assert!(matches!(commands.as_slice(), [Seek { token: 7, exact: false, seconds: 15. },
        Seek { token: 7, exact: true, seconds: 15. }]));
}

fn timeline_seek(c: &mut PlayerController<'_>, target: f64) {
    if !c.can_seek() || !target.is_finite() { return; }
    let snap = c.snapshot();
    c.raw_command(valor_player::PlayerCommand::Seek {
        token: snap.token,
        seconds: snap.seek_target(target),
        exact: c.ui_state().vlc_preferences.precise_seek || snap.effective_seek_window().is_some(),
    });
}

const INSET: f32 = 2.0;
const SEEK_POINTS_TIMEOUT: Duration = Duration::from_secs(3);

/// Compute normalized position `[0.0, 1.0]` for an X coordinate using SliderBar.qml math.
fn position_at(x: f32, track: Rect, handle_w: f32) -> f32 {
    let range = (track.width() - 2.0 * INSET - handle_w).max(1.0);
    ((x - track.left() - INSET - handle_w * 0.5) / range).clamp(0.0, 1.0)
}

/// Compute left X coordinate of the handle for a normalized position `[0.0, 1.0]`.
fn handle_x(frac: f32, track: Rect, handle_w: f32) -> f32 {
    let range = (track.width() - 2.0 * INSET - handle_w).max(1.0);
    track.left() + INSET + frac.clamp(0.0, 1.0) * range
}

/// Deterministic FNV-1a seed + bar height generator matching `SliderBar.qml`.
fn qml_waveform_seed(text: &str) -> u32 {
    let mut x: u32 = 2_166_136_261;
    for b in text.bytes() {
        x = (x ^ u32::from(b)).wrapping_mul(16_777_619);
    }
    x
}

fn qml_waveform_bar_height(seed: u32, index: usize) -> f32 {
    const INTRO: [f32; 10] = [2., 4., 6., 4., 6., 2., 4., 6., 6., 2.];
    const HEIGHTS: [f32; 10] = [2., 4., 6., 8., 10., 12., 14., 14., 14., 14.];
    if let Some(&h) = INTRO.get(index) {
        return h;
    }
    let mut x = seed ^ (index as u32).wrapping_mul(2_654_435_761);
    x = (x ^ (x >> 15)).wrapping_mul(2_246_822_507);
    x = (x ^ (x >> 13)).wrapping_mul(3_266_489_909);
    HEIGHTS[((x ^ (x >> 16)) as usize) % HEIGHTS.len()]
}

/// Return the index of the closest chapter start within `threshold_frac`, if any.
fn closest_chapter_idx(
    chapters: &[valor_player::PlayerChapter],
    duration: f64,
    frac: f32,
    threshold_frac: f32,
) -> Option<usize> {
    if duration <= 0.0 || chapters.is_empty() {
        return None;
    }
    let mut best: Option<(usize, f32)> = None;
    for (i, ch) in chapters.iter().enumerate() {
        let ch_frac = (ch.start_secs / duration).clamp(0.0, 1.0) as f32;
        if ch_frac <= 0.0 {
            continue;
        }
        let d = (ch_frac - frac).abs();
        if d <= threshold_frac && best.is_none_or(|(_, bd)| d < bd) {
            best = Some((i, d));
        }
    }
    best.map(|(i, _)| i)
}

/// Return the title of the active chapter at `secs`, if any.
fn chapter_name_at(chapters: &[valor_player::PlayerChapter], secs: f64) -> Option<&str> {
    chapters
        .iter()
        .filter(|ch| ch.start_secs <= secs + 0.001 && !ch.title.trim().is_empty())
        .max_by(|a, b| a.start_secs.total_cmp(&b.start_secs))
        .map(|ch| ch.title.as_str())
}

/// Apply chapter snapping unless Shift is held (`force_precise`).
fn snap_target(
    chapters: &[valor_player::PlayerChapter],
    duration: f64,
    frac: f32,
    track_w: f32,
    handle_w: f32,
    snap_px: f32,
    force_precise: bool,
) -> f64 {
    if !force_precise {
        let range = (track_w - 2.0 * INSET - handle_w).max(1.0);
        let threshold = snap_px / range;
        if let Some(idx) = closest_chapter_idx(chapters, duration, frac, threshold) {
            return chapters[idx].start_secs.clamp(0.0, duration);
        }
    }
    f64::from(frac.clamp(0.0, 1.0)) * duration
}

/// Render the SliderBar.qml seek bar and handle click/drag/wheel/keyboard interaction.
/// Returns the current displayed playback position (preview / seek-hold / live).
pub(super) fn show(
    ui: &mut Ui,
    seek_rect: Rect,
    c: &mut PlayerController<'_>,
    s: &mut VlcState,
    pal: &VlcPalette,
    tk: &VlcTokens,
) -> f64 {
    let ctx = ui.ctx().clone();
    let has_dur = c.duration.is_finite() && c.duration > 0.0;
    let max_pos = if has_dur {
        c.duration
    } else {
        c.current_time.max(1.0)
    };
    let can_seek = c.can_seek() && has_dur;

    let is_audio_file = c
        .snapshot()
        .path
        .as_deref()
        .and_then(|p| p.extension())
        .and_then(|e| e.to_str())
        .is_some_and(|e| {
            matches!(
                e.to_ascii_lowercase().as_str(),
                "mp3" | "flac" | "wav" | "ogg" | "opus" | "m4a" | "aac" | "wma"
            )
        });
    // Match SliderBar.qml: waveform bars are for music/audio playback only, never video.
    let waveform = is_audio_file
        && (c.ui_state().waveform_enabled || c.ui_state().vlc_preferences.waveform_seekbar);
    let handle_w: f32 = if waveform { 4.0 } else { 8.0 };

    let bar_h = tk.seek_h.max(if seek_rect.height() >= 26.0 { 28.0 } else { 18.0 });
    let track = Rect::from_min_max(
        pos2(seek_rect.left(), seek_rect.center().y - bar_h * 0.5),
        pos2(seek_rect.right(), seek_rect.center().y + bar_h * 0.5),
    );
    let seek_hit = Rect::from_min_max(
        pos2(track.left(), track.center().y - (bar_h * 0.5).max(12.0)),
        pos2(track.right(), track.center().y + (bar_h * 0.5).max(12.0)),
    );

    let seek_resp = ui.allocate_rect(
        seek_hit,
        if can_seek {
            Sense::click_and_drag()
        } else {
            Sense::hover()
        },
    );
    seek_resp.widget_info(|| {
        egui::WidgetInfo::labeled(egui::Role::Slider, can_seek, "Playback position")
    });

    let shift_held = ctx.input(|i| i.modifiers.shift);
    let hover_pos = ctx.input(|i| i.pointer.hover_pos());
    let interact_pos = ctx.input(|i| i.pointer.interact_pos());

    let was_dragging = s.is_dragging_seek;
    if (can_seek && seek_resp.hovered()) || seek_resp.dragged() {
        ctx.set_cursor_icon(CursorIcon::PointingHand);
        if let Some(p) = interact_pos.or(hover_pos) {
            let frac = position_at(p.x, track, handle_w);
            s.seek_preview = Some(f64::from(frac) * max_pos);
            if seek_resp.dragged() {
                s.is_dragging_seek = true;
            }
        }
    } else if !s.is_dragging_seek {
        s.seek_preview = None;
    }

    if was_dragging && !seek_resp.dragged() {
        s.is_dragging_seek = false;
        if let Some(p) = interact_pos {
            let frac = position_at(p.x, track, handle_w);
            let target = snap_target(&c.snapshot().chapters, max_pos, frac, track.width(), handle_w, 2.0, shift_held);
            s.seek_hold = Some((target, Instant::now()));
            s.seek_points_last_hover = Some(Instant::now());
            timeline_seek(c, target);
        } else if let Some(target) = s.seek_preview.take() {
            s.seek_hold = Some((target, Instant::now()));
            timeline_seek(c, target);
        }
    }

    if seek_resp.clicked() {
        if let Some(p) = interact_pos {
            let frac = position_at(p.x, track, handle_w);
            let target = snap_target(&c.snapshot().chapters, max_pos, frac, track.width(), handle_w, 4.0, shift_held);
            s.seek_hold = Some((target, Instant::now()));
            s.seek_points_last_hover = Some(Instant::now());
            timeline_seek(c, target);
        }
    }

    // WheelHandler from SliderBar.qml: scroll over seek bar jumps fwd/bwd.
    if can_seek && seek_resp.hovered() {
        let scroll = ctx.input(|i| i.smooth_scroll_delta);
        if scroll.y.abs() > 1.0 || scroll.x.abs() > 1.0 {
            let step = f64::from(c.ui_state().vlc_preferences.skip.max(1));
            let dir = if scroll.y.abs() >= scroll.x.abs() {
                if scroll.y > 0.0 { 1.0 } else { -1.0 }
            } else if scroll.x > 0.0 {
                -1.0
            } else {
                1.0
            };
            let direction = if c.ui_state().vlc_preferences.input.reverse { -dir } else { dir };
            trigger_skip(c, s, direction * step);
        }
    }

    // Keyboard jump when focused.
    if can_seek && seek_resp.has_focus() {
        let step = f64::from(c.ui_state().vlc_preferences.skip.max(1));
        if ctx.input(|i| i.key_pressed(Key::ArrowRight)) {
            trigger_skip(c, s, step);
        } else if ctx.input(|i| i.key_pressed(Key::ArrowLeft)) {
            trigger_skip(c, s, -step);
        }
    }

    // Auto-hide chapter marks 3s after hover ends (SliderBar.qml seekpointTimer).
    let show_chapters = if !c.snapshot().chapters.is_empty() && !waveform {
        if seek_resp.hovered() || s.is_dragging_seek {
            s.seek_points_last_hover = Some(Instant::now());
            true
        } else if let Some(t) = s.seek_points_last_hover {
            if t.elapsed() < SEEK_POINTS_TIMEOUT {
                ctx.request_repaint_after(Duration::from_millis(120));
                true
            } else {
                false
            }
        } else {
            true
        }
    } else {
        false
    };

    let cur_pos = s
        .seek_preview
        .or_else(|| s.seek_hold.map(|(p, _)| p))
        .unwrap_or(c.current_time)
        .clamp(0.0, max_pos);
    let frac = if has_dur {
        (cur_pos / max_pos).clamp(0.0, 1.0) as f32
    } else {
        0.0
    };
    let hx = handle_x(frac, track, handle_w);
    let p = ui.painter();

    // 1. Track background: bgB2, radius 6 (no hard border stroke)
    let bg_col = pal.tokens.bg_b2;
    p.rect_filled(track, 6, bg_col);

    // 2. Subtle cached byte ranges (reference SliderBar.qml keeps the track clean)
    crate::cnx_player::paint_cache_ranges(
        ui,
        track.shrink(INSET),
        c.snapshot(),
        0.06,
        egui::CornerRadius::same(4),
    );

    // 3. Progress fill (when not waveform)
    if !waveform && has_dur && frac > 0.0 {
        let fill_right = (hx + handle_w).min(track.right() - INSET);
        if fill_right > track.left() + INSET {
            p.rect_filled(
                Rect::from_min_max(
                    pos2(track.left() + INSET, track.top() + INSET),
                    pos2(fill_right, track.bottom() - INSET),
                ),
                4,
                pal.tokens.bg_accent_bright,
            );
        }
    }

    // 4. Subtitle cue bands (Valor extension inside the track)
    let ui_st = c.ui_state();
    if has_dur && ui_st.sub_timeline_enabled && !ui_st.sub_timeline_cues.is_empty() {
        let cue_col = if !pal.is_dark {
            Color32::from_rgba_unmultiplied(18, 92, 168, 86)
        } else {
            Color32::from_rgba_unmultiplied(235, 235, 240, 62)
        };
        let cue_active = pal.accent.gamma_multiply(0.55);
        let inner_top = track.top() + INSET;
        let inner_bot = track.bottom() - INSET;
        for &(cs, ce) in &ui_st.sub_timeline_cues {
            let x0 = track.left() + track.width() * (cs / max_pos).clamp(0.0, 1.0) as f32;
            let x1 = (track.left() + track.width() * (ce / max_pos).clamp(0.0, 1.0) as f32)
                .max(x0 + 1.5);
            if x1 < track.left() || x0 > track.right() {
                continue;
            }
            let col = if x0 <= hx { cue_active } else { cue_col };
            p.rect_filled(
                Rect::from_min_max(
                    pos2(x0.max(track.left() + INSET), inner_top),
                    pos2(x1.min(track.right() - INSET), inner_bot),
                ),
                1.5,
                col,
            );
        }
    }

    // 5. Waveform mode (real peaks if available, else deterministic SliderBar.qml bars)
    if waveform {
        let inner_top = track.top() + INSET;
        let inner_bot = track.bottom() - INSET;
        let inner_h = (inner_bot - inner_top).max(4.0);
        let cy = track.center().y;
        let unplayed = pal.tokens.fg_a4;
        let played = pal.tokens.accent_dim;

        if has_dur && !ui_st.waveform_peaks.is_empty() {
            let peaks = &ui_st.waveform_peaks;
            let n = peaks.len();
            let inner_w = (track.width() - INSET * 2.0).max(1.0);
            let step = inner_w / n as f32;
            let bar_w = (step * 0.62).clamp(1.0, 3.0);
            let max_half = (inner_h * 0.44).max(2.0);
            for (i, &pk) in peaks.iter().enumerate() {
                let x = track.left() + INSET + (i as f32 + 0.5) * step;
                let hh = (pk.clamp(0.08, 1.0) * max_half).max(1.2);
                let col = if x <= hx { played } else { unplayed };
                p.rect_filled(
                    Rect::from_center_size(pos2(x, cy), vec2(bar_w, hh * 2.0)),
                    1.0,
                    col,
                );
            }
        } else {
            let pitch = 5.0_f32;
            let bar_w = 2.0_f32;
            let start = 6.0_f32;
            let count = ((track.width() - start - INSET - bar_w) / pitch).floor().max(0.0) as usize + 1;
            let seed_src = c
                .snapshot()
                .path
                .as_ref()
                .map(|path| path.to_string_lossy().into_owned())
                .unwrap_or_default();
            let seed = qml_waveform_seed(&seed_src);
            let scale = (inner_h / 24.0).clamp(0.6, 1.2);
            for i in 0..count {
                let x = track.left() + start + i as f32 * pitch;
                let h = (qml_waveform_bar_height(seed, i) * scale).min(inner_h - 2.0);
                let col = if x + bar_w * 0.5 <= hx { played } else { unplayed };
                p.rect_filled(
                    Rect::from_center_size(pos2(x + bar_w * 0.5, cy), vec2(bar_w, h)),
                    1.0,
                    col,
                );
            }
        }
    }

    // 6. Chapter tick marks (inside track, bgB2 dividers, SliderBar.qml)
    if show_chapters && has_dur {
        let range = (track.width() - 2.0 * INSET - handle_w).max(1.0);
        for ch in &c.snapshot().chapters {
            let ch_frac = (ch.start_secs / max_pos).clamp(0.0, 1.0) as f32;
            if ch_frac <= 0.0 {
                continue;
            }
            let cx = track.left() + INSET + ch_frac * range + handle_w * 0.5;
            p.rect_filled(
                Rect::from_center_size(
                    pos2(cx, track.center().y),
                    vec2(2.0, (track.height() - 2.0 * INSET).max(2.0)),
                ),
                0.0,
                bg_col,
            );
        }
    }

    // 7. Bookmark tick marks (kept strictly inside track bounds)
    if has_dur {
        for bm in &c.ui_state().bookmarks {
            let bx = track.left() + track.width() * (bm.start_secs / max_pos).clamp(0.0, 1.0) as f32;
            p.line_segment(
                [
                    pos2(bx, track.top() + INSET),
                    pos2(bx, track.bottom() - INSET),
                ],
                Stroke::new(2.0, pal.accent.gamma_multiply(0.8)),
            );
        }
    }

    // 8. Buffering bouncing pill (SliderBar.qml bufferRect)
    if matches!(
        c.snapshot().state,
        valor_player::PlaybackState::Buffering | valor_player::PlaybackState::Loading
    ) {
        let t = ctx.input(|i| i.time) as f32;
        let phase = (t * 0.9).sin() * 0.5 + 0.5;
        let bw = 100.0_f32.min((track.width() - 2.0 * INSET).max(12.0));
        let bx = track.left() + INSET + phase * (track.width() - 2.0 * INSET - bw).max(0.0);
        p.rect_filled(
            Rect::from_min_size(
                pos2(bx, track.top() + INSET),
                vec2(bw, (track.height() - 2.0 * INSET).max(2.0)),
            ),
            4.0,
            pal.accent.gamma_multiply(0.4),
        );
        ctx.request_repaint_after(Duration::from_millis(16));
    }

    // 9. Playhead handle (SliderBar.qml sliderHandle)
    if has_dur {
        let h_rect = Rect::from_min_size(
            pos2(hx, track.top() + INSET),
            vec2(handle_w, (track.height() - 2.0 * INSET).max(4.0)),
        );
        let h_radius = if waveform { 1.0 } else { 4.0 };
        p.rect_filled(h_rect, h_radius, pal.accent);
        if seek_resp.has_focus() {
            p.rect_stroke(
                h_rect,
                h_radius,
                Stroke::new(1.0, pal.tokens.fg_1),
                StrokeKind::Inside,
            );
        }
    }

    // 10. Pointing tooltip (SliderBar.qml PointingToolTipAttached)
    if (can_seek && seek_resp.hovered()) || seek_resp.has_focus() || s.is_dragging_seek {
        let tip_x = if seek_resp.hovered() {
            hover_pos
                .or(interact_pos)
                .map(|pt| pt.x.clamp(track.left(), track.right()))
                .unwrap_or(hx + handle_w * 0.5)
        } else {
            hx + handle_w * 0.5
        };
        let tip_secs = s.seek_preview.unwrap_or(cur_pos);
        let mut tip = fmt_time(tip_secs);
        if let Some(ch_name) = chapter_name_at(&c.snapshot().chapters, tip_secs) {
            tip.push_str(" - ");
            tip.push_str(ch_name);
        }
        let g = p.layout_no_wrap(tip, fonts::inter_regular(12.0), pal.tokens.fg_a1);
        let half_w = (g.size().x + 14.0) * 0.5;
        let clamped_x = tip_x.clamp(track.left() + half_w, (track.right() - half_w).max(track.left() + half_w));
        let tr = Rect::from_center_size(
            pos2(clamped_x, track.top() - 18.0),
            g.size() + vec2(14.0, 7.0),
        );
        p.rect(
            tr,
            6.0,
            pal.tokens.bg_a3,
            Stroke::new(1.0, pal.tokens.divider_bright),
            StrokeKind::Inside,
        );
        p.galley(tr.center() - g.size() * 0.5, g, pal.tokens.fg_a1);
    }

    cur_pos
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn position_at_and_handle_x_roundtrip() {
        let track = Rect::from_min_size(pos2(100.0, 10.0), vec2(400.0, 28.0));
        let hw = 8.0;
        for f in [0.0_f32, 0.25, 0.5, 0.75, 1.0] {
            let hx = handle_x(f, track, hw);
            let back = position_at(hx + hw * 0.5, track, hw);
            assert!((back - f).abs() < 1e-4, "expected {f}, got {back}");
        }
    }

    #[test]
    fn deterministic_waveform_matches_qml_seed() {
        let s1 = qml_waveform_seed("file:///music/song.flac");
        let s2 = qml_waveform_seed("file:///music/song.flac");
        assert_eq!(s1, s2);
        assert_eq!(qml_waveform_bar_height(s1, 0), 2.0);
        assert_eq!(qml_waveform_bar_height(s1, 2), 6.0);
        let h1 = qml_waveform_bar_height(s1, 42);
        assert!((2.0..=14.0).contains(&h1));
    }

    #[test]
    fn chapter_snap_respects_shift_and_threshold() {
        let chapters = vec![
            valor_player::PlayerChapter { title: "Intro".into(), start_secs: 0.0 },
            valor_player::PlayerChapter { title: "Scene 1".into(), start_secs: 50.0 },
        ];
        // Near 0.5 (50 / 100) within 4px on a 400px bar -> snaps to 50.0
        let snapped = snap_target(&chapters, 100.0, 0.505, 400.0, 8.0, 4.0, false);
        assert_eq!(snapped, 50.0);
        // Shift disables snapping
        let precise = snap_target(&chapters, 100.0, 0.505, 400.0, 8.0, 4.0, true);
        assert!((precise - 50.5).abs() < 1e-4);
        // Far from chapter -> exact position
        let exact = snap_target(&chapters, 100.0, 0.25, 400.0, 8.0, 4.0, false);
        assert!((exact - 25.0).abs() < 1e-4);
    }

    #[test]
    fn chapter_at_position_picks_active() {
        let chapters = vec![
            valor_player::PlayerChapter { title: "Intro".into(), start_secs: 0.0 },
            valor_player::PlayerChapter { title: "Act II".into(), start_secs: 120.0 },
        ];
        assert_eq!(chapter_name_at(&chapters, 30.0), Some("Intro"));
        assert_eq!(chapter_name_at(&chapters, 120.0), Some("Act II"));
        assert_eq!(chapter_name_at(&chapters, 200.0), Some("Act II"));
    }
}
