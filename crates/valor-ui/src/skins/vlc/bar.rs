use super::*;
use egui::{pos2, vec2};

pub(super) const MAX_CUSTOM_CONTROLS: usize = 24;

/// All customizable controls available in the Figma "Customize Player" / "Edit layout" bar.
pub(super) const ALL_CUSTOM_CONTROLS: &[(&str, &str, &str, f32)] = &[
    ("spacer", "Spacer", "0", 24.),
    ("divider", "Divider", "divider", 24.),
    ("speed", "Playback Speed", "speed", 24.),
    ("fwd10", "Forward\n10s", "forward-10-sec", 24.),
    ("back10", "Backward\n10s", "backward-10-sec", 24.),
    ("fwd15", "Forward \n15s", "forward-15-sec", 28.),
    ("back15", "Backward15s", "backward-15-sec", 28.),
    ("stop", "Stop", "stop", 24.),
    ("repeat", "Repeat", "repeat-right", 24.),
    ("shuffle", "Shuffle", "shuffle-right", 24.),
    ("record", "Record", "record", 24.),
    ("snapshot", "Snapshot", "snapshot", 24.),
    ("pip", "Picture in Picture", "pip", 24.),
    ("hdr", "HDR", "hdr", 24.),
    ("zoom", "Zoom", "zoom", 24.),
    ("right_sidebar", "Right Sidebar", "sidebar-right", 32.),
    ("quit", "Quit Valor", "quit", 28.),
    ("settings", "Settings", "settings", 28.),
    ("go_home", "Go Home", "home", 28.),
    ("thumbnail", "Thumbnail", "thumbnail", 28.),
    ("file_name", "File Name", "info", 28.),
    ("artist_name", "Artist Name", "info", 28.),
    ("folder_name", "Folder Name", "info", 28.),
    ("playlist_name", "Playlist Name", "info", 28.),
    ("properties", "Properties", "info", 28.),
    ("replay", "Replay", "replay", 28.),
    ("chapters", "Chapters", "chapters", 28.),
    ("favorite", "Favorite", "favorite", 28.),
    ("bookmark", "Bookmark", "bookmark", 24.),
    ("bookmarks", "Bookmarks", "bookmarks", 28.),
    ("playlists", "Playlists", "playlist", 24.),
    ("prev", "Previous", "previous", 24.),
    ("play", "Play / Pause", "play", 24.),
    ("next", "Next", "next", 24.),
    ("mute", "Mute / Sound", "volume-high", 24.),
    ("audio", "Audio", "audio", 24.),
    ("subtitles", "Subtitles", "subtitles", 24.),
    ("playback_settings", "Player Settings", "playback-settings", 24.),
    ("fullscreen", "Fullscreen", "fullscreen", 24.),
    ("sidebar", "Left Sidebar", "sidebar", 24.),
    ("volume", "Volume Slider", "volume-high", 24.),
    ("video", "Video Tracks", "video", 24.),
    ("seek", "Seek Bar", "progress", 24.),
    ("pip_inside", "In-Player PiP", "pip", 24.),
];

pub(super) fn default_custom_controls() -> Vec<String> {
    vec![
        "prev",
        "play",
        "next",
        "seek",
        "mute",
        "volume",
        "audio",
        "subtitles",
        "playback_settings",
        "right_sidebar",
        "fullscreen",
    ]
    .into_iter()
    .map(String::from)
    .collect()
}

pub(super) fn custom_control_meta(id: &str) -> (&'static str, &'static str) {
    ALL_CUSTOM_CONTROLS
        .iter()
        .find(|item| item.0 == id)
        .map(|item| (item.1, item.2))
        .unwrap_or(("", "0"))
}

pub(super) fn header(
    ui: &mut Ui,
    r: Rect,
    c: &mut PlayerController<'_>,
    s: &mut VlcState,
    opened: &mut bool,
) {
    let pal = palette(ui);
    ui.painter().rect_filled(r, 0, pal.surface);
    ui.painter()
        .hline(r.x_range(), r.bottom(), Stroke::new(1., pal.divider));
    if ui
        .interact(r, Id::unique("vlc_window_drag"), Sense::drag())
        .drag_started()
        && !c.fullscreen
    {
        ui.ctx().send_viewport_cmd(egui::ViewportCommand::StartDrag);
    }

    let mut top = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(r.shrink2(vec2(6., 2.)))
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
    );
    theme(&mut top);
    top.spacing_mut().item_spacing.x = if r.width() > 640. { 6. } else { 3. };

    let (logo_r, logo_resp) = top.allocate_exact_size(vec2(38., 28.), Sense::click());
    crate::shell::vlc::app_icon(&top, logo_r.center());
    if logo_resp
        .on_hover_cursor(CursorIcon::PointingHand)
        .on_hover_text("About Valor")
        .clicked()
    {
        s.dialog = Some(menus::Dialog::About);
    }

    // Sidebar toggle (placed to the left of the three-dots menu button)
    let (sidebar_r, sidebar_resp) = top.allocate_exact_size(vec2(28., 28.), Sense::click());
    sidebar_resp.widget_info(|| {
        egui::WidgetInfo::labeled(egui::Role::Button, true, "Saved playlists sidebar")
    });
    if sidebar_resp.hovered() || s.sidebar_open {
        top.painter().rect_filled(
            sidebar_r,
            6,
            if s.sidebar_open {
                pal.accent_soft
            } else {
                pal.hover
            },
        );
    }
    draw_vlc_icon(
        top.painter(),
        sidebar_r.center(),
        16.,
        1.5,
        if s.sidebar_open {
            pal.accent
        } else if sidebar_resp.hovered() {
            pal.text_primary
        } else {
            pal.icon_default
        },
        VlcIcon::Sidebar,
    );
    if sidebar_resp
        .on_hover_cursor(CursorIcon::PointingHand)
        .on_hover_text("Saved playlists sidebar")
        .clicked()
    {
        s.sidebar_open = !s.sidebar_open;
    }

    // Main "..." menu button (opens Figma page_033 menu + all 8 classic submenus)
    let (more_r, more_resp) = top.allocate_exact_size(vec2(28., 28.), Sense::click());
    more_resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "VLC Menu"));
    if more_resp.hovered() {
        top.painter().rect_filled(more_r, 6, pal.hover);
    }
    draw_vlc_icon(
        top.painter(),
        more_r.center(),
        16.,
        1.5,
        if more_resp.hovered() {
            pal.text_primary
        } else {
            pal.icon_default
        },
        VlcIcon::Menu,
    );
    let more_click = more_resp
        .on_hover_cursor(CursorIcon::PointingHand)
        .on_hover_text("Menu");
    egui::Popup::menu(&more_click)
        .frame(menu_frame(&pal))
        .show(|ui| {
            menu_style(ui);
            menus::app_menu(ui, c, s, opened);
        });

    // Folder / Return to library breadcrumb pill (matching Player.png "📁 Videos")
    let is_remote = c.snapshot().path.as_deref().is_some_and(valor_player::is_network_source);
    if !is_remote {
        let (back_r, back_resp) = top.allocate_exact_size(vec2(84., 28.), Sense::click());
        if back_resp.hovered() {
            top.painter().rect_filled(back_r, 6, pal.hover);
        }
        draw_vlc_icon(
            top.painter(),
            back_r.left_center() + vec2(14., 0.),
            16.,
            1.5,
            if back_resp.hovered() {
                pal.text_primary
            } else {
                pal.icon_default
            },
            VlcIcon::Folder,
        );
        top.painter().text(
            back_r.left_center() + vec2(28., 0.),
            Align2::LEFT_CENTER,
            c.snapshot()
                .path
                .as_ref()
                .and_then(|p| p.parent()?.file_name()?.to_str())
                .unwrap_or("Videos"),
            fonts::inter_regular(14.),
            if back_resp.hovered() {
                pal.text_primary
            } else {
                pal.text_secondary
            },
        );
        if back_resp
            .on_hover_cursor(CursorIcon::PointingHand)
            .on_hover_text("Return to library")
            .clicked()
        {
            c.exit();
        }
    }

    // Centered media title (when enabled in Interface settings)
    if r.width() >= 480. && c.ui_state().vlc_preferences.show_file_in_title {
        let title = valor_player::resolve_snapshot_title(
            c.snapshot(),
            c.ui_state().remote_title.as_deref(),
        );
        let display_title = if title.trim().is_empty() {
            "Valor".to_string()
        } else {
            title
        };
        let remote = is_remote;
        let max_title_w = (r.width() - if remote {408.} else {360.}).max(60.);
        let galley = crate::cnx_player::elide_middle(
            ui.ctx(),
            &display_title,
            fonts::inter_regular(14.),
            max_title_w,
        );
        if remote {
            let icon_center = r.center() - vec2(galley.size().x * 0.5 + 15., 0.);
            let icon_rect = Rect::from_center_size(icon_center, vec2(24., 24.));
            let remote_url = c
                .snapshot()
                .path
                .as_ref()
                .map(|p| p.to_string_lossy().into_owned())
                .filter(|u| u.starts_with("http://") || u.starts_with("https://"));
            let hit = ui.interact(
                icon_rect,
                Id::unique("vlc_remote_icon"),
                if remote_url.is_some() {
                    Sense::click()
                } else {
                    Sense::hover()
                },
            );
            icons::draw_svg_icon(
                ui.painter(),
                icon_center,
                18.,
                if hit.hovered() && remote_url.is_some() {
                    pal.text_primary
                } else {
                    pal.tokens.accent_main
                },
                "streaming",
            );
            if let Some(url) = remote_url {
                if hit
                    .on_hover_cursor(CursorIcon::PointingHand)
                    .on_hover_text("Open remote location")
                    .clicked()
                {
                    let _ = ui.ctx().open_url(egui::OpenUrl::new_tab(url));
                }
            }
        }
        ui.painter().galley(
            pos2(
                r.center().x - galley.size().x * 0.5,
                r.center().y - galley.size().y * 0.5,
            ),
            galley,
            pal.text_secondary,
        );
    }

    // Right window controls
    if !c.fullscreen {
        let mut right_ui = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(r.shrink2(vec2(6., 2.)))
                .layout(egui::Layout::right_to_left(egui::Align::Center)),
        );
        right_ui.spacing_mut().item_spacing.x = 0.;
        for (icon, tip, kind) in [
            (VlcIcon::Close, "Close window", 0u8),
            (VlcIcon::Fullscreen, "Fullscreen", 3),
            (VlcIcon::Maximize, "Maximize", 2),
            (VlcIcon::Minimize, "Minimize", 1),
        ] {
            let (hit, resp) = right_ui.allocate_exact_size(vec2(36., 24.), Sense::click());
            if resp.hovered() {
                right_ui.painter().rect_filled(
                    hit,
                    6,
                    if kind == 0 {
                        Color32::from_rgb(190, 48, 52)
                    } else {
                        pal.hover
                    },
                );
            }
            draw_vlc_icon(
                right_ui.painter(),
                hit.center(),
                24.,
                1.,
                if kind == 0 && resp.hovered() {
                    Color32::WHITE
                } else if resp.hovered() {
                    pal.text_primary
                } else {
                    pal.icon_default
                },
                icon,
            );
            if resp
                .on_hover_cursor(CursorIcon::PointingHand)
                .on_hover_text(tip)
                .clicked()
            {
                match kind {
                    0 => c.action_mut().close_window = true,
                    1 => c.action_mut().minimize_window = true,
                    2 => c.action_mut().maximize_window = true,
                    _ => c.toggle_fullscreen(),
                }
            }
        }
    }
}

