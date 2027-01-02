use super::{draw_gradient_rect, draw_icon, fmt_time, CinemaIcon};
use egui::{vec2, Align2, Color32, CursorIcon, FontId, Pos2, Rect, Sense, Ui};

#[derive(Default)]
pub struct MiniActions {
    pub close: bool,
    pub expand: bool,
    pub toggle: bool,
}

pub fn controls(
    ui: &mut Ui,
    rect: Rect,
    title: &str,
    playing: bool,
    position: f64,
    duration: f64,
    visible: bool,
) -> MiniActions {
    let mut actions = MiniActions::default();
    let p = ui.painter();
    let compact = rect.width() < 280.;
    let pad = if compact { 10. } else { 15. };
    let white = Color32::WHITE;
    if visible {
        let shade = Color32::from_black_alpha(200);
        let height = (rect.height() * 0.44).min(78.);
        let top = Rect::from_min_size(rect.min, vec2(rect.width(), height));
        let bottom = top.translate(vec2(0., rect.height() - height));
        draw_gradient_rect(p, top, shade, Color32::TRANSPARENT);
        draw_gradient_rect(p, bottom, Color32::TRANSPARENT, shade);
        let center_y = rect.top() + if compact { 17. } else { 22. };
        let close = Pos2::new(rect.right() - 20., center_y);
        let expand = close - vec2(34., 0.);
        let font = FontId::proportional(if compact { 12. } else { 14. });
        let label = crate::ui_helpers::truncate_text_exact(
            p,
            title,
            font.clone(),
            expand.x - rect.left() - pad - 21.,
        );
        p.text(
            Pos2::new(rect.left() + pad, center_y),
            Align2::LEFT_CENTER,
            label,
            font,
            white,
        );

        let button = |id: &str, label: &str, center: Pos2, icon, size: f32| {
            let hit = Rect::from_center_size(center, vec2(33., 33.));
            let resp = ui
                .interact(hit, ui.scope_id().with(id), Sense::click())
                .on_hover_cursor(CursorIcon::PointingHand);
            resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
            let scale = if resp.is_pointer_button_down_on() {
                0.93
            } else if resp.hovered() || resp.has_focus() {
                1.16
            } else {
                1.
            };
            draw_icon(ui.painter(), center, size * scale, 2., white, icon);
            resp.clicked()
        };
        actions.close = button("mini_close", "Close player", close, CinemaIcon::Close, 22.);
        actions.expand = button(
            "mini_expand",
            "Return to full player",
            expand,
            CinemaIcon::FullscreenEnter,
            22.,
        );
        let play = Pos2::new(rect.left() + pad + 10., rect.bottom() - 26.);
        let (hint, icon) = if playing {
            (crate::tr("Pause"), CinemaIcon::Pause)
        } else {
            (crate::tr("Play"), CinemaIcon::Play)
        };
        actions.toggle = button("mini_play_pause", hint, play, icon, 24.);
        if duration > 0. {
            let time = if compact {
                fmt_time(position)
            } else {
                format!("{}  /  {}", fmt_time(position), fmt_time(duration))
            };
            ui.painter().text(
                play + vec2(21., 0.),
                Align2::LEFT_CENTER,
                time,
                FontId::proportional(12.),
                white,
            );
        }
        for offset in [6., 10.] {
            let corner = rect.right_bottom() - vec2(5., 5.);
            ui.painter().line_segment(
                [corner - vec2(offset, 0.), corner - vec2(0., offset)],
                egui::Stroke::new(1.3, Color32::from_white_alpha(170)),
            );
        }
    }
    if duration > 0. {
        let bar = Rect::from_min_size(
            rect.left_bottom() + vec2(pad, -8.),
            vec2(rect.width() - 2. * pad - 12., 3.),
        );
        let fraction = (position / duration).clamp(0., 1.) as f32;
        ui.painter()
            .rect_filled(bar, 1., Color32::from_white_alpha(80));
        ui.painter().rect_filled(
            Rect::from_min_size(bar.min, vec2(bar.width() * fraction, bar.height())),
            1.,
            Color32::from_rgb(229, 9, 20),
        );
    }
    actions
}

#[test]
fn small_player_keeps_its_title_clear_of_controls() {
    let ctx = egui::Context::default();
    for width in [192., 336., 820.] {
        let r = Rect::from_min_size(Pos2::ZERO, vec2(width, width * 9. / 16.));
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            controls(
                ui,
                r,
                "A long episode title with season and episode numbers",
                true,
                52.,
                820.,
                true,
            );
        });
        out.textures_delta.clear();
        let title = out
            .shapes
            .iter()
            .find_map(|shape| match &shape.shape {
                egui::Shape::Text(text) if text.pos.y < 30. => Some(text),
                _ => None,
            })
            .unwrap();
        assert!(title.pos.x + title.galley.size().x < r.right() - 70.);
    }
}
