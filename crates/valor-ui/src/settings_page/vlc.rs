use super::*;
use crate::skins::vlc::catalog;

fn search_matches(input: &str) -> Vec<(usize, &'static str)> {
    let mut hits = super::search_matches(input);
    let query = input.trim().to_lowercase();
    if query.is_empty() { return hits; }
    for &(tab, _, label, key) in catalog::ROWS {
        let title = if tab == 1 { "Video" } else { SETTINGS_CATEGORIES[tab].title };
        if catalog::matches(&query, title, label, key) && !hits.contains(&(tab, label)) {
            hits.push((tab, label));
        }
    }
    hits.sort_by_key(|(_, label)| !label.eq_ignore_ascii_case(&query));
    hits
}

#[test]
fn vlc_catalog_search() {
    assert_eq!(search_matches(" Clear  HISTORY ").first(), Some(&(7, "Clear watch history")));
    assert_eq!(search_matches("video crop").first(), Some(&(1, "Crop")));
    assert!(search_matches("input-fast-seek").contains(&(0, "Seek precisely")));
    assert!(search_matches("   ").is_empty());
    for &(tab, _, label, _) in catalog::ROWS {
        assert!(search_matches(label).contains(&(tab, label)), "{label}");
    }
}
use chrome::{
    accent_button, accent_swatch_bar, advanced_options_bar, amber_segmented, dark_button,
    dark_input, dark_select, kv_row, rect_toggle, section_title, sidebar_item,
    subtle_divider, tick_slider, vertical_eq_panel, SettingsPalette, ACCENT_SWATCHES,
};
#[test]
fn vlc_catalog_history_navigation() {
    let ctx = egui::Context::default();
    crate::cnx_theme::install_cnx_fonts(&ctx);
    let tokens = ShellTokens::from_skin_id("vlc");
    let icons = IconRegistry::new();
    let mut state = ShellState::new();
    state.settings.skin_id = "vlc".into();
    state.settings_reduce_motion = true;
    state.open_settings();
    state.settings_section = 0;
    state.settings_search = "clear history".into();
    let mut pos = egui::Pos2::ZERO;
    let mut visible = false;
    for frame in 0..12 {
        let mut events = vec![egui::Event::PointerMoved(pos)];
        if matches!(frame, 2 | 3) {
            events.push(egui::Event::PointerButton { pos, button: egui::PointerButton::Primary,
                pressed: frame == 2, modifiers: Default::default() });
        }
        let mut out = ctx.run_ui(egui::RawInput {
            screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(1040., 680.))),
            time: Some(frame as f64 * 0.1), events, ..Default::default()
        }, |ui| { render(ui, &mut state, &tokens, &icons); });
        for shape in &out.shapes {
            if let egui::Shape::Text(t) = &shape.shape {
                let center = t.pos + t.galley.size() * 0.5;
                if frame < 2 && t.galley.text().contains("Clear watch history") {
                    pos = center;
                }
                if frame > 3 && t.galley.text() == "Clear history" && shape.clip_rect.contains(center) {
                    visible = true;
                }
            }
        }
        out.textures_delta.clear();
    }
    assert_eq!(state.settings_section, 7);
    assert!(state.settings_search.is_empty() && visible);
}

