use egui::{vec2, Color32, Frame, Rect, Sense, Stroke, Ui};

pub(crate) const LIST_BG: Color32 = Color32::from_rgb(12, 12, 16);
pub(crate) const LIST_ICON: Color32 = Color32::from_rgb(164, 164, 175);

pub(crate) fn dots(p: &egui::Painter, center: egui::Pos2, rotation: f32) {
    let (x, y) = (rotation * std::f32::consts::FRAC_PI_2).sin_cos();
    for offset in [-6., 0., 6.] {
        p.circle_filled(center + vec2(x, y) * offset, 1.9, Color32::WHITE);
    }
}

/// Keep the disclosure control inside the same surface as its actions.
pub(crate) fn actions(
    ui: &Ui,
    button: &egui::Response,
    width: f32,
    height: f32,
    rows: impl FnOnce(&mut Ui),
) {
    use egui::RectAlign;
    let popup = egui::Popup::menu(button);
    let r = button.rect;
    let screen = ui.ctx().content_rect().shrink(4.);
    let right = r.right() - width - 16. >= screen.left()
        || (r.left() + width + 16. > screen.right() && r.center().x > screen.center().x);
    let below = screen.bottom() - r.bottom();
    let above = r.top() - screen.top();
    let up = below < height + 12. && above > below;
    let align = match (up, right) {
        (false, true) => RectAlign::BOTTOM_END,
        (false, false) => RectAlign::BOTTOM_START,
        (true, true) => RectAlign::TOP_END,
        (true, false) => RectAlign::TOP_START,
    };
    let turn = ui.ctx().animate_bool_with_time(
        button.id.with("turn"),
        popup.is_open(),
        if crate::motion::reduced(ui.ctx()) {
            0.
        } else {
            0.18
        },
    );
    if !popup.is_open() {
        dots(ui.painter(), r.center(), turn);
    }
    button
        .clone()
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    action_help(button, "More options");
    popup
        .align(align)
        .align_alternatives(&[])
        .gap(-r.height())
        .width(width)
        .frame(menu_frame(ui.ctx()))
        .show(|menu| {
            menu.set_width(width);
            menu.spacing_mut().item_spacing = vec2(0., 2.);
            let header = |menu: &mut Ui| {
                let (head, hit) =
                    menu.allocate_exact_size(vec2(width, r.height() - 8.), Sense::click());
                let inset = r.width() / 2. - 8.;
                let x = if right {
                    head.right() - inset
                } else {
                    head.left() + inset
                };
                let y = head.center().y + if up { 4. } else { -4. };
                dots(menu.painter(), egui::pos2(x, y), turn);
                hit.widget_info(|| {
                    egui::WidgetInfo::labeled(egui::Role::Button, true, "Close menu")
                });
                if hit
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .clicked()
                {
                    menu.close();
                }
            };
            if !up {
                header(menu);
            }
            egui::ScrollArea::vertical()
                .max_height((below.max(above) - 12.).max(36.))
                .auto_shrink([false, true])
                .show(menu, rows);
            if up {
                header(menu);
            }
        });
}

