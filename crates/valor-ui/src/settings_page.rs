mod chrome;
pub(crate) mod downloader;
mod vlc;
use egui::{
    pos2, vec2, Align, Align2, Color32, ColorImage, CornerRadius, CursorIcon, FontFamily, FontId,
    Frame, Id, Key, Layout, Mesh, Rect, Response, RichText, Sense, Shape, Stroke, StrokeKind,
    TextureHandle, TextureOptions, Ui,
};
use std::ops::RangeInclusive;

use crate::{
    cnx_kit::cnx_select,
    icons::IconRegistry,
    settings_components::{
        action_button, paint_focus_ring, toggle, ButtonVariant, ThemeOption, MIN_HIT_TARGET,
    },
    shell::ShellAction,
    shell_state::ShellState,
    shell_tokens::ShellTokens,
    ui_kit::contrast_on_accent,
};

const AUDIO_LANG_OPTIONS: &[(&str, &str)] = &[
    ("auto", "Auto"),
    ("eng", "English"),
    ("hin", "Hindi"),
    ("jpn", "Japanese"),
    ("kor", "Korean"),
    ("spa", "Spanish"),
    ("fre", "French"),
    ("ger", "German"),
];

const SUB_LANG_OPTIONS: &[(&str, &str)] = &[
    ("off", "Off"),
    ("auto", "Auto"),
    ("eng", "English"),
    ("hin", "Hindi"),
    ("jpn", "Japanese"),
    ("kor", "Korean"),
    ("spa", "Spanish"),
    ("fre", "French"),
    ("ger", "German"),
];

const SUB_COLOR_SWATCHES: &[(&str, &str, Color32)] = &[
    ("White", "#FFFFFF", Color32::WHITE),
    ("Yellow", "#FDE68A", Color32::from_rgb(253, 230, 138)),
    ("Sky", "#BAE6FD", Color32::from_rgb(186, 230, 253)),
    ("Pink", "#FECACA", Color32::from_rgb(254, 202, 202)),
    ("Green", "#BBF7D0", Color32::from_rgb(187, 247, 208)),
];

const GENERAL_ACCENT_SWATCHES: &[(&str, Color32)] = &[
    ("Crimson", Color32::from_rgb(232, 20, 32)),
    ("Orange", Color32::from_rgb(249, 115, 22)),
    ("Amber", Color32::from_rgb(234, 179, 8)),
    ("Green", Color32::from_rgb(34, 197, 94)),
    ("Sky", Color32::from_rgb(14, 165, 233)),
    ("Blue", Color32::from_rgb(79, 110, 247)),
    ("Violet", Color32::from_rgb(147, 51, 234)),
    ("Pink", Color32::from_rgb(236, 72, 153)),
];

pub struct SettingsCategory {
    pub id: &'static str,
    pub title: &'static str,
    pub icon: &'static str,
}

pub const SETTINGS_CATEGORIES: &[SettingsCategory] = &[
    SettingsCategory {
        id: "playback",
        title: "Playback",
        icon: "settings.playback",
    },
    SettingsCategory {
        id: "picture",
        title: "Picture",
        icon: "settings.picture",
    },
    SettingsCategory {
        id: "audio",
        title: "Audio",
        icon: "transport.volume",
    },
    SettingsCategory {
        id: "subtitles",
        title: "Subtitles",
        icon: "transport.subtitles",
    },
    SettingsCategory {
        id: "casting",
        title: "Streaming",
        icon: "nav.stream",
    },
    SettingsCategory {
        id: "library",
        title: "Library",
        icon: "folder",
    },
    SettingsCategory {
        id: "integrations",
        title: "Integrations",
        icon: "settings.integrations",
    },
    SettingsCategory {
        id: "general",
        title: "General",
        icon: "settings",
    },
    SettingsCategory {
        id: "permissions",
        title: "Permissions",
        icon: "settings.permissions",
    },
];

pub const SETTINGS_THEMES: &[ThemeOption] = &[
    ThemeOption {
        id: "netflix",
        name: "Netflix",
        bg: Color32::BLACK,
        accent: Color32::from_rgb(232, 20, 32),
    },
    ThemeOption {
        id: "oled-black",
        name: "OLED Black",
        bg: Color32::BLACK,
        accent: Color32::from_rgb(246, 130, 31),
    },
    ThemeOption {
        id: "vlc",
        name: "VLC Classic",
        bg: Color32::from_rgb(37, 37, 38),
        accent: Color32::from_rgb(255, 136, 0),
    },
    ThemeOption {
        id: "tissuepaper",
        name: "Tissuepaper",
        bg: Color32::BLACK,
        accent: Color32::from_rgb(128, 229, 206),
    },
    ThemeOption {
        id: "amber-dark",
        name: "Custom",
        bg: Color32::from_rgb(24, 26, 32),
        accent: Color32::from_rgb(116, 147, 255),
    },
];

fn hex(color: Color32) -> String {
    format!("#{:02X}{:02X}{:02X}", color.r(), color.g(), color.b())
}

fn parse_hex_color(s: &str) -> Option<Color32> {
    let hex_str = s.trim().trim_start_matches('#');
    if hex_str.len() != 6 {
        return None;
    }
    let r = u8::from_str_radix(&hex_str[0..2], 16).ok()?;
    let g = u8::from_str_radix(&hex_str[2..4], 16).ok()?;
    let b = u8::from_str_radix(&hex_str[4..6], 16).ok()?;
    Some(Color32::from_rgb(r, g, b))
}

fn render_lang_select(
    ui: &mut Ui,
    id: Id,
    options: &[(&'static str, &'static str)],
    current_code: &str,
    fallback_label: &str,
    width: f32,
) -> Option<&'static str> {
    let cur_label = options
        .iter()
        .find(|(code, _)| code.eq_ignore_ascii_case(current_code))
        .map(|(_, label)| *label)
        .unwrap_or(fallback_label);
    let labels: Vec<&str> = options.iter().map(|(_, label)| *label).collect();
    cnx_select(ui, id, width, 34.0, cur_label, &labels, false)
        .and_then(|idx| options.get(idx).map(|(code, _)| *code))
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ConfirmDialogKind {
    ClearWatchHistory,
    ClearResumePositions,
    ResetDefaults,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum IntegrationDialogKind {
    Discord,
    Tmdb,
    Omdb,
    Trakt,
    OpenSubtitles,
}

pub(crate) fn appearance(
    ui: &mut Ui,
    state: &mut ShellState,
    tokens: &ShellTokens,
) -> Option<ShellAction> {
    if state.settings.skin_id.eq_ignore_ascii_case("vlc") {
        return vlc::appearance_with_icons(ui, state, tokens, None);
    }
    appearance_with_icons(ui, state, tokens, None)
}

fn appearance_with_icons(
    ui: &mut Ui,
    state: &mut ShellState,
    tokens: &ShellTokens,
    icons: Option<&IconRegistry>,
) -> Option<ShellAction> {
    let mut action = None;
    let settings = &mut state.settings;
    let selected = if SETTINGS_THEMES.iter().any(|t| t.id == settings.skin_id) {
        settings.skin_id.as_str()
    } else {
        "amber-dark"
    };
    if let Some(id) = render_theme_preview_grid(ui, selected, tokens) {
        if id != settings.skin_id || !settings.custom_skin_path.is_empty() {
            settings.skin_id = id;
            settings.custom_skin_path.clear();
            settings.accent_color.clear();
            state.skin_load_error = None;
        }
    }

    ui.add_space(16.0);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(10.0, 8.0);
        for (idx, (name, col)) in GENERAL_ACCENT_SWATCHES.iter().enumerate() {
            let active = tokens.accent == *col;
            let (rect, resp) = ui.allocate_exact_size(vec2(30.0, 30.0), Sense::click());
            let resp = resp
                .on_hover_cursor(CursorIcon::PointingHand)
                .on_hover_text(*name);
            let center = rect.center();
            ui.painter().circle_filled(center, 12.0, *col);
            if resp.has_focus() {
                paint_focus_ring(ui, rect, 14, tokens.accent);
            }
            if active {
                ui.painter()
                    .circle_stroke(center, 14.5, Stroke::new(1.8, tokens.text_primary));
            } else if resp.hovered() {
                ui.painter()
                    .circle_stroke(center, 14.0, Stroke::new(1.2, tokens.text_secondary));
            }
            if resp.clicked() {
                settings.accent_color = hex(*col);
            }
            let _ = idx;
        }

        let (div_r, _) = ui.allocate_exact_size(vec2(10.0, 30.0), Sense::hover());
        ui.painter().vline(
            div_r.center().x,
            (div_r.top() + 4.0)..=(div_r.bottom() - 4.0),
            Stroke::new(1.0, tokens.divider_strong),
        );

        let mut accent = tokens.accent;
        let picker_resp = outline_icon_button(
            ui,
            tokens,
            icons,
            Some("settings.eyedropper"),
            "Color picker",
            124.0,
        );
        egui::Popup::menu(&picker_resp)
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .show(|ui| {
                if egui::color_picker::color_picker_color32(
                    ui,
                    &mut accent,
                    egui::color_picker::Alpha::Opaque,
                ) {
                    settings.accent_color = hex(accent);
                }
            });

        if outline_icon_button(ui, tokens, icons, Some("refresh"), "Reset colors", 122.0).clicked()
        {
            settings.accent_color.clear();
            settings.theme_background.clear();
            state.skin_load_error = None;
        }
        if outline_icon_button(ui, tokens, icons, None, "Reset theme", 110.).clicked() {
            let d = valor_core::settings::Settings::default();
            settings.skin_id = d.skin_id;
            settings.custom_skin_path = d.custom_skin_path;
            settings.theme_mode = d.theme_mode;
            settings.theme_accent = d.theme_accent;
            settings.accent_color = d.accent_color;
            settings.theme_background = d.theme_background;
            state.skin_load_error = None;
        }
        if outline_icon_button(
            ui,
            tokens,
            icons,
            Some("settings.download"),
            "Import theme",
            132.0,
        )
        .clicked()
        {
            action = Some(ShellAction::LoadSkinPicker);
        }
        if outline_icon_button(
            ui,
            tokens,
            icons,
            Some("settings.download"),
            "Export theme",
            132.0,
        )
        .clicked()
        {
            action = Some(ShellAction::ExportSkinPicker);
        }
    });

    if let Some(file) = std::path::Path::new(&settings.custom_skin_path).file_name() {
        if !settings.custom_skin_path.is_empty() {
            ui.add_space(6.0);
            ui.label(
                RichText::new(format!("Custom theme: {}", file.to_string_lossy()))
                    .size(12.5)
                    .color(tokens.text_secondary),
            );
        }
    }
    if let Some(err) = &state.skin_load_error {
        ui.add_space(4.0);
        ui.label(RichText::new(err).size(12.5).color(tokens.danger_text));
    }
    action
}

pub fn render(
    ui: &mut Ui,
    state: &mut ShellState,
    tokens: &ShellTokens,
    icons: &IconRegistry,
) -> ShellAction {
    if state.settings.skin_id.eq_ignore_ascii_case("vlc") {
        return vlc::render(ui, state, tokens, icons);
    }
    let window_rect = ui.max_rect();
    crate::cnx_theme::install_cnx_fonts(ui.ctx());

    let mut action = ShellAction::None;
    let before_settings = state.settings.clone();

    let scope_id = ui.scope_id();
    let shortcuts_open_id = scope_id.with("settings_shortcuts_modal");
    let confirm_dialog_id = scope_id.with("settings_confirm_dialog");
    let integration_dialog_id = scope_id.with("settings_integration_dialog");

    let mut shortcuts_open: bool = ui.data(|d| d.get_temp(shortcuts_open_id)).unwrap_or(false);
    let mut confirm_dialog: Option<ConfirmDialogKind> =
        ui.data(|d| d.get_temp(confirm_dialog_id)).unwrap_or(None);
    let mut integration_dialog: Option<IntegrationDialogKind> = ui
        .data(|d| d.get_temp(integration_dialog_id))
        .unwrap_or(None);
    let mut slider_is_dragging = false;

    let dismiss = ui
        .ctx()
        .data_mut(|d| d.remove_temp::<bool>(egui::Id::unique("settings_dismiss_top")))
        .unwrap_or(false);
    if dismiss || ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape)) {
        if confirm_dialog.is_some() {
            confirm_dialog = None;
        } else if integration_dialog.is_some() {
            integration_dialog = None;
        } else if shortcuts_open {
            shortcuts_open = false;
        } else if ui.data(|d| {
            d.get_temp::<bool>(Id::unique("settings_whats_new_open"))
                .unwrap_or(false)
        }) {
            ui.data_mut(|d| d.insert_temp(Id::unique("settings_whats_new_open"), false));
        } else if !state.settings_search.is_empty() {
            state.settings_search.clear();
        } else {
            state.leave_settings();
        }
    }

    if state.settings_section >= SETTINGS_CATEGORIES.len() {
        state.settings_section = 0;
    }

    let mut page_tokens = tokens.clone();
    if state.settings.skin_id == "netflix" {
        page_tokens.content_surface = Color32::from_rgb(13, 13, 15);
        page_tokens.card_fill = Color32::from_rgb(22, 22, 26);
        page_tokens.field_fill = Color32::from_rgb(20, 20, 24);
        page_tokens.control_track = Color32::from_rgb(48, 48, 54);
        page_tokens.divider = Color32::from_white_alpha(26);
        page_tokens.divider_strong = Color32::from_white_alpha(52);
        page_tokens.row_divider = Color32::from_white_alpha(22);
        page_tokens.card_border = Color32::from_white_alpha(30);
        page_tokens.field_border = Color32::from_white_alpha(38);
    }
    let mt = &page_tokens;

    if !state.settings.skin_id.eq_ignore_ascii_case("netflix") {
        ui.painter().rect_filled(window_rect, 0, mt.content_surface);
    }
    let pad = (window_rect.width() * 0.038).clamp(12., 56.);
    let mut content = window_rect.shrink2(vec2(pad, 16.));
    if content.width() > 1400. {
        content = Rect::from_center_size(content.center(), vec2(1400., content.height()));
    }
    let mut inner_ui = ui.new_child(egui::UiBuilder::new().max_rect(content));
    inner_ui.set_clip_rect(content.intersect(ui.clip_rect()));
    if !mt.is_light_mode {
        inner_ui.visuals_mut().hyperlink_color = if mt.skin.id == "tissuepaper" { mt.accent } else { Color32::from_rgb(255, 120, 128) };
    }
    let target = render_header(&mut inner_ui, state, mt, icons);
    if mt.skin.id == "tissuepaper" && state.settings_section == 0 {
        if let Some(term) = target {
            let section = match term {
                t if t.starts_with("Network cache") => 2usize,
                "Keyboard shortcuts" => 1,
                t if t.contains("Downloader") => 3,
                _ => 0,
            };
            ui.data_mut(|d|d.insert_temp(Id::unique("tissuepaper_playback_section"),section));
        }
    }
    inner_ui.add_space(8.);
    if state.settings.skin_id != "tissuepaper" {
        render_tab_strip(&mut inner_ui, state, mt, icons);
    }
    inner_ui.add_space(16.);
    let active_idx = state.settings_section.min(SETTINGS_CATEGORIES.len() - 1);
    let cat = &SETTINGS_CATEGORIES[active_idx];
    let (cue_opacity, cue_dy) = crate::ui_helpers::arke_cue_transition(
        &inner_ui,
        egui::Id::unique("valor_settings_body_cue"),
        active_idx,
        state.settings_reduce_motion,
    );
    crate::ui_helpers::slim_vscroll(&mut inner_ui, ("settings_body", active_idx), |ui| {
        if cue_opacity < 0.999 {
            ui.set_opacity(cue_opacity);
        }
        if cue_dy > 0.01 {
            ui.add_space(cue_dy);
        }
        egui::Frame::new()
            .inner_margin(egui::Margin {
                left: 0,
                right: 10,
                top: 2,
                bottom: 8,
            })
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                if let Some(term) = target {
                    let section = match (cat.id, term) {
                        ("playback", t) if t.contains("cache") => "Network Media Handler",
                        (
                            "playback",
                            "Media keys" | "Confirm quit" | "Queue end repeat"
                            | "Keyboard shortcuts",
                        ) => "Language & controls",
                        ("general", t) if t.contains("history") || t.contains("progress") => {
                            "Privacy"
                        }
                        ("general", t)
                            if t.contains("version")
                                || t.contains("release")
                                || t.contains("tour")
                                || t.contains("Quit") =>
                        {
                            "About Valor"
                        }
                        ("permissions", t) if t.contains("folders") => "Files & removable drives",
                        ("permissions", t) if t.contains("login") || t.contains("background") => {
                            "Background & startup"
                        }
                        ("audio", t)
                            if t.contains("volume")
                                || t.contains("device")
                                || t.contains("language")
                                || t.contains("muted") =>
                        {
                            "Audio output"
                        }
                        ("picture", "Timeline previews" | "Ambient glow") => "Visual effects",
                        ("picture", "Hardware decode decoder" | "HDR tone mapping") => {
                            "Video processing"
                        }
                        ("subtitles", "Font" | "Text size" | "Text color colour" | "Backdrop") => {
                            "Appearance"
                        }
                        _ => "",
                    };
                    if section.is_empty() {
                        ui.scroll_to_cursor(Some(Align::Min));
                    } else {
                        ui.data_mut(|d| {
                            d.insert_temp(Id::unique("settings_jump"), section.to_owned())
                        });
                    }
                }
                match cat.id {
                    "playback" => render_playback_tab(
                        ui,
                        state,
                        mt,
                        icons,
                        &mut shortcuts_open,
                        &mut slider_is_dragging,
                        &mut action,
                    ),
                    "picture" => render_picture_tab(ui, state, mt, icons, &mut slider_is_dragging),
                    "audio" => render_audio_tab(ui, state, mt, icons, &mut slider_is_dragging),
                    "subtitles" => {
                        render_subtitles_tab(ui, state, mt, &mut slider_is_dragging);
                    }
                    "casting" => render_streaming_tab(ui, state, mt),
                    "library" => {
                        if let Some(act) = render_library_tab(ui, state, mt, icons) {
                            action = act;
                        }
                    }
                    "integrations" => {
                        render_integrations_tab(
                            ui,
                            state,
                            mt,
                            icons,
                            &mut integration_dialog,
                            &mut action,
                        );
                    }
                    "general" => {
                        if let Some(act) =
                            render_general_tab(ui, state, mt, icons, &mut confirm_dialog)
                        {
                            action = act;
                        }
                    }
                    "permissions" => {
                        render_permissions_tab(ui, state, mt, icons, &mut action);
                    }
                    _ => {}
                }
            });
    });
    if shortcuts_open {
        render_shortcuts_dialog(ui, mt, &state.settings.skin_id, &mut shortcuts_open);
    }
    if let Some(kind) = integration_dialog {
        render_integration_dialog(
            ui,
            state,
            mt,
            icons,
            kind,
            &mut integration_dialog,
            &mut action,
        );
    }
    if let Some(kind) = confirm_dialog {
        if let Some(act) = render_confirmation_dialog(ui, state, mt, kind, &mut confirm_dialog) {
            action = act;
        }
    }

    for (service, changed) in [
        ("introdb", state.settings.introdb_enabled != before_settings.introdb_enabled),
        ("theintrodb", state.settings.theintrodb_enabled != before_settings.theintrodb_enabled),
        ("discord", state.settings.discord_client_id != before_settings.discord_client_id
            || state.settings.discord_rpc_enabled != before_settings.discord_rpc_enabled),
        (
            "tmdb",
            state.settings.tmdb_api_key != before_settings.tmdb_api_key
            || state.settings.tmdb_enabled != before_settings.tmdb_enabled,
        ),
        (
            "omdb",
            state.settings.omdb_api_key != before_settings.omdb_api_key
            || state.settings.omdb_enabled != before_settings.omdb_enabled,
        ),
        (
            "opensubtitles",
            state.settings.opensubtitles_api_key != before_settings.opensubtitles_api_key
            || state.settings.opensubtitles_auto_download != before_settings.opensubtitles_auto_download,
        ),
        (
            "trakt",
            state.settings.trakt_access_token != before_settings.trakt_access_token
            || state.settings.trakt_scrobble != before_settings.trakt_scrobble,
        ),
    ] {
        if changed {
            state.api_connection_status.remove(service);
            state.api_connection_checking.remove(service);
        }
    }
    if state.settings != before_settings {
        state.settings_save_pending = true;
        if state.settings.valor_share != before_settings.valor_share && action == ShellAction::None {
            action = ShellAction::SaveValorShareSettings;
        }
    }

    ui.data_mut(|d| {
        d.insert_temp(shortcuts_open_id, shortcuts_open);
        d.insert_temp(confirm_dialog_id, confirm_dialog);
        d.insert_temp(integration_dialog_id, integration_dialog);
    });

    action
}

const SEARCH_TERMS: [&str; 9] = [
    "Keep window above other windows|Always on top|Subtitle timeline|Waveform seekbar|Statistics overlay|Default audio track language|Default subtitle language|Skip step|Play next episode|Skip intros|Skip outros|Resume playback|Media keys|Confirm quit|Queue end repeat|Keyboard shortcuts|Downloader tester adaptive conservative speed test|Network cache RAM disk retention torrent",
    "Video defaults|HDR tone mapping|Hardware decode decoder|Timeline previews|Ambient glow|Display output",
    "Equalizer EQ preset|Boost|Output device|Default volume|Start muted|Preferred audio language",
    "Show subtitles|Preferred subtitle language|Font|Text size|Text color colour|Backdrop",
    "Cast to device and media server|Resolution height|Bitrate|Encoder transcoding|HDR conversion|Force stereo|Normalize volume|Stream or burn subtitles",
    "Watched folders add remove open|Folder Scans rescan|Exclude folders restore exclusions",
    "Add plugin|Subtitle plugins|Language packs|TMDB|OMDb|Trakt scrobble ratings|Discord|OpenSubtitles hash auto download|IntroDB|TheIntroDB|Player lyrics|Check connections",
    "Interface language|Start in compact mode|Show the file name in the title bar|Show controls in fullscreen|Reduce motion|Appearance theme skin import reset|Accent color colour picker|Text size|Clear watch history|Keep watch history privacy|Playback progress|About Valor version updates|What’s new release notes|Replay tour|Quit Valor|Default apps",
    "Local network discovery firewall|Scan devices casting|Launch at login startup sign in|Run in background|Files watched folders removable drives",
];

pub(crate) fn search_matches(query: &str) -> Vec<(usize, &'static str)> {
    let query = query.trim().to_lowercase().replace('\'', "’");
    if query.is_empty() {
        return Vec::new();
    }
    SETTINGS_CATEGORIES
        .iter()
        .enumerate()
        .filter_map(|(idx, cat)| {
            SEARCH_TERMS[idx]
                .split('|')
                .chain([cat.title])
                .find(|term| {
                    let text = format!("{} {} {term} {}", cat.title, crate::tr(cat.title), crate::tr(term)).to_lowercase();
                    query.split_whitespace().all(|word| text.contains(word))
                })
                .map(|term| (idx, term))
        })
        .collect()
}

fn focus_settings_search(ui: &Ui) {
    if ui.input_mut(|i| {
        i.consume_key(egui::Modifiers::CTRL, Key::K)
            || i.consume_key(egui::Modifiers::COMMAND, Key::K)
            || i.consume_key(egui::Modifiers::COMMAND, Key::F)
    }) {
        ui.memory_mut(|m| m.request_focus(Id::unique("settings_search")));
    }
}

fn render_header(
    ui: &mut Ui,
    state: &mut ShellState,
    tokens: &ShellTokens,
    icons: &IconRegistry,
) -> Option<&'static str> {
    let mut target = None;
    let id = Id::unique("settings_search");
    focus_settings_search(ui);
    let mut enter = false;
    let cat = &SETTINGS_CATEGORIES[state.settings_section.min(SETTINGS_CATEGORIES.len() - 1)];
    let reset = |ui: &mut Ui, state: &mut ShellState| {
        if matches!(cat.id, "audio" | "playback") {
            let label = format!("Reset {}", cat.title.to_lowercase());
            if ghost_icon_link(ui, tokens, icons, "refresh", &label).clicked() {
                reset_section(&mut state.settings, cat.id);
            }
        }
    };
    let compact = ui.available_width() < 510.;
    ui.allocate_ui_with_layout(vec2(ui.available_width(), 40.), Layout::left_to_right(Align::Center), |ui| {
        ui.label(RichText::new(if tokens.skin.id == "tissuepaper" {crate::tr(cat.title)} else {crate::tr("Settings")})
            .font(crate::cnx_theme::font_outfit_semibold(if compact { 23. } else { 28. }))
            .color(tokens.text_primary));
        if !compact {
            ui.add_space(10.);
            reset(ui, state);
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if !state.settings_search.is_empty()
                && ui.button("×").on_hover_text("Clear search").clicked()
            {
                state.settings_search.clear();
            }
            let width = (ui.available_width() - 48.).clamp(80., 290.);
            let focus = ui.memory(|m| m.has_focus(id));
            Frame::new()
                .fill(tokens.card_fill)
                .corner_radius(7)
                .stroke(Stroke::new(
                    1.,
                    if focus {
                        tokens.accent
                    } else {
                        tokens.field_border
                    },
                ))
                .inner_margin(egui::Margin::symmetric(10, 6))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        let (ir, _) = ui.allocate_exact_size(vec2(16., 16.), Sense::hover());
                        crate::icons::paint_asset(
                            ui.painter(),
                            ir,
                            "search",
                            tokens.text_secondary,
                        );

                        let resp = ui.add(
                            egui::TextEdit::singleline(&mut state.settings_search)
                                .id(id)
                                .desired_width(width)
                                .frame(Frame::NONE)
                                .hint_text(
                                    RichText::new(if tokens.skin.id == "tissuepaper" { "Find a setting" } else { "Search settings" }).color(tokens.text_secondary),
                                )
                                .text_color(tokens.text_primary),
                        );
                        enter = resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                    })
                });
        });
    });
    if compact {
        reset(ui, state);
    }
    if !state.settings_search.trim().is_empty() {
        let results = search_matches(&state.settings_search);
        if results.is_empty() {
            ui.colored_label(
                tokens.text_secondary,
                "No matching settings. Try a different term.",
            );
        }
        ui.horizontal_wrapped(|ui| {
            for (idx, term) in results {
                let title = SETTINGS_CATEGORIES[idx].title;
                if ui.button(format!("{}  ·  {}", crate::tr(title), crate::tr(term))).clicked() || enter {
                    state.settings_section = idx;
                    target = Some(term);
                    state.settings_search.clear();
                    break;
                }
            }
        });
    }
    target
}

