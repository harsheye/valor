
#![allow(unused_must_use)]

use egui::{
    pos2, vec2, Align, Align2, Color32, CornerRadius, CursorIcon, FontFamily, FontId, Frame, Id,
    Key, Layout, Rect, RichText, Sense, Stroke, StrokeKind, Ui, Vec2,
};
use std::time::{Duration, Instant};

use crate::{
    cnx_kit::cnx_select,
    icons::IconRegistry,
    settings_components::{
        action_button, color_swatch_group, folder_row, paint_focus_ring, percentage_slider,
        row_divider, section_card, segmented_control, setting_row, setting_row_colored, theme_card_grid, toggle,
        ButtonVariant, ThemeOption, CONTROL_RADIUS, MIN_HIT_TARGET, ROW_PAD_X, ROW_PAD_Y,
    },
    shell::ShellAction,
    shell_state::ShellState,
    shell_tokens::ShellTokens,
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

fn render_lang_select(
    ui: &mut Ui,
    id: Id,
    options: &[(&'static str, &'static str)],
    current_code: &str,
    fallback_label: &str,
) -> Option<&'static str> {
    let cur_label = options
        .iter()
        .find(|(code, _)| code.eq_ignore_ascii_case(current_code))
        .map(|(_, label)| *label)
        .unwrap_or(fallback_label);
    let labels: Vec<&str> = options.iter().map(|(_, label)| *label).collect();
    let w = ui.available_width().clamp(160.0, 220.0);
    cnx_select(ui, id, w, 34.0, cur_label, &labels, false)
        .and_then(|idx| options.get(idx).map(|(code, _)| *code))
}

pub struct SettingsCategory {
    pub id: &'static str,
    pub title: &'static str,
    pub icon: &'static str,
    pub description: &'static str,
}

pub const SETTINGS_CATEGORIES: &[SettingsCategory] = &[
    SettingsCategory {
        id: "playback",
        title: "Playback",
        icon: "play",
        description: "How videos start, continue and move to the next one.",
    },
    SettingsCategory {
        id: "picture",
        title: "Picture",
        icon: "settings.picture",
        description: "Colour, 10-bit HDR tone-mapping, hardware decoding and visual effects.",
    },
    SettingsCategory {
        id: "audio",
        title: "Audio",
        icon: "transport.volume",
        description: "Default volume, mute state, output device and preferred audio language.",
    },
    SettingsCategory {
        id: "subtitles",
        title: "Subtitles",
        icon: "transport.subtitles",
        description: "Live subtitle appearance, language, size, colour and font.",
    },
    SettingsCategory {
        id: "casting",
        title: "Streaming",
        icon: "nav.stream",
        description: "Resolution caps, hardware encoding, HDR tone-mapping and subtitle handling while casting.",
    },
    SettingsCategory {
        id: "library",
        title: "Library",
        icon: "folder",
        description: "Watched folders, exclusions and library scanning.",
    },
    SettingsCategory {
        id: "integrations",
        title: "Integrations",
        icon: "settings.integrations",
        description: "Trakt.tv, TMDB, IntroDB, TheIntroDB, OpenSubtitles and Discord.",
    },
    SettingsCategory {
        id: "general",
        title: "General",
        icon: "settings",
        description: "Theme, interface text size, privacy and application info.",
    },
    SettingsCategory {
        id: "permissions",
        title: "Permissions",
        icon: "settings",
        description: "Network, startup, background and folder access.",
    },
];

pub const SETTINGS_THEMES: &[ThemeOption] = &[
    ThemeOption { id: "netflix", name: "Netflix", bg: Color32::BLACK, accent: Color32::from_rgb(232, 20, 32) },
    ThemeOption { id: "oled-black", name: "OLED Black", bg: Color32::BLACK, accent: Color32::from_rgb(246, 130, 31) },
    ThemeOption { id: "vlc", name: "VLC Classic", bg: Color32::from_rgb(37, 37, 38), accent: Color32::from_rgb(255, 136, 0) },
    ThemeOption { id: "amber-dark", name: "Custom", bg: Color32::from_rgb(24, 26, 32), accent: Color32::from_rgb(116, 147, 255) },
];

fn hex(color: Color32) -> String {
    format!("#{:02X}{:02X}{:02X}", color.r(), color.g(), color.b())
}

pub(crate) fn appearance(ui: &mut Ui, state: &mut ShellState, tokens: &ShellTokens) -> Option<ShellAction> {
    let mut action = None;
    let settings = &mut state.settings;
    ui.label(RichText::new("Theme").size(16.).strong().color(tokens.text_primary));
    ui.add_space(10.);
    let mut options = SETTINGS_THEMES.to_vec();
    let selected = if options.iter().any(|t| t.id == settings.skin_id) { settings.skin_id.as_str() } else { "amber-dark" };
    if let Some(current) = options.iter_mut().find(|t| t.id == selected) {
        current.bg = tokens.window_bg;
        current.accent = tokens.accent;
    }
    if let Some(id) = theme_card_grid(ui, &options, selected, tokens) {
        if id != settings.skin_id || !settings.custom_skin_path.is_empty() {
            settings.skin_id = id;
            settings.custom_skin_path.clear();
            settings.accent_color.clear();
            state.skin_load_error = None;
        }
    }

    ui.add_space(14.);
    ui.label(RichText::new("Accent colour").size(14.).strong().color(tokens.text_primary));
    ui.add_space(6.);
    let presets = [
        ("Rose", Color32::from_rgb(255, 99, 128)), ("Amber", Color32::from_rgb(255, 151, 56)),
        ("Gold", Color32::from_rgb(247, 200, 70)), ("Mint", Color32::from_rgb(51, 205, 161)),
        ("Sky", Color32::from_rgb(66, 175, 245)), ("Blue", Color32::from_rgb(85, 119, 241)),
        ("Violet", Color32::from_rgb(176, 118, 255)),
    ];
    let mut index = presets.iter().position(|(_, col)| *col == tokens.accent).unwrap_or(usize::MAX);
    if color_swatch_group(ui, ui.id().with("accent_swatches"), &presets, &mut index, tokens) {
        settings.accent_color = hex(presets[index].1);
    }
    ui.add_space(6.);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(10., 6.);
        let mut accent = tokens.accent;
        let (swatch, response) = ui.allocate_exact_size(vec2(40.,40.), egui::Sense::click());
        let response = response.on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text("Pick an accent colour");
        ui.painter().circle_filled(swatch.center(), 16., accent);
        ui.painter().circle_stroke(swatch.center(), 18., egui::Stroke::new(1.,tokens.text_secondary));
        crate::icons::paint_asset(ui.painter(),swatch.shrink(12.),"plus",tokens.text_on_accent);
        egui::Popup::menu(&response).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .show(|ui| {
                if egui::color_picker::color_picker_color32(ui, &mut accent, egui::color_picker::Alpha::Opaque) {
                    settings.accent_color = hex(accent);
                }
            });
        ui.label(RichText::new(hex(tokens.accent)).monospace().color(tokens.text_secondary));
        let button = |name: &str| egui::Button::new(RichText::new(name).size(13.).color(tokens.text_primary))
            .fill(tokens.field_fill).stroke(egui::Stroke::new(1., tokens.divider))
            .min_size(vec2(114.,34.)).corner_radius(10);
        if ui.add(button("Reset accent")).clicked() { settings.accent_color.clear(); }
        if ui.add(button("Import custom theme…")).clicked() {
            action = Some(ShellAction::LoadSkinPicker);
        }
    });
    ui.add_space(12.);
    if settings.skin_id == "amber-dark" && settings.custom_skin_path.is_empty() {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(9., 6.);
            ui.label(RichText::new("Background").strong().color(tokens.text_primary));
            let mut bg = [tokens.window_bg.r(), tokens.window_bg.g(), tokens.window_bg.b()];
            if ui.color_edit_button_srgb(&mut bg).changed() {
                settings.theme_background = hex(Color32::from_rgb(bg[0], bg[1], bg[2]));
            }
            for (id, label) in [("dark", "Dark"), ("light", "Light"), ("system", "System")] {
                if ui.selectable_label(settings.theme_background.is_empty() && settings.theme_mode == id, label).clicked() {
                    settings.theme_mode = id.to_owned();
                    settings.theme_background.clear();
                }
            }
        });
        ui.add_space(10.);
    }
    if let Some(file) = std::path::Path::new(&settings.custom_skin_path).file_name() {
        ui.label(RichText::new(file.to_string_lossy()).color(tokens.text_secondary));
    }
    if let Some(err) = &state.skin_load_error {
        ui.label(RichText::new(err).color(tokens.danger_text));
    }
    action
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ConfirmDialogKind {
    ClearWatchHistory,
    ClearResumePositions,
    ResetDefaults,
}

pub fn render(
    ui: &mut Ui,
    state: &mut ShellState,
    tokens: &ShellTokens,
    icons: &IconRegistry,
) -> ShellAction {
    render_modal(ui, ui.max_rect(), state, tokens, icons)
}