pub(super) fn menu_frame(pal: &VlcPalette) -> egui::Frame {
    egui::Frame::new()
        .fill(pal.panel)
        .inner_margin(6)
        .stroke(Stroke::new(1., pal.border))
        .corner_radius(10)
}

pub(super) fn theme(ui: &mut Ui) {
    let pal = palette(ui);
    *ui.visuals_mut() = if pal.is_dark {
        egui::Visuals::dark()
    } else {
        egui::Visuals::light()
    };
    let v = ui.visuals_mut();
    v.window_fill = pal.panel;
    v.panel_fill = pal.surface;
    v.extreme_bg_color = pal.input_bg;
    v.faint_bg_color = pal.card;
    v.window_stroke = Stroke::new(1., pal.border);
    v.window_corner_radius = egui::CornerRadius::same(10);
    v.selection.bg_fill = pal.accent_soft;
    v.selection.stroke = Stroke::new(1., pal.accent_dim);
    v.hyperlink_color = pal.accent;
    v.widgets.noninteractive.fg_stroke.color = pal.text_secondary;
    v.widgets.noninteractive.bg_stroke = Stroke::new(1., pal.divider);
    v.widgets.inactive.weak_bg_fill = pal.input_bg;
    v.widgets.inactive.bg_fill = pal.input_bg;
    v.widgets.inactive.bg_stroke = Stroke::new(1., pal.border);
    v.widgets.inactive.fg_stroke.color = pal.text_primary;
    v.widgets.inactive.corner_radius = egui::CornerRadius::same(6);
    v.widgets.hovered.weak_bg_fill = pal.hover;
    v.widgets.hovered.bg_fill = pal.hover;
    v.widgets.hovered.bg_stroke = Stroke::new(1., pal.border);
    v.widgets.hovered.fg_stroke.color = pal.text_primary;
    v.widgets.hovered.corner_radius = egui::CornerRadius::same(6);
    v.widgets.open.weak_bg_fill = pal.card;
    v.widgets.open.bg_fill = pal.card;
    v.widgets.open.bg_stroke = Stroke::new(1., pal.border);
    v.widgets.open.fg_stroke.color = pal.text_primary;
    v.widgets.open.corner_radius = egui::CornerRadius::same(6);
    v.widgets.active.weak_bg_fill = pal.hover;
    v.widgets.active.bg_fill = pal.hover;
    v.widgets.active.bg_stroke = Stroke::new(1., pal.accent_dim);
    v.widgets.active.fg_stroke.color = pal.text_primary;
    v.widgets.active.corner_radius = egui::CornerRadius::same(6);
    v.override_text_color = None;
    ui.spacing_mut().button_padding = vec2(10., 5.);
}

pub(super) fn menu_style(ui: &mut Ui) {
    theme(ui);
    let pal = palette(ui);
    let v = ui.visuals_mut();
    v.widgets.inactive.weak_bg_fill = Color32::TRANSPARENT;
    v.widgets.inactive.bg_stroke = Stroke::NONE;
    v.widgets.inactive.fg_stroke.color = pal.text_primary;
    for w in [
        &mut v.widgets.hovered,
        &mut v.widgets.open,
        &mut v.widgets.active,
    ] {
        w.weak_bg_fill = pal.hover;
        w.bg_fill = pal.hover;
        w.bg_stroke = Stroke::NONE;
        w.corner_radius = egui::CornerRadius::same(5);
    }
    ui.spacing_mut().button_padding = vec2(10., 4.);
    ui.spacing_mut().interact_size.y = 32.;
    ui.spacing_mut().item_spacing.y = 2.;
}