pub(crate) fn paint_tab_indicator(
    ui: &Ui, id: Id, strip: Rect, divider: Color32, active_idx: usize,
    active_tab_rect: Option<Rect>, reduce_motion: bool,
) {
    ui.painter().hline(
        strip.x_range(),
        strip.bottom(),
        Stroke::new(1.0, divider),
    );
    if let Some(glide_r) = crate::ui_helpers::arke_glide_rect(
        ui,
        id,
        Some(active_idx),
        active_tab_rect,
        reduce_motion,
    ) {
        ui.painter().rect_filled(
            glide_r,
            CornerRadius::same(1),
            Color32::from_rgb(232, 32, 45),
        );
    }
}

fn render_tab_strip(
    ui: &mut Ui,
    state: &mut ShellState,
    tokens: &ShellTokens,
    icons: &IconRegistry,
) {
    let active_idx = state.settings_section.min(SETTINGS_CATEGORIES.len() - 1);

    let width = ui.available_width();
    let font = crate::cnx_theme::font_outfit_medium(if width >= 1000.0 { 14.5 } else { 13.0 });
    let compact = width < 970.0;
    let icon_sz = if compact { 0.0 } else { 17.0 };
    let gap = if compact { 0.0 } else { 7.0 };
    let total: f32 = SETTINGS_CATEGORIES
        .iter()
        .map(|cat| {
            ui.fonts_mut(|f| {
                f.layout_no_wrap(crate::tr(cat.title).into(), font.clone(), tokens.text_primary)
                    .size()
                    .x
            }) + icon_sz
                + gap
        })
        .sum();
    let padding = ((width - total - 12.0) / (2.0 * SETTINGS_CATEGORIES.len() as f32)).max(6.0);
    ui.scope(|ui| {
        let mut slots: Vec<(
            usize,
            &SettingsCategory,
            FontId,
            Rect,
            Rect,
            egui::Response,
            bool,
        )> = Vec::with_capacity(SETTINGS_CATEGORIES.len());
        let mut active_tab_rect = None;

        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(0.0, 2.0);
            for (idx, cat) in SETTINGS_CATEGORIES.iter().enumerate() {
                let selected = idx == active_idx;
                let font = font.clone();
                let galley = ui.ctx().fonts_mut(|f| {
                    f.layout_no_wrap(crate::tr(cat.title).to_string(), font.clone(), tokens.text_primary)
                });
                let pad_x = padding;
                let tab_w = (pad_x * 2.0 + icon_sz + gap + galley.size().x).ceil();
                let tab_h = if compact { 34.0 } else { 42.0 };

                let (tab_rect, resp) = ui.allocate_exact_size(vec2(tab_w, tab_h), Sense::click());
                resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, crate::tr(cat.title)));
                if resp.hovered() {
                    ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                }

                if selected {
                    active_tab_rect = Some(Rect::from_min_max(
                        tab_rect.left_bottom() - vec2(0.0, 3.0),
                        tab_rect.right_bottom(),
                    ));
                } else if resp.hovered() {
                    ui.painter()
                        .rect_filled(tab_rect, CornerRadius::same(8), tokens.hover_fill);
                }

                let icon_rect = Rect::from_min_size(
                    pos2(tab_rect.left() + pad_x, tab_rect.center().y - icon_sz * 0.5),
                    vec2(icon_sz, icon_sz),
                );
                slots.push((idx, cat, font, tab_rect, icon_rect, resp, selected));
            }
        });

        let strip = ui.min_rect();
        paint_tab_indicator(ui, egui::Id::unique("valor_settings_tab_glide"),
            Rect::from_min_size(strip.min, vec2(width, strip.height())), tokens.divider,
            active_idx, active_tab_rect, state.settings_reduce_motion);

        let ids: Vec<_> = slots.iter().map(|slot| slot.5.id).collect();
        for (idx, cat, font, tab_rect, icon_rect, resp, selected) in slots {
            let fg = if selected || resp.hovered() {
                tokens.text_primary
            } else {
                tokens.text_secondary
            };

            if !compact {
                icons.paint_icon(ui, cat.icon, icon_rect, fg);
            }
            ui.painter().text(
                pos2(icon_rect.right() + gap, tab_rect.center().y),
                Align2::LEFT_CENTER,
                crate::tr(cat.title),
                font,
                fg,
            );

            if resp.has_focus() {
                paint_focus_ring(ui, tab_rect, 8, tokens.accent);
                if ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::ArrowRight)) {
                    state.settings_section = (idx + 1) % SETTINGS_CATEGORIES.len();
                    ui.memory_mut(|m| m.request_focus(ids[state.settings_section]));
                } else if ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::ArrowLeft)) {
                    state.settings_section =
                        (idx + SETTINGS_CATEGORIES.len() - 1) % SETTINGS_CATEGORIES.len();
                    ui.memory_mut(|m| m.request_focus(ids[state.settings_section]));
                }
            }
            if resp.clicked() {
                state.settings_section = idx;
                state.settings_search.clear();
            }
        }
    });
}

fn group_heading(ui: &mut Ui, title: &str, tokens: &ShellTokens) {
    let jump = Id::unique("settings_jump");
    if ui.data(|d| d.get_temp::<String>(jump).as_deref() == Some(title)) {
        ui.data_mut(|d| d.remove::<String>(jump));
        ui.scroll_to_cursor(Some(Align::Min));
    }
    ui.label(
        RichText::new(crate::tr(title))
            .font(crate::cnx_theme::font_outfit_semibold(19.0))
            .color(tokens.text_primary),
    );
    ui.add_space(6.0);
}

fn hairline(ui: &mut Ui, tokens: &ShellTokens) {
    let w = ui.available_width().max(20.0);
    let (r, _) = ui.allocate_exact_size(vec2(w, 1.0), Sense::hover());
    ui.painter()
        .hline(r.x_range(), r.center().y, Stroke::new(1.0, tokens.divider));
}

fn two_columns(
    ui: &mut Ui,
    tokens: &ShellTokens,
    left_frac: f32,
    mut col: impl FnMut(usize, &mut Ui),
) {
    let avail = ui.available_width();
    if avail < 744.0 || tokens.skin.id == "tissuepaper" {
        ui.vertical(|ui| {
            ui.set_width(avail);
            col(0, ui);
            ui.add_space(16.0);
            hairline(ui, tokens);
            ui.add_space(16.0);
            col(1, ui);
        });
        return;
    }

    let gap = if avail < 960. { 32. } else { 44. };
    let left_w = ((avail - gap) * left_frac).floor();
    let right_w = (avail - gap - left_w).floor().max(180.0);
    let top_y = ui.cursor().min.y;
    let left_x = ui.cursor().min.x;
    let right_x = left_x + left_w + gap;

    let mut left_bottom = top_y;
    let mut right_bottom = top_y;

    ui.allocate_ui_with_layout(vec2(avail, 0.0), Layout::left_to_right(Align::Min), |ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        let l_resp =
            ui.allocate_ui_with_layout(vec2(left_w, 0.0), Layout::top_down(Align::Min), |ui| {
                ui.set_width(left_w);
                ui.set_max_width(left_w);
                ui.spacing_mut().item_spacing.x = 8.;
                col(0, ui);
            });
        left_bottom = l_resp.response.rect.bottom();

        ui.add_space(gap);

        let r_resp =
            ui.allocate_ui_with_layout(vec2(right_w, 0.0), Layout::top_down(Align::Min), |ui| {
                ui.set_width(right_w);
                ui.set_max_width(right_w);
                ui.spacing_mut().item_spacing.x = 8.;
                col(1, ui);
            });
        right_bottom = r_resp.response.rect.bottom();
    });

    let div_x = (left_x + left_w + gap * 0.5).min(right_x - gap * 0.5);
    ui.painter().vline(
        div_x,
        top_y..=left_bottom.max(right_bottom),
        Stroke::new(1.0, tokens.divider),
    );
}

fn flat_select_row(
    ui: &mut Ui,
    tokens: &ShellTokens,
    id: Id,
    label: &str,
    current: &str,
    options: &[&str],
) -> Option<usize> {
    let w = ui.available_width();
    let select_w = (w * 0.54).clamp(150.0, 260.0);
    let mut picked = None;
    ui.allocate_ui_with_layout(vec2(w, 40.0), Layout::left_to_right(Align::Center), |ui| {
        ui.label(RichText::new(crate::tr(label)).size(14.5).color(tokens.text_primary));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            picked = cnx_select(ui, id, select_w, 34.0, current, options, false);
        });
    });
    picked
}

fn flat_toggle_row(ui: &mut Ui, tokens: &ShellTokens, id: Id, label: &str, on: &mut bool) -> bool {
    let w = ui.available_width();
    let mut changed = false;
    ui.allocate_ui_with_layout(vec2(w, 40.0), Layout::left_to_right(Align::Center), |ui| {
        ui.label(RichText::new(crate::tr(label)).size(14.5).color(tokens.text_primary));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            changed = toggle(ui, id, on, label, tokens).changed();
        });
    });
    changed
}

fn flat_icon_toggle_row(
    ui: &mut Ui,
    tokens: &ShellTokens,
    icons: &IconRegistry,
    icon: &str,
    id: Id,
    label: &str,
    on: &mut bool,
) -> bool {
    let w = ui.available_width();
    let mut changed = false;
    ui.allocate_ui_with_layout(vec2(w, 42.0), Layout::left_to_right(Align::Center), |ui| {
        let (ir, _) = ui.allocate_exact_size(vec2(18.0, 18.0), Sense::hover());
        icons.paint_icon(ui, icon, ir, tokens.text_secondary);
        ui.add_space(6.0);
        ui.label(RichText::new(crate::tr(label)).size(14.5).color(tokens.text_primary));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            changed = toggle(ui, id, on, label, tokens).changed();
        });
    });
    changed
}

#[derive(Clone, Copy, PartialEq)]
enum SliderStyle {
    Slim,
    Cache,
}

fn slider_track(
    ui: &mut Ui,
    value: &mut i32,
    range: RangeInclusive<i32>,
    track_w: f32,
    style: SliderStyle,
    tokens: &ShellTokens,
) -> Response {
    let min_v = *range.start();
    let max_v = *range.end();
    *value = (*value).clamp(min_v, max_v);
    let height = if style == SliderStyle::Cache {
        26.0
    } else {
        36.0
    };
    let (hit_rect, mut resp) =
        ui.allocate_exact_size(vec2(track_w, height), Sense::click_and_drag());
    if resp.hovered() || resp.dragged() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    let thumb_r = if style == SliderStyle::Slim {
        8.0
    } else if resp.hovered() || resp.dragged() {
        8.5_f32
    } else {
        7.5_f32
    };
    let usable_left = hit_rect.left() + thumb_r;
    let usable_right = hit_rect.right() - thumb_r;
    let usable_w = (usable_right - usable_left).max(1.0);
    if resp.clicked() || resp.dragged() {
        if let Some(pos) = resp.interact_pointer_pos() {
            let t = ((pos.x - usable_left) / usable_w).clamp(0.0, 1.0);
            let new_val = (min_v as f32 + t * (max_v - min_v) as f32).round() as i32;
            if new_val != *value {
                *value = new_val;
                resp.mark_changed();
            }
        }
        if style == SliderStyle::Cache {
            resp.request_focus();
        }
    }
    if resp.has_focus() {
        let step = ui.input(|i| if i.modifiers.shift { 5 } else { 1 });
        let mut next = *value;
        ui.input(|i| {
            if i.key_pressed(Key::ArrowRight) || i.key_pressed(Key::ArrowUp) {
                next = (*value + step).min(max_v);
            } else if i.key_pressed(Key::ArrowLeft) || i.key_pressed(Key::ArrowDown) {
                next = (*value - step).max(min_v);
            }
        });
        if next != *value {
            *value = next;
            resp.mark_changed();
        }
    }
    if ui.is_rect_visible(hit_rect) {
        let frac = if max_v > min_v {
            (*value - min_v) as f32 / (max_v - min_v) as f32
        } else {
            0.0
        }
        .clamp(0.0, 1.0);
        let thumb_x = usable_left + frac * usable_w;
        let cy = hit_rect.center().y;
        let track_rect = Rect::from_min_max(
            pos2(hit_rect.left(), cy - 2.2),
            pos2(hit_rect.right(), cy + 2.2),
        );
        ui.painter()
            .rect_filled(track_rect, CornerRadius::same(2), tokens.control_track);
        if frac > 0.0 {
            let fill_rect = Rect::from_min_max(
                pos2(hit_rect.left(), cy - 2.2),
                pos2(thumb_x.max(hit_rect.left() + 4.0), cy + 2.2),
            );
            ui.painter()
                .rect_filled(fill_rect, CornerRadius::same(2), tokens.accent);
        }
        let thumb_center = pos2(thumb_x, cy);
        if resp.has_focus() || (style == SliderStyle::Cache && resp.dragged()) {
            let accent = if style == SliderStyle::Cache {
                tokens.accent.gamma_multiply(0.85)
            } else {
                tokens.accent
            };
            ui.painter()
                .circle_stroke(thumb_center, thumb_r + 3.0, Stroke::new(2.0, accent));
        }
        ui.painter()
            .circle_filled(thumb_center, thumb_r, Color32::WHITE);
        ui.painter().circle_stroke(
            thumb_center,
            thumb_r,
            Stroke::new(1.0, Color32::from_black_alpha(60)),
        );
    }
    resp
}

fn slim_slider(
    ui: &mut Ui,
    value: &mut i32,
    range: RangeInclusive<i32>,
    value_text: &str,
    tokens: &ShellTokens,
) -> (Response, bool) {
    let avail = ui.available_width().max(130.0);
    let label_w = 50.0;
    let track_w = (avail - label_w - 10.0).max(80.0);

    let resp = ui
        .allocate_ui_with_layout(
            vec2(avail, 36.0),
            Layout::left_to_right(Align::Center),
            |ui| {
                let resp = slider_track(ui, value, range, track_w, SliderStyle::Slim, tokens);
                ui.add_space(10.0);
                let (lbl_rect, _) = ui.allocate_exact_size(vec2(label_w, 36.0), Sense::hover());
                ui.painter().text(
                    pos2(lbl_rect.right(), lbl_rect.center().y),
                    Align2::RIGHT_CENTER,
                    value_text,
                    FontId::new(13.5, FontFamily::Proportional),
                    tokens.text_primary,
                );
                resp
            },
        )
        .inner;
    let dragging = resp.dragged();
    (resp, dragging)
}

fn solid_accent_button(ui: &mut Ui, tokens: &ShellTokens, label: &str, min_w: f32) -> Response {
    let font = crate::cnx_theme::font_outfit_medium(13.5);
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_string(), font.clone(), tokens.text_primary);
    let w = (galley.size().x + 28.0).max(min_w);
    let (rect, resp) = ui.allocate_exact_size(vec2(w, 36.0), Sense::click());
    if resp.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    let fill = if resp.hovered() {
        tokens.accent_hover
    } else {
        tokens.accent
    };
    let fg = contrast_on_accent(fill);
    ui.painter().rect_filled(rect, CornerRadius::same(8), fill);
    if resp.has_focus() {
        paint_focus_ring(ui, rect, 8, tokens.accent);
    }
    ui.painter()
        .text(rect.center(), Align2::CENTER_CENTER, label, font, fg);
    resp
}

fn outline_icon_button(
    ui: &mut Ui,
    tokens: &ShellTokens,
    icons: Option<&IconRegistry>,
    icon: Option<&str>,
    label: &str,
    min_w: f32,
) -> Response {
    let font = FontId::new(13.0, FontFamily::Proportional);
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_string(), font.clone(), tokens.text_primary);
    let icon_space = if icon.is_some() { 22.0 } else { 0.0 };
    let w = (galley.size().x + 26.0 + icon_space).max(min_w);
    let (rect, resp) = ui.allocate_exact_size(vec2(w, 34.0), Sense::click());
    if resp.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    let fill = if resp.hovered() {
        tokens.hover_fill
    } else {
        tokens.field_fill
    };
    let stroke = Stroke::new(
        1.0,
        if resp.hovered() {
            tokens.divider_strong
        } else {
            tokens.card_border
        },
    );
    ui.painter().rect(
        rect,
        CornerRadius::same(8),
        fill,
        stroke,
        StrokeKind::Inside,
    );
    if resp.has_focus() {
        paint_focus_ring(ui, rect, 8, tokens.accent);
    }

    let content_w = galley.size().x + icon_space;
    let start_x = rect.center().x - content_w * 0.5;
    if let Some(icon_name) = icon {
        let ir = Rect::from_center_size(pos2(start_x + 8.0, rect.center().y), vec2(15.0, 15.0));
        if let Some(reg) = icons {
            reg.paint_icon(ui, icon_name, ir, tokens.text_primary);
        } else {
            let cache_id = Id::unique("valor_settings_fallback_icons");
            let reg = ui
                .ctx()
                .data(|d| d.get_temp::<std::sync::Arc<IconRegistry>>(cache_id))
                .unwrap_or_else(|| {
                    let arc = std::sync::Arc::new(IconRegistry::new());
                    ui.ctx().data_mut(|d| d.insert_temp(cache_id, arc.clone()));
                    arc
                });
            reg.paint_icon(ui, icon_name, ir, tokens.text_primary);
        }
    }
    ui.painter().text(
        pos2(start_x + icon_space, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        font,
        tokens.text_primary,
    );
    resp
}

fn ghost_icon_link(
    ui: &mut Ui,
    tokens: &ShellTokens,
    icons: &IconRegistry,
    icon: &str,
    label: &str,
) -> Response {
    let font = FontId::new(13.5, FontFamily::Proportional);
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_string(), font.clone(), tokens.text_primary);
    let w = galley.size().x + 28.0;
    let (rect, resp) = ui.allocate_exact_size(vec2(w, 32.0), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
    if resp.has_focus() {
        paint_focus_ring(ui, rect, 6, tokens.accent);
    }
    if resp.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        ui.painter()
            .rect_filled(rect, CornerRadius::same(8), tokens.hover_fill);
    }
    let ir = Rect::from_center_size(pos2(rect.left() + 12.0, rect.center().y), vec2(15.0, 15.0));
    icons.paint_icon(ui, icon, ir, tokens.text_secondary);
    ui.painter().text(
        pos2(rect.left() + 24.0, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        font,
        if resp.hovered() {
            tokens.text_primary
        } else {
            tokens.text_secondary
        },
    );
    resp
}


fn playback_select(
    ui: &mut Ui,
    tokens: &ShellTokens,
    label: &str,
    current: &str,
    options: &[&str],
) -> Option<usize> {
    flat_select_row(
        ui,
        tokens,
        Id::unique(("playback", label)),
        label,
        current,
        options,
    )
}

fn cache_split_slider(
    ui: &mut Ui,
    tokens: &ShellTokens,
    forward: &mut i32,
    total: i32,
    unit: &str,
) -> bool {
    let mut dragging = false;
    let width = ui.available_width();
    let (area, response) = ui.allocate_exact_size(vec2(width, 94.), Sense::hover());
    let track = Rect::from_min_max(area.min + vec2(8., 32.), area.right_top() + vec2(-8., 66.));
    let mut handle = ui
        .interact(
            track.expand2(vec2(8., 0.)),
            response.id.with("split"),
            Sense::click_and_drag(),
        )
        .on_hover_cursor(CursorIcon::ResizeHorizontal);
    let initial = *forward;
    if handle.clicked() || handle.dragged() {
        if let Some(pos) = handle.interact_pointer_pos() {
            let left = ((pos.x - track.left()) / track.width().max(1.) * 100.).round() as i32;
            *forward = left.clamp(10, 90);
            handle.request_focus();
        }
    }
    if handle.has_focus() {
        let step = ui.input(|i| if i.modifiers.shift { 5 } else { 1 });
        let direction = ui.input(|i| {
            i.key_pressed(Key::ArrowRight) as i32 - i.key_pressed(Key::ArrowLeft) as i32
        });
        *forward = (*forward + step * direction).clamp(10, 90);
    }
    dragging |= handle.dragged();

    let mut labels = ui.new_child(
        egui::UiBuilder::new().max_rect(Rect::from_min_size(area.min, vec2(width, 30.))),
    );
    labels.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.;
        ui.label(
            RichText::new("Forward")
                .size(13.)
                .color(tokens.text_primary),
        );
        let left = ui.add(egui::DragValue::new(forward).range(10..=90).suffix("%"));

        dragging |= left.dragged();
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.label(
                RichText::new("Backward")
                    .size(13.)
                    .color(tokens.text_primary),
            );
            let mut backward = 100 - *forward;
            let right = ui.add(
                egui::DragValue::new(&mut backward)
                    .range(10..=90)
                    .suffix("%"),
            );
            if right.changed() {
                *forward = 100 - backward;
            }
            dragging |= right.dragged();
        });
    });
    if *forward != initial {
        handle.mark_changed();
    }
    handle.widget_info(|| {
        egui::WidgetInfo::slider(ui.is_enabled(), *forward as f64, "Forward cache percentage")
    });
    let p = ui.painter();
    let y = track.center().y;
    let x = track.left() + track.width() * *forward as f32 / 100.;
    let track_h = 4.4_f32;
    let left_rect = Rect::from_min_max(
        pos2(track.left(), y - track_h * 0.5),
        pos2(x.max(track.left()), y + track_h * 0.5),
    );
    let right_rect = Rect::from_min_max(
        pos2(x.min(track.right()), y - track_h * 0.5),
        pos2(track.right(), y + track_h * 0.5),
    );
    p.rect_filled(left_rect, CornerRadius::same(2), tokens.accent);
    p.rect_filled(right_rect, CornerRadius::same(2), tokens.control_track);
    let thumb_r = if handle.hovered() || handle.dragged() {
        8.5
    } else {
        7.5
    };
    let thumb_center = pos2(x, y);
    if handle.has_focus() || handle.dragged() {
        p.circle_stroke(
            thumb_center,
            thumb_r + 3.0,
            Stroke::new(2.0, tokens.accent.gamma_multiply(0.85)),
        );
    }
    p.circle_filled(thumb_center, thumb_r, Color32::WHITE);
    p.circle_stroke(
        thumb_center,
        thumb_r,
        Stroke::new(1.0, Color32::from_black_alpha(60)),
    );
    let ahead = (total * *forward + 50) / 100;
    for (edge, align, amount) in [
        (area.left(), Align2::LEFT_TOP, ahead),
        (area.right(), Align2::RIGHT_TOP, total - ahead),
    ] {
        p.text(
            pos2(edge, track.bottom()),
            align,
            format!("{amount} {unit}"),
            FontId::proportional(13.),
            tokens.text_secondary,
        );
    }
    dragging
}

fn cache_panel(ui: &mut Ui, tokens: &ShellTokens, content: impl FnOnce(&mut Ui)) {
    let radius = if crate::icons::Icon::is_vlc(ui.ctx()) { 4 } else { 14 };
    egui::Frame::new()
        .fill(tokens.card_fill)
        .stroke(Stroke::new(1., tokens.card_border))
        .corner_radius(radius)
        .inner_margin(16)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing = vec2(8., 6.);
            ui.spacing_mut().interact_size.y = 24.;
            ui.visuals_mut().selection.bg_fill = tokens.accent;
            ui.visuals_mut().widgets.inactive.bg_fill = tokens.field_fill;
            ui.visuals_mut().widgets.inactive.bg_stroke = Stroke::new(1., tokens.field_border);
            content(ui);
        });
}

fn cache_capacity(
    ui: &mut Ui,
    tokens: &ShellTokens,
    label: &str,
    value: &mut i32,
    range: RangeInclusive<i32>,
    suffix: &str,
) -> bool {
    let mut dragging = false;
    ui.horizontal(|ui| {
        ui.label(RichText::new(crate::tr(label)).size(13.).color(tokens.text_secondary));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            dragging = ui
                .add(
                    egui::DragValue::new(value)
                        .range(range.clone())
                        .suffix(suffix),
                )
                .dragged();
        });
    });
    let width = ui.available_width().max(80.0);
    let resp = slider_track(ui, value, range, width, SliderStyle::Cache, tokens);
    dragging || resp.dragged()
}

fn format_cache_bytes(bytes: u64) -> String {
    if bytes >= 1_000_000_000 {
        format!("{:.2} GB", bytes as f64 / 1_000_000_000.0)
    } else if bytes >= 1_000_000 {
        format!("{:.1} MB", bytes as f64 / 1_000_000.0)
    } else if bytes >= 1_000 {
        format!("{:.0} KB", bytes as f64 / 1_000.0)
    } else {
        "0 B".into()
    }
}