pub fn render_modal(
    ui: &mut Ui,
    window_rect: Rect,
    state: &mut ShellState,
    tokens: &ShellTokens,
    icons: &IconRegistry,
) -> ShellAction {
    crate::cnx_theme::install_cnx_fonts(ui.ctx());

    let mut action = ShellAction::None;
    let before_settings = state.settings.clone();

    let scope_id = ui.scope_id();
    let shortcuts_open_id = scope_id.with("settings_shortcuts_modal");
    let confirm_dialog_id = scope_id.with("settings_confirm_dialog");
    let saved_toast_id = scope_id.with("settings_saved_toast_until");
    let slider_dragging_id = scope_id.with("settings_slider_dragging");
    let pending_save_id = scope_id.with("settings_pending_save");

    let mut shortcuts_open: bool = ui.data(|d| d.get_temp(shortcuts_open_id)).unwrap_or(false);
    let mut confirm_dialog: Option<ConfirmDialogKind> =
        ui.data(|d| d.get_temp(confirm_dialog_id)).unwrap_or(None);
    let mut saved_until: Option<Instant> =
        ui.data(|d| d.get_temp(saved_toast_id)).unwrap_or(None);
    let mut temp_changed = false;
    let mut slider_is_dragging = false;

    let dismiss = ui.ctx().data_mut(|d| d.remove_temp::<bool>(egui::Id::new("settings_dismiss_top"))).unwrap_or(false);
    if dismiss || ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape)) {
        if confirm_dialog.is_some() {
            confirm_dialog = None;
        } else if shortcuts_open {
            shortcuts_open = false;
        } else {
            state.settings_modal_open = false;
        }
    }

    let modal_w = (window_rect.width() * 0.92).min(1280.);
    let modal_h = (window_rect.height() - 36.).min((modal_w * 0.5).clamp(540., 660.));
    let modal_rect = Rect::from_center_size(window_rect.center(), vec2(modal_w, modal_h));
    let sub_dialog_active = confirm_dialog.is_some() || shortcuts_open;

    if state.settings_section >= SETTINGS_CATEGORIES.len() {
        state.settings_section = 0;
    }

    egui::Area::new(scope_id.with("settings_central_modal"))
        .order(egui::Order::Foreground)
        .fixed_pos(window_rect.min)
        .show(ui.ctx(), |ui| {
            let backdrop_resp = ui.allocate_rect(window_rect, Sense::click());
            ui.painter().rect_filled(
                window_rect,
                CornerRadius::ZERO,
                Color32::from_rgba_unmultiplied(0, 0, 0, 115),
            );
            if backdrop_resp.clicked() && !sub_dialog_active {
                if let Some(pos) = backdrop_resp.interact_pointer_pos() {
                    if !modal_rect.contains(pos) {
                        state.settings_modal_open = false;
                        return;
                    }
                }
            }

            ui.allocate_rect(modal_rect, Sense::click());

            ui.painter().rect(
                modal_rect,
                CornerRadius::same(18),
                if state.settings.skin_id == "netflix" {
                    Color32::from_rgb(16, 17, 19)
                } else {
                    tokens.content_surface
                },
                Stroke::new(1.0, tokens.divider),
                StrokeKind::Inside,
            );

            let pad_x = (modal_w * 0.031).clamp(14., 40.);
            let pad_top = 22.0;
            let pad_bottom = 20.0;
            let content_rect = Rect::from_min_max(
                pos2(modal_rect.min.x + pad_x, modal_rect.min.y + pad_top),
                pos2(modal_rect.max.x - pad_x, modal_rect.max.y - pad_bottom),
            );

            let mut inner_ui = ui.new_child(egui::UiBuilder::new().max_rect(content_rect));
            inner_ui.set_clip_rect(content_rect);

            render_modal_header(&mut inner_ui, state, tokens, icons);
            inner_ui.add_space(12.0);

            render_tab_strip(&mut inner_ui, state, tokens, icons);
            inner_ui.add_space(12.0);

            let active_idx = state.settings_section.min(SETTINGS_CATEGORIES.len() - 1);
            let cat = &SETTINGS_CATEGORIES[active_idx];
            let body_w = inner_ui.available_width();
            let stack_controls = body_w < 620.0;
            let (cue_opacity, cue_dy) = crate::ui_helpers::arke_cue_transition(
                &inner_ui,
                egui::Id::new("valor_settings_body_cue"),
                active_idx,
                state.settings_reduce_motion,
            );
            crate::ui_helpers::slim_vscroll(
                &mut inner_ui,
                ("settings_modal_body", active_idx),
                |ui| {
                    if cue_opacity < 0.999 {
                        ui.set_opacity(cue_opacity);
                    }
                    if cue_dy > 0.01 {
                        ui.add_space(cue_dy);
                    }
                    egui::Frame::new()
                        .inner_margin(egui::Margin {
                            left: 0,
                            right: 14,
                            top: 2,
                            bottom: 16,
                        })
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            match cat.id {
                        "playback" => render_playback_tab(
                            ui,
                            state,
                            tokens,
                            stack_controls,
                            icons,
                            &mut shortcuts_open,
                        ),
                        "picture" => render_picture_tab(ui, state, tokens, stack_controls),
                        "audio" => render_audio_tab(
                            ui,
                            state,
                            tokens,
                            stack_controls,
                            &mut slider_is_dragging,
                        ),
                        "subtitles" => {
                            if render_subtitles_tab(ui, state, tokens, stack_controls) {
                                temp_changed = true;
                            }
                        }
                        "casting" => render_casting_tab(ui, state, tokens, stack_controls),
                        "library" => {
                            if let Some(act) = render_library_tab(ui, state, tokens, icons) {
                                action = act;
                            }
                        }
                        "integrations" => {
                            if render_integrations_tab(
                                ui,
                                state,
                                tokens,
                                stack_controls,
                                &mut action,
                            ) {
                                temp_changed = true;
                            }
                        }
                        "permissions" => render_permissions(ui,state,tokens,&mut action),
                        "general" => {
                            if let Some(act) = render_general_tab(
                                ui,
                                state,
                                tokens,
                                stack_controls,
                                &mut confirm_dialog,
                            ) {
                                action = act;
                            }
                        }
                        _ => {}
                    }
                    ui.add_space(8.0);
                        });
                });
        });

    let mut pending_save: bool = ui.data(|d| d.get_temp(pending_save_id)).unwrap_or(false);
    let was_dragging: bool = ui.data(|d| d.get_temp(slider_dragging_id)).unwrap_or(false);
    let settings_changed = state.settings != before_settings;
    if settings_changed {
        pending_save = true;
        saved_until = Some(Instant::now() + Duration::from_millis(1600));
        if state.settings.valor_share != before_settings.valor_share && action == ShellAction::None {
            action = ShellAction::SaveValorShareSettings;
        }
    } else if temp_changed {
        saved_until = Some(Instant::now() + Duration::from_millis(1600));
    }

    if pending_save && (!slider_is_dragging || (was_dragging && !slider_is_dragging)) {
        let _ = state.settings.save();
        pending_save = false;
    }

    ui.data_mut(|d| {
        d.insert_temp(slider_dragging_id, slider_is_dragging);
        d.insert_temp(pending_save_id, pending_save);
    });

    if shortcuts_open {
        render_shortcuts_dialog(ui, tokens, &mut shortcuts_open);
    }
    if let Some(kind) = confirm_dialog {
        if let Some(act) = render_confirmation_dialog(
            ui,
            state,
            tokens,
            kind,
            &mut confirm_dialog,
            &mut saved_until,
        ) {
            action = act;
        }
    }

    if let Some(until) = saved_until {
        if Instant::now() < until {
            render_saved_toast(ui, modal_rect, tokens, until);
        } else {
            saved_until = None;
        }
    }

    ui.data_mut(|d| {
        d.insert_temp(shortcuts_open_id, shortcuts_open);
        d.insert_temp(confirm_dialog_id, confirm_dialog);
        d.insert_temp(saved_toast_id, saved_until);
    });

    action
}

