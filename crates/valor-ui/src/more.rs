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


/// A measured single-choice list shared by page controls and modal forms.
pub(crate) fn select<T: Copy + PartialEq>(
    ui: &mut Ui, trigger: &egui::Response, current: T, choices: &[(&str, T)],
) -> Option<T> {
    use egui::{Align2, FontId, StrokeKind};
    let font = FontId::proportional(13.);
    let text = Color32::from_gray(240);
    let rect = trigger.rect;
    let active = trigger.hovered() || trigger.has_focus();
    let p = ui.painter();
    p.rect(rect, CONTROL_RADIUS, Color32::from_white_alpha(if active { 32 } else { 14 }),
        Stroke::new(1.,Color32::from_white_alpha(28)),StrokeKind::Inside);
    let title = choices.iter().find(|(_,v)| *v == current).map_or("Custom", |(s,_)| *s);
    trigger.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button,true,title));
    let c = rect.right_center()-vec2(15.,0.);
    let mut clip = rect;
    clip.max.x = c.x - 9.;
    p.with_clip_rect(clip).text(rect.left_center()+vec2(12.,0.),Align2::LEFT_CENTER,title,font.clone(),text);
    p.add(egui::Shape::line(vec![c-vec2(4.,2.),c+vec2(0.,2.),c+vec2(4.,-2.)],Stroke::new(1.4,text)));
    if active { ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand); }
    let width = choices.iter().map(|(s,_)| p.layout_no_wrap((*s).into(),font.clone(),text).size().x)
        .fold(90.,f32::max).ceil()+50.;
    let mut picked = None;
    egui::Popup::menu(trigger).gap(5.).width(width)
        .frame(frame().fill(Color32::from_rgb(26,25,29)).corner_radius(CONTROL_RADIUS).inner_margin(4))
        .show(|menu| {
            menu.set_width(width);
            menu.spacing_mut().item_spacing = vec2(0.,0.);
            for (index,&(label,value)) in choices.iter().enumerate() {
                let (r, response) = menu.allocate_exact_size(vec2(width,33.),Sense::click());
                let selected = current == value;
                response.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton,true,selected,label));
                let painter = menu.painter();
                if index > 0 {
                    painter.hline(r.left()+8. ..=r.right()-8.,r.top(),Stroke::new(1.,Color32::from_white_alpha(19)));
                }
                if response.hovered() || response.has_focus() || selected {
                    painter.rect_filled(r.shrink(1.),2,if response.hovered() || response.has_focus() { HOVER } else { BG });
                }
                painter.text(r.left_center()+vec2(10.,0.),Align2::LEFT_CENTER,label,font.clone(),text);
                if selected {
                    crate::icons::paint_asset(painter,Rect::from_center_size(r.right_center()-vec2(17.,0.),vec2(16.,16.)),"check",text);
                }
                if response.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                    picked = Some(value);
                    menu.close();
                }
            }
        });
    picked
}

pub(crate) fn select_row<T: Copy + PartialEq>(ui:&mut Ui,title:&str,current:T,choices:&[(&str,T)],width:f32)->T {
    let mut next = current;
    ui.separator();
    let mut button = |ui:&mut Ui| {
        let (_,response) = ui.allocate_exact_size(vec2(width.min(ui.available_width()),34.),Sense::click());
        if let Some(v) = select(ui,&response,current,choices) { next = v; }
    };
    if ui.available_width() < width + 144. {
        ui.label(title);
        button(ui);
    } else {
        ui.horizontal(|ui| {
            ui.label(title);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center),button);
        });
    }
    next
}