fn network_cache_controls(
    ui: &mut Ui,
    tokens: &ShellTokens,
    cache: &mut valor_core::settings::NetworkCache,
    torrent_cache_bytes: u64,
    dragging: &mut bool,
    action: &mut ShellAction,
) {
    *cache = cache.normalized();
    group_heading(ui, "Network Media Handler", tokens);
    let mut buffer = |ui: &mut Ui, disk: bool| {
        cache_panel(ui, tokens, |ui| {
            ui.horizontal(|ui| {
                let (badge, _) = ui.allocate_exact_size(vec2(32., 32.), Sense::hover());
                let p = ui.painter();
                p.rect_filled(badge, 9, tokens.accent.gamma_multiply(0.14));
                let stroke = Stroke::new(1.6, tokens.accent);
                let c = badge.center();
                if disk {
                    p.rect_stroke(
                        Rect::from_center_size(c, vec2(19., 14.)),
                        3,
                        stroke,
                        egui::StrokeKind::Inside,
                    );
                    p.line_segment([c + vec2(-9., 0.), c + vec2(9., 0.)], stroke);
                    p.circle_filled(c + vec2(5., 3.), 1.2, tokens.accent);
                } else {
                    p.rect_stroke(badge.shrink(9.), 3, stroke, egui::StrokeKind::Inside);
                    p.rect_filled(badge.shrink(13.), 1, tokens.accent);
                    for i in [-4., 0., 4.] {
                        for sign in [-1., 1.] {
                            p.line_segment(
                                [c + vec2(i, 7. * sign), c + vec2(i, 9. * sign)],
                                stroke,
                            );
                            p.line_segment(
                                [c + vec2(7. * sign, i), c + vec2(9. * sign, i)],
                                stroke,
                            );
                        }
                    }
                }
                let title = if disk { "Disk cache" } else { "RAM buffer" };
                ui.label(
                    RichText::new(crate::tr(title))
                        .font(crate::cnx_theme::font_outfit_semibold(17.))
                        .color(tokens.text_primary),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if disk {
                        toggle(
                            ui,
                            Id::unique("network_disk_cache"),
                            &mut cache.disk_enabled,
                            "Use disk cache for remote files",
                            tokens,
                        );
                    } else {
                        ui.label(
                            RichText::new("Always on")
                                .size(12.)
                                .color(tokens.text_secondary),
                        );
                    }
                });
            });
            ui.add_space(4.);
            ui.add_enabled_ui(!disk || cache.disk_enabled, |ui| {
                let (total, ahead, range, unit) = if disk {
                    (
                        &mut cache.disk_mb,
                        &mut cache.disk_forward_pct,
                        64..=3000,
                        "MB",
                    )
                } else {
                    (
                        &mut cache.ram_mib,
                        &mut cache.ram_forward_pct,
                        16..=1024,
                        "MiB",
                    )
                };
                *dragging |=
                    cache_capacity(ui, tokens, "Capacity", total, range, &format!(" {unit}"));
                ui.add_space(3.);
                hairline(ui, tokens);
                ui.add_space(5.);
                *dragging |= cache_split_slider(ui, tokens, ahead, *total, unit);
            });
        });
    };
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.x = 16.;
        if ui.available_width() >= 640. {
            ui.columns(2, |cols| {
                buffer(&mut cols[0], false);
                buffer(&mut cols[1], true);
            });
        } else {
            buffer(ui, false);
            ui.add_space(10.);
            buffer(ui, true);
        }
    });
    ui.add_space(10.);
    cache_panel(ui, tokens, |ui| {
        let note = if cache.retention_minutes == 0 {
            "Delete cached files as soon as the player closes."
        } else {
            "The timer starts when the player closes, even if disk caching is off."
        };
        let description = |ui: &mut Ui| {
            ui.label(
                RichText::new("Disk cleanup")
                    .font(crate::cnx_theme::font_outfit_semibold(16.))
                    .color(tokens.text_primary),
            );
            ui.label(RichText::new(note).size(13.).color(tokens.text_secondary));
        };
        let mut timer = |ui: &mut Ui| {
            *dragging |= cache_capacity(
                ui,
                tokens,
                "Clear after closing",
                &mut cache.retention_minutes,
                0..=60,
                " min",
            );
        };
        if ui.available_width() >= 600. {
            ui.spacing_mut().item_spacing.x = 48.;
            ui.columns(2, |cols| {
                description(&mut cols[0]);
                timer(&mut cols[1]);
            });
        } else {
            description(ui);
            timer(ui);
        }
    });
    ui.add_space(10.);
    cache_panel(ui, tokens, |ui| {
        let used = format_cache_bytes(torrent_cache_bytes);
        let limit_label = if cache.torrent_cache_gb == 0 {
            "Unlimited".to_string()
        } else {
            format!("{} GB limit", cache.torrent_cache_gb)
        };
        let mut description = |ui: &mut Ui| {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("Torrent stream cache")
                        .font(crate::cnx_theme::font_outfit_semibold(16.))
                        .color(tokens.text_primary),
                );
                egui::Frame::new()
                    .fill(tokens.field_fill)
                    .stroke(Stroke::new(1., tokens.card_border))
                    .corner_radius(CornerRadius::same(10))
                    .inner_margin(egui::Margin::symmetric(8, 2))
                    .show(ui, |ui| {
                        ui.label(
                            RichText::new(format!("{used} used"))
                                .size(11.5)
                                .color(tokens.text_secondary),
                        );
                    });
            });
            ui.label(
                RichText::new(format!(
                    "Oldest inactive pieces are pruned when exceeding {limit_label}."
                ))
                .size(13.)
                .color(tokens.text_secondary),
            );
            ui.add_space(4.);
            if outline_icon_button(ui, tokens, None, None, "Clear torrent cache", 160.).clicked() {
                *action = ShellAction::ClearTorrentCache;
            }
        };
        let mut quota = |ui: &mut Ui| {
            *dragging |= cache_capacity(
                ui,
                tokens,
                "Cache quota (0 = unlimited)",
                &mut cache.torrent_cache_gb,
                0..=100,
                " GB",
            );
        };
        if ui.available_width() >= 600. {
            ui.spacing_mut().item_spacing.x = 48.;
            ui.columns(2, |cols| {
                description(&mut cols[0]);
                quota(&mut cols[1]);
            });
        } else {
            description(ui);
            quota(ui);
        }
    });
    ui.add_space(10.);
    ui.label(
        RichText::new("Click a value to edit it. The RAM limit excludes decoding and rendering.")
            .size(12.5)
            .color(tokens.text_secondary),
    );
    ui.add_space(6.);
    if outline_icon_button(ui, tokens, None, None, "Reset cache settings", 176.).clicked() {
        *cache = Default::default();
    }
}

fn reset_section(s: &mut valor_core::settings::Settings, section: &str) {
    let d = valor_core::settings::Settings::default();
    match section {
        "playback" => {
            s.always_on_top = d.always_on_top;
            s.network_cache.downloader = d.network_cache.downloader;
            s.network_cache.lock_downloader = d.network_cache.lock_downloader;
            s.skip_secs = d.skip_secs;
            s.auto_next = d.auto_next;
            s.auto_skip_intro = d.auto_skip_intro;
            s.auto_skip_outro = d.auto_skip_outro;
            s.pause_info_card = d.pause_info_card;
            s.system_media_controls = d.system_media_controls;
            s.confirm_quit_while_playing = d.confirm_quit_while_playing;
            s.end_of_collection_action = d.end_of_collection_action;
        }
        "audio" => {
            s.music_eq = d.music_eq;
            s.volume = d.volume;
            s.is_muted = d.is_muted;
            s.audio_device = d.audio_device;
            s.default_audio_lang = d.default_audio_lang;
        }
        _ => {}
    }
}

fn video_processing_rows(
    ui: &mut Ui,
    tokens: &ShellTokens,
    settings: &mut valor_core::settings::Settings,
) {
    let modes = ["auto", "clip", "hable", "mobius", "bt.2446a"];
    let labels = ["Auto", "Clip", "Hable", "Mobius", "BT.2446A"];
    let index = modes
        .iter()
        .position(|m| *m == settings.tone_mapping_mode)
        .unwrap_or(0);
    if let Some(i) = playback_select(ui, tokens, "HDR mapping", labels[index], &labels) {
        settings.tone_mapping_mode = modes[i].into();
    }
    hairline(ui, tokens);

    let modes = ["auto-safe", "software", "nvdec", "d3d11va"];
    let labels = ["Auto (recommended)", "Software", "NVDEC", "D3D11VA"];
    let index = modes
        .iter()
        .position(|m| *m == settings.decoding_mode)
        .unwrap_or(0);
    if let Some(i) = playback_select(ui, tokens, "Hardware decode", labels[index], &labels) {
        settings.decoding_mode = modes[i].into();
    }
}

fn render_playback_tab(
    ui: &mut Ui,
    state: &mut ShellState,
    tokens: &ShellTokens,
    icons: &IconRegistry,
    shortcuts_open: &mut bool,
    slider_is_dragging: &mut bool,
    action: &mut ShellAction,
) {
    let paper = tokens.skin.id == "tissuepaper";
    let section_id = Id::unique("tissuepaper_playback_section");
    let mut section = ui.data(|d|d.get_temp::<usize>(section_id)).unwrap_or_default();
    if paper {
        ui.horizontal_wrapped(|ui| {
            for (idx,label) in ["Behavior","Shortcuts","Network cache","Downloader"].into_iter().enumerate() {
                if crate::skins::tissuepaper::pill(ui,tokens,label,section == idx).clicked() {
                    section = idx;
                    ui.data_mut(|d|d.insert_temp(section_id,idx));
                }
            }
        });
        ui.add_space(16.);
        if section == 0 {
            let settings = &mut state.settings;
            group_heading(ui, "Watching", tokens);
            let mut resume = settings.vlc_defaults.resume_mode != 2;
            for (label, value, hint) in [
                ("Resume playback", &mut resume, "Pick up where you left off"),
                ("Play next episode", &mut settings.auto_next, "Continue the series automatically"),
                ("Skip intros", &mut settings.auto_skip_intro, "Skip the opening when timestamps are available"),
                ("Skip credits", &mut settings.auto_skip_outro, "Skip the credits when timestamps are available"),
            ] {
                let width = ui.available_width();
                ui.allocate_ui_with_layout(vec2(width, 56.),Layout::left_to_right(Align::Center),|ui| {
                    ui.vertical(|ui| {
                        ui.set_max_width((width - 72.).max(80.));
                        ui.label(RichText::new(crate::tr(label)).color(tokens.text_primary).strong());
                        ui.label(RichText::new(hint).color(tokens.text_secondary).size(12.));
                    });
                    ui.with_layout(Layout::right_to_left(Align::Center),|ui| {
                        toggle(ui,Id::unique(("paper_watching",label)),value,label,tokens);
                    });
                });
                hairline(ui,tokens);
            }
            if resume != (settings.vlc_defaults.resume_mode != 2) {
                settings.vlc_defaults.resume_mode = if resume {0} else {2};
            }
            ui.add_space(16.);
            group_heading(ui,"Controls",tokens);
            let step = format!("{} seconds",settings.skip_secs);
            if let Some(i) = playback_select(ui,tokens,"Skip interval",&step,&["5 seconds","10 seconds","15 seconds","30 seconds"]) {
                settings.skip_secs = [5,10,15,30][i];
            }
            flat_toggle_row(ui,tokens,Id::unique("paper_top"),"Always on top",&mut settings.always_on_top);
        }
        if section == 1 {
            if crate::skins::tissuepaper::pill(ui,tokens,"Keyboard shortcuts",false).clicked() {
                *shortcuts_open = true;
            }
            return;
        }
        if section == 2 {
            network_cache_controls(ui,tokens,&mut state.settings.network_cache,state.torrent_cache_bytes,slider_is_dragging,action);
            return;
        }
        if section == 3 {
            state.downloader_test.show(ui,tokens,&mut state.settings.network_cache,&state.all_remote_items);
            return;
        }
    }
    let settings = &mut state.settings;
    if !paper {
    two_columns(ui, tokens, 0.5, |col_idx, ui| match col_idx {
        0 => {
            group_heading(ui, "Video", tokens);
            video_processing_rows(ui, tokens, settings);
            hairline(ui, tokens);
            flat_toggle_row(
                ui,
                tokens,
                Id::unique(("playback", "always_on_top")),
                "Always on top",
                &mut settings.always_on_top,
            );

            hairline(ui, tokens);

            let step = format!("{} seconds", settings.skip_secs);
            if let Some(i) = playback_select(
                ui,
                tokens,
                "Skip step",
                &step,
                &["5 seconds", "10 seconds", "15 seconds", "30 seconds"],
            ) {
                settings.skip_secs = [5, 10, 15, 30][i];
            }
        }
        _ => {
            group_heading(ui, "Automation", tokens);
            let mut next_ep = settings.auto_next;
            if flat_icon_toggle_row(
                ui,
                tokens,
                icons,
                "dock.autonext",
                Id::unique(("automation", "Play next episode")),
                "Play next episode",
                &mut next_ep,
            ) {
                settings.auto_next = next_ep;
            }
            hairline(ui, tokens);

            flat_icon_toggle_row(
                ui,
                tokens,
                icons,
                "dock.fast_forward",
                Id::unique("skip_intro"),
                "Skip intros",
                &mut settings.auto_skip_intro,
            );
            hairline(ui, tokens);
            flat_icon_toggle_row(
                ui,
                tokens,
                icons,
                "dock.fast_forward",
                Id::unique("skip_outro"),
                "Skip outros",
                &mut settings.auto_skip_outro,
            );
            hairline(ui, tokens);
            flat_icon_toggle_row(
                ui,
                tokens,
                icons,
                "repeat",
                Id::unique(("automation", "Resume playback")),
                "Resume playback",
                &mut settings.pause_info_card,
            );
        }
    });

    ui.add_space(14.0);
    hairline(ui, tokens);
    ui.add_space(14.0);

    }
    group_heading(ui, "Language & controls", tokens);
    two_columns(ui, tokens, 0.5, |col_idx, ui| match col_idx {
        0 => {
            let audio_label = AUDIO_LANG_OPTIONS
                .iter()
                .find(|(k, _)| k.eq_ignore_ascii_case(&settings.default_audio_lang))
                .map_or("English", |(_, n)| *n);
            let audio_labels: Vec<&str> = AUDIO_LANG_OPTIONS.iter().map(|(_, n)| *n).collect();
            if let Some(i) = playback_select(ui, tokens, "Audio", audio_label, &audio_labels) {
                settings.default_audio_lang = AUDIO_LANG_OPTIONS[i].0.into();
            }
            hairline(ui, tokens);

            let sub_cur = if !settings.subtitles_overlay {
                "off"
            } else {
                settings.default_sub_lang.as_str()
            };
            let sub_label = SUB_LANG_OPTIONS
                .iter()
                .find(|(k, _)| k.eq_ignore_ascii_case(sub_cur))
                .map_or("Auto", |(_, n)| *n);
            let sub_labels: Vec<&str> = SUB_LANG_OPTIONS.iter().map(|(_, n)| *n).collect();
            if let Some(i) = playback_select(ui, tokens, "Subtitles", sub_label, &sub_labels) {
                settings.default_sub_lang = SUB_LANG_OPTIONS[i].0.into();
                settings.subtitles_overlay = settings.default_sub_lang != "off";
            }
            hairline(ui, tokens);

            let keys = ["home", "replay", "stay_open"];
            let options = ["Exit player", "Repeat", "Stay open"];
            let idx = keys
                .iter()
                .position(|k| *k == settings.end_of_collection_action)
                .unwrap_or(0);
            if let Some(i) =
                playback_select(ui, tokens, "When the queue ends", options[idx], &options)
            {
                settings.end_of_collection_action = keys[i].into();
            }
        }
        _ => {
            flat_toggle_row(
                ui,
                tokens,
                Id::unique("set_media_keys"),
                "Media keys",
                &mut settings.system_media_controls,
            );
            hairline(ui, tokens);
            flat_toggle_row(
                ui,
                tokens,
                Id::unique("set_confirm_quit"),
                "Confirm quit while playing",
                &mut settings.confirm_quit_while_playing,
            );
            hairline(ui, tokens);
            let w = ui.available_width();
            ui.allocate_ui_with_layout(vec2(w, 42.0), Layout::left_to_right(Align::Center), |ui| {
                ui.label(
                    RichText::new("Keyboard shortcuts")
                        .size(14.5)
                        .color(tokens.text_primary),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if outline_icon_button(ui, tokens, Some(icons), None, "View", 76.0).clicked() {
                        *shortcuts_open = true;
                    }
                });
            });
        }
    });
    ui.add_space(14.);
    hairline(ui, tokens);
    ui.add_space(14.);
    ui.horizontal_wrapped(|ui| {
        ui.colored_label(tokens.text_secondary, "Related settings");
        for idx in [1, 2, 3] {
            if ui.link(crate::tr(SETTINGS_CATEGORIES[idx].title)).clicked() {
                state.settings_section = idx;
            }
        }
    });
    ui.add_space(14.);
    if paper {
        group_heading(ui,"Video",tokens);
        video_processing_rows(ui,tokens,settings);
        return;
    }
    ui.scope(|ui| state.downloader_test.show(ui, tokens, &mut settings.network_cache, &state.all_remote_items));
    ui.add_space(14.);
    network_cache_controls(
        ui,
        tokens,
        &mut settings.network_cache,
        state.torrent_cache_bytes,
        slider_is_dragging,
        action,
    );
}


fn ensure_picture_preview_textures(ctx: &egui::Context) -> (TextureHandle, TextureHandle) {
    let sdr_key = Id::unique("valor_picture_preview_sdr_v1");
    let hdr_key = Id::unique("valor_picture_preview_hdr_v1");
    if let (Some(sdr), Some(hdr)) = (
        ctx.data(|d| d.get_temp::<TextureHandle>(sdr_key)),
        ctx.data(|d| d.get_temp::<TextureHandle>(hdr_key)),
    ) {
        return (sdr, hdr);
    }

    let w = 440usize;
    let h = 280usize;
    let mut sdr_px = Vec::with_capacity(w * h);
    let mut hdr_px = Vec::with_capacity(w * h);

    let hash = |x: i32, y: i32| -> f32 {
        let n = (x.wrapping_mul(374761393) ^ y.wrapping_mul(668265263)) as u32;
        let m = n.wrapping_mul(1274126177);
        ((m ^ (m >> 16)) & 0xffff) as f32 / 65535.0
    };

    for py in 0..h {
        let v = py as f32 / (h - 1) as f32;
        for px in 0..w {
            let u = px as f32 / (w - 1) as f32;

            let ridge1 = 0.44
                - 0.17 * ((u - 0.18) * 5.5).cos().max(0.0)
                - 0.13 * ((u - 0.60) * 6.2).cos().max(0.0)
                + 0.03 * (u * 29.0).sin()
                + 0.015 * (u * 61.0).cos();
            let ridge2 = 0.51
                - 0.08 * ((u - 0.42) * 4.5).cos().max(0.0)
                - 0.05 * ((u - 0.84) * 7.0).cos().max(0.0)
                + 0.015 * (u * 38.0).sin();
            let water_y = 0.59;

            let cabin_x0 = 0.645;
            let cabin_x1 = 0.775;
            let cabin_y0 = 0.485;
            let cabin_y1 = 0.578;
            let roof_peak_x = 0.71;
            let roof_peak_y = 0.43;

            let in_cabin_wall = u >= cabin_x0 && u <= cabin_x1 && v >= cabin_y0 && v <= cabin_y1;
            let in_cabin_roof = v >= roof_peak_y
                && v <= cabin_y0
                && (u - roof_peak_x).abs()
                    <= ((v - roof_peak_y) / (cabin_y0 - roof_peak_y)) * 0.082;
            let in_win1 = (0.665..=0.695).contains(&u) && (0.51..=0.548).contains(&v);
            let in_win2 = (0.728..=0.758).contains(&u) && (0.512..=0.55).contains(&v);

            let pine_h = |cx: f32, top: f32, base: f32, half_w: f32| -> bool {
                v >= top && v <= base && (u - cx).abs() <= ((v - top) / (base - top)) * half_w
            };
            let in_pine = pine_h(0.79, 0.24, 0.57, 0.035)
                || pine_h(0.845, 0.28, 0.58, 0.04)
                || pine_h(0.905, 0.34, 0.585, 0.038)
                || pine_h(0.605, 0.41, 0.575, 0.025)
                || pine_h(0.56, 0.46, 0.58, 0.022);

            let glow_dist = ((u - 0.715).powi(2) + (v - 0.53).powi(2)).sqrt();
            let warm_glow = (-glow_dist * 11.5).exp();
            let sunset_glow = (-((u - 0.48).powi(2) * 3.5 + (v - 0.40).powi(2) * 18.0)).exp();

            let (mut hr, mut hg, mut hb) = if v < water_y {
                if in_win1 || in_win2 {
                    (255.0, 212.0, 128.0)
                } else if in_cabin_roof {
                    (46.0, 28.0, 32.0)
                } else if in_cabin_wall {
                    (178.0 + 38.0 * warm_glow, 48.0 + 20.0 * warm_glow, 38.0)
                } else if in_pine {
                    (14.0 + 18.0 * warm_glow, 24.0 + 14.0 * warm_glow, 34.0)
                } else if v > ridge2 {
                    (22.0 + 18.0 * warm_glow, 34.0 + 12.0 * warm_glow, 52.0)
                } else if v > ridge1 {
                    let snow = ((ridge1 + 0.035 - v) * 26.0).clamp(0.0, 1.0);
                    let base_r = 34.0 + snow * 115.0 + sunset_glow * 36.0;
                    let base_g = 52.0 + snow * 118.0 + sunset_glow * 24.0;
                    let base_b = 78.0 + snow * 124.0 + sunset_glow * 18.0;
                    (base_r, base_g, base_b)
                } else {
                    let sky_t = (v / water_y).clamp(0.0, 1.0);
                    let r = 14.0 + sky_t * 34.0 + sunset_glow * 165.0;
                    let g = 24.0 + sky_t * 48.0 + sunset_glow * 76.0;
                    let b = 56.0 + sky_t * 74.0 + sunset_glow * 48.0;
                    (r, g, b)
                }
            } else {
                let ref_v = (water_y - (v - water_y) * 0.85).clamp(0.0, water_y - 0.001);
                let ripple = (v * 180.0 + (u * 35.0).sin() * 2.0).sin() * 0.5 + 0.5;
                let lake_t = ((v - water_y) / (1.0 - water_y)).clamp(0.0, 1.0);
                let refl_glow = (-((u - 0.715).powi(2) * 58.0 + (v - 0.72).powi(2) * 8.0)).exp();
                let sky_refl = (-((u - 0.48).powi(2) * 4.0 + (ref_v - 0.36).powi(2) * 14.0)).exp();
                let r = (12.0 + sky_refl * 95.0 + refl_glow * (195.0 * ripple + 45.0))
                    * (1.0 - lake_t * 0.35);
                let g = (24.0 + sky_refl * 52.0 + refl_glow * (115.0 * ripple + 22.0))
                    * (1.0 - lake_t * 0.35);
                let b = (48.0 + sky_refl * 44.0 + refl_glow * 26.0) * (1.0 - lake_t * 0.3);
                (r, g, b)
            };

            if v > 0.88 + 0.02 * (u * 21.0).sin() {
                let dither = (hash(px as i32, py as i32) - 0.5) * 14.0;
                hr = 26.0 + dither;
                hg = 32.0 + dither;
                hb = 42.0 + dither;
            }

            let hdr_c = Color32::from_rgb(
                hr.clamp(0.0, 255.0) as u8,
                hg.clamp(0.0, 255.0) as u8,
                hb.clamp(0.0, 255.0) as u8,
            );
            let lum = 0.299 * hr + 0.587 * hg + 0.114 * hb;
            let sr = (lum * 0.42 + hr * 0.58) * 0.78;
            let sg = (lum * 0.42 + hg * 0.58) * 0.84;
            let sb = (lum * 0.32 + hb * 0.68) * 0.94 + 8.0;
            let sdr_c = Color32::from_rgb(
                sr.clamp(0.0, 255.0) as u8,
                sg.clamp(0.0, 255.0) as u8,
                sb.clamp(0.0, 255.0) as u8,
            );

            sdr_px.push(sdr_c);
            hdr_px.push(hdr_c);
        }
    }

    let sdr_tex = ctx.load_texture(
        "valor_picture_preview_sdr",
        ColorImage::new([w, h], sdr_px),
        TextureOptions::LINEAR,
    );
    let hdr_tex = ctx.load_texture(
        "valor_picture_preview_hdr",
        ColorImage::new([w, h], hdr_px),
        TextureOptions::LINEAR,
    );
    ctx.data_mut(|d| {
        d.insert_temp(sdr_key, sdr_tex.clone());
        d.insert_temp(hdr_key, hdr_tex.clone());
    });
    (sdr_tex, hdr_tex)
}