fn render_modal_header(
    ui: &mut Ui,
    state: &mut ShellState,
    tokens: &ShellTokens,
    icons: &IconRegistry,
) {
    let header_h = 36.0;
    let (row_rect, _) =
        ui.allocate_exact_size(vec2(ui.available_width(), header_h), Sense::hover());

    ui.painter().text(
        pos2(row_rect.left(), row_rect.center().y),
        Align2::LEFT_CENTER,
        "Settings",
        crate::cnx_theme::font_outfit_semibold(29.),
        tokens.text_primary,
    );

    let close_rect = Rect::from_min_size(
        pos2(row_rect.right() - 32.0, row_rect.center().y - 16.0),
        vec2(32.0, 32.0),
    );
    let close_resp = ui
        .allocate_rect(close_rect, Sense::click())
        .on_hover_text("Close settings (Esc)");
    if close_resp.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    if close_resp.hovered() {
        ui.painter().rect_filled(close_rect, 8, tokens.hover_fill);
    }
    icons.paint_icon(ui, "close", close_rect.shrink(5.), tokens.text_primary);
    if close_resp.clicked() {
        state.settings_modal_open = false;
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
    let font = crate::cnx_theme::font_outfit_medium(if width >= 1040. { 16. } else { 14. });
    let compact = width < 960.;
    let icon_sz = if compact { 16. } else { 20. };
    let gap = if compact { 4. } else { 7. };
    let total: f32 = SETTINGS_CATEGORIES
        .iter()
        .map(|cat| {
            ui.fonts_mut(|f| {
                f.layout_no_wrap(cat.title.into(), font.clone(), tokens.text_primary)
                    .size()
                    .x
            }) + icon_sz + gap
        })
        .sum();
    let padding = ((width - total - 12.) / (2. * SETTINGS_CATEGORIES.len() as f32)).max(4.);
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
            ui.spacing_mut().item_spacing = vec2(0., 2.);
            for (idx, cat) in SETTINGS_CATEGORIES.iter().enumerate() {
                let selected = idx == active_idx;
                let font = font.clone();
                let galley = ui.ctx().fonts_mut(|f| {
                    f.layout_no_wrap(cat.title.to_string(), font.clone(), tokens.text_primary)
                });
                let pad_x = padding;
                let tab_w = (pad_x * 2.0 + icon_sz + gap + galley.size().x).ceil();
                let tab_h = if compact { 34. } else { 49. };

                let (tab_rect, resp) = ui.allocate_exact_size(vec2(tab_w, tab_h), Sense::click());
                if resp.hovered() {
                    ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                }

                if selected {
                    active_tab_rect = Some(Rect::from_min_max(
                        tab_rect.left_bottom() - vec2(0., 4.),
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
        ui.painter().hline(
            strip.left()..=strip.left() + width,
            strip.bottom(),
            Stroke::new(1., tokens.divider),
        );
        if let Some(glide_r) = crate::ui_helpers::arke_glide_rect(
            ui,
            egui::Id::new("valor_settings_tab_glide"),
            Some(active_idx),
            active_tab_rect,
            state.settings_reduce_motion,
        ) {
            ui.painter()
                .rect_filled(glide_r, CornerRadius::same(2), tokens.accent);
        }

        for (idx, cat, font, tab_rect, icon_rect, resp, selected) in slots {
            let fg = if selected || resp.hovered() {
                tokens.text_primary
            } else {
                tokens.text_secondary
            };

            icons.paint_icon(ui, cat.icon, icon_rect, fg);
            ui.painter().text(
                pos2(icon_rect.right() + gap, tab_rect.center().y),
                Align2::LEFT_CENTER,
                cat.title,
                font,
                fg,
            );

            if resp.has_focus() {
                paint_focus_ring(ui, tab_rect, 8, tokens.accent);
                if ui.input(|i| i.key_pressed(Key::ArrowRight)) {
                    state.settings_section = (idx + 1) % SETTINGS_CATEGORIES.len();
                } else if ui.input(|i| i.key_pressed(Key::ArrowLeft)) {
                    state.settings_section =
                        (idx + SETTINGS_CATEGORIES.len() - 1) % SETTINGS_CATEGORIES.len();
                }
            }
            if resp.clicked() {
                state.settings_section = idx;
            }
        }
    });
}

fn group_heading(ui: &mut Ui, title: &str, tokens: &ShellTokens) {
    ui.label(
        RichText::new(title)
            .font(crate::cnx_theme::font_outfit_semibold(23.))
            .color(tokens.text_primary),
    );
    ui.add_space(7.);
}

fn playback_select(
    ui: &mut Ui,
    tokens: &ShellTokens,
    label: &str,
    current: &str,
    options: &[&str],
) -> Option<usize> {
    let width = ui.available_width();
    ui.allocate_ui_with_layout(
        vec2(width, 58.),
        Layout::left_to_right(Align::Center),
        |ui| {
            ui.add_sized(
                [width.min(420.) * 0.27, 38.],
                egui::Label::new(RichText::new(label).size(17.).color(tokens.text_primary))
                    .halign(Align::Min),
            );
            cnx_select(
                ui,
                Id::new(("playback", label)),
                ui.available_width(),
                38.,
                current,
                options,
                false,
            )
        },
    )
    .inner
}

fn render_playback_tab(
    ui: &mut Ui,
    state: &mut ShellState,
    tokens: &ShellTokens,
    stack_controls: bool,
    icons: &IconRegistry,
    shortcuts_open: &mut bool,
) {
    let settings = &mut state.settings;
    let wide = ui.available_width() >= 730.;
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.x = if wide { 54. } else { 6. };
        ui.columns(if wide { 2 } else { 1 }, |cols| {
            let ui = &mut cols[0];
            ui.spacing_mut().item_spacing = vec2(8., 2.);
            group_heading(ui, "Video", tokens);
            let modes = ["auto", "clip", "hable", "mobius", "bt.2446a"];
            let labels = ["Auto", "Clip", "Hable", "Mobius", "BT.2446A"];
            let index = modes
                .iter()
                .position(|m| *m == settings.tone_mapping_mode)
                .unwrap_or(0);
            if let Some(i) = playback_select(ui, tokens, "HDR mapping", labels[index], &labels) {
                settings.tone_mapping_mode = modes[i].into();
            }
            ui.separator();
            let modes = ["auto-safe", "software", "nvdec", "d3d11va"];
            let labels = ["Auto (recommended)", "Software", "NVDEC", "D3D11VA"];
            let index = modes
                .iter()
                .position(|m| *m == settings.decoding_mode)
                .unwrap_or(0);
            if let Some(i) = playback_select(ui, tokens, "Decoder", labels[index], &labels) {
                settings.decoding_mode = modes[i].into();
            }
            ui.separator();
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
            if wide {
                let rect = ui.min_rect();
                ui.painter().vline(
                    rect.right() + 27.,
                    rect.y_range(),
                    Stroke::new(1., tokens.divider),
                );
            } else {
                ui.add_space(16.);
            }
            let ui = &mut cols[usize::from(wide)];
            ui.spacing_mut().item_spacing = vec2(8., 2.);
            group_heading(ui, "Automation", tokens);
            for (icon, label, value) in [
                (
                    "dock.autonext",
                    "Play next episode",
                    &mut settings.auto_next,
                ),
                (
                    "dock.fast_forward",
                    "Skip intros & outros",
                    &mut settings.auto_skip_intro,
                ),
                ("repeat", "Resume playback", &mut settings.pause_info_card),
            ] {
                ui.allocate_ui_with_layout(
                    vec2(ui.available_width(), 58.),
                    Layout::left_to_right(Align::Center),
                    |ui| {
                        let (rect, _) = ui.allocate_exact_size(vec2(24., 24.), Sense::hover());
                        icons.paint_icon(ui, icon, rect, tokens.text_primary);
                        ui.add_space(6.);
                        ui.label(RichText::new(label).size(17.).color(tokens.text_primary));
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if toggle(ui, Id::new(("automation", label)), value, label, tokens)
                                .changed()
                            {
                                match icon {
                                    "dock.fast_forward" => settings.auto_skip_outro = *value,
                                    "dock.autonext" => {
                                        settings.end_of_collection_action =
                                            if *value { "home" } else { "stay" }.into()
                                    }
                                    _ => {}
                                }
                            }
                        });
                    },
                );
                if label != "Resume playback" {
                    ui.separator();
                }
            }
        });
        ui.add_space(12.);
        ui.separator();
        ui.add_space(10.);
        group_heading(ui, "Language", tokens);
        ui.columns(if wide { 2 } else { 1 }, |cols| {
            for (idx, label, options, code) in [
                (
                    0,
                    "Audio",
                    AUDIO_LANG_OPTIONS,
                    &mut settings.default_audio_lang,
                ),
                (
                    usize::from(wide),
                    "Subtitles",
                    SUB_LANG_OPTIONS,
                    &mut settings.default_sub_lang,
                ),
            ] {
                let ui = &mut cols[idx];
                ui.spacing_mut().item_spacing.x = 8.;
                let current = if label == "Subtitles" && !settings.subtitles_overlay {
                    "off"
                } else {
                    code.as_str()
                };
                let selected = options
                    .iter()
                    .find(|(key, _)| key.eq_ignore_ascii_case(current))
                    .map_or("Auto", |(_, name)| *name);
                let labels: Vec<_> = options.iter().map(|(_, name)| *name).collect();
                if let Some(i) = playback_select(ui, tokens, label, selected, &labels) {
                    *code = options[i].0.into();
                    if label == "Subtitles" {
                        settings.subtitles_overlay = code != "off";
                    }
                }
            }
        });
    });

    ui.add_space(20.0);
    group_heading(ui, "Controls & shortcuts", tokens);
    section_card(ui, tokens, |ui| {
        setting_row(
            ui,
            tokens,
            "When a video ends",
            "Applied to new sessions",
            "",
            stack_controls,
            |ui| {
                let keys = ["home", "replay", "stay"];
                let mut idx = keys
                    .iter()
                    .position(|k| *k == state.settings.end_of_collection_action)
                    .unwrap_or(0);
                if segmented_control(
                    ui,
                    Id::new("set_when_ends"),
                    &["Play next", "Repeat", "Stop"],
                    &mut idx,
                    tokens,
                ) {
                    state.settings.end_of_collection_action = keys[idx].to_string();
                    state.settings.auto_next = keys[idx] == "home";
                }
            },
        );
        row_divider(ui, tokens);
        setting_row(
            ui,
            tokens,
            "Media keys",
            "Control playback with keyboard media keys",
            "",
            false,
            |ui| {
                toggle(
                    ui,
                    Id::new("set_media_keys"),
                    &mut state.settings.system_media_controls,
                    "Media keys",
                    tokens,
                );
            },
        );
        row_divider(ui, tokens);
        setting_row(
            ui,
            tokens,
            "Confirm quit while playing",
            "Ask before closing while a video is active",
            "",
            false,
            |ui| {
                toggle(
                    ui,
                    Id::new("set_confirm_quit"),
                    &mut state.settings.confirm_quit_while_playing,
                    "Confirm quit while playing",
                    tokens,
                );
            },
        );
        row_divider(ui, tokens);
        setting_row(
            ui,
            tokens,
            "Keyboard shortcuts",
            "Press ? anywhere in the player to see them",
            "",
            false,
            |ui| {
                if action_button(ui, "View", ButtonVariant::Default, tokens).clicked() {
                    *shortcuts_open = true;
                }
            },
        );
    });
}

fn paired_groups(ui: &mut Ui, tokens: &ShellTokens, content: impl FnOnce(&mut [Ui])) {
    let wide = ui.available_width() >= 800.;
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.x = if wide { 48. } else { 8. };
        ui.columns(if wide { 2 } else { 1 }, |columns| {
            for col in columns.iter_mut() {
                col.spacing_mut().item_spacing.x = 8.;
            }
            content(columns);
            if wide {
                let a = columns[0].min_rect();
                let b = columns[1].min_rect();
                columns[0].painter().vline(
                    b.left() - 24.,
                    a.top()..=a.bottom().max(b.bottom()),
                    Stroke::new(1., tokens.divider),
                );
            }
        });
    });
}

fn settings_group(ui: &mut Ui, content: impl FnOnce(&mut Ui)) {
    ui.vertical(|ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing.y = 0.;
        content(ui);
    });
}

fn switch_row(ui: &mut Ui, tokens: &ShellTokens, label: &str, hint: &str, control: impl FnOnce(&mut Ui)) {
    ui.add_space(10.);
    ui.horizontal(|ui| {
        let width = (ui.available_width() - ui.spacing().item_spacing.x - 48.).max(100.);
        ui.vertical(|ui| {
            ui.set_width(width);
            ui.label(RichText::new(label).size(16.).color(tokens.text_primary));
            ui.add_space(4.);
            ui.label(RichText::new(hint).size(13.).color(tokens.text_secondary));
        });
        control(ui);
    });
    ui.add_space(10.);
}

fn choice_menu(ui: &mut Ui, id: Id, choices: &[&str], index: &mut usize, _tokens: &ShellTokens) -> bool {
    if let Some(i) = cnx_select(
        ui,
        id,
        ui.available_width().min(320.),
        36.,
        choices[*index],
        choices,
        false,
    ) {
        *index = i;
        true
    } else {
        false
    }
}

