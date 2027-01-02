use egui::{vec2, Align2, Color32, FontId, Frame, Sense, Stroke, StrokeKind, Ui};

pub const PANEL: Color32 = Color32::from_rgb(38, 40, 46);
pub const FIELD: Color32 = Color32::from_rgb(29, 32, 36);
pub const EDGE: Color32 = Color32::from_rgb(59, 62, 70);
pub const MUTED: Color32 = Color32::from_rgb(181, 184, 195);
pub const LINK: Color32 = Color32::from_rgb(255, 120, 132);
pub const PRIMARY: Color32 = Color32::from_rgb(183, 57, 70);
pub const SELECTED: Color32 = Color32::from_rgb(61, 43, 49);

pub fn panel() -> Frame {
    Frame::new()
        .fill(PANEL)
        .stroke(Stroke::new(1., EDGE))
        .corner_radius(24)
        .inner_margin(24)
}

pub(crate) fn choice(ui: &mut Ui, label: &str, subtitle: Option<&str>, active: bool) -> bool {
    let height = if subtitle.is_some() { 54. } else { 32. };
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, active, label));
    let hover = resp.hovered() || resp.has_focus();
    let fill = if active {
        SELECTED
    } else if hover {
        EDGE
    } else {
        PANEL
    };
    let stroke = if active {
        Stroke::new(1., PRIMARY)
    } else if subtitle.is_some() {
        Stroke::new(1., EDGE)
    } else {
        Stroke::NONE
    };
    let p = ui.painter();
    p.rect(
        r,
        if subtitle.is_some() { 12 } else { 5 },
        fill,
        stroke,
        StrokeKind::Inside,
    );
    let start = r.left_center() + vec2(12., 0.);
    p.text(
        start - vec2(0., if subtitle.is_some() { 9. } else { 0. }),
        Align2::LEFT_CENTER,
        label,
        FontId::proportional(14.),
        Color32::WHITE,
    );
    if let Some(detail) = subtitle {
        p.text(
            start + vec2(0., 10.),
            Align2::LEFT_CENTER,
            detail,
            FontId::proportional(12.),
            MUTED,
        );
    }
    if active {
        crate::icons::paint_asset(
            p,
            egui::Rect::from_center_size(r.right_center() - vec2(18., 0.), vec2(16., 16.)),
            "check",
            LINK,
        );
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
}


pub(crate) fn dismiss_cross(ui: &mut Ui) -> bool {
    let (r, response) = ui.allocate_exact_size(vec2(36., 36.), Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, crate::tr("Close")));
    let hot = response.hovered() || response.has_focus();
    let stroke = Stroke::new(if hot { 2.8 } else { 2.2 }, Color32::from_rgb(255, 63, 79));
    for delta in [vec2(7.,7.),vec2(7.,-7.)] {
        ui.painter().line_segment([r.center()-delta, r.center()+delta],stroke);
    }
    response.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text("Close (Esc)").clicked()
}
