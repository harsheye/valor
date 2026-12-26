//! Shared helpers for the full-bleed Next Episode end-of-episode overlay:
//! - Cover-crop full-bleed poster backdrop + top/bottom readability scrims
//! - Animated 5-level reaction rating pill (`Like+`, `Like`, `Handshake`, `Dislike`, `Dislike+`)
//!   anchored at the bottom-right corner edge of the live credits PiP window and expanding
//!   symmetrically 2 icons left and 2 icons right around `Handshake`
//! - Bottom-right `Watch Credits` (normal dark outlined) + `Next Episode` (solid white primary
//!   with bottom red countdown progress bar) action buttons

use super::tokens::CinemaTokens;
use egui::{
    Align2, Color32, CornerRadius, CursorIcon, FontId, Id, Mesh, Painter, Pos2, Rect, Sense,
    Shape, Stroke, StrokeKind, TextureId, Ui, Vec2, pos2, vec2,
};

/// 5-level episode likeness scale (left-to-right order in the expanded pill).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EpisodeReaction {
    LikePlus,
    Like,
    Handshake,
    Dislike,
    DislikePlus,
}

impl EpisodeReaction {
    pub const ALL: [Self; 5] = [
        Self::LikePlus,
        Self::Like,
        Self::Handshake,
        Self::Dislike,
        Self::DislikePlus,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::LikePlus => "Like+",
            Self::Like => "Like",
            Self::Handshake => "Handshake",
            Self::Dislike => "Dislike",
            Self::DislikePlus => "Dislike+",
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::LikePlus => "like_plus",
            Self::Like => "like",
            Self::Handshake => "handshake",
            Self::Dislike => "dislike",
            Self::DislikePlus => "dislike_plus",
        }
    }

    #[expect(clippy::should_implement_trait, reason = "The public reaction parser returns Option for unknown stored values. FromStr requires Result.")]
    pub fn from_str(s: &str) -> Option<Self> {
        match s.trim() {
            "like_plus" => Some(Self::LikePlus),
            "like" => Some(Self::Like),
            "handshake" => Some(Self::Handshake),
            "dislike" => Some(Self::Dislike),
            "dislike_plus" => Some(Self::DislikePlus),
            _ => None,
        }
    }

    /// Numeric likeness score mapped symmetrically around `Handshake` (0).
    pub fn score(self) -> i8 {
        match self {
            Self::LikePlus => 2,
            Self::Like => 1,
            Self::Handshake => 0,
            Self::Dislike => -1,
            Self::DislikePlus => -2,
        }
    }
}

/// Compute aspect-preserving `object-fit: cover` UV coordinates.
pub fn cover_uv(rect: Rect, tex_size: Vec2) -> Rect {
    if tex_size.x <= 0.0 || tex_size.y <= 0.0 || rect.width() <= 0.0 || rect.height() <= 0.0 {
        return Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0));
    }
    let target_aspect = rect.width() / rect.height();
    let tex_aspect = tex_size.x / tex_size.y;
    if tex_aspect > target_aspect {
        let keep = (target_aspect / tex_aspect).clamp(0.0, 1.0);
        let pad = (1.0 - keep) * 0.5;
        Rect::from_min_max(pos2(pad, 0.0), pos2(1.0 - pad, 1.0))
    } else {
        let keep = (tex_aspect / target_aspect).clamp(0.0, 1.0);
        let pad = (1.0 - keep) * 0.5;
        Rect::from_min_max(pos2(0.0, pad), pos2(1.0, 1.0 - pad))
    }
}

fn gradient_rect(painter: &Painter, rect: Rect, top: Color32, bottom: Color32) {
    let mut mesh = Mesh::default();
    mesh.colored_vertex(rect.left_top(), top);
    mesh.colored_vertex(rect.right_top(), top);
    mesh.colored_vertex(rect.right_bottom(), bottom);
    mesh.colored_vertex(rect.left_bottom(), bottom);
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    painter.add(Shape::mesh(mesh));
}