pub(super) fn appearance_with_icons(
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

    if !settings.skin_id.eq_ignore_ascii_case("netflix") {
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
                "Accent color",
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

            let mut bg = tokens.window_bg;
            let bg_resp = outline_icon_button(
                ui,
                tokens,
                icons,
                Some("settings.eyedropper"),
                "Background",
                124.0,
            );
            egui::Popup::menu(&bg_resp)
                .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
                .show(|ui| {
                    if egui::color_picker::color_picker_color32(
                        ui,
                        &mut bg,
                        egui::color_picker::Alpha::Opaque,
                    ) {
                        settings.theme_background = hex(bg);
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
    }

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

fn tab_content(pane: Rect) -> Rect {
    Rect::from_center_size(pane.center(), vec2(pane.width().min(848.), pane.height()))
}

#[test]
fn vlc_tab_content_only_caps_width() {
    for width in [3440., 1280., 640., 360.] {
        let pane = Rect::from_min_size(pos2(416., 40.), vec2(width, 1080.));
        let content = tab_content(pane);
        assert_eq!(content.center(), pane.center());
        assert_eq!(content.size(), vec2(width.min(848.), 1080.));
    }
}

pub(super) fn render(
    ui: &mut Ui,
    state: &mut ShellState,
    tokens: &ShellTokens,
    icons: &IconRegistry,
) -> ShellAction {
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

    let theme = crate::shell::vlc::shell_palette(ui, state);
    let tk = theme.tokens;
    let mut page_tokens = tokens.clone();
    page_tokens.is_light_mode = !theme.is_dark;
    let mut pal = SettingsPalette::resolve(&page_tokens, Some(tk.accent_main));
    pal.window_bg = tk.bg_b1;
    pal.sidebar_bg = tk.bg_a5;
    pal.nav_active_bg = tk.bg_a1;
    pal.nav_hover_bg = tk.bg_a3;
    pal.surface_elevated = tk.bg_a4;
    pal.surface_hover = tk.bg_a1;
    pal.input_bg = tk.bg_b2;
    pal.divider = tk.divider_dim;
    pal.border = tk.divider_dim;
    pal.border_strong = tk.divider_bright;
    pal.text_primary = tk.fg_2;
    pal.text_label = tk.fg_a1;
    pal.text_muted = tk.fg_a3;
    pal.accent_tint = tk.bg_accent_bright;
    pal.apply_to_shell_tokens(&mut page_tokens);
    let mt = &page_tokens;
    let frame_rect = window_rect;
    ui.painter().rect_filled(frame_rect, 0, tk.bg_b1);
    let wide = frame_rect.width() >= 620.;
    let sidebar_w = 200.;
    let (sidebar_rect, right_rect) = if wide {
        let s = Rect::from_min_max(
            frame_rect.min,
            pos2(frame_rect.left() + sidebar_w, frame_rect.max.y),
        );
        let r = Rect::from_min_max(
            pos2(frame_rect.left() + sidebar_w, frame_rect.min.y),
            frame_rect.max,
        );
        (Some(s), r)
    } else {
        (None, frame_rect)
    };

    let mut target: Option<&'static str> = None;
    let search_id = Id::unique("settings_search");
    super::focus_settings_search(ui);

    if let Some(s_rect) = sidebar_rect {
        ui.painter().rect_filled(s_rect, 0, pal.sidebar_bg);
        ui.painter()
            .vline(s_rect.right() - 0.5, s_rect.y_range(), Stroke::new(1.0, tk.divider_bright));

        let mut s_ui = ui.new_child(egui::UiBuilder::new().max_rect(s_rect));
        s_ui.set_clip_rect(s_rect.intersect(ui.clip_rect()));

        Frame::new()
            .inner_margin(egui::Margin {
                left: 12,
                right: 12,
                top: 12,
                bottom: 10,
            })
            .show(&mut s_ui, |ui| {
                let sw = ui.available_width().max(80.0);
                let (back_r, back_resp) = ui.allocate_exact_size(vec2(sw, 30.0), Sense::click());
                let back_resp = back_resp.on_hover_cursor(CursorIcon::PointingHand);
                back_resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, crate::tr("Back")));
                if back_resp.hovered() {
                    ui.painter().rect_filled(back_r, CornerRadius::same(6), pal.nav_hover_bg);
                }
                if back_resp.has_focus() {
                    paint_focus_ring(ui, back_r, 6, pal.accent);
                }
                let back_fg = if back_resp.hovered() { pal.text_primary } else { pal.text_label };
                crate::skins::vlc::icons::draw_svg_icon(
                    ui.painter(),
                    pos2(back_r.left() + 14.0, back_r.center().y),
                    15.0,
                    back_fg,
                    "arrow-left",
                );
                ui.painter().text(
                    pos2(back_r.left() + 28.0, back_r.center().y),
                    Align2::LEFT_CENTER,
                    crate::tr("Back"),
                    FontId::proportional(13.0),
                    back_fg,
                );
                if back_resp.clicked() {
                    state.leave_settings();
                    return;
                }
                ui.add_space(10.0);
                let (box_r, _) = ui.allocate_exact_size(vec2(sw, 32.), Sense::hover());
                let resp = crate::search_overlay::vlc_input(ui, box_r, search_id, &mut state.settings_search, crate::tr("Search"));
                let enter = resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                if !state.settings_search.trim().is_empty() {
                    let results = search_matches(&state.settings_search);
                    ui.add_space(8.0);
                    if results.is_empty() {
                        Frame::new()
                            .fill(pal.nav_hover_bg)
                            .stroke(Stroke::new(1.0, pal.divider))
                            .corner_radius(4)
                            .inner_margin(egui::Margin::symmetric(10, 10))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.label(
                                    RichText::new("No matching settings")
                                        .size(12.0)
                                        .color(pal.text_muted),
                                );
                            });
                    } else {
                        let items: Vec<_> = results.into_iter().take(6).collect();
                        Frame::new()
                            .fill(pal.input_bg)
                            .stroke(Stroke::new(1.0, pal.divider))
                            .corner_radius(4)
                            .inner_margin(0)
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.spacing_mut().item_spacing.y = 0.0;
                                for (row_i, (idx, term)) in items.into_iter().enumerate() {
                                    if row_i > 0 {
                                        subtle_divider(ui, &pal);
                                    }
                                    let section = if idx == 1 { "Video" } else { SETTINGS_CATEGORIES[idx].title };
                                    let label = crate::skins::vlc::languages::label(term);
                                    let row_w = ui.available_width().max(80.0);
                                    let (row_r, resp) = ui
                                        .allocate_exact_size(vec2(row_w, 42.0), Sense::click());
                                    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
                                    let active = resp.hovered() || row_i == 0;
                                    if resp.hovered() {
                                        ui.painter().rect_filled(row_r, 0, pal.nav_hover_bg);
                                    }
                                    if active {
                                        let bar = Rect::from_min_size(
                                            pos2(row_r.left(), row_r.top() + 8.0),
                                            vec2(2.0, row_r.height() - 16.0),
                                        );
                                        ui.painter().rect_filled(bar, 1, pal.accent);
                                    }
                                    let text_w = (row_r.width() - 22.0).max(20.0);
                                    let hover_fg = crate::skins::vlc::palette(ui).tokens.fg_1;
                                    let title_g = crate::ui_kit::layout_single_line_ellipsis(
                                        ui.ctx(),
                                        &label,
                                        FontId::proportional(12.5),
                                        if resp.hovered() { hover_fg } else { pal.text_label },
                                        text_w,
                                    );
                                    let cat_g = crate::ui_kit::layout_single_line_ellipsis(
                                        ui.ctx(),
                                        section,
                                        FontId::proportional(10.5),
                                        pal.text_muted,
                                        text_w,
                                    );
                                    ui.painter().galley(
                                        pos2(row_r.left() + 11.0, row_r.top() + 6.0),
                                        title_g,
                                        pal.text_label,
                                    );
                                    ui.painter().galley(
                                        pos2(row_r.left() + 11.0, row_r.top() + 23.0),
                                        cat_g,
                                        pal.text_muted,
                                    );
                                    if resp.clicked() || (enter && row_i == 0) {
                                        state.settings_section = idx;
                                        target = Some(term);
                                        state.settings_search.clear();
                                        break;
                                    }
                                }
                            });
                    }
                }
            });

        subtle_divider(&mut s_ui, &pal);

        const NAV_GROUPS: &[(&str, &[(usize, &str, &str)])] = &[
            (
                "App",
                &[
                    (7, "preferences", "General"),
                    (6, "plugins", "Integrations"),
                    (8, "privacy", "Permissions"),
                ],
            ),
            (
                "Media",
                &[
                    (0, "playback", "Playback"),
                    (1, "video", "Video"),
                    (2, "audio", "Audio"),
                    (3, "subtitles", "Subtitles"),
                    (5, "folder", "Library"),
                ],
            ),
            ("System", &[(4, "streaming", "Streaming")]),
        ];

        crate::ui_helpers::slim_vscroll(&mut s_ui, "settings_sidebar_nav", |ui| {
            Frame::new()
                .inner_margin(egui::Margin {
                    left: 10,
                    right: 10,
                    top: 10,
                    bottom: 14,
                })
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    for (g_idx, (group_name, items)) in NAV_GROUPS.iter().enumerate() {
                        if g_idx > 0 {
                            ui.add_space(12.0);
                        }
                        ui.label(
                            RichText::new(*group_name)
                                .size(11.0)
                                .color(pal.text_muted),
                        );
                        ui.add_space(4.0);
                        for &(cat_idx, icon_name, label) in *items {
                            let active = state.settings_section == cat_idx;
                            let resp = sidebar_item(
                                ui,
                                icons,
                                Id::unique(("settings_nav_item", cat_idx)),
                                icon_name,
                                crate::tr(label),
                                active,
                                &pal,
                            );
                            if resp.clicked() {
                                state.settings_section = cat_idx;
                                state.settings_search.clear();
                            }
                        }
                    }
                });
        });
    }

    let mut inner_ui = ui.new_child(egui::UiBuilder::new().max_rect(right_rect));
    inner_ui.set_clip_rect(right_rect.intersect(ui.clip_rect()));
    if !state.in_settings() {
        return action;
    }
    if !mt.is_light_mode {
        inner_ui.visuals_mut().hyperlink_color = pal.accent;
    }

    let active_idx = state.settings_section.min(SETTINGS_CATEGORIES.len() - 1);
    let cat = &SETTINGS_CATEGORIES[active_idx];
    if !wide {
        Frame::new()
            .fill(pal.sidebar_bg)
            .inner_margin(egui::Margin::symmetric(10, 8))
            .show(&mut inner_ui, |ui| {
                let mut enter = false;
                ui.horizontal(|ui| {
                    if ui.button("← Back").clicked() {
                        state.leave_settings();
                    }
                    let labels: Vec<&str> = SETTINGS_CATEGORIES.iter().map(|c| crate::tr(if c.id=="picture" {"Video"} else {c.title})).collect();
                    if let Some(i) = dark_select(
                        ui,
                        Id::unique("settings_compact_nav"),
                        136.0,
                        labels[active_idx],
                        &labels,
                        &pal,
                        icons,
                    ) {
                        state.settings_section = i;
                        state.settings_search.clear();
                    }
                    ui.add_space(6.0);
                    let w = ui.available_width().max(80.0);
                    let resp = dark_input(ui, search_id, &mut state.settings_search, crate::tr("Search"), w, &pal);
                    enter = resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                });
                if !state.settings_search.trim().is_empty() {
                    for (idx, term) in search_matches(&state.settings_search).into_iter().take(4) {
                        if ui.button(format!("{} · {}", crate::tr(SETTINGS_CATEGORIES[idx].title), crate::skins::vlc::languages::label(term))).clicked()
                            || enter
                        {
                            state.settings_section = idx;
                            target = Some(term);
                            state.settings_search.clear();
                            break;
                        }
                    }
                }
            });
        subtle_divider(&mut inner_ui, &pal);
    }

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
        let body_pad_x = if right_rect.width() >= 680.0 { 32.0 } else { 14.0 };
        let content_w = (right_rect.width() - body_pad_x * 2.0).clamp(120.0, 848.0);
        let side_pad = ((right_rect.width() - content_w) * 0.5).max(body_pad_x);
        ui.add_space(20.0);
        ui.horizontal(|ui| {
            ui.add_space(side_pad);
            ui.allocate_ui_with_layout(
                vec2(content_w, 0.0),
                egui::Layout::top_down(egui::Align::Min),
                |ui| {
                    ui.set_width(content_w);
                ui.spacing_mut().item_spacing.y = 0.0;
                if let Some(term) = target {
                    if catalog::ROWS.iter().any(|&(tab, _, label, _)| tab == active_idx && label == term) {
                        catalog::jump(ui, term);
                    } else {
                    let section = match (cat.id, term) {
                        ("playback", "Subtitle timeline" | "Waveform seekbar" | "Statistics overlay") => "Controls",
                        ("playback", t) if t.contains("Downloader") => "Downloader tester",
                        ("playback", t) if t.contains("cache") => "Network Media Handler",
                        (
                            "playback",
                            "Media keys" | "Confirm quit" | "Queue end repeat"
                            | "Keyboard shortcuts",
                        ) => "Controls",
                        ("general", t) if t.contains("history") || t.contains("progress") => {
                            "Privacy"
                        }
                        ("general", t)
                            if t.contains("version")
                                || t.contains("release")
                                || t.contains("tour")
                                || t.contains("Quit") =>
                        {
                            "Startup & Updates"
                        }
                        ("permissions", t) if t.contains("folders") => "Files & Removable Drives",
                        ("permissions", t) if t.contains("login") || t.contains("background") => {
                            "Background & Startup"
                        }
                        ("audio", t)
                            if t.contains("volume")
                                || t.contains("device")
                                || t.contains("language")
                                || t.contains("muted") =>
                        {
                            "Output"
                        }
                        ("picture", "Timeline previews" | "Ambient glow") => "Visual Effects",
                        ("picture", "Hardware decode decoder" | "HDR tone mapping") => {
                            "Output & Processing"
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
                }
                match cat.id {
                    "playback" => render_playback_tab(
                        ui,
                        state,
                        mt,
                        &pal,
                        icons,
                        &mut shortcuts_open,
                        &mut slider_is_dragging,
                        &mut action,
                    ),
                    "picture" => {
                        render_picture_tab(ui, state, mt, &pal, icons, &mut slider_is_dragging)
                    }
                    "audio" => {
                        render_audio_tab(ui, state, mt, &pal, icons, &mut slider_is_dragging)
                    }
                    "subtitles" => {
                        render_subtitles_tab(ui, state, mt, &pal, icons, &mut slider_is_dragging);
                    }
                    "casting" => render_streaming_tab(ui, state, mt, &pal, icons),
                    "library" => {
                        if let Some(act) = render_library_tab(ui, state, mt, &pal, icons) {
                            action = act;
                        }
                    }
                    "integrations" => {
                        render_integrations_tab(
                            ui,
                            state,
                            mt,
                            &pal,
                            icons,
                            &mut integration_dialog,
                            &mut action,
                        );
                    }
                    "general" => {
                        crate::skins::vlc::settings::language_picker(ui, &tk, &mut state.settings.vlc_language);
                        if let Some(act) =
                            render_general_tab(ui, state, mt, &pal, icons, &mut confirm_dialog)
                        {
                            action = act;
                        }
                    }
                    "permissions" => {
                        render_permissions_tab(ui, state, mt, &pal, icons, &mut action);
                    }
                    _ => {}
                }
                player_options(ui, &tk, cat.id, &mut state.settings);
                },
            );
        });
        ui.add_space(24.0);
    });
    let editor_id=shortcuts_open_id.with("editor");
    if shortcuts_open {
        use crate::skins::vlc::{self,shortcuts::Editor};
        let mut editor=ui.data(|d|d.get_temp::<Editor>(editor_id))
            .unwrap_or_else(|| Editor::new(&state.settings.vlc_shortcuts));
        let colors=vlc::palette(ui);
        let modal=egui::Modal::new(editor_id).frame(egui::Frame::new().fill(colors.panel).corner_radius(6).inner_margin(20))
            .show(ui.ctx(),|ui|{
                ui.set_width((ui.ctx().viewport_rect().width()-64.).clamp(320.,760.));
                editor.show(ui,&colors)
            });
        if modal.inner==Some(true) { state.settings.vlc_shortcuts=editor.bindings.clone(); }
        shortcuts_open=modal.inner.is_none() && !modal.should_close();
        if shortcuts_open { ui.data_mut(|d|d.insert_temp(editor_id,editor)); }
    }
    if !shortcuts_open { ui.data_mut(|d|d.remove::<crate::skins::vlc::shortcuts::Editor>(editor_id)); }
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
    if crate::skins::vlc::settings::reset_requested(ui.ctx(), true) {
        confirm_dialog = Some(ConfirmDialogKind::ResetDefaults);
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

fn render_playback_tab(
    ui: &mut Ui,
    state: &mut ShellState,
    tokens: &ShellTokens,
    pal: &SettingsPalette,
    icons: &IconRegistry,
    shortcuts_open: &mut bool,
    slider_is_dragging: &mut bool,
    action: &mut ShellAction,
) {
    let settings = &mut state.settings;

    section_title(ui, "Startup", pal);
    kv_row(
        ui,
        icons,
        pal,
        "Keep window above other windows",
        Some("Float the player window on top of other apps."),
        34.0,
        |ui, _| {
            rect_toggle(
                ui,
                Id::unique(("playback", "always_on_top")),
                &mut settings.always_on_top,
                "Always on top",
                pal,
            );
        },
    );
    kv_row(
        ui,
        icons,
        pal,
        "Resume playback info card",
        Some("Show media details and resume prompt when pausing."),
        34.0,
        |ui, _| {
            rect_toggle(
                ui,
                Id::unique(("automation", "Resume playback")),
                &mut settings.pause_info_card,
                "Resume playback",
                pal,
            );
        },
    );
    kv_row(
        ui,
        icons,
        pal,
        "Skip step",
        Some("Seek interval used by jump forward/backward actions."),
        36.0,
        |ui, w| {
            let step = format!("{} seconds", settings.skip_secs);
            if let Some(i) = dark_select(
                ui,
                Id::unique(("playback", "Skip step")),
                w,
                &step,
                &["5 seconds", "10 seconds", "15 seconds", "30 seconds"],
                pal,
                icons,
            ) {
                settings.skip_secs = [5, 10, 15, 30][i];
            }
        },
    );

    inline_options(ui, |ui, tk, all| {
        let initial = settings.playback_speed.clamp(0.25, 2.);
        all.playback.default_speed = initial;
        all.playback.continue_idx = settings.vlc_defaults.resume_mode.min(2).into();
        all.playback.pause_other_audio = settings.vlc_defaults.pause_other_audio;
        crate::skins::vlc::settings_pages::startup(ui, tk, &mut all.playback);
        settings.vlc_defaults.pause_other_audio = all.playback.pause_other_audio;
        settings.vlc_defaults.resume_mode = all.playback.continue_idx.min(2) as u8;
        if initial != all.playback.default_speed {
            settings.playback_speed = all.playback.default_speed.clamp(0.25, 2.);
        }
    });

    ui.add_space(18.0);
    section_title(ui, "Automation", pal);
    kv_row(
        ui,
        icons,
        pal,
        "Play next episode",
        Some("Automatically advance to the next item in the queue."),
        34.0,
        |ui, _| {
            rect_toggle(
                ui,
                Id::unique(("automation", "Play next episode")),
                &mut settings.auto_next,
                "Play next episode",
                pal,
            );
        },
    );
    kv_row(
        ui,
        icons,
        pal,
        "Skip intros",
        Some("Automatically skip detected episode opening sequences."),
        34.0,
        |ui, _| {
            rect_toggle(
                ui,
                Id::unique("skip_intro"),
                &mut settings.auto_skip_intro,
                "Skip intros",
                pal,
            );
        },
    );
    kv_row(
        ui,
        icons,
        pal,
        "Skip outros",
        Some("Automatically skip end credits when timestamps are available."),
        34.0,
        |ui, _| {
            rect_toggle(
                ui,
                Id::unique("skip_outro"),
                &mut settings.auto_skip_outro,
                "Skip outros",
                pal,
            );
        },
    );

    ui.add_space(18.0);

    section_title(ui, "Tracks & Order", pal);
    kv_row(
        ui,
        icons,
        pal,
        "Default audio track language",
        Some("Preferred audio language when multiple tracks exist."),
        36.0,
        |ui, w| {
            let audio_label = AUDIO_LANG_OPTIONS
                .iter()
                .find(|(k, _)| k.eq_ignore_ascii_case(&settings.default_audio_lang))
                .map_or("English", |(_, n)| *n);
            let audio_labels: Vec<&str> = AUDIO_LANG_OPTIONS.iter().map(|(_, n)| *n).collect();
            if let Some(i) = dark_select(
                ui,
                Id::unique(("playback", "Audio")),
                w,
                audio_label,
                &audio_labels,
                pal,
                icons,
            ) {
                settings.default_audio_lang = AUDIO_LANG_OPTIONS[i].0.into();
            }
        },
    );
    kv_row(
        ui,
        icons,
        pal,
        "Default subtitle language",
        Some("Preferred subtitle track language for newly opened media."),
        36.0,
        |ui, w| {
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
            if let Some(i) = dark_select(
                ui,
                Id::unique(("playback", "Subtitles")),
                w,
                sub_label,
                &sub_labels,
                pal,
                icons,
            ) {
                settings.default_sub_lang = SUB_LANG_OPTIONS[i].0.into();
                settings.subtitles_overlay = settings.default_sub_lang != "off";
            }
        },
    );
    kv_row(
        ui,
        icons,
        pal,
        "When playback finishes",
        Some("Action taken after the last item in the queue completes."),
        36.0,
        |ui, w| {
            let keys = ["home", "replay", "stay_open"];
            let options = ["Exit player", "Repeat", "Stay open"];
            let idx = keys
                .iter()
                .position(|k| *k == settings.end_of_collection_action)
                .unwrap_or(0);
            if let Some(i) = dark_select(
                ui,
                Id::unique(("playback", "When the queue ends")),
                w,
                options[idx],
                &options,
                pal,
                icons,
            ) {
                settings.end_of_collection_action = keys[i].into();
            }
        },
    );

    inline_options(ui, |ui, tk, all| {
        crate::skins::vlc::settings_pages::tracks(ui, tk, &mut all.playback, &mut settings.vlc_defaults);
    });
    inline_options(ui, |ui, tk, all| {
        let output = &mut settings.vlc_output;
        all.playback.shuffle = output.shuffle;
        all.playback.stop_after_each = output.stop_after_each;
        crate::skins::vlc::settings_pages::order(ui, tk, &mut all.playback);
        output.shuffle = all.playback.shuffle;
        output.stop_after_each = all.playback.stop_after_each;
    });

    ui.add_space(18.0);
    use valor_player::queue::RepeatMode;
    let repeat_id = Id::unique("vlc_active_queue_repeat");
    if let Some(mode) = ui.data(|data| data.get_temp::<RepeatMode>(repeat_id)) {
        let modes = [RepeatMode::Off, RepeatMode::One, RepeatMode::All];
        let labels = ["Off", "One", "All"];
        let index = modes.iter().position(|v| *v == mode).unwrap_or(0);
        kv_row(ui, icons, pal, "Repeat", None, 44., |ui, width| {
            if let Some(i) = dark_select(ui, repeat_id.with("select"), width, labels[index], &labels, pal, icons) {
                ui.data_mut(|data| data.insert_temp(repeat_id, modes[i]));
            }
        });
    }
    section_title(ui, "Controls", pal);
    kv_row(
        ui,
        icons,
        pal,
        "Media keys",
        Some("Respond to system hardware play, pause, and skip keys."),
        34.0,
        |ui, _| {
            rect_toggle(
                ui,
                Id::unique("set_media_keys"),
                &mut settings.system_media_controls,
                "Media keys",
                pal,
            );
        },
    );
    kv_row(
        ui,
        icons,
        pal,
        "Confirm quit while playing",
        Some("Ask before closing the app during active playback."),
        34.0,
        |ui, _| {
            rect_toggle(
                ui,
                Id::unique("set_confirm_quit"),
                &mut settings.confirm_quit_while_playing,
                "Confirm quit while playing",
                pal,
            );
        },
    );
    for (label, value) in [
        ("Subtitle timeline", &mut settings.vlc_subtitle_timeline),
        ("Waveform seekbar", &mut settings.vlc_waveform_seekbar),
        ("Statistics overlay", &mut settings.stats_overlay),
    ] {
        kv_row(ui, icons, pal, label, None, 44., |ui, _| {
            rect_toggle(ui, Id::unique(label), value, label, pal);
        });
    }
    kv_row(ui, icons, pal, "Keyboard shortcuts", None, 36.0, |ui, w| {
        if dark_button(ui, "Edit Keyboard Shortcuts", w, pal).clicked() {
            *shortcuts_open = true;
        }
    });

    ui.add_space(18.0);

    let adv_open = advanced_options_bar(
        ui,
        icons,
        Id::unique("settings_playback_advanced"),
        "Advanced Options",
        pal,
    );
    let jump_target = ui.data(|d| {
        d.get_temp::<String>(Id::unique("settings_jump"))
            .filter(|s| s == "Network Media Handler" || s == "Downloader tester")
    });
    let jump_downloader = jump_target.as_deref() == Some("Downloader tester");
    let jump_cache = jump_target.as_deref() == Some("Network Media Handler");
    if adv_open || jump_downloader || jump_cache {
        if jump_downloader || jump_cache {
            ui.data_mut(|d| {
                d.insert_temp(Id::unique("settings_playback_advanced"), true);
                d.remove::<String>(Id::unique("settings_jump"));
            });
        }
        ui.add_space(14.0);
        if jump_downloader {
            ui.scroll_to_cursor(Some(Align::Min));
        }
        ui.scope(|ui| {
            state
                .downloader_test
                .show(ui, tokens, &mut settings.network_cache, &state.all_remote_items)
        });
        ui.add_space(16.0);
        subtle_divider(ui, pal);
        ui.add_space(14.0);
        if jump_cache {
            ui.scroll_to_cursor(Some(Align::Min));
        }
        network_cache_controls(
            ui,
            tokens,
            &mut settings.network_cache,
            state.torrent_cache_bytes,
            slider_is_dragging,
            action,
        );
    }
}

fn render_picture_tab(
    ui: &mut Ui,
    state: &mut ShellState,
    _tokens: &ShellTokens,
    pal: &SettingsPalette,
    icons: &IconRegistry,
    slider_is_dragging: &mut bool,
) {
    let split_id = Id::unique("picture_hdr_split_ratio");
    let mut split: f32 = ui.data(|d| d.get_temp(split_id)).unwrap_or(0.5);


    let preview_w = ui.available_width().min(560.0).max(200.0);
    let preview_h = (preview_w * 0.52).clamp(160.0, 290.0);
    let (rect, resp) = centered_preview(ui, preview_w, preview_h, Sense::click_and_drag());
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
        paint_focus_ring(ui, rect, 8, pal.accent);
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
            CornerRadius::same(10),
            Stroke::new(3.0, pal.accent.gamma_multiply(0.28)),
            StrokeKind::Outside,
        );
    }

    let (sdr_tex, hdr_tex) = ensure_picture_preview_textures(ui.ctx());
    let split_x = rect.left() + rect.width() * split;
    let p = ui.painter().clone();
    let left_clip = p.with_clip_rect(Rect::from_min_max(rect.min, pos2(split_x, rect.max.y)));
    left_clip.image(
        sdr_tex.id(),
        rect,
        Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
        Color32::WHITE,
    );
    let right_clip = p.with_clip_rect(Rect::from_min_max(pos2(split_x, rect.min.y), rect.max));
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
        (rect.left_top() + vec2(12., 10.), Align2::LEFT_TOP, "Original"),
        (rect.right_top() + vec2(-12., 10.), Align2::RIGHT_TOP, "Adjusted"),
    ] {
        p.text(point, align, label, FontId::proportional(12.0), Color32::WHITE);
    }
    p.rect_stroke(
        rect,
        CornerRadius::same(8),
        Stroke::new(1.0, pal.border),
        StrokeKind::Inside,
    );
    p.vline(split_x, rect.y_range(), Stroke::new(1.6, Color32::WHITE));
    let handle_c = pos2(split_x, rect.center().y);
    p.circle_filled(handle_c, 12.0, Color32::WHITE);
    p.circle_stroke(
        handle_c,
        12.0,
        Stroke::new(1.0, Color32::from_black_alpha(64)),
    );
    let arrow_col = Color32::from_rgb(28, 28, 30);
    p.add(Shape::convex_polygon(
        vec![
            handle_c + vec2(-7.0, 0.0),
            handle_c + vec2(-2.5, -3.5),
            handle_c + vec2(-2.5, 3.5),
        ],
        arrow_col,
        Stroke::NONE,
    ));
    p.add(Shape::convex_polygon(
        vec![
            handle_c + vec2(7.0, 0.0),
            handle_c + vec2(2.5, -3.5),
            handle_c + vec2(2.5, 3.5),
        ],
        arrow_col,
        Stroke::NONE,
    ));
    ui.data_mut(|d| d.insert_temp(split_id, split));
    ui.add_space(20.);
    section_title(ui, "Output & Processing", pal);
    kv_row(
        ui,
        icons,
        pal,
        "Display output",
        Some("Color range and HDR output pipeline."),
        36.0,
        |ui, w| {
            let disp_keys = ["hdr_to_sdr", "auto", "sdr", "hdr_passthrough"];
            let disp_labels = ["HDR10 → SDR", "Auto", "SDR (Rec.709)", "HDR10 Passthrough"];
            let disp_idx = disp_keys
                .iter()
                .position(|k| *k == state.settings.display_output)
                .unwrap_or(0);
            if let Some(i) = dark_select(
                ui,
                Id::unique("set_display_output"),
                w,
                disp_labels[disp_idx],
                &disp_labels,
                pal,
                icons,
            ) {
                state.settings.display_output = disp_keys[i].to_string();
            }
        },
    );
    kv_row(
        ui,
        icons,
        pal,
        "HDR tone mapping",
        Some("Algorithm used to map HDR highlights to SDR displays."),
        36.0,
        |ui, w| {
            let modes = ["auto", "clip", "hable", "mobius", "bt.2446a"];
            let labels = ["Auto", "Clip", "Hable", "Mobius", "BT.2446A"];
            let idx = modes
                .iter()
                .position(|m| *m == state.settings.tone_mapping_mode)
                .unwrap_or(0);
            if let Some(i) = dark_select(
                ui,
                Id::unique(("picture", "tone_mapping")),
                w,
                labels[idx],
                &labels,
                pal,
                icons,
            ) {
                state.settings.tone_mapping_mode = modes[i].into();
            }
        },
    );
    kv_row(
        ui,
        icons,
        pal,
        "Hardware-accelerated decoding",
        Some("Offload video decoding to your GPU when supported."),
        36.0,
        |ui, w| {
            let modes = crate::skins::vlc::settings_pages::DECODERS;
            let labels: Vec<_> = modes.iter().map(|m| m.1).collect();
            let idx = modes
                .iter()
                .position(|m| m.0 == state.settings.decoding_mode)
                .unwrap_or(0);
            if let Some(i) = dark_select(
                ui,
                Id::unique(("picture", "hwdec")),
                w,
                labels[idx],
                &labels,
                pal,
                icons,
            ) {
                state.settings.decoding_mode = modes[i].0.into();
            }
        },
    );

    inline_options(ui, |ui, tk, all| {
        let output = &mut state.settings.vlc_output;
        all.video.enable_video = output.video;
        all.video.start_fullscreen = output.fullscreen;
        all.video.stop_screensaver = output.inhibit_sleep;
        crate::skins::vlc::settings_pages::video_output(ui, tk, &mut all.video, &mut state.settings.vlc_window);
        output.video = all.video.enable_video;
        output.fullscreen = all.video.start_fullscreen;
        output.inhibit_sleep = all.video.stop_screensaver;
    });

    ui.add_space(18.0);
    if !advanced_options_bar(ui, icons, Id::unique("settings_video_advanced"), "Advanced Options", pal)
        && !ui.data(|d| d.get_temp::<String>(Id::unique("settings_jump")).is_some()) {
        return;
    }
    section_title(ui, "Visual Effects", pal);
    kv_row(
        ui,
        icons,
        pal,
        "Timeline previews",
        Some("Show thumbnail preview frames when hovering the seek bar."),
        34.0,
        |ui, _| {
            rect_toggle(
                ui,
                Id::unique("set_timeline_peek"),
                &mut state.settings.timeline_peek,
                "Timeline previews",
                pal,
            );
        },
    );
    kv_row(
        ui,
        icons,
        pal,
        "Ambient glow",
        Some("Subtle colored edge glow matching video playback."),
        34.0,
        |ui, _| {
            rect_toggle(
                ui,
                Id::unique("set_ambiance_glow"),
                &mut state.settings.ambiance_glow,
                "Ambient glow",
                pal,
            );
        },
    );
    kv_row(ui, icons, pal, "Reset picture", None, 36.0, |ui, _| {
        if dark_button(ui, crate::tr("Reset"), 92.0, pal).clicked() {
            inline_options(ui, |_, _, all| {
                let video = &mut all.video;
                video.hue = 0.; video.brightness = 0.; video.contrast = 0.;
                video.saturation = 0.; video.gamma = 0.;
            });
            state.settings.tone_mapping_mode = "auto".to_string();
            state.settings.player_picture = Default::default();
            state.settings.decoding_mode = "auto-safe".to_string();
            state.settings.timeline_peek = true;
            state.settings.ambiance_glow = true;
            state.settings.display_output = "hdr_to_sdr".to_string();
            ui.data_mut(|d| d.insert_temp(split_id, 0.5_f32));
        }
    });

    ui.add_space(18.0);


}