fn render_picture_tab(ui: &mut Ui, state: &mut ShellState, tokens: &ShellTokens, stack_controls: bool) {
    paired_groups(ui, tokens, |columns| {
        let last = columns.len() - 1;
        let ui = &mut columns[0];
        group_heading(ui, "Video processing", tokens);
        settings_group(ui, |ui| {
            setting_row(
                ui,
                tokens,
                "HDR tone-mapping",
                "Algorithm used to map 10-bit HDR onto an SDR display",
                "",
                stack_controls || ui.available_width() < 740.0,
                |ui| {
                    let keys = ["clip", "hable", "mobius", "bt.2446a", "auto"];
                    let mut idx = keys
                        .iter()
                        .position(|k| *k == state.settings.tone_mapping_mode)
                        .unwrap_or(4);
                    if choice_menu(
                        ui,
                        Id::new("set_hdr_tone_map"),
                        &["Clip", "Hable", "Mobius", "BT.2446a", "Auto"],
                        &mut idx,
                        tokens,
                    ) {
                        state.settings.tone_mapping_mode = keys[idx].to_string();
                    }
                },
            );
            row_divider(ui, tokens);
            setting_row(
                ui,
                tokens,
                "Hardware decode",
                "Use the GPU to decode video, or fall back to CPU",
                "",
                false,
                |ui| {
                    let keys = ["software", "nvdec", "d3d11va", "auto-safe"];
                    let mut idx = if state.settings.decoding_mode == "auto" {
                        3
                    } else {
                        keys.iter()
                            .position(|k| *k == state.settings.decoding_mode)
                            .unwrap_or(3)
                    };
                    if choice_menu(
                        ui,
                        Id::new("set_hw_decode"),
                        &["Software", "NVDEC", "D3D11VA", "Auto"],
                        &mut idx,
                        tokens,
                    ) {
                        state.settings.decoding_mode = keys[idx].to_string();
                    }
                },
            );
        });
        if last == 0 {
            ui.add_space(20.);
        }
        let ui = &mut columns[last];
        group_heading(ui, "Visual effects", tokens);
        settings_group(ui, |ui| {
            switch_row(
                ui,
                tokens,
                "Timeline peek thumbnails",
                "Show frame previews when hovering the seek bar",
                |ui| {
                    toggle(
                        ui,
                        Id::new("set_timeline_peek"),
                        &mut state.settings.timeline_peek,
                        "Timeline peek thumbnails",
                        tokens,
                    );
                },
            );
            row_divider(ui, tokens);
            switch_row(
                ui,
                tokens,
                "Ambiance glow",
                "Subtle warm frame glow around the video surface",
                |ui| {
                    toggle(
                        ui,
                        Id::new("set_ambiance_glow"),
                        &mut state.settings.ambiance_glow,
                        "Ambiance glow",
                        tokens,
                    );
                },
            );
        });
    });
}

fn render_audio_tab(
    ui: &mut Ui,
    state: &mut ShellState,
    tokens: &ShellTokens,
    stack_controls: bool,
    slider_is_dragging: &mut bool,
) {
    paired_groups(ui, tokens, |columns| {
        let last = columns.len() - 1;
        let ui = &mut columns[0];
        group_heading(ui, "Equalizer", tokens);
        settings_group(ui, |ui| {
            egui::Frame::NONE.inner_margin(0).show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 10.;
                let palette =
                    crate::music_eq::palette(tokens, state.settings.skin_id.eq_ignore_ascii_case("netflix"));
                *slider_is_dragging |= crate::music_eq::controls(ui, &mut state.settings.music_eq, &palette);
            });
        });
        if last == 0 {
            ui.add_space(20.);
        }
        let ui = &mut columns[last];
        group_heading(ui, "Volume & output", tokens);
        settings_group(ui, |ui| {
            setting_row(
                ui,
                tokens,
                "Default volume",
                "Starting audio level for new playback sessions",
                "",
                stack_controls,
                |ui| {
                    let mut pct = (state.settings.volume * 100.0).round() as i32;
                    let resp = percentage_slider(
                        ui,
                        Id::new("set_default_volume"),
                        &mut pct,
                        0..=100,
                        "Default volume",
                        tokens,
                    );
                    if resp.dragged() {
                        *slider_is_dragging = true;
                    }
                    if resp.changed() {
                        state.settings.volume = (pct as f64) / 100.0;
                    }
                },
            );
            row_divider(ui, tokens);
            switch_row(
                ui,
                tokens,
                "Start muted",
                "Begin playback with audio muted",
                |ui| {
                    toggle(
                        ui,
                        Id::new("set_start_muted"),
                        &mut state.settings.is_muted,
                        "Start muted",
                        tokens,
                    );
                },
            );
            row_divider(ui, tokens);
            setting_row(
                ui,
                tokens,
                "Output device",
                "Choose which audio output device Valor sends sound to",
                "",
                false,
                |ui| {
                    let mut entries: Vec<(String, String)> = Vec::new();
                    if !state.available_audio_devices.iter().any(|(n, _)| n == "auto") {
                        entries.push(("auto".into(), "Autoselect device".into()));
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
                        .unwrap_or("Autoselect device");
                    let labels: Vec<&str> = entries.iter().map(|(_, d)| d.as_str()).collect();
                    let w = ui.available_width().clamp(180.0, 280.0);
                    if let Some(idx) = cnx_select(
                        ui,
                        Id::new("set_audio_device"),
                        w,
                        34.0,
                        cur_label,
                        &labels,
                        false,
                    ) {
                        if let Some((dev_name, _)) = entries.get(idx) {
                            state.settings.audio_device = dev_name.clone();
                        }
                    }
                },
            );
        });

        ui.add_space(20.0);
        group_heading(ui, "Language", tokens);
        settings_group(ui, |ui| {
            setting_row(
                ui,
                tokens,
                "Preferred audio language",
                "Auto-select this track when a file offers it",
                "",
                false,
                |ui| {
                    if let Some(code) = render_lang_select(
                        ui,
                        Id::new("set_audio_lang"),
                        AUDIO_LANG_OPTIONS,
                        &state.settings.default_audio_lang,
                        "English",
                    ) {
                        state.settings.default_audio_lang = code.to_string();
                    }
                },
            );
        });
    });
}

fn render_subtitles_tab(
    ui: &mut Ui,
    state: &mut ShellState,
    tokens: &ShellTokens,
    stack_controls: bool,
) -> bool {
    let font_id_key = ui.scope_id().with("sub_font_family");
    let scale_id_key = ui.scope_id().with("sub_scale_pct");
    let fg_id_key = ui.scope_id().with("sub_fg_idx");
    let bg_id_key = ui.scope_id().with("sub_bg_idx");

    let mut font_name: String = ui
        .data(|d| d.get_temp(font_id_key))
        .unwrap_or_else(|| "Outfit".to_string());
    let mut scale_pct: i32 = ui.data(|d| d.get_temp(scale_id_key)).unwrap_or(100);
    let mut fg_idx: usize = ui.data(|d| d.get_temp(fg_id_key)).unwrap_or(0);
    let mut bg_idx: usize = ui.data(|d| d.get_temp(bg_id_key)).unwrap_or(0);

    let prev_temp = (font_name.clone(), scale_pct, fg_idx, bg_idx);

    let fg_colors = [
        ("White", Color32::WHITE),
        ("Yellow", Color32::from_rgb(253, 224, 71)),
        ("Green", Color32::from_rgb(134, 239, 172)),
        ("Blue", Color32::from_rgb(147, 197, 253)),
        ("Red", Color32::from_rgb(252, 165, 165)),
    ];
    let bg_options = [
        ("Clear", Color32::TRANSPARENT),
        ("Dim", Color32::from_black_alpha(120)),
        ("Box", Color32::from_black_alpha(200)),
    ];

    paired_groups(ui, tokens, |columns| {
        let last = columns.len() - 1;
        let ui = &mut columns[0];
        group_heading(ui, "Preview & language", tokens);
        settings_group(ui, |ui| {
            Frame::new()
                .inner_margin(egui::Margin::symmetric(ROW_PAD_X as i8, 18))
                .show(ui, |ui| {
                    Frame::new()
                        .fill(Color32::from_rgb(16, 22, 30))
                        .stroke(Stroke::new(1.0, tokens.card_border))
                        .corner_radius(CornerRadius::same(12))
                        .inner_margin(egui::Margin::symmetric(20, 24))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.vertical_centered(|ui| {
                                let preview_size = 15.0 * (scale_pct as f32 / 100.0);
                                let fg_col = fg_colors.get(fg_idx).map(|c| c.1).unwrap_or(Color32::WHITE);
                                let bg_col = bg_options
                                    .get(bg_idx)
                                    .map(|b| b.1)
                                    .unwrap_or(Color32::TRANSPARENT);
                                let font = match font_name.as_str() {
                                    "Mono" => crate::cnx_theme::font_mono(preview_size),
                                    "Segoe UI" => FontId::new(preview_size, FontFamily::Proportional),
                                    _ => crate::cnx_theme::font_outfit_semibold(preview_size),
                                };
                                Frame::new()
                                    .fill(bg_col)
                                    .corner_radius(CornerRadius::same(8))
                                    .inner_margin(egui::Margin::symmetric(14, 6))
                                    .show(ui, |ui| {
                                        ui.label(
                                            RichText::new("This is how your subtitles will look.")
                                                .font(font)
                                                .color(fg_col),
                                        );
                                    });
                            });
                        });
                });
            row_divider(ui, tokens);
            setting_row(
                ui,
                tokens,
                "Show subtitles",
                "Show subtitles when a video starts",
                "",
                false,
                |ui| {
                    if toggle(
                        ui,
                        Id::new("set_show_subtitles"),
                        &mut state.settings.subtitles_overlay,
                        "Show subtitles",
                        tokens,
                    )
                    .changed()
                        && state.settings.subtitles_overlay
                        && state.settings.default_sub_lang.eq_ignore_ascii_case("off")
                    {
                        state.settings.default_sub_lang = "auto".to_string();
                    }
                },
            );
            row_divider(ui, tokens);
            setting_row(
                ui,
                tokens,
                "Subtitle language",
                "Preferred subtitle track language",
                "",
                false,
                |ui| {
                    let cur = if !state.settings.subtitles_overlay
                        || state.settings.default_sub_lang.eq_ignore_ascii_case("off")
                    {
                        "off"
                    } else {
                        state.settings.default_sub_lang.as_str()
                    };
                    if let Some(code) =
                        render_lang_select(ui, Id::new("set_sub_lang"), SUB_LANG_OPTIONS, cur, "Auto")
                    {
                        state.settings.default_sub_lang = code.to_string();
                        state.settings.subtitles_overlay = code != "off";
                    }
                },
            );
        });
        if last == 0 {
            ui.add_space(20.);
        }
        let ui = &mut columns[last];
        group_heading(ui, "Appearance", tokens);
        settings_group(ui, |ui| {
            setting_row(
                ui,
                tokens,
                "Text size",
                "Subtitle scale (75%–150%)",
                "",
                stack_controls,
                |ui| {
                    let pcts = [150, 125, 100, 80];
                    let mut idx = pcts.iter().position(|p| *p == scale_pct).unwrap_or(2);
                    if choice_menu(
                        ui,
                        Id::new("set_sub_size"),
                        &["XL", "L", "M", "S"],
                        &mut idx,
                        tokens,
                    ) {
                        scale_pct = pcts[idx];
                    }
                },
            );
            row_divider(ui, tokens);
            setting_row(
                ui,
                tokens,
                "Text colour",
                "Colour for subtitle lettering",
                "",
                stack_controls,
                |ui| {
                    color_swatch_group(ui, Id::new("set_sub_colour"), &fg_colors, &mut fg_idx, tokens);
                },
            );
            row_divider(ui, tokens);
            setting_row(
                ui,
                tokens,
                "Text style",
                "Backdrop box or clear outline",
                "",
                stack_controls,
                |ui| {
                    let mut idx = bg_idx.min(2);
                    if choice_menu(
                        ui,
                        Id::new("set_sub_style"),
                        &["Clear", "Dim", "Box"],
                        &mut idx,
                        tokens,
                    ) {
                        bg_idx = idx;
                    }
                },
            );
            row_divider(ui, tokens);
            setting_row(
                ui,
                tokens,
                "Font",
                "Typeface for rendered subtitles",
                "",
                stack_controls,
                |ui| {
                    let fonts = ["Mono", "Segoe UI", "Outfit"];
                    let mut idx = fonts.iter().position(|f| *f == font_name).unwrap_or(2);
                    if choice_menu(ui, Id::new("set_sub_font"), &fonts, &mut idx, tokens) {
                        font_name = fonts[idx].to_string();
                    }
                },
            );
        });
    });
    let changed = (font_name.clone(), scale_pct, fg_idx, bg_idx) != prev_temp;
    ui.data_mut(|d| {
        d.insert_temp(font_id_key, font_name);
        d.insert_temp(scale_id_key, scale_pct);
        d.insert_temp(fg_id_key, fg_idx);
        d.insert_temp(bg_id_key, bg_idx);
    });
    changed
}