/// Renders a Figma-styled context/app menu row with left icon and optional right shortcut.
pub(super) fn icon_menu_item(
    ui: &mut Ui,
    label: &str,
    icon: VlcIcon,
    icon_color: Color32,
    hint: &str,
) -> bool {
    let pal = palette(ui);
    let w = ui.available_width().clamp(204.,284.);
    let (rect, resp) = ui.allocate_exact_size(vec2(w, 32.), Sense::click());
    if resp.hovered() {
        ui.painter().rect_filled(rect, 5, pal.hover);
    }
    let base_col = if icon_color == pal.accent {
        pal.text_secondary
    } else {
        icon_color
    };
    crate::skins::vlc::icons::draw_vlc_icon_two_tone(
        ui.painter(),
        rect.left_center() + vec2(14., 0.),
        16.,
        if icon_color == pal.accent {
            pal.accent
        } else {
            base_col
        },
        pal.accent,
        icon,
    );
    ui.painter().text(
        rect.left_center() + vec2(34., 0.),
        Align2::LEFT_CENTER,
        label,
        FontId::proportional(13.),
        pal.text_primary,
    );
    if !hint.is_empty() {
        ui.painter().text(
            rect.right_center() - vec2(10., 0.),
            Align2::RIGHT_CENTER,
            if cfg!(target_os="macos") { hint.replace("Ctrl + ", "⌘") } else { hint.to_owned() },
            FontId::proportional(12.),
            pal.text_muted,
        );
    }
    let clicked = resp.on_hover_cursor(CursorIcon::PointingHand).clicked();
    if clicked {
        ui.close();
    }
    clicked
}