fn render_audio_tab(
    ui: &mut Ui,
    state: &mut ShellState,
    _tokens: &ShellTokens,
    pal: &SettingsPalette,
    icons: &IconRegistry,
    slider_is_dragging: &mut bool,
) {
    section_title(ui, "Output", pal);

    let mut entries: Vec<(String, String)> = Vec::new();
    if !state
        .available_audio_devices
        .iter()
        .any(|(n, _)| n == "auto")
    {
        entries.push(("auto".into(), "System default".into()));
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
        .unwrap_or("System default");
    let labels: Vec<&str> = entries.iter().map(|(_, d)| d.as_str()).collect();
    kv_row(
        ui,
        icons,
        pal,
        "Output device",
        Some("Select the speaker or headset device for audio playback."),
        36.0,
        |ui, w| {
            if let Some(idx) =
                dark_select(ui, Id::unique("set_audio_device"), w, cur_label, &labels, pal, icons)
            {
                if let Some((dev_name, _)) = entries.get(idx) {
                    state.settings.audio_device = dev_name.clone();
                }
            }
        },
    );


    inline_options(ui, |ui, tk, all| {
        let layouts = ["auto", "stereo", "5.1", "7.1"];
        let current = layouts.iter().position(|&s| s == state.settings.audio_downmix).unwrap_or(0);
        all.audio.speaker_setup_idx = current;
        all.audio.enable_audio = state.settings.vlc_output.audio;
        crate::skins::vlc::settings_pages::audio_output(ui, tk, &mut all.audio);
        state.settings.vlc_output.audio = all.audio.enable_audio;
        if all.audio.speaker_setup_idx != current {
            state.settings.audio_downmix = layouts[all.audio.speaker_setup_idx].into();
        }
    });

    ui.add_space(18.0);
    section_title(ui, crate::tr("Volume"), pal);
    let max_vol = i32::from(state.settings.vlc_output.normalized().max_volume);
    let max_lbl = format!("{max_vol}%");
    let mid_lbl = format!("{}%", max_vol / 2);
    let mut pct = (state.settings.volume * 100.0).round() as i32;
    let pct_tip = format!("{pct}%");
    kv_row(ui, icons, pal, "Default volume", None, 48.0, |ui, w| {
        let (resp, dragging) = tick_slider(
            ui,
            Id::unique("set_audio_default_vol"),
            &mut pct,
            0..=max_vol,
            w,
            9,
            &["0%", &mid_lbl, &max_lbl],
            Some(&pct_tip),
            pal,
        );
        *slider_is_dragging |= dragging;
        if resp.changed() {
            state.settings.volume = (pct as f64) / 100.0;
        }
    });
    kv_row(
        ui,
        icons,
        pal,
        "Start muted",
        Some("Launch playback with audio output muted."),
        34.0,
        |ui, _| {
            rect_toggle(
                ui,
                Id::unique("set_start_muted"),
                &mut state.settings.is_muted,
                "Start muted",
                pal,
            );
        },
    );

    inline_options(ui, |ui, tk, all| {
        let step = &mut state.settings.vlc_input.volume_step;
        let output = &mut state.settings.vlc_output;
        let key = Id::unique("vlc_startup_volume_source");
        let previous = ui.data(|d| d.get_temp::<Option<u16>>(key));
        if previous != Some(output.startup_volume) {
            all.audio.startup_use_fixed = output.startup_volume.is_some();
            all.audio.startup_volume = output.startup_volume
                .unwrap_or((state.settings.volume * 100.).round() as u16).to_string();
        }
        all.audio.max_volume = f64::from(output.normalized().max_volume);
        if !all.audio.volume_step.is_empty() {
            all.audio.volume_step = step.to_string();
        }
        crate::skins::vlc::settings_pages::volume(ui, tk, &mut all.audio);
        output.max_volume = all.audio.max_volume.round() as u16;
        if !all.audio.startup_use_fixed {
            output.startup_volume = None;
        } else if let Some(value) = all.audio.startup_volume.trim().trim_end_matches('%').trim()
            .parse::<u16>().ok().filter(|v| *v <= output.max_volume) {
            output.startup_volume = Some(value);
        } else {
            ui.colored_label(tk.fg_a2, format!("Enter a volume between 0 and {}%.", output.max_volume));
        }
        *output = output.normalized();
        state.settings.volume = state.settings.volume.min(f64::from(output.max_volume) / 100.);
        ui.data_mut(|d| d.insert_temp(key, output.startup_volume));
        if let Ok(n @ 1..=100) = all.audio.volume_step.trim().parse::<u8>() {
            *step = n;
        }
    });

    ui.add_space(18.0);
    if !advanced_options_bar(ui, icons, Id::unique("settings_audio_advanced"), "Advanced Options", pal)
        && !ui.data(|d| d.get_temp::<String>(Id::unique("settings_jump")).is_some()) {
        return;
    }
    section_title(ui, "Effects", pal);
    kv_row(
        ui,
        icons,
        pal,
        "Equalizer preset",
        Some("Apply a built-in music EQ curve or drag individual bands below."),
        36.0,
        |ui, w| {
            let cur_preset = EQ_PRESETS
                .iter()
                .find(|(_, b)| *b == state.settings.music_eq.bands)
                .map(|(n, _)| *n)
                .unwrap_or("Custom");
            let preset_labels = ["Custom", "Flat", "Bass", "Vocals", "Bright"];
            if let Some(i) = dark_select(
                ui,
                Id::unique("audio_eq_preset"),
                w,
                cur_preset,
                &preset_labels,
                pal,
                icons,
            ) {
                if i > 0 {
                    state.settings.music_eq.bands = EQ_PRESETS[i - 1].1;
                }
            }
        },
    );
    ui.add_space(8.0);
    *slider_is_dragging |= vertical_eq_panel(ui, icons, &mut state.settings.music_eq, pal);
    ui.add_space(10.0);
    kv_row(ui, icons, pal, "Reset equalizer", None, 36.0, |ui, _| {
        if dark_button(ui, crate::tr("Reset"), 92.0, pal).clicked() {
            state.settings.music_eq = valor_core::settings::MusicEq::default();
        }
    });
}

fn render_subtitles_tab(
    ui: &mut Ui,
    state: &mut ShellState,
    _tokens: &ShellTokens,
    pal: &SettingsPalette,
    icons: &IconRegistry,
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

    let vlc = state.settings.skin_id == "vlc";

    let preview_w = ui.available_width().min(540.0).max(200.0);
    let preview_h = (preview_w * 0.44).clamp(150.0, 220.0);
    let (rect, _) = centered_preview(ui, preview_w, preview_h, Sense::hover());
    let bg_tex = ensure_subtitle_preview_texture(ui.ctx());
    ui.painter().image(
        bg_tex.id(),
        rect,
        Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
        Color32::WHITE,
    );
    ui.painter().rect_stroke(
        rect,
        CornerRadius::same(8),
        Stroke::new(1.0, pal.border),
        StrokeKind::Inside,
    );
    if vlc {
        let y = rect.bottom() - 14.0;
        ui.painter().hline(
            rect.left() + 12.0..=rect.right() - 12.0,
            y,
            Stroke::new(3.0, Color32::GRAY),
        );
        ui.painter().hline(
            rect.left() + 12.0..=rect.center().x,
            y,
            Stroke::new(3.0, pal.accent),
        );
    }
    let preview_size = 16.0 * (state.settings.subtitle_scale_pct.clamp(75, 150) as f32 / 100.0);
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
    let galley = ui
        .painter()
        .layout_no_wrap("We made it just in time.".to_string(), font, fg_col);
    let pill_size = galley.size() + vec2(20.0, 10.0);
    let pill_rect = Rect::from_center_size(
        pos2(
            rect.center().x,
            rect.bottom()
                - if vlc {
                    14.0 + f32::from(state.settings.vlc_subtitle_gap) + pill_size.y * 0.5
                } else {
                    28.0
                },
        ),
        pill_size,
    );
    if bg_col != Color32::TRANSPARENT {
        ui.painter()
            .rect_filled(pill_rect, CornerRadius::same(5), bg_col);
    }
    ui.painter()
        .galley(pill_rect.center() - galley.size() * 0.5, galley, fg_col);


    ui.add_space(20.);
    section_title(ui, "Tracks & Languages", pal);
    kv_row(
        ui,
        icons,
        pal,
        "Enable subtitles",
        Some("Display subtitle tracks by default during playback."),
        34.0,
        |ui, _| {
            if rect_toggle(
                ui,
                Id::unique("set_show_subtitles"),
                &mut state.settings.subtitles_overlay,
                "Show subtitles",
                pal,
            )
            .changed()
                && state.settings.subtitles_overlay
                && state.settings.default_sub_lang.eq_ignore_ascii_case("off")
            {
                state.settings.default_sub_lang = "auto".to_string();
            }
        },
    );


    inline_options(ui, |ui, tk, all| {
        all.subtitles.encoding_idx = usize::from(state.settings.vlc_sub_style.utf8);
        crate::skins::vlc::settings_pages::encoding(ui, tk, &mut all.subtitles);
        state.settings.vlc_sub_style.utf8 = all.subtitles.encoding_idx == 1;
    });

    ui.add_space(18.0);
    if !advanced_options_bar(ui, icons, Id::unique("settings_subtitles_advanced"), "Advanced Options", pal)
        && !ui.data(|d| d.get_temp::<String>(Id::unique("settings_jump")).is_some()) {
        return before.6 != state.settings.default_sub_lang;
    }
    section_title(ui, "Appearance", pal);
    kv_row(
        ui,
        icons,
        pal,
        "Font",
        Some("Typeface used to render text-based subtitles."),
        36.0,
        |ui, w| {
            let fonts = ["Inter", "Outfit", "Mono", "Segoe UI"];
            let f_idx = fonts
                .iter()
                .position(|f| f.eq_ignore_ascii_case(&state.settings.subtitle_font))
                .unwrap_or(0);
            if let Some(i) =
                dark_select(ui, Id::unique("set_sub_font"), w, fonts[f_idx], &fonts, pal, icons)
            {
                state.settings.subtitle_font = fonts[i].to_string();
            }
        },
    );
    let mut pct = i32::from(state.settings.subtitle_scale_pct);
    let pct_tip = format!("{pct}%");
    kv_row(ui, icons, pal, "Font size", None, 48.0, |ui, w| {
        let (resp, dragging) = tick_slider(
            ui,
            Id::unique("set_sub_scale"),
            &mut pct,
            75..=150,
            w,
            7,
            &["75%", "100%", "125%", "150%"],
            Some(&pct_tip),
            pal,
        );
        *slider_is_dragging |= dragging;
        if resp.changed() {
            state.settings.subtitle_scale_pct = pct.clamp(75, 150) as u8;
        }
    });
    kv_row(ui, icons, pal, "Text color", None, 38.0, |ui, w| {
        let cur_col = parse_hex_color(&state.settings.subtitle_color).unwrap_or(Color32::WHITE);
        ui.allocate_ui_with_layout(
            vec2(w, 30.0),
            Layout::right_to_left(Align::Center),
            |ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                let (box_r, _) = ui.allocate_exact_size(vec2(108.0, 28.0), Sense::hover());
                ui.painter().rect(
                    box_r,
                    CornerRadius::same(5),
                    pal.input_bg,
                    Stroke::new(1.0, pal.border),
                    StrokeKind::Inside,
                );
                let swatch_r =
                    Rect::from_center_size(pos2(box_r.right() - 14.0, box_r.center().y), vec2(16.0, 16.0));
                ui.painter().rect(
                    swatch_r,
                    CornerRadius::same(3),
                    cur_col,
                    Stroke::new(1.0, pal.border_strong),
                    StrokeKind::Inside,
                );
                ui.painter().text(
                    pos2(box_r.left() + 10.0, box_r.center().y),
                    Align2::LEFT_CENTER,
                    state.settings.subtitle_color.to_uppercase(),
                    FontId::proportional(11.5),
                    pal.text_label,
                );
                for (name, hex_val, col) in SUB_COLOR_SWATCHES.iter().rev() {
                    let active = state.settings.subtitle_color.eq_ignore_ascii_case(hex_val);
                    let (r, resp) = ui.allocate_exact_size(vec2(20.0, 20.0), Sense::click());
                    let resp = resp
                        .on_hover_cursor(CursorIcon::PointingHand)
                        .on_hover_text(*name);
                    let sw = Rect::from_center_size(r.center(), vec2(16.0, 16.0));
                    ui.painter().rect_filled(sw, CornerRadius::same(3), *col);
                    if active {
                        ui.painter().rect_stroke(
                            sw.expand(2.0),
                            CornerRadius::same(4),
                            Stroke::new(1.4, pal.accent),
                            StrokeKind::Outside,
                        );
                    } else if resp.hovered() {
                        ui.painter().rect_stroke(
                            sw.expand(1.5),
                            CornerRadius::same(4),
                            Stroke::new(1.0, pal.text_muted),
                            StrokeKind::Outside,
                        );
                    }
                    if resp.clicked() {
                        state.settings.subtitle_color = (*hex_val).to_string();
                    }
                }
            },
        );
    });
    kv_row(
        ui,
        icons,
        pal,
        "Backdrop",
        Some("Background box opacity behind subtitle text."),
        36.0,
        |ui, w| {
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
            if let Some(i) = dark_select(
                ui,
                Id::unique("set_sub_backdrop"),
                w,
                b_labels[b_idx],
                &b_labels,
                pal,
                icons,
            ) {
                state.settings.subtitle_backdrop = backdrops[i].0.to_string();
            }
        },
    );


    if vlc {
        let mut gap = i32::from(state.settings.vlc_subtitle_gap);
        let tip = format!("{gap} px");
        kv_row(ui, icons, pal, "Timeline gap", None, 48.0, |ui, w| {
            let (resp, dragging) = tick_slider(
                ui,
                Id::unique("set_vlc_sub_gap"),
                &mut gap,
                4..=44,
                w,
                9,
                &["4 px", "24 px", "44 px"],
                Some(&tip),
                pal,
            );
            *slider_is_dragging |= dragging;
            if resp.changed() {
                state.settings.vlc_subtitle_gap = gap.clamp(4, 44) as u8;
            }
        });
    }

    kv_row(ui, icons, pal, "Reset subtitle defaults", None, 36.0, |ui, _| {
        if dark_button(ui, crate::tr("Reset"), 92.0, pal).clicked() {
            state.settings.subtitle_font = "Inter".to_string();
            state.settings.vlc_mono_font.clear();
            state.settings.subtitle_scale_pct = 100;
            state.settings.vlc_subtitle_gap = 16;
            state.settings.subtitle_color = "#FFFFFF".to_string();
            state.settings.subtitle_backdrop = "semi".to_string();
            state.settings.vlc_sub_style = Default::default();
            state.settings.vlc_sub_delay = 0.;
            state.settings.subtitles_overlay = true;
            state.settings.default_sub_lang = "eng".to_string();
        }
    });

    ui.add_space(18.0);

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

fn render_streaming_tab(
    ui: &mut Ui,
    state: &mut ShellState,
    _tokens: &ShellTokens,
    pal: &SettingsPalette,
    icons: &IconRegistry,
) {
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
    encoders.extend([
        ("nvenc".into(), "NVENC"),
        ("qsv".into(), "QSV"),
        ("amf".into(), "AMF"),
    ]);
    if cfg!(windows) {
        encoders.push(("mf".into(), "Windows MF"));
    }

    let select_pair = |ui: &mut Ui, id: Id, width: f32, cur_idx: usize, labels: &[&str]| -> Option<usize> {
        dark_select(
            ui,
            id,
            width,
            labels.get(cur_idx).copied().unwrap_or("Saved preference"),
            labels,
            pal,
            icons,
        )
    };

    section_title(ui, "Casting", pal);
    kv_row(ui, icons, pal, "Start casting with subtitles", None, 34.0, |ui, _| {
        rect_toggle(
            ui,
            Id::unique("cast_start_sub"),
            &mut c.start_subtitle,
            "Start casting with subtitles",
            pal,
        );
    });
    kv_row(ui, icons, pal, "Maximum resolution", Some("Upper height limit when casting to a receiver."), 36.0, |ui, w| {
        let slice = &heights[..5];
        let labels: Vec<&str> = slice.iter().map(|(_, l)| *l).collect();
        let idx = slice.iter().position(|(v, _)| *v == c.max_height).unwrap_or(0);
        if let Some(i) = select_pair(ui, Id::unique(("output", 0, 1)), w, idx, &labels) {
            c.max_height = slice[i].0;
        }
    });
    kv_row(ui, icons, pal, "Maximum bitrate", None, 36.0, |ui, w| {
        let labels: Vec<&str> = rates.iter().map(|(_, l)| *l).collect();
        let idx = rates.iter().position(|(v, _)| *v == c.max_bitrate_mbps).unwrap_or(0);
        if let Some(i) = select_pair(ui, Id::unique(("output", 0, 2)), w, idx, &labels) {
            c.max_bitrate_mbps = rates[i].0;
        }
    });
    kv_row(ui, icons, pal, "Video encoder", None, 36.0, |ui, w| {
        use crate::skins::vlc::settings_pages::{CAST_ENCODERS as opts, encoder_index, apply_encoder};
        let labels: Vec<&str> = opts.iter().map(|(_, l)| *l).collect();
        let idx = encoder_index(c);
        if let Some(i) = select_pair(ui, Id::unique(("output", 0, 3)), w, idx, &labels) {
            apply_encoder(c, i);
        }
    });
    kv_row(ui, icons, pal, "Convert HDR to SDR", None, 34.0, |ui, _| {
        rect_toggle(ui, Id::unique(("output", 0, 4)), &mut c.force_sdr, "Cast to device Convert HDR to SDR", pal);
    });
    kv_row(ui, icons, pal, "Force stereo audio", None, 34.0, |ui, _| {
        rect_toggle(ui, Id::unique(("output", 0, 5)), &mut c.force_stereo, "Cast to device Force stereo", pal);
    });
    kv_row(ui, icons, pal, "Normalize volume", None, 34.0, |ui, _| {
        rect_toggle(ui, Id::unique(("output", 0, 6)), &mut c.normalize_loudness, "Cast to device Normalize volume", pal);
    });
    kv_row(ui, icons, pal, "Subtitle mode", None, 36.0, |ui, w| {
        let labels = ["Stream", "Burn in"];
        let idx = usize::from(c.always_burn_subtitles);
        if let Some(i) = select_pair(ui, Id::unique(("output", 0, 7)), w, idx, &labels) {
            c.always_burn_subtitles = i == 1;
        }
    });

    inline_options(ui, |ui, tk, all| {
        all.recording.discover_cast = state.settings.vlc_cast.discover;
        all.recording.cast_quality_idx = state.settings.vlc_cast.quality.min(2).into();
        crate::skins::vlc::settings_pages::casting(ui, tk, &mut all.recording);
        state.settings.vlc_cast.discover = all.recording.discover_cast;
        state.settings.vlc_cast.quality = all.recording.cast_quality_idx.min(2) as u8;
    });

    ui.add_space(18.0);
    section_title(ui, crate::tr("Streaming"), pal);
    kv_row(ui, icons, pal, "Maximum resolution", Some("Upper height limit for transcoded HLS streams."), 36.0, |ui, w| {
        let labels: Vec<&str> = heights.iter().map(|(_, l)| *l).collect();
        let idx = heights.iter().position(|(v, _)| *v == server.max_stream_height).unwrap_or(0);
        if let Some(i) = select_pair(ui, Id::unique(("output", 1, 1)), w, idx, &labels) {
            server.max_stream_height = heights[i].0;
        }
    });
    kv_row(ui, icons, pal, "Maximum bitrate", None, 36.0, |ui, w| {
        let labels: Vec<&str> = rates.iter().map(|(_, l)| *l).collect();
        let idx = rates.iter().position(|(v, _)| *v == server.max_stream_bitrate_mbps).unwrap_or(0);
        if let Some(i) = select_pair(ui, Id::unique(("output", 1, 2)), w, idx, &labels) {
            server.max_stream_bitrate_mbps = rates[i].0;
        }
    });
    kv_row(ui, icons, pal, "Video encoder", None, 36.0, |ui, w| {
        let labels: Vec<&str> = encoders.iter().map(|(_, l)| *l).collect();
        let idx = encoders.iter().position(|(v, _)| *v == server.stream_encoder).unwrap_or(0);
        if let Some(i) = select_pair(ui, Id::unique(("output", 1, 3)), w, idx, &labels) {
            server.stream_encoder = encoders[i].0.clone();
        }
    });
    kv_row(ui, icons, pal, "Convert HDR to SDR", None, 34.0, |ui, _| {
        rect_toggle(ui, Id::unique(("output", 1, 4)), &mut server.stream_force_sdr, "Media server Convert HDR to SDR", pal);
    });
    kv_row(ui, icons, pal, "Force stereo audio", None, 34.0, |ui, _| {
        rect_toggle(ui, Id::unique(("output", 1, 5)), &mut server.stream_force_stereo, "Media server Force stereo", pal);
    });
    kv_row(ui, icons, pal, "Normalize volume", None, 34.0, |ui, _| {
        rect_toggle(ui, Id::unique(("output", 1, 6)), &mut server.stream_normalize_loudness, "Media server Normalize volume", pal);
    });
    kv_row(ui, icons, pal, "Subtitle mode", None, 36.0, |ui, w| {
        let labels = ["Stream", "Burn in"];
        let idx = usize::from(server.stream_burn_subtitles);
        if let Some(i) = select_pair(ui, Id::unique(("output", 1, 7)), w, idx, &labels) {
            server.stream_burn_subtitles = i == 1;
        }
    });

    ui.add_space(10.0);
    ui.label(
        RichText::new("Subtitle handling applies to selected tracks. Image subtitles require burning. Server conversion applies to transcoded HLS streams.")
            .size(12.0)
            .color(pal.text_muted),
    );
    if !server.allow_transcoding || server.stream_method != "hls" {
        ui.add_space(4.0);
        ui.label(
            RichText::new("Check the transcoding and stream method in Network to use server HLS conversion.")
                .size(12.0)
                .color(pal.accent),
        );
    }

    ui.add_space(14.0);
    kv_row(ui, icons, pal, "Reset streaming defaults", None, 36.0, |ui, _| {
        if dark_button(ui, "Reset streaming", 136.0, pal).clicked() {
            reset_streaming(&mut state.settings);
        }
    });
}

fn render_library_tab(
    ui: &mut Ui,
    state: &mut ShellState,
    _tokens: &ShellTokens,
    pal: &SettingsPalette,
    icons: &IconRegistry,
) -> Option<ShellAction> {
    let mut out = None;

    section_title(ui, "Watched Folders", pal);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        if accent_button(ui, "+ Add folder", 112.0, pal).clicked() {
            out = Some(ShellAction::AddFolderPicker);
        }
        if dark_button(ui, crate::tr("Folders"), 92., pal).clicked() {
            state.leave_settings();
            state.selected_nav = crate::shell_state::NavItem::Scans;
            out = Some(ShellAction::SelectNav(state.selected_nav));
        }
        if dark_button(ui, "Rescan all", 104.0, pal).clicked() {
            out = Some(ShellAction::ScanAllFolders);
        }
    });
    ui.add_space(10.0);

    Frame::new()
        .fill(pal.input_bg)
        .stroke(Stroke::new(1.0, pal.border))
        .corner_radius(CornerRadius::same(6))
        .inner_margin(egui::Margin::same(12))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            if state.root_folders.is_empty() {
                ui.label(
                    RichText::new("Add a folder to start scanning for media.")
                        .size(12.5)
                        .color(pal.text_muted),
                );
            }
            for (idx, folder) in state.root_folders.iter().enumerate() {
                if idx > 0 {
                    ui.add_space(8.0);
                    subtle_divider(ui, pal);
                    ui.add_space(8.0);
                }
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
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = 10.0;
                    let (ir, _) = ui.allocate_exact_size(vec2(16.0, 16.0), Sense::hover());
                    icons.paint_icon(ui, "folder", ir, pal.accent);
                    ui.add(
                        egui::Label::new(
                            RichText::new(&folder.name)
                                .strong()
                                .size(13.5)
                                .color(pal.text_primary),
                        )
                        .truncate(),
                    )
                    .on_hover_text(path.display().to_string());
                    ui.label(
                        RichText::new(format!("{} items", format_with_commas(count)))
                            .size(12.0)
                            .color(pal.text_muted),
                    );
                    ui.label(
                        RichText::new(status).size(12.0).color(
                            if status.starts_with("Scan failed") {
                                pal.danger_text
                            } else {
                                pal.text_muted
                            },
                        ),
                    );
                });
                ui.add_space(6.0);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                    ui.add_enabled_ui(!status.starts_with("Scanning"), |ui| {
                        if dark_button(ui, "Scan now", 82.0, pal).clicked() {
                            out = Some(ShellAction::ScanFolder(path.clone()));
                        }
                    });
                    if dark_button(ui, crate::tr("Open"), 68.0, pal).clicked() {
                        out = Some(ShellAction::OpenWatchedFolder(path.clone()));
                    }
                    if dark_button(ui, "Exclude subfolder…", 136.0, pal).clicked() {
                        out = Some(ShellAction::ExcludeSubfolderInRoot(path.clone()));
                    }
                    let rm_resp = ui
                        .add(
                            egui::Button::new(
                                RichText::new(crate::tr("Remove")).size(12.5).color(pal.danger_text),
                            )
                            .fill(pal.surface_elevated)
                            .stroke(Stroke::new(1.0, pal.border))
                            .corner_radius(5)
                            .min_size(vec2(76.0, 30.0)),
                        )
                        .on_hover_cursor(CursorIcon::PointingHand);
                    if rm_resp.clicked() {
                        out = Some(ShellAction::RemoveFolder(path.clone()));
                    }
                });
            }
        });

    ui.add_space(8.0);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 18.0;
        if ui.link("Open Folder Scans →").clicked() {
            out = Some(ShellAction::SelectNav(crate::shell_state::NavItem::Scans));
        }
        if ui.link("System permissions →").clicked() {
            state.settings_section = 8;
        }
    });

    ui.add_space(20.0);

    let full_w = ui.available_width();
    ui.allocate_ui_with_layout(
        vec2(full_w, 32.0),
        Layout::left_to_right(Align::Center),
        |ui| {
            ui.label(
                RichText::new("Excluded Folders")
                    .font(crate::cnx_theme::font_outfit_semibold(14.5))
                    .color(pal.text_primary),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let button = dark_button(ui, "Exclude folder…", 124.0, pal);
                if let [root] = state.root_folders.as_slice() {
                    if button.clicked() {
                        out = Some(ShellAction::ExcludeSubfolderInRoot(root.path.clone()));
                    }
                } else {
                    egui::Popup::menu(&button)
                        .frame(
                            Frame::popup(ui.style())
                                .fill(pal.sidebar_bg)
                                .stroke(Stroke::new(1.0, pal.border_strong))
                                .corner_radius(6),
                        )
                        .show(|ui| {
                            ui.set_width(220.0);
                            ui.label(if state.root_folders.is_empty() {
                                "Add a library folder first."
                            } else {
                                "Choose a parent folder"
                            });
                            egui::ScrollArea::vertical()
                                .max_height(288.0)
                                .show(ui, |ui| {
                                    for root in &state.root_folders {
                                        if crate::ui_kit::menu_action(
                                            ui,
                                            "folder",
                                            &root.path.display().to_string(),
                                            pal.text_primary,
                                            pal.nav_hover_bg,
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

    Frame::new()
        .fill(pal.input_bg)
        .stroke(Stroke::new(1.0, pal.border))
        .corner_radius(CornerRadius::same(6))
        .inner_margin(egui::Margin::symmetric(12, 10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            if state.excluded_paths.is_empty() {
                ui.label(
                    RichText::new("No folders excluded")
                        .size(12.5)
                        .color(pal.text_muted),
                );
            } else {
                for (i, excluded) in state.excluded_paths.iter().enumerate() {
                    if i > 0 {
                        subtle_divider(ui, pal);
                    }
                    let ex_path = excluded.display().to_string();
                    let short_label = format_excluded_folder(excluded, &state.root_folders);
                    ui.allocate_ui_with_layout(
                        vec2(ui.available_width(), 38.0),
                        Layout::left_to_right(Align::Center),
                        |ui| {
                            let (ir, _) = ui.allocate_exact_size(vec2(16.0, 16.0), Sense::hover());
                            icons.paint_icon(ui, "folder", ir, pal.text_muted);
                            ui.add_space(8.0);
                            ui.add(
                                egui::Label::new(
                                    RichText::new(&short_label)
                                        .size(12.5)
                                        .color(pal.text_label),
                                )
                                .truncate(),
                            )
                            .on_hover_text(&ex_path);
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if dark_button(ui, "Restore", 76.0, pal).clicked() {
                                    out = Some(ShellAction::IncludeSubfolder(excluded.clone()));
                                }
                            });
                        },
                    );
                }
            }
        });

    out
}

fn render_integrations_tab(
    ui: &mut Ui,
    state: &mut ShellState,
    tokens: &ShellTokens,
    pal: &SettingsPalette,
    icons: &IconRegistry,
    integration_dialog: &mut Option<IntegrationDialogKind>,
    out_action: &mut ShellAction,
) {
    use IntegrationDialogKind::*;
    super::plugin_settings(ui, state, tokens);

    let row_item = |ui: &mut Ui,
                    icon: &str,
                    name: &str,
                    (color, status): (Color32, &str),
                    configurable: bool,
                    controls: &mut dyn FnMut(&mut Ui)|
     -> bool {
        let width = ui.available_width().max(160.0);
        let controls_w = 96.0;
        let mut clicked = false;
        ui.push_id(name, |ui| {
            ui.allocate_ui_with_layout(
                vec2(width, 46.0),
                Layout::left_to_right(Align::Center),
                |ui| {
                    let left_w = (width - controls_w - 8.0).max(120.0);
                    let (r, hit) = ui.allocate_exact_size(vec2(left_w, 42.0), Sense::click());
                    hit.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name));
                    if hit.has_focus() {
                        paint_focus_ring(ui, r, 5, pal.accent);
                    }
                    if hit.hovered() {
                        ui.painter()
                            .rect_filled(r, CornerRadius::same(5), pal.nav_hover_bg);
                    }
                    icons.paint_icon(
                        ui,
                        icon,
                        Rect::from_center_size(pos2(r.left() + 14.0, r.center().y), vec2(18.0, 18.0)),
                        pal.text_label,
                    );
                    ui.painter().text(
                        pos2(r.left() + 34.0, r.center().y),
                        Align2::LEFT_CENTER,
                        name,
                        FontId::proportional(13.0),
                        pal.text_primary,
                    );
                    if left_w >= 240.0 {
                        let dot = pos2(r.right() - 120.0, r.center().y);
                        ui.painter().circle_filled(dot, 3.2, color);
                        ui.painter().text(
                            dot + vec2(9.0, 0.0),
                            Align2::LEFT_CENTER,
                            status,
                            FontId::proportional(12.0),
                            pal.text_muted,
                        );
                    }
                    let hit = hit.on_hover_cursor(CursorIcon::PointingHand);
                    clicked = if configurable {
                        hit.on_hover_text(format!("Configure {name}")).clicked()
                    } else {
                        hit.clicked()
                    };
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        controls(ui);
                    });
                },
            );
        });
        clicked
    };

    section_title(ui, "Metadata & Activity", pal);
    for (kind, icon, name) in [
        (Tmdb, "settings.tmdb", "TMDB"),
        (Omdb, "settings.omdb", "OMDb"),
        (Trakt, "settings.trakt", "Trakt"),
        (Discord, "settings.discord", "Discord"),
    ] {
        let id = kind.service();
        let configured = state.integration_configured(id);
        let status = integration_status_visual(state, id, tokens);
        let mut edit = false;
        let row = row_item(ui, icon, name, status, true, &mut |ui| {
            if configured {
                let settings = &mut state.settings;
                let (enabled, label) = match kind {
                    Tmdb => (&mut settings.tmdb_enabled, "TMDB metadata"),
                    Omdb => (&mut settings.omdb_enabled, "OMDb ratings"),
                    Trakt => (&mut settings.trakt_scrobble, "Trakt scrobbling"),
                    Discord => (&mut settings.discord_rpc_enabled, "Share Discord activity"),
                    OpenSubtitles => (&mut settings.opensubtitles_auto_download, "Auto-download subtitles"),
                };
                rect_toggle(ui, Id::unique(id), enabled, label, pal).on_hover_text(label);
            } else {
                edit = dark_button(ui, "Connect", 84.0, pal).clicked();
            }
        });
        if row || edit {
            *integration_dialog = Some(kind);
        }
    }

    ui.add_space(18.0);

    section_title(ui, "Subtitles & Timestamps", pal);
    {
        let id = OpenSubtitles.service();
        let configured = state.integration_configured(id);
        let status = integration_status_visual(state, id, tokens);
        let mut edit = false;
        let row = row_item(
            ui,
            "settings.opensubtitles",
            "OpenSubtitles",
            status,
            true,
            &mut |ui| {
                if configured {
                    rect_toggle(
                        ui,
                        Id::unique(id),
                        &mut state.settings.opensubtitles_auto_download,
                        "Auto-download subtitles",
                        pal,
                    );
                } else {
                    edit = dark_button(ui, "Connect", 84.0, pal).clicked();
                }
            },
        );
        if row || edit {
            *integration_dialog = Some(OpenSubtitles);
        }
    }
    for (id, icon, name) in [
        ("introdb", "settings.introdb", "IntroDB"),
        ("theintrodb", "settings.theintrodb", "TheIntroDB"),
    ] {
        let status = integration_status_visual(state, id, tokens);
        let enabled = if id == "introdb" {
            &mut state.settings.introdb_enabled
        } else {
            &mut state.settings.theintrodb_enabled
        };
        if row_item(ui, icon, name, status, false, &mut |ui| {
            rect_toggle(ui, Id::unique(id), enabled, name, pal);
        }) {
            *enabled = !*enabled;
        }
    }
    {
        let enabled = &mut state.settings.audio_lyrics;
        let color = pal.text_muted;
        if row_item(
            ui,
            "transport.audio",
            "Player lyrics",
            (color, if *enabled { "Local files" } else { "Disabled" }),
            false,
            &mut |ui| {
                rect_toggle(ui, Id::unique("player_lyrics"), enabled, "Player lyrics", pal);
            },
        ) {
            *enabled = !*enabled;
        }
    }

    ui.add_space(16.0);
    subtle_divider(ui, pal);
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
        if !state.can_check_integration(id) {
            continue;
        }
        any_enabled = true;
        if let Some(Invalid(reason) | Unreachable(reason)) = state.api_connection_status.get(id) {
            if !state.api_connection_checking.contains(id) {
                ui.label(
                    RichText::new(format!("{label} · {reason}"))
                        .size(12.0)
                        .color(pal.danger_text),
                );
            }
        }
    }
    let checking = any_api_checking(state);
    if checking {
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(100));
    }
    ui.allocate_ui_with_layout(
        vec2(ui.available_width(), 36.0),
        Layout::right_to_left(Align::Center),
        |ui| {
            let lbl = if checking {
                "Checking…"
            } else {
                "Check connections"
            };
            ui.add_enabled_ui(any_enabled && !checking, |ui| {
                if dark_button(ui, lbl, 144.0, pal).clicked() {
                    *out_action = ShellAction::CheckAllApiConnections;
                }
            });
        },
    );
}

fn render_general_tab(
    ui: &mut Ui,
    state: &mut ShellState,
    tokens: &ShellTokens,
    pal: &SettingsPalette,
    icons: &IconRegistry,
    confirm_dialog: &mut Option<ConfirmDialogKind>,
) -> Option<ShellAction> {
    let mut out_action = None;

    let settings = &mut state.settings;
    section_title(ui, "Window", pal);
    for (label, value) in [
        ("Start in compact mode", &mut settings.vlc_start_compact),
        ("Show the file name in the title bar", &mut settings.vlc_show_file_in_title),
        ("Show controls in fullscreen", &mut settings.vlc_show_controls_in_fullscreen),
        ("Reduce motion", &mut settings.prefers_reduced_motion),
    ] {
        kv_row(ui, icons, pal, label, None, 44., |ui, _| {
            rect_toggle(ui, Id::unique(label), value, label, pal);
        });
    }
    inline_options(ui, |ui, tk, all| {
        let w = &mut settings.vlc_window;
        let editor = &mut all.interface;
        editor.resize_to_fit_idx = usize::from(w.fit_video);
        editor.remember_window_geo = w.remember_geometry;
        editor.show_decorations = w.decorations;
        editor.fullscreen_screen_idx = usize::from(w.primary_fullscreen);
        crate::skins::vlc::settings_pages::window(ui, tk, editor, w);
        w.fit_video = editor.resize_to_fit_idx == 1;
        w.remember_geometry = editor.remember_window_geo;
        if !w.remember_geometry { w.geometry = None; }
        w.decorations = editor.show_decorations;
        w.primary_fullscreen = editor.fullscreen_screen_idx == 1;
    });

    ui.add_space(18.0);
    section_title(ui, "Appearance", pal);

    kv_row(
        ui,
        icons,
        pal,
        "Interface theme",
        Some("Select the player and shell visual style."),
        36.0,
        |ui, w| {
            let selected_idx = SETTINGS_THEMES
                .iter()
                .position(|t| t.id == state.settings.skin_id)
                .unwrap_or(3);
            let theme_labels: Vec<&str> = SETTINGS_THEMES.iter().map(|t| t.name).collect();
            if let Some(i) = dark_select(
                ui,
                Id::unique("settings_theme_select"),
                w,
                theme_labels[selected_idx],
                &theme_labels,
                pal,
                icons,
            ) {
                let id = SETTINGS_THEMES[i].id;
                state.settings.skin_id = id.to_string();
                state.settings.custom_skin_path.clear();
                state.settings.accent_color.clear();
                state.skin_load_error = None;
            }
        },
    );

    kv_row(
        ui,
        icons,
        pal,
        "Color mode",
        Some("Choose light, dark, or match your operating system."),
        36.0,
        |ui, w| {
            let modes = ["dark", "light", "system"];
            let labels = ["Dark", "Light", "System"];
            let cur = if state.settings.skin_id == "vlc" {
                state.settings.vlc_appearance.as_str()
            } else {
                state.settings.theme_mode.as_str()
            };
            let idx = modes
                .iter()
                .position(|m| m.eq_ignore_ascii_case(cur))
                .unwrap_or(0);
            if let Some(i) =
                amber_segmented(ui, Id::unique("settings_theme_mode"), &labels, idx, w, pal)
            {
                state.settings.theme_mode = modes[i].to_string();
                if state.settings.skin_id == "vlc" {
                    state.settings.vlc_appearance = modes[i].to_string();
                }
            }
        },
    );

    kv_row(ui, icons, pal, "Accent color", None, 40.0, |ui, _| {
        if let Some(col) = accent_swatch_bar(ui, pal.accent, ACCENT_SWATCHES, pal) {
            state.settings.accent_color = hex(col);
            state.settings.vlc_player_accent = Some([col.r(), col.g(), col.b()]);
        }
    });

    kv_row(
        ui,
        icons,
        pal,
        crate::tr("Text size"),
        Some("Adjust interface typography scaling."),
        36.0,
        |ui, w| {
            let vals = [150u8, 140, 130, 120, 110, 100, 90, 80];
            let labels = [
                "150%", "140%", "130%", "Extra Large (120%)", "Large (110%)",
                "Medium (100%)", "Small (90%)", "80%",
            ];
            let idx = vals
                .iter()
                .position(|v| *v == state.settings.text_scale_pct)
                .unwrap_or(5);
            if let Some(i) = dark_select(
                ui,
                Id::unique("set_interface_text_size"),
                w,
                labels[idx],
                &labels,
                pal,
                icons,
            ) {
                state.settings.text_scale_pct = vals[i];
            }
        },
    );

    ui.add_space(18.0);

    section_title(ui, "Privacy", pal);
    kv_row(
        ui,
        icons,
        pal,
        "Keep watch history",
        Some("Changes apply to future local saves. Existing records stay on this device."),
        34.0,
        |ui, _| {
            rect_toggle(
                ui,
                Id::unique("keep_history"),
                &mut state.settings.keep_watch_history,
                "Keep watch history",
                pal,
            );
        },
    );
    kv_row(
        ui,
        icons,
        pal,
        "Save playback progress",
        Some("Remember timestamps so you can resume where you left off."),
        34.0,
        |ui, _| {
            rect_toggle(
                ui,
                Id::unique("save_progress"),
                &mut state.settings.save_playback_progress,
                "Save playback progress",
                pal,
            );
        },
    );
    kv_row(ui, icons, pal, "Clear watch history", None, 36.0, |ui, _| {
        if dark_button(ui, "Clear history", 120.0, pal).clicked() {
            *confirm_dialog = Some(ConfirmDialogKind::ClearWatchHistory);
        }
    });
    kv_row(ui, icons, pal, "Reset playback progress", None, 36.0, |ui, _| {
        if dark_button(ui, "Reset progress", 120.0, pal).clicked() {
            *confirm_dialog = Some(ConfirmDialogKind::ClearResumePositions);
        }
    });

    ui.add_space(18.0);

    section_title(ui, "Startup & Updates", pal);
    kv_row(ui, icons, pal, "Feedback", None, 36., |ui, _| {
        if dark_button(ui, "Suggest a feature", 156., pal).clicked() {
            state.request_idea = true;
        }
    });
    kv_row(
        ui,
        icons,
        pal,
        "Check for updates automatically",
        Some("Check for newer Valor releases when the app opens."),
        34.0,
        |ui, _| {
            rect_toggle(
                ui,
                Id::unique("settings_auto_update_enabled"),
                &mut state.settings.auto_update_enabled,
                "Check for updates automatically",
                pal,
            );
        },
    );
    kv_row(
        ui,
        icons,
        pal,
        &format!("Version {}", env!("CARGO_PKG_VERSION")),
        None,
        36.0,
        |_, _| {},
    );
    if software_update_row(ui, tokens, state.update_label.as_deref()).clicked() {
        state.update_check_requested = state.update_label.is_none();
        state.update_open = true;
        ui.ctx().request_repaint();
    }

    let w = ui.available_width();
    let whats_new_id = Id::unique("settings_whats_new_open");
    let mut whats_new_open = ui
        .ctx()
        .data(|d| d.get_temp::<bool>(whats_new_id).unwrap_or(false));
    let (wn_r, wn_resp) = ui.allocate_exact_size(vec2(w, 38.0), Sense::click());
    if wn_resp.has_focus() {
        paint_focus_ring(ui, wn_r, 5, pal.accent);
    }
    if wn_resp.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        ui.painter()
            .rect_filled(wn_r, CornerRadius::same(5), pal.nav_hover_bg);
    }
    let wn_ir = Rect::from_center_size(pos2(wn_r.left() + 10.0, wn_r.center().y), vec2(15.0, 15.0));
    icons.paint_icon(ui, "settings.info_circle", wn_ir, pal.accent);
    ui.painter().text(
        pos2(wn_r.left() + 26.0, wn_r.center().y),
        Align2::LEFT_CENTER,
        "What's new in this version",
        FontId::proportional(13.0),
        pal.text_label,
    );
    let ver_tag = format!("v{}", env!("CARGO_PKG_VERSION"));
    let ver_font = FontId::proportional(10.5);
    let ver_galley = ui.painter().layout_no_wrap(ver_tag.clone(), ver_font.clone(), pal.accent);
    let pill_w = ver_galley.size().x + 12.0;
    let pill_r = Rect::from_center_size(
        pos2(wn_r.right() - 26.0 - pill_w * 0.5, wn_r.center().y),
        vec2(pill_w, 19.0),
    );
    ui.painter()
        .rect_filled(pill_r, CornerRadius::same(9), pal.accent_tint);
    ui.painter().text(
        pill_r.center(),
        Align2::CENTER_CENTER,
        ver_tag,
        ver_font,
        pal.accent,
    );
    icons.paint_icon(
        ui,
        "chevron-right",
        Rect::from_center_size(pos2(wn_r.right() - 10.0, wn_r.center().y), vec2(12.0, 12.0)),
        pal.text_muted,
    );
    if wn_resp.clicked() {
        whats_new_open = true;
        ui.ctx().data_mut(|d| d.insert_temp(whats_new_id, true));
    }
    if whats_new_open {
        let mut close = false;
        let bounds = ui.ctx().content_rect();
        let modal = crate::skin_layout::for_skin(&state.settings.skin_id).modals
            .release_notes(pal.window_bg, pal.border_strong)
            .show(ui.ctx(), |ui| {
                ui.set_width((bounds.width() - 80.0).clamp(240.0, 620.0));
                ui.horizontal(|ui| {
                    section_title(ui, "What’s new in Valor", pal);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        close = ui.button("×").on_hover_text("Dismiss").clicked();
                    });
                });
                ui.colored_label(pal.text_muted, concat!("Version ", env!("CARGO_PKG_VERSION"), "   ·   December 31, 2026"));
                ui.add_space(12.0);
                egui::ScrollArea::vertical()
                    .max_height((bounds.height() - 210.0).max(80.0))
                    .show(ui, |ui| {
                        Frame::new()
                            .fill(pal.sidebar_bg)
                            .stroke(Stroke::new(1.0, pal.border))
                            .inner_margin(16)
                            .corner_radius(6)
                            .show(ui, |ui| {
                                ui.colored_label(pal.accent, RichText::new("NEW").strong());
                                section_title(ui, "VLC skin and playback controls", pal);
                                ui.label("Use the VLC skin for compact settings, in-player controls and picture-in-picture playback.");
                                ui.add_space(8.0);
                                if ui.link("Explore Playback →").clicked() {
                                    state.settings_section = 0;
                                    close = true;
                                }
                            });
                        for (kind, detail) in [
                            ("Improved", "Match the full title and release year to avoid picking the wrong remake."),
                            ("Improved", "Choose a source when several links point to the same video."),
                            ("New", "Compare Adaptive and Conservative in the downloader tester."),
                            ("Fixed", "Playback can fall back to a memory cache when disk space runs low."),
                        ] {
                            ui.add_space(10.0);
                            ui.label(RichText::new(kind).strong().color(pal.text_primary));
                            ui.label(RichText::new(detail).color(pal.text_label));
                            ui.add_space(6.0);
                            subtle_divider(ui, pal);
                        }
                    });
                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    ui.hyperlink_to(
                        "View all releases ↗",
                        "https://github.com/harsheye/valor/releases",
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        close |= accent_button(ui, "Got it", 90.0, pal).clicked();
                    });
                });
            });
        if close || modal.should_close() {
            ui.ctx().data_mut(|d| d.insert_temp(whats_new_id, false));
        }
    }

    let (tour_r, tour_resp) = ui.allocate_exact_size(vec2(w, 38.0), Sense::click());
    if tour_resp.has_focus() {
        paint_focus_ring(ui, tour_r, 5, pal.accent);
    }
    if tour_resp.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        ui.painter()
            .rect_filled(tour_r, CornerRadius::same(5), pal.nav_hover_bg);
    }
    let play_r =
        Rect::from_center_size(pos2(tour_r.left() + 10.0, tour_r.center().y), vec2(14.0, 14.0));
    icons.paint_icon(ui, "settings.playback", play_r, pal.text_muted);
    ui.painter().text(
        pos2(tour_r.left() + 26.0, tour_r.center().y),
        Align2::LEFT_CENTER,
        "Replay tour",
        FontId::proportional(13.0),
        pal.text_label,
    );
    icons.paint_icon(
        ui,
        "chevron-right",
        Rect::from_center_size(pos2(tour_r.right() - 10.0, tour_r.center().y), vec2(12.0, 12.0)),
        pal.text_muted,
    );
    if tour_resp.clicked() {
        state.leave_settings();
        state.tour.start();
    }

    ui.add_space(18.0);

    if advanced_options_bar(
        ui,
        icons,
        Id::unique("settings_general_advanced"),
        "Advanced Options",
        pal,
    ) {
        ui.add_space(14.0);
        section_title(ui, "Theme Customization", pal);
        if let Some(act) = appearance_with_icons(ui, state, tokens, Some(icons)) {
            out_action = Some(act);
        }
        #[cfg(windows)]
        {
            ui.add_space(14.0);
            subtle_divider(ui, pal);
            ui.add_space(10.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                if dark_button(ui, "Repair Open With", 132.0, pal).clicked() {
                    out_action = Some(ShellAction::RegisterFileAssociations);
                }
                if dark_button(ui, "Default Apps…", 120.0, pal).clicked() {
                    out_action = Some(ShellAction::OpenDefaultAppsSettings);
                }
            });
        }
        ui.add_space(14.0);
        subtle_divider(ui, pal);
        ui.add_space(10.0);
        kv_row(ui, icons, pal, "Quit Valor", None, 36.0, |ui, _| {
            if dark_button(ui, "Quit Valor", 104.0, pal).clicked() {
                out_action = Some(ShellAction::QuitApplication);
            }
        });
    }

    out_action
}

