use egui::Color32;

pub mod dimensions {
    pub const TITLEBAR_HEIGHT: f32 = 42.0;
    pub const WINDOW_BUTTON_WIDTH: f32 = 42.0;
    pub const WINDOW_BUTTON_HEIGHT: f32 = TITLEBAR_HEIGHT;
    pub const TITLEBAR_SETTINGS_WIDTH: f32 = 40.0;
    pub const TOOLBAR_BUTTON_SIZE: f32 = crate::layout::TOOLBAR_BTN_H;
    pub const ICON_SIZE_TITLEBAR: f32 = 16.0;
    pub const SEARCH_HEIGHT: f32 = 34.0;
    pub const SEARCH_MIN_WIDTH: f32 = 200.0;
    pub const SEARCH_MAX_WIDTH: f32 = 640.0;
    pub const NAV_WIDTH_DEFAULT: f32 = 272.0;
    pub const NAV_WIDTH_MIN: f32 = 240.0;
    pub const NAV_WIDTH_MAX: f32 = 320.0;
    pub const NAV_WIDTH_COLLAPSED: f32 = crate::layout::RAIL_W;
    pub const HAMBURGER_SIZE: f32 = 32.0;
    pub const NAV_ROW_HEIGHT: f32 = crate::layout::ROW_PITCH;
    pub const TREE_ROW_HEIGHT: f32 = crate::layout::ROW_PITCH;
    pub const ICON_SIZE_NAV: f32 = crate::layout::ICON_BOX;
    pub const ICON_SIZE_TOOLBAR: f32 = 16.0;
    pub const ICON_SIZE_TREE: f32 = crate::layout::ICON_BOX;
    pub const ICON_SIZE_HEADER: f32 = crate::layout::TITLE_ICON_SIZE;
    pub const ACCENT_PILL_WIDTH: f32 = crate::layout::PILL_W;
    pub const ACCENT_PILL_HEIGHT: f32 = crate::layout::PILL_H;
    pub const TOOLBAR_HEIGHT: f32 = crate::layout::TOOLBAR_BTN_H;
    pub const POPUP_ROW_HEIGHT: f32 = 32.0;
    pub const POPUP_PADDING: f32 = 8.0;
    pub const TREE_INDENT_PER_LEVEL: f32 = crate::layout::TREE_INDENT;
    pub const MIN_WINDOW_WIDTH: f32 = 960.0;
    pub const MIN_WINDOW_HEIGHT: f32 = 600.0;
}

pub mod radii {
    pub const CONTROLS: u8 = 8;
    pub const PANELS: u8 = 16;
    pub const PILL: u8 = 8;
}

pub mod spacing {
    pub const PAD_4: f32 = 4.0;
    pub const PAD_8: f32 = 8.0;
    pub const PAD_12: f32 = 12.0;
    pub const PAD_16: f32 = 16.0;
    pub const PAD_24: f32 = 24.0;
    pub const PAD_32: f32 = 32.0;
    pub const SECTION_GAP: f32 = 24.0;
    pub const CONTENT_PADDING_X: f32 = crate::layout::PAGE_PAD_X_NARROW;
    pub const CONTENT_PADDING_Y: f32 = crate::layout::PAGE_PAD_TOP;
    pub const TOOLBAR_GAP: f32 = crate::layout::TOOLBAR_GAP;
    pub const SCALE: [f32; 6] = [4.0, 8.0, 12.0, 16.0, 24.0, 32.0];
}

pub mod typography {
    pub const PAGE_TITLE: f32 = 28.0;
    pub const DATE_HEADING: f32 = 16.0;
    pub const BODY: f32 = 14.0;
    pub const NAV_ITEM: f32 = 14.0;
    pub const TITLEBAR_APP_NAME: f32 = 14.0;
    pub const SUMMARY_TEXT: f32 = 14.0;
    pub const SECONDARY: f32 = 12.0;
    pub const SECTION_LABEL: f32 = 12.0;
}

#[derive(Debug, Clone)]
pub struct ShellTokens {
    pub window_bg: Color32,
    pub chrome_bg: Color32,
    pub nav_surface: Color32,
    pub content_surface: Color32,
    pub divider: Color32,
    pub divider_strong: Color32,
    pub text_primary: Color32,
    pub text_secondary: Color32,
    pub text_tertiary: Color32,
    pub text_muted: Color32,
    pub field_fill: Color32,
    pub field_border: Color32,
    pub accent: Color32,
    pub accent_hover: Color32,
    pub text_on_accent: Color32,
    pub active_nav_tint: Color32,
    pub selected_fill: Color32,
    /// When true, the results dropdown only paints in modal
    /// (SmallSearch) mode — the Default theme's inline titlebar
    /// field opens the centered modal instead of an anchored drop.
    pub search_dropdown_modal_gated: bool,
    pub hover_fill: Color32,
    pub close_hover: Color32,
    pub close_pressed: Color32,
    pub pressed_fill: Color32,
    pub warning: Color32,
    pub card_fill: Color32,
    pub card_border: Color32,
    pub row_divider: Color32,
    pub control_track: Color32,
    pub danger: Color32,
    pub danger_bg: Color32,
    pub danger_border: Color32,
    pub danger_text: Color32,
    pub success: Color32,
    pub avatar_palette: [Color32; 8],
    pub heatmap: [Color32; 5],
    pub player_bar_bg: Color32,
    pub scrubber_fill: Color32,
    pub scrubber_track: Color32,
    pub scrubber_knob: Color32,
    pub soft_accent: Color32,
    pub is_light_mode: bool,
    pub theme: crate::theme::ValorTheme,
    pub skin: crate::skin::ValorSkin,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AccentTheme {
    Ember,
    Ocean,
    Orchid,
    Rose,
    Moss,
}

impl AccentTheme {
    pub const ALL: [AccentTheme; 5] = [
        AccentTheme::Ember,
        AccentTheme::Ocean,
        AccentTheme::Orchid,
        AccentTheme::Rose,
        AccentTheme::Moss,
    ];