fn render_casting_tab(ui: &mut Ui, state: &mut ShellState, tokens: &ShellTokens, stack_controls: bool) {
    paired_groups(ui, tokens, |columns| {
        let last = columns.len() - 1;
        let ui = &mut columns[0];
        group_heading(ui, "Casting", tokens);
        ui.scope(|ui| crate::cast_ui::cast_options(ui, &mut state.settings.cast, tokens));

        if last == 0 {
            ui.add_space(20.);
        }
        let ui = &mut columns[last];
        group_heading(ui, "Media server", tokens);
        settings_group(ui, |ui| {
            switch_row(
                ui,
                tokens,
                "Allow adaptive transcoding",
                "Transcode shared streams on the fly when clients select a lower quality",
                |ui| {
                    toggle(
                        ui,
                        Id::new("set_stream_allow_tx"),
                        &mut state.settings.valor_share.allow_transcoding,
                        "Allow adaptive transcoding",
                        tokens,
                    );
                },
            );
            row_divider(ui, tokens);
            setting_row(
                ui,
                tokens,
                "Max streaming resolution",
                "Upper resolution limit for remote Valor peer transcodes",
                "",
                stack_controls || ui.available_width() < 640.0,
                |ui| {
                    let vals = [0u32, 2160, 1080, 720, 480, 360];
                    let mut idx = vals
                        .iter()
                        .position(|v| *v == state.settings.valor_share.max_stream_height)
                        .unwrap_or(0);
                    if choice_menu(
                        ui,
                        Id::new("set_stream_max_height"),
                        &["Original", "4K", "1080p", "720p", "480p", "360p"],
                        &mut idx,
                        tokens,
                    ) {
                        state.settings.valor_share.max_stream_height = vals[idx];
                    }
                },
            );
            row_divider(ui, tokens);
            setting_row(
                ui,
                tokens,
                "Max streaming bitrate",
                "Video bitrate cap when transcoding over LAN",
                "",
                stack_controls || ui.available_width() < 640.0,
                |ui| {
                    let vals = [0u32, 20, 12, 8, 4];
                    let mut idx = vals
                        .iter()
                        .position(|v| *v == state.settings.valor_share.max_stream_bitrate_mbps)
                        .unwrap_or(0);
                    if choice_menu(
                        ui,
                        Id::new("set_stream_max_bitrate"),
                        &["Auto", "20M", "12M", "8M", "4M"],
                        &mut idx,
                        tokens,
                    ) {
                        state.settings.valor_share.max_stream_bitrate_mbps = vals[idx];
                    }
                },
            );
            row_divider(ui, tokens);
            setting_row(
                ui,
                tokens,
                "Streaming encoder",
                "H.264 encoder used when transcoding shared Valor streams",
                "",
                stack_controls || ui.available_width() < 640.0,
                |ui| {
                    let opts = [
                        ("auto", "Auto"),
                        ("nvenc", "NVENC"),
                        ("qsv", "QSV"),
                        ("amf", "AMF"),
                        ("software", "CPU (x264)"),
                    ];
                    let cur = opts
                        .iter()
                        .find(|(c, _)| c.eq_ignore_ascii_case(&state.settings.valor_share.stream_encoder))
                        .map(|(_, l)| *l)
                        .unwrap_or("Auto");
                    let labels: Vec<&str> = opts.iter().map(|(_, l)| *l).collect();
                    let w = ui.available_width().clamp(160.0, 220.0);
                    if let Some(i) =
                        cnx_select(ui, Id::new("set_stream_encoder"), w, 34.0, cur, &labels, false)
                    {
                        state.settings.valor_share.stream_encoder = opts[i].0.to_string();
                    }
                },
            );
            row_divider(ui, tokens);
            switch_row(
                ui,
                tokens,
                "Force SDR tone-mapping",
                "Convert 10-bit HDR to BT.709 SDR during remote transcodes",
                |ui| {
                    toggle(
                        ui,
                        Id::new("set_stream_force_sdr"),
                        &mut state.settings.valor_share.stream_force_sdr,
                        "Force SDR tone-mapping",
                        tokens,
                    );
                },
            );
            row_divider(ui, tokens);
            switch_row(
                ui,
                tokens,
                "Force stereo audio",
                "Downmix surround audio to 2.0 AAC during remote transcodes",
                |ui| {
                    toggle(
                        ui,
                        Id::new("set_stream_stereo"),
                        &mut state.settings.valor_share.stream_force_stereo,
                        "Force stereo audio",
                        tokens,
                    );
                },
            );
            row_divider(ui, tokens);
            switch_row(
                ui,
                tokens,
                "Normalize streaming loudness",
                "Apply EBU R128 loudness normalization to transcoded streams",
                |ui| {
                    toggle(
                        ui,
                        Id::new("set_stream_loudnorm"),
                        &mut state.settings.valor_share.stream_normalize_loudness,
                        "Normalize streaming loudness",
                        tokens,
                    );
                },
            );
        });
    });
}

fn render_library_tab(
    ui: &mut Ui,
    state: &ShellState,
    tokens: &ShellTokens,
    icons: &IconRegistry,
) -> Option<ShellAction> {
    let mut out = None;

    paired_groups(ui, tokens, |columns| {
        let last = columns.len() - 1;
        let ui = &mut columns[0];
        group_heading(ui, "Watched folders", tokens);
        settings_group(ui, |ui| {
            Frame::new()
                .inner_margin(egui::Margin::symmetric(ROW_PAD_X as i8, ROW_PAD_Y as i8))
                .show(ui, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = vec2(10.0, 10.0);
                        if action_button(ui, "+ Add folder", ButtonVariant::Primary, tokens).clicked() {
                            out = Some(ShellAction::AddFolderPicker);
                        }
                        if action_button(ui, "Rescan all", ButtonVariant::Default, tokens).clicked() {
                            out = Some(ShellAction::ScanAllFolders);
                        }
                        if action_button(ui, "Exclude subfolder", ButtonVariant::Default, tokens).clicked() {
                            out = Some(ShellAction::ExcludeSubfolderPicker);
                        }
                    });
                });

            row_divider(ui, tokens);

            Frame::new()
                .inner_margin(egui::Margin::symmetric(ROW_PAD_X as i8, ROW_PAD_Y as i8))
                .show(ui, |ui| {
                    if state.root_folders.is_empty() {
                        ui.label(
                            RichText::new("No folders added yet.")
                                .size(13.0)
                                .color(tokens.text_secondary),
                        );
                    } else {
                        for (idx, folder) in state.root_folders.iter().enumerate() {
                            if idx > 0 {
                                ui.add_space(8.0);
                            }
                            let path_str = folder.path.display().to_string();
                            folder_row(ui, &folder.name, &path_str, false, tokens, icons, |ui| {
                                if action_button(ui, "Remove", ButtonVariant::Default, tokens).clicked() {
                                    out = Some(ShellAction::RemoveFolder(folder.path.clone()));
                                }
                                if action_button(ui, "Exclude...", ButtonVariant::Default, tokens).clicked() {
                                    out = Some(ShellAction::ExcludeSubfolderInRoot(folder.path.clone()));
                                }
                                if action_button(ui, "Rescan", ButtonVariant::Default, tokens).clicked() {
                                    out = Some(ShellAction::ScanFolder(folder.path.clone()));
                                }
                            });
                        }
                    }
                });
        });

        if last == 0 {
            ui.add_space(20.);
        }
        let ui = &mut columns[last];
        group_heading(ui, "Excluded folders", tokens);
        if state.excluded_paths.is_empty() {
            ui.label(RichText::new("No folders excluded").color(tokens.text_secondary));
        } else {
            settings_group(ui, |ui| {
                Frame::new()
                    .inner_margin(egui::Margin::symmetric(ROW_PAD_X as i8, ROW_PAD_Y as i8))
                    .show(ui, |ui| {
                        for (idx, excluded) in state.excluded_paths.iter().enumerate() {
                            if idx > 0 {
                                ui.add_space(8.0);
                            }
                            let ex_path = excluded.display().to_string();
                            let ex_name = excluded
                                .file_name()
                                .map(|s| s.to_string_lossy().into_owned())
                                .unwrap_or_else(|| ex_path.clone());
                            folder_row(ui, &ex_name, &ex_path, true, tokens, icons, |ui| {
                                if action_button(ui, "Restore", ButtonVariant::Default, tokens).clicked() {
                                    out = Some(ShellAction::IncludeSubfolder(excluded.clone()));
                                }
                            });
                        }
                    });
            });
        }
    });

    out
}

fn api_status_color(state: &ShellState, service_id: &str, tokens: &ShellTokens) -> Color32 {
    match state.api_connection_status.get(service_id) {
        Some(crate::shell::ApiConnectionStatus::Active) => Color32::from_rgb(0x34, 0xD3, 0x99),
        Some(crate::shell::ApiConnectionStatus::Invalid(_)) => Color32::from_rgb(0xF8, 0x71, 0x71),
        Some(crate::shell::ApiConnectionStatus::Unreachable(_)) => Color32::from_rgb(0xFB, 0xBF, 0x24),
        None => tokens.text_primary,
    }
}