/// Renders a submenu row matching the Figma right-click menu with left icon and right chevron.
fn icon_submenu(
    ui: &mut Ui,
    label: &str,
    icon: VlcIcon,
    icon_color: Color32,
    add_contents: impl FnOnce(&mut Ui),
) {
    let pal = palette(ui);
    let w = ui.available_width().clamp(204.,284.);
    let (rect, resp) = ui.allocate_exact_size(vec2(w, 32.), Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    let is_open = egui::Popup::is_id_open(ui.ctx(), resp.id.with("submenu"));
    if resp.hovered() || is_open {
        ui.painter().rect_filled(rect, 5, pal.hover);
    }
    let base_col = if icon_color == pal.accent {
        pal.text_secondary
    } else {
        icon_color
    };
    crate::skins::vlc::icons::draw_vlc_icon_two_tone(
        ui.painter(),
        rect.left_center() + vec2(14., 0.),
        16.,
        if icon_color == pal.accent {
            pal.accent
        } else {
            base_col
        },
        pal.accent,
        icon,
    );
    ui.painter().text(
        rect.left_center() + vec2(34., 0.),
        Align2::LEFT_CENTER,
        label,
        FontId::proportional(13.),
        pal.text_primary,
    );
    draw_vlc_icon(
        ui.painter(),
        rect.right_center() - vec2(14., 0.),
        12.,
        1.5,
        pal.text_muted,
        VlcIcon::ChevronRight,
    );
    egui::containers::menu::SubMenu::new()
        .show(ui, &resp, |ui| {
            menu_style(ui);
            ui.set_width(260.);
            egui::ScrollArea::vertical().max_height((ui.ctx().viewport_rect().height()-40.).max(64.))
                .show(ui,add_contents);
        });
}

pub(super) fn context(
    ui: &mut Ui,
    c: &mut PlayerController<'_>,
    s: &mut VlcState,
    opened: &mut bool,
) {
    menu_style(ui);
    let pal = palette(ui);
    ui.set_width(244.);

    if icon_menu_item(
        ui,
        if c.playing { "Pause" } else { "Play" },
        if c.playing {
            VlcIcon::Pause
        } else {
            VlcIcon::Play
        },
        pal.accent,
        "Space",
    ) {
        c.toggle();
    }
    if icon_menu_item(ui, "Stop", VlcIcon::Stop, pal.accent, "S") {
        c.exit();
    }
    if icon_menu_item(ui, "Previous Item", VlcIcon::Prev, pal.accent, "P") {
        c.prev();
    }
    if icon_menu_item(ui, "Next Item", VlcIcon::Next, pal.accent, "N") {
        c.next();
    }
    if icon_menu_item(
        ui,
        if c.ui_state().vlc_recording {
            "Stop Recording"
        } else {
            "Record"
        },
        VlcIcon::Record,
        pal.accent,
        "R",
    ) {
        c.action_mut().vlc_record = true;
    }

    ui.separator();

    if icon_menu_item(
        ui,
        if s.hide_chrome { "Show UI" } else { "Hide UI" },
        VlcIcon::Interface,
        pal.accent,
        r"Ctrl + \",
    ) {
        s.toggle_chrome(c);
    }
    icon_submenu(ui, "Playback", VlcIcon::Playback, pal.icon_default, |ui| {
        // Omit Pause/Stop/Prev/Next/Record already shown directly in this context menu.
        menus::menu_playback_compact(ui, c, s);
    });
    icon_submenu(ui, "Video", VlcIcon::Video, pal.icon_default, |ui| {
        menus::menu(ui, "Video", c, s, opened);
    });
    icon_submenu(ui, "Audio", VlcIcon::Audio, pal.accent, |ui| {
        menus::menu(ui, "Audio", c, s, opened);
    });
    icon_submenu(
        ui,
        "Subtitle",
        VlcIcon::SubtitleAlt,
        pal.icon_default,
        |ui| {
            menus::menu(ui, "Subtitle", c, s, opened);
        },
    );

    ui.separator();

    icon_submenu(ui, "Playlist", VlcIcon::Playlist, pal.accent, |ui| {
        let queue_len = c.snapshot().queue.len();
        if icon_menu_item(
            ui,
            if s.playlist_open {
                "Hide Playlist Queue"
            } else {
                "Show Playlist Queue"
            },
            VlcIcon::Lists,
            pal.icon_default,
            "L",
        ) {
            s.playlist_open = !s.playlist_open;
        }
        if icon_menu_item(
            ui,
            "Add Files to Queue…",
            VlcIcon::Add,
            pal.icon_default,
            "",
        ) {
            c.action_mut().add_to_queue = true;
        }
        if queue_len > 0 && icon_menu_item(ui, "Clear Queue", VlcIcon::Remove, pal.icon_default, "")
        {
            c.raw_command(valor_player::PlayerCommand::ClearQueue {
                token: c.snapshot().token,
            });
        }
        if let Some(cur_path) = c.snapshot().path.clone() {
            let cur_str = cur_path.to_string_lossy().into_owned();
            let playlists = c.ui_state().vlc_library.playlists.clone();
            icon_submenu(
                ui,
                "Add Current to Playlist",
                VlcIcon::Playlist,
                pal.accent,
                |ui| {
                    if playlists.is_empty() {
                        ui.weak("No playlists yet");
                    }
                    for (pl_id, pl_name) in playlists {
                        if icon_menu_item(ui, &pl_name, VlcIcon::Add, pal.icon_default, "") {
                            c.action_mut().vlc_action =
                                Some(crate::shell::ShellAction::AddToPlaylist {
                                    playlist_id: pl_id,
                                    item_path: cur_str.clone(),
                                });
                        }
                    }
                    ui.separator();
                    if icon_menu_item(
                        ui,
                        "New Playlist with Current…",
                        VlcIcon::Add,
                        pal.accent,
                        "",
                    ) {
                        s.new_playlist = Some(String::new());
                        s.new_playlist_files = vec![cur_str.clone()];
                        s.dialog = Some(menus::Dialog::NewPlaylist);
                    }
                },
            );
        }
        if icon_menu_item(ui, "New Playlist…", VlcIcon::Playlist, pal.icon_default, "") {
            s.new_playlist = Some(String::new());
            s.new_playlist_files.clear();
            s.dialog = Some(menus::Dialog::NewPlaylist);
        }
        if icon_menu_item(
            ui,
            if c.snapshot().shuffle {
                "Disable Shuffle"
            } else {
                "Shuffle"
            },
            VlcIcon::Shuffle,
            if c.snapshot().shuffle {
                pal.accent
            } else {
                pal.icon_default
            },
            "",
        ) {
            menus::shuffle(c);
        }
        if icon_menu_item(
            ui,
            &format!("Repeat · {:?}", c.snapshot().repeat),
            VlcIcon::Loop,
            if c.snapshot().repeat != valor_player::queue::RepeatMode::Off {
                pal.accent
            } else {
                pal.icon_default
            },
            "",
        ) {
            menus::repeat(c);
        }
    });
    icon_submenu(ui,"Profile",VlcIcon::Profile,pal.icon_default,|ui| menus::profiles(ui,c,s));

    ui.separator();

    if icon_menu_item(ui, "Quit Valor", VlcIcon::Quit, pal.accent, "Ctrl + Q") {
        c.action_mut().vlc_action = Some(crate::shell::ShellAction::QuitApplication);
    }
}

/// Tapered wedge volume meter matching Figma Player.png & Page 34 (0–200%).
fn volume_wedge(ui: &mut Ui, track: Rect, c: &mut PlayerController<'_>, pal: &VlcPalette) {
    let hit = ui
        .interact(
            track.expand2(vec2(2., 6.)),
            Id::unique("vlc_gain"),
            Sense::click_and_drag(),
        )
        .on_hover_cursor(CursorIcon::PointingHand)
        .on_hover_text(format!("Volume {:.0}% (0–200%)", c.volume));
    if let Some(p) = hit
        .interact_pointer_pos()
        .filter(|_| hit.dragged() || hit.clicked())
    {
        let value =
            ((p.x - track.left()) / track.width()).clamp(0., 1.) as f64 * valor_player::MAX_VOLUME;
        c.set_volume(value.round());
        if c.muted {
            c.set_muted(false);
        }
    }
    let level = if c.muted {
        0.
    } else {
        (c.volume / valor_player::MAX_VOLUME).clamp(0., 1.) as f32
    };
    let cy = track.center().y;
    let h_min = 2.6_f32;
    let h_max = (track.height() * 0.42).clamp(7.6, 10.5);
    let p = ui.painter();

    // Rounded-corner trapezoid outer track matching Figma `volume` component sheet.
    let segs = 28usize;
    let w = track.width().max(1.);
    let left_x = track.left();
    let r_end = 2.2_f32;
    let mut outline = Vec::with_capacity(segs * 2 + 8);
    // Top edge left -> right with slight rounded cap
    outline.push(pos2(left_x, cy - (h_min - 1.2)));
    outline.push(pos2(left_x + r_end, cy - h_min));
    outline.push(pos2(track.right() - r_end, cy - h_max));
    outline.push(pos2(track.right(), cy - (h_max - r_end)));
    // Bottom edge right -> left
    outline.push(pos2(track.right(), cy + (h_max - r_end)));
    outline.push(pos2(track.right() - r_end, cy + h_max));
    outline.push(pos2(left_x + r_end, cy + h_min));
    outline.push(pos2(left_x, cy + (h_min - 1.2)));
    p.add(egui::Shape::convex_polygon(
        outline,
        pal.input_bg,
        Stroke::new(1., pal.border),
    ));

    // Smooth anti-aliased gradient fill strictly clipped inside the rounded wedge.
    if level > 0.005 {
        let inset = 1.0_f32;
        let fill_w = ((w - inset * 2.) * level).max(2.0);
        let fill_right = (left_x + inset + fill_w).min(track.right() - inset);
        let x0 = left_x + inset;
        let sample_col = |t: f32| -> Color32 {
            let stops: [(f32, [u8; 3]); 5] = [
                (0.0, [96, 192, 74]),
                (0.32, [156, 208, 56]),
                (0.58, [224, 178, 38]),
                (0.80, [218, 121, 24]),
                (1.0, [212, 68, 42]),
            ];
            let t = t.clamp(0., 1.);
            for pair in stops.windows(2) {
                let (t0, c0) = pair[0];
                let (t1, c1) = pair[1];
                if t <= t1 {
                    let f = ((t - t0) / (t1 - t0).max(0.001)).clamp(0., 1.);
                    return Color32::from_rgb(
                        (c0[0] as f32 + (c1[0] as f32 - c0[0] as f32) * f).round() as u8,
                        (c0[1] as f32 + (c1[1] as f32 - c0[1] as f32) * f).round() as u8,
                        (c0[2] as f32 + (c1[2] as f32 - c0[2] as f32) * f).round() as u8,
                    );
                }
            }
            Color32::from_rgb(212, 68, 42)
        };
        let steps = ((fill_w * 1.5).ceil() as usize).clamp(32, 96);
        let aa = 0.85_f32;
        let mut mesh = egui::Mesh::default();
        for i in 0..=steps {
            let u = i as f32 / steps as f32;
            let x = x0 + (fill_right - x0) * u;
            let global_t = ((x - left_x) / w).clamp(0., 1.);
            // Smooth slight rounding on the left cap so it doesn't look clipped square.
            let left_cap = ((x - x0) / 2.2).clamp(0., 1.);
            let cap_scale = left_cap.sqrt();
            let hh = ((h_min + (h_max - h_min) * global_t - inset) * cap_scale).max(0.8);
            let col = sample_col(global_t);
            let fade = Color32::from_rgba_unmultiplied(col.r(), col.g(), col.b(), 0);
            // 4 vertices per column: outer-top (AA), inner-top, inner-bottom, outer-bottom (AA).
            mesh.colored_vertex(pos2(x, cy - hh - aa), fade);
            mesh.colored_vertex(pos2(x, cy - hh), col);
            mesh.colored_vertex(pos2(x, cy + hh), col);
            mesh.colored_vertex(pos2(x, cy + hh + aa), fade);
            if i > 0 {
                let b = (i as u32) * 4;
                for row in 0..3u32 {
                    let tl = b - 4 + row;
                    let tr = b + row;
                    mesh.add_triangle(tl, tr, tr + 1);
                    mesh.add_triangle(tl, tr + 1, tl + 1);
                }
            }
        }
        p.add(mesh);
    }
}

/// Computes the exact seek bar hit rectangle inside `bar_rect`.
pub(super) fn seek_rect_for(bar_rect: Rect, s: &VlcState) -> Rect {
    if s.compact {
        let (left, right) = (116., 156.);
        return Rect::from_center_size(
            pos2(
                bar_rect.center().x + (left - right) / 2.,
                bar_rect.center().y,
            ),
            vec2((bar_rect.width() - left - right).max(1.), 20.),
        );
    }
    if bar_rect.width() > 900. {
        let (left, right, y) = if s.advanced {
            (104., 104., bar_rect.top() + 27.)
        } else {
            (296., 428., bar_rect.center().y)
        };
        return Rect::from_min_size(
            pos2(bar_rect.left() + left, y - 14.),
            vec2(bar_rect.width() - left - right, 28.),
        );
    }
    let seek_rect = if s.advanced {
        return Rect::from_center_size(
            pos2(bar_rect.center().x, bar_rect.top() + 18.),
            vec2((bar_rect.width() - 148.).max(60.), 20.),
        );
    } else {
        // Single-row Figma layout (`Player.png`):
        // Left cluster: [Prev][Play][Next] + elapsed timestamp
        // Right cluster: duration + mute + wedge + 5 action buttons + fold
        let w = bar_rect.width();
        let left_pad = if w >= 460. { 192. } else { 116. };
        let right_pad = if w >= 900. {
            394.
        } else if w >= 680. {
            366.
        } else if w >= 460. {
            234.
        } else {
            144.
        };
        let seek_w = (w - left_pad - right_pad).max(60.);
        Rect::from_min_size(
            pos2(bar_rect.left() + left_pad, bar_rect.center().y - 10.),
            vec2(seek_w, 20.),
        )
    };
    seek_rect
}

pub(super) fn controls(
    ui: &mut Ui,
    r: Rect,
    c: &mut PlayerController<'_>,
    s: &mut VlcState,
    position: f64,
    opened: &mut bool,
) {
    let pal = palette(ui);
    let compact = s.compact;
    let advanced = s.advanced && !compact;
    let y = if advanced {
        r.bottom() - 28.
    } else {
        r.center().y
    };
    let left = r.left();
    let right = r.right();
    let width = r.width();

    let wide = width > 900. && !compact;
    let key = |ui: &mut Ui, x: f32, icon: VlcIcon, label: &str, active: bool| {
        let main = matches!(icon, VlcIcon::Play | VlcIcon::Pause);
        let size = if main && !compact { 38. } else { 32. };
        let pt = pos2(x, y);
        let rect = Rect::from_center_size(
            pt,
            if wide && main {
                vec2(54., 28.)
            } else if wide {
                vec2(30., 32.)
            } else if main {
                vec2(size, 26.)
            } else {
                Vec2::splat(size)
            },
        );
        let resp = ui
            .interact(rect, Id::unique(("vlc_transport", label)), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), label));
        let hot = resp.hovered() || resp.has_focus();
        if main || hot || active {
            let fill = if main {
                if hot {
                    pal.accent.gamma_multiply(0.88)
                } else {
                    pal.accent
                }
            } else if active {
                pal.accent_soft
            } else {
                pal.hover
            };
            ui.painter().rect_filled(rect, 6, fill);
        }
        let name = if active
            && matches!(
                icon,
                VlcIcon::Audio | VlcIcon::Subtitles | VlcIcon::PlaybackSettings | VlcIcon::Lists
            ) {
            format!("{}-active", icon.svg_name())
        } else {
            icon.svg_name().into()
        };
        icons::draw_svg_icon(
            ui.painter(),
            pt,
            if wide { 24. } else { 18. },
            if main {
                pal.on_accent
            } else if active {
                pal.accent
            } else {
                pal.tokens.fg_a2
            },
            &name,
        );
        resp.clicked()
    };

    if !wide {
        // Fold / compact chevron on far right
        let fold = Rect::from_center_size(pos2(right - 20., y), vec2(26., 28.));
        let fold_resp = ui
            .interact(fold, Id::unique("vlc_fold"), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand)
            .on_hover_text(if compact {
                "Expand controls"
            } else {
                "Compact controls"
            });
        if fold_resp.hovered() {
            ui.painter().rect_filled(fold, 6, pal.hover);
        }
        draw_vlc_icon(
            ui.painter(),
            fold.center(),
            13.,
            1.5,
            if fold_resp.hovered() {
                pal.accent
            } else {
                pal.text_muted
            },
            if compact {
                VlcIcon::ChevronUp
            } else {
                VlcIcon::ChevronDown
            },
        );
        if fold_resp.clicked() {
            s.compact = !compact;
        }
    }
    if compact {
        let p = ui.painter();
        p.text(
            pos2(left + 51., y),
            Align2::LEFT_CENTER,
            fmt_time(position),
            FontId::proportional(12.),
            pal.text_secondary,
        );
        p.text(
            pos2(right - 88., y),
            Align2::RIGHT_CENTER,
            if c.duration > 0. {
                format!("−{}", fmt_time((c.duration - position).max(0.)))
            } else {
                "LIVE".into()
            },
            FontId::proportional(12.),
            pal.text_secondary,
        );
        if key(
            ui,
            left + 25.,
            if c.playing {
                VlcIcon::Pause
            } else {
                VlcIcon::Play
            },
            "Play / Pause",
            false,
        ) {
            c.toggle();
        }
        if key(
            ui,
            right - 62.,
            if c.muted {
                VlcIcon::VolumeMuted
            } else {
                VlcIcon::VolumeHigh
            },
            "Mute",
            false,
        ) {
            c.set_muted(!c.muted);
        }
        return;
    }

    // Unified draggable bottom bar (ControlBar.qml + PlayerControlLayout.qml):
    // When `advanced` is active, render the bottom bar strictly from
    // `s.active_controls()`, with no hardcoded duplicate buttons.
    // If `"seek"` is in the list (default), it renders inline as a single 54px row
    // matching PositionWidget.qml; otherwise it uses the 2-row 108px layout.
    if advanced {
        let items = s.active_controls();
        let inline_seek = items.iter().any(|id| id == "seek");
        let tk = pal.tokens;
        let time_long = |secs: f64| {
            let n = secs.max(0.) as u64;
            format!("{:02}:{:02}:{:02}", n / 3600, n / 60 % 60, n % 60)
        };
        let elapsed_str = if wide { time_long(position) } else { fmt_time(position) };
        let dur_str = if c.duration <= 0. {
            "LIVE".into()
        } else if s.show_remaining {
            if wide {
                format!("−{}", time_long(c.duration - position))
            } else {
                format!("−{}", fmt_time((c.duration - position).max(0.)))
            }
        } else if wide {
            time_long(c.duration)
        } else {
            fmt_time(c.duration)
        };

        if !inline_seek {
            let seek_r = seek_rect_for(r, s);
            let time_y = seek_r.center().y;
            let p = ui.painter();
            let end_pos = if wide {
                seek_r.right_center() + vec2(46., 0.)
            } else {
                pos2(right - 16., time_y)
            };
            let end_hit = if wide {
                Rect::from_center_size(end_pos, vec2(76., 28.))
            } else {
                Rect::from_center_size(end_pos + vec2(-28., 0.), vec2(58., 20.))
            };
            if ui
                .interact(end_hit, Id::unique("vlc_dur_toggle"), Sense::click())
                .on_hover_cursor(CursorIcon::PointingHand)
                .on_hover_text("Toggle remaining / total time")
                .clicked()
            {
                s.show_remaining = !s.show_remaining;
            }
            let time_font = if wide {
                fonts::inter_regular(15.)
            } else {
                FontId::proportional(12.)
            };
            let time_col = if wide {
                tk.fg_a2
            } else {
                pal.text_secondary
            };
            if wide {
                p.text(
                    seek_r.left_center() - vec2(46., 0.),
                    Align2::CENTER_CENTER,
                    elapsed_str.clone(),
                    time_font.clone(),
                    time_col,
                );
                p.text(end_pos, Align2::CENTER_CENTER, dur_str.clone(), time_font, time_col);
            } else {
                p.text(
                    pos2(left + 16., time_y),
                    Align2::LEFT_CENTER,
                    elapsed_str.clone(),
                    time_font.clone(),
                    time_col,
                );
                p.text(end_pos, Align2::RIGHT_CENTER, dur_str.clone(), time_font, time_col);
            }
        }

        // Right-clicking empty area of the bottom bar offers "Customize Player…"
        let row_y = if inline_seek { r.center().y } else { y };
        let row_pad_x = if wide { 16. } else { 12. };
        let row_rect = Rect::from_min_max(
            pos2(left + row_pad_x, row_y - 18.),
            pos2(right - row_pad_x, row_y + 18.),
        );
        let bg_resp = ui.interact(row_rect, Id::unique("vlc_unified_bar_bg"), Sense::click());
        bg_resp.context_menu(|ui| {
            menu_style(ui);
            if icon_menu_item(ui, "Customize Player…", VlcIcon::Paint, pal.icon_default, "") {
                s.custom_controls_draft = s.active_controls();
                s.dialog = Some(menus::Dialog::Customize);
            }
        });

        let item_gap = if wide { 6. } else { 4. };
        let flex_count = items
            .iter()
            .filter(|id| matches!(id.as_str(), "spacer" | "seek"))
            .count();
        let fixed_w: f32 = items
            .iter()
            .map(|id| match id.as_str() {
                "spacer" | "seek" => 0.,
                "divider" => 12.,
                "play" => if wide { 54. } else { 38. },
                "volume" => if wide { 96. } else { 68. },
                "speed" => 44.,
                "file_name" | "folder_name" => 120.,
                _ => if wide { 34. } else { 30. },
            })
            .sum();
        let gaps_w = if items.len() > 1 {
            (items.len() - 1) as f32 * item_gap
        } else {
            0.
        };
        let free_w = (row_rect.width() - fixed_w - gaps_w).max(0.);
        let flex_w = if flex_count > 0 {
            free_w / flex_count as f32
        } else {
            0.
        };

        let mut x = row_rect.left();
        for (idx, item_id) in items.iter().enumerate() {
            let slot_w = match item_id.as_str() {
                "spacer" | "seek" => flex_w,
                "divider" => 12.,
                "play" => if wide { 54. } else { 38. },
                "volume" => if wide { 96. } else { 68. },
                "speed" => 44.,
                "file_name" | "folder_name" => 120.,
                _ => if wide { 34. } else { 30. },
            };
            let slot_rect = Rect::from_min_size(pos2(x, row_y - 16.), vec2(slot_w.max(0.), 32.));
            x += slot_w + item_gap;
            if slot_rect.left() > row_rect.right() + 2. {
                break;
            }
            if item_id == "spacer" {
                continue;
            }
            if item_id == "seek" {
                // Inline PositionWidget.qml: [TimeBox] [SliderBar 28px] [TimeBox]
                let time_w = if wide { 76. } else { 52. };
                let inner_gap = if wide { 8. } else { 4. };
                let pad_side = if wide { 14. } else { 6. };
                let area = slot_rect.shrink2(vec2(pad_side, 0.));
                let t_left = Rect::from_min_size(pos2(area.left(), row_y - 14.), vec2(time_w, 28.));
                let t_right = Rect::from_min_size(pos2(area.right() - time_w, row_y - 14.), vec2(time_w, 28.));
                let track_r = Rect::from_min_max(
                    pos2(t_left.right() + inner_gap, row_y - 14.),
                    pos2((t_right.left() - inner_gap).max(t_left.right() + inner_gap + 24.), row_y + 14.),
                );
                let time_font = if wide {
                    fonts::inter_regular(15.)
                } else {
                    FontId::proportional(11.5)
                };
                // Current TimeBox
                let l_resp = ui.interact(t_left, Id::unique("vlc_time_cur"), Sense::hover());
                if l_resp.hovered() {
                    ui.painter().rect_filled(t_left, 6, tk.bg_b2);
                }
                ui.painter().text(
                    t_left.center(),
                    Align2::CENTER_CENTER,
                    elapsed_str.clone(),
                    time_font.clone(),
                    tk.fg_a2,
                );
                // Inline SliderBar.qml
                let mut vlc_tk = VlcTokens::for_viewport(r, pal.accent);
                vlc_tk.seek_h = if wide { 28. } else { 20. };
                let _ = slider_bar::show(ui, track_r, c, s, &pal, &vlc_tk);

                // Network info / download icon beside the timeline for remote streams
                let net_url = c
                    .snapshot()
                    .path
                    .as_deref()
                    .filter(|p| valor_player::is_network_source(p))
                    .map(|p| p.to_string_lossy().into_owned());
                if let Some(url) = net_url {
                    let net_btn_r = Rect::from_center_size(
                        pos2(t_right.right() + 18., row_y),
                        vec2(26., 26.),
                    );
                    if net_btn_r.right() <= slot_rect.right() + 2. {
                        let net_resp = ui
                            .interact(net_btn_r, Id::unique("vlc_net_info_btn"), Sense::click())
                            .on_hover_cursor(CursorIcon::PointingHand)
                            .on_hover_text("Network & download info");
                        let net_open = egui::Popup::is_id_open(ui.ctx(), net_resp.id);
                        if net_resp.hovered() || net_open {
                            ui.painter().rect_filled(net_btn_r, 5, pal.hover);
                        }
                        icons::draw_svg_icon(
                            ui.painter(),
                            net_btn_r.center(),
                            16.,
                            if net_open { pal.accent } else { tk.fg_a2 },
                            "download",
                        );
                        egui::Popup::menu(&net_resp)
                            .frame(menu_frame(&pal))
                            .show(|ui| {
                                menu_style(ui);
                                ui.set_width(300.);
                                let snap = c.snapshot();
                                let fmt_bytes = |b: u64| {
                                    if b >= 1_073_741_824 {
                                        format!("{:.2} GB", b as f64 / 1_073_741_824.0)
                                    } else if b >= 1_048_576 {
                                        format!("{:.1} MB", b as f64 / 1_048_576.0)
                                    } else if b >= 1024 {
                                        format!("{:.0} KB", b as f64 / 1024.0)
                                    } else {
                                        format!("{b} B")
                                    }
                                };
                                ui.label(
                                    egui::RichText::new("Network & Cache")
                                        .font(fonts::inter_medium(13.5))
                                        .color(tk.fg_1),
                                );
                                ui.add_space(4.);
                                let short_url = crate::cnx_player::elide_middle(
                                    ui.ctx(),
                                    &url,
                                    fonts::inter_regular(12.),
                                    280.,
                                );
                                let (url_r, _) = ui.allocate_exact_size(vec2(280., short_url.size().y), Sense::hover());
                                ui.painter().galley(url_r.min, short_url, tk.fg_a3);
                                ui.add_space(6.);
                                if snap.file_size_bytes > 0 {
                                    ui.label(format!("Size: {}", fmt_bytes(snap.file_size_bytes)));
                                }
                                if let Some(rs) = snap.range_stats {
                                    ui.label(format!("Ready cache: {}", fmt_bytes(rs.ready_bytes)));
                                    ui.label(format!("Peak connections: {}", rs.peak_connections));
                                    if rs.retries > 0 {
                                        ui.label(format!("Retries: {}", rs.retries));
                                    }
                                    if rs.cooldown_secs > 0 {
                                        ui.label(format!("Cooldown: {}s", rs.cooldown_secs));
                                    }
                                }
                                if let Some(tr) = snap.transfer {
                                    ui.label(format!(
                                        "Speed: {}/s",
                                        fmt_bytes(tr.bytes_per_second)
                                    ));
                                }
                                if let Some((active_c, max_c)) = snap.zip_connections {
                                    ui.label(format!("Connections: {active_c}/{max_c}"));
                                }
                                ui.separator();
                                ui.horizontal(|ui| {
                                    if ui.button("Copy URL").clicked() {
                                        ui.ctx().copy_text(url.clone());
                                        ui.close();
                                    }
                                    if ui.button("Open / Download").clicked() {
                                        let _ = ui.ctx().open_url(egui::OpenUrl::new_tab(url.clone()));
                                        ui.close();
                                    }
                                });
                            });
                    }
                }
                // Duration / Remaining TimeBox
                let r_resp = ui
                    .interact(t_right, Id::unique("vlc_dur_toggle"), Sense::click())
                    .on_hover_cursor(CursorIcon::PointingHand)
                    .on_hover_text("Toggle remaining / total time");
                if r_resp.hovered() {
                    ui.painter().rect_filled(t_right, 6, tk.bg_b2);
                }
                if r_resp.clicked() {
                    s.show_remaining = !s.show_remaining;
                }
                ui.painter().text(
                    t_right.center(),
                    Align2::CENTER_CENTER,
                    dur_str.clone(),
                    time_font,
                    tk.fg_a2,
                );
                continue;
            }
            if item_id == "divider" {
                ui.painter().vline(
                    slot_rect.center().x,
                    (row_y - 10.)..=(row_y + 10.),
                    Stroke::new(1., pal.divider),
                );
                continue;
            }
            render_unified_control(ui, slot_rect, idx, item_id, c, s, &pal, wide, opened);
        }
        return;
    }

    // Transport cluster:
    // - Single-row: left-aligned [Prev][Play/Pause][Next]
    // - 2-row Figma (`page_043.png`): centered [Prev][Play/Pause][Next] on bottom row
    let transport_cx = if wide {
        left + 85.
    } else if advanced {
        r.center().x
    } else {
        left + 62.
    };
    let gap = if wide { 50. } else { 38. };
    let (prev_x, play_x, next_x) = (transport_cx - gap, transport_cx, transport_cx + gap);
    if width >= 460. && key(ui, prev_x, VlcIcon::Prev, "Previous", false) {
        c.prev();
    }
    if key(
        ui,
        if width >= 460. { play_x } else { left + 30. },
        if c.playing {
            VlcIcon::Pause
        } else {
            VlcIcon::Play
        },
        "Play / Pause",
        false,
    ) {
        c.toggle();
    }
    if width >= 460. && key(ui, next_x, VlcIcon::Next, "Next", false) {
        c.next();
    }

    // Seek timestamps flanking the seek bar
    if wide && !advanced && key(ui, left+180.,VlcIcon::Pip,"Miniplayer",false) {
        c.action_mut().toggle_pip = true;
    }
    let seek_r = seek_rect_for(r, s);
    if wide {
        let time = |secs: f64| {
            let n = secs.max(0.) as u64;
            format!("{:02}:{:02}:{:02}", n / 3600, n / 60 % 60, n % 60)
        };
        let end = seek_r.right_center() + vec2(46., 0.);
        if ui
            .interact(
                Rect::from_center_size(end, vec2(76., 28.)),
                Id::unique("vlc_dur_toggle"),
                Sense::click(),
            )
            .clicked()
        {
            s.show_remaining = !s.show_remaining;
        }
        let duration = if c.duration <= 0. {
            "LIVE".into()
        } else if s.show_remaining {
            format!("−{}", time(c.duration - position))
        } else {
            time(c.duration)
        };
        for (at, label) in [
            (seek_r.left_center() - vec2(46., 0.), time(position)),
            (end, duration),
        ] {
            ui.painter().text(
                at,
                Align2::CENTER_CENTER,
                label,
                fonts::inter_regular(15.),
                pal.tokens.fg_a2,
            );
        }
    } else {
        let time_y = if advanced { seek_r.center().y } else { y };
        let p = ui.painter();
        p.text(
            pos2(
                if advanced {
                    left + 16.
                } else {
                    seek_r.left() - 10.
                },
                time_y,
            ),
            if advanced {
                Align2::LEFT_CENTER
            } else {
                Align2::RIGHT_CENTER
            },
            fmt_time(position),
            FontId::proportional(12.),
            pal.text_secondary,
        );
        let dur_label = if c.duration <= 0. {
            "LIVE".into()
        } else if s.show_remaining {
            format!("−{}", fmt_time((c.duration - position).max(0.)))
        } else {
            fmt_time(c.duration)
        };
        let dur_pos = pos2(
            if advanced {
                right - 16.
            } else {
                seek_r.right() + 10.
            },
            time_y,
        );
        let dur_rect = Rect::from_center_size(
            dur_pos + vec2(if advanced { -28. } else { 24. }, 0.),
            vec2(58., 20.),
        );
        if ui
            .interact(dur_rect, Id::unique("vlc_dur_toggle"), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand)
            .on_hover_text("Toggle remaining / total time")
            .clicked()
        {
            s.show_remaining = !s.show_remaining;
        }
        ui.painter().text(
            dur_pos,
            if advanced {
                Align2::RIGHT_CENTER
            } else {
                Align2::LEFT_CENTER
            },
            dur_label,
            FontId::proportional(12.),
            pal.text_secondary,
        );
    }
    // Right utility cluster: Fullscreen, Lists/Queue, Settings, Subtitles, Effects, Volume
    if !wide
        && key(
            ui,
            right - 54.,
            if c.fullscreen {
                VlcIcon::FullscreenExit
            } else {
                VlcIcon::Fullscreen
            },
            "Fullscreen",
            false,
        )
    {
        c.toggle_fullscreen();
    }
    if width >= 360.
        && key(
            ui,
            right - if wide { 35. } else { 88. },
            VlcIcon::Lists,
            "Queue & Chapters",
            s.playlist_open,
        )
    {
        s.playlist_open = !s.playlist_open;
        if s.playlist_open {
            s.quick_panel_open = false;
            s.color_grading_open = false;
            c.ui_state_mut().panel = None;
            c.ui_state_mut().subtitles_popup_open = false;
        }
    }
    for (minimum, offset, icon, label, tab) in [
        (
            460.,
            if wide { 85. } else { 122. },
            VlcIcon::PlaybackSettings,
            "Playback settings",
            0,
        ),
        (
            600.,
            if wide { 127. } else { 156. },
            VlcIcon::Subtitles,
            "Subtitles",
            6,
        ),
        (
            680.,
            if wide { 169. } else { 190. },
            VlcIcon::Audio,
            "Audio",
            5,
        ),
    ] {
        let active = s.quick_panel_open
            && if tab == 0 {
                s.quick_panel_tab < 4
            } else {
                s.quick_panel_tab == tab
            };
        if width >= minimum && key(ui, right - offset, icon, label, active) {
            s.playlist_open = false;
            s.color_grading_open = false;
            s.quick_panel_tab = tab;
            s.quick_panel_open = !active;
            *opened = true;
        }
    }

    // Mute icon + tapered wedge volume meter
    if width >= 680. {
        let mute_x = right - if wide { 312. } else { 294. };
        let vol_icon = if c.muted || c.volume <= 0.5 {
            VlcIcon::VolumeMuted
        } else if c.volume < 55. {
            VlcIcon::VolumeLow
        } else {
            VlcIcon::VolumeHigh
        };
        if key(ui, mute_x, vol_icon, "Mute", c.muted) {
            c.set_muted(!c.muted);
        }
        volume_wedge(
            ui,
            if wide {
                Rect::from_center_size(pos2(right - 248., y), vec2(88., 28.))
            } else {
                Rect::from_center_size(pos2(right - 246., y), vec2(62., 16.))
            },
            c,
            &pal,
        );
    }

    // Old duplicate strip removed: `advanced` now renders the unified bar above and returns early.
}