    pub fn from_id(id: &str) -> Self {
        match id.trim().to_ascii_lowercase().as_str() {
            "ocean" => Self::Ocean,
            "orchid" => Self::Orchid,
            "rose" => Self::Rose,
            "moss" => Self::Moss,
            _ => Self::Ember,
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            Self::Ember => "ember",
            Self::Ocean => "ocean",
            Self::Orchid => "orchid",
            Self::Rose => "rose",
            Self::Moss => "moss",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Ember => "Ember",
            Self::Ocean => "Ocean",
            Self::Orchid => "Orchid",
            Self::Rose => "Rose",
            Self::Moss => "Moss",
        }
    }

    pub fn color(self, light: bool) -> Color32 {
        match (self, light) {
            (Self::Ember, false) => Color32::from_rgb(0xE8, 0x87, 0x3A),
            (Self::Ember, true) => Color32::from_rgb(0xC2, 0x65, 0x1A),
            (Self::Ocean, false) => Color32::from_rgb(0x35, 0xC4, 0xD2),
            (Self::Ocean, true) => Color32::from_rgb(0x0D, 0x8A, 0x96),
            (Self::Orchid, false) => Color32::from_rgb(0xAB, 0x8D, 0xFF),
            (Self::Orchid, true) => Color32::from_rgb(0x6D, 0x4F, 0xD6),
            (Self::Rose, false) => Color32::from_rgb(0xF5, 0x6B, 0x8A),
            (Self::Rose, true) => Color32::from_rgb(0xC9, 0x2F, 0x55),
            (Self::Moss, false) => Color32::from_rgb(0x95, 0xD4, 0x5F),
            (Self::Moss, true) => Color32::from_rgb(0x4B, 0x8A, 0x1C),
        }
    }
}

impl Default for ShellTokens {
    fn default() -> Self {
        Self {
            theme: crate::theme::ValorTheme::default(),
            window_bg: Color32::from_rgb(0x10, 0x10, 0x10),
            chrome_bg: Color32::from_rgb(0x10, 0x10, 0x10),
            nav_surface: Color32::from_rgb(0x10, 0x10, 0x10),
            content_surface: Color32::from_rgb(0x1E, 0x1E, 0x1E),
            divider: Color32::from_rgba_unmultiplied(255, 255, 255, 31),
            divider_strong: Color32::from_rgba_unmultiplied(255, 255, 255, 41),
            text_primary: Color32::from_rgb(0xFF, 0xFF, 0xFF),
            text_secondary: Color32::from_rgb(0xB0, 0xB0, 0xB0),
            text_tertiary: Color32::from_rgb(0x72, 0x72, 0x72),
            text_muted: Color32::from_rgb(0x72, 0x72, 0x72),
            field_fill: Color32::from_rgb(0x12, 0x12, 0x12),
            field_border: Color32::from_rgba_unmultiplied(255, 255, 255, 26),
            accent: Color32::from_rgb(168, 85, 247),
            accent_hover: Color32::from_rgb(192, 132, 252),
            text_on_accent: Color32::WHITE,
            active_nav_tint: Color32::from_rgb(30, 21, 38),
            selected_fill: Color32::from_rgba_unmultiplied(168, 85, 247, 36),
            search_dropdown_modal_gated: false,
            hover_fill: Color32::from_rgba_unmultiplied(255, 255, 255, 15),
            close_hover: Color32::from_rgb(0xC4, 0x2B, 0x1C),
            close_pressed: Color32::from_rgb(0xA5, 0x23, 0x13),
            pressed_fill: Color32::from_rgba_unmultiplied(255, 255, 255, 26),
            warning: Color32::from_rgb(0xD0, 0xD0, 0xD0),
            card_fill: Color32::from_rgb(0x21, 0x21, 0x21),
            card_border: Color32::from_rgb(0x32, 0x32, 0x36),
            row_divider: Color32::from_rgb(0x2B, 0x2B, 0x2F),
            control_track: Color32::from_rgb(0x14, 0x14, 0x16),
            danger: Color32::from_rgb(0xD8, 0x8A, 0x8A),
            danger_bg: Color32::from_rgb(0x2A, 0x15, 0x12),
            danger_border: Color32::from_rgb(0x4A, 0x24, 0x20),
            danger_text: Color32::from_rgb(0xFF, 0x8F, 0x82),
            success: Color32::from_rgb(0x9C, 0xC7, 0xA5),
            avatar_palette: [
                Color32::from_rgb(76, 87, 105),
                Color32::from_rgb(96, 75, 84),
                Color32::from_rgb(75, 94, 84),
                Color32::from_rgb(93, 83, 68),
                Color32::from_rgb(72, 91, 99),
                Color32::from_rgb(91, 77, 101),
                Color32::from_rgb(98, 83, 72),
                Color32::from_rgb(70, 91, 81),
            ],
            heatmap: [
                Color32::from_rgb(34, 38, 48),
                Color32::from_rgb(139, 44, 92),
                Color32::from_rgb(190, 48, 108),
                Color32::from_rgb(236, 72, 127),
                Color32::from_rgb(255, 128, 168),
            ],
            player_bar_bg: Color32::from_rgba_unmultiplied(16, 16, 18, 220),
            scrubber_fill: Color32::from_rgb(0xE8, 0x87, 0x3A),
            scrubber_track: Color32::from_white_alpha(102),
            scrubber_knob: Color32::from_rgb(0xE8, 0x87, 0x3A),
            soft_accent: Color32::from_rgba_unmultiplied(0xE8, 0x87, 0x3A, 41),
            is_light_mode: false,
            skin: crate::skin::ValorSkin::default(),
        }
    }
}

impl ShellTokens {
    pub fn from_accent_and_mode(accent_id: &str, mode: &str, os_is_light: bool) -> Self {
        let light = match mode.trim().to_ascii_lowercase().as_str() {
            "light" => true,
            "dark" => false,
            _ => os_is_light,
        };
        let accent = AccentTheme::from_id(accent_id).color(light);
        let soft = Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), 41);
        let mut t = Self {
            is_light_mode: light,
            accent,
            accent_hover: Color32::from_rgb(
                accent.r().saturating_add(16),
                accent.g().saturating_add(16),
                accent.b().saturating_add(16),
            ),
            soft_accent: soft,
            selected_fill: soft,
            ..Default::default()
        };