fn any_api_checking(state: &ShellState) -> bool {
    ["tmdb", "omdb", "theintrodb", "introdb", "opensubtitles", "trakt"]
        .iter()
        .any(|id| state.api_connection_checking.contains(*id))
}

fn api_check_all_button(ui: &mut Ui, tokens: &ShellTokens, state: &ShellState, out_action: &mut ShellAction) {
    let checking = any_api_checking(state);
    if checking {
        ui.ctx().request_repaint();
    }
    let label = if checking {
        "Checking\u{2026}"
    } else {
        "Check all connections"
    };
    if action_button(ui, label, ButtonVariant::Primary, tokens).clicked() && !checking {
        *out_action = ShellAction::CheckAllApiConnections;
    }
}

fn render_integrations_tab(
    ui: &mut Ui,
    state: &mut ShellState,
    tokens: &ShellTokens,
    stack_controls: bool,
    out_action: &mut ShellAction,
) -> bool {
    let prev = (
        state.settings.opensubtitles_api_key.clone(),
        state.settings.opensubtitles_language.clone(),
        state.settings.opensubtitles_auto_download,
        state.settings.opensubtitles_hash_match,
        state.settings.discord_rpc_enabled,
        state.settings.audio_credits,
        state.settings.audio_lyrics,
        state.settings.introdb_enabled,
        state.settings.theintrodb_enabled,
    );

    settings_group(ui, |ui| {
        setting_row(
            ui,
            tokens,
            "Connection check",
            "Test enabled timestamp services and connected accounts. Green means reachable.",
            "",
            false,
            |ui| {
                api_check_all_button(ui, tokens, state, out_action);
            },
        );
    });
    ui.add_space(20.0);
    paired_groups(ui, tokens, |columns| {
        let last = columns.len() - 1;
        let ui = &mut columns[0];
        group_heading(ui, "Music and audio", tokens);
        settings_group(ui, |ui| {
            switch_row(
                ui,
                tokens,
                "MusicBrainz and Cover Art Archive",
                "Look up artists, albums and covers when you request song details.",
                |ui| {
                    toggle(
                        ui,
                        Id::new("audio_credits"),
                        &mut state.settings.audio_credits,
                        "Music credits",
                        tokens,
                    );
                },
            );
            row_divider(ui, tokens);
            switch_row(
                ui,
                tokens,
                "LRCLIB",
                "Search for lyrics on request. Embedded tags and local artwork work offline.",
                |ui| {
                    toggle(
                        ui,
                        Id::new("audio_lyrics"),
                        &mut state.settings.audio_lyrics,
                        "Lyrics",
                        tokens,
                    );
                },
            );
        });
        ui.add_space(20.);
        group_heading(ui, "Trakt.tv", tokens);
        settings_group(ui, |ui| {
            switch_row(
                ui,
                tokens,
                "Scrobble watched items",
                "Automatically mark movies & episodes watched on Trakt",
                |ui| {
                    toggle(
                        ui,
                        Id::new("set_trakt_scrobble"),
                        &mut state.settings.trakt_scrobble,
                        "Scrobble watched items",
                        tokens,
                    );
                },
            );
            row_divider(ui, tokens);
            switch_row(
                ui,
                tokens,
                "Sync ratings",
                "Keep ratings in sync with your Trakt account",
                |ui| {
                    toggle(
                        ui,
                        Id::new("set_trakt_ratings"),
                        &mut state.settings.trakt_sync_ratings,
                        "Sync ratings",
                        tokens,
                    );
                },
            );
            row_divider(ui, tokens);
            // Show an editable username only during setup.
            setting_row_colored(
                ui,
                tokens,
                "Trakt account",
                if !state.settings.trakt_access_token.trim().is_empty() {
                    ""
                } else {
                    "Connect with a device code at trakt.tv/activate"
                },
                "",
                state.settings.trakt_access_token.trim().is_empty(),
                if state.api_connection_status.get("trakt")
                    == Some(&crate::shell::ApiConnectionStatus::Active)
                    || (!state.settings.trakt_access_token.trim().is_empty()
                        && !state.api_connection_status.contains_key("trakt"))
                {
                    Color32::from_rgb(0x34, 0xD3, 0x99)
                } else if state.api_connection_status.contains_key("trakt") {
                    Color32::from_rgb(0xF8, 0x71, 0x71)
                } else {
                    tokens.text_primary
                },
                |ui| {
                    let connected = !state.settings.trakt_access_token.trim().is_empty();
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        let edit_id = Id::new("edit_trakt_username");
                        let editing = ui.data(|d| d.get_temp::<bool>(edit_id)).unwrap_or_default();
                        if !connected || editing {
                            styled_text_input(
                                ui,
                                Id::new("set_trakt_username"),
                                &mut state.settings.trakt_username,
                                "Username (optional)",
                                false,
                                170.,
                                tokens,
                            );
                        }
                        if connected {
                            let username = state.settings.trakt_username.trim();
                            let status = if username.is_empty() {
                                "Connected".to_owned()
                            } else {
                                format!("@{username}")
                            };
                            let label = if editing { "Done".to_owned() } else { status };
                            if ui
                                .add(
                                    egui::Button::new(RichText::new(label).color(tokens.success))
                                        .frame(false),
                                )
                                .on_hover_text("Edit Trakt username")
                                .clicked()
                            {
                                ui.data_mut(|d| d.insert_temp(edit_id, !editing));
                            }
                            if action_button(ui, "Disconnect", ButtonVariant::Danger, tokens).clicked() {
                                *out_action = ShellAction::DisconnectTrakt;
                            }
                        } else if let Some((user_code, _device_code, verify_url)) =
                            state.trakt_device_code.clone()
                        {
                            ui.label(
                                RichText::new(format!("Code {user_code} — {verify_url}"))
                                    .size(12.5)
                                    .color(tokens.text_secondary),
                            );
                            if action_button(ui, "Verify activation", ButtonVariant::Primary, tokens)
                                .clicked()
                            {
                                *out_action = ShellAction::PollTraktDeviceToken;
                            }
                            if action_button(ui, "Cancel", ButtonVariant::Default, tokens).clicked() {
                                state.trakt_device_code = None;
                                state.trakt_status_msg = Some("Trakt activation cancelled.".to_string());
                            }
                        } else {
                            if action_button(ui, "Connect Trakt", ButtonVariant::Primary, tokens).clicked() {
                                *out_action = ShellAction::StartTraktDeviceAuth;
                            }
                        }
                    });
                    if let Some(msg) = &state.trakt_status_msg {
                        ui.add_space(6.0);
                        ui.label(
                            RichText::new(msg.as_str())
                                .size(12.5)
                                .color(tokens.text_secondary),
                        );
                    }
                },
            );
        });
        if last == 0 {
            ui.add_space(20.);
        }
        let ui = &mut columns[last];
        group_heading(ui, "Metadata", tokens);
        settings_group(ui, |ui| {
            switch_row(
                ui,
                tokens,
                "Enable TMDB metadata",
                "Fetch artwork and episode metadata automatically",
                |ui| {
                    toggle(
                        ui,
                        Id::new("set_tmdb_enabled"),
                        &mut state.settings.tmdb_enabled,
                        "Enable TMDB metadata",
                        tokens,
                    );
                },
            );
            row_divider(ui, tokens);
            setting_row_colored(
                ui,
                tokens,
                "TMDB API Key",
                // No description when TMDB is verified active (green label).
                if state.api_connection_status.get("tmdb") == Some(&crate::shell::ApiConnectionStatus::Active)
                {
                    ""
                } else {
                    "Your v3 API key or v4 Read Access Token (masked and stored locally)"
                },
                "",
                false,
                api_status_color(state, "tmdb", tokens),
                |ui| {
                    styled_text_input(
                        ui,
                        Id::new("set_tmdb_api_key"),
                        &mut state.settings.tmdb_api_key,
                        "Enter TMDB key or read token...",
                        true,
                        250.0,
                        tokens,
                    );
                },
            );
            row_divider(ui, tokens);
            setting_row_colored(
                ui,
                tokens,
                "OMDb API Key",
                if state.api_connection_status.get("omdb") == Some(&crate::shell::ApiConnectionStatus::Active)
                {
                    ""
                } else {
                    "Optional OMDb API key for IMDb ratings (stored locally)"
                },
                "",
                false,
                api_status_color(state, "omdb", tokens),
                |ui| {
                    styled_text_input(
                        ui,
                        Id::new("set_omdb_api_key"),
                        &mut state.settings.omdb_api_key,
                        "Enter OMDb API key...",
                        true,
                        250.0,
                        tokens,
                    );
                },
            );
            row_divider(ui, tokens);
            for (id, name, hint) in [
                (
                    "theintrodb",
                    "TheIntroDB v4",
                    "Intro, recap, preview and credits by media ID. No key required.",
                ),
                (
                    "introdb",
                    "IntroDB",
                    "IMDb-based timestamps and post-credits scenes. No key required.",
                ),
            ] {
                if id == "introdb" {
                    row_divider(ui, tokens);
                }
                let color = api_status_color(state, id, tokens);
                let enabled = if id == "introdb" {
                    &mut state.settings.introdb_enabled
                } else {
                    &mut state.settings.theintrodb_enabled
                };
                setting_row_colored(ui, tokens, name, hint, "", false, color, |ui| {
                    toggle(ui, Id::new(("segment_provider", id)), enabled, name, tokens);
                });
            }
        });

        ui.add_space(20.0);
        group_heading(ui, "OpenSubtitles & Discord", tokens);
        settings_group(ui, |ui| {
            setting_row_colored(
                ui,
                tokens,
                "OpenSubtitles API Key",
                if state.api_connection_status.get("opensubtitles")
                    == Some(&crate::shell::ApiConnectionStatus::Active)
                {
                    ""
                } else {
                    "Your OpenSubtitles.com REST API key (stored locally)"
                },
                "",
                false,
                api_status_color(state, "opensubtitles", tokens),
                |ui| {
                    styled_text_input(
                        ui,
                        Id::new("set_osub_api_key"),
                        &mut state.settings.opensubtitles_api_key,
                        "Enter OpenSubtitles API key...",
                        true,
                        250.0,
                        tokens,
                    );
                },
            );
            row_divider(ui, tokens);
            setting_row(
                ui,
                tokens,
                "OpenSubtitles language",
                "Default subtitle download language",
                "",
                stack_controls,
                |ui| {
                    let langs = ["English (en)", "Japanese (ja)", "Spanish (es)"];
                    let mut idx = langs
                        .iter()
                        .position(|l| *l == state.settings.opensubtitles_language)
                        .unwrap_or(0);
                    if choice_menu(
                        ui,
                        Id::new("set_osub_lang"),
                        &["English", "Japanese", "Spanish"],
                        &mut idx,
                        tokens,
                    ) {
                        state.settings.opensubtitles_language = langs[idx].to_string();
                    }
                },
            );
            row_divider(ui, tokens);
            switch_row(
                ui,
                tokens,
                "Auto-download subtitles",
                "Automatically fetch missing subtitles on playback",
                |ui| {
                    toggle(
                        ui,
                        Id::new("set_osub_auto_dl"),
                        &mut state.settings.opensubtitles_auto_download,
                        "Auto-download subtitles",
                        tokens,
                    );
                },
            );
            row_divider(ui, tokens);
            switch_row(
                ui,
                tokens,
                "Hash matching",
                "Prefer exact file-hash subtitle matches",
                |ui| {
                    toggle(
                        ui,
                        Id::new("set_osub_hash"),
                        &mut state.settings.opensubtitles_hash_match,
                        "Hash matching",
                        tokens,
                    );
                },
            );
            row_divider(ui, tokens);
            switch_row(
                ui,
                tokens,
                "Discord Rich Presence",
                "Show active movie or episode in your Discord status",
                |ui| {
                    toggle(
                        ui,
                        Id::new("set_discord_rpc"),
                        &mut state.settings.discord_rpc_enabled,
                        "Discord Rich Presence",
                        tokens,
                    );
                },
            );
        });
    });
    (
        &state.settings.opensubtitles_api_key,
        &state.settings.opensubtitles_language,
        state.settings.opensubtitles_auto_download,
        state.settings.opensubtitles_hash_match,
        state.settings.discord_rpc_enabled,
        state.settings.audio_credits,
        state.settings.audio_lyrics,
        state.settings.introdb_enabled,
        state.settings.theintrodb_enabled,
    ) != (
        &prev.0, &prev.1, prev.2, prev.3, prev.4, prev.5, prev.6, prev.7, prev.8,
    )
}