fn explanation(label: &str) -> Option<&'static str> {
    Some(match label.trim_end_matches('…') {
        "Add to My List" => "Save this title to My List.",
        "Remove from My List" => "Take this title off My List.",
        "Remove from library" => "Hide this title from the library. Files and watch history are kept.",
        "Change TMDB" => "Choose a different movie or series for the title, artwork and description.",
        "History" => "Show viewing history for this title.",
        "Bookmark" => "Bookmark this title in History.",
        "Remove bookmark" => "Remove this title’s bookmark.",
        "Information" => "View details for this title.",
        "Play" => "Start playback.",
        "Resume" => "Continue from your last position.",
        "Add Files to Queue" => "Choose files to append to the playback queue.",
        "Clear Queue" => "Remove every queued item and keep the files.",
        "Remove from queue" => "Remove this entry from the current playback queue.",
        "Move up" => "Move this video one place earlier in the queue.",
        "Move down" => "Move this video one place later in the queue.",
        "Show Playlist Queue" | "Queue & Chapters" => "Browse queued videos and jump to a chapter.",
        "Hide Playlist Queue" => "Close the queue sidebar.",
        "Queue all" | "Add all to queue" => "Append all available videos in order to the playback queue.",
        "Remove from playlist" => "Remove this entry from the playlist and keep the file.",
        "Queue" | "Queue (Ctrl+Q)" => "See what’s playing and what comes next.",
        "Add to queue" | "Add to Queue" => "Add this video to the end of the current playback queue.",
        "Add to playlist" | "Add to Playlist" => "Choose a playlist to save this video for later.",
        "More options" | "More" => "Show more actions for this title.",
        "Restart" => "Play this video from the beginning.",
        "Play in Valor" => "Start playing this video in Valor.",
        "Play all" => "Play all videos in this group in order.",
        "Cast to device" => "Choose a nearby screen for playback.",
        "Open with" => "Choose another app to open this file.",
        "Track" => "Review and change the watched status for this title.",
        "Watchlist" => "Save this title to your Watchlist playlist.",
        "Unwatchlist" => "Remove this title from your Watchlist playlist.",
        "Manage lists" => "Choose a playlist for this file.",
        "Start a mixtape" => "Shuffle this series’ episodes or your movie library.",
        "Share" | "Share to Network" => "Open sharing options for devices on your network.",
        "Show in Finder" | "Show in Explorer" | "Show in folder" => "Reveal this video in its containing folder.",
        "File info" | "File information" => "View the file’s format, size and playback details.",
        "Mark watched" | "Mark as watched" => "Set this title’s viewing progress to complete.",
        "Mark unwatched" | "Mark as unwatched" => "Clear the watched status for this title.",
        "Bookmarks" => "Jump to a saved moment in this video.",
        "Viewing Options" => "Adjust picture and playback settings.",
        "Auto-Next" => "Toggle automatic playback of the next video.",
        "Audio only" => "Switch between audio-only and video playback.",
        "Zoom to fill" => "Fill the player by cropping the edges of the video.",
        "Picture / Color Grading" => "Adjust brightness, contrast and color.",
        "Save offline" => "Download a local copy for offline viewing.",
        "Episodes & Info" => "Browse seasons, episodes and series details.",
        "More info" => "Open the title’s description and playback options.",
        _ => return None,
    })
}

pub(crate) fn action_help(response: &egui::Response, label: &str) -> bool {
    let Some(message) = explanation(label) else { return false };
    let ctx = &response.ctx;
    let key = response.id.with(("media_help", label));
    if !response.hovered() || response.is_pointer_button_down_on() || response.clicked() {
        ctx.data_mut(|d| d.remove::<(u64, f64)>(key));
        return true;
    }
    let now = ctx.input(|i| i.time);
    let pass = ctx.cumulative_pass_nr();
    let start = ctx.data_mut(|d| {
        let start = d.get_temp::<(u64, f64)>(key)
            .filter(|(last, _)| pass.saturating_sub(*last) <= 1)
            .map_or(now, |(_, time)| time);
        d.insert_temp(key, (pass, start));
        start
    });
    let remaining = 3.0 - (now - start);
    if remaining > 0.0 {
        ctx.request_repaint_after(std::time::Duration::from_secs_f64(remaining));
    } else {
        let mut tip = egui::Tooltip::for_widget(response);
        if netflix(ctx) {
            tip.popup = tip.popup.frame(Frame::new().fill(LIST_BG).corner_radius(7).inner_margin(7));
        }
        tip.show(|ui| {
            ui.set_max_width(265.);
            ui.label(egui::RichText::new(message).size(12.5).color(ui.visuals().strong_text_color()));
        });
    }
    true
}

pub(crate) fn action_tip(response: egui::Response, label: &str) -> egui::Response {
    if action_help(&response, label) { response } else { response.on_hover_text(label) }
}