        if light {
            t.window_bg = Color32::from_rgb(0xF6, 0xF6, 0xF8);
            t.content_surface = Color32::from_rgb(0xF6, 0xF6, 0xF8);
            t.chrome_bg = Color32::from_rgb(0xFF, 0xFF, 0xFF);
            t.nav_surface = Color32::from_rgb(0xFF, 0xFF, 0xFF);
            t.card_fill = Color32::from_rgb(0xFF, 0xFF, 0xFF);
            t.field_fill = Color32::from_rgb(0xF0, 0xF0, 0xF3);
            t.control_track = Color32::from_rgb(0xF0, 0xF0, 0xF3);
            t.divider = Color32::from_rgb(0xDC, 0xDC, 0xE2);
            t.divider_strong = Color32::from_rgb(0xC8, 0xC8, 0xD2);
            t.card_border = Color32::from_rgb(0xDC, 0xDC, 0xE2);
            t.field_border = Color32::from_rgb(0xDC, 0xDC, 0xE2);
            t.row_divider = Color32::from_rgb(0xE6, 0xE6, 0xEC);
            t.hover_fill = Color32::from_rgb(0xE8, 0xE8, 0xEE);
            t.pressed_fill = Color32::from_rgb(0xDD, 0xDD, 0xE5);
            t.text_primary = Color32::from_rgb(0x1A, 0x1A, 0x20);
            t.text_secondary = Color32::from_rgb(0x6B, 0x6B, 0x78);
            t.text_muted = Color32::from_rgb(0x6B, 0x6B, 0x78);
            t.text_tertiary = Color32::from_rgb(0x6B, 0x6B, 0x78);
            t.text_on_accent = Color32::WHITE;
            t.active_nav_tint = Self::blend_rgb(t.chrome_bg, accent, 0.16);
        } else {
            t.window_bg = Color32::from_rgb(0x08, 0x08, 0x0A);
            t.content_surface = Color32::from_rgb(0x08, 0x08, 0x0A);
            t.chrome_bg = Color32::from_rgb(0x0E, 0x0E, 0x11);
            t.nav_surface = Color32::from_rgb(0x0E, 0x0E, 0x11);
            t.card_fill = Color32::from_rgb(0x0E, 0x0E, 0x11);
            t.field_fill = Color32::from_rgb(0x14, 0x14, 0x18);
            t.control_track = Color32::from_rgb(0x14, 0x14, 0x18);
            t.divider = Color32::from_rgb(0x26, 0x26, 0x2C);
            t.divider_strong = Color32::from_rgb(0x36, 0x36, 0x3E);
            t.card_border = Color32::from_rgb(0x26, 0x26, 0x2C);
            t.field_border = Color32::from_rgb(0x26, 0x26, 0x2C);
            t.row_divider = Color32::from_rgb(0x20, 0x20, 0x26);
            t.hover_fill = Color32::from_rgb(0x1C, 0x1C, 0x22);
            t.pressed_fill = Color32::from_rgb(0x24, 0x24, 0x2C);
            t.text_primary = Color32::from_rgb(0xEC, 0xEC, 0xF0);
            t.text_secondary = Color32::from_rgb(0x8D, 0x8D, 0x98);
            t.text_muted = Color32::from_rgb(0x8D, 0x8D, 0x98);
            t.text_tertiary = Color32::from_rgb(0x8D, 0x8D, 0x98);
            t.text_on_accent = Color32::from_rgb(0x10, 0x10, 0x10);
            t.active_nav_tint = Self::blend_rgb(t.chrome_bg, accent, 0.16);
        }
        t.scrubber_fill = accent;
        t.scrubber_knob = accent;
        t.theme.accent_blue = accent;
        t.theme.accent_amber = accent;
        t.theme.accent_amber_light = t.accent_hover;
        t
    }

    fn lerp_c32(a: Color32, b: Color32, t: f32) -> Color32 {
        let ch = |x: u8, y: u8| -> u8 {
            ((x as f32) + ((y as f32) - (x as f32)) * t).round().clamp(0.0, 255.0) as u8
        };
        Color32::from_rgba_unmultiplied(ch(a.r(), b.r()), ch(a.g(), b.g()), ch(a.b(), b.b()), ch(a.a(), b.a()))
    }

    pub fn animate_toward(&mut self, target: &Self, step: f32) -> bool {
        if step >= 0.999 {
            *self = target.clone();
            return false;
        }
        let mut animating = false;
        let mut step_col = |cur: &mut Color32, dst: Color32| {
            if *cur != dst {
                let next = Self::lerp_c32(*cur, dst, step);
                if next == *cur {
                    *cur = dst;
                } else {
                    *cur = next;
                    if *cur != dst {
                        animating = true;
                    }
                }
            }
        };
        step_col(&mut self.window_bg, target.window_bg);
        step_col(&mut self.chrome_bg, target.chrome_bg);
        step_col(&mut self.nav_surface, target.nav_surface);
        step_col(&mut self.content_surface, target.content_surface);
        step_col(&mut self.divider, target.divider);
        step_col(&mut self.divider_strong, target.divider_strong);
        step_col(&mut self.text_primary, target.text_primary);
        step_col(&mut self.text_secondary, target.text_secondary);
        step_col(&mut self.text_tertiary, target.text_tertiary);
        step_col(&mut self.text_muted, target.text_muted);
        step_col(&mut self.field_fill, target.field_fill);
        step_col(&mut self.field_border, target.field_border);
        step_col(&mut self.accent, target.accent);
        step_col(&mut self.accent_hover, target.accent_hover);
        step_col(&mut self.text_on_accent, target.text_on_accent);
        step_col(&mut self.active_nav_tint, target.active_nav_tint);
        step_col(&mut self.selected_fill, target.selected_fill);
        step_col(&mut self.soft_accent, target.soft_accent);
        step_col(&mut self.hover_fill, target.hover_fill);
        step_col(&mut self.pressed_fill, target.pressed_fill);
        step_col(&mut self.card_fill, target.card_fill);
        step_col(&mut self.card_border, target.card_border);
        step_col(&mut self.row_divider, target.row_divider);
        step_col(&mut self.control_track, target.control_track);
        self.is_light_mode = target.is_light_mode;
        self.scrubber_fill = target.scrubber_fill;
        self.scrubber_knob = target.scrubber_knob;
        self.theme = target.theme.clone();
        self.skin = target.skin.clone();
        animating
    }

    pub fn from_skin_id(skin_id: &str) -> Self {
        Self::from_skin_and_path(skin_id, "")
    }

    pub fn from_skin_and_path(skin_id: &str, custom_skin_path: &str) -> Self {
        let mut t = Self::default();
        match skin_id {
            "cnx" => {
                t.window_bg = Color32::from_rgb(0x0F, 0x0E, 0x0D);
                t.chrome_bg = Color32::from_rgb(0x0F, 0x0E, 0x0D);
                t.nav_surface = Color32::from_rgb(0x0F, 0x0E, 0x0D);
                t.content_surface = Color32::from_rgb(0x0F, 0x0E, 0x0D);
                t.card_fill = Color32::from_rgb(0x18, 0x16, 0x14);
                t.card_border = Color32::from_rgb(0x26, 0x23, 0x1F);
                t.row_divider = Color32::from_rgb(0x24, 0x21, 0x1E);
                t.field_fill = Color32::from_rgb(0x12, 0x10, 0x0E);
                t.control_track = Color32::from_rgb(0x12, 0x10, 0x0E);
                t.field_border = Color32::from_rgb(0x26, 0x23, 0x1F);
                t.divider = Color32::from_rgb(0x24, 0x21, 0x1E);
                t.divider_strong = Color32::from_rgb(0x38, 0x33, 0x2D);
                t.accent = Color32::from_rgb(0xF0, 0x8A, 0x3C);
                t.accent_hover = Color32::from_rgb(0xF7, 0xA4, 0x62);
                t.text_on_accent = Color32::from_rgb(0x1A, 0x0F, 0x05);
                t.active_nav_tint = Color32::from_rgb(0x24, 0x1C, 0x15);
                t.selected_fill = Color32::from_rgb(0x24, 0x1C, 0x15);
                t.text_primary = Color32::from_rgb(0xF3, 0xEF, 0xE9);
                t.text_secondary = Color32::from_rgb(0xA8, 0xA2, 0x9A);
                t.text_tertiary = Color32::from_rgb(0x78, 0x71, 0x6A);
                t.text_muted = Color32::from_rgb(0xA8, 0xA2, 0x9A);
                t.danger_bg = Color32::from_rgb(0x2A, 0x15, 0x12);
                t.danger_border = Color32::from_rgb(0x4A, 0x24, 0x20);
                t.danger_text = Color32::from_rgb(0xFF, 0x8F, 0x82);
                t.theme.accent_blue = Color32::from_rgb(0xF0, 0x8A, 0x3C);
            }
            "cloudflare-docs" => {
                t.window_bg = Color32::from_rgb(13, 17, 23);
                t.chrome_bg = Color32::from_rgb(17, 22, 30);
                t.nav_surface = Color32::from_rgb(17, 22, 30);
                t.content_surface = Color32::from_rgb(13, 17, 23);
                t.card_fill = Color32::from_rgb(22, 27, 34);
                t.card_border = Color32::from_rgb(48, 54, 61);
                t.row_divider = Color32::from_rgb(38, 44, 51);
                t.field_fill = Color32::from_rgb(13, 17, 23);
                t.control_track = Color32::from_rgb(13, 17, 23);
                t.field_border = Color32::from_rgb(48, 54, 61);
                t.divider = Color32::from_rgb(48, 54, 61);
                t.divider_strong = Color32::from_rgb(68, 76, 86);
                t.accent = Color32::from_rgb(47, 129, 247);
                t.accent_hover = Color32::from_rgb(88, 166, 255);
                t.text_on_accent = Color32::WHITE;
                t.active_nav_tint = Color32::from_rgb(22, 34, 54);
                t.selected_fill = Color32::from_rgba_unmultiplied(47, 129, 247, 36);
                t.text_primary = Color32::from_rgb(240, 246, 252);
                t.text_secondary = Color32::from_rgb(149, 158, 168);
                t.text_tertiary = Color32::from_rgb(110, 118, 129);
                t.text_muted = t.text_secondary;
                t.theme.accent_blue = Color32::from_rgb(47, 129, 247);
            }
            "oled-black" => {
                t.window_bg = Color32::BLACK;
                t.chrome_bg = Color32::BLACK;
                t.nav_surface = Color32::BLACK;
                t.content_surface = Color32::BLACK;
                t.card_fill = Color32::from_rgb(12, 12, 14);
                t.card_border = Color32::from_rgb(34, 34, 38);
                t.row_divider = Color32::from_rgb(42, 42, 48);
                t.field_fill = Color32::from_rgb(10, 10, 12);
                t.control_track = Color32::from_rgb(6, 6, 8);
                t.field_border = Color32::from_rgb(34, 34, 38);
                t.divider = Color32::from_rgb(38, 38, 44);
                t.divider_strong = Color32::from_rgb(68, 68, 76);
                t.accent = Color32::from_rgb(246, 130, 31);
                t.accent_hover = Color32::from_rgb(255, 152, 67);
                t.text_on_accent = Color32::from_rgb(0x1A, 0x0F, 0x05);
                t.active_nav_tint = Color32::from_rgb(31, 20, 10);
                t.selected_fill = Color32::from_rgba_unmultiplied(246, 130, 31, 36);
                t.text_primary = Color32::from_rgb(245, 245, 245);
                t.text_secondary = Color32::from_rgb(168, 168, 174);
                t.text_muted = t.text_secondary;
                t.theme = crate::theme::Theme::oled_black();
            }
            "github-midnight" => {
                t.window_bg = Color32::from_rgb(13, 17, 23);
                t.chrome_bg = Color32::from_rgb(13, 17, 23);
                t.nav_surface = Color32::from_rgb(13, 17, 23);
                t.content_surface = Color32::from_rgb(13, 17, 23);
                t.card_fill = Color32::from_rgb(22, 27, 34);
                t.card_border = Color32::from_rgb(48, 54, 61);
                t.row_divider = Color32::from_rgb(38, 44, 51);
                t.field_fill = Color32::from_rgb(13, 17, 23);
                t.control_track = Color32::from_rgb(13, 17, 23);
                t.field_border = Color32::from_rgb(48, 54, 61);
                t.divider = Color32::from_rgb(48, 54, 61);
                t.divider_strong = Color32::from_rgb(68, 76, 86);
                t.accent = Color32::from_rgb(31, 111, 235);
                t.accent_hover = Color32::from_rgb(88, 166, 255);
                t.text_on_accent = Color32::WHITE;
                t.active_nav_tint = Color32::from_rgb(20, 32, 52);
                t.selected_fill = Color32::from_rgba_unmultiplied(31, 111, 235, 45);
                t.text_primary = Color32::from_rgb(240, 246, 252);
                t.text_secondary = Color32::from_rgb(149, 158, 168);
                t.text_muted = t.text_secondary;
                t.theme.accent_blue = Color32::from_rgb(88, 166, 255);
            }
            "valor-purple" => {
                t.window_bg = Color32::from_rgb(16, 16, 18);
                t.chrome_bg = Color32::from_rgb(16, 16, 18);
                t.nav_surface = Color32::from_rgb(16, 16, 18);
                t.content_surface = Color32::from_rgb(18, 18, 20);
                t.card_fill = Color32::from_rgb(26, 26, 30);
                t.card_border = Color32::from_rgb(44, 44, 52);
                t.row_divider = Color32::from_rgb(38, 38, 44);
                t.field_fill = Color32::from_rgb(18, 18, 22);
                t.control_track = Color32::from_rgb(16, 16, 20);
                t.accent = Color32::from_rgb(168, 85, 247);
                t.accent_hover = Color32::from_rgb(192, 132, 252);
                t.text_on_accent = Color32::WHITE;
                t.active_nav_tint = Color32::from_rgb(34, 24, 46);
                t.selected_fill = Color32::from_rgb(34, 24, 46);
                t.text_secondary = Color32::from_rgb(176, 176, 184);
                t.text_muted = t.text_secondary;
            }
            "cyber-crimson" => {
                t.window_bg = Color32::from_rgb(12, 10, 15);
                t.chrome_bg = Color32::from_rgb(12, 10, 15);
                t.nav_surface = Color32::from_rgb(14, 11, 18);
                t.content_surface = Color32::from_rgb(22, 18, 28);
                t.card_fill = Color32::from_rgb(26, 21, 34);
                t.card_border = Color32::from_rgb(54, 34, 48);
                t.row_divider = Color32::from_rgb(42, 32, 46);
                t.field_fill = Color32::from_rgb(16, 13, 21);
                t.control_track = Color32::from_rgb(14, 11, 19);
                t.field_border = Color32::from_rgba_unmultiplied(244, 63, 94, 55);
                t.divider = Color32::from_rgba_unmultiplied(255, 255, 255, 28);
                t.accent = Color32::from_rgb(244, 63, 94);
                t.accent_hover = Color32::from_rgb(251, 113, 133);
                t.text_on_accent = Color32::WHITE;
                t.active_nav_tint = Color32::from_rgb(44, 20, 30);
                t.selected_fill = Color32::from_rgba_unmultiplied(244, 63, 94, 42);
                t.theme.accent_blue = Color32::from_rgb(244, 63, 94);
            }
            "emerald-studio" => {
                t.window_bg = Color32::from_rgb(11, 17, 14);
                t.chrome_bg = Color32::from_rgb(11, 17, 14);
                t.nav_surface = Color32::from_rgb(13, 20, 16);
                t.content_surface = Color32::from_rgb(18, 27, 23);
                t.card_fill = Color32::from_rgb(22, 33, 28);
                t.card_border = Color32::from_rgb(32, 56, 46);
                t.row_divider = Color32::from_rgb(30, 46, 38);
                t.field_fill = Color32::from_rgb(14, 21, 18);
                t.control_track = Color32::from_rgb(12, 18, 15);
                t.field_border = Color32::from_rgba_unmultiplied(16, 185, 129, 55);
                t.divider = Color32::from_rgba_unmultiplied(255, 255, 255, 28);
                t.accent = Color32::from_rgb(16, 185, 129);
                t.accent_hover = Color32::from_rgb(52, 211, 153);
                t.text_on_accent = Color32::from_rgb(4, 24, 16);
                t.active_nav_tint = Color32::from_rgb(16, 40, 31);
                t.selected_fill = Color32::from_rgba_unmultiplied(16, 185, 129, 42);
                t.theme.accent_blue = Color32::from_rgb(16, 185, 129);
            }
            _ => {}
        }
        // Default (amber/default) family: the inline titlebar search opens the
        // centered modal search (same as Netflix), so the anchored dropdown
        // must not paint underneath it. Legacy skins keep the anchored drop.
        t.search_dropdown_modal_gated = matches!(
            skin_id,
            "cnx" | "amber-dark" | "default" | "netflix" | "youtube"
        );
        let skin = crate::skin::ValorSkin::resolve(skin_id, custom_skin_path);
        t.apply_skin(&skin);
        if skin_id == "netflix" {
            t.control_track = t.field_fill;
            t.hover_fill = Self::blend_rgb(t.card_fill, t.text_primary, 0.10);
            t.pressed_fill = Self::blend_rgb(t.card_fill, t.text_primary, 0.17);
            t.text_on_accent = t.window_bg;
            t.active_nav_tint = t.accent.gamma_multiply(0.16);
            t.selected_fill = t.accent.gamma_multiply(0.20);
            t.soft_accent = t.accent.gamma_multiply(0.12);
            t.theme.accent_blue = t.accent;
        }
        t.skin = skin;
        t
    }

    fn best_on_accent(accent: Color32) -> Color32 {
        let dark = Color32::from_rgb(0x1A, 0x0F, 0x05);
        let light = Color32::WHITE;
        if Self::contrast_ratio(dark, accent) >= Self::contrast_ratio(light, accent) {
            dark
        } else {
            light
        }
    }

    fn blend_rgb(bg: Color32, fg: Color32, alpha: f32) -> Color32 {
        let a = alpha.clamp(0.0, 1.0);
        let mix = |b: u8, f: u8| -> u8 { ((b as f32) * (1.0 - a) + (f as f32) * a).round() as u8 };
        Color32::from_rgb(mix(bg.r(), fg.r()), mix(bg.g(), fg.g()), mix(bg.b(), fg.b()))
    }

    /// Generate surfaces and high-contrast type from a user-selected base.
    pub fn apply_background(&mut self, bg: Color32) {
        let ink = if Self::contrast_ratio(bg, Color32::BLACK) > Self::contrast_ratio(bg, Color32::WHITE) {
            Color32::BLACK
        } else { Color32::WHITE };
        self.is_light_mode = ink == Color32::BLACK;
        let lift = if self.is_light_mode { Color32::WHITE } else { Color32::BLACK };
        let layer = |amount| Self::blend_rgb(bg, lift, amount);
        self.window_bg = bg;
        self.content_surface = bg;
        self.chrome_bg = layer(0.12);
        self.nav_surface = self.chrome_bg;
        self.card_fill = if self.is_light_mode { layer(0.38) } else { layer(0.23) };
        let tone = |amount| Self::blend_rgb(self.card_fill, ink, amount);
        self.field_fill = tone(0.06);
        self.control_track = self.field_fill;
        self.hover_fill = tone(0.10);
        self.pressed_fill = tone(0.17);
        self.divider = tone(0.16);
        self.row_divider = tone(0.12);
        self.divider_strong = tone(0.30);
        self.field_border = tone(0.25);
        self.card_border = tone(0.18);
        self.text_primary = ink;
        let readable = |amount| {
            let col = tone(amount);
            if Self::contrast_ratio(bg, col) >= 4.5 { col } else { ink }
        };
        self.text_secondary = readable(0.78);
        self.text_tertiary = readable(0.65);
        self.text_muted = self.text_tertiary;
        self.scrubber_track = tone(0.25);
        let accent = self.accent;
        self.apply_accent_hex(&format!("#{:02X}{:02X}{:02X}", accent.r(), accent.g(), accent.b()));
    }

    pub fn apply_accent_hex(&mut self, hex: &str) {
        let trimmed = hex.trim().trim_start_matches('#');
        if trimmed.len() != 6 || !trimmed.is_ascii() {
            return;
        }
        let Ok(r) = u8::from_str_radix(&trimmed[0..2], 16) else { return; };
        let Ok(g) = u8::from_str_radix(&trimmed[2..4], 16) else { return; };
        let Ok(b) = u8::from_str_radix(&trimmed[4..6], 16) else { return; };
        let base = Color32::from_rgb(r, g, b);
        let hover = Color32::from_rgb(
            r.saturating_add(28),
            g.saturating_add(28),
            b.saturating_add(28),
        );
        self.accent = base;
        self.accent_hover = hover;
        self.text_on_accent = Self::best_on_accent(base);
        self.active_nav_tint = Self::blend_rgb(self.content_surface, base, 0.14);
        self.selected_fill = Color32::from_rgba_unmultiplied(r, g, b, 38);
        self.soft_accent = Self::blend_rgb(self.card_fill, base, 0.15);
        self.heatmap = [self.field_fill, Self::blend_rgb(self.card_fill, base, 0.25),
            Self::blend_rgb(self.card_fill, base, 0.50), Self::blend_rgb(self.card_fill, base, 0.75), base];
        self.scrubber_fill = base;
        self.scrubber_knob = hover;
        self.theme.accent_amber = base;
        self.theme.accent_amber_light = hover;
        self.theme.accent_blue = base;
    }

    pub fn apply_skin(&mut self, skin: &crate::skin::ValorSkin) {
        use crate::skin::parse_hex_color;
        let c = &skin.colors;
        if let Some(col) = c.window_bg.as_deref().and_then(parse_hex_color) {
            self.window_bg = col;
        }
        if let Some(col) = c.chrome_bg.as_deref().and_then(parse_hex_color) {
            self.chrome_bg = col;
        }
        if let Some(col) = c.nav_surface.as_deref().and_then(parse_hex_color) {
            self.nav_surface = col;
        }
        if let Some(col) = c.content_surface.as_deref().and_then(parse_hex_color) {
            self.content_surface = col;
        }
        if let Some(col) = c.card_fill.as_deref().and_then(parse_hex_color) {
            self.card_fill = col;
        }
        if let Some(col) = c.field_fill.as_deref().and_then(parse_hex_color) {
            self.field_fill = col;
            self.control_track = Self::blend_rgb(self.content_surface, col, 0.65);
        }
        if let Some(col) = c.accent.as_deref().and_then(parse_hex_color) {
            self.accent = col;
            self.text_on_accent = Self::best_on_accent(col);
            self.active_nav_tint = Self::blend_rgb(self.content_surface, col, 0.14);
            self.selected_fill = Color32::from_rgba_unmultiplied(col.r(), col.g(), col.b(), 40);
            self.theme.accent_blue = col;
        }
        if let Some(col) = c.accent_hover.as_deref().and_then(parse_hex_color) {
            self.accent_hover = col;
        }
        if let Some(col) = c.text_primary.as_deref().and_then(parse_hex_color) {
            self.text_primary = col;
        }
        if let Some(col) = c.text_secondary.as_deref().and_then(parse_hex_color) {
            self.text_secondary = col;
            self.text_muted = col;
        }
        if let Some(col) = c.text_tertiary.as_deref().and_then(parse_hex_color) {
            self.text_tertiary = col;
        }
        if let Some(col) = c.divider.as_deref().and_then(parse_hex_color) {
            self.divider = col;
            self.divider_strong = col;
            self.card_border = col;
            self.field_border = col;
            self.row_divider = Self::blend_rgb(self.card_fill, col, 0.8);
        }
        if let Some(col) = c.player_bar_bg.as_deref().and_then(parse_hex_color) {
            self.player_bar_bg = col;
        }
        if let Some(col) = c.scrubber_fill.as_deref().and_then(parse_hex_color) {
            self.scrubber_fill = col;
        }
        if let Some(col) = c.scrubber_track.as_deref().and_then(parse_hex_color) {
            self.scrubber_track = col;
        }
        if let Some(col) = c.scrubber_knob.as_deref().and_then(parse_hex_color) {
            self.scrubber_knob = col;
        }
    }

    pub fn relative_luminance(c: Color32) -> f32 {
        let channel = |v: u8| -> f32 {
            let s = v as f32 / 255.0;
            if s <= 0.03928 {
                s / 12.92
            } else {
                ((s + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * channel(c.r()) + 0.7152 * channel(c.g()) + 0.0722 * channel(c.b())
    }

    pub fn contrast_ratio(c1: Color32, c2: Color32) -> f32 {
        let l1 = Self::relative_luminance(c1);
        let l2 = Self::relative_luminance(c2);
        let (lighter, darker) = if l1 > l2 { (l1, l2) } else { (l2, l1) };
        (lighter + 0.05) / (darker + 0.05)
    }

    pub fn lightness_hsl(c: Color32) -> f32 {
        let r = c.r() as f32 / 255.0;
        let g = c.g() as f32 / 255.0;
        let b = c.b() as f32 / 255.0;
        let max = r.max(g).max(b);
        let min = r.min(g).min(b);
        ((max + min) / 2.0) * 100.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn custom_surfaces_have_readable_text_and_use_the_selected_accent() {
        for bg in [Color32::WHITE, Color32::BLACK, Color32::from_gray(116), Color32::from_rgb(56, 23, 83)] {
            let mut tokens = ShellTokens::default();
            tokens.apply_background(bg);
            tokens.apply_accent_hex("#2397DD");
            assert_eq!(tokens.window_bg, bg);
            assert_eq!(tokens.scrubber_fill, Color32::from_rgb(35, 151, 221));
            assert_eq!(tokens.heatmap[4], tokens.accent);
            for surface in [tokens.content_surface, tokens.card_fill] {
                assert!(ShellTokens::contrast_ratio(surface, tokens.text_primary) >= 4.5);
                assert!(ShellTokens::contrast_ratio(surface, tokens.text_secondary) >= 4.5);
            }
        }
    }

    #[test]
    fn theme_accents_and_dark_light_neutrals_match_spec() {
        assert_eq!(AccentTheme::Ember.color(false), Color32::from_rgb(0xE8, 0x87, 0x3A));
        assert_eq!(AccentTheme::Ember.color(true), Color32::from_rgb(0xC2, 0x65, 0x1A));
        assert_eq!(AccentTheme::Ocean.color(false), Color32::from_rgb(0x35, 0xC4, 0xD2));
        assert_eq!(AccentTheme::Ocean.color(true), Color32::from_rgb(0x0D, 0x8A, 0x96));
        assert_eq!(AccentTheme::Orchid.color(false), Color32::from_rgb(0xAB, 0x8D, 0xFF));
        assert_eq!(AccentTheme::Orchid.color(true), Color32::from_rgb(0x6D, 0x4F, 0xD6));
        assert_eq!(AccentTheme::Rose.color(false), Color32::from_rgb(0xF5, 0x6B, 0x8A));
        assert_eq!(AccentTheme::Rose.color(true), Color32::from_rgb(0xC9, 0x2F, 0x55));
        assert_eq!(AccentTheme::Moss.color(false), Color32::from_rgb(0x95, 0xD4, 0x5F));
        assert_eq!(AccentTheme::Moss.color(true), Color32::from_rgb(0x4B, 0x8A, 0x1C));

        let dark = ShellTokens::from_accent_and_mode("ocean", "dark", false);
        assert!(!dark.is_light_mode);
        assert_eq!(dark.window_bg, Color32::from_rgb(0x08, 0x08, 0x0A));
        assert_eq!(dark.chrome_bg, Color32::from_rgb(0x0E, 0x0E, 0x11));
        assert_eq!(dark.field_fill, Color32::from_rgb(0x14, 0x14, 0x18));
        assert_eq!(dark.divider, Color32::from_rgb(0x26, 0x26, 0x2C));
        assert_eq!(dark.text_primary, Color32::from_rgb(0xEC, 0xEC, 0xF0));
        assert_eq!(dark.text_on_accent, Color32::from_rgb(0x10, 0x10, 0x10));
        assert_eq!(dark.soft_accent.a(), 41);

        let light = ShellTokens::from_accent_and_mode("rose", "light", false);
        assert!(light.is_light_mode);
        assert_eq!(light.window_bg, Color32::from_rgb(0xF6, 0xF6, 0xF8));
        assert_eq!(light.chrome_bg, Color32::WHITE);
        assert_eq!(light.field_fill, Color32::from_rgb(0xF0, 0xF0, 0xF3));
        assert_eq!(light.divider, Color32::from_rgb(0xDC, 0xDC, 0xE2));
        assert_eq!(light.text_primary, Color32::from_rgb(0x1A, 0x1A, 0x20));
        assert_eq!(light.text_on_accent, Color32::WHITE);

        let sys_light = ShellTokens::from_accent_and_mode("ember", "system", true);
        assert!(sys_light.is_light_mode);
    }

    #[test]
    fn animate_toward_interpolates_smoothly() {
        let mut cur = ShellTokens::from_accent_and_mode("ember", "dark", false);
        let dst = ShellTokens::from_accent_and_mode("ocean", "light", true);
        let changed = cur.animate_toward(&dst, 0.5);
        assert!(changed);
        assert!(cur.window_bg.r() > 0x08 && cur.window_bg.r() < 0xF6);
    }
}