fn render_picture_tab(
    ui: &mut Ui,
    state: &mut ShellState,
    tokens: &ShellTokens,
    icons: &IconRegistry,
    slider_is_dragging: &mut bool,
) {
    let split_id = Id::unique("picture_hdr_split_ratio");
    let mut split: f32 = ui.data(|d| d.get_temp(split_id)).unwrap_or(0.5);

    two_columns(ui, tokens, 0.52, |col_idx, ui| match col_idx {
        0 => {
            group_heading(ui, "Picture preview", tokens);
            let preview_w = ui.available_width();
            let preview_h = (preview_w * 0.63).clamp(180.0, 315.0);
            let (rect, resp) =
                ui.allocate_exact_size(vec2(preview_w, preview_h), Sense::click_and_drag());
            if resp.hovered() || resp.dragged() {
                ui.ctx().set_cursor_icon(CursorIcon::ResizeHorizontal);
            }
            if resp.dragged() {
                *slider_is_dragging = true;
            }
            if resp.clicked() || resp.dragged() {
                if let Some(pos) = resp.interact_pointer_pos() {
                    split = ((pos.x - rect.left()) / rect.width().max(1.0)).clamp(0.08, 0.92);
                }
            }

            if resp.has_focus() {
                paint_focus_ring(ui, rect, 12, tokens.accent);
                if ui.input(|i| i.key_pressed(Key::ArrowRight)) {
                    split = (split + 0.05).min(0.92);
                }
                if ui.input(|i| i.key_pressed(Key::ArrowLeft)) {
                    split = (split - 0.05).max(0.08);
                }
            }
            if state.settings.ambiance_glow {
                ui.painter().rect_stroke(
                    rect.expand(2.0),
                    CornerRadius::same(14),
                    Stroke::new(3.0, tokens.accent.gamma_multiply(0.28)),
                    StrokeKind::Outside,
                );
            }

            let (sdr_tex, hdr_tex) = ensure_picture_preview_textures(ui.ctx());
            let split_x = rect.left() + rect.width() * split;
            let p = ui.painter().clone();

            let left_clip =
                p.with_clip_rect(Rect::from_min_max(rect.min, pos2(split_x, rect.max.y)));
            left_clip.image(
                sdr_tex.id(),
                rect,
                Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                Color32::WHITE,
            );

            let right_clip =
                p.with_clip_rect(Rect::from_min_max(pos2(split_x, rect.min.y), rect.max));
            let hdr_tint = match state.settings.tone_mapping_mode.as_str() {
                "clip" => Color32::from_rgb(245, 240, 240),
                "hable" => Color32::from_rgb(255, 248, 242),
                "mobius" => Color32::from_rgb(248, 250, 255),
                "bt.2446a" => Color32::from_rgb(252, 248, 255),
                _ => Color32::WHITE,
            };
            right_clip.image(
                hdr_tex.id(),
                rect,
                Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                hdr_tint,
            );

            for (point, align, label) in [
                (
                    rect.left_top() + vec2(12., 10.),
                    Align2::LEFT_TOP,
                    "Original",
                ),
                (
                    rect.right_top() + vec2(-12., 10.),
                    Align2::RIGHT_TOP,
                    "Adjusted",
                ),
            ] {
                p.text(
                    point,
                    align,
                    label,
                    FontId::proportional(13.),
                    Color32::WHITE,
                );
            }
            p.rect_stroke(
                rect,
                CornerRadius::same(12),
                Stroke::new(1.0, tokens.card_border),
                StrokeKind::Inside,
            );
            p.vline(split_x, rect.y_range(), Stroke::new(1.8, Color32::WHITE));
            let handle_c = pos2(split_x, rect.center().y);
            p.circle_filled(handle_c, 13.0, Color32::WHITE);
            p.circle_stroke(
                handle_c,
                13.0,
                Stroke::new(1.0, Color32::from_black_alpha(64)),
            );
            let arrow_col = Color32::from_rgb(30, 30, 34);
            p.add(Shape::convex_polygon(
                vec![
                    handle_c + vec2(-8.0, 0.0),
                    handle_c + vec2(-3.0, -4.0),
                    handle_c + vec2(-3.0, 4.0),
                ],
                arrow_col,
                Stroke::NONE,
            ));
            p.add(Shape::convex_polygon(
                vec![
                    handle_c + vec2(8.0, 0.0),
                    handle_c + vec2(3.0, -4.0),
                    handle_c + vec2(3.0, 4.0),
                ],
                arrow_col,
                Stroke::NONE,
            ));
        }
        _ => {
            group_heading(ui, "Video processing", tokens);
            video_processing_rows(ui, tokens, &mut state.settings);
            ui.add_space(6.0);
            hairline(ui, tokens);
            ui.add_space(16.0);

            group_heading(ui, "Visual effects", tokens);
            flat_toggle_row(
                ui,
                tokens,
                Id::unique("set_timeline_peek"),
                "Timeline previews",
                &mut state.settings.timeline_peek,
            );
            hairline(ui, tokens);
            flat_toggle_row(
                ui,
                tokens,
                Id::unique("set_ambiance_glow"),
                "Ambient glow",
                &mut state.settings.ambiance_glow,
            );
        }
    });

    ui.data_mut(|d| d.insert_temp(split_id, split));
    ui.add_space(18.0);
    hairline(ui, tokens);
    ui.add_space(12.0);

    ui.allocate_ui_with_layout(
        vec2(ui.available_width(), 40.0),
        Layout::left_to_right(Align::Center),
        |ui| {
            ui.label(
                RichText::new("Display output")
                    .size(14.5)
                    .color(tokens.text_primary),
            );
            ui.add_space(14.0);
            let disp_keys = ["hdr_to_sdr", "auto", "sdr", "hdr_passthrough"];
            let disp_labels = ["HDR10 → SDR", "Auto", "SDR (Rec.709)", "HDR10 Passthrough"];
            let disp_idx = disp_keys
                .iter()
                .position(|k| *k == state.settings.display_output)
                .unwrap_or(0);
            if let Some(i) = cnx_select(
                ui,
                Id::unique("set_display_output"),
                ui.available_width().clamp(180.0, 320.0),
                34.0,
                disp_labels[disp_idx],
                &disp_labels,
                false,
            ) {
                state.settings.display_output = disp_keys[i].to_string();
            }

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ghost_icon_link(ui, tokens, icons, "refresh", crate::tr("Reset")).clicked() {
                    state.settings.tone_mapping_mode = "auto".to_string();
                    state.settings.decoding_mode = "auto-safe".to_string();
                    state.settings.timeline_peek = true;
                    state.settings.ambiance_glow = true;
                    state.settings.display_output = "hdr_to_sdr".to_string();
                    ui.data_mut(|d| d.insert_temp(split_id, 0.5_f32));
                }
            });
        },
    );
}


const EQ_PRESETS: &[(&str, [i32; 10])] = &[
    ("Flat", [0; 10]),
    ("Bass", [5, 5, 4, 2, 0, 0, 0, 0, 0, 0]),
    ("Vocals", [-3, -2, -1, 0, 1, 3, 4, 2, 0, -1]),
    ("Bright", [-2, -1, 0, 0, 0, 1, 2, 3, 4, 4]),
];

fn render_audio_tab(
    ui: &mut Ui,
    state: &mut ShellState,
    tokens: &ShellTokens,
    icons: &IconRegistry,
    slider_is_dragging: &mut bool,
) {
    two_columns(ui, tokens, 0.54, |col_idx, ui| match col_idx {
        0 => {
            ui.allocate_ui_with_layout(
                vec2(ui.available_width(), 34.0),
                Layout::left_to_right(Align::Center),
                |ui| {
                    ui.label(
                        RichText::new("Music equalizer")
                            .font(crate::cnx_theme::font_outfit_semibold(19.0))
                            .color(tokens.text_primary),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ghost_icon_link(ui, tokens, icons, "refresh", crate::tr("Reset")).clicked() {
                            state.settings.music_eq = valor_core::settings::MusicEq::default();
                        }
                        let cur_preset = EQ_PRESETS
                            .iter()
                            .find(|(_, b)| *b == state.settings.music_eq.bands)
                            .map(|(n, _)| *n)
                            .unwrap_or("Custom");
                        let preset_labels = ["Custom", "Flat", "Bass", "Vocals", "Bright"];
                        if let Some(i) = cnx_select(
                            ui,
                            Id::unique("audio_eq_preset"),
                            132.0,
                            32.0,
                            cur_preset,
                            &preset_labels,
                            false,
                        ) {
                            if i > 0 {
                                state.settings.music_eq.bands = EQ_PRESETS[i - 1].1;
                            }
                        }
                    });
                },
            );

            ui.add_space(12.0);
            *slider_is_dragging |= render_audio_eq_graph(ui, &mut state.settings.music_eq, tokens);
            ui.add_space(8.0);
            hairline(ui, tokens);
            ui.add_space(10.0);

            let boost_text = format!("+{} dB", state.settings.music_eq.boost);
            ui.allocate_ui_with_layout(
                vec2(ui.available_width(), 36.0),
                Layout::left_to_right(Align::Center),
                |ui| {
                    ui.label(RichText::new("Boost").size(14.5).color(tokens.text_primary));
                    ui.add_space(18.0);
                    let (_resp, dragging) = slim_slider(
                        ui,
                        &mut state.settings.music_eq.boost,
                        0..=12,
                        &boost_text,
                        tokens,
                    );
                    *slider_is_dragging |= dragging;
                },
            );
        }
        _ => {
            group_heading(ui, "Audio output", tokens);

            if tokens.skin.id == "oled-black" {
                let mut entries: Vec<(String, String)> = Vec::new();
                if !state
                    .available_audio_devices
                    .iter()
                    .any(|(n, _)| n == "auto")
                {
                    entries.push(("auto".into(), "Default Device".into()));
                }
                for (name, desc) in &state.available_audio_devices {
                    let label = if desc.trim().is_empty() {
                        name.clone()
                    } else {
                        desc.clone()
                    };
                    entries.push((name.clone(), label));
                }
                let cur_dev = if state.settings.audio_device.is_empty() {
                    "auto"
                } else {
                    state.settings.audio_device.as_str()
                };
                let cur_label = entries
                    .iter()
                    .find(|(n, _)| n == cur_dev)
                    .map(|(_, d)| d.as_str())
                    .unwrap_or("Default Device");
                let labels: Vec<&str> = entries.iter().map(|(_, d)| d.as_str()).collect();
                if let Some(idx) = flat_select_row(
                    ui,
                    tokens,
                    Id::unique("set_audio_device"),
                    "Device",
                    cur_label,
                    &labels,
                ) {
                    if let Some((dev_name, _)) = entries.get(idx) {
                        state.settings.audio_device = dev_name.clone();
                    }
                }
                hairline(ui, tokens);

            }
            let w = ui.available_width();
            ui.allocate_ui_with_layout(vec2(w, 42.0), Layout::left_to_right(Align::Center), |ui| {
                ui.label(
                    RichText::new("Default volume")
                        .size(14.5)
                        .color(tokens.text_primary),
                );
                ui.add_space(16.0);
                let mut pct = (state.settings.volume * 100.0).round() as i32;
                let pct_text = format!("{pct}%");
                let (resp, dragging) = slim_slider(
                    ui,
                    &mut pct,
                    0..=valor_player::MAX_VOLUME as i32,
                    &pct_text,
                    tokens,
                );
                *slider_is_dragging |= dragging;
                if resp.changed() {
                    state.settings.volume = (pct as f64) / 100.0;
                }
            });
            hairline(ui, tokens);

            flat_toggle_row(
                ui,
                tokens,
                Id::unique("set_start_muted"),
                "Start muted",
                &mut state.settings.is_muted,
            );
            hairline(ui, tokens);

            let lang_w = (ui.available_width() * 0.54).clamp(150.0, 260.0);
            ui.allocate_ui_with_layout(vec2(w, 42.0), Layout::left_to_right(Align::Center), |ui| {
                ui.label(
                    RichText::new(crate::tr("Preferred language"))
                        .size(14.5)
                        .color(tokens.text_primary),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if let Some(code) = render_lang_select(
                        ui,
                        Id::unique("set_audio_lang"),
                        AUDIO_LANG_OPTIONS,
                        &state.settings.default_audio_lang,
                        "English",
                        lang_w,
                    ) {
                        state.settings.default_audio_lang = code.to_string();
                    }
                });
            });
        }
    });
}

fn render_audio_eq_graph(
    ui: &mut Ui,
    eq: &mut valor_core::settings::MusicEq,
    tokens: &ShellTokens,
) -> bool {
    let mut dragging = false;
    let w = ui.available_width();
    let height = 196.0;
    let (body, _) = ui.allocate_exact_size(vec2(w, height + 54.0), Sense::hover());
    let plot = Rect::from_min_max(body.min + vec2(48.0, 12.0), body.max - vec2(12.0, 34.0));
    let pitch = plot.width() / 9.0;
    let zero = plot.center().y;
    let unit = plot.height() / 24.0;
    let p = ui.painter();

    for db in [-12, -6, 0, 6, 12] {
        let y = zero - unit * db as f32;
        let c = if db == 0 {
            tokens.divider_strong
        } else {
            tokens.divider
        };
        p.hline(plot.x_range(), y, Stroke::new(1.0, c));
        let lbl = if db == 0 {
            "0 dB".to_string()
        } else {
            format!("{db:+} dB")
        };
        p.text(
            pos2(plot.left() - 10.0, y),
            Align2::RIGHT_CENTER,
            lbl,
            FontId::proportional(11.0),
            tokens.text_secondary,
        );
    }

    const HZ_LABELS: [&str; 10] = [
        "31 Hz", "62 Hz", "125 Hz", "250 Hz", "500 Hz", "1 kHz", "2 kHz", "4 kHz", "8 kHz",
        "16 kHz",
    ];
    let mut points = Vec::with_capacity(10);
    let mut selected = None;
    for (i, (value, freq)) in eq.bands.iter_mut().zip(HZ_LABELS).enumerate() {
        let x = plot.left() + i as f32 * pitch;
        p.vline(x, plot.y_range(), Stroke::new(1.0, tokens.divider));
        let slot = Rect::from_center_size(pos2(x, zero), vec2(pitch, plot.height() + 14.0))
            .intersect(body);
        let resp = ui
            .interact(
                slot,
                ui.scope_id().with(("settings_eq_band", i)),
                Sense::click_and_drag(),
            )
            .on_hover_cursor(CursorIcon::ResizeVertical);
        dragging |= resp.dragged();
        if resp.double_clicked() {
            *value = 0;
        } else if let Some(pt) = resp.interact_pointer_pos() {
            *value = ((zero - pt.y) / unit).round().clamp(-12.0, 12.0) as i32;
        }
        if resp.has_focus() {
            if ui.input(|input| input.key_pressed(Key::ArrowUp)) {
                *value = (*value + 1).min(12);
            }
            if ui.input(|input| input.key_pressed(Key::ArrowDown)) {
                *value = (*value - 1).max(-12);
            }
            if ui.input(|input| input.key_pressed(Key::Home)) {
                *value = 0;
            }
        }
        if resp.dragged() || resp.hovered() || resp.has_focus() {
            selected = Some(i);
        }
        p.text(
            pos2(x, plot.bottom() + 18.0),
            Align2::CENTER_CENTER,
            freq,
            FontId::proportional(10.5),
            tokens.text_secondary,
        );
        points.push(pos2(x, zero - *value as f32 * unit));
    }

    let mut curve = vec![points[0]];
    for pair in points.windows(2) {
        for n in 1..=18 {
            let f = n as f32 / 18.0;
            curve.push(pos2(
                egui::lerp(pair[0].x..=pair[1].x, f),
                egui::lerp(pair[0].y..=pair[1].y, f * f * (3.0 - 2.0 * f)),
            ));
        }
    }

    let mut fill = Mesh::default();
    for (i, &point) in curve.iter().enumerate() {
        fill.colored_vertex(point, tokens.accent.gamma_multiply(0.28));
        fill.colored_vertex(
            pos2(point.x, plot.bottom()),
            tokens.accent.gamma_multiply(0.01),
        );
        if i > 0 {
            let k = i as u32 * 2;
            fill.add_triangle(k - 2, k - 1, k);
            fill.add_triangle(k, k - 1, k + 1);
        }
    }
    p.add(fill);
    p.add(Shape::line(curve, Stroke::new(2.2, tokens.accent)));

    for (i, &point) in points.iter().enumerate() {
        if Some(i) == selected {
            p.circle_filled(point, 10.0, tokens.accent.gamma_multiply(0.24));
        }
        p.circle_filled(point, 4.8, Color32::WHITE);
    }

    if let Some(i) = selected {
        let point = points[i];
        let center = pos2(
            point.x.clamp(body.left() + 26.0, body.right() - 26.0),
            point.y
                + if point.y < plot.top() + 18.0 {
                    22.0
                } else {
                    -22.0
                },
        );
        p.rect_filled(
            Rect::from_center_size(center, vec2(48.0, 20.0)),
            6,
            tokens.text_primary,
        );
        p.text(
            center,
            Align2::CENTER_CENTER,
            format!("{:+} dB", eq.bands[i]),
            FontId::proportional(11.0),
            tokens.content_surface,
        );
    }
    dragging
}


fn ensure_subtitle_preview_texture(ctx: &egui::Context) -> TextureHandle {
    let key = Id::unique("valor_subtitle_preview_bg_v1");
    if let Some(tex) = ctx.data(|d| d.get_temp::<TextureHandle>(key)) {
        return tex;
    }

    let w = 420usize;
    let h = 230usize;
    let mut pixels = Vec::with_capacity(w * h);

    for py in 0..h {
        let v = py as f32 / (h - 1) as f32;
        for px in 0..w {
            let u = px as f32 / (w - 1) as f32;

            let ridge_far =
                0.24 - 0.14 * ((u - 0.62) * 5.0).cos().max(0.0) + 0.02 * (u * 23.0).sin();
            let ridge_mid =
                0.42 - 0.11 * ((u - 0.30) * 4.2).cos().max(0.0) + 0.018 * (u * 31.0).cos();
            let ridge_near =
                0.66 - 0.12 * ((u - 0.16) * 4.5).cos().max(0.0) + 0.015 * (u * 43.0).sin();

            let mist_band1 = (-((v - 0.48 - 0.03 * (u * 7.0).sin()).powi(2)) * 90.0).exp();
            let mist_band2 = (-((v - 0.69 + 0.025 * (u * 9.0).cos()).powi(2)) * 75.0).exp();

            let (mut r, mut g, mut b) = if v > ridge_near {
                (28.0, 44.0, 56.0)
            } else if v > ridge_mid {
                (44.0, 66.0, 82.0)
            } else if v > ridge_far {
                let snow = ((ridge_far + 0.04 - v) * 22.0).clamp(0.0, 1.0);
                (66.0 + snow * 90.0, 92.0 + snow * 95.0, 114.0 + snow * 96.0)
            } else {
                let sky_t = (v / 0.35).clamp(0.0, 1.0);
                (
                    138.0 + sky_t * 36.0,
                    162.0 + sky_t * 32.0,
                    188.0 + sky_t * 24.0,
                )
            };

            let mist = (mist_band1 * 0.65 + mist_band2 * 0.45).clamp(0.0, 0.85);
            r = r * (1.0 - mist) + 178.0 * mist;
            g = g * (1.0 - mist) + 196.0 * mist;
            b = b * (1.0 - mist) + 214.0 * mist;

            pixels.push(Color32::from_rgb(
                r.clamp(0.0, 255.0) as u8,
                g.clamp(0.0, 255.0) as u8,
                b.clamp(0.0, 255.0) as u8,
            ));
        }
    }

    let tex = ctx.load_texture(
        "valor_subtitle_preview_bg",
        ColorImage::new([w, h], pixels),
        TextureOptions::LINEAR,
    );
    ctx.data_mut(|d| d.insert_temp(key, tex.clone()));
    tex
}

fn render_subtitles_tab(
    ui: &mut Ui,
    state: &mut ShellState,
    tokens: &ShellTokens,
    slider_is_dragging: &mut bool,
) -> bool {
    let before = (
        state.settings.vlc_subtitle_gap,
        state.settings.subtitle_font.clone(),
        state.settings.subtitle_scale_pct,
        state.settings.subtitle_color.clone(),
        state.settings.subtitle_backdrop.clone(),
        state.settings.subtitles_overlay,
        state.settings.default_sub_lang.clone(),
    );

    two_columns(ui, tokens, 0.5, |col_idx, ui| match col_idx {
        0 => {
            let preview_w = ui.available_width();
            let preview_h = (preview_w * 0.56).clamp(170.0, 240.0);
            let (rect, _) = ui.allocate_exact_size(vec2(preview_w, preview_h), Sense::hover());
            let bg_tex = ensure_subtitle_preview_texture(ui.ctx());
            ui.painter().image(
                bg_tex.id(),
                rect,
                Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                Color32::WHITE,
            );
            ui.painter().rect_stroke(
                rect,
                CornerRadius::same(12),
                Stroke::new(1.0, tokens.card_border),
                StrokeKind::Inside,
            );

            let vlc = state.settings.skin_id == "vlc";
            if vlc {
                let y = rect.bottom() - 14.;
                ui.painter().hline(
                    rect.left() + 12. ..=rect.right() - 12.,
                    y,
                    Stroke::new(3., Color32::GRAY),
                );
                ui.painter().hline(
                    rect.left() + 12. ..=rect.center().x,
                    y,
                    Stroke::new(3., tokens.accent),
                );
            }
            let preview_size =
                16.0 * (state.settings.subtitle_scale_pct.clamp(75, 150) as f32 / 100.0);
            let fg_col = parse_hex_color(&state.settings.subtitle_color).unwrap_or(Color32::WHITE);
            let bg_col = match state.settings.subtitle_backdrop.as_str() {
                "transparent" | "clear" => Color32::TRANSPARENT,
                "opaque" | "box" => Color32::from_black_alpha(215),
                _ => Color32::from_black_alpha(135),
            };
            let font = match state.settings.subtitle_font.as_str() {
                "Mono" => crate::cnx_theme::font_mono(preview_size),
                "Outfit" => crate::cnx_theme::font_outfit_medium(preview_size),
                _ => FontId::new(preview_size, FontFamily::Proportional),
            };
            let galley =
                ui.painter()
                    .layout_no_wrap("We made it just in time.".to_string(), font, fg_col);
            let pill_size = galley.size() + vec2(20.0, 10.0);
            let pill_rect = Rect::from_center_size(
                pos2(
                    rect.center().x,
                    rect.bottom()
                        - if vlc {
                            14. + f32::from(state.settings.vlc_subtitle_gap) + pill_size.y * 0.5
                        } else {
                            28.
                        },
                ),
                pill_size,
            );
            if bg_col != Color32::TRANSPARENT {
                ui.painter()
                    .rect_filled(pill_rect, CornerRadius::same(6), bg_col);
            }
            ui.painter()
                .galley(pill_rect.center() - galley.size() * 0.5, galley, fg_col);

            ui.add_space(16.0);

            if vlc {
                ui.label("Timeline gap");
                let response = ui.add(
                    egui::Slider::new(&mut state.settings.vlc_subtitle_gap, 4..=44).suffix(" px"),
                );
                *slider_is_dragging |= response.dragged();
            }
            ui.colored_label(tokens.text_secondary, crate::tr("Preferred language"));
            let cur_lang = if !state.settings.subtitles_overlay
                || state.settings.default_sub_lang.eq_ignore_ascii_case("off")
            {
                "off"
            } else {
                state.settings.default_sub_lang.as_str()
            };
            if let Some(code) = render_lang_select(
                ui,
                Id::unique("set_sub_lang"),
                SUB_LANG_OPTIONS,
                cur_lang,
                "English",
                ui.available_width(),
            ) {
                state.settings.default_sub_lang = code.to_string();
                state.settings.subtitles_overlay = code != "off";
            }

            ui.add_space(10.0);
            hairline(ui, tokens);
            if flat_toggle_row(
                ui,
                tokens,
                Id::unique("set_show_subtitles"),
                "Show subtitles",
                &mut state.settings.subtitles_overlay,
            ) && state.settings.subtitles_overlay
                && state.settings.default_sub_lang.eq_ignore_ascii_case("off")
            {
                state.settings.default_sub_lang = "auto".to_string();
            }
        }
        _ => {
            group_heading(ui, "Appearance", tokens);
            let fonts = ["Inter", "Outfit", "Mono", "Segoe UI"];
            let f_idx = fonts
                .iter()
                .position(|f| f.eq_ignore_ascii_case(&state.settings.subtitle_font))
                .unwrap_or(0);
            if let Some(i) = flat_select_row(
                ui,
                tokens,
                Id::unique("set_sub_font"),
                "Font",
                fonts[f_idx],
                &fonts,
            ) {
                state.settings.subtitle_font = fonts[i].to_string();
            }
            hairline(ui, tokens);

            let w = ui.available_width();
            let sub_lbl_w = 104.0;
            ui.allocate_ui_with_layout(vec2(w, 42.0), Layout::left_to_right(Align::Center), |ui| {
                let (lr, _) = ui.allocate_exact_size(vec2(sub_lbl_w, 52.0), Sense::hover());
                ui.painter().text(
                    lr.left_center(),
                    Align2::LEFT_CENTER,
                    crate::tr("Text size"),
                    FontId::proportional(14.5),
                    tokens.text_primary,
                );
                let mut pct = i32::from(state.settings.subtitle_scale_pct);
                let pct_text = format!("{pct}%");
                let (resp, dragging) = slim_slider(ui, &mut pct, 75..=150, &pct_text, tokens);
                *slider_is_dragging |= dragging;
                if resp.changed() {
                    state.settings.subtitle_scale_pct = pct.clamp(75, 150) as u8;
                }
            });
            hairline(ui, tokens);

            ui.allocate_ui_with_layout(vec2(w, 54.0), Layout::left_to_right(Align::Center), |ui| {
                let (lr, _) = ui.allocate_exact_size(vec2(sub_lbl_w, 54.0), Sense::hover());
                ui.painter().text(
                    lr.left_center(),
                    Align2::LEFT_CENTER,
                    "Text colour",
                    FontId::proportional(14.5),
                    tokens.text_primary,
                );
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 12.0;
                    for (name, hex_val, col) in SUB_COLOR_SWATCHES {
                        let active = state.settings.subtitle_color.eq_ignore_ascii_case(hex_val);
                        let (r, resp) = ui.allocate_exact_size(vec2(28.0, 28.0), Sense::click());
                        let resp = resp
                            .on_hover_cursor(CursorIcon::PointingHand)
                            .on_hover_text(*name);
                        ui.painter().circle_filled(r.center(), 11.5, *col);
                        if active {
                            ui.painter().circle_stroke(
                                r.center(),
                                13.5,
                                Stroke::new(2.0, tokens.accent),
                            );
                        } else if resp.hovered() {
                            ui.painter().circle_stroke(
                                r.center(),
                                13.5,
                                Stroke::new(1.2, tokens.text_secondary),
                            );
                        }
                        if resp.clicked() {
                            state.settings.subtitle_color = (*hex_val).to_string();
                        }
                    }
                });
            });
            hairline(ui, tokens);

            let backdrops = [
                ("semi", "Semi-transparent"),
                ("transparent", "Transparent"),
                ("opaque", "Opaque"),
            ];
            let b_labels: Vec<&str> = backdrops.iter().map(|(_, l)| *l).collect();
            let b_idx = backdrops
                .iter()
                .position(|(k, _)| *k == state.settings.subtitle_backdrop)
                .unwrap_or(0);
            if let Some(i) = flat_select_row(
                ui,
                tokens,
                Id::unique("set_sub_backdrop"),
                "Backdrop",
                b_labels[b_idx],
                &b_labels,
            ) {
                state.settings.subtitle_backdrop = backdrops[i].0.to_string();
            }
            hairline(ui, tokens);

            ui.add_space(10.0);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let font = FontId::new(13.5, FontFamily::Proportional);
                let (r, resp) = ui.allocate_exact_size(vec2(52.0, 26.0), Sense::click());
                if resp.hovered() {
                    ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                }
                let col = if resp.hovered() {
                    tokens.accent_hover
                } else {
                    tokens.text_primary
                };
                ui.painter()
                    .text(r.center(), Align2::CENTER_CENTER, crate::tr("Reset"), font, col);
                ui.painter().hline(
                    (r.left() + 6.0)..=(r.right() - 6.0),
                    r.bottom() - 3.0,
                    Stroke::new(1.5, tokens.accent),
                );
                if resp.clicked() {
                    state.settings.subtitle_font = "Inter".to_string();
                    state.settings.subtitle_scale_pct = 100;
                    state.settings.vlc_subtitle_gap = 16;
                    state.settings.subtitle_color = "#FFFFFF".to_string();
                    state.settings.subtitle_backdrop = "semi".to_string();
                    state.settings.subtitles_overlay = true;
                    state.settings.default_sub_lang = "eng".to_string();
                }
            });
        }
    });

    let after = (
        state.settings.vlc_subtitle_gap,
        state.settings.subtitle_font.clone(),
        state.settings.subtitle_scale_pct,
        state.settings.subtitle_color.clone(),
        state.settings.subtitle_backdrop.clone(),
        state.settings.subtitles_overlay,
        state.settings.default_sub_lang.clone(),
    );
    after != before
}


