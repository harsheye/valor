use super::{vlc::VlcSkin, PlayerSkin};
use crate::player_controller::PlayerController;

pub struct TissuepaperSkin;

pub fn pill(ui: &mut egui::Ui, t: &crate::shell_tokens::ShellTokens, label: &str, selected: bool) -> egui::Response {
    let text = egui::RichText::new(label).size(crate::shell_tokens::typography::BODY)
        .color(if selected { t.window_bg } else { t.text_primary });
    let button = egui::Button::new(text)
        .fill(if selected { t.text_primary } else { t.window_bg })
        .stroke(egui::Stroke::new(1., if selected { t.text_primary } else { t.divider }))
        .corner_radius(18)
        .min_size(egui::vec2(72.,36.));
    let response = ui.add(button).on_hover_cursor(egui::CursorIcon::PointingHand);
    if response.hovered() || response.has_focus() {
        ui.painter().rect_stroke(response.rect,18,egui::Stroke::new(1.,t.accent),egui::StrokeKind::Inside);
    }
    response
}

impl PlayerSkin for TissuepaperSkin {
    fn id(&self) -> &'static str {
        "tissuepaper"
    }

    fn name(&self) -> &'static str {
        "Tissuepaper"
    }

    fn mount(&self, ctx: &egui::Context) {
        VlcSkin.mount(ctx);
    }

    fn render(&self, ui: &mut egui::Ui, controller: &mut PlayerController<'_>) {
        VlcSkin.render(ui, controller);
    }

    fn unmount(&self, ctx: &egui::Context) {
        VlcSkin.unmount(ctx);
    }
}