fn render_unified_control(
    ui: &mut Ui,
    slot: Rect,
    idx: usize,
    id: &str,
    c: &mut PlayerController<'_>,
    s: &mut VlcState,
    pal: &VlcPalette,
    wide: bool,
    opened: &mut bool,
) {
    match id {
        "volume" => {
            let track = Rect::from_center_size(
                slot.center(),
                if wide { vec2(88., 28.) } else { vec2(62., 16.) },
            );
            volume_wedge(ui, track, c, pal);
            return;
        }
        "file_name" | "folder_name" => {
            let path = c.snapshot().path.as_deref();
            let path = if id == "folder_name" {
                path.and_then(|p| p.parent())
            } else {
                path
            };
            if let Some(name) = path.and_then(|p| p.file_name()) {
                let text = name.to_string_lossy().into_owned();
                let galley = crate::cnx_player::elide_middle(
                    ui.ctx(),
                    &text,
                    fonts::inter_regular(13.5),
                    slot.width(),
                );
                ui.painter().galley(
                    pos2(slot.left() + 4., slot.center().y - galley.size().y * 0.5),
                    galley,
                    pal.tokens.fg_a2,
                );
            }
            return;
        }
        "speed" => {
            let mut child = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(slot)
                    .layout(egui::Layout::centered_and_justified(egui::Direction::LeftToRight)),
            );
            theme(&mut child);
            child.menu_button(format!("{}×", c.speed), |ui| {
                menu_style(ui);
                for rate in [0.25, 0.5, 0.75, 1., 1.25, 1.5, 2., 3., 4.] {
                    if ui
                        .selectable_label(rate == c.speed, format!("{rate}×"))
                        .clicked()
                    {
                        c.set_speed(rate);
                        ui.close();
                    }
                }
            });
            return;
        }
        _ => {}
    }

    let is_play = id == "play";
    let (label, base_icon) = custom_control_meta(id);
    let active = match id {
        "mute" => c.muted,
        "shuffle" => c.snapshot().shuffle,
        "repeat" => c.snapshot().repeat != valor_player::queue::RepeatMode::Off,
        "record" => c.ui_state().vlc_recording,
        "right_sidebar" => s.playlist_open,
        "sidebar" => s.sidebar_open,
        "pip_inside" => c.ui_state().mini_player,
        "hdr" => c.ui_state().hdr_tm_enabled,
        "video" => s.quick_panel_open && s.quick_panel_tab == 4,
        "audio" => s.quick_panel_open && s.quick_panel_tab == 5,
        "subtitles" => s.quick_panel_open && s.quick_panel_tab == 6,
        "playback_settings" => s.quick_panel_open && s.quick_panel_tab < 4,
        _ => false,
    };
    let tip = match id {
        "play" if c.playing => "Pause",
        "play" => "Play",
        "mute" if c.muted => "Unmute",
        "mute" => "Mute",
        "fullscreen" if c.fullscreen => "Exit fullscreen",
        "fullscreen" => "Fullscreen",
        "right_sidebar" => "Queue & Chapters",
        _ => label,
    };

    let btn_rect = if is_play {
        Rect::from_center_size(slot.center(), if wide { vec2(54., 28.) } else { vec2(38., 26.) })
    } else {
        Rect::from_center_size(slot.center(), if wide { vec2(32., 32.) } else { vec2(28., 28.) })
    };
    let resp = ui
        .interact(btn_rect, Id::unique(("vlc_ubar", idx, id)), Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand)
        .on_hover_text(tip);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), tip));
    let hot = resp.hovered() || resp.has_focus();
    if is_play || hot || active {
        let fill = if is_play {
            if hot {
                pal.accent.gamma_multiply(0.88)
            } else {
                pal.accent
            }
        } else if active {
            pal.accent_soft
        } else {
            pal.hover
        };
        ui.painter().rect_filled(btn_rect, 6, fill);
    }

    let icon_name: std::borrow::Cow<'_, str> = match id {
        "play" if c.playing => "pause".into(),
        "play" => "play".into(),
        "mute" if c.muted || c.volume <= 0.5 => "volume-muted".into(),
        "mute" if c.volume < 55. => "volume-low".into(),
        "mute" => "volume-high".into(),
        "fullscreen" if c.fullscreen => "fullscreen-active".into(),
        "audio" if active => "audio-active".into(),
        "subtitles" if active => "subtitles-active".into(),
        "playback_settings" if active => "playback-settings-active".into(),
        "right_sidebar" if active => "sidebar-right-active".into(),
        _ => base_icon.into(),
    };
    icons::draw_svg_icon(
        ui.painter(),
        btn_rect.center(),
        if wide { 22. } else { 18. },
        if is_play {
            pal.on_accent
        } else if active {
            pal.accent
        } else if hot {
            pal.text_primary
        } else {
            pal.tokens.fg_a2
        },
        &icon_name,
    );

    if resp.clicked() {
        match id {
            "prev" => c.prev(),
            "play" => c.toggle(),
            "next" => c.next(),
            "mute" => c.set_muted(!c.muted),
            "video" => {
                s.playlist_open = false;
                s.color_grading_open = false;
                s.quick_panel_tab = 4;
                s.quick_panel_open = !active;
                *opened = true;
            }
            "audio" => {
                s.playlist_open = false;
                s.color_grading_open = false;
                s.quick_panel_tab = 5;
                s.quick_panel_open = !active;
                *opened = true;
            }
            "subtitles" => {
                s.playlist_open = false;
                s.color_grading_open = false;
                s.quick_panel_tab = 6;
                s.quick_panel_open = !active;
                *opened = true;
            }
            "playback_settings" => {
                s.playlist_open = false;
                s.color_grading_open = false;
                s.quick_panel_tab = 0;
                s.quick_panel_open = !active;
                *opened = true;
            }
            "fullscreen" => c.toggle_fullscreen(),
            "sidebar" => s.sidebar_open = !s.sidebar_open,
            "fwd10" => trigger_skip(c, s, 10.),
            "back10" => trigger_skip(c, s, -10.),
            "fwd15" => trigger_skip(c, s, 15.),
            "back15" => trigger_skip(c, s, -15.),
            "stop" => c.exit(),
            "repeat" => menus::repeat(c),
            "shuffle" => menus::shuffle(c),
            "record" => c.action_mut().vlc_record = true,
            "snapshot" => c.action_mut().vlc_snapshot = true,
            "pip" => c.action_mut().toggle_pip = true,
            "pip_inside" => {
                c.ui_state_mut().mini_player = true;
            }
            "hdr" => {
                let next = !c.ui_state().hdr_tm_enabled;
                c.ui_state_mut().hdr_tm_enabled = next;
                let strength = c.ui_state().hdr_tm_strength;
                c.raw_command(valor_player::PlayerCommand::SetHdrToneMapping {
                    token: c.snapshot().token,
                    enabled: next,
                    strength,
                });
            }
            "zoom" => {
                let st = c.ui_state_mut();
                st.view_zoom = if st.view_zoom.abs() < 0.01 { 0.25 } else { 0. };
                menus::view(c);
            }
            "right_sidebar" => {
                s.right_panel_tab = 0;
                s.playlist_open = !s.playlist_open;
                if s.playlist_open {
                    s.quick_panel_open = false;
                    s.color_grading_open = false;
                    c.ui_state_mut().panel = None;
                    c.ui_state_mut().subtitles_popup_open = false;
                }
            }
            "quit" => c.action_mut().vlc_action = Some(crate::shell::ShellAction::QuitApplication),
            "settings" => s.dialog = Some(menus::Dialog::Preferences),
            "go_home" => c.exit(),
            "properties" => s.dialog = Some(menus::Dialog::Info),
            "replay" => c.seek(0.),
            "chapters" => {
                s.right_panel_tab = 2;
                s.playlist_open = true;
            }
            "bookmarks" => {
                s.right_panel_tab = 1;
                s.playlist_open = true;
            }
            "bookmark" => s.dialog = Some(menus::Dialog::Bookmarks),
            "playlists" => s.sidebar_open = !s.sidebar_open,
            "favorite" => {
                if let Some(p) = c.snapshot().path.as_ref() {
                    c.action_mut().vlc_action = Some(crate::shell::ShellAction::ToggleFavourite(
                        p.display().to_string(),
                    ));
                }
            }
            _ => {}
        }
    }
}