fn stream_choice<T: PartialEq + Clone>(
    ui: &mut Ui,
    id: Id,
    value: &mut T,
    options: &[(T, &str)],
) -> bool {
    let labels: Vec<_> = options.iter().map(|(_, label)| *label).collect();
    let current = options
        .iter()
        .find(|(v, _)| v == value)
        .map_or("Saved preference", |(_, label)| *label);
    if let Some(i) = cnx_select(
        ui,
        id,
        ui.available_width().min(260.),
        32.,
        current,
        &labels,
        false,
    ) {
        *value = options[i].0.clone();
        return true;
    }
    false
}

fn reset_streaming(s: &mut valor_core::settings::Settings) {
    let defaults = valor_core::settings::CastPreferences::default();
    let c = &mut s.cast;
    c.max_height = defaults.max_height;
    c.max_bitrate_mbps = defaults.max_bitrate_mbps;
    c.preferred_encoder = defaults.preferred_encoder;
    c.force_software_encode = defaults.force_software_encode;
    c.force_sdr = defaults.force_sdr;
    c.force_stereo = defaults.force_stereo;
    c.normalize_loudness = defaults.normalize_loudness;
    c.start_subtitle = defaults.start_subtitle;
    c.always_burn_subtitles = defaults.always_burn_subtitles;
    let server = &mut s.valor_share;
    let d = valor_core::settings::ValorShareSettings::default();
    server.max_stream_height = d.max_stream_height;
    server.max_stream_bitrate_mbps = d.max_stream_bitrate_mbps;
    server.stream_encoder = d.stream_encoder;
    server.stream_force_sdr = d.stream_force_sdr;
    server.stream_force_stereo = d.stream_force_stereo;
    server.stream_normalize_loudness = d.stream_normalize_loudness;
    server.stream_burn_subtitles = d.stream_burn_subtitles;
}

fn render_streaming_tab(ui: &mut Ui, state: &mut ShellState, tokens: &ShellTokens) {
    let c = &mut state.settings.cast;
    let server = &mut state.settings.valor_share;
    let heights = [
        (0, "Original"),
        (2160, "4K"),
        (1080, "1080p"),
        (720, "720p"),
        (480, "480p"),
        (360, "360p"),
    ];
    let rates = [
        (0, "Auto"),
        (20, "20 Mbps"),
        (12, "12 Mbps"),
        (8, "8 Mbps"),
        (4, "4 Mbps"),
    ];
    let mut encoders = vec![
        (String::from("auto"), "Auto"),
        ("software".into(), "CPU (x264)"),
    ];
    if cfg!(target_os = "macos") {
        encoders.push(("videotoolbox".into(), "VideoToolbox"));
    }
    let cast_count = encoders.len();
    encoders.extend([
        ("nvenc".into(), "NVENC"),
        ("qsv".into(), "QSV"),
        ("amf".into(), "AMF"),
    ]);
    if cfg!(windows) {
        encoders.push(("mf".into(), "Windows MF"));
    }
    let narrow = ui.available_width() < 620.;
    for (row, label) in [
        "Output",
        "Maximum resolution",
        "Maximum bitrate",
        "Video encoder",
        "Convert HDR to SDR",
        "Force stereo",
        "Normalize volume",
        "Subtitles",
    ]
    .iter()
    .enumerate()
    {
        if narrow && row > 0 {
            ui.label(*label);
        }
        ui.columns(if narrow { 2 } else { 3 }, |cols| {
            if !narrow {
                cols[0].allocate_ui_with_layout(
                    vec2(cols[0].available_width(), 36.),
                    Layout::left_to_right(Align::Center),
                    |ui| {
                        ui.label(RichText::new(*label).size(14.5).color(tokens.text_primary));
                    },
                );
            }
            for (index, ui) in cols.iter_mut().skip(usize::from(!narrow)).enumerate() {
                let cast = index == 0;
                let title = if cast {
                    "Cast to device"
                } else {
                    "Media server"
                };
                let id = Id::unique(("output", index, row));
                ui.allocate_ui_with_layout(
                    vec2(ui.available_width(), 36.),
                    Layout::left_to_right(Align::Center),
                    |ui| match row {
                        0 => group_heading(ui, title, tokens),
                        1 => {
                            stream_choice(
                                ui,
                                id,
                                if cast {
                                    &mut c.max_height
                                } else {
                                    &mut server.max_stream_height
                                },
                                if cast { &heights[..5] } else { &heights },
                            );
                        }
                        2 => {
                            stream_choice(
                                ui,
                                id,
                                if cast {
                                    &mut c.max_bitrate_mbps
                                } else {
                                    &mut server.max_stream_bitrate_mbps
                                },
                                &rates,
                            );
                        }
                        3 => {
                            let options = if cast && cfg!(target_os = "macos") {
                                &encoders[..cast_count]
                            } else {
                                &encoders[..]
                            };
                            if stream_choice(
                                ui,
                                id,
                                if cast {
                                    &mut c.preferred_encoder
                                } else {
                                    &mut server.stream_encoder
                                },
                                options,
                            ) && cast
                            {
                                c.force_software_encode = c.preferred_encoder == "software";
                            }
                        }
                        7 => {
                            stream_choice(
                                ui,
                                id,
                                if cast {
                                    &mut c.always_burn_subtitles
                                } else {
                                    &mut server.stream_burn_subtitles
                                },
                                &[(false, "Stream"), (true, "Burn in")],
                            );
                        }
                        _ => {
                            let flag = match (cast, row) {
                                (true, 4) => &mut c.force_sdr,
                                (false, 4) => &mut server.stream_force_sdr,
                                (true, 5) => &mut c.force_stereo,
                                (false, 5) => &mut server.stream_force_stereo,
                                (true, _) => &mut c.normalize_loudness,
                                (false, _) => &mut server.stream_normalize_loudness,
                            };
                            toggle(ui, id, flag, &format!("{title} {label}"), tokens);
                        }
                    },
                );
            }
        });
        hairline(ui, tokens);
    }
    flat_toggle_row(
        ui,
        tokens,
        Id::unique("cast_start_sub"),
        "Start casting with subtitles",
        &mut c.start_subtitle,
    );
    ui.colored_label(tokens.text_secondary,"Subtitle handling applies to selected tracks. Image subtitles require burning. Server conversion applies to transcoded HLS streams.");
    if !server.allow_transcoding || server.stream_method != "hls" {
        ui.colored_label(
            tokens.text_secondary,
            "Check the transcoding and stream method in Network to use server HLS conversion.",
        );
    }
    ui.add_space(12.);
    if outline_icon_button(ui, tokens, None, None, "Reset streaming", 148.).clicked() {
        reset_streaming(&mut state.settings);
    }
}


fn format_excluded_folder(
    excluded: &std::path::Path,
    roots: &[crate::shell_state::FolderTreeNode],
) -> String {
    for root in roots {
        if let Ok(rel) = excluded.strip_prefix(&root.path) {
            let rel_str = rel.to_string_lossy().replace('\\', "/");
            let rel_trimmed = rel_str.trim_matches('/');
            return if rel_trimmed.is_empty() {
                root.name.clone()
            } else {
                format!("{}/{}", root.name, rel_trimmed)
            };
        }
    }
    let parts: Vec<String> = excluded
        .components()
        .filter_map(|c| match c {
            std::path::Component::Normal(s) => Some(s.to_string_lossy().into_owned()),
            _ => None,
        })
        .collect();
    if parts.len() >= 2 {
        format!("{}/{}", parts[parts.len() - 2], parts[parts.len() - 1])
    } else {
        excluded.display().to_string()
    }
}

fn format_with_commas(n: usize) -> String {
    let s = n.to_string();
    let mut out = String::with_capacity(s.len() + s.len() / 3);
    for (idx, ch) in s.chars().rev().enumerate() {
        if idx > 0 && idx % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    out.chars().rev().collect()
}

fn render_library_tab(
    ui: &mut Ui,
    state: &mut ShellState,
    tokens: &ShellTokens,
    icons: &IconRegistry,
) -> Option<ShellAction> {
    let mut out = None;

    two_columns(ui, tokens, 0.57, |col, ui| {
        let full_w = ui.available_width();
        if col == 0 {
            group_heading(ui, "Watched folders", tokens);
            ui.horizontal_wrapped(|ui| {
                if solid_accent_button(ui, tokens, "+ Add folder", 120.).clicked() {
                    out = Some(ShellAction::AddFolderPicker);
                }
                if ghost_icon_link(ui, tokens, icons, "refresh", "Rescan all").clicked() {
                    out = Some(ShellAction::ScanAllFolders);
                }
            });
            ui.add_space(10.);
            if state.root_folders.is_empty() {
                ui.colored_label(
                    tokens.text_secondary,
                    "Add a folder to start scanning for media.",
                );
            }
            for folder in &state.root_folders {
                let path = &folder.path;
                let key =
                    valor_core::path_utils::normalize_path_string(&path.display().to_string());
                let count = state.folder_counts.get(&key).copied().unwrap_or_default();
                let status = state.scan_status.get(path).map(String::as_str).unwrap_or(
                    if folder.is_missing {
                        "Unavailable"
                    } else {
                        "Not scanned"
                    },
                );
                Frame::new()
                    .fill(tokens.card_fill)
                    .stroke(Stroke::new(1., tokens.card_border))
                    .corner_radius(12)
                    .inner_margin(14)
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.add(egui::Label::new(RichText::new(&folder.name).strong().size(15.)).truncate())
                            .on_hover_text(path.display().to_string());
                        ui.add_space(3.);
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 12.;
                            ui.colored_label(
                                tokens.text_secondary,
                                format!("{} items", format_with_commas(count)),
                            );
                            ui.add(
                                egui::Label::new(RichText::new(status).color(
                                    if status.starts_with("Scan failed") {
                                        tokens.danger_text
                                    } else {
                                        tokens.text_secondary
                                    },
                                ))
                                .truncate(),
                            )
                            .on_hover_text(status);
                        });
                        ui.add_space(10.);
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = vec2(10., 8.);
                            ui.spacing_mut().button_padding = vec2(9., 6.);
                            if ui
                                .add_enabled(
                                    !status.starts_with("Scanning"),
                                    egui::Button::new("Scan now"),
                                )
                                .clicked()
                            {
                                out = Some(ShellAction::ScanFolder(path.clone()));
                            }
                            if ui.button(crate::tr("Open")).clicked() {
                                out = Some(ShellAction::OpenWatchedFolder(path.clone()));
                            }
                            if ui.button("Exclude subfolder…").clicked() {
                                out = Some(ShellAction::ExcludeSubfolderInRoot(path.clone()));
                            }
                            if ui
                                .button(RichText::new(crate::tr("Remove")).color(tokens.danger_text))
                                .clicked()
                            {
                                out = Some(ShellAction::RemoveFolder(path.clone()));
                            }
                        });
                    });
                ui.add_space(8.);
            }
            hairline(ui, tokens);
            ui.add_space(12.);
            if ui.link("Open Folder Scans →").clicked() {
                out = Some(ShellAction::SelectNav(crate::shell_state::NavItem::Scans));
            }
            if ui.link("System permissions →").clicked() {
                state.settings_section = 8;
            }
            return;
        }
        ui.allocate_ui_with_layout(
            vec2(ui.available_width(), 32.0),
            Layout::left_to_right(Align::Center),
            |ui| {
                ui.label(
                    RichText::new("Excluded folders")
                        .font(crate::cnx_theme::font_outfit_semibold(19.0))
                        .color(tokens.text_primary),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let button = outline_icon_button(
                        ui,
                        tokens,
                        Some(icons),
                        None,
                        "Exclude folder…",
                        124.0,
                    );
                    if let [root] = state.root_folders.as_slice() {
                        if button.clicked() {
                            out = Some(ShellAction::ExcludeSubfolderInRoot(root.path.clone()));
                        }
                    } else {
                        egui::Popup::menu(&button)
                            .frame(if crate::more::netflix(ui.ctx()) {
                                crate::more::menu_frame(ui.ctx())
                            } else {
                                egui::Frame::popup(ui.style())
                                    .fill(tokens.card_fill)
                                    .corner_radius(5)
                            })
                            .show(|ui| {
                                ui.set_width(220.);
                                ui.label(if state.root_folders.is_empty() {
                                    "Add a library folder first."
                                } else {
                                    "Choose a parent folder"
                                });
                                egui::ScrollArea::vertical()
                                    .max_height(288.)
                                    .show(ui, |ui| {
                                        for root in &state.root_folders {
                                            if crate::ui_kit::menu_action(
                                                ui,
                                                "folder",
                                                &root.path.display().to_string(),
                                                tokens.text_primary,
                                                tokens.hover_fill,
                                                None,
                                            ) {
                                                out = Some(ShellAction::ExcludeSubfolderInRoot(
                                                    root.path.clone(),
                                                ));
                                                ui.close();
                                            }
                                        }
                                    });
                            });
                    }
                });
            },
        );
        ui.add_space(6.0);

        if state.excluded_paths.is_empty() {
            ui.add_space(8.0);
            ui.label(
                RichText::new("No folders excluded")
                    .size(13.5)
                    .color(tokens.text_secondary),
            );
        } else {
            for excluded in &state.excluded_paths {
                let ex_path = excluded.display().to_string();
                let short_label = format_excluded_folder(excluded, &state.root_folders);
                ui.allocate_ui_with_layout(
                    vec2(full_w, 48.0),
                    Layout::left_to_right(Align::Center),
                    |ui| {
                        let (ir, _) = ui.allocate_exact_size(vec2(20.0, 20.0), Sense::hover());
                        icons.paint_icon(ui, "folder", ir, tokens.text_secondary);
                        ui.add_space(10.0);
                        ui.add_sized(
                            vec2((full_w - 130.).max(50.), 30.),
                            egui::Label::new(&short_label).truncate(),
                        )
                        .on_hover_text(&ex_path);
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let (rr, rresp) =
                                ui.allocate_exact_size(vec2(72.0, 30.0), Sense::click());
                            if rresp.has_focus() {
                                paint_focus_ring(ui, rr, 6, tokens.accent);
                            }
                            if rresp.hovered() {
                                ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                                ui.painter().rect_filled(rr, 6, tokens.hover_fill);
                            }
                            ui.painter().text(
                                rr.center(),
                                Align2::CENTER_CENTER,
                                "Restore",
                                FontId::proportional(13.5),
                                tokens.text_primary,
                            );
                            if rresp.clicked() {
                                out = Some(ShellAction::IncludeSubfolder(excluded.clone()));
                            }
                        });
                    },
                );
                hairline(ui, tokens);
            }
        }
    });
    out
}


fn any_api_checking(state: &ShellState) -> bool {
    state.api_connection_checking.iter().any(|id| state.can_check_integration(id))
}

impl IntegrationDialogKind {
    fn service(self) -> &'static str {
        match self {
            Self::Tmdb => "tmdb",
            Self::Omdb => "omdb",
            Self::Trakt => "trakt",
            Self::Discord => "discord",
            Self::OpenSubtitles => "opensubtitles",
        }
    }
}

fn integration_status_visual(
    state: &ShellState,
    service_id: &str,
    tokens: &ShellTokens,
) -> (Color32, &'static str) {
    if !state.integration_configured(service_id) {
        return (tokens.text_secondary, "Not connected");
    }
    if !state.can_check_integration(service_id) {
        let label = match service_id {
            "trakt" => "Scrobbling off",
            "opensubtitles" => "Auto-download off",
            _ => "Disabled",
        };
        return (tokens.text_secondary, label);
    }
    if state.api_connection_checking.contains(service_id) {
        return (tokens.text_secondary, "Checking…");
    }
    match state.api_connection_status.get(service_id) {
        Some(crate::shell::ApiConnectionStatus::Active) => {
            (Color32::from_rgb(34, 197, 94), "Connected")
        }
        Some(crate::shell::ApiConnectionStatus::Invalid(_)) => {
            (Color32::from_rgb(248, 113, 113), "Check failed")
        }
        Some(crate::shell::ApiConnectionStatus::Unreachable(_)) => {
            (Color32::from_rgb(251, 191, 36), "Unreachable")
        }
        None => (tokens.text_secondary, "Not checked"),
    }
}

fn integration_row(
    ui: &mut Ui,
    tokens: &ShellTokens,
    icons: &IconRegistry,
    (icon, name): (&str, &str),
    (color, status): (Color32, &str),
    configurable: bool,
    controls: impl FnOnce(&mut Ui),
) -> bool {
    let width = ui.available_width();
    let controls_width = 90.;
    let compact = width < controls_width + 176.;
    let mut clicked = false;
    let heading = |ui: &mut Ui, width: f32| {
        let (r, hit) = ui.allocate_exact_size(vec2(width, 50.), Sense::click());
        hit.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name));
        if hit.has_focus() {
            paint_focus_ring(ui, r, 6, tokens.accent);
        }
        let center = r.left_center();
        icons.paint_icon(ui, icon, Rect::from_center_size(center + vec2(14., 0.), vec2(22., 22.)), tokens.text_primary);
        let inline = width >= 288.;
        let dot = center + if inline { vec2(width - 130., 0.) } else { vec2(42., 11.) };
        ui.painter().text(center + vec2(38., if inline { 0. } else { -10. }), Align2::LEFT_CENTER, name,
            crate::cnx_theme::font_outfit_semibold(15.), tokens.text_primary);
        ui.painter().circle_filled(dot, 3.5, color);
        ui.painter().text(dot + vec2(10., 0.), Align2::LEFT_CENTER, status,
            FontId::proportional(12.5), tokens.text_secondary);
        let hit = hit.on_hover_cursor(CursorIcon::PointingHand);
        if configurable {
            hit.on_hover_text(format!("Configure {name}")).clicked()
        } else {
            hit.clicked()
        }
    };
    ui.push_id(name, |ui| {
        if compact {
            clicked = heading(ui, width);
            ui.horizontal(|ui| { controls(ui); });
            ui.add_space(8.);
        } else {
            ui.allocate_ui_with_layout(vec2(width, 64.), Layout::left_to_right(Align::Center), |ui| {
                clicked = heading(ui, width - controls_width - 12.);
                ui.with_layout(Layout::right_to_left(Align::Center), controls);
            });
        }
    });
    clicked
}

fn plugin_settings(ui: &mut Ui, state: &mut ShellState, tokens: &ShellTokens) {
    group_heading(ui, "Plugins", tokens);
    ui.horizontal_wrapped(|ui| {
        let add = solid_accent_button(ui, tokens, "Add plugin", 112.);
        add.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Add plugin"));
        if add.clicked() {
            state.request_plugin = true;
        }
        for (name, detected) in ["Speech recognition", "Translation"].into_iter().zip(state.subtitle_plugins) {
            let status = if detected { "Detected" } else { "Not installed" };
            ui.colored_label(if detected { tokens.text_primary } else { tokens.text_secondary }, format!("{name} · {status}"));
        }
    });
    ui.add_space(6.);
    ui.colored_label(tokens.text_secondary, "Choose valor-subtitles-asr, valor-subtitles-translate or a JSON language pack. Subtitle models are installed separately.");
    if !crate::skins::vlc::languages::external_names().is_empty() && state.settings.skin_id != "vlc" {
        ui.checkbox(&mut state.settings.vlc_load_addons, "Load language packs on startup");
    }
    ui.add_space(12.);
    hairline(ui, tokens);
    ui.add_space(12.);
}

fn render_integrations_tab(
    ui: &mut Ui,
    state: &mut ShellState,
    tokens: &ShellTokens,
    icons: &IconRegistry,
    integration_dialog: &mut Option<IntegrationDialogKind>,
    out_action: &mut ShellAction,
) {
    use IntegrationDialogKind::*;
    plugin_settings(ui, state, tokens);
    two_columns(ui, tokens, 0.5, |col, ui| {
        let title = if col == 0 { "Metadata & activity" } else { "Subtitles & timestamps" };
        ui.label(RichText::new(crate::tr(title)).font(crate::cnx_theme::font_outfit_semibold(17.5)).color(tokens.text_primary));
        ui.add_space(6.);
        let services: &[_] = if col == 0 {
            &[(Tmdb, "settings.tmdb", "TMDB"), (Omdb, "settings.omdb", "OMDb"),
              (Trakt, "settings.trakt", "Trakt"), (Discord, "settings.discord", "Discord")]
        } else {
            &[(OpenSubtitles, "settings.opensubtitles", "OpenSubtitles")]
        };
        for (index, &(kind, icon, name)) in services.iter().enumerate() {
            if index > 0 { hairline(ui, tokens); }
            let id = kind.service();
            let configured = state.integration_configured(id);
            let status = integration_status_visual(state, id, tokens);
            let mut edit = false;
            let row = integration_row(ui, tokens, icons, (icon, name), status,
                true, |ui| {
                    if configured {
                        let settings = &mut state.settings;
                        let (enabled, label) = match kind {
                            Tmdb => (&mut settings.tmdb_enabled, "TMDB metadata"),
                            Omdb => (&mut settings.omdb_enabled, "OMDb ratings"),
                            Trakt => (&mut settings.trakt_scrobble, "Trakt scrobbling"),
                            Discord => (&mut settings.discord_rpc_enabled, "Share Discord activity"),
                            OpenSubtitles => (&mut settings.opensubtitles_auto_download, "Auto-download subtitles"),
                        };
                        toggle(ui, Id::unique(id), enabled, label, tokens).on_hover_text(label);
                    } else {
                        edit = outline_icon_button(ui, tokens, None, None, "Connect", 88.).clicked();
                    }
                });
            if row || edit { *integration_dialog = Some(kind); }
        }
        if col == 1 {
            for (id, icon, name) in [
                ("introdb", "settings.introdb", "IntroDB"),
                ("theintrodb", "settings.theintrodb", "TheIntroDB"),
            ] {
                hairline(ui, tokens);
                let status = integration_status_visual(state, id, tokens);
                let enabled = if id == "introdb" {
                    &mut state.settings.introdb_enabled
                } else {
                    &mut state.settings.theintrodb_enabled
                };
                if integration_row(ui, tokens, icons, (icon, name), status, false, |ui| {
                    toggle(ui, Id::unique(id), enabled, name, tokens);
                }) {
                    *enabled = !*enabled;
                }
            }
            hairline(ui, tokens);
            let enabled = &mut state.settings.audio_lyrics;
            let color = tokens.text_secondary;
            if integration_row(ui, tokens, icons, ("transport.audio", "Player lyrics"),
                (color, if *enabled { "Local files" } else { "Disabled" }), false, |ui| {
                    toggle(ui, Id::unique("player_lyrics"), enabled, "Player lyrics", tokens);
                }) {
                *enabled = !*enabled;
            }
        }
    });

    ui.add_space(16.0);
    hairline(ui, tokens);
    ui.add_space(12.0);

    let mut any_enabled = false;
    for (id, label) in [
        ("tmdb", "TMDB"),
        ("omdb", "OMDb"),
        ("trakt", "Trakt"),
        ("discord", "Discord"),
        ("opensubtitles", "OpenSubtitles"),
        ("introdb", "IntroDB"),
        ("theintrodb", "TheIntroDB"),
    ] {
        use crate::shell::ApiConnectionStatus::{Invalid, Unreachable};
        if !state.can_check_integration(id) { continue; }
        any_enabled = true;
        if let Some(Invalid(reason) | Unreachable(reason)) = state.api_connection_status.get(id) {
            if !state.api_connection_checking.contains(id) {
                ui.colored_label(tokens.danger_text, format!("{label} · {reason}"));
            }
        }
    }
    let checking = any_api_checking(state);
    if checking {
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(100));
    }
    ui.allocate_ui_with_layout(
        vec2(ui.available_width(), 44.0),
        Layout::left_to_right(Align::Center),
        |ui| {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let lbl = if checking {
                    "Checking…"
                } else {
                    "Check connections"
                };
                ui.add_enabled_ui(any_enabled && !checking, |ui| {
                    if outline_icon_button(ui, tokens, Some(icons), None, lbl, 148.0).clicked() {
                        *out_action = ShellAction::CheckAllApiConnections;
                    }
                });
            });
        },
    );
}


