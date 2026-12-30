use super::*;

/// Pending remote inspection uses the same surface and dismiss target as the title.
pub fn show_loading(ctx: &Context, reduced: bool, status: Option<&str>) -> bool {
    loading_modal(ctx, reduced, status, None, None)
}

pub fn show_archive_loading(ctx: &Context, reduced: bool, heading: Option<&str>) -> bool {
    loading_modal(ctx, reduced, None, heading, None)
}

pub fn show_remote_loading(ctx: &Context, reduced: bool, heading: Option<&str>, art: Option<&TextureHandle>) -> bool {
    loading_modal(ctx, reduced, None, heading, art)
}

fn loading_modal(ctx: &Context, reduced: bool, status: Option<&str>, heading: Option<&str>, art: Option<&TextureHandle>) -> bool {
    let screen = ctx.content_rect();
    let rect = detail_rect(screen);
    let modal = detail_modal(rect, 195).show(ctx, |ui| {
        ui.set_clip_rect(rect.intersect(screen));
        ui.set_width(rect.width());
        ui.set_height(rect.height());
        let origin = ui.min_rect().min;
        let width = rect.width();
        let h = hero_height(width, rect.height());
        let pad = if width > 600. { 40. } else { 18. };
        let w = width - pad * 2.;
        let block = |x, y, width, height, radius| {
            let r = Rect::from_min_size(origin + vec2(x, y), vec2(width, height));
            crate::motion::skeleton_rad(ui, r, radius, reduced);
        };
        if let Some(tex) = art {
            let hero = Rect::from_min_size(origin, vec2(width, h));
            crate::design_tokens::paint_cover_image(ui, tex, hero, CornerRadius::same(10));
            ui.painter().rect_filled(hero, 10, Color32::from_black_alpha(155));
        } else {
            block(0., 0., width, h, 10.);
        }
        if let Some(heading) = heading {
            let mut job = egui::text::LayoutJob::simple(
                heading.to_owned(), FontId::proportional(if width > 600. { 30. } else { 21. }),
                Color32::WHITE, w,
            );
            job.wrap.max_rows = 2;
            let title = ui.painter().layout_job(job);
            ui.painter().galley(origin + vec2(pad, h - 84. - title.size().y), title, Color32::WHITE);
        } else {
            block(pad, h - 126., w * 0.56, 42., 5.);
        }
        block(pad, h - 64., 110., 40., 5.);
        for i in 0..2 {
            block(pad + 122. + i as f32 * 48., h - 64., 40., 40., 20.);
        }
        let mut y = h + 22.;
        if let Some(status) = status {
            let text = ui
                .painter()
                .layout(status.to_owned(), FontId::proportional(14.), MUTED, w);
            let status_height = text.size().y;
            ui.painter().galley(origin + vec2(pad, y), text, MUTED);
            y += status_height + 16.;
        }
        block(pad, y, w * 0.44, 16., 3.);
        for (i, len) in [0.60, 0.58, 0.41].into_iter().enumerate() {
            block(pad, y + 38. + i as f32 * 22., w * len, 12., 3.);
            block(pad + w * 0.68, y + i as f32 * 24., w * 0.3, 12., 3.);
        }
        y += 132.;
        block(pad, y, w * 0.25, 22., 4.);
        y += 40.;
        let gap = 12.;
        let n = if width > 600. { 3 } else { 2 };
        let tile = (w + gap) / n as f32 - gap;
        for i in 0..n {
            let x = pad + i as f32 * (tile + gap);
            block(x, y, tile, tile * 0.5625, 6.);
            block(x, y + tile * 0.5625 + 12., tile * 0.76, 14., 3.);
        }
        close_button(ui, origin, rect)
    });
    modal.inner || modal.should_close()
}

#[test]
fn loading_closes_at_detail_button_on_small_and_large_screens() {
    for (size, reduced, status) in [
        (vec2(400., 560.), true, None),
        (vec2(1350., 1200.), false, Some("Connecting to peers…")),
    ] {
        let ctx = Context::default();
        let screen = Rect::from_min_size(Pos2::ZERO, size);
        let pos = detail_rect(screen).right_top() + vec2(-34., 34.);
        let frame = |events| {
            let mut closed = false;
            let mut out = ctx.run_ui(
                RawInput {
                    screen_rect: Some(screen),
                    events,
                    ..Default::default()
                },
                |ui| {
                    closed |= show_loading(ui.ctx(), reduced, status);
                },
            );
            out.textures_delta.clear();
            closed
        };
        let button = |pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        assert!(!frame(vec![]));
        assert!(!frame(vec![Event::PointerMoved(pos)]));
        assert!(!frame(vec![button(true)]));
        assert!(frame(vec![button(false)]));
    }
}