/// Paints the full-bleed Next Episode poster (if available) with subtle top/bottom scrims
/// so the utility icons, seek bar, bottom-right buttons, and transport bar stay legible.
pub fn paint_next_ep_poster_backdrop(
    painter: &Painter,
    rect: Rect,
    tex: Option<(TextureId, Vec2)>,
    backdrop_alpha: f32,
    poster_alpha: f32,
) {
    let ba = backdrop_alpha.clamp(0.0, 1.0);
    let pa = poster_alpha.clamp(0.0, 1.0);
    if ba <= 0.001 && pa <= 0.001 {
        return;
    }
    painter.rect_filled(
        rect,
        0.0,
        Color32::from_rgba_unmultiplied(8, 8, 12, (242.0 * ba).round() as u8),
    );
    if let Some((tex_id, tex_size)) = tex {
        if pa > 0.001 {
            let uv = cover_uv(rect, tex_size);
            let tint = Color32::from_rgba_unmultiplied(255, 255, 255, (255.0 * pa).round() as u8);
            painter.image(tex_id, rect, uv, tint);
            // Subtle top & bottom gradient scrims for chrome legibility.
            let top_h = (rect.height() * 0.18).min(160.0);
            let bot_h = (rect.height() * 0.28).min(240.0);
            gradient_rect(
                painter,
                Rect::from_min_size(rect.min, vec2(rect.width(), top_h)),
                Color32::from_black_alpha((140.0 * pa).round() as u8),
                Color32::TRANSPARENT,
            );
            gradient_rect(
                painter,
                Rect::from_min_size(pos2(rect.left(), rect.bottom() - bot_h), vec2(rect.width(), bot_h)),
                Color32::TRANSPARENT,
                Color32::from_black_alpha((210.0 * pa).round() as u8),
            );
        }
    }
}

fn draw_plus_badge(p: &Painter, center: Pos2, r: f32, sw: f32, color: Color32) {
    p.line_segment([pos2(center.x - r, center.y), pos2(center.x + r, center.y)], Stroke::new(sw, color));
    p.line_segment([pos2(center.x, center.y - r), pos2(center.x, center.y + r)], Stroke::new(sw, color));
}

fn draw_thumb(p: &Painter, center: Pos2, s: f32, sw: f32, color: Color32, filled: bool, down: bool) {
    let dir = if down { -1.0 } else { 1.0 };
    let pt = |nx: f32, ny: f32| pos2(center.x + nx * s, center.y - ny * s * dir);

    // Cuff (left side)
    let cuff_pts = vec![
        pt(-0.46, 0.08),
        pt(-0.26, 0.08),
        pt(-0.26, -0.38),
        pt(-0.46, -0.38),
    ];
    // Hand silhouette (right side)
    let hand_pts = vec![
        pt(-0.20, 0.06),
        pt(0.02, 0.42),
        pt(0.11, 0.42),
        pt(0.14, 0.30),
        pt(0.10, 0.12),
        pt(0.38, 0.12),
        pt(0.45, 0.04),
        pt(0.42, -0.10),
        pt(0.39, -0.22),
        pt(0.34, -0.34),
        pt(0.24, -0.38),
        pt(-0.20, -0.38),
    ];
    let stroke = Stroke::new(sw, color);
    if filled {
        p.add(Shape::convex_polygon(cuff_pts, color, Stroke::NONE));
        p.add(Shape::convex_polygon(hand_pts, color, Stroke::NONE));
    } else {
        p.add(Shape::closed_line(cuff_pts, stroke));
        p.add(Shape::closed_line(hand_pts, stroke));
    }
}

fn draw_handshake(p: &Painter, center: Pos2, s: f32, sw: f32, color: Color32, filled: bool) {
    let pt = |nx: f32, ny: f32| pos2(center.x + nx * s, center.y - ny * s);
    let stroke = Stroke::new(sw, color);
    let fill = if filled { color.gamma_multiply(0.22) } else { Color32::TRANSPARENT };
    // Minimalist symmetric diamond/clasp silhouette with angled cuffs and interlocking fingers
    let clasp = vec![
        pt(-0.24, 0.06),
        pt(-0.04, 0.24),
        pt(0.12, 0.14),
        pt(0.26, 0.04),
        pt(0.06, -0.22),
        pt(-0.10, -0.16),
    ];
    if filled {
        p.add(Shape::convex_polygon(clasp, fill, stroke));
    } else {
        p.add(Shape::closed_line(clasp, stroke));
    }
    // Left cuff arm
    p.add(Shape::line(
        vec![pt(-0.48, 0.20), pt(-0.24, 0.06), pt(-0.34, -0.16), pt(-0.48, -0.02)],
        stroke,
    ));
    // Right cuff arm
    p.add(Shape::line(
        vec![pt(0.48, 0.20), pt(0.26, 0.04), pt(0.36, -0.16), pt(0.48, -0.02)],
        stroke,
    ));
    // Inner interlocking finger ticks
    p.line_segment([pt(-0.04, -0.02), pt(0.10, -0.14)], stroke);
    p.line_segment([pt(0.04, 0.05), pt(0.18, -0.06)], stroke);
}