fn render_theme_preview_grid(
    ui: &mut Ui,
    selected_id: &str,
    tokens: &ShellTokens,
) -> Option<String> {
    let mut picked = None;
    let avail_w = ui.available_width().max(240.0);
    let cols = if avail_w >= 640.0 { 4 } else { 2 };
    let gap = 14.0_f32;
    let card_w = ((avail_w - gap * (cols as f32 - 1.0)) / cols as f32).floor();
    let card_h = (card_w * 0.46).clamp(84.0, 110.0);

    for (row_idx, chunk) in SETTINGS_THEMES.chunks(cols).enumerate() {
        if row_idx > 0 {
            ui.add_space(12.0);
        }
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            for theme in chunk {
                let active = selected_id == theme.id;
                ui.vertical(|ui| {
                    ui.set_width(card_w);
                    let (rect, resp) = ui.allocate_exact_size(vec2(card_w, card_h), Sense::click());
                    if resp.hovered() {
                        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                    }
                    paint_mini_player_card(ui, rect, theme, active, resp.hovered(), tokens);
                    resp.widget_info(|| {
                        egui::WidgetInfo::labeled(egui::Role::Button, true, theme.name)
                    });
                    if resp.has_focus() {
                        paint_focus_ring(ui, rect, 10, tokens.accent);
                    }
                    ui.add_space(6.0);
                    ui.allocate_ui_with_layout(
                        vec2(card_w, 20.0),
                        Layout::centered_and_justified(egui::Direction::LeftToRight),
                        |ui| {
                            ui.label(RichText::new(theme.name).size(13.5).strong().color(
                                if active {
                                    tokens.text_primary
                                } else {
                                    tokens.text_secondary
                                },
                            ));
                        },
                    );
                    if resp.clicked() {
                        picked = Some(theme.id.to_string());
                    }
                });
            }
        });
    }
    picked
}

fn paint_mini_player_card(
    ui: &Ui,
    rect: Rect,
    theme: &ThemeOption,
    active: bool,
    hovered: bool,
    tokens: &ShellTokens,
) {
    let p = ui.painter();
    let (bg_base, wave_hi, wave_lo) = match theme.id {
        "netflix" => (
            Color32::from_rgb(16, 4, 6),
            Color32::from_rgb(205, 18, 28),
            Color32::from_rgb(76, 8, 12),
        ),
        "oled-black" => (Color32::BLACK, Color32::from_rgb(8, 8, 10), Color32::BLACK),
        "tissuepaper" => (theme.bg, theme.accent, theme.accent.gamma_multiply(0.25)),
        "vlc" => (
            Color32::from_rgb(38, 18, 4),
            Color32::from_rgb(245, 130, 12),
            Color32::from_rgb(112, 42, 6),
        ),
        _ => (
            Color32::from_rgb(18, 8, 44),
            Color32::from_rgb(120, 42, 224),
            Color32::from_rgb(44, 16, 118),
        ),
    };

    let clipped = p.with_clip_rect(rect);
    clipped.rect_filled(rect, CornerRadius::same(12), bg_base);

    if theme.id != "oled-black" {
        let mut mesh = Mesh::default();
        let steps = 20usize;
        for i in 0..=steps {
            let t = i as f32 / steps as f32;
            let x = egui::lerp(rect.left()..=rect.right(), t);
            let wave_y = rect.center().y - (t * 4.5).sin() * rect.height() * 0.16;
            mesh.colored_vertex(pos2(x, wave_y - 18.0), wave_lo.gamma_multiply(0.0));
            mesh.colored_vertex(pos2(x, wave_y + 12.0), wave_hi.gamma_multiply(0.88));
            mesh.colored_vertex(pos2(x, rect.bottom() - 18.0), wave_lo.gamma_multiply(0.25));
            if i > 0 {
                let b = (i - 1) as u32 * 3;
                let c = i as u32 * 3;
                mesh.add_triangle(b, b + 1, c);
                mesh.add_triangle(b + 1, c, c + 1);
                mesh.add_triangle(b + 1, b + 2, c + 1);
                mesh.add_triangle(b + 2, c + 1, c + 2);
            }
        }
        clipped.add(mesh);
    }

    let top_y = rect.top() + 14.0;
    clipped.text(
        pos2(rect.left() + 12.0, top_y),
        Align2::LEFT_CENTER,
        "Valor",
        FontId::proportional(10.5),
        Color32::WHITE,
    );
    clipped.text(
        pos2(rect.right() - 12.0, top_y),
        Align2::RIGHT_CENTER,
        "–   □   ×",
        FontId::proportional(10.0),
        Color32::from_white_alpha(200),
    );

    let bar_y = rect.bottom() - 26.0;
    let bar_l = rect.left() + 10.0;
    let bar_r = rect.right() - 10.0;
    let knob_x = egui::lerp(bar_l..=bar_r, 0.44);
    clipped.line_segment(
        [pos2(bar_l, bar_y), pos2(bar_r, bar_y)],
        Stroke::new(2.0, Color32::from_white_alpha(70)),
    );
    clipped.line_segment(
        [pos2(bar_l, bar_y), pos2(knob_x, bar_y)],
        Stroke::new(2.2, tokens.accent),
    );
    clipped.circle_filled(pos2(knob_x, bar_y), 3.2, Color32::WHITE);

    let bot_y = rect.bottom() - 12.0;
    clipped.text(
        pos2(bar_l, bot_y),
        Align2::LEFT_CENTER,
        "||   24:17 / 56:42",
        FontId::proportional(8.8),
        Color32::from_white_alpha(210),
    );
    clipped.text(
        pos2(bar_r, bot_y),
        Align2::RIGHT_CENTER,
        "CC   ♪   ⛶",
        FontId::proportional(9.0),
        Color32::from_white_alpha(200),
    );

    let border = if active {
        Stroke::new(2.0, tokens.accent)
    } else if hovered {
        Stroke::new(1.2, tokens.text_secondary)
    } else {
        Stroke::new(1.0, tokens.card_border)
    };
    p.rect_stroke(rect, CornerRadius::same(12), border, StrokeKind::Inside);
}

fn software_update_row(ui: &mut Ui, tokens: &ShellTokens, status: Option<&str>) -> Response {
    let action = if status.is_some() {
        "View update"
    } else {
        "Check for updates"
    };
    ui.allocate_ui_with_layout(
        vec2(ui.available_width(), 50.),
        Layout::right_to_left(Align::Center),
        |ui| {
            let button = outline_icon_button(ui, tokens, None, None, action, 144.);
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                let label = RichText::new(status.unwrap_or("Software updates"))
                    .size(14.5)
                    .color(tokens.text_primary);
                ui.add(egui::Label::new(label).wrap());
            });
            button
        },
    )
    .inner
}

fn render_general_tab(
    ui: &mut Ui,
    state: &mut ShellState,
    tokens: &ShellTokens,
    icons: &IconRegistry,
    confirm_dialog: &mut Option<ConfirmDialogKind>,
) -> Option<ShellAction> {
    let mut out_action = None;
    two_columns(ui, tokens, 0.5, |col_idx, ui| match col_idx {
        0 => {
            group_heading(ui, "Appearance", tokens);
            let languages = crate::skins::vlc::languages::names();
            let choices = languages.iter().map(String::as_str).collect::<Vec<_>>();
            if let Some(index) = flat_select_row(
                ui, tokens, Id::unique("interface_language"), "Interface language",
                &state.settings.vlc_language, &choices,
            ) {
                state.settings.vlc_language.clone_from(&languages[index]);
                crate::skins::vlc::languages::select(&languages[index]);
                ui.ctx().request_repaint();
            }
            out_action = appearance_with_icons(ui, state, tokens, Some(icons));

            ui.add_space(16.0);
            ui.allocate_ui_with_layout(
                vec2(ui.available_width(), 40.0),
                Layout::left_to_right(Align::Center),
                |ui| {
                    ui.label(
                        RichText::new(crate::tr("Text size"))
                            .size(14.5)
                            .color(tokens.text_primary),
                    );
                    ui.add_space(28.0);
                    let vals = [120u8, 110, 100, 90];
                    let labels = [
                        "Extra Large (120%)",
                        "Large (110%)",
                        "Medium (Recommended)",
                        "Small (90%)",
                    ];
                    let idx = vals
                        .iter()
                        .position(|v| *v == state.settings.text_scale_pct)
                        .unwrap_or(2);
                    if let Some(i) = cnx_select(
                        ui,
                        Id::unique("set_interface_text_size"),
                        ui.available_width().clamp(210.0, 290.0),
                        34.0,
                        labels[idx],
                        &labels,
                        false,
                    ) {
                        state.settings.text_scale_pct = vals[i];
                    }
                },
            );
        }
        _ => {
            ui.spacing_mut().item_spacing.x = 8.;
            group_heading(ui, "Privacy", tokens);
            flat_toggle_row(
                ui,
                tokens,
                Id::unique("keep_history"),
                "Keep watch history",
                &mut state.settings.keep_watch_history,
            );
            hairline(ui, tokens);
            flat_toggle_row(
                ui,
                tokens,
                Id::unique("save_progress"),
                "Save playback progress",
                &mut state.settings.save_playback_progress,
            );
            ui.label(
                RichText::new(
                    "Changes apply to future local saves. Existing records stay on this device.",
                )
                .size(12.5)
                .color(tokens.text_secondary),
            );
            ui.add_space(8.);
            ui.horizontal_wrapped(|ui| {
                if outline_icon_button(ui, tokens, None, None, "Clear history", 118.).clicked() {
                    *confirm_dialog = Some(ConfirmDialogKind::ClearWatchHistory);
                }
                if outline_icon_button(ui, tokens, None, None, "Reset progress", 132.).clicked() {
                    *confirm_dialog = Some(ConfirmDialogKind::ClearResumePositions);
                }
            });

            #[cfg(windows)]
            {
                hairline(ui, tokens);
                ui.add_space(8.0);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    if outline_icon_button(ui, tokens, Some(icons), None, "Repair Open With", 132.0)
                        .clicked()
                    {
                        out_action = Some(ShellAction::RegisterFileAssociations);
                    }
                    if outline_icon_button(ui, tokens, Some(icons), None, "Default Apps…", 120.0)
                        .clicked()
                    {
                        out_action = Some(ShellAction::OpenDefaultAppsSettings);
                    }
                });
            }
            ui.add_space(16.);
            group_heading(ui, "About Valor", tokens);
            if outline_icon_button(ui, tokens, Some(icons), None, "Suggest a feature", 156.).clicked() {
                state.request_idea = true;
            }
            let w = ui.available_width();
            ui.allocate_ui_with_layout(vec2(w, 42.0), Layout::left_to_right(Align::Center), |ui| {
                let (ir, _) = ui.allocate_exact_size(vec2(18.0, 18.0), Sense::hover());
                icons.paint_icon(ui, "info", ir, tokens.text_secondary);
                ui.add_space(6.0);
                ui.label(
                    RichText::new(format!("Version {}", env!("CARGO_PKG_VERSION")))
                        .size(14.5)
                        .color(tokens.text_primary),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if outline_icon_button(ui, tokens, Some(icons), None, "Reset defaults", 112.0)
                        .clicked()
                    {
                        *confirm_dialog = Some(ConfirmDialogKind::ResetDefaults);
                    }
                });
            });
            hairline(ui, tokens);
            flat_toggle_row(
                ui,
                tokens,
                Id::unique("settings_auto_update_enabled"),
                "Check for updates automatically",
                &mut state.settings.auto_update_enabled,
            );
            hairline(ui, tokens);
            if software_update_row(ui, tokens, state.update_label.as_deref()).clicked() {
                state.update_check_requested = state.update_label.is_none();
                state.update_open = true;
                ui.ctx().request_repaint();
            }
            hairline(ui, tokens);
            let whats_new_id = Id::unique("settings_whats_new_open");
            let mut whats_new_open = ui
                .ctx()
                .data(|d| d.get_temp::<bool>(whats_new_id).unwrap_or(false));
            let (wn_r, wn_resp) = ui.allocate_exact_size(vec2(w, 42.0), Sense::click());
            if wn_resp.has_focus() {
                paint_focus_ring(ui, wn_r, 8, tokens.accent);
            }
            if wn_resp.hovered() {
                ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                ui.painter()
                    .rect_filled(wn_r, CornerRadius::same(8), tokens.hover_fill);
            }
            let wn_ir =
                Rect::from_center_size(pos2(wn_r.left() + 10.0, wn_r.center().y), vec2(16.0, 16.0));
            icons.paint_icon(ui, "info", wn_ir, tokens.accent);
            ui.painter().text(
                pos2(wn_r.left() + 30.0, wn_r.center().y),
                Align2::LEFT_CENTER,
                "What's new in this version",
                FontId::proportional(14.5),
                tokens.text_primary,
            );
            let ver_tag = format!("v{}", env!("CARGO_PKG_VERSION"));
            let ver_font = FontId::proportional(11.0);
            let ver_galley = ui.painter().layout_no_wrap(
                ver_tag.clone(),
                ver_font.clone(),
                Color32::from_rgb(255, 118, 126),
            );
            let pill_w = ver_galley.size().x + 14.0;
            let pill_r = Rect::from_center_size(
                pos2(wn_r.right() - 26.0 - pill_w * 0.5, wn_r.center().y),
                vec2(pill_w, 20.0),
            );
            ui.painter().rect_filled(
                pill_r,
                CornerRadius::same(10),
                Color32::from_rgba_unmultiplied(229, 9, 20, 38),
            );
            ui.painter().rect_stroke(
                pill_r,
                CornerRadius::same(10),
                Stroke::new(1.0, Color32::from_rgba_unmultiplied(229, 9, 20, 95)),
                StrokeKind::Inside,
            );
            ui.painter().text(
                pill_r.center(),
                Align2::CENTER_CENTER,
                ver_tag,
                ver_font,
                Color32::from_rgb(255, 132, 138),
            );
            ui.painter().text(
                pos2(wn_r.right() - 10.0, wn_r.center().y),
                Align2::RIGHT_CENTER,
                "›",
                FontId::proportional(18.0),
                tokens.text_secondary,
            );
            if wn_resp.clicked() {
                whats_new_open = true;
                ui.ctx().data_mut(|d| d.insert_temp(whats_new_id, true));
            }
            if whats_new_open {
                let mut close = false;
                let bounds = ui.ctx().content_rect();
                let modal = crate::skin_layout::for_skin(&state.settings.skin_id).modals
                    .release_notes(tokens.content_surface, tokens.divider_strong)
                    .show(ui.ctx(), |ui| {
                        ui.set_width((bounds.width()-80.).clamp(240.,620.));
                        ui.horizontal(|ui| {
                            group_heading(ui,"What’s new in Valor",tokens);
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                close = ui.button("×").on_hover_text("Dismiss").clicked();
                            });
                        });
                        ui.colored_label(tokens.text_secondary, concat!("Version ", env!("CARGO_PKG_VERSION"), "   ·   December 31, 2026"));
                        ui.add_space(14.);
                        egui::ScrollArea::vertical().max_height((bounds.height()-210.).max(80.)).show(ui, |ui| {
                            Frame::new().fill(tokens.card_fill).inner_margin(16).corner_radius(8).show(ui, |ui| {
                                ui.colored_label(tokens.accent, RichText::new("NEW").strong());
                                group_heading(ui,"VLC skin and playback controls",tokens);
                                ui.label("Use the VLC skin for compact settings, in-player controls and picture-in-picture playback.");
                                ui.add_space(8.);
                                if ui.link("Explore Playback →").clicked() {
                                    state.settings_section = 0;
                                    close = true;
                                }
                            });
                            for (kind,detail) in [
                                ("Improved", "Match the full title and release year to avoid picking the wrong remake."),
                                ("Improved", "Choose a source when several links point to the same video."),
                                ("New", "Compare Adaptive and Conservative in the downloader tester."),
                                ("Fixed", "Playback can fall back to a memory cache when disk space runs low."),
                            ] {
                                ui.add_space(10.);
                                ui.label(RichText::new(kind).strong().color(tokens.text_primary));
                                ui.label(RichText::new(detail).color(tokens.text_secondary));
                                ui.add_space(6.);
                                hairline(ui,tokens);
                            }
                        });
                        ui.add_space(12.);
                        ui.horizontal(|ui| {
                            ui.hyperlink_to("View all releases ↗","https://github.com/harsheye/valor/releases");
                            ui.with_layout(Layout::right_to_left(Align::Center),|ui| {
                                close |= solid_accent_button(ui,tokens,"Got it",90.).clicked();
                            });
                        });
                    });
                if close || modal.should_close() {
                    ui.ctx().data_mut(|d| d.insert_temp(whats_new_id, false));
                }
            }
            hairline(ui, tokens);
            let (tour_r, tour_resp) = ui.allocate_exact_size(vec2(w, 42.0), Sense::click());
            if tour_resp.has_focus() {
                paint_focus_ring(ui, tour_r, 8, tokens.accent);
            }
            if tour_resp.hovered() {
                ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                ui.painter()
                    .rect_filled(tour_r, CornerRadius::same(8), tokens.hover_fill);
            }
            let play_r = Rect::from_center_size(
                pos2(tour_r.left() + 10.0, tour_r.center().y),
                vec2(16.0, 16.0),
            );
            icons.paint_icon(ui, "settings.playback", play_r, tokens.text_secondary);
            ui.painter().text(
                pos2(tour_r.left() + 30.0, tour_r.center().y),
                Align2::LEFT_CENTER,
                "Replay tour",
                FontId::proportional(14.5),
                tokens.text_primary,
            );
            let chev_r = Rect::from_center_size(
                pos2(tour_r.right() - 12.0, tour_r.center().y),
                vec2(16.0, 16.0),
            );
            icons.paint_icon(ui, "chevron-right", chev_r, tokens.text_secondary);
            if tour_resp.clicked() {
                state.leave_settings();
                state.tour.start();
            }

            {
                hairline(ui, tokens);
                ui.add_space(8.0);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if outline_icon_button(ui, tokens, Some(icons), None, "Quit Valor", 96.0)
                        .clicked()
                    {
                        out_action = Some(ShellAction::QuitApplication);
                    }
                });
            }
        }
    });

    out_action
}


fn render_permissions_tab(
    ui: &mut Ui,
    state: &mut ShellState,
    tokens: &ShellTokens,
    icons: &IconRegistry,
    action: &mut ShellAction,
) {
    two_columns(ui, tokens, 0.5, |col_idx, ui| match col_idx {
        0 => {
            group_heading(ui, "Local network", tokens);

            ui.add_space(4.0);

            let receivers = state
                .cast_devices
                .iter()
                .filter(|d| d.protocol != valor_cast::CastProtocol::WebReceiver)
                .count();
            let scanning = state.network_scanning_lan || state.cast_snapshot.scanning;
            let discovery_text = if scanning {
                "Scanning…"
            } else if state.lan_access_error.is_some() {
                "Scan failed"
            } else {
                "Idle"
            };
            let casting_text = if state.cast_snapshot.device.is_some() {
                "Connected"
            } else if scanning {
                "Scanning…"
            } else if receivers > 0 {
                "Device found"
            } else {
                "No devices detected"
            };

            let w = ui.available_width();
            for (icon, label, val) in [
                ("settings.signal", "Discovery", discovery_text),
                ("cast", "Casting", casting_text),
            ] {
                ui.allocate_ui_with_layout(
                    vec2(w, 42.0),
                    Layout::left_to_right(Align::Center),
                    |ui| {
                        let (ir, _) = ui.allocate_exact_size(vec2(18.0, 18.0), Sense::hover());
                        icons.paint_icon(ui, icon, ir, tokens.text_primary);
                        ui.add_space(8.0);
                        ui.label(RichText::new(crate::tr(label)).size(14.5).color(tokens.text_primary));
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if val == "Connected" {
                                let (cr, _) =
                                    ui.allocate_exact_size(vec2(14.0, 14.0), Sense::hover());
                                icons.paint_icon(ui, "check", cr, tokens.text_primary);
                                ui.add_space(4.0);
                            }
                            ui.label(RichText::new(val).size(13.5).color(tokens.text_primary));
                        });
                    },
                );
                hairline(ui, tokens);
            }

            ui.add_space(12.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 18.0;
                if solid_accent_button(ui, tokens, "Scan devices", 126.0).clicked() {
                    *action = ShellAction::Permission("scan");
                }
                if outline_icon_button(ui, tokens, Some(icons), None, "Local Network", 126.0)
                    .clicked()
                {
                    *action = ShellAction::Permission("network");
                }
                let (fw_r, fw_resp) = ui.allocate_exact_size(vec2(86.0, 32.0), Sense::click());
                if fw_resp.has_focus() {
                    paint_focus_ring(ui, fw_r, 6, tokens.accent);
                }
                if fw_resp.hovered() {
                    ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                }
                ui.painter().text(
                    pos2(fw_r.left(), fw_r.center().y),
                    Align2::LEFT_CENTER,
                    "Firewall",
                    FontId::proportional(14.0),
                    tokens.text_primary,
                );
                ui.painter().hline(
                    fw_r.left()..=(fw_r.left() + 50.0),
                    fw_r.center().y + 9.0,
                    Stroke::new(1.0, tokens.text_secondary),
                );
                let ext_r = Rect::from_center_size(
                    pos2(fw_r.left() + 62.0, fw_r.center().y),
                    vec2(14.0, 14.0),
                );
                icons.paint_icon(ui, "settings.external", ext_r, tokens.text_primary);
                if fw_resp.clicked() {
                    *action = ShellAction::Permission("firewall");
                }
            });

            if let Some(err) = &state.lan_access_error {
                ui.add_space(6.0);
                ui.label(RichText::new(err).size(12.5).color(tokens.danger_text));
            }
            if !state.permission_message.is_empty() {
                ui.add_space(4.0);
                ui.label(
                    RichText::new(&state.permission_message)
                        .size(12.5)
                        .color(tokens.text_secondary),
                );
            }
            #[cfg(windows)]
            {
                ui.add_space(8.0);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    if outline_icon_button(
                        ui,
                        tokens,
                        Some(icons),
                        None,
                        "Allow private LAN",
                        130.0,
                    )
                    .clicked()
                    {
                        *action = ShellAction::Permission("allow");
                    }
                    if outline_icon_button(
                        ui,
                        tokens,
                        Some(icons),
                        None,
                        "Remove Valor rules",
                        140.0,
                    )
                    .clicked()
                    {
                        *action = ShellAction::Permission("remove");
                    }
                });
            }
        }
        _ => {
            group_heading(ui, "Background & startup", tokens);
            if flat_icon_toggle_row(
                ui,
                tokens,
                icons,
                "settings.power",
                Id::unique("set_start_at_sign_in"),
                "Launch at login",
                &mut state.settings.valor_share.start_at_sign_in,
            ) {
                *action = ShellAction::SaveValorShareSettings;
            }
            hairline(ui, tokens);
            if flat_icon_toggle_row(
                ui,
                tokens,
                icons,
                "settings.layers",
                Id::unique("set_run_in_background"),
                "Run in background",
                &mut state.settings.valor_share.run_in_background,
            ) {
                *action = ShellAction::SaveValorShareSettings;
            }
            ui.add_space(16.0);

            if !state.login_status.is_empty() {
                ui.label(RichText::new(&state.login_status).size(12.5).color(tokens.text_secondary));
            }
            let btn_w = ui.available_width();
            let (btn_r, btn_resp) = ui.allocate_exact_size(vec2(btn_w, 38.0), Sense::click());
            if btn_resp.has_focus() {
                paint_focus_ring(ui, btn_r, 8, tokens.accent);
            }
            if btn_resp.hovered() {
                ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
            }
            ui.painter().rect(
                btn_r,
                CornerRadius::same(8),
                if btn_resp.hovered() {
                    tokens.hover_fill
                } else {
                    tokens.field_fill
                },
                Stroke::new(1.0, tokens.card_border),
                StrokeKind::Inside,
            );
            let gear_r = Rect::from_center_size(
                pos2(btn_r.left() + 20.0, btn_r.center().y),
                vec2(16.0, 16.0),
            );
            icons.paint_icon(ui, "settings", gear_r, tokens.text_primary);
            ui.painter().text(
                pos2(btn_r.left() + 36.0, btn_r.center().y),
                Align2::LEFT_CENTER,
                if cfg!(target_os = "macos") {
                    "Open Login Items"
                } else {
                    "Open system settings"
                },
                FontId::proportional(13.5),
                tokens.text_primary,
            );
            let ext_r = Rect::from_center_size(
                pos2(btn_r.left() + 180.0, btn_r.center().y),
                vec2(13.0, 13.0),
            );
            icons.paint_icon(ui, "settings.external", ext_r, tokens.text_primary);
            if btn_resp.clicked() {
                *action = ShellAction::Permission("startup");
            }
        }
    });

    ui.add_space(16.0);
    hairline(ui, tokens);
    ui.add_space(14.0);

    group_heading(ui, "Files & removable drives", tokens);
    ui.colored_label(tokens.text_secondary, "Your system controls access to folders and removable drives. Reconnect missing drives or allow access, then scan again.");
    ui.add_space(8.);
    ui.horizontal_wrapped(|ui| {
        if solid_accent_button(ui, tokens, "+ Add folder", 120.).clicked() {
            *action = ShellAction::AddFolderPicker;
        }
        if outline_icon_button(ui, tokens, None, None, "System permissions", 166.).clicked() {
            *action = ShellAction::Permission("files");
        }
    });
    ui.add_space(6.);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 18.;
        if ui.link("Manage in Library →").clicked() {
            state.settings_section = 5;
        }
        if ui.link("Folder Scans →").clicked() {
            *action = ShellAction::SelectNav(crate::shell_state::NavItem::Scans);
        }
    });
    ui.add_space(14.);
    hairline(ui, tokens);
    ui.add_space(10.);
    if state.root_folders.is_empty() {
        ui.colored_label(tokens.text_secondary, "No watched folders yet.");
    }
    for (index, root) in state.root_folders.iter().enumerate() {
        if index > 0 {
            ui.add_space(8.);
            hairline(ui, tokens);
            ui.add_space(8.);
        }
        let status = if root.is_missing {
            "Folder unavailable"
        } else {
            state
                .scan_status
                .get(&root.path)
                .map(String::as_str)
                .unwrap_or("Access not checked")
        };
        ui.horizontal_wrapped(|ui| {
            ui.strong(&root.name)
                .on_hover_text(root.path.display().to_string());
            ui.colored_label(tokens.text_secondary, status);
            if ui
                .add_enabled(
                    !status.starts_with("Scanning"),
                    egui::Button::new("Scan now"),
                )
                .clicked()
            {
                *action = ShellAction::ScanFolder(root.path.clone());
            }
        });
    }
    if !cfg!(target_os = "macos") {
        hairline(ui, tokens);
        let keys = ["all", "ask", "off"];
        let labels = ["All connected drives", "Ask each time", "Disabled"];
        let idx = keys
            .iter()
            .position(|k| *k == state.settings.scoped_removable_drive_access)
            .unwrap_or(0);
        if let Some(i) = flat_select_row(
            ui,
            tokens,
            Id::unique("perm_removable_drives"),
            "Removable drives",
            labels[idx],
            &labels,
        ) {
            state.settings.scoped_removable_drive_access = keys[i].into();
        }
    }
}