pub(crate) const CONTROL_RADIUS: u8 = 5;
pub(crate) const BG: Color32 = Color32::from_rgb(37, 35, 40);
pub(crate) const HOVER: Color32 = Color32::from_rgb(56, 53, 60);
pub(crate) fn frame() -> Frame {
    Frame::new()
        .fill(BG)
        .stroke(Stroke::new(1., Color32::from_white_alpha(42)))
        .corner_radius(CONTROL_RADIUS)
        .inner_margin(6)
}
pub(crate) fn netflix(ctx: &egui::Context) -> bool {
    ctx.data(|d| d.get_temp(egui::Id::unique("netflix_menus")).unwrap_or(false))
}

pub(crate) fn oled(ctx: &egui::Context) -> bool {
    ctx.data(|d| d.get_temp(egui::Id::unique("oled_menus")).unwrap_or(false))
}

pub(crate) fn menu_frame(ctx: &egui::Context) -> Frame {
    if oled(ctx) {
        frame().fill(Color32::BLACK).corner_radius(10).inner_margin(5)
    } else if netflix(ctx) {
        frame().fill(LIST_BG).stroke(Stroke::NONE).corner_radius(16).inner_margin(8)
    } else {
        frame()
    }
}

pub(crate) fn begin(ui: &mut Ui, width: f32, height: f32) {
    ui.set_width(width);
    ui.spacing_mut().item_spacing = vec2(0., 2.);
    let t = crate::motion::popup(
        ui,
        ui.scope_id().with("more_reveal"),
        crate::motion::reduced(ui.ctx()),
    );
    crate::motion::dropdown(ui, vec2(width + 8., height + 8.), t);
}
pub(crate) fn icon(label: &str) -> &'static str {
    match label {
        "Play all" => "play",
        "Add to Queue" | "Queue" => "queue",
        "Share to Network…" => "cloud",
        "Open in Explorer" | "Show in Finder" => "folder-open",
        "Add to playlist" => "plus",
        "Rename" | "Edit server" => "pencil-simple",
        "Exclude subfolder…" | "Exclude from library" => "minus",
        "Delete" | "Delete playlist" | "Remove" | "Remove from library" => "trash",
        "Audio only" => "music-note-simple",
        "Auto-Next" => "skip-forward",
        "Zoom to fill" => "frame-corners",
        "Bookmarks" => "bookmark-simple",
        "Viewing Options" => "eye",
        "Picture / Color Grading" => "sliders",
        s if s.starts_with("HDR") => "image",
        s if s.starts_with("Playback speed") => "speedometer",
        s if s.starts_with('✓') => "check",
        _ => "arrows-clockwise",
    }
}
pub(crate) fn row(ui: &mut Ui, icon: &'static str, label: &str) -> bool {
    crate::ui_kit::menu_action(
        ui,
        icon,
        label,
        if icon == "trash" {
            Color32::from_rgb(255, 146, 154)
        } else {
            Color32::WHITE
        },
        HOVER,
        None,
    )
}
pub(crate) fn at(ui: &mut Ui, rect: Rect, label: &str) -> bool {
    let response = ui.allocate_rect(rect, Sense::click());
    action_help(&response, label);
    if response.hovered() || response.has_focus() {
        ui.painter().rect_filled(rect, if netflix(ui.ctx()) { 9 } else { 3 }, HOVER);
    }
    let ink = if icon(label) == "trash" {
        Color32::from_rgb(255, 146, 154)
    } else {
        Color32::WHITE
    };
    crate::icons::paint_asset(
        ui.painter(),
        Rect::from_center_size(rect.left_center() + vec2(21., 0.), vec2(20., 20.)),
        icon(label),
        if netflix(ui.ctx()) && ink == Color32::WHITE { LIST_ICON } else { ink },
    );
    ui.painter().text(
        rect.left_center() + vec2(42., 0.),
        egui::Align2::LEFT_CENTER,
        label,
        if netflix(ui.ctx()) { crate::cnx_theme::font_outfit_semibold(14.) } else { egui::FontId::proportional(14.) },
        ink,
    );
    response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
}