/// Draw one of the 5 reaction icons crisply using vector paths.
pub fn draw_reaction_icon(
    p: &Painter,
    center: Pos2,
    size: f32,
    color: Color32,
    filled: bool,
    kind: EpisodeReaction,
) {
    let sw = (size * 0.09).clamp(1.25, 2.2);
    match kind {
        EpisodeReaction::Like => draw_thumb(p, center, size, sw, color, filled, false),
        EpisodeReaction::Dislike => draw_thumb(p, center, size, sw, color, filled, true),
        EpisodeReaction::LikePlus => {
            draw_thumb(p, center - vec2(size * 0.08, 0.0), size * 0.92, sw, color, filled, false);
            draw_plus_badge(p, center + vec2(size * 0.42, -size * 0.34), size * 0.16, sw * 0.95, color);
        }
        EpisodeReaction::DislikePlus => {
            draw_thumb(p, center - vec2(size * 0.08, 0.0), size * 0.92, sw, color, filled, true);
            draw_plus_badge(p, center + vec2(size * 0.42, -size * 0.34), size * 0.16, sw * 0.95, color);
        }
        EpisodeReaction::Handshake => draw_handshake(p, center, size * 0.96, sw, color, filled),
    }
}

/// Renders the circular rating trigger at the bottom-right corner edge of `pip_rect`
/// and expands symmetrically (2 left, center Handshake, 2 right) on click.
/// Returns `(interacted, changed)` where `changed` is `Some(new_rating)` on user selection.
pub fn render_pip_rating_control(
    ctx: &egui::Context,
    pip_rect: Rect,
    rating_key: Id,
    current: Option<EpisodeReaction>,
    scale: f32,
    alpha: f32,
) -> (bool, Option<Option<EpisodeReaction>>) {
    let open_id = rating_key.with("expanded");
    let mut selected = current;
    let mut changed: Option<Option<EpisodeReaction>> = None;
    let mut is_open = ctx.data(|d| d.get_temp::<bool>(open_id)).unwrap_or(false);

    let s = scale.clamp(0.75, 1.3);
    let btn_d = 34.0 * s;
    let slot_w = 38.0 * s;
    let pad_x = 10.0 * s;
    let pill_h = 40.0 * s;
    let full_w = slot_w * 5.0 + pad_x * 2.0;

    // Anchor at the bottom-right corner edge of the live credits PiP window.
    let anchor = pos2(pip_rect.right() - 28.0 * s, pip_rect.bottom() - 28.0 * s);

    // Smooth cubic ease expansion/collapse animation.
    let t = ctx.animate_bool_responsive(open_id, is_open);
    let eased = 1.0 - (1.0 - t).powi(3);
    let cur_w = egui::lerp(btn_d..=full_w, eased);
    let cur_h = egui::lerp(btn_d..=pill_h, eased);
    let pill_rect = Rect::from_center_size(anchor, vec2(cur_w, cur_h));

    let mut interacted = false;
    let mut just_opened = false;

    egui::Area::new(rating_key.with("area"))
        .order(egui::Order::Foreground)
        .interactable(true)
        .fixed_pos(pill_rect.min)
        .movable(false)
        .constrain(false)
        .show(ctx, |ui| {
            ui.set_min_size(pill_rect.size());
            let a = alpha.clamp(0.0, 1.0);
            let corner = CornerRadius::same((cur_h * 0.5).round() as u8);

            // Soft drop shadow when expanding over the bright café poster edge.
            {
                let p = ui.painter();
                if eased > 0.05 {
                    let sh_rect = pill_rect.translate(vec2(0.0, 3.0 * s)).expand(1.5 * s);
                    p.rect_filled(
                        sh_rect,
                        CornerRadius::same(((cur_h * 0.5) + 1.5 * s).round() as u8),
                        Color32::from_black_alpha((105.0 * eased * a).round() as u8),
                    );
                }

                let bg_alpha = (egui::lerp(220.0..=242.0, eased) * a).round() as u8;
                let border_alpha = (egui::lerp(200.0..=110.0, eased) * a).round() as u8;
                let border_w = egui::lerp(1.5..=1.15, eased);
                p.rect_filled(pill_rect, corner, Color32::from_rgba_unmultiplied(18, 18, 20, bg_alpha));
                p.rect_stroke(
                    pill_rect,
                    corner,
                    Stroke::new(border_w, Color32::from_white_alpha(border_alpha)),
                    StrokeKind::Inside,
                );
            }

            if eased < 0.08 {
                let resp = ui
                    .interact(pill_rect, rating_key.with("trigger"), Sense::click())
                    .on_hover_cursor(CursorIcon::PointingHand)
                    .on_hover_text(
                        selected
                            .map(|r| format!("Rated: {} (click to change)", r.label()))
                            .unwrap_or_else(|| "Rate this episode".to_owned()),
                    );
                interacted = resp.hovered() || resp.clicked();
                let icon_kind = selected.unwrap_or(EpisodeReaction::Like);
                let icon_color = Color32::from_white_alpha((245.0 * a).round() as u8);
                let is_filled = selected.is_some();
                let p = ui.painter();
                if resp.hovered() {
                    p.circle_filled(
                        anchor,
                        btn_d * 0.5 - 1.5,
                        Color32::from_white_alpha((32.0 * a).round() as u8),
                    );
                }
                draw_reaction_icon(p, anchor, 18.0 * s, icon_color, is_filled, icon_kind);
                if resp.clicked() {
                    is_open = true;
                    just_opened = true;
                }
            } else {
                // Allocate the full pill surface so clicks inside never fall through to the PiP.
                let pill_resp = ui.allocate_rect(pill_rect, Sense::hover());
                interacted |= pill_resp.hovered();

                for (idx, kind) in EpisodeReaction::ALL.iter().copied().enumerate() {
                    // Index 2 (Handshake) stays anchored at center; 0,1 move left; 3,4 move right.
                    let offset_slots = idx as f32 - 2.0;
                    let cx = anchor.x + offset_slots * slot_w * eased;
                    let slot_rect = Rect::from_center_size(pos2(cx, anchor.y), vec2(slot_w, pill_h));
                    if slot_rect.left() < pill_rect.left() - 2.0 || slot_rect.right() > pill_rect.right() + 2.0 {
                        continue;
                    }
                    let resp = ui
                        .interact(slot_rect, rating_key.with(("slot", idx)), Sense::click())
                        .on_hover_cursor(CursorIcon::PointingHand)
                        .on_hover_text(kind.label());
                    interacted |= resp.hovered() || resp.clicked();

                    let is_active = selected == Some(kind);
                    let is_center = idx == 2;
                    let item_alpha = if is_center {
                        a
                    } else {
                        ((eased - 0.15) / 0.85).clamp(0.0, 1.0) * a
                    };

                    let p = ui.painter();
                    if is_active {
                        p.circle_filled(
                            slot_rect.center(),
                            15.0 * s,
                            Color32::from_white_alpha((52.0 * item_alpha).round() as u8),
                        );
                    } else if resp.hovered() {
                        p.circle_filled(
                            slot_rect.center(),
                            15.0 * s,
                            Color32::from_white_alpha((34.0 * item_alpha).round() as u8),
                        );
                    } else if is_center {
                        // Subtle anchor halo around the central Handshake button while expanded.
                        p.circle_filled(
                            slot_rect.center(),
                            15.0 * s,
                            Color32::from_white_alpha((24.0 * item_alpha).round() as u8),
                        );
                        p.circle_stroke(
                            slot_rect.center(),
                            15.0 * s,
                            Stroke::new(1.0, Color32::from_white_alpha((105.0 * item_alpha).round() as u8)),
                        );
                    }

                    let col = if is_active || resp.hovered() {
                        Color32::from_white_alpha((255.0 * item_alpha).round() as u8)
                    } else {
                        Color32::from_white_alpha((220.0 * item_alpha).round() as u8)
                    };
                    draw_reaction_icon(p, slot_rect.center(), 18.0 * s, col, is_active, kind);

                    if resp.clicked() && eased > 0.35 {
                        selected = if is_active { None } else { Some(kind) };
                        changed = Some(selected);
                        is_open = false;
                    }
                }
            }
        });

    // Click outside the expanded pill collapses it cleanly.
    if is_open && !just_opened && !interacted && ctx.input(|i| i.pointer.any_pressed()) {
        if let Some(pos) = ctx.input(|i| i.pointer.press_origin()) {
            if !pill_rect.expand(4.0).contains(pos) {
                is_open = false;
            }
        }
    }

    ctx.data_mut(|d| {
        d.insert_temp(open_id, is_open);
    });
    (interacted, changed)
}