fn render_permissions_tab(
    ui: &mut Ui,
    state: &mut ShellState,
    _tokens: &ShellTokens,
    pal: &SettingsPalette,
    icons: &IconRegistry,
    action: &mut ShellAction,
) {
    section_title(ui, "Local Network", pal);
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

    kv_row(ui, icons, pal, "Discovery", None, 34.0, |ui, _| {
        ui.label(RichText::new(discovery_text).size(12.5).color(pal.text_label));
    });
    kv_row(ui, icons, pal, "Casting", None, 34.0, |ui, _| {
        ui.label(RichText::new(casting_text).size(12.5).color(pal.text_label));
    });
    ui.add_space(6.0);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        if accent_button(ui, "Scan devices", 114.0, pal).clicked() {
            *action = ShellAction::Permission("scan");
        }
        if dark_button(ui, "Local Network", 118.0, pal).clicked() {
            *action = ShellAction::Permission("network");
        }
        let (fw_r, fw_resp) = ui.allocate_exact_size(vec2(84.0, 30.0), Sense::click());
        if fw_resp.has_focus() {
            paint_focus_ring(ui, fw_r, 5, pal.accent);
        }
        if fw_resp.hovered() {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }
        ui.painter().text(
            pos2(fw_r.left() + 4.0, fw_r.center().y),
            Align2::LEFT_CENTER,
            "Firewall",
            FontId::proportional(12.5),
            if fw_resp.hovered() { pal.text_primary } else { pal.text_label },
        );
        ui.painter().hline(
            (fw_r.left() + 4.0)..=(fw_r.left() + 50.0),
            fw_r.center().y + 8.0,
            Stroke::new(1.0, pal.text_muted),
        );
        icons.paint_icon(
            ui,
            "settings.external",
            Rect::from_center_size(pos2(fw_r.left() + 62.0, fw_r.center().y), vec2(12.0, 12.0)),
            pal.text_muted,
        );
        if fw_resp.clicked() {
            *action = ShellAction::Permission("firewall");
        }
    });
    if let Some(err) = &state.lan_access_error {
        ui.add_space(6.0);
        ui.label(RichText::new(err).size(12.0).color(pal.danger_text));
    }
    if !state.permission_message.is_empty() {
        ui.add_space(4.0);
        ui.label(
            RichText::new(&state.permission_message)
                .size(12.0)
                .color(pal.text_muted),
        );
    }
    #[cfg(windows)]
    {
        ui.add_space(8.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            if dark_button(ui, "Allow private LAN", 130.0, pal).clicked() {
                *action = ShellAction::Permission("allow");
            }
            if dark_button(ui, "Remove Valor rules", 140.0, pal).clicked() {
                *action = ShellAction::Permission("remove");
            }
        });
    }

    ui.add_space(18.0);

    section_title(ui, "Background & Startup", pal);
    kv_row(
        ui,
        icons,
        pal,
        "Launch at login",
        Some("Start Valor automatically when you sign in."),
        34.0,
        |ui, _| {
            if rect_toggle(
                ui,
                Id::unique("set_start_at_sign_in"),
                &mut state.settings.valor_share.start_at_sign_in,
                "Launch at login",
                pal,
            )
            .changed()
            {
                *action = ShellAction::SaveValorShareSettings;
            }
        },
    );
    kv_row(
        ui,
        icons,
        pal,
        "Run in background",
        Some("Keep media sharing services running after closing the window."),
        34.0,
        |ui, _| {
            if rect_toggle(
                ui,
                Id::unique("set_run_in_background"),
                &mut state.settings.valor_share.run_in_background,
                "Run in background",
                pal,
            )
            .changed()
            {
                *action = ShellAction::SaveValorShareSettings;
            }
        },
    );
    if !state.login_status.is_empty() {
        ui.label(RichText::new(&state.login_status).size(12.0).color(pal.text_muted));
    }
    kv_row(ui, icons, pal, "System login settings", None, 36.0, |ui, _| {
        let lbl = if cfg!(target_os = "macos") {
            "Open Login Items"
        } else {
            "Open system settings"
        };
        if dark_button(ui, lbl, 144.0, pal).clicked() {
            *action = ShellAction::Permission("startup");
        }
    });

    ui.add_space(18.0);

    section_title(ui, "Files & Removable Drives", pal);
    ui.label(
        RichText::new("Your system controls access to folders and removable drives. Reconnect missing drives or allow access, then scan again.")
            .size(12.0)
            .color(pal.text_muted),
    );
    ui.add_space(8.0);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        if accent_button(ui, "+ Add folder", 112.0, pal).clicked() {
            *action = ShellAction::AddFolderPicker;
        }
        if dark_button(ui, "System permissions", 148.0, pal).clicked() {
            *action = ShellAction::Permission("files");
        }
    });
    ui.add_space(6.0);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 18.0;
        if ui.link("Manage in Library →").clicked() {
            state.settings_section = 5;
        }
        if ui.link("Folder Scans →").clicked() {
            *action = ShellAction::SelectNav(crate::shell_state::NavItem::Scans);
        }
    });
    ui.add_space(10.0);

    Frame::new()
        .fill(pal.input_bg)
        .stroke(Stroke::new(1.0, pal.border))
        .corner_radius(CornerRadius::same(6))
        .inner_margin(egui::Margin::symmetric(12, 10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            if state.root_folders.is_empty() {
                ui.label(
                    RichText::new("No watched folders yet.")
                        .size(12.5)
                        .color(pal.text_muted),
                );
            }
            for (index, root) in state.root_folders.iter().enumerate() {
                if index > 0 {
                    ui.add_space(6.0);
                    subtle_divider(ui, pal);
                    ui.add_space(6.0);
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
                    ui.spacing_mut().item_spacing.x = 10.0;
                    ui.label(
                        RichText::new(&root.name)
                            .strong()
                            .size(12.5)
                            .color(pal.text_primary),
                    )
                    .on_hover_text(root.path.display().to_string());
                    ui.label(RichText::new(status).size(12.0).color(pal.text_muted));
                    ui.add_enabled_ui(!status.starts_with("Scanning"), |ui| {
                        if dark_button(ui, "Scan now", 82.0, pal).clicked() {
                            *action = ShellAction::ScanFolder(root.path.clone());
                        }
                    });
                });
            }
        });

    if !cfg!(target_os = "macos") {
        ui.add_space(10.0);
        kv_row(ui, icons, pal, "Removable drives", None, 36.0, |ui, w| {
            let keys = ["all", "ask", "off"];
            let labels = ["All connected drives", "Ask each time", "Disabled"];
            let idx = keys
                .iter()
                .position(|k| *k == state.settings.scoped_removable_drive_access)
                .unwrap_or(0);
            if let Some(i) = dark_select(
                ui,
                Id::unique("perm_removable_drives"),
                w,
                labels[idx],
                &labels,
                pal,
                icons,
            ) {
                state.settings.scoped_removable_drive_access = keys[i].into();
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn chrome_controls_toggle_select_expand_and_slide() {
        let ctx = egui::Context::default();
        let tokens = ShellTokens::from_skin_id("vlc");
        let pal = SettingsPalette::resolve(&tokens, None);
        let icons = IconRegistry::new();

        let mut on = false;
        let frame = |on: &mut bool, events| {
            let mut rect = Rect::NOTHING;
            let mut changed = false;
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(400., 200.))),
                    events,
                    ..Default::default()
                },
                |ui| {
                    let r = rect_toggle(ui, Id::unique("test_rect_tog"), on, "Test toggle", &pal);
                    rect = r.rect;
                    changed = r.changed();
                },
            );
            out.textures_delta.clear();
            (rect, changed)
        };
        let (r, _) = frame(&mut on, vec![]);
        assert_eq!(r.size(), vec2(68., 32.));
        assert!(!on);
        let pos = r.center();
        let click = |pressed| {
            vec![
                egui::Event::PointerMoved(pos),
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: Default::default(),
                },
            ]
        };
        frame(&mut on, click(true));
        let (_, changed) = frame(&mut on, click(false));
        assert!(changed && on);

        let seg_ctx = egui::Context::default();
        let seg_frame = |events| {
            let mut out_picked = None;
            let mut out = seg_ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(400., 200.))),
                    events,
                    ..Default::default()
                },
                |ui| {
                    out_picked = amber_segmented(
                        ui,
                        Id::unique("test_seg"),
                        &["Dark", "Light", "System"],
                        0,
                        240.,
                        &pal,
                    );
                },
            );
            out.textures_delta.clear();
            out_picked
        };
        seg_frame(vec![]);
        let seg_pos = pos2(210., 23.);
        seg_frame(vec![
            egui::Event::PointerMoved(seg_pos),
            egui::Event::PointerButton {
                pos: seg_pos,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: Default::default(),
            },
        ]);
        let picked = seg_frame(vec![egui::Event::PointerButton {
            pos: seg_pos,
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: Default::default(),
        }]);
        assert_eq!(picked, Some(2));

        let adv_ctx = egui::Context::default();
        let adv_frame = |events| {
            let mut is_open = false;
            let mut out = adv_ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(400., 200.))),
                    events,
                    ..Default::default()
                },
                |ui| {
                    is_open = advanced_options_bar(
                        ui,
                        &icons,
                        Id::unique("test_adv"),
                        "Advanced Options",
                        &pal,
                    );
                },
            );
            out.textures_delta.clear();
            is_open
        };
        assert!(!adv_frame(vec![]));
        let bar_pos = pos2(150., 24.);
        adv_frame(vec![
            egui::Event::PointerMoved(bar_pos),
            egui::Event::PointerButton {
                pos: bar_pos,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: Default::default(),
            },
        ]);
        assert!(adv_frame(vec![egui::Event::PointerButton {
            pos: bar_pos,
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: Default::default(),
        }]));
    }
}