fn render_permissions(ui: &mut Ui, state: &mut ShellState, tokens: &ShellTokens, action: &mut ShellAction) {
    let button =
        |ui: &mut Ui, label: &str| action_button(ui, label, ButtonVariant::Default, tokens).clicked();
    paired_groups(ui, tokens, |columns| {
        let last = columns.len() - 1;
        let ui = &mut columns[0];
        group_heading(ui, "Local network", tokens);
        settings_group(ui, |ui| {
            Frame::new().inner_margin(16).show(ui,|ui|{
                ui.set_width(ui.available_width());
                ui.label(RichText::new("Discovery, casting and hosting").strong().size(16.));
                let receivers=state.cast_devices.iter().filter(|d|d.protocol!=valor_cast::CastProtocol::WebReceiver).count();
                let status=if state.network_scanning_lan || state.cast_snapshot.scanning {"Searching…".into()}
                    else if !state.discovered_valor_peers.is_empty() || receivers>0 {
                        format!("{} Valor peers · {} known cast devices",state.discovered_valor_peers.len(),receivers)
                    } else if state.network_lan_scan_done {"No replies. Check network access and make sure both devices are on the same network.".into()}
                    else {"Scan to check for nearby devices. Your system may request local network access.".into()};
                ui.label(RichText::new(status).color(tokens.text_secondary));
                if let Some(error)=&state.lan_access_error {ui.colored_label(tokens.danger_text,error);}
                #[cfg(target_os="macos")]
                ui.label("If access was denied, enable Valor in Privacy & Security → Local Network, then scan again.");
                ui.label(if state.share_server_url.is_some() {"Hosting · Listening"} else if state.settings.valor_share.enabled {"Hosting · Not listening"} else {"Hosting · Off"});
                ui.add_space(6.);
                ui.horizontal_wrapped(|ui|{
                    for (name,id) in [("Scan devices","scan"),("Network settings","network"),("Firewall","firewall")] {
                        if button(ui,name){*action=ShellAction::Permission(id);}
                    }
                });
                #[cfg(windows)] {
                    ui.add_space(8.);
                    ui.label("Allow this copy of Valor to receive TCP streams and UDP discovery (9473–9474) from the local subnet on private networks only. Windows will ask for administrator approval.");
                    ui.horizontal_wrapped(|ui|{
                        if button(ui,"Allow private LAN"){*action=ShellAction::Permission("allow");}
                        if button(ui,"Remove Valor rules"){*action=ShellAction::Permission("remove");}
                    });
                }
                if !state.permission_message.is_empty(){ui.label(&state.permission_message);}
            });
        });
        if last == 0 {
            ui.add_space(20.);
        }
        let ui = &mut columns[last];
        group_heading(ui, "Background and startup", tokens);
        settings_group(ui, |ui| {
            setting_row(
                ui,
                tokens,
                "Run in background",
                "Close to the tray and keep the server and peer discovery running. Use Quit Valor to exit.",
                "",
                false,
                |ui| {
                    let mut bg = state.settings.valor_share.run_in_background;
                    if toggle(
                        ui,
                        Id::new("set_run_in_background"),
                        &mut bg,
                        "Run in background",
                        tokens,
                    )
                    .changed()
                    {
                        state.settings.valor_share.run_in_background = bg;
                        *action = ShellAction::SaveValorShareSettings;
                    }
                },
            );
            row_divider(ui, tokens);
            setting_row(
                ui,
                tokens,
                "Start at sign-in",
                "Launch Valor automatically when you sign in.",
                "",
                false,
                |ui| {
                    let mut autostart = state.settings.valor_share.start_at_sign_in;
                    if toggle(
                        ui,
                        Id::new("set_start_at_sign_in"),
                        &mut autostart,
                        "Start at sign-in",
                        tokens,
                    )
                    .changed()
                    {
                        state.settings.valor_share.start_at_sign_in = autostart;
                        *action = ShellAction::SaveValorShareSettings;
                    }
                },
            );

            Frame::new().inner_margin(12).show(ui, |ui| {
                ui.label(if state.tray_ready {
                    "Background icon active"
                } else if state.settings.valor_share.run_in_background {
                    "Background icon unavailable · Closing will quit Valor"
                } else {
                    "Background operation off"
                });
                ui.label(format!("Startup · {}", state.login_status));
                ui.horizontal_wrapped(|ui| {
                    if button(ui, "Startup settings") {
                        *action = ShellAction::Permission("startup");
                    }
                    if button(ui, "Refresh") {
                        *action = ShellAction::Permission("refresh");
                    }
                    if state.tray_ready && button(ui, "Quit Valor") {
                        *action = ShellAction::QuitApplication;
                    }
                });
            });
        });
        ui.add_space(14.);
    });
    group_heading(ui, "Files and removable drives", tokens);
    settings_group(ui, |ui| {
        Frame::new().inner_margin(16).show(ui,|ui|{
            ui.set_width(ui.available_width());
            #[cfg(windows)]
            ui.label("For restricted folders, check the Security tab in File Explorer properties.");
            ui.label("Reconnect missing drives or select a folder again to restore access. Retry checks the folder and rescans it.");
            for root in &state.root_folders {
                ui.separator();
                ui.label(RichText::new(root.path.display().to_string()).strong());
                ui.label(state.scan_status.get(&root.path).map(String::as_str).unwrap_or("Not checked"));
                if button(ui,"Retry"){*action=ShellAction::ScanFolder(root.path.clone());}
            }
            ui.horizontal_wrapped(|ui|{
                if button(ui,"Choose folder"){*action=ShellAction::AddFolderPicker;}
                if button(ui,"File privacy"){*action=ShellAction::Permission("files");}
            });
        });
    });
}