fn render_integration_dialog(
    ui: &mut Ui,
    state: &mut ShellState,
    tokens: &ShellTokens,
    icons: &IconRegistry,
    kind: IntegrationDialogKind,
    dialog: &mut Option<IntegrationDialogKind>,
    out_action: &mut ShellAction,
) {
    let screen = ui.ctx().content_rect();
    let modal_w = 460.0_f32.min(screen.width() - 32.0);

    let modal = crate::skin_layout::for_skin(&state.settings.skin_id).modals
        .dialog(Id::unique("settings_int_modal"), tokens)
        .show(ui.ctx(), |ui| {
            egui::ScrollArea::vertical()
                .max_height((screen.height() - 88.).max(100.))
                .show(ui, |ui| {
                    let inner_w = modal_w - 44.0;
                    ui.set_width(inner_w);
                    let title = match kind {
                        IntegrationDialogKind::Discord => "Configure Discord",
                        IntegrationDialogKind::Tmdb => "Configure TMDB",
                        IntegrationDialogKind::Omdb => "Configure OMDb",
                        IntegrationDialogKind::Trakt => "Configure Trakt.tv",
                        IntegrationDialogKind::OpenSubtitles => "Configure OpenSubtitles",
                    };
                    ui.horizontal(|ui| {
                        let title_width = (ui.available_width() - 42.).max(60.);
                        ui.add_sized(
                            vec2(title_width, 32.),
                            egui::Label::new(RichText::new(crate::tr(title))
                                .font(crate::cnx_theme::font_outfit_semibold(20.))
                                .color(tokens.text_primary)).truncate().halign(Align::Min),
                        );
                        if ui.add_sized(vec2(30., 30.), egui::Button::new(
                            RichText::new("×").size(20.).color(tokens.text_primary))
                            .fill(tokens.field_fill).corner_radius(9))
                            .on_hover_text("Close dialog").clicked() {
                            *dialog = None;
                        }
                    });
                    ui.add_space(10.);
                    hairline(ui, tokens);
                    ui.add_space(16.);

                    match kind {
                        IntegrationDialogKind::Discord => {
                            ui.label("Enter your Discord application ID to connect to the desktop client. When enabled, Valor shares only whether you’re watching video or listening to music.");
                            ui.add_space(8.);
                            styled_text_input(ui,Id::unique("discord_client_id"),&mut state.settings.discord_client_id,"Application ID",false,inner_w,tokens);
                            flat_toggle_row(ui,tokens,Id::unique("share_discord"),"Share activity",&mut state.settings.discord_rpc_enabled);
                        }
                        IntegrationDialogKind::Tmdb => {
                            ui.label(
                                RichText::new(
                                    "v3 API key or v4 Read Access Token (stored locally)",
                                )
                                .size(13.0)
                                .color(tokens.text_secondary),
                            );
                            ui.add_space(8.0);
                            styled_text_input(
                                ui,
                                Id::unique("dlg_tmdb_key"),
                                &mut state.settings.tmdb_api_key,
                                "Enter TMDB key or read token...",
                                true,
                                inner_w,
                                tokens,
                            );
                            ui.add_space(10.0);
                            flat_toggle_row(
                                ui,
                                tokens,
                                Id::unique("dlg_tmdb_on"),
                                "Enable TMDB metadata",
                                &mut state.settings.tmdb_enabled,
                            );
                        }
                        IntegrationDialogKind::Omdb => {
                            ui.label(RichText::new("API key").strong().color(tokens.text_primary));
                            ui.add_space(4.);
                            ui.colored_label(tokens.text_secondary,
                                "Optional. Valor stores this key locally to fetch IMDb ratings.");
                            ui.add_space(12.);
                            styled_text_input(
                                ui,
                                Id::unique("dlg_omdb_key"),
                                &mut state.settings.omdb_api_key,
                                "Enter OMDb API key...",
                                true,
                                inner_w,
                                tokens,
                            );
                            ui.add_space(10.);
                            flat_toggle_row(ui, tokens, Id::unique("dlg_omdb_on"),
                                "Enable OMDb ratings", &mut state.settings.omdb_enabled);
                        }
                        IntegrationDialogKind::Trakt => {
                            let connected = !state.settings.trakt_access_token.trim().is_empty();
                            styled_text_input(
                                ui,
                                Id::unique("dlg_trakt_user"),
                                &mut state.settings.trakt_username,
                                "Username (optional)",
                                false,
                                inner_w,
                                tokens,
                            );
                            ui.add_space(10.0);
                            flat_toggle_row(
                                ui,
                                tokens,
                                Id::unique("dlg_trakt_scrobble"),
                                "Scrobble watched items",
                                &mut state.settings.trakt_scrobble,
                            );
                            flat_toggle_row(
                                ui,
                                tokens,
                                Id::unique("dlg_trakt_ratings"),
                                "Sync ratings",
                                &mut state.settings.trakt_sync_ratings,
                            );
                            ui.add_space(8.0);
                            if connected {
                                if action_button(ui, "Disconnect", ButtonVariant::Danger, tokens)
                                    .clicked()
                                {
                                    *out_action = ShellAction::DisconnectTrakt;
                                }
                            } else if let Some((user_code, _, verify_url)) =
                                state.trakt_device_code.clone()
                            {
                                ui.horizontal_wrapped(|ui| {
                                    ui.spacing_mut().item_spacing.x = 6.0;
                                    ui.label(
                                        RichText::new(format!("Code {user_code}"))
                                            .size(13.0)
                                            .strong()
                                            .color(tokens.text_primary),
                                    );
                                    let (copy_r, copy_resp) =
                                        ui.allocate_exact_size(vec2(24.0, 24.0), Sense::click());
                                    if copy_resp.hovered() {
                                        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                                        ui.painter().rect_filled(copy_r, 6, tokens.hover_fill);
                                    }
                                    crate::icons::paint_asset(
                                        ui.painter(),
                                        copy_r.shrink(4.0),
                                        "clipboard",
                                        tokens.text_secondary,
                                    );
                                    if copy_resp.on_hover_text("Copy code").clicked() {
                                        ui.ctx().copy_text(user_code.clone());
                                        state.trakt_status_msg =
                                            Some(format!("Copied code {user_code}."));
                                    }
                                    ui.label(
                                        RichText::new("—").size(13.0).color(tokens.text_secondary),
                                    );
                                    let link_resp = ui
                                        .add(
                                            egui::Button::new(
                                                RichText::new(&verify_url)
                                                    .size(13.0)
                                                    .underline()
                                                    .color(tokens.text_primary),
                                            )
                                            .frame(false),
                                        )
                                        .on_hover_cursor(CursorIcon::PointingHand)
                                        .on_hover_text("Open activation page in browser");
                                    let (ext_r, ext_resp) =
                                        ui.allocate_exact_size(vec2(26.0, 26.0), Sense::click());
                                    if ext_resp.hovered() {
                                        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                                        ui.painter().rect_filled(ext_r, 6, tokens.hover_fill);
                                    }
                                    icons.paint_icon(
                                        ui,
                                        "settings.external",
                                        ext_r.shrink(5.0),
                                        tokens.accent,
                                    );
                                    let open_clicked = link_resp.clicked()
                                        || ext_resp
                                            .on_hover_text("Open Trakt activation link")
                                            .clicked();
                                    if open_clicked {
                                        ui.ctx().open_url(egui::OpenUrl::new_tab(&verify_url));
                                    }
                                });
                                ui.add_space(6.0);
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 10.0;
                                    if solid_accent_button(ui, tokens, "Verify activation", 142.0)
                                        .clicked()
                                    {
                                        *out_action = ShellAction::PollTraktDeviceToken;
                                    }
                                    if outline_icon_button(ui, tokens, None, None, crate::tr("Cancel"), 84.0)
                                        .clicked()
                                    {
                                        state.trakt_device_code = None;
                                    }
                                });
                            } else if solid_accent_button(ui, tokens, "Connect Trakt", 132.0)
                                .clicked()
                            {
                                *out_action = ShellAction::StartTraktDeviceAuth;
                            }
                            if let Some(msg) = &state.trakt_status_msg {
                                ui.add_space(6.0);
                                ui.label(
                                    RichText::new(msg.as_str())
                                        .size(12.5)
                                        .color(tokens.text_secondary),
                                );
                            }
                        }
                        IntegrationDialogKind::OpenSubtitles => {
                            ui.label(
                                RichText::new("OpenSubtitles.com REST API key (stored locally)")
                                    .size(13.0)
                                    .color(tokens.text_secondary),
                            );
                            ui.add_space(8.0);
                            styled_text_input(
                                ui,
                                Id::unique("dlg_osub_key"),
                                &mut state.settings.opensubtitles_api_key,
                                "Enter OpenSubtitles API key...",
                                true,
                                inner_w,
                                tokens,
                            );
                            ui.add_space(10.0);
                            let langs = ["English (en)", "Japanese (ja)", "Spanish (es)"];
                            let labels = ["English", "Japanese", "Spanish"];
                            let l_idx = langs
                                .iter()
                                .position(|l| *l == state.settings.opensubtitles_language)
                                .unwrap_or(0);
                            if let Some(i) = flat_select_row(
                                ui,
                                tokens,
                                Id::unique("dlg_osub_lang"),
                                "Download language",
                                labels[l_idx],
                                &labels,
                            ) {
                                state.settings.opensubtitles_language = langs[i].to_string();
                            }
                            flat_toggle_row(
                                ui,
                                tokens,
                                Id::unique("dlg_osub_auto"),
                                "Auto-download subtitles",
                                &mut state.settings.opensubtitles_auto_download,
                            );
                            flat_toggle_row(
                                ui,
                                tokens,
                                Id::unique("dlg_osub_hash"),
                                "Hash matching",
                                &mut state.settings.opensubtitles_hash_match,
                            );
                        }
                    }

                    ui.add_space(16.0);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let check = state.can_check_integration(kind.service()) && !state.api_connection_checking.contains(kind.service());
                        if check && solid_accent_button(ui, tokens, "Save & check", 128.).clicked() {
                            *out_action = ShellAction::CheckApiConnection(kind.service().into());
                            *dialog = None;
                        }
                        if outline_icon_button(ui, tokens, None, None, crate::tr("Done"), 78.).clicked() {
                            *dialog = None;
                        }
                    });
                });
        });
    if modal.should_close() {
        *dialog = None;
    }
}

fn styled_text_input(
    ui: &mut Ui,
    id: Id,
    value: &mut String,
    hint: &str,
    masked: bool,
    width: f32,
    tokens: &ShellTokens,
) {
    let gap = 4.0;
    let paste_w = 32.0;
    let buttons = if masked { 2.0 } else { 1.0 };
    let available = ui.available_width();
    let field_w = width.min((available - buttons * (paste_w + gap)).max(50.0));
    let total_w = field_w + buttons * (paste_w + gap);
    let mut paste_clicked = false;
    ui.allocate_ui_with_layout(
        vec2(total_w, MIN_HIT_TARGET),
        Layout::left_to_right(Align::Center),
        |ui| {
            ui.spacing_mut().item_spacing.x = gap;
            let reveal_id = id.with("revealed");
            let revealed = ui.data(|d| d.get_temp::<bool>(reveal_id)).unwrap_or(false);
            let border = if ui.memory(|m| m.has_focus(id)) {
                tokens.accent
            } else {
                tokens.field_border
            };
            let frame = Frame::new()
                .fill(tokens.field_fill)
                .corner_radius(8)
                .stroke(Stroke::new(1.0, border))
                .inner_margin(egui::Margin::symmetric(10, 0));
            ui.add_sized(
                vec2(field_w, MIN_HIT_TARGET),
                egui::TextEdit::singleline(value)
                    .id(id)
                    .password(masked && !revealed)
                    .frame(frame)
                    .text_color(tokens.text_primary)
                    .align(egui::Align2::LEFT_CENTER)
                    .hint_text(RichText::new(hint).color(tokens.text_secondary)),
            );
            if masked {
                let (rect, response) =
                    ui.allocate_exact_size(vec2(paste_w, MIN_HIT_TARGET), Sense::click());
                crate::icons::paint_asset(
                    ui.painter(),
                    Rect::from_center_size(rect.center(), vec2(21.0, 21.0)),
                    if revealed { "eye-slash" } else { "eye" },
                    tokens.text_secondary,
                );
                let response = response.on_hover_cursor(CursorIcon::PointingHand);
                if response
                    .on_hover_text(if revealed {
                        "Hide key"
                    } else {
                        "Show key to select and copy"
                    })
                    .clicked()
                {
                    ui.data_mut(|d| d.insert_temp(reveal_id, !revealed));
                }
            }
            let (paste_rect, paste_resp) =
                ui.allocate_exact_size(vec2(paste_w, MIN_HIT_TARGET), Sense::click());
            if paste_resp.hovered() {
                ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                ui.painter().rect_filled(
                    paste_rect,
                    CornerRadius::same(8),
                    tokens.hover_fill.gamma_multiply(0.55),
                );
            }
            let pcol = if paste_resp.hovered() {
                tokens.text_primary
            } else {
                tokens.text_secondary
            };
            crate::icons::paint_asset(
                ui.painter(),
                Rect::from_center_size(paste_rect.center(), vec2(21.0, 21.0)),
                "clipboard",
                pcol,
            );
            paste_clicked = paste_resp.clicked();
        },
    );
    if paste_clicked {
        ui.memory_mut(|m| m.request_focus(id));
        ui.ctx()
            .send_viewport_cmd(egui::ViewportCommand::RequestPaste);
    }
}

fn render_confirmation_dialog(
    ui: &mut Ui,
    state: &mut ShellState,
    tokens: &ShellTokens,
    kind: ConfirmDialogKind,
    confirm_dialog: &mut Option<ConfirmDialogKind>,
) -> Option<ShellAction> {
    let mut out = None;
    let screen = ui.ctx().content_rect();

    let (title, body, confirm_label) = match kind {
        ConfirmDialogKind::ClearWatchHistory => (
            "Clear watch history?",
            "This permanently deletes your watch history and recent sessions. Resume positions will be kept.",
            "Clear watch history",
        ),
        ConfirmDialogKind::ClearResumePositions => (
            "Clear all resume positions?",
            "This clears watch history and resets playback progress for every video.",
            "Clear resume positions",
        ),
        ConfirmDialogKind::ResetDefaults => (
            "Reset settings to defaults?",
            "All preferences will reset, including integration credentials, saved servers and sharing rules.",
            "Reset defaults",
        ),
    };

    let modal_w = 440.0_f32.min(screen.width() - 32.0);
    let modal = crate::skin_layout::for_skin(&state.settings.skin_id).modals
        .dialog(Id::unique("settings_confirm_modal"), tokens)
        .show(ui.ctx(), |ui| {
            egui::ScrollArea::vertical()
                .max_height((screen.height() - 88.).max(100.))
                .show(ui, |ui| {
                    ui.set_width(modal_w - 48.0);
                    ui.label(
                        RichText::new(crate::tr(title))
                            .size(18.0)
                            .strong()
                            .color(tokens.text_primary),
                    );
                    ui.add_space(8.0);
                    ui.label(RichText::new(body).size(13.5).color(tokens.text_secondary));
                    ui.add_space(22.0);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 10.0;
                        if action_button(ui, confirm_label, ButtonVariant::Danger, tokens).clicked()
                        {
                            match kind {
                                ConfirmDialogKind::ClearWatchHistory => {
                                    out = Some(ShellAction::ClearHistory {
                                        reset_positions: false,
                                    });
                                }
                                ConfirmDialogKind::ClearResumePositions => {
                                    out = Some(ShellAction::ClearHistory {
                                        reset_positions: true,
                                    });
                                }
                                ConfirmDialogKind::ResetDefaults => {
                                    #[cfg(target_os = "macos")]
                                    if state.settings.lastfm_linked {
                                        crate::skins::vlc::settings_pages::LastFmAction::Disconnect.request(ui.ctx());
                                    } else {
                                        crate::skins::vlc::settings_pages::LastFmAction::Cancel.request(ui.ctx());
                                    }
                                    state.settings = valor_core::settings::Settings::default();
                                }
                            }
                            *confirm_dialog = None;
                        }
                        if action_button(ui, crate::tr("Cancel"), ButtonVariant::Default, tokens).clicked() {
                            *confirm_dialog = None;
                        }
                    });
                });
        });
    if modal.should_close() {
        *confirm_dialog = None;
    }

    out
}

fn render_shortcuts_dialog(ui: &mut Ui, tokens: &ShellTokens, skin_id: &str, shortcuts_open: &mut bool) {
    let screen = ui.ctx().content_rect();
    let modal_w = 680.0_f32.min(screen.width() - 32.0);

    let modal = crate::skin_layout::for_skin(skin_id).modals
        .dialog(Id::unique("cnx_shortcuts_modal"), tokens)
        .show(ui.ctx(), |ui| {
            egui::ScrollArea::vertical()
                .max_height((screen.height() - 88.).max(100.))
                .show(ui, |ui| {
                    ui.set_width(modal_w - 48.0);
                    ui.horizontal(|ui| {
                        ui.vertical(|ui| {
                            ui.label(
                                RichText::new("Keyboard shortcuts")
                                    .size(18.0)
                                    .strong()
                                    .color(tokens.text_primary),
                            );
                            ui.add_space(2.0);
                            ui.label(
                                RichText::new("Press ? anywhere in the player to open this list.")
                                    .size(13.0)
                                    .color(tokens.text_secondary),
                            );
                        });
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if action_button(ui, crate::tr("Close"), ButtonVariant::Default, tokens).clicked()
                            {
                                *shortcuts_open = false;
                            }
                        });
                    });
                    ui.add_space(18.0);
                    ui.columns(2, |cols| {
                        shortcut_group(
                            &mut cols[0],
                            tokens,
                            "Playing",
                            &[
                                ("Play / pause", &["Space"]),
                                ("Seek", &["←", "→"]),
                                ("Slower / faster", &["[", "]"]),
                                ("Normal speed", &["="]),
                                ("Next / previous", &["N", "P"]),
                                ("Next / prev chapter", &["PgUp", "PgDn"]),
                                ("A-B loop", &["L"]),
                            ],
                        );
                        shortcut_group(
                            &mut cols[1],
                            tokens,
                            "Sound and subtitles",
                            &[
                                ("Volume", &["↑", "↓"]),
                                ("Mute / unmute", &["M"]),
                                ("Audio track", &["A", "B"]),
                                ("Subtitle track", &["J", "V"]),
                            ],
                        );
                        cols[1].add_space(14.0);
                        shortcut_group(
                            &mut cols[1],
                            tokens,
                            "Picture and window",
                            &[
                                ("Fullscreen", &["F"]),
                                ("Exit fullscreen", &["Esc"]),
                                ("Lock / unlock controls", &["W"]),
                                ("Picture-in-picture", &["Ctrl", "Shift", "P"]),
                                ("Reset view", &["R"]),
                                ("Snapshot", &["S"]),
                            ],
                        );
                    });
                });
        });
    if modal.should_close() {
        *shortcuts_open = false;
    }
}