/// Renders the bottom-right `Watch Credits` (normal dark outlined) and `Next Episode`
/// (solid white primary with red countdown progress bar along its bottom edge) buttons.
/// Returns `(watch_credits_clicked, next_episode_clicked)`.
#[expect(clippy::too_many_arguments, reason = "Keep the public credits overlay controls compatible with existing skins.")]
pub fn render_next_ep_action_buttons(
    ui: &mut Ui,
    primary_rect: Rect,
    secondary_rect: Rect,
    caption: &str,
    remaining: f32,
    font_size: f32,
    tk: &CinemaTokens,
    alpha: f32,
) -> (bool, bool) {
    let a = alpha.clamp(0.0, 1.0);
    let fade = |c: Color32| {
        Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), ((c.a() as f32) * a).round() as u8)
    };
    let radius = tk.pill_radius;

    // Watch Credits — normal Skip Intro dark translucent outlined button
    let wc_resp = super::panels::accessible_button(
        ui,
        secondary_rect,
        Id::unique("next_ep_watch_credits_btn"),
        "Watch Credits",
        tk,
    );
    let wc_active = wc_resp.hovered() || wc_resp.has_focus();
    let wc_fill = if wc_active {
        fade(Color32::WHITE)
    } else {
        fade(Color32::from_black_alpha(208))
    };
    let wc_fg = if wc_active {
        fade(Color32::BLACK)
    } else {
        fade(tk.text_primary)
    };
    ui.painter().rect_filled(secondary_rect, radius, wc_fill);
    ui.painter().rect_stroke(
        secondary_rect,
        radius,
        Stroke::new(1.5, fade(tk.outline_white)),
        StrokeKind::Inside,
    );
    ui.painter().text(
        secondary_rect.center(),
        Align2::CENTER_CENTER,
        "Watch Credits",
        FontId::proportional(font_size),
        wc_fg,
    );

    // Next Episode — solid white primary button with black text & bottom red countdown bar
    let ne_resp = super::panels::accessible_button(
        ui,
        primary_rect,
        Id::unique("next_ep_play_next_btn"),
        caption,
        tk,
    );
    let ne_active = ne_resp.hovered() || ne_resp.has_focus();
    let ne_fill = if ne_active {
        fade(Color32::from_rgb(230, 230, 230))
    } else {
        fade(Color32::WHITE)
    };
    ui.painter().rect_filled(primary_rect, radius, ne_fill);
    ui.painter().rect_stroke(
        primary_rect,
        radius,
        Stroke::new(1.5, fade(Color32::WHITE)),
        StrokeKind::Inside,
    );
    ui.painter().text(
        primary_rect.center(),
        Align2::CENTER_CENTER,
        caption,
        FontId::proportional(font_size),
        fade(Color32::BLACK),
    );
    let bar_h = 3.5_f32.max(tk.px(4.0));
    let bar_w = primary_rect.width() * remaining.clamp(0.0, 1.0);
    if bar_w > 0.5 {
        let bar_rect = Rect::from_min_size(
            pos2(primary_rect.left(), primary_rect.bottom() - bar_h),
            vec2(bar_w, bar_h),
        );
        ui.painter().rect_filled(bar_rect, CornerRadius::ZERO, fade(tk.accent));
    }

    (wc_resp.clicked(), ne_resp.clicked())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reaction_roundtrip_and_scores_are_symmetric() {
        assert_eq!(
            EpisodeReaction::ALL,
            [
                EpisodeReaction::LikePlus,
                EpisodeReaction::Like,
                EpisodeReaction::Handshake,
                EpisodeReaction::Dislike,
                EpisodeReaction::DislikePlus,
            ]
        );
        for kind in EpisodeReaction::ALL {
            assert_eq!(EpisodeReaction::from_str(kind.as_str()), Some(kind));
        }
        assert_eq!(EpisodeReaction::from_str("invalid"), None);
        assert_eq!(
            EpisodeReaction::ALL.map(EpisodeReaction::score),
            [2, 1, 0, -1, -2]
        );
    }

    #[test]
    fn cover_uv_crops_wider_and_taller_textures_without_stretching() {
        let vp = Rect::from_min_size(Pos2::ZERO, vec2(1280.0, 720.0));
        let exact = cover_uv(vp, vec2(1920.0, 1080.0));
        assert!((exact.width() - 1.0).abs() < 1e-4 && (exact.height() - 1.0).abs() < 1e-4);

        let wider = cover_uv(vp, vec2(2560.0, 720.0));
        assert!((wider.width() - 0.5).abs() < 1e-4 && (wider.height() - 1.0).abs() < 1e-4);
        assert!((wider.left() - 0.25).abs() < 1e-4);

        let taller = cover_uv(vp, vec2(640.0, 720.0));
        assert!((taller.width() - 1.0).abs() < 1e-4 && (taller.height() - 0.5).abs() < 1e-4);
        assert!((taller.top() - 0.25).abs() < 1e-4);
    }

    #[test]
    fn pip_rating_control_expands_and_selects_reaction() {
        let ctx = egui::Context::default();
        let pip = Rect::from_min_size(pos2(24.0, 20.0), vec2(300.0, 168.75));
        let key = Id::unique("test_pip_rating");
        let anchor = pos2(pip.right() - 28.0, pip.bottom() - 28.0);
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(1280.0, 720.0));
        let mut selected: Option<EpisodeReaction> = None;
        let mut run = |time: f64, events: Vec<egui::Event>| -> Option<Option<EpisodeReaction>> {
            let mut changed = None;
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(screen),
                    time: Some(time),
                    events,
                    ..Default::default()
                },
                |_| {
                    let (_, ch) = render_pip_rating_control(&ctx, pip, key, selected, 1.0, 1.0);
                    if let Some(new_val) = ch {
                        selected = new_val;
                        changed = ch;
                    }
                },
            );
            out.textures_delta.clear();
            changed
        };

        // Two warm-up frames so egui registers the Area's layer rect before pointer hit-testing.
        run(0.0, vec![]);
        run(0.02, vec![egui::Event::PointerMoved(anchor)]);
        // Click collapsed button to expand.
        run(
            0.05,
            vec![egui::Event::PointerButton {
                pos: anchor,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            }],
        );
        run(
            0.10,
            vec![egui::Event::PointerButton {
                pos: anchor,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            }],
        );
        assert!(ctx.data(|d| d.get_temp::<bool>(key.with("expanded"))).unwrap_or(false));

        // Let the symmetric expansion animation finish and lay out all 5 slots.
        let like_plus_pos = pos2(anchor.x - 2.0 * 38.0, anchor.y);
        run(1.0, vec![]);
        run(1.02, vec![egui::Event::PointerMoved(like_plus_pos)]);
        run(
            1.05,
            vec![egui::Event::PointerButton {
                pos: like_plus_pos,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            }],
        );
        let changed = run(
            1.10,
            vec![egui::Event::PointerButton {
                pos: like_plus_pos,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            }],
        );
        assert_eq!(changed, Some(Some(EpisodeReaction::LikePlus)));
        assert_eq!(selected, Some(EpisodeReaction::LikePlus));
        assert!(!ctx.data(|d| d.get_temp::<bool>(key.with("expanded"))).unwrap_or(true));
    }
}
