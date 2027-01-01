use egui::{vec2, Color32, Frame, Rect, Sense, Stroke, Ui};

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
        frame().fill(crate::ui_kit::palette(ctx).bg).stroke(Stroke::NONE).corner_radius(12)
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
    if response.hovered() || response.has_focus() {
        ui.painter().rect_filled(rect, 3, HOVER);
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
        ink,
    );
    ui.painter().text(
        rect.left_center() + vec2(42., 0.),
        egui::Align2::LEFT_CENTER,
        label,
        egui::FontId::proportional(14.),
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
