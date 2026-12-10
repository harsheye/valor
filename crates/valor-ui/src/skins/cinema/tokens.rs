use egui::{Color32, CornerRadius, Rect};

#[derive(Debug, Clone, Copy)]
pub struct CinemaTokens {
    pub scale: f32,

    pub accent: Color32,
    pub panel_bg: Color32,
    pub body_bg: Color32,
    pub hover_bg: Color32,
    pub text_primary: Color32,
    pub text_secondary: Color32,
    pub track_bg: Color32,
    pub divider: Color32,
    pub outline_white: Color32,
    pub gradient_top: Color32,
    pub gradient_bottom: Color32,
    pub focus_ring: Color32,

    pub panel_radius: CornerRadius,
    pub pill_radius: CornerRadius,

    pub top_gradient_h: f32,
    pub bottom_gradient_h: f32,
    pub top_back_left: f32,
    pub top_back_top: f32,
    pub top_back_glyph: f32,
    pub top_flag_right: f32,
    pub top_flag_top: f32,
    pub mini_progress_w: f32,
    pub mini_progress_h: f32,

    pub control_row_h: f32,
    pub control_row_bottom: f32,
    pub slot_w: f32,
    pub icon_size: f32,
    pub icon_stroke: f32,
    pub right_group_gap: f32,
    pub title_x: f32,
    pub title_font: f32,

    pub seekbar_bottom: f32,
    pub seekbar_h: f32,
    pub seekbar_hover_h: f32,
    pub seekbar_handle_r: f32,

    pub volume_popup_w: f32,
    pub volume_popup_h: f32,
    pub volume_track_w: f32,
    pub volume_handle_d: f32,

    pub sub_font_size: f32,
    pub sub_bottom_offset: f32,

    pub panel_bottom_anchor: f32,
    pub next_ep_w: f32,
    pub next_ep_h: f32,
    pub next_ep_right: f32,
    pub next_ep_header_h: f32,
    pub next_ep_thumb_w: f32,
    pub next_ep_thumb_h: f32,
    pub next_ep_play_d: f32,

    pub episodes_w: f32,
    pub episodes_h: f32,
    pub episodes_header_h: f32,
    pub episodes_row_h: f32,
    pub episodes_expanded_h: f32,
    pub episodes_thumb_w: f32,
    pub episodes_thumb_h: f32,
    pub episodes_progress_w: f32,
    pub episodes_progress_h: f32,
    pub season_row_h: f32,

    pub tracks_w: f32,
    pub tracks_h: f32,
    pub tracks_audio_col_w: f32,
    pub tracks_row_h: f32,

    pub speed_w: f32,
    pub speed_h: f32,
    pub speed_active_ring_d: f32,
    pub speed_dot_d: f32,
}

impl CinemaTokens {
    pub const BASE_W: f32 = 1920.0;
    pub const BASE_H: f32 = 1080.0;

    pub fn compute_scale(viewport: Rect) -> f32 {
        let sx = (viewport.width() / Self::BASE_W).max(0.1);
        let sy = (viewport.height() / Self::BASE_H).max(0.1);
        sx.min(sy)
    }

    pub fn for_viewport(viewport: Rect, valor_accent: Color32) -> Self {
        let scale = Self::compute_scale(viewport);
        // Never use Netflix red in the Cinema skin; fall back to Valor's orange accent.
        let is_red = valor_accent.r() > 180 && valor_accent.g() < 40 && valor_accent.b() < 40;
        let valor_accent = if is_red {
            Color32::from_rgb(0xF6, 0x82, 0x1F)
        } else {
            valor_accent
        };
        Self {
            scale,
            accent: valor_accent,
            panel_bg: Color32::from_rgb(0x26, 0x26, 0x26),
            body_bg: Color32::from_rgb(0x14, 0x14, 0x14),
            hover_bg: Color32::from_rgb(0x3c, 0x3c, 0x3c),
            text_primary: Color32::WHITE,
            text_secondary: Color32::from_rgb(0xb3, 0xb3, 0xb3),
            track_bg: Color32::from_rgb(0x5a, 0x5a, 0x5a),
            divider: Color32::from_rgba_unmultiplied(255, 255, 255, 36),
            outline_white: Color32::WHITE,
            gradient_top: Color32::from_rgba_unmultiplied(0, 0, 0, 210),
            gradient_bottom: Color32::from_rgba_unmultiplied(0, 0, 0, 230),
            focus_ring: valor_accent,

            panel_radius: CornerRadius::ZERO,
            pill_radius: CornerRadius::same((4.0 * scale).round().max(2.0) as u8),

            top_gradient_h: 160.0 * scale,
            bottom_gradient_h: 300.0 * scale,
            top_back_left: 42.0 * scale,
            top_back_top: 42.0 * scale,
            top_back_glyph: 48.0 * scale,
            top_flag_right: 50.0 * scale,
            top_flag_top: 42.0 * scale,
            mini_progress_w: 300.0 * scale,
            mini_progress_h: (3.0 * scale).max(1.5),

            control_row_h: 82.0 * scale,
            control_row_bottom: 28.0 * scale,
            slot_w: 72.0 * scale,
            icon_size: 46.0 * scale,
            icon_stroke: (3.5 * scale).max(1.5),
            right_group_gap: 20.0 * scale,
            title_x: 700.0 * scale,
            title_font: (26.0 * scale).max(11.0),

            seekbar_bottom: 100.0 * scale,
            seekbar_h: (4.0 * scale).max(2.0),
            seekbar_hover_h: (8.0 * scale).max(4.0),
            seekbar_handle_r: (10.0 * scale).max(5.0),

            volume_popup_w: 42.0 * scale,
            volume_popup_h: 216.0 * scale,
            volume_track_w: 14.0 * scale,
            volume_handle_d: 28.0 * scale,

            sub_font_size: (50.0 * scale).max(16.0),
            sub_bottom_offset: 170.0 * scale,

            panel_bottom_anchor: 116.0 * scale,
            next_ep_w: 875.0 * scale,
            next_ep_h: 343.0 * scale,
            next_ep_right: 71.0 * scale,
            next_ep_header_h: 92.0 * scale,
            next_ep_thumb_w: 311.0 * scale,
            next_ep_thumb_h: 174.0 * scale,
            next_ep_play_d: 96.0 * scale,

            episodes_w: 950.0 * scale,
            episodes_h: 810.0 * scale,
            episodes_header_h: 88.0 * scale,
            episodes_row_h: 106.0 * scale,
            episodes_expanded_h: 298.0 * scale,
            episodes_thumb_w: 312.0 * scale,
            episodes_thumb_h: 175.0 * scale,
            episodes_progress_w: 165.0 * scale,
            episodes_progress_h: (2.0 * scale).max(1.5),
            season_row_h: 67.0 * scale,

            tracks_w: 843.0 * scale,
            tracks_h: 862.0 * scale,
            tracks_audio_col_w: 441.0 * scale,
            tracks_row_h: 68.0 * scale,

            speed_w: 1050.0 * scale,
            speed_h: 275.0 * scale,
            speed_active_ring_d: 66.0 * scale,
            speed_dot_d: 18.0 * scale,
        }
    }

    pub fn px(&self, base_px: f32) -> f32 {
        base_px * self.scale
    }
}