fn shortcut_group(ui: &mut Ui, tokens: &ShellTokens, title: &str, rows: &[(&str, &[&str])]) {
    ui.label(
        RichText::new(crate::tr(title))
            .size(13.5)
            .strong()
            .color(tokens.accent),
    );
    ui.add_space(8.0);
    for &(label, keys) in rows {
        ui.horizontal(|ui| {
            ui.label(RichText::new(crate::tr(label)).size(13.0).color(tokens.text_primary));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                for &k in keys.iter().rev() {
                    Frame::new()
                        .fill(tokens.field_fill)
                        .stroke(Stroke::new(1.0, tokens.card_border))
                        .corner_radius(CornerRadius::same(6))
                        .inner_margin(egui::Margin::symmetric(8, 3))
                        .show(ui, |ui| {
                            ui.label(
                                RichText::new(k)
                                    .size(11.5)
                                    .monospace()
                                    .color(tokens.text_primary),
                            );
                        });
                }
            });
        });
        ui.add_space(6.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shell::{ShellAction, ShellRenderer};
    use crate::shell_state::NavItem;

    #[test]
    fn software_update_actions_align_to_the_trailing_edge() {
        let tokens = ShellTokens::from_skin_id("netflix");
        for width in [300., 524.] {
            for status in [
                None,
                Some("Valor v1.1.6 available"),
                Some("Valor v1.1.6 ready to install"),
            ] {
                let ctx = egui::Context::default();
                let mut out = ctx.run_ui(Default::default(), |ui| {
                    ui.set_width(width);
                    let row = ui.available_rect_before_wrap();
                    let button = software_update_row(ui, &tokens, status).rect;
                    assert!((button.right() - row.right()).abs() < 1.);
                    assert!((button.center().y - row.top() - 25.).abs() < 1.);
                });
                out.textures_delta.clear();
            }
        }
    }

    #[test]
    fn both_slider_styles_clamp_and_report_click_changes() {
        let tokens = ShellTokens::from_skin_id("netflix");
        for style in [SliderStyle::Cache, SliderStyle::Slim] {
            let ctx = egui::Context::default();
            let mut value = -1;
            let mut frame = |events| {
                let mut result = None;
                let input = egui::RawInput {
                    events,
                    ..Default::default()
                };
                let mut output = ctx.run_ui(input, |ui| {
                    let r = slider_track(ui, &mut value, 0..=100, 200.0, style, &tokens);
                    result = Some((r.rect.center(), value, r.changed(), r.has_focus()));
                });
                output.textures_delta.clear();
                result.unwrap()
            };
            let (pos, initial, _, _) = frame(vec![]);
            assert_eq!(initial, 0);
            let click = |pressed| egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Default::default(),
            };
            frame(vec![egui::Event::PointerMoved(pos), click(true)]);
            let (_, value, changed, focused) = frame(vec![click(false)]);
            assert_eq!(value, 50);
            assert!(changed);
            if style == SliderStyle::Cache {
                assert!(focused);
            }
        }
    }

    #[test]
    fn credential_text_is_centered_in_its_field() {
        let ctx = egui::Context::default();
        let tokens = ShellTokens::from_skin_id("netflix");
        for (masked, sample) in [(true, ""), (true, "example"), (false, "username")] {
            let mut value = sample.to_owned();
            let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
                styled_text_input(
                    ui,
                    Id::unique(("field_test", sample)),
                    &mut value,
                    "API key",
                    masked,
                    240.0,
                    &tokens,
                );
            });
            output.textures_delta.clear();
            let field = output
                .shapes
                .iter()
                .find_map(|s| match &s.shape {
                    egui::Shape::Rect(r) if r.rect.width() > 200.0 => Some(r.rect),
                    _ => None,
                })
                .unwrap();
            let text_y = output
                .shapes
                .iter()
                .find_map(|s| match &s.shape {
                    egui::Shape::Text(t) if !t.galley.text().is_empty() => {
                        Some(t.pos.y + t.galley.size().y / 2.0)
                    }
                    _ => None,
                })
                .unwrap();
            assert!(
                (field.center().y - text_y).abs() < 2.0,
                "text at {text_y}, field {field:?}"
            );
        }
    }

    #[test]
    fn cnx_tokens_and_theme_presets_meet_contrast() {
        let cnx = ShellTokens::from_skin_id("cnx");
        assert_eq!(cnx.content_surface, Color32::from_rgb(0x0F, 0x0E, 0x0D));
        assert_eq!(cnx.card_fill, Color32::from_rgb(0x18, 0x16, 0x14));
        assert_eq!(cnx.card_border, Color32::from_rgb(0x26, 0x23, 0x1F));
        assert_eq!(cnx.row_divider, Color32::from_rgb(0x24, 0x21, 0x1E));
        assert_eq!(cnx.text_primary, Color32::from_rgb(0xF3, 0xEF, 0xE9));
        assert_eq!(cnx.text_secondary, Color32::from_rgb(0xA8, 0xA2, 0x9A));
        assert_eq!(cnx.accent, Color32::from_rgb(0xF0, 0x8A, 0x3C));
        assert_eq!(cnx.text_on_accent, Color32::from_rgb(0x1A, 0x0F, 0x05));
        assert_eq!(cnx.active_nav_tint, Color32::from_rgb(0x24, 0x1C, 0x15));
        assert_eq!(cnx.danger_bg, Color32::from_rgb(0x2A, 0x15, 0x12));
        assert_eq!(cnx.danger_border, Color32::from_rgb(0x4A, 0x24, 0x20));
        assert_eq!(cnx.danger_text, Color32::from_rgb(0xFF, 0x8F, 0x82));

        for theme in SETTINGS_THEMES {
            let t = ShellTokens::from_skin_id(theme.id);
            let cr_card = ShellTokens::contrast_ratio(t.text_secondary, t.card_fill);
            let cr_bg = ShellTokens::contrast_ratio(t.text_secondary, t.content_surface);
            assert!(
                cr_card >= 4.5,
                "Theme {} muted text contrast on card_fill too low: {:.2}",
                theme.id,
                cr_card
            );
            assert!(
                cr_bg >= 4.5,
                "Theme {} muted text contrast on content_surface too low: {:.2}",
                theme.id,
                cr_bg
            );
        }
    }

    #[test]
    fn search_across_tabs_and_return_to_folder() {
        for (index, query) in [
            "queue",
            "HDR mapping",
            "EQ",
            "backdrop",
            "bitrate",
            "rescan",
            "trakt",
            "what's new",
            "firewall",
        ]
        .iter()
        .enumerate()
        {
            assert!(
                search_matches(query).iter().any(|(i, _)| *i == index),
                "{query}"
            );
        }
        assert!(search_matches("  ").is_empty());
        assert!(search_matches("not-a-setting").is_empty());
        let mut state = ShellState::new();
        state.selected_nav = NavItem::Library;
        state.selected_folder = Some("Movies".into());
        state.open_settings();
        assert!(state.in_settings());
        state.leave_settings();
        assert_eq!(state.selected_folder, Some("Movies".into()));
        assert_eq!(state.selected_nav, NavItem::Library);
    }

    #[test]
    fn streaming_reset_preserves_server_identity_and_other_preferences() {
        let mut s = valor_core::settings::Settings::default();
        s.valor_share.enabled = true;
        s.valor_share.start_at_sign_in = true;
        s.cast.upscale_height = 1080;
        let original = s.clone();
        s.valor_share.stream_burn_subtitles = true;
        s.valor_share.stream_encoder = "software".into();
        s.cast.max_height = 480;
        assert!(!s.cast.always_burn_subtitles);
        assert_eq!(s.valor_share.max_stream_height, 0);
        reset_streaming(&mut s);
        assert_eq!(s, original);
    }

    #[test]
    fn integration_credentials_are_not_proof_of_connection() {
        let mut state = ShellState::new();
        state.settings.tmdb_enabled = true;
        state.settings.tmdb_api_key = "fixture".into();
        let tokens = ShellTokens::from_skin_id("netflix");
        assert_eq!(
            integration_status_visual(&state, "tmdb", &tokens).1,
            "Not checked"
        );
        state.api_connection_checking.insert("tmdb".into());
        assert_eq!(
            integration_status_visual(&state, "tmdb", &tokens).1,
            "Checking…"
        );
        state.api_connection_checking.clear();
        state
            .api_connection_status
            .insert("tmdb".into(), crate::shell::ApiConnectionStatus::Active);
        assert_eq!(
            integration_status_visual(&state, "tmdb", &tokens).1,
            "Connected"
        );
        state.settings.tmdb_enabled = false;
        assert_eq!(integration_status_visual(&state, "tmdb", &tokens).1, "Disabled");
        state.settings.tmdb_api_key.clear();
        assert_eq!(integration_status_visual(&state, "tmdb", &tokens).1, "Not connected");
    }

    #[test]
    fn page_categories_include_permissions() {
        let ids: Vec<&str> = SETTINGS_CATEGORIES.iter().map(|c| c.id).collect();
        assert_eq!(
            ids,
            vec![
                "playback",
                "picture",
                "audio",
                "subtitles",
                "casting",
                "library",
                "integrations",
                "general",
                "permissions"
            ]
        );
    }

    #[test]
    fn dragging_cache_divider_splits_and_limits_both_sides() {
        use egui::Event;
        let ctx = egui::Context::default();
        let tokens = ShellTokens::from_skin_id("cnx");
        let mut forward = 50;
        let mut frame = |events| {
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(416., 250.))),
                events,
                ..Default::default()
            };
            let mut dragging = false;
            let mut out = ctx.run_ui(input, |ui| {
                dragging = cache_split_slider(ui, &tokens, &mut forward, 1000, "MB");
            });
            out.textures_delta.clear();
            (forward, dragging)
        };
        let button = |pos, pressed| Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        frame(vec![]);
        let start = pos2(208., 49.);
        frame(vec![Event::PointerMoved(start), button(start, true)]);
        for (x, expected) in [(108., 25), (308., 75), (8., 10), (408., 90)] {
            assert_eq!(
                frame(vec![Event::PointerMoved(pos2(x, 49.))]),
                (expected, true)
            );
        }
        assert_eq!(frame(vec![button(pos2(408., 49.), false)]), (90, false));
    }

    #[test]
    fn shared_heading_aligns_with_settings_search() {
        let ctx = egui::Context::default();
        crate::cnx_theme::install_cnx_fonts(&ctx);
        let tokens = ShellTokens::from_skin_id("netflix");
        let icons = IconRegistry::new();
        let mut state = ShellState::new();
        for width in [360., 1080.] {
            for tab in 0..SETTINGS_CATEGORIES.len() {
                state.settings_section = tab;
                let mut out = ctx.run_ui(egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(width, 180.))),
                    ..Default::default()
                }, |ui| { render_header(ui, &mut state, &tokens, &icons); });
                out.textures_delta.clear();
                let title = out.shapes.iter().find_map(|s| match &s.shape {
                    egui::Shape::Text(t) if t.galley.text() == "Settings" => Some(t.pos + t.galley.size() * 0.5),
                    _ => None,
                }).unwrap();
                let icon = out.shapes.iter().find_map(|s| match &s.shape {
                    egui::Shape::Mesh(m) if m.calc_bounds().center().x > title.x + 90. => Some(m.calc_bounds().center()),
                    _ => None,
                }).unwrap();
                assert!((title.y - icon.y).abs() <= 1., "{width} {tab}: {title:?} {icon:?}");
            }
        }
    }

    #[test]
    fn settings_search_shortcut_and_header_when_switching_themes() {
        let ctx = egui::Context::default();
        let icons = IconRegistry::new();
        let mut state = ShellState::new();
        state.settings_reduce_motion = true;
        state.open_settings();
        for skin in ["vlc", "netflix", "oled-black", "amber-dark", "cnx", "vlc"] {
            state.settings.skin_id = skin.into();
            let tokens = ShellTokens::from_skin_id(skin);
            let renderer = ShellRenderer::new(&tokens, &icons);
            ctx.memory_mut(|m| m.surrender_focus(Id::unique("settings_search")));
            let mut out = ctx.run_ui(egui::RawInput {
                events: vec![egui::Event::Key { key: Key::K, physical_key: None, pressed: true,
                    repeat: false, modifiers: egui::Modifiers::CTRL }],
                screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(1280., 930.))),
                ..Default::default()
            }, |ui| {
                renderer.show(ui, &mut state, 0, 0);
            });
            out.textures_delta.clear();
            let has = |label: &str| out.shapes.iter().any(|s| {
                matches!(&s.shape, Shape::Text(t) if t.galley.text() == label)
            });
            assert!(!has("Playback Preferences"), "{skin}");
            assert!(ctx.memory(|m| m.has_focus(Id::unique("settings_search"))), "{skin}");
            if skin == "vlc" { assert!(has("Back"), "{skin}"); }
            if skin != "vlc" {
                assert!(has("Settings") && has("Reset playback"), "{skin}");
            }
        }
    }

    #[test]
    fn translated_settings_across_themes() {
        for skin in ["cnx", "netflix", "oled-black", "amber-dark", "tissuepaper", "vlc"] {
            let ctx = egui::Context::default();
            let tokens = ShellTokens::from_skin_id(skin);
            let icons = IconRegistry::new();
            let mut state = ShellState::new();
            state.settings.skin_id = skin.into();
            state.settings.vlc_language = "Deutsch".into();
            crate::skins::vlc::languages::select(&state.settings.vlc_language);
            state.settings_reduce_motion = true;
            state.open_settings();
            state.settings_section = 7;
            let renderer = ShellRenderer::new(&tokens, &icons);
            let mut out = ctx.run_ui(egui::RawInput {
                screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(1440., 940.))),
                ..Default::default()
            }, |ui| { renderer.show(ui, &mut state, 0, 0); });
            out.textures_delta.clear();
            let labels = out.shapes.iter().filter_map(|s| match &s.shape {
                egui::Shape::Text(t) => Some(t.galley.text()),
                _ => None,
            }).collect::<Vec<_>>();
            assert!(labels.contains(&"Allgemein"), "{skin}: {labels:?}");
            assert!(labels.contains(&"Oberflächensprache"), "{skin}: {labels:?}");
            assert_eq!(state.settings.vlc_language, "Deutsch");
        }
        crate::skins::vlc::languages::select("English");
    }

    #[test]
    fn headless_settings_page_renders_all_tabs_and_sizes() {
        let ctx = egui::Context::default();
        let tokens = ShellTokens::from_skin_id("cnx");
        let icons = IconRegistry::new();

        for (w, h, zoom, tab) in [
            (1280.0, 800.0, 1.0, 0),
            (560.0, 660.0, 1.0, 0),
            (560.0, 660.0, 1.0, 1),
            (820.0, 700.0, 1.0, 1),
            (1280.0, 800.0, 1.2, 2),
            (1280.0, 800.0, 1.0, 3),
            (1280.0, 800.0, 1.0, 4),
            (1280.0, 800.0, 1.0, 5),
            (1280.0, 800.0, 1.0, 6),
            (1280.0, 800.0, 1.0, 7),
            (560.0, 660.0, 1.0, 7),
            (560.0, 660.0, 1.0, 8),
            (1280.0, 800.0, 1.0, 8),
        ]
        .into_iter()
        .chain((0..SETTINGS_CATEGORIES.len()).map(|tab| (560., 540., 1., tab)))
        .chain((0..SETTINGS_CATEGORIES.len()).map(|tab| (1180.0, 800.0, 1.0, tab)))
        .chain((0..SETTINGS_CATEGORIES.len()).map(|tab| (960.0, 600.0, 1.0, tab)))
        {
            ctx.set_zoom_factor(zoom);
            let mut state = ShellState::new();
            state.selected_nav = NavItem::Home;
            state.open_settings();
            state.settings_section = tab;
            if w == 1180.0 {
                state.settings.skin_id = "vlc".into();
            }
            if w == 960.0 {
                state.settings.skin_id = "netflix".into();
            }

            let raw_input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(
                    egui::Pos2::ZERO,
                    vec2(w / zoom, h / zoom),
                )),
                ..Default::default()
            };
            let renderer = ShellRenderer::new(&tokens, &icons);
            let mut out = ctx.run_ui(raw_input, |ui| {
                let act = renderer.show(ui, &mut state, 0, 0);
                assert_eq!(act, ShellAction::None);
            });
            assert!(!out.shapes.is_empty());
            out.textures_delta.clear();
        }
    }

    #[test]
    fn keyboard_search_and_release_notes_dismiss_before_navigation() {
        let ctx = egui::Context::default();
        let tokens = ShellTokens::from_skin_id("netflix");
        let icons = IconRegistry::new();
        let mut state = ShellState::new();
        state.settings.skin_id = "netflix".into();
        state.settings_reduce_motion = true;
        state.open_settings();
        let frame = |state: &mut ShellState, events| {
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(1200., 800.))),
                    events,
                    ..Default::default()
                },
                |ui| {
                    render(ui, state, &tokens, &icons);
                },
            );
            out.textures_delta.clear();
            out.shapes
        };
        let press = |key| egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        };
        frame(&mut state, vec![]);
        ctx.memory_mut(|m| m.request_focus(Id::unique("settings_search")));
        frame(&mut state, vec![egui::Event::Text("bitrate".into())]);
        assert_eq!(state.settings_search, "bitrate");
        frame(&mut state, vec![press(Key::Enter)]);
        assert_eq!(state.settings_section, 4);
        assert!(state.settings_search.is_empty());
        state.settings_section = 7;
        ctx.data_mut(|d| d.insert_temp(Id::unique("settings_whats_new_open"), true));
        frame(&mut state, vec![]);
        let shapes = frame(&mut state, vec![]);
        assert!(shapes.iter().any(
            |s| matches!(&s.shape,egui::Shape::Text(t) if t.galley.text()=="What’s new in Valor")
        ));
        assert!(state.dismiss_overlay(&ctx));
        frame(&mut state, vec![]);
        assert!(state.in_settings());
        assert!(!ctx.data(|d| d
            .get_temp::<bool>(Id::unique("settings_whats_new_open"))
            .unwrap_or_default()));
        assert!(state.dismiss_overlay(&ctx));
        frame(&mut state, vec![]);
        assert!(!state.in_settings());
    }

    #[test]
    fn settings_actions_route_to_real_shell_handlers() {
        let tokens = ShellTokens::from_skin_id("netflix");
        let icons = IconRegistry::new();
        let ctx = egui::Context::default();
        let mut state = ShellState::new();
        state.settings = Default::default();
        state.settings_reduce_motion = true;
        state.open_settings();
        let root = std::path::PathBuf::from("/Media/Movies");
        state.root_folders.push(crate::shell_state::FolderTreeNode {
            name: "Movies".into(),
            path: root.clone(),
            is_expanded: false,
            is_missing: false,
            has_subfolders: false,
            children: vec![],
        });
        let excluded = root.join("Skip");
        state.excluded_paths.push(excluded.clone());
        for (tab, label, expected) in [
            (5, "Open", ShellAction::OpenWatchedFolder(root.clone())),
            (5, "Scan now", ShellAction::ScanFolder(root.clone())),
            (5, "Remove", ShellAction::RemoveFolder(root.clone())),
            (5, "Restore", ShellAction::IncludeSubfolder(excluded)),
            (5, "Rescan all", ShellAction::ScanAllFolders),
            (
                5,
                "Open Folder Scans →",
                ShellAction::SelectNav(NavItem::Scans),
            ),
            (
                5,
                "Exclude folder…",
                ShellAction::ExcludeSubfolderInRoot(root),
            ),
            (6, "Check connections", ShellAction::CheckAllApiConnections),
            (8, "Scan devices", ShellAction::Permission("scan")),
            (8, "Scan now", ShellAction::ScanFolder(std::path::PathBuf::from("/Media/Movies"))),
            (8, "Folder Scans →", ShellAction::SelectNav(NavItem::Scans)),
            #[cfg(target_os = "macos")]
            (8, "Open Login Items", ShellAction::Permission("startup")),
            (8, "System permissions", ShellAction::Permission("files")),
            (8, "+ Add folder", ShellAction::AddFolderPicker),
            (8, "Firewall", ShellAction::Permission("firewall")),
        ] {
            state.settings_section = tab;
            let mut frame = |events| {
                let mut action = ShellAction::None;
                let mut out = ctx.run_ui(
                    egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(1200., 850.))),
                        events,
                        ..Default::default()
                    },
                    |ui| {
                        action = render(ui, &mut state, &tokens, &icons);
                    },
                );
                out.textures_delta.clear();
                let center = out.shapes.iter().find_map(|s| match &s.shape {
                    egui::Shape::Text(t) if t.galley.text() == label => {
                        Some(t.galley.rows[0].rect_without_leading_space().center() + t.pos.to_vec2())
                    }
                    _ => None,
                });
                (action, center)
            };
            frame(vec![]);
            let point = frame(vec![]).1.unwrap_or_else(|| panic!("Missing {label}"));
            let events = |pressed| {
                vec![
                    egui::Event::PointerMoved(point),
                    egui::Event::PointerButton {
                        pos: point,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: egui::Modifiers::NONE,
                    },
                ]
            };
            frame(events(true));
            assert_eq!(frame(events(false)).0, expected, "{label}");
        }
    }

    #[test]
    fn configured_switches_preserve_credentials_and_do_not_dispatch_checks() {
        let ctx = egui::Context::default();
        let tokens = ShellTokens::from_skin_id("netflix");
        let icons = IconRegistry::new();
        let mut state = ShellState::new();
        state.settings = Default::default();
        let s = &mut state.settings;
        s.tmdb_enabled = true;
        s.discord_rpc_enabled = true;
        s.tmdb_api_key = "tmdb".into();
        s.omdb_api_key = "omdb".into();
        s.trakt_access_token = "trakt".into();
        s.discord_client_id = "123".into();
        s.opensubtitles_api_key = "subtitles".into();
        let before = s.clone();
        let frame = |state: &mut ShellState, events| {
            let mut dialog = None;
            let mut action = ShellAction::None;
            let mut output = ctx.run_ui(egui::RawInput {
                screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(1260., 900.))),
                events, ..Default::default()
            }, |ui| render_integrations_tab(ui, state, &tokens, &icons, &mut dialog, &mut action));
            output.textures_delta.clear();
            assert!(dialog.is_none());
            assert_eq!(action, ShellAction::None);
            output.shapes.into_iter().filter_map(|shape| match shape.shape {
                Shape::Rect(r) if r.rect.size() == vec2(48., 28.) => Some(r.rect.center()),
                _ => None,
            }).collect::<Vec<_>>()
        };
        frame(&mut state, vec![]);
        let switches = frame(&mut state, vec![]);
        assert_eq!(switches.len(), 8);
        for (id, point) in ["tmdb", "omdb", "trakt", "discord", "opensubtitles"].into_iter().zip(switches) {
            for enabled in [false, true] {
                for pressed in [true, false] {
                    frame(&mut state, vec![egui::Event::PointerMoved(point),
                        egui::Event::PointerButton { pos: point, button: egui::PointerButton::Primary,
                            pressed, modifiers: Default::default() }]);
                }
                assert_eq!(state.can_check_integration(id), enabled, "{id}");
                assert!(state.integration_configured(id));
            }
        }
        assert!(state.settings == before);
    }

    #[test]
    fn add_plugin_is_reachable_from_integrations() {
        assert_eq!(search_matches("add plugin").first(), Some(&(6, "Add plugin")));
        for skin in ["netflix", "vlc", "oled-black", "tissuepaper", "cnx", "amber-dark"] {
            let ctx = egui::Context::default();
            let tokens = ShellTokens::from_skin_id(skin);
            let icons = IconRegistry::new();
            let renderer = ShellRenderer::new(&tokens, &icons);
            let mut state = ShellState::new();
            state.settings.skin_id = skin.into();
            state.settings_reduce_motion = true;
            state.open_settings();
            state.settings_section = 6;
            let mut frame = |events| {
                let mut out = ctx.run_ui(egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(1060., 750.))),
                    events, ..Default::default()
                }, |ui| { renderer.show(ui, &mut state, 0, 0); });
                out.textures_delta.clear();
                out.shapes.into_iter().find_map(|s| match s.shape {
                    Shape::Text(t) if t.galley.text() == "Add plugin" => Some(t.pos + t.galley.size() * 0.5),
                    _ => None,
                })
            };
            frame(vec![]);
            let pos = frame(vec![]).unwrap_or_else(|| panic!("No Add plugin button in {skin}"));
            for pressed in [true, false] {
                frame(vec![egui::Event::PointerMoved(pos), egui::Event::PointerButton {
                    pos, button: egui::PointerButton::Primary, pressed, modifiers: Default::default(),
                }]);
            }
            assert!(state.request_plugin, "{skin}");
        }
    }

    #[test]
    fn integration_buttons_reach_the_shell_without_changing_preferences() {
        let tokens = ShellTokens::from_skin_id("netflix");
        let icons = IconRegistry::new();
        let renderer = ShellRenderer::new(&tokens, &icons);
        for (index, (id, title)) in [
            ("tmdb", "Configure TMDB"), ("omdb", "Configure OMDb"),
            ("trakt", "Configure Trakt.tv"), ("discord", "Configure Discord"),
            ("opensubtitles", "Configure OpenSubtitles"),
            ("introdb", ""), ("theintrodb", ""),
        ].into_iter().enumerate() {
            for configured in [false, true] {
                if !configured && title.is_empty() { continue; }
                let ctx = egui::Context::default();
                let mut state = ShellState::new();
                state.settings = Default::default();
                state.settings.skin_id = "netflix".into();
                state.settings_reduce_motion = true;
                state.open_settings();
                state.settings_section = 6;
                if configured {
                    state.settings.tmdb_enabled = true;
                    state.settings.discord_rpc_enabled = true;
                    state.settings.tmdb_api_key = "fixture".into();
                    state.settings.omdb_api_key = "fixture".into();
                    state.settings.trakt_access_token = "fixture".into();
                    state.settings.discord_client_id = "1234".into();
                    state.settings.opensubtitles_api_key = "fixture".into();
                }
                let before = state.settings.clone();
                let mut frame = |events| {
                    let mut action = ShellAction::None;
                    let mut out = ctx.run_ui(egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(1260., 900.))),
                        events, ..Default::default()
                    }, |ui| {
                        if title.is_empty() {
                            render_integrations_tab(ui, &mut state, &tokens, &icons, &mut None, &mut action);
                        } else {
                            action = renderer.show(ui, &mut state, 0, 0);
                        }
                    });
                    out.textures_delta.clear();
                    let labels = out.shapes.into_iter().filter_map(|s| match s.shape {
                        Shape::Text(t) => Some((t.galley.text().to_owned(), t.pos + t.galley.size() * 0.5)),
                        _ => None,
                    }).collect::<Vec<_>>();
                    (action, labels)
                };
                let mut click = |label: &str, n: usize| {
                    frame(vec![]);
                    let (_, labels) = frame(vec![]);
                    let point = labels.iter().filter(|(text, _)| text == label).nth(n)
                        .unwrap_or_else(|| panic!("Missing {label} for {id}")).1;
                    let events = |pressed| vec![
                        egui::Event::PointerMoved(point),
                        egui::Event::PointerButton { pos: point, button: egui::PointerButton::Primary,
                            pressed, modifiers: Default::default() },
                    ];
                    frame(events(true));
                    frame(events(false)).0
                };
                let name = ["TMDB", "OMDb", "Trakt", "Discord", "OpenSubtitles", "IntroDB", "TheIntroDB"][index];
                if title.is_empty() {
                    assert_eq!(click(name, 0), ShellAction::None);
                    assert!(!state.can_check_integration(id));
                    state.api_connection_status.insert(id.into(), crate::shell::ApiConnectionStatus::Active);
                    state.api_connection_checking.insert(id.into());
                    assert_eq!(integration_status_visual(&state, id, &tokens).1, "Disabled");
                    assert!(!any_api_checking(&state));
                    continue;
                } else {
                    let action = if configured { click(name, 0) } else { click("Connect", index) };
                    assert_eq!(action, ShellAction::None);
                    if configured {
                        assert_eq!(click("Save & check", 0), ShellAction::CheckApiConnection(id.into()));
                    } else if id == "trakt" {
                        assert_eq!(click("Connect Trakt", 0), ShellAction::StartTraktDeviceAuth);
                    } else {
                        frame(vec![]);
                        assert!(frame(vec![]).1.iter().any(|(text, _)| text == title), "{id}");
                    }
                }
                assert!(state.settings == before, "{id}");
            }
        }
    }

    #[test]
    fn omdb_close_keeps_the_masked_key_and_dispatches_no_action() {
        let ctx = egui::Context::default();
        crate::cnx_theme::install_cnx_fonts(&ctx);
        let tokens = ShellTokens::from_skin_id("netflix");
        let icons = IconRegistry::new();
        let mut state = ShellState::new();
        state.settings.omdb_api_key = "masked-test-value".into();
        let mut dialog = Some(IntegrationDialogKind::Omdb);
        let mut close = None;
        for frame in 0..5 {
            let mut input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(480., 520.))),
                ..Default::default()
            };
            if frame >= 3 {
                let pos = close.expect("missing dialog close button");
                input.events.push(egui::Event::PointerMoved(pos));
                input.events.push(egui::Event::PointerButton {
                    pos, button: egui::PointerButton::Primary, pressed: frame == 3,
                    modifiers: Default::default(),
                });
            }
            let mut action = ShellAction::None;
            let mut output = ctx.run_ui(input, |ui| {
                render_integration_dialog(ui, &mut state, &tokens, &icons,
                    IntegrationDialogKind::Omdb, &mut dialog, &mut action);
            });
            output.textures_delta.clear();
            for shape in output.shapes {
                if let egui::Shape::Text(text) = shape.shape {
                    assert!(!text.galley.text().contains("masked-test-value"));
                    if text.galley.text() == "×" {
                        close = Some(text.pos + text.galley.size() * 0.5);
                    }
                }
            }
            assert_eq!(action, ShellAction::None);
            assert_eq!(dialog.is_none(), frame == 4);
            assert_eq!(state.settings.omdb_api_key, "masked-test-value");
        }
    }

    #[test]
    fn populated_tabs_render_folder_counts_and_service_status() {
        let ctx = egui::Context::default();
        let tokens = ShellTokens::from_skin_id("netflix");
        let icons = IconRegistry::new();
        let mut state = ShellState::new();
        state.settings.skin_id = "netflix".into();
        state.settings.tmdb_enabled = true;
        state.settings.tmdb_api_key = "tmdb_test".into();
        state.settings.omdb_api_key = "omdb_test".into();
        state.open_settings();
        let movies_path = std::path::PathBuf::from("/Media/Movies");
        state.root_folders.push(crate::shell_state::FolderTreeNode {
            name: "Movies".into(),
            path: movies_path.clone(),
            is_expanded: false,
            is_missing: false,
            has_subfolders: false,
            children: Vec::new(),
        });
        let key = valor_core::path_utils::normalize_path_string("/Media/Movies");
        state.folder_counts.insert(key, 2184);
        state
            .scan_status
            .insert(movies_path, "Scan complete · 2184 media files".into());
        state
            .excluded_paths
            .push(std::path::PathBuf::from("/Media/Downloads"));
        state
            .available_audio_devices
            .push(("default".into(), "Default Device".into()));

        for tab in 0..SETTINGS_CATEGORIES.len() {
            state.settings_section = tab;
            let raw_input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(1280.0, 800.0))),
                ..Default::default()
            };
            let renderer = ShellRenderer::new(&tokens, &icons);
            let mut out = ctx.run_ui(raw_input, |ui| {
                let act = renderer.show(ui, &mut state, 0, 0);
                assert_eq!(act, ShellAction::None);
            });
            if tab == 5 {
                let has_count = out.shapes.iter().any(|s| {
                    matches!(&s.shape, egui::Shape::Text(t) if t.galley.text() == "2,184 items")
                });
                assert!(has_count, "Library tab should display formatted item count");
            }
            out.textures_delta.clear();
        }
    }

    #[test]
    fn excluded_folder_formats_root_relative_path() {
        let roots = vec![crate::shell_state::FolderTreeNode {
            name: "Downloads".into(),
            path: std::path::PathBuf::from("/Users/test/Downloads"),
            is_expanded: false,
            is_missing: false,
            has_subfolders: false,
            children: Vec::new(),
        }];
        assert_eq!(
            format_excluded_folder(
                std::path::Path::new("/Users/test/Downloads/AltTab.app"),
                &roots
            ),
            "Downloads/AltTab.app"
        );
        assert_eq!(
            format_excluded_folder(
                std::path::Path::new("/Users/test/Downloads/valor-layout/home"),
                &roots
            ),
            "Downloads/valor-layout/home"
        );
        assert_eq!(
            format_excluded_folder(std::path::Path::new("/Other/Root/Extras"), &roots),
            "Root/Extras"
        );
    }
}