fn render_general_tab(
    ui: &mut Ui,
    state: &mut ShellState,
    tokens: &ShellTokens,
    stack_controls: bool,
    confirm_dialog: &mut Option<ConfirmDialogKind>,
) -> Option<ShellAction> {
    let mut out_action = None;
    ui.horizontal_wrapped(|ui| {
        if action_button(ui, "Replay quick tour", ButtonVariant::Default, tokens).clicked() {
            state.settings_modal_open = false;
            state.tour.start();
        }
        if !state.settings.valor_share.run_in_background
            && action_button(ui, "Quit Valor", ButtonVariant::Default, tokens).clicked()
        {
            out_action = Some(ShellAction::QuitApplication);
        }
    });
    ui.add_space(16.);
    group_heading(ui, "Appearance", tokens);
    settings_group(ui, |ui| {
        Frame::new()
            .inner_margin(egui::Margin::symmetric(ROW_PAD_X as i8, ROW_PAD_Y as i8))
            .show(ui, |ui| {
                out_action = appearance(ui, state, tokens);
            });
        row_divider(ui, tokens);
        setting_row(
            ui,
            tokens,
            "Interface text size",
            "Interface font scaling",
            "",
            stack_controls,
            |ui| {
                let vals = [120u8, 110, 100, 90];
                let mut idx = vals
                    .iter()
                    .position(|v| *v == state.settings.text_scale_pct)
                    .unwrap_or(2);
                if choice_menu(
                    ui,
                    Id::new("set_interface_text_size"),
                    &["120%", "110%", "100%", "90%"],
                    &mut idx,
                    tokens,
                ) {
                    state.settings.text_scale_pct = vals[idx];
                }
            },
        );
    });

    ui.add_space(20.0);
    paired_groups(ui, tokens, |columns| {
        let last = columns.len() - 1;
        let ui = &mut columns[0];
        group_heading(ui, "Privacy", tokens);
        settings_group(ui, |ui| {
            setting_row(
                ui,
                tokens,
                "Clear watch history",
                "Removes watch history and recents",
                "",
                stack_controls,
                |ui| {
                    if action_button(ui, "Clear watch history", ButtonVariant::Danger, tokens).clicked() {
                        *confirm_dialog = Some(ConfirmDialogKind::ClearWatchHistory);
                    }
                },
            );
            row_divider(ui, tokens);
            setting_row(
                ui,
                tokens,
                "Clear all resume positions",
                "Reset every video to start from the beginning",
                "",
                stack_controls,
                |ui| {
                    if action_button(ui, "Clear all resume positions", ButtonVariant::Danger, tokens)
                        .clicked()
                    {
                        *confirm_dialog = Some(ConfirmDialogKind::ClearResumePositions);
                    }
                },
            );
        });

        ui.add_space(20.0);
        #[cfg(windows)]
        settings_group(ui, |ui| {
            setting_row(
                ui,
                tokens,
                "Open with Valor",
                "Bind Windows 'Open with' and media formats to the native Rust player",
                "",
                stack_controls,
                |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        if action_button(ui, "Repair Open With", ButtonVariant::Primary, tokens).clicked() {
                            out_action = Some(ShellAction::RegisterFileAssociations);
                        }
                        if action_button(ui, "Default Apps…", ButtonVariant::Default, tokens).clicked() {
                            out_action = Some(ShellAction::OpenDefaultAppsSettings);
                        }
                        if state.settings.valor_share.run_in_background
                            && action_button(ui, "Quit Valor", ButtonVariant::Danger, tokens).clicked()
                        {
                            out_action = Some(ShellAction::QuitApplication);
                        }
                    });
                },
            );
        });
        if last == 0 {
            ui.add_space(20.);
        }
        let ui = &mut columns[last];
        group_heading(ui, "About", tokens);
        settings_group(ui, |ui| {
            setting_row(ui, tokens, "Valor", "Version 0.1.0", "", false, |ui| {
                if action_button(ui, "Reset defaults", ButtonVariant::Danger, tokens).clicked() {
                    *confirm_dialog = Some(ConfirmDialogKind::ResetDefaults);
                }
            });
        });
    });
    out_action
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
    ui.allocate_ui_with_layout(vec2(total_w, MIN_HIT_TARGET), Layout::left_to_right(Align::Center), |ui| {
        ui.spacing_mut().item_spacing.x = gap;
        let reveal_id = id.with("revealed");
        let revealed = ui.data(|d| d.get_temp::<bool>(reveal_id)).unwrap_or(false);
        let border = if ui.memory(|m| m.has_focus(id)) { tokens.accent } else { tokens.field_border };
        let frame = Frame::new().fill(tokens.field_fill).corner_radius(8)
            .stroke(Stroke::new(1., border)).inner_margin(egui::Margin::symmetric(10, 0));
        ui.add_sized(vec2(field_w, MIN_HIT_TARGET), egui::TextEdit::singleline(value)
            .id(id).password(masked && !revealed).frame(frame)
            .text_color(tokens.text_primary).vertical_align(Align::Center)
            .hint_text(RichText::new(hint).color(tokens.text_secondary)));
        if masked {
            let (rect, response) = ui.allocate_exact_size(vec2(paste_w, MIN_HIT_TARGET), Sense::click());
            crate::icons::paint_asset(ui.painter(), Rect::from_center_size(rect.center(), vec2(21., 21.)),
                if revealed { "eye-slash" } else { "eye" }, tokens.text_secondary);
            let response = response.on_hover_cursor(CursorIcon::PointingHand);
            if response.on_hover_text(if revealed { "Hide key" } else { "Show key to select and copy" }).clicked() {
                ui.data_mut(|d| d.insert_temp(reveal_id, !revealed));
            }
        }
        // Icon-only paste: clipboard glyph drawn as shapes, transparent by
        // default with only a soft hover tint — no background, no border.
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
        crate::icons::paint_asset(ui.painter(), Rect::from_center_size(paste_rect.center(), vec2(21., 21.)), "clipboard", pcol);
        paste_clicked = paste_resp.clicked();
    });
    if paste_clicked {
        ui.memory_mut(|m| m.request_focus(id));
        ui.ctx().send_viewport_cmd(egui::ViewportCommand::RequestPaste);
    }
}

fn render_confirmation_dialog(
    ui: &mut Ui,
    state: &mut ShellState,
    tokens: &ShellTokens,
    kind: ConfirmDialogKind,
    confirm_dialog: &mut Option<ConfirmDialogKind>,
    saved_until: &mut Option<Instant>,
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
            "This resets playback progress for every video so each one starts from the beginning.",
            "Clear resume positions",
        ),
        ConfirmDialogKind::ResetDefaults => (
            "Reset settings to defaults?",
            "All playback, picture, audio, subtitle and appearance settings will return to their default values.",
            "Reset defaults",
        ),
    };

    egui::Area::new(Id::new("settings_confirm_backdrop"))
        .order(egui::Order::Foreground)
        .fixed_pos(screen.min)
        .show(ui.ctx(), |ui| {
            let (_, resp) = ui.allocate_exact_size(screen.size(), Sense::click());
            ui.painter()
                .rect_filled(screen, CornerRadius::ZERO, Color32::from_black_alpha(165));
            if resp.clicked() {
                *confirm_dialog = None;
            }
        });

    let modal_w = 440.0_f32.min(screen.width() - 32.0);
    egui::Area::new(Id::new("settings_confirm_modal"))
        .order(egui::Order::Tooltip)
        .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
        .show(ui.ctx(), |ui| {
            Frame::new()
                .fill(tokens.card_fill)
                .stroke(Stroke::new(1.0, tokens.card_border))
                .corner_radius(CornerRadius::same(18))
                .inner_margin(24.0)
                .show(ui, |ui| {
                    ui.set_width(modal_w - 48.0);
                    ui.label(
                        RichText::new(title)
                            .size(18.0)
                            .strong()
                            .color(tokens.text_primary),
                    );
                    ui.add_space(8.0);
                    ui.label(
                        RichText::new(body)
                            .size(13.5)
                            .color(tokens.text_secondary),
                    );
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
                                    state.settings = valor_core::settings::Settings::default();
                                    let _ = state.settings.save();
                                    *saved_until =
                                        Some(Instant::now() + Duration::from_millis(1600));
                                }
                            }
                            *confirm_dialog = None;
                        }
                        if action_button(ui, "Cancel", ButtonVariant::Default, tokens).clicked() {
                            *confirm_dialog = None;
                        }
                    });
                });
        });

    out
}

fn render_shortcuts_dialog(ui: &mut Ui, tokens: &ShellTokens, shortcuts_open: &mut bool) {
    let screen = ui.ctx().content_rect();
    let modal_w = 680.0_f32.min(screen.width() - 32.0);

    egui::Area::new(Id::new("cnx_shortcuts_backdrop"))
        .order(egui::Order::Foreground)
        .fixed_pos(screen.min)
        .show(ui.ctx(), |ui| {
            let (_, resp) = ui.allocate_exact_size(screen.size(), Sense::click());
            ui.painter()
                .rect_filled(screen, CornerRadius::ZERO, Color32::from_black_alpha(165));
            if resp.clicked() {
                *shortcuts_open = false;
            }
        });

    egui::Area::new(Id::new("cnx_shortcuts_modal"))
        .order(egui::Order::Tooltip)
        .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
        .show(ui.ctx(), |ui| {
            Frame::new()
                .fill(tokens.card_fill)
                .stroke(Stroke::new(1.0, tokens.card_border))
                .corner_radius(CornerRadius::same(18))
                .inner_margin(24.0)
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
                            if action_button(ui, "Close", ButtonVariant::Default, tokens).clicked() {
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
}

fn shortcut_group(ui: &mut Ui, tokens: &ShellTokens, title: &str, rows: &[(&str, &[&str])]) {
    ui.label(
        RichText::new(title)
            .size(13.5)
            .strong()
            .color(tokens.accent),
    );
    ui.add_space(8.0);
    for &(label, keys) in rows {
        ui.horizontal(|ui| {
            ui.label(RichText::new(label).size(13.0).color(tokens.text_primary));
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

fn render_saved_toast(ui: &Ui, bounds: Rect, tokens: &ShellTokens, until: Instant) {
    let remaining = until.saturating_duration_since(Instant::now());
    ui.ctx()
        .request_repaint_after(remaining.min(Duration::from_millis(120)));

    let toast_w = 108.0_f32;
    let toast_h = 38.0_f32;
    let pos = pos2(
        bounds.max.x - toast_w - 24.0,
        bounds.max.y - toast_h - 24.0,
    );

    egui::Area::new(Id::new("settings_saved_toast"))
        .order(egui::Order::Tooltip)
        .fixed_pos(pos)
        .show(ui.ctx(), |ui| {
            let (r, _) = ui.allocate_exact_size(vec2(toast_w, toast_h), Sense::hover());
            ui.painter().rect(
                r,
                CornerRadius::same(CONTROL_RADIUS),
                tokens.card_fill,
                Stroke::new(1.0, tokens.card_border),
                StrokeKind::Inside,
            );
            ui.painter().text(
                pos2(r.left() + 18.0, r.center().y),
                Align2::LEFT_CENTER,
                "Saved",
                FontId::new(13.0, FontFamily::Proportional),
                tokens.text_primary,
            );
        });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shell::{ShellAction, ShellRenderer};
    use crate::shell_state::NavItem;

    #[test]
    fn credential_text_is_centered_in_its_field() {
        let ctx = egui::Context::default();
        let tokens = ShellTokens::from_skin_id("netflix");
        for (masked, sample) in [(true, ""), (true, "example"), (false, "username")] {
            let mut value = sample.to_owned();
            let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
                styled_text_input(ui, Id::new(("field_test", sample)), &mut value, "API key", masked, 240., &tokens);
            });
            output.textures_delta.clear();
            let field = output.shapes.iter().find_map(|s| match &s.shape {
                egui::Shape::Rect(r) if r.rect.width() > 200. => Some(r.rect), _ => None,
            }).unwrap();
            let text_y = output.shapes.iter().find_map(|s| match &s.shape {
                egui::Shape::Text(t) if !t.galley.text().is_empty() => Some(t.pos.y + t.galley.size().y / 2.),
                _ => None,
            }).unwrap();
            assert!((field.center().y - text_y).abs() < 2., "text at {text_y}, field {field:?}");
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
    fn modal_categories_include_permissions() {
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
                "general", "permissions"
            ]
        );
    }

    #[test]
    fn headless_settings_modal_renders_all_tabs_and_sizes() {
        let ctx = egui::Context::default();
        let tokens = ShellTokens::from_skin_id("cnx");
        let icons = IconRegistry::new();

        for (w, h, zoom, tab) in [
            (1280.0, 800.0, 1.0, 0),
            (560.0, 660.0, 1.0, 0),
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
        ].into_iter().chain((0..SETTINGS_CATEGORIES.len()).map(|tab| (960., 600., 1., tab))) {
            ctx.set_zoom_factor(zoom);
            let mut state = ShellState::new();
            state.selected_nav = NavItem::Home;
            state.settings_modal_open = true;
            state.settings_section = tab;
            if w == 960. { state.settings.skin_id = "netflix".into(); }

            let raw_input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(w / zoom, h / zoom))),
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
}