fn player_options(ui: &mut Ui, tk: &crate::skins::vlc::tokens::VlcThemeTokens, category: &str, s: &mut valor_core::settings::Settings) {
    use crate::skins::vlc::{settings as prefs, settings_pages::AllSettingsLocalState};
    use prefs::SettingsPage::*;
    let pages: &[prefs::SettingsPage] = match category {
        "general" => &[General, Interface, Privacy],
        "playback" => &[Playback, Controls],
        "picture" => &[Video, Performance],
        "audio" => &[Audio],
        "subtitles" => &[Subtitles],
        "library" => &[Library],
        "integrations" => &[Extensions],
        "casting" => &[Recording, Network],
        _ => return,
    };
    let g = Id::unique("vlc_global_local_state");
    let a = Id::unique("vlc_all_settings_local_state");
    let mut global = ui.data(|d| d.get_temp::<prefs::GlobalSettingsState>(g)).unwrap_or_default();
    let mut local = ui.data(|d| d.get_temp::<AllSettingsLocalState>(a)).unwrap_or_default();
    let source = a.with("defaults");
    let previous = ui.data(|d| d.get_temp::<(f64, u32)>(source));
    if previous.map(|v| v.0) != Some(s.audio_delay_secs) {
        local.audio.audio_delay = s.audio_delay_secs.to_string();
    }
    if previous.map(|v| v.1) != Some(s.skip_secs) {
        local.controls.skip_short = s.skip_secs.to_string();
    }
    let delay = local.audio.audio_delay.clone();
    let skip = local.controls.skip_short.clone();
    local.playback.seek_precisely = s.vlc_precise_seek;
    local.seed_input(s.vlc_input);
    local.controls.seed_remote(s.vlc_remote);
    local.seed_source(s.vlc_source);
    use crate::skins::vlc::settings_pages::{encoder_index, apply_encoder};
    local.performance.seed_codecs(&s.decoding_mode, encoder_index(&s.cast));
    local.performance.seed_priority(s.vlc_window);
    local.seed_capture(&s.vlc_capture);
    local.video.seed_layout(s.vlc_video_layout);
    local.video.seed_ratios(&s.vlc_framing, &s.vlc_framing.aspect, &s.vlc_framing.crop);
    local.subtitles.seed_folders(&s.vlc_sub_folders);
    local.network.seed_proxy(&s.vlc_http_proxy);
    local.network.cipher_idx = usize::from(s.vlc_strict_tls);
    local.subtitles.seed_mono(&s.vlc_mono_font);
    local.playback.seed_disc(&s.vlc_disc_path);
    local.playback.timeshift_folder.clone_from(&s.vlc_timeshift_folder);
    local.interface.skin.clone_from(&s.vlc_skin);
    local.interface.seed_window(s.vlc_window);
    local.seed_visualizer(s.vlc_window);
    local.library.open = s.vlc_open;
    local.recording.seed_cast(s.vlc_cast);
    local.privacy.exclude_pattern.clone_from(&s.vlc_history_exclusions);
    global.collect_stats = s.vlc_collect_stats;
    global.language.clone_from(&s.vlc_language);
    local.extensions.load_on_startup = s.vlc_load_addons;
    global.log.clone_from(&s.vlc_log);
    local.subtitles.delay_secs = s.vlc_sub_delay;
    local.subtitles.seed_style(s.vlc_sub_style, &s.subtitle_backdrop);
    local.seed_effects(&s.player_audio_effects, &s.player_picture);
    for &page in pages {
        ui.add_space(12.);
        ui.push_id(("player_options", page as u8), |ui| {
            if page == General {
                prefs::diagnostics(ui, tk, &mut global);
            } else {
                prefs::render_settings_page(ui, tk, page, &mut global, &mut local);
            }
        });
    }
    local.save_effects(&mut s.player_audio_effects, &mut s.player_picture);
    local.save_input(&mut s.vlc_input);
    if category == "playback" { local.controls.save_remote(&mut s.vlc_remote); }
    local.save_source(&mut s.vlc_source);
    if category == "picture" {
        local.performance.save_decoder(&mut s.decoding_mode);
        local.performance.save_priority(&mut s.vlc_window);
        apply_encoder(&mut s.cast, local.performance.encoder_idx);
    }
    local.save_capture(&mut s.vlc_capture);
    if category == "library" { s.vlc_open = local.library.open; }
    if category == "casting" { local.recording.save_cast(&mut s.vlc_cast); }
    if category == "integrations" { s.vlc_load_addons = local.extensions.load_on_startup; }
    if category == "general" {
        s.vlc_language.clone_from(&global.language);
        s.vlc_collect_stats = global.collect_stats;
        s.vlc_log.clone_from(&global.log);
        s.vlc_history_exclusions.clone_from(&local.privacy.exclude_pattern);
    }
    local.video.save_layout(&mut s.vlc_video_layout);
    if category == "picture" { local.video.save_ratios(&mut s.vlc_framing, true); }
    local.subtitles.save_folders(&mut s.vlc_sub_folders);
    local.network.save_proxy(&mut s.vlc_http_proxy);
    s.vlc_strict_tls = local.network.cipher_idx == 1;
    local.subtitles.save_mono(&mut s.vlc_mono_font);
    local.playback.save_disc(&mut s.vlc_disc_path);
    s.vlc_timeshift_folder.clone_from(&local.playback.timeshift_folder);
    s.vlc_skin.enabled = local.interface.skin.enabled;
    if category == "general" { local.interface.save_window(&mut s.vlc_window); }
    if category == "audio" { local.save_visualizer(&mut s.vlc_window); }
    if local.controls.reset_shortcuts { s.vlc_shortcuts.clear(); }
    s.vlc_precise_seek = local.playback.seek_precisely;
    s.vlc_sub_delay = local.subtitles.delay_secs.clamp(-5., 5.);
    if category == "subtitles" {
        local.subtitles.save_style(&mut s.vlc_sub_style, &mut s.subtitle_backdrop);
    }
    if delay != local.audio.audio_delay {
        if let Some(secs) = local.audio.audio_delay.trim().parse::<f64>().ok().filter(|n| (-10. ..=10.).contains(n)) {
            s.audio_delay_secs = secs;
        }
    }
    if skip != local.controls.skip_short {
        if let Ok(secs @ 1..=3600) = local.controls.skip_short.trim().trim_end_matches('s').trim().parse::<u32>() {
            s.skip_secs = secs;
        }
    }
    ui.data_mut(|d| {
        d.insert_temp(source, (s.audio_delay_secs, s.skip_secs));
        d.insert_temp(g, global);
        d.insert_temp(a, local);
    });
}

fn centered_preview(ui: &mut Ui, width: f32, height: f32, sense: Sense) -> (Rect, egui::Response) {
    let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(),height), Sense::hover());
    let rect = Rect::from_center_size(row.center(),vec2(width.min(row.width()),height));
    (rect, ui.interact(rect,ui.scope_id().with("preview"),sense))
}
fn inline_options(ui: &mut Ui, render: impl FnOnce(&mut Ui, &crate::skins::vlc::tokens::VlcThemeTokens, &mut crate::skins::vlc::settings_pages::AllSettingsLocalState)) {
    let key = Id::unique("vlc_all_settings_local_state");
    let mut local = ui.data(|d| d.get_temp(key)).unwrap_or_default();
    render(ui, &crate::skins::vlc::palette(ui).tokens, &mut local);
    ui.data_mut(|d| d.insert_temp(key,local));
}