pub(crate) fn select<T: Copy + PartialEq>(
    ui: &mut Ui, trigger: &egui::Response, current: T, choices: &[(&str, T)],
) -> Option<T> {
    let labels: Vec<_> = choices.iter().map(|&(label,_)| label).collect();
    let title = choices.iter().find(|(_,v)| *v == current).map_or("Custom", |(s,_)| *s);
    crate::cnx_kit::select_at(ui, trigger.id, trigger, title, &labels, trigger.enabled() && !labels.is_empty())
        .map(|i| choices[i].1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn queue_help_requires_three_seconds_of_continuous_hover() {
        let ctx = egui::Context::default();
        let message = explanation("Add to queue").unwrap();
        let frame = |time, x| {
            let input = egui::RawInput {
                time: Some(time),
                events: vec![egui::Event::PointerMoved(egui::pos2(x, 15.))],
                ..Default::default()
            };
            let mut out = ctx.run_ui(input, |ui| {
                let (_, response) = ui.allocate_exact_size(vec2(90., 36.), Sense::click());
                action_help(&response, "Add to queue");
            });
            out.textures_delta.clear();
            out.shapes.iter().any(|s| matches!(&s.shape, egui::Shape::Text(t) if t.galley.text() == message))
        };
        frame(0., 15.);
        assert!(!frame(0.1, 15.));
        assert!(!frame(3., 15.));
        assert!(!frame(3.05, 200.));
        assert!(!frame(4., 15.));
        assert!(!frame(6.99, 15.));
        frame(7., 15.);
        assert!(frame(7.2, 15.));
        assert!(explanation("Add to playlist").is_some());
        assert!(explanation("Toggle Favourite").is_none());
        assert!(explanation("Change TMDB…").is_some());
    }
}

/// Anchor the list to the complete strip so its original buttons stay interactive.
pub(crate) fn strip_menu(
    ui: &Ui, dots_button: &egui::Response, strip: Rect, background: egui::layers::ShapeIdx,
    rows: impl FnOnce(&mut Ui),
) {
    let mut anchor = dots_button.clone();
    anchor.rect = strip;
    anchor.interact_rect = strip;
    let screen = ui.ctx().content_rect();
    let below = screen.bottom() - strip.bottom();
    let above = strip.top() - screen.top();
    let up = below < 344. && above > below;
    let popup = egui::Popup::menu(&anchor);
    let open = popup.is_open();
    let reveal = ui.ctx().animate_bool_with_time(dots_button.id.with("expand-strip"), open,
        if crate::motion::reduced(ui.ctx()) { 0. } else { 0.15 });
    let mut cap = egui::CornerRadius::same(18);
    let mut base = cap;
    if up {
        cap.nw = 0; cap.ne = 0; base.sw = 0; base.se = 0;
    } else {
        cap.sw = 0; cap.se = 0; base.nw = 0; base.ne = 0;
    }
    ui.painter().set(background, egui::Shape::rect_filled(strip, if open { cap } else { 23.into() }, LIST_BG));
    dots(ui.painter(), dots_button.rect.center(), reveal);
    action_help(dots_button, "More options");
    let width = strip.width() - 16.;
    popup.align(if up { egui::RectAlign::TOP_END } else { egui::RectAlign::BOTTOM_END })
        .align_alternatives(&[]).gap(-1.).width(width)
        .frame(Frame::new().fill(LIST_BG).corner_radius(base).inner_margin(8))
        .show(|menu| {
            menu.set_width(width);
            menu.spacing_mut().item_spacing = vec2(0., 2.);
            let available = ((if up { above } else { below }) - 24.).max(40.);
            egui::ScrollArea::vertical().max_height(available.min(40. + 390. * reveal))
                .auto_shrink([false, true]).show(menu, rows);
        });
}
