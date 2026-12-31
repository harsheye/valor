use super::*;
use crate::shell::ShellAction;
use egui::{vec2, RichText};
use valor_player::{queue::RepeatMode, PlayerCommand as Cmd};

#[cfg(test)]
pub(super) const HEADERS: [&str; 8] = [
    "Media", "Playback", "Audio", "Video", "Subtitle", "Tools", "View", "Help",
];

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Dialog {
    Sync,
    Time,
    Help,
    About,
    Info,
    Preferences,
    Customize,
    Bookmarks,
    Network,
    NewPlaylist,
    Messages,
    Welcome,
}

pub(super) fn label(track: &valor_player::PlayerTrack) -> String {
    let mut parts = Vec::new();
    for field in [&track.title, &track.language, &track.channels, &track.codec]
        .into_iter()
        .flatten()
    {
        if !field.is_empty() && !parts.contains(field) {
            parts.push(field.clone());
        }
    }
    if parts.is_empty() {
        format!("Track {}", track.id)
    } else {
        parts.join(" · ")
    }
}

fn clean_recent_label(raw_title: &str, path: &std::path::Path) -> String {
    let base = if !raw_title.trim().is_empty() {
        raw_title.to_string()
    } else {
        path.file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned()
    };
    let no_query = base.split('?').next().unwrap_or(&base);
    no_query
        .replace("%20", " ")
        .replace("%5B", "[")
        .replace("%5D", "]")
        .replace("%28", "(")
        .replace("%29", ")")
        .replace("%2B", "+")
        .replace("%26", "&")
        .trim()
        .to_string()
}

fn recent_submenu(ui: &mut Ui, c: &mut PlayerController<'_>, pal: &VlcPalette) {
    bar::menu_style(ui);
    ui.set_width(300.);
    let entries = c.ui_state().vlc_library.recent.clone();
    if !entries.is_empty() {
        egui::ScrollArea::vertical()
            .max_height(320.)
            .show(ui, |ui| {
                for entry in entries.iter().take(20) {
                    let lbl = clean_recent_label(&entry.title, &entry.path);
                    let galley = crate::cnx_player::elide_middle(
                        ui.ctx(),
                        &lbl,
                        FontId::proportional(12.5),
                        252.,
                    );
                    if bar::icon_menu_item(
                        ui,
                        galley.text(),
                        if valor_player::is_network_source(&entry.path) { VlcIcon::Network }
                        else if entry.audio { VlcIcon::Music } else { VlcIcon::Video },
                        pal.icon_default,
                        "",
                    ) {
                        c.action_mut().vlc_action = Some(ShellAction::PlayMedia(entry.path.clone()));
                    }
                }
            });
        return;
    }
    if c.ui_state().vlc_recent.is_empty() {
        ui.weak("No recent files");
        return;
    }
    for path in c.ui_state().vlc_recent.clone().into_iter().take(20) {
        let lbl = clean_recent_label("", &path);
        let galley = crate::cnx_player::elide_middle(
            ui.ctx(),
            &lbl,
            FontId::proportional(12.5),
            252.,
        );
        let icon=if valor_player::is_network_source(&path){VlcIcon::Network}else{VlcIcon::Video};
        if bar::icon_menu_item(ui, galley.text(), icon, pal.icon_default, "") {
            c.action_mut().vlc_action = Some(ShellAction::PlayMedia(path));
        }
    }
}

pub(super) fn tracks(ui: &mut Ui, c: &mut PlayerController<'_>, sub: bool) {
    if sub
        && components::choice(ui, c.active_subtitle.is_none(), "Disable")
            .clicked()
    {
        c.set_subtitle(None);
        ui.close();
    }
    let list = if sub {
        &c.subtitle_tracks
    } else {
        &c.audio_tracks
    };
    let active = if sub {
        c.active_subtitle
    } else {
        c.active_audio
    };
    let mut pick = None;
    egui::ScrollArea::vertical()
        .max_height(315.)
        .show(ui, |ui| {
            for track in list {
                if components::choice(ui, active == Some(track.id), label(track))
                    .clicked()
                {
                    pick = Some(track.id);
                    ui.close();
                }
            }
        });
    if let Some(id) = pick {
        if sub {
            c.set_subtitle(Some(id))
        } else {
            c.set_audio(id)
        }
    }
    if sub && item(ui, "Add subtitle file…") {
        c.action_mut().choose_subtitle = true;
    }
}

fn item(ui: &mut Ui, name: &str) -> bool {
    let hit = components::menu_entry(ui, name, None, components::OptionRight::None, false).clicked();
    if hit {
        ui.close();
    }
    hit
}

pub(super) fn repeat(c: &mut PlayerController<'_>) {
    let mode = match c.snapshot().repeat {
        RepeatMode::Off => RepeatMode::All,
        RepeatMode::All => RepeatMode::One,
        RepeatMode::One => RepeatMode::Off,
    };
    c.raw_command(Cmd::SetRepeat {
        token: c.snapshot().token,
        mode,
    });
}

pub(super) fn shuffle(c: &mut PlayerController<'_>) {
    c.raw_command(Cmd::SetShuffle {
        token: c.snapshot().token,
        enabled: !c.snapshot().shuffle,
    });
}

pub(super) fn view(c: &mut PlayerController<'_>) {
    c.raw_command(c.ui_state().viewing_options_command(c.snapshot()));
    c.action_mut().viewing_settings_dirty = true;
}

/// Top-left "..." menu matching Figma page_033 + classic 8 submenus.
pub(super) fn app_menu(
    ui: &mut Ui,
    c: &mut PlayerController<'_>,
    s: &mut VlcState,
    opened: &mut bool,
) {
    let pal = palette(ui);
    ui.set_width(276.);
    if bar::icon_menu_item(ui, "Open File(s)", VlcIcon::File, pal.icon_default, "Ctrl + O") {
        c.action_mut().vlc_action = Some(ShellAction::OpenFilePicker);
    }
    if bar::icon_menu_item(ui, "Open Folder", VlcIcon::Folder, pal.icon_default, "Ctrl + F") {
        c.action_mut().vlc_action = Some(ShellAction::OpenFolderPicker);
    }
    if bar::icon_menu_item(ui, "Open Network Stream", VlcIcon::Network, pal.icon_default, "Ctrl + N") {
        s.url.clear();
        s.network_playlist_name.clear();
        s.network_enqueue = false;
        s.dialog = Some(Dialog::Network);
    }
    if bar::icon_menu_item(ui, "Open Location from Clipboard", VlcIcon::Network, pal.icon_default, "Ctrl + V") {
        c.action_mut().vlc_action = Some(ShellAction::OpenLocationFromClipboard);
    }
    components::submenu(ui, "Open Recent", |ui| {
        recent_submenu(ui, c, &pal);
    });
    components::submenu(ui, "More Open Options", |ui| {
        bar::menu_style(ui);
        ui.set_min_width(220.);
        for (name, icon, hint, action) in [
            ("Open Disc", VlcIcon::Disc, "Ctrl + D", ShellAction::OpenDiscDialog),
            ("Open Capture Device", VlcIcon::CaptureDevice, "Ctrl + C", ShellAction::OpenCaptureDeviceDialog),
            ("Convert / Save…", VlcIcon::Swap, "Ctrl + R", ShellAction::ConvertSaveDialog),
            ("Stream…", VlcIcon::Network, "", ShellAction::StreamDialog),
            ("Save Playlist…", VlcIcon::Save, "", ShellAction::SavePlaylistToFile),
        ] {
            if bar::icon_menu_item(ui, name, icon, pal.icon_default, hint) {
                c.action_mut().vlc_action = Some(action);
            }
        }
        if item(ui, "Return to Library") {
            c.exit();
        }
        if item(ui, "Quit Valor") {
            c.action_mut().vlc_action = Some(ShellAction::QuitApplication);
        }
    });
    ui.separator();
    // Playback / Video / Audio / Subtitle / Profile live exclusively in the context menu;
    // Tools / View / Help live exclusively here so nothing is duplicated.
    for name in ["Tools", "View", "Help"] {
        components::submenu(ui, name, |ui| {
            bar::menu_style(ui);
            menu(ui, name, c, s, opened);
        });
    }
    ui.separator();
    if bar::icon_menu_item(ui, "Keyboard Shortcuts", VlcIcon::Hotkeys, pal.icon_default, "") {
        s.shortcut_editor = None;
        s.dialog = Some(Dialog::Help);
    }
    if bar::icon_menu_item(ui, "Customize Player", VlcIcon::Paint, pal.icon_default, "") {
        s.custom_controls_draft = s.active_controls().to_vec();
        s.dialog = Some(Dialog::Customize);
    }
    if bar::icon_menu_item(ui, "Settings", VlcIcon::Settings, pal.icon_default, "Ctrl + P") {
        s.dialog = Some(Dialog::Preferences);
    }
    if bar::icon_menu_item(ui, "About Valor", VlcIcon::Info, pal.icon_default, "Shift + F1") {
        s.dialog = Some(Dialog::About);
    }
}

pub(super) fn profiles(ui: &mut Ui, c: &mut PlayerController<'_>, s: &mut VlcState) {
    let pal=palette(ui);
    for name in ["Movies","Shows","Music","Work"] {
        let selected=s.profile_name==name || (s.profile_name.is_empty() && name=="Movies");
        if bar::icon_menu_item(ui,name,VlcIcon::Profile,if selected {pal.accent} else {pal.icon_default},if selected {"Active"} else {""}) {
            s.profile_name=name.into();
            // Each mode chooses the workspace visible around playback.
            s.quick_panel_open=false;
            s.playlist_open=matches!(name,"Shows"|"Music");
            s.right_panel_tab=0;
            s.advanced=matches!(name,"Music"|"Work");
            s.status=name=="Work";
            c.ui_state_mut().panel=None;
            s.osd_push(format!("Profile · {name}"));
        }
    }
}

pub(super) fn menu_playback_compact(
    ui: &mut Ui,
    c: &mut PlayerController<'_>,
    s: &mut VlcState,
) {
    ui.set_min_width(196.);
    ui.spacing_mut().interact_size.y = 32.;
    let token = c.snapshot().token;
    components::submenu(ui, "Chapter", |ui| {
        ui.set_min_width(240.);
        if c.snapshot().chapters.is_empty() {
            ui.weak("No chapters");
        }
        for ch in c.snapshot().chapters.clone() {
            if item(ui, &format!("{}   {}", fmt_time(ch.start_secs), ch.title)) {
                c.seek(ch.start_secs);
            }
        }
    });
    if item(ui, "Bookmarks…") {
        s.dialog = Some(Dialog::Bookmarks);
    }
    if item(ui, "Renderer…") {
        c.action_mut().open_cast_picker = true;
    }
    components::submenu(ui, "Speed", |ui| {
        ui.set_min_width(130.);
        for rate in [0.25, 0.5, 0.75, 1., 1.25, 1.5, 1.75, 2., 3., 4.] {
            if components::choice(ui, c.speed == rate, format!("{rate}×"))
                .clicked()
            {
                c.set_speed(rate);
                ui.close();
            }
        }
    });
    ui.add_enabled_ui(c.can_seek(), |ui| {
        if item(ui, "Go to time…") {
            s.destination = c.current_time;
            s.dialog = Some(Dialog::Time);
        }
        if item(ui, "Previous frame") {
            c.raw_command(Cmd::FrameBack { token });
        }
        if item(ui, "Next frame") {
            c.raw_command(Cmd::FrameStep { token });
        }
    });
    if item(ui, &format!("Repeat · {:?}", c.snapshot().repeat)) {
        repeat(c);
    }
    if item(
        ui,
        if c.snapshot().shuffle {
            "Disable shuffle"
        } else {
            "Shuffle"
        },
    ) {
        shuffle(c);
    }
}

pub(super) fn menu(
    ui: &mut Ui,
    name: &str,
    c: &mut PlayerController<'_>,
    s: &mut VlcState,
    opened: &mut bool,
) {
    ui.set_min_width(196.);
    ui.spacing_mut().interact_size.y = 32.;
    let token = c.snapshot().token;
    match name {
        "Media" => {
            // Keep only non-duplicated actions here (Open File/Folder/Stream/Disc/Capture/Recent
            // are already directly in the top-level menu).
            if item(ui, "Add to queue…") {
                c.action_mut().add_to_queue = true;
            }
            for (name, action) in [
                ("Save playlist…", ShellAction::SavePlaylistToFile),
                ("Stream…", ShellAction::StreamDialog),
                (
                    "Quit after playlist",
                    ShellAction::ToggleQuitAtEndOfPlaylist,
                ),
            ] {
                if item(ui, name) {
                    c.action_mut().vlc_action = Some(action);
                }
            }
            if item(ui, "Return to library") {
                c.exit();
            }
            if item(ui, "Quit Valor") {
                c.action_mut().vlc_action = Some(ShellAction::QuitApplication);
            }
        }
        "Playback" => {
            if item(ui, if c.playing { "Pause" } else { "Play" }) {
                c.toggle();
            }
            if item(ui, "Stop") {
                c.exit();
            }
            if item(ui, "Previous") {
                c.prev();
            }
            if item(ui, "Next") {
                c.next();
            }
            components::submenu(ui, "Title", |ui| {
                for (index, entry) in c.snapshot().queue.clone().iter().enumerate() {
                    if components::choice(ui, index == c.snapshot().queue_index, &entry.title)
                        .clicked()
                    {
                        c.raw_command(Cmd::JumpToQueue { token, index });
                        ui.close();
                    }
                }
            });
            components::submenu(ui, "Chapter", |ui| {
                ui.set_min_width(240.);
                if c.snapshot().chapters.is_empty() {
                    ui.weak("No chapters");
                }
                for ch in c.snapshot().chapters.clone() {
                    let lbl = format!("{}   {}", fmt_time(ch.start_secs), ch.title);
                    if item(ui, &lbl) {
                        c.seek(ch.start_secs);
                    }
                }
            });
            if !c.snapshot().chapters.is_empty() {
                if item(ui, "Previous chapter") {
                    if let Some(ch) = c
                        .snapshot()
                        .chapters
                        .iter()
                        .rev()
                        .find(|ch| ch.start_secs < c.current_time - 1.)
                    {
                        c.seek(ch.start_secs);
                    }
                }
                if item(ui, "Next chapter") {
                    if let Some(ch) = c
                        .snapshot()
                        .chapters
                        .iter()
                        .find(|ch| ch.start_secs > c.current_time + 0.1)
                    {
                        c.seek(ch.start_secs);
                    }
                }
            }
            if item(ui, "Bookmarks…") {
                s.dialog = Some(Dialog::Bookmarks);
            }
            if item(
                ui,
                if c.ui_state().vlc_recording {
                    "Stop recording"
                } else {
                    "Record…"
                },
            ) {
                c.action_mut().vlc_record = true;
            }
            if item(ui, "Renderer…") {
                c.action_mut().open_cast_picker = true;
            }
            components::submenu(ui, "Speed", |ui| {
                ui.set_min_width(130.);
                for rate in [0.25, 0.5, 0.75, 1., 1.25, 1.5, 1.75, 2., 3., 4.] {
                    if components::choice(ui, c.speed == rate, format!("{rate}×"))
                        .clicked()
                    {
                        c.set_speed(rate);
                        ui.close();
                    }
                }
            });
            ui.add_enabled_ui(c.can_seek(), |ui| {
                for (text, sign) in [("Jump backward", -1.), ("Jump forward", 1.)] {
                    if item(ui, text) {
                        trigger_skip(c, s, sign * c.ui_state().skip_secs.max(1.));
                    }
                }
                if item(ui, "Go to time…") {
                    s.destination = c.current_time;
                    s.dialog = Some(Dialog::Time);
                }
                if item(ui, "Previous frame") {
                    c.raw_command(Cmd::FrameBack { token });
                }
                if item(ui, "Next frame") {
                    c.raw_command(Cmd::FrameStep { token });
                }
                let st = c.ui_state();
                if item(
                    ui,
                    if st.view_ab_a.is_none() {
                        "Set loop start"
                    } else if st.view_ab_b.is_none() {
                        "Set loop end"
                    } else {
                        "Clear loop"
                    },
                ) {
                    let now = c.current_time;
                    let st = c.ui_state_mut();
                    match (st.view_ab_a, st.view_ab_b) {
                        (None, _) => st.view_ab_a = Some(now),
                        (Some(a), None) if now > a => st.view_ab_b = Some(now),
                        _ => {
                            st.view_ab_a = None;
                            st.view_ab_b = None;
                        }
                    }
                    view(c);
                }
            });
            if item(ui, &format!("Repeat · {:?}", c.snapshot().repeat)) {
                repeat(c);
            }
            if item(
                ui,
                if c.snapshot().shuffle {
                    "Disable shuffle"
                } else {
                    "Shuffle"
                },
            ) {
                shuffle(c);
            }
        }
        "Audio" => {
            components::submenu(ui, "Audio track", |ui| tracks(ui, c, false));
            components::submenu(ui, "Audio device", |ui| {
                for device in c.snapshot().audio_devices.clone() {
                    if components::choice(ui,
                            device.name == c.snapshot().audio_device,
                            device.description,
                        )
                        .clicked()
                    {
                        c.raw_command(Cmd::SetAudioDevice {
                            token,
                            device: device.name.clone(),
                        });
                        c.action_mut().audio_device_changed = Some(device.name);
                        ui.close();
                    }
                }
            });
            components::submenu(ui, "Visualizations", |ui| {
                if components::choice(ui, !s.meter, "Off").clicked() {
                    s.meter = false;
                    ui.close();
                }
                if components::choice(ui, s.meter, "Audio level").clicked() {
                    s.meter = true;
                    ui.close();
                }
            });
            components::submenu(ui, "Stereo mode", |ui| {
                for mode in ["auto", "stereo", "mono"] {
                    if components::choice(ui, c.ui_state().audio_downmix == mode, mode)
                        .clicked()
                    {
                        c.ui_state_mut().audio_downmix = mode.into();
                        c.raw_command(Cmd::SetAudioDownmix {
                            token,
                            mode: mode.into(),
                        });
                        ui.close();
                    }
                }
            });
            for delta in [-5., 5.] {
                if item(
                    ui,
                    if delta < 0. {
                        "Volume down"
                    } else {
                        "Volume up"
                    },
                ) {
                    c.set_volume(c.volume + delta);
                }
            }
            if item(ui, if c.muted { "Unmute" } else { "Mute" }) {
                c.set_muted(!c.muted);
            }
            if item(ui, "Audio and subtitle settings…") {
                s.quick_panel_tab = 2;
                s.quick_panel_open = true;
                *opened = true;
            }
        }
        "Video" => {
            components::submenu(ui, "Video track", |ui| {
                ui.set_min_width(180.);
                if c.ui_state().vlc_video_tracks.is_empty() {
                    ui.weak("No video tracks");
                }
                for t in c.ui_state().vlc_video_tracks.clone() {
                    if components::choice(ui, t.selected, label(&t)).clicked() {
                        c.action_mut().vlc_video = Some(t.id);
                        ui.close();
                    }
                }
            });
            components::submenu(ui, "Deinterlace", |ui| {
                ui.set_min_width(120.);
                for (name, on) in [("On", true), ("Off", false)] {
                    if item(ui, name) {
                        c.action_mut().vlc_deinterlace = Some(on);
                    }
                }
            });
            if item(ui, "Fullscreen") {
                c.toggle_fullscreen();
            }
            if item(ui, "Fit window") {
                let st = c.ui_state_mut();
                st.view_zoom = 0.;
                st.view_aspect = "auto".into();
                st.view_panscan = 0.;
                view(c);
            }
            components::submenu(ui, "Zoom", |ui| {
                ui.set_min_width(120.);
                for z in [0.5_f64, 1., 1.25, 1.5, 2.] {
                    if item(ui, &format!("{z}×")) {
                        c.ui_state_mut().view_zoom = z.log2();
                        view(c);
                    }
                }
            });
            for kind in ["Aspect ratio", "Crop"] {
                components::submenu(ui, kind, |ui| {
                    ui.set_min_width(120.);
                    let framing = c.ui_state().vlc_preferences.framing.clone();
                    for ratio in framing.list(kind == "Crop") {
                        if item(ui, ratio) {
                            if kind == "Crop" {
                                c.ui_state_mut().view_crop = ratio.into();
                                c.raw_command(Cmd::SetCrop {
                                    token,
                                    crop: ratio.into(),
                                });
                                view(c);
                            } else {
                                c.ui_state_mut().view_aspect = ratio.into();
                                view(c);
                            }
                        }
                    }
                });
            }
            components::submenu(ui, "Rotate", |ui| {
                ui.set_min_width(120.);
                for angle in [0,90,180,270] {
                    if item(ui,&format!("{angle}°")) {
                        c.ui_state_mut().view_rotate=angle;
                        view(c);
                    }
                }
            });
            if item(ui, "Take snapshot…") {
                c.action_mut().vlc_snapshot = true;
            }
            if item(ui, "Viewing options…") {
                s.quick_panel_tab = 1;
                s.quick_panel_open = true;
                *opened = true;
            }
        }
        "Subtitle" => {
            if item(ui, "Add subtitle file…") {
                c.action_mut().choose_subtitle = true;
            }
            components::submenu(ui, "Subtitle track", |ui| tracks(ui, c, true));
            if item(ui, "Subtitle appearance…") {
                s.quick_panel_tab = 3;
                s.quick_panel_open = true;
                *opened = true;
            }
        }
        "Tools" => {
            if item(ui, "Effects and filters…") {
                s.quick_panel_tab = 1;
                s.quick_panel_open = true;
                c.ui_state_mut().panel = None;
                c.ui_state_mut().subtitles_popup_open = false;
            }
            if item(ui, "Media information…") {
                s.dialog = Some(Dialog::Info);
            }
            if item(ui, "Codec information…") {
                s.dialog = Some(Dialog::Info);
            }
            if item(ui, "Messages…") {
                s.dialog = Some(Dialog::Messages);
            }
            if item(ui, "Customize interface…") {
                s.custom_controls_draft = s.active_controls().to_vec();
                s.dialog = Some(Dialog::Customize);
            }
            if item(ui, "Preferences…") {
                s.dialog = Some(Dialog::Preferences);
            }
        }
        "View" => {
            if components::choice(ui, s.status, "Status bar").clicked() {
                s.status = !s.status;
                ui.close();
            }
            if item(ui, "Playlist") {
                s.playlist_open = !s.playlist_open;
            }
            if item(ui, "Always on top") {
                c.action_mut().vlc_toggle_top = true;
            }
            if item(ui, "In-Player PiP") {
                c.ui_state_mut().mini_player = true;
            }
            if item(ui, "Picture in picture (Standalone)") {
                c.action_mut().toggle_pip = true;
            }
            if item(ui, "Fullscreen interface") {
                c.toggle_fullscreen();
            }
            if item(
                ui,
                if s.compact {
                    "Expand controls"
                } else {
                    "Minimal interface"
                },
            ) {
                s.compact = !s.compact;
            }
            if item(ui, "Advanced controls") {
                s.advanced = !s.advanced;
                s.compact = false;
            }
        }
        "Help" => {
            if item(ui, "Keyboard shortcuts…") {
                s.shortcut_editor=None;
                s.dialog = Some(Dialog::Help);
            }
            if item(ui, "Welcome tour…") {
                s.welcome_step = 0;
                s.dialog = Some(Dialog::Welcome);
            }
            if item(ui, "About Valor…") {
                s.dialog = Some(Dialog::About);
            }
            if item(ui, "Check for updates…") {
                c.action_mut().vlc_updates = true;
            }
        }
        _ => {}
    }
    if matches!(name, "Tools" | "Audio" | "Subtitle") && item(ui, "Track synchronization…") {
        s.delays = [c.ui_state().audio_delay_secs, c.ui_state().sub_delay_secs];
        s.dialog = Some(Dialog::Sync);
    }
}

fn media_information(ui: &mut Ui, c: &mut PlayerController<'_>, pal: &VlcPalette) -> bool {
    use crate::media_stats::{can_download, fmt_bytes, buffer_times, transfer_labels};
    let snap = c.snapshot();
    let player = c.ui_state();
    let meta = player.stats_meta.as_ref();
    let remote = snap.path.as_deref().is_some_and(valor_player::is_network_source);
    let heading = |ui: &mut Ui, title: &str| {
        ui.label(RichText::new(title).font(fonts::inter_medium(15.)).color(pal.text_primary));
    };
    let row = |ui: &mut Ui, key: &str, value: &str| {
        ui.horizontal(|ui| {
            let width = (ui.available_width() * 0.4).min(144.);
            ui.allocate_ui_with_layout(vec2(width, 20.), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                ui.add(egui::Label::new(RichText::new(key).font(fonts::inter_regular(14.)).color(pal.text_secondary)).truncate());
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.add(egui::Label::new(RichText::new(value).font(fonts::inter_regular(14.)).color(pal.text_primary)).wrap());
            });
        });
    };
    let mut download = false;
    let mut close = false;
    ui.horizontal(|ui| {
        ui.label(RichText::new(if remote { "Stream Stats" } else { "Media information" }).font(fonts::inter_medium(20.)).color(pal.text_primary));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let mut action = |icon: &str, label: &str| {
                let (_, rect) = ui.allocate_space(vec2(30., 32.));
                let resp = ui.interact(rect, Id::unique(("vlc_stats_action", label)), Sense::click())
                    .on_hover_cursor(CursorIcon::PointingHand).on_hover_text(label);
                if resp.hovered() || resp.has_focus() { ui.painter().rect_filled(rect, 4, pal.hover); }
                icons::draw_svg_icon(ui.painter(), rect.center(), 20., pal.text_primary, icon);
                resp.clicked()
            };
            close = action("close", "Close");
            let url = meta.filter(|m| m.url.is_remote && !m.original_url.is_empty()).map(|m| m.original_url.as_str())
                .or_else(|| snap.path.as_deref().filter(|p| valor_player::is_network_source(p)).and_then(|p| p.to_str()));
            let copy = url.is_some() && action("link", "Copy original URL");
            if can_download(snap) || player.downloading {
                let label = if !player.downloading { "Download" } else if player.download_is_resumable { "Pause download" } else { "Cancel download" };
                download = action(if player.downloading { "stop" } else { "download" }, label);
            }
            if let Some(url) = url.filter(|_| copy) { ui.ctx().copy_text(url.to_owned()); }
        });
    });
    ui.separator();
    egui::ScrollArea::vertical().id_salt(("vlc_media_info",snap.token))
        .max_height((ui.ctx().content_rect().height() - 112.).clamp(80., 580.))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 6.;
            ui.label(RichText::new(valor_player::resolve_snapshot_title(snap, player.remote_title.as_deref()))
                .font(fonts::inter_medium(14.)).color(pal.text_primary));
            if remote {
                ui.add_space(6.);
                heading(ui, "Network & buffer");
                if let Some(m) = meta {
                    if !m.url.host.is_empty() { row(ui, "Source", &m.url.host); }
                    if let Some(part) = &m.archive_info { row(ui, "Archive", part); }
                }
                let size = snap.file_size_bytes.max(meta.map_or(0, |m| m.file_size_bytes));
                row(ui, "File size", &fmt_bytes(size));
                let (used, speed) = transfer_labels(snap);
                row(ui, "Bandwidth used", &used);
                row(ui, "Download speed", &speed);
                if let Some((active, limit)) = snap.zip_connections {
                    row(ui, "Connections", &format!("{active} / {limit}"));
                }
                if let Some(stats) = snap.range_stats {
                    if let Some(mode) = stats.downloader { row(ui, "Downloader", mode.label()); }
                    if stats.media_bytes_per_second > 0 {
                        row(ui, "Media average", &format!("{}/s", fmt_bytes(stats.media_bytes_per_second)));
                    }
                    row(ui, "Contiguous cache", &if stats.ready_bytes == 0 { "0 B".into() } else { fmt_bytes(stats.ready_bytes) });
                    row(ui, "Range retries", &stats.retries.to_string());
                    if stats.cooldown_secs > 0 { row(ui, "Retry wait", &format!("{}s", stats.cooldown_secs)); }
                }
                let (ahead, total, back) = buffer_times(snap);
                row(ui, "Playhead buffer", &if snap.remote_starving && ahead == 0. { "Starving".into() } else { format!("{ahead:.1}s") });
                row(ui, "Total buffer", &format!("{total:.1}s"));
                row(ui, "Back buffer", &format!("{back:.1}s"));
                if !player.download_message.is_empty() { ui.label(&player.download_message); }
            }
            ui.add_space(6.);
            if let Some(stats) = snap.diagnostics.filter(|_| player.vlc_preferences.collect_stats) {
                heading(ui, "Playback statistics");
                if let Some(n) = stats.dropped { row(ui, "Decoder drops", &n.to_string()); }
                if let Some(n) = stats.video_bps { row(ui, "Video bitrate", &format!("{:.1} Mb/s", n / 1e6)); }
                if let Some(n) = stats.audio_bps { row(ui, "Audio bitrate", &format!("{:.0} kb/s", n / 1e3)); }
                if let Some(n) = stats.cache_secs { row(ui, "Decoder buffer", &format!("{n:.1}s")); }
                ui.add_space(6.);
            }
            heading(ui, "Media tracks");
            if snap.video_width > 0 {
                row(ui, "Video", &format!("{} × {} · {:.2} fps", snap.video_width, snap.video_height, snap.video_fps));
                if let Some(codec) = &snap.video_codec { row(ui, "Codec", codec); }
            }
            for track in &snap.tracks {
                let kind = match track.kind.as_str() { "audio" => "Audio", "sub" => "Subtitles", "video" => "Video", other => other };
                row(ui, kind, &label(track));
            }
            if snap.tracks.is_empty() && snap.video_width == 0 { ui.label("Track details unavailable"); }
        });
    if download { c.action_mut().download_clicked = true; }
    close
}

pub(super) fn modal(ctx: &egui::Context, c: &mut PlayerController<'_>, s: &mut VlcState) {
    let Some(dialog) = s.dialog else { return };
    let pal = palette_from_ctx(ctx);
    let token = c.snapshot().token;
    let mut close = false;
    if dialog == Dialog::Customize {
        let screen = ctx.content_rect();
        egui::Area::new(Id::unique("vlc_customize_root"))
            .order(Order::Foreground)
            .fixed_pos(screen.min)
            .show(ctx, |ui| {
                ui.set_min_size(screen.size());
                ui.painter().rect_filled(screen, 0, Color32::from_rgba_unmultiplied(0, 0, 0, 128));
                let card_w = 1048_f32.min((screen.width() - 32.).max(320.));
                let bar_h = if s.custom_controls_draft.iter().any(|k| k == "seek") {
                    54.
                } else {
                    108.
                };
                let avail_h = (screen.height() - bar_h - 32.).max(260.);
                let card_h = avail_h.min(650.);
                let card_rect = Rect::from_center_size(
                    egui::pos2(screen.center().x, screen.top() + 16. + avail_h * 0.5),
                    vec2(card_w, card_h),
                );
                let mut card_ui = ui.new_child(egui::UiBuilder::new().max_rect(card_rect));
                match customize::show(&mut card_ui, &pal.tokens, &mut s.custom_controls_draft, true) {
                    Some(true) => {
                        let draft = s.custom_controls_draft.clone();
                        s.advanced = !draft.is_empty();
                        s.custom_controls = Some(draft.clone());
                        let mut prefs = c.ui_state().vlc_preferences.clone();
                        prefs.custom_controls = Some(draft);
                        c.ui_state_mut().vlc_preferences = prefs.clone();
                        c.action_mut().vlc_settings = Some(prefs);
                        close = true;
                    }
                    Some(false) => close = true,
                    None => {}
                }
            });
        if close {
            s.dialog = None;
        }
        return;
    }
    let width = match dialog {
        Dialog::Preferences => 1048_f32,
        Dialog::Customize => 1048_f32,
        Dialog::Help | Dialog::Welcome => 760_f32,
        Dialog::Network | Dialog::NewPlaylist => 640_f32,
        Dialog::Info => 420_f32,
        _ => 420_f32,
    }
    .min(ctx.content_rect().width() - 40.);

    let modal = egui::Modal::new(Id::unique("vlc_dialog")).frame(if matches!(dialog, Dialog::Customize) {
        egui::Frame::NONE
    } else if dialog == Dialog::Preferences {
        egui::Frame::new()
            .fill(pal.tokens.bg_b1)
            .stroke(Stroke::new(1., pal.tokens.divider_bright))
            .inner_margin(0)
            .corner_radius(12)
    } else {
        egui::Frame::new()
            .fill(pal.panel)
            .stroke(Stroke::new(1., pal.border))
            .inner_margin(if dialog == Dialog::Info { egui::Margin { left: 16, right: 4, top: 8, bottom: 8 } } else { egui::Margin::same(20) })
            .corner_radius(12)
    });
    let modal = if dialog == Dialog::Info {
        modal.area(egui::Area::new(Id::unique("vlc_stats_window")).kind(egui::UiKind::Modal)
            .order(Order::Foreground).pivot(Align2::CENTER_CENTER).default_pos(ctx.content_rect().center())
            .movable(true).constrain(true).fade_in(false))
    } else if dialog == Dialog::Customize {
        modal.area(egui::Modal::default_area(Id::unique("vlc_dialog"))
            .anchor(Align2::CENTER_CENTER, vec2(0., -23.)))
    } else {
        modal.area(egui::Modal::default_area(Id::unique("vlc_dialog")).fade_in(false))
    };
    let response = modal.show(ctx, |ui| {
        bar::theme(ui);
        ui.set_width(width);
        ui.spacing_mut().item_spacing.y = 10.;
        if dialog == Dialog::Preferences {
            let page_id = Id::unique("vlc_prefs_modal_page");
            let global_id = Id::unique("vlc_prefs_modal_global");
            let all_id = Id::unique("vlc_prefs_modal_all");
            let synced_id = Id::unique("vlc_prefs_modal_synced");
            let tk = pal.tokens;
            if let Some(tab) = s.preferences_tab.take() {
                let initial = match tab {
                    0 => settings::SettingsPage::Playback,
                    1 => settings::SettingsPage::Audio,
                    2 => settings::SettingsPage::Video,
                    3 => settings::SettingsPage::Subtitles,
                    _ => settings::SettingsPage::General,
                };
                ctx.data_mut(|d| d.insert_temp(page_id, initial));
            }
            let mut active = ctx
                .data(|d| d.get_temp::<settings::SettingsPage>(page_id))
                .unwrap_or(settings::SettingsPage::General);
            let mut global = ctx
                .data(|d| d.get_temp::<settings::GlobalSettingsState>(global_id))
                .unwrap_or_default();
            let mut all = ctx
                .data(|d| d.get_temp::<settings_pages::AllSettingsLocalState>(all_id))
                .unwrap_or_default();
            let synced = ctx.data(|d| d.get_temp::<bool>(synced_id)).unwrap_or(false);
            if !synced {
                let prefs = &c.ui_state().vlc_preferences;
                // General
                global.theme_idx = match prefs.appearance.as_str() {
                    "light" => 1,
                    "system" => 2,
                    _ => 0,
                };
                global.show_confirm_dialogs = prefs.confirm;
                global.check_updates_auto = prefs.updates;

                // Interface
                all.interface.always_on_top = prefs.top;
                all.interface.show_file_in_title = prefs.show_file_in_title;
                all.interface.start_compact = prefs.start_compact;
                all.interface.show_controls_fullscreen = prefs.show_controls_in_fullscreen;
                // Privacy
                all.privacy.save_recent = prefs.history;
                all.privacy.remember_pos = prefs.progress;
                all.privacy.fetch_metadata = prefs.metadata;
                // Controls
                all.controls.skip_short = prefs.skip.to_string();
                // Playback
                all.playback.autoplay_on_open = prefs.autoplay;
                all.playback.show_thumb_scrub = prefs.preview;
                all.audio.audio_delay = c.ui_state().audio_delay_secs.to_string();
                // Subtitles
                all.subtitles.enable_subs = prefs.subtitles;
                all.subtitles.font = prefs.sub_font.clone();
                ctx.data_mut(|d| d.insert_temp(synced_id, true));
            }
            global.collect_stats = c.ui_state().vlc_preferences.collect_stats;
            global.language.clone_from(&c.ui_state().vlc_preferences.interface_language);
            all.extensions.load_on_startup = c.ui_state().vlc_preferences.load_addons;
            global.log.clone_from(&c.ui_state().vlc_preferences.log);
            let query = global.search.trim().to_lowercase();
            // Header band (matching SettingsDialog.qml bgB2 header)
            let (hdr, _) = ui.allocate_exact_size(vec2(width, 60.), Sense::hover());
            ui.painter().rect_filled(hdr, egui::CornerRadius { nw: 12, ne: 12, sw: 0, se: 0 }, tk.bg_b2);
            ui.painter().hline(hdr.x_range(), hdr.bottom(), Stroke::new(1., tk.divider_dim));
            let hdr_title = if query.is_empty() { active.title() } else { "Search Results" };
            ui.painter().text(
                egui::pos2(hdr.left() + 24., hdr.center().y),
                Align2::LEFT_CENTER,
                hdr_title,
                fonts::inter_medium(16.),
                tk.fg_1,
            );
            let close_r = Rect::from_center_size(egui::pos2(hdr.right() - 28., hdr.center().y), vec2(28., 28.));
            let close_resp = ui.interact(close_r, Id::unique("vlc_prefs_close"), Sense::click());
            if close_resp.hovered() {
                ui.painter().rect_filled(close_r, 4, tk.bg_a1);
            }
            icons::draw_svg_icon(ui.painter(), close_r.center(), 16., if close_resp.hovered() { tk.fg_1 } else { tk.fg_a2 }, "close");
            if close_resp.on_hover_cursor(CursorIcon::PointingHand).on_hover_text("Close").clicked() {
                ctx.data_mut(|d| d.remove::<bool>(synced_id));
                close = true;
            }
            let search_r = Rect::from_min_size(
                egui::pos2(hdr.right() - 292., hdr.center().y - 16.),
                vec2(240., 32.),
            );
            crate::search_overlay::vlc_input(
                ui,
                search_r,
                Id::unique("vlc_prefs_search"),
                &mut global.search,
                "Search settings…",
            );

            let total_h = (ctx.content_rect().height() - 168.).clamp(420., 620.);
            let body_h = total_h;
            let st = c.ui_state();
            let mut picture = valor_core::settings::PictureSettings {
                lighting: st.picture_lighting, contrast: st.picture_contrast,
                shadows: st.picture_shadows,
                hue: st.picture_hue, vibrance: st.picture_vibrance, ..Default::default()
            };
            let mut effects = st.audio_effects.clone();
            all.seed_effects(&effects, &picture);
            all.playback.seek_precisely = st.vlc_preferences.precise_seek;
            all.seed_input(st.vlc_preferences.input);
            all.controls.seed_remote(st.vlc_preferences.remote);
            all.seed_source(st.vlc_preferences.source);
            all.performance.seed_codecs(&st.vlc_preferences.decoder, st.vlc_preferences.cast_encoder);
            all.seed_capture(&st.vlc_preferences.capture);
            all.video.seed_layout(st.vlc_preferences.video_layout);
            all.subtitles.seed_folders(&st.vlc_preferences.sub_folders);
            all.network.seed_proxy(&st.vlc_preferences.http_proxy);
            all.network.cipher_idx = usize::from(st.vlc_preferences.strict_tls);
            all.subtitles.seed_mono(&st.vlc_preferences.mono_font);
            all.playback.seed_disc(&st.vlc_preferences.disc_path);
            all.playback.timeshift_folder.clone_from(&st.vlc_preferences.timeshift_folder);
            all.interface.skin.clone_from(&st.vlc_preferences.skin);
            all.interface.seed_window(st.vlc_preferences.window);
            all.performance.seed_priority(st.vlc_preferences.window);
            all.seed_visualizer(st.vlc_preferences.window);
            all.library.open = st.vlc_preferences.media_open;
            all.recording.seed_cast(st.vlc_preferences.cast_output);
            all.privacy.exclude_pattern.clone_from(&st.vlc_preferences.history_exclusions);
            all.subtitles.delay_secs = st.sub_delay_secs;
            all.subtitles.seed_style(st.vlc_preferences.sub_style, &st.vlc_preferences.sub_backdrop);
            all.video.seed_ratios(&st.vlc_preferences.framing, &st.view_aspect, &st.view_crop);
            let (crop, aspect) = (all.video.crop_idx, all.video.aspect_idx);
            let delay = all.audio.audio_delay.clone();
            let skip = all.controls.skip_short.clone();
            ui.allocate_ui_with_layout(
                vec2(width, body_h),
                egui::Layout::left_to_right(egui::Align::Min),
                |ui| {
                ui.set_min_height(body_h);
                ui.set_max_height(body_h);
                ui.spacing_mut().item_spacing.x = 0.;
                // Left category rail (Global + Player settings clearly separated)
                ui.allocate_ui_with_layout(
                    vec2(204., body_h),
                    egui::Layout::top_down(egui::Align::LEFT),
                    |ui| {
                        ui.add_space(10.);
                        egui::ScrollArea::vertical()
                            .id_salt("vlc_prefs_nav")
                            .max_height(body_h - 16.)
                            .show(ui, |ui| {
                                ui.add_space(2.);
                                for (idx, page) in settings::SettingsPage::ALL.into_iter().enumerate() {
                                    if idx == 4 {
                                        ui.add_space(8.);
                                        ui.painter().hline(
                                            (ui.cursor().left() + 12.)..=(ui.cursor().left() + 188.),
                                            ui.cursor().top(),
                                            Stroke::new(1., tk.divider_dim),
                                        );
                                        ui.add_space(8.);
                                        ui.horizontal(|ui| {
                                            ui.add_space(12.);
                                            ui.label(RichText::new("PLAYER SETTINGS").font(fonts::inter_medium(10.5)).color(tk.fg_a3));
                                        });
                                        ui.add_space(4.);
                                    }
                                    let sel = query.is_empty() && active == page;
                                    ui.horizontal(|ui| {
                                        ui.add_space(8.);
                                        if components::setting_category(
                                            ui,
                                            &tk,
                                            188.,
                                            page.icon(),
                                            page.icon_active(),
                                            page.label(),
                                            sel,
                                        )
                                        .clicked()
                                        {
                                            active = page;
                                            global.search.clear();
                                        }
                                    });
                                }
                            });
                    },
                );
                let div_x = ui.cursor().left();
                ui.painter().vline(div_x, ui.cursor().top()..=(ui.cursor().top() + body_h), Stroke::new(1., tk.divider_dim));
                ui.allocate_ui_with_layout(
                    vec2((width - 208.).max(260.), body_h),
                    egui::Layout::top_down(egui::Align::LEFT),
                    |ui| {
                        egui::ScrollArea::vertical()
                            .id_salt("vlc_prefs_body")
                            .max_height(body_h)
                            .show(ui, |ui| {
                                ui.add_space(12.);
                                ui.horizontal(|ui| {
                                    ui.add_space(20.);
                                    ui.vertical(|ui| {
                                        ui.set_width((width - 248.).max(220.));
                                        if !query.is_empty() {
                                            let matches: Vec<_> = settings::SettingsPage::ALL
                                                .into_iter()
                                                .filter(|p| {
                                                    p.label().to_lowercase().contains(&query)
                                                        || p.title().to_lowercase().contains(&query)
                                                })
                                                .collect();
                                            let rows: Vec<_> = super::catalog::ROWS.iter().filter_map(|&( _, page, label, key)| {
                                                let p = page?;
                                                super::catalog::matches(&query, p.title(), label, key).then_some((p, label))
                                            }).collect();
                                            if matches.is_empty() && rows.is_empty() {
                                                ui.label(RichText::new("No matching settings.").color(tk.fg_a3));
                                            }
                                            for (p, label) in rows {
                                                if components::button(ui, &tk, ui.available_width().min(360.), Some(p.icon()), &super::languages::label(label), false).clicked() {
                                                    active = p;
                                                    super::catalog::jump(ui, label);
                                                    global.search.clear();
                                                }
                                                ui.add_space(6.);
                                            }
                                            for p in matches {
                                                if components::button(ui, &tk, ui.available_width().min(360.), Some(p.icon()), p.title(), false).clicked() {
                                                    active = p;
                                                    global.search.clear();
                                                }
                                                ui.add_space(6.);
                                            }
                                        } else {
                                            settings::render_settings_page(
                                                ui,
                                                &tk,
                                                active,
                                                &mut global,
                                                &mut all,
                                            );
                                        }
                                    });
                                });
                                ui.add_space(16.);
                            });
                    },
                );
            });
            let token = c.snapshot().token;
            all.save_effects(&mut effects, &mut picture);
            let dragging = ctx.input(|i| i.pointer.primary_down());
            let send_id = Id::unique("vlc_prefs_audio_fx_last_send");
            let pending_id = Id::unique("vlc_prefs_audio_fx_pending");
            let changed_fx = effects != c.ui_state().audio_effects;
            if changed_fx {
                c.ui_state_mut().audio_effects = effects.clone();
                ctx.data_mut(|d| d.insert_temp(pending_id, true));
            }
            if ctx.data(|d| d.get_temp::<bool>(pending_id)).unwrap_or(false) {
                let now = ctx.input(|i| i.time);
                let last = ctx.data(|d| d.get_temp::<f64>(send_id)).unwrap_or(-1.0);
                if !dragging || now - last >= 0.12 {
                    ctx.data_mut(|d| {
                        d.insert_temp(send_id, now);
                        d.insert_temp(pending_id, false);
                    });
                    c.raw_command(Cmd::SetAudioEffects { token, effects });
                } else {
                    ctx.request_repaint_after(std::time::Duration::from_millis(120));
                }
            }
            if picture.enabled {
                let st = c.ui_state();
                let pic_changed = !st.picture_enabled
                    || st.picture_lighting != picture.lighting
                    || st.picture_shadows != picture.shadows
                    || st.picture_contrast != picture.contrast
                    || st.picture_hue != picture.hue
                    || st.picture_vibrance != picture.vibrance;
                if pic_changed {
                    let st = c.ui_state_mut();
                    st.picture_enabled = true;
                    st.picture_lighting = picture.lighting;
                    st.picture_shadows = picture.shadows;
                    st.picture_contrast = picture.contrast;
                    st.picture_hue = picture.hue;
                    st.picture_vibrance = picture.vibrance;
                    c.raw_command(c.ui_state().picture_controls_command(c.snapshot(), true));
                }
            }
            if crop != all.video.crop_idx {
                let crop = all.video.ratio(true);
                c.ui_state_mut().view_crop = crop.clone();
                c.raw_command(Cmd::SetCrop { token, crop });
                view(c);
            }
            if aspect != all.video.aspect_idx {
                c.ui_state_mut().view_aspect = all.video.ratio(false);
                view(c);
            }
            if all.subtitles.delay_secs != c.ui_state().sub_delay_secs {
                let secs = all.subtitles.delay_secs.clamp(-5., 5.);
                c.ui_state_mut().sub_delay_secs = secs;
                c.raw_command(Cmd::SetSubDelay { token, secs });
            }
            let mut prefs = c.ui_state().vlc_preferences.clone();
            if delay != all.audio.audio_delay {
                if let Some(secs) = all.audio.audio_delay.trim().parse::<f64>().ok().filter(|n| (-10. ..=10.).contains(n)) {
                    prefs.audio_delay = secs;
                    c.ui_state_mut().audio_delay_secs = secs;
                    c.raw_command(Cmd::SetAudioDelay { token, secs });
                }
            }
            prefs.precise_seek = all.playback.seek_precisely;
            if active == settings::SettingsPage::Subtitles {
                all.subtitles.save_style(&mut prefs.sub_style, &mut prefs.sub_backdrop);
            }
            all.save_input(&mut prefs.input);
            if active == settings::SettingsPage::Controls {
                all.controls.save_remote(&mut prefs.remote);
            }
            all.save_source(&mut prefs.source);
            if active == settings::SettingsPage::Performance {
                all.performance.save_decoder(&mut prefs.decoder);
                prefs.cast_encoder = all.performance.encoder_idx;
            }
            all.save_capture(&mut prefs.capture);
            all.video.save_ratios(&mut prefs.framing, false);
            let old_zoom = prefs.video_layout.zoom_mode;
            all.video.save_layout(&mut prefs.video_layout);
            if old_zoom != prefs.video_layout.zoom_mode {
                c.ui_state_mut().view_zoom = 0.;
                c.ui_state_mut().view_panscan = if prefs.video_layout.zoom_mode == 1 { 1. } else { 0. };
                view(c);
            }
            all.subtitles.save_folders(&mut prefs.sub_folders);
            all.network.save_proxy(&mut prefs.http_proxy);
            prefs.strict_tls = all.network.cipher_idx == 1;
            all.subtitles.save_mono(&mut prefs.mono_font);
            all.playback.save_disc(&mut prefs.disc_path);
            prefs.timeshift_folder.clone_from(&all.playback.timeshift_folder);
            prefs.skin.enabled = all.interface.skin.enabled;
            all.interface.save_window(&mut prefs.window);
            all.performance.save_priority(&mut prefs.window);
            all.save_visualizer(&mut prefs.window);
            prefs.media_open = all.library.open;
            all.recording.save_cast(&mut prefs.cast_output);
            prefs.history_exclusions.clone_from(&all.privacy.exclude_pattern);
            prefs.collect_stats = global.collect_stats;
            prefs.interface_language.clone_from(&global.language);
            prefs.load_addons = all.extensions.load_on_startup;
            prefs.log.clone_from(&global.log);
            if all.controls.reset_shortcuts { prefs.shortcuts.clear(); }
            if skip != all.controls.skip_short {
                if let Ok(secs @ 1..=3600) = all.controls.skip_short.trim().trim_end_matches('s').trim().parse::<u32>() {
                    prefs.skip = secs;
                }
            }
            if prefs != c.ui_state().vlc_preferences {
                c.ui_state_mut().vlc_preferences = prefs.clone();
                c.action_mut().vlc_settings = Some(prefs);
            }
            // Footer bar
            let (ftr, _) = ui.allocate_exact_size(vec2(width, 52.), Sense::hover());
            ui.painter().hline(ftr.x_range(), ftr.top(), Stroke::new(1., tk.divider_dim));
            let full_r = Rect::from_min_size(egui::pos2(ftr.left() + 20., ftr.center().y - 16.), vec2(160., 32.));
            let mut full_ui = ui.new_child(egui::UiBuilder::new().max_rect(full_r));
            if components::button(&mut full_ui, &tk, 160., None, "Open full settings", false).clicked()
                || settings::reset_requested(ctx, false)
            {
                c.action_mut().vlc_open_settings = Some(7);
                ctx.data_mut(|d| d.remove::<bool>(synced_id));
                close = true;
            }
            let done_r = Rect::from_min_size(egui::pos2(ftr.right() - 108., ftr.center().y - 16.), vec2(88., 32.));
            let mut done_ui = ui.new_child(egui::UiBuilder::new().max_rect(done_r));
            if components::button(&mut done_ui, &tk, 88., None, "Done", true).clicked() {
                ctx.data_mut(|d| d.remove::<bool>(synced_id));
                close = true;
            }
            ctx.data_mut(|d| {
                d.insert_temp(page_id, active);
                d.insert_temp(global_id, global);
                d.insert_temp(all_id, all);
            });
            return;
        }
        match dialog {
            Dialog::Network => {
                let enqueue_mode = s.network_enqueue;
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(if enqueue_mode {
                            "Add Remote Media to Queue"
                        } else {
                            "Open Network Stream"
                        })
                        .size(16.)
                        .strong(),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if panels::close_icon_button(ui, &pal) {
                            s.network_enqueue = false;
                            close = true;
                        }
                    });
                });
                ui.separator();
                ui.label(RichText::new("Network URL").strong());
                ui.label(
                    RichText::new(if enqueue_mode {
                        "Enter one or more links to append to the queue."
                    } else {
                        "You can enter one or more links to load."
                    })
                    .size(12.)
                    .color(pal.text_secondary),
                );
                ui.add(
                    egui::TextEdit::multiline(&mut s.url)
                        .hint_text("e.g., https://www.example.com/stream.avi")
                        .desired_rows(4)
                        .desired_width(f32::INFINITY),
                );
                ui.separator();
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Playlist Name").strong());
                    ui.label(RichText::new("(optional)").color(pal.text_muted));
                });
                ui.add(
                    egui::TextEdit::singleline(&mut s.network_playlist_name)
                        .hint_text("e.g., Favorite TV Channels")
                        .desired_width(f32::INFINITY),
                );
                ui.add_space(6.);
                let urls: Vec<String> = s
                    .url
                    .lines()
                    .map(str::trim)
                    .filter(|l| valor_player::is_network_source(std::path::Path::new(l)))
                    .map(str::to_owned)
                    .collect();
                let valid = !urls.is_empty();
                let action_label = if enqueue_mode { "Add to Queue" } else { "Play" };
                ui.horizontal(|ui| {
                    if ui.button("Cancel").clicked() {
                        s.network_enqueue = false;
                        close = true;
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if panels::accent_button(ui, &pal, action_label, valid) {
                            if !s.network_playlist_name.trim().is_empty() {
                                c.action_mut().vlc_playlist = Some((
                                    s.network_playlist_name.trim().to_owned(),
                                    urls.clone(),
                                ));
                            }
                            if enqueue_mode {
                                let count = urls.len();
                                let paths: Vec<std::path::PathBuf> =
                                    urls.into_iter().map(std::path::PathBuf::from).collect();
                                c.raw_command(valor_player::PlayerCommand::Enqueue {
                                    token: c.snapshot().token,
                                    paths,
                                });
                                s.osd_push(if count == 1 {
                                    "Queued 1 item".to_owned()
                                } else {
                                    format!("Queued {count} items")
                                });
                            } else {
                                c.action_mut().vlc_url = Some(urls[0].clone());
                            }
                            s.network_enqueue = false;
                            close = true;
                        }
                    });
                });
                return;
            }
            Dialog::NewPlaylist => {
                ui.horizontal(|ui| {
                    ui.label(RichText::new("New Playlist").size(16.).strong());
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if panels::close_icon_button(ui, &pal) {
                            close = true;
                        }
                    });
                });
                ui.separator();
                ui.label(RichText::new("Playlist Details").strong());
                ui.label(
                    RichText::new("The playlist will be saved and displayed with this title.")
                        .size(12.)
                        .color(pal.text_secondary),
                );
                let name = s.new_playlist.get_or_insert_with(String::new);
                ui.add(
                    egui::TextEdit::singleline(name)
                        .hint_text("e.g., Favorite Videos")
                        .desired_width(f32::INFINITY),
                );
                ui.separator();
                ui.label(RichText::new("Select Files").strong());
                ui.label(
                    RichText::new("Choose library items or queue items to include.")
                        .size(12.)
                        .color(pal.text_secondary),
                );
                egui::ScrollArea::vertical().max_height(180.).show(ui, |ui| {
                    for entry in c.ui_state().vlc_library.files.iter().take(30) {
                        let p = entry.path.display().to_string();
                        let mut selected = s.new_playlist_files.contains(&p);
                        if ui.checkbox(&mut selected, &entry.title).changed() {
                            if selected {
                                s.new_playlist_files.push(p);
                            } else {
                                s.new_playlist_files.retain(|x| x != &p);
                            }
                        }
                    }
                    if c.ui_state().vlc_library.files.is_empty() {
                        ui.weak("Create an empty playlist or add files later from the library.");
                    }
                });
                let trimmed = s.new_playlist.as_deref().unwrap_or("").trim().to_owned();
                ui.horizontal(|ui| {
                    if ui.button("Cancel").clicked() {
                        s.new_playlist = None;
                        s.new_playlist_files.clear();
                        close = true;
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if panels::accent_button(ui, &pal, "Save", !trimmed.is_empty()) {
                            c.action_mut().vlc_playlist =
                                Some((trimmed, std::mem::take(&mut s.new_playlist_files)));
                            s.new_playlist = None;
                            close = true;
                        }
                    });
                });
                return;
            }
            Dialog::Customize => {
                match customize::show(ui,&pal.tokens,&mut s.custom_controls_draft,true) {
                    Some(true)=>{
                        let draft=s.custom_controls_draft.clone();
                        s.advanced=!draft.is_empty();
                        s.custom_controls=Some(draft.clone());
                        let mut prefs=c.ui_state().vlc_preferences.clone();
                        prefs.custom_controls=Some(draft);
                        c.ui_state_mut().vlc_preferences=prefs.clone();
                        c.action_mut().vlc_settings=Some(prefs);
                        close=true;
                    }
                    Some(false)=>close=true,
                    None=>{}
                }
                return;
            }
            Dialog::Help => {
                let editor = s.shortcut_editor.get_or_insert_with(||shortcuts::Editor::new(&c.ui_state().vlc_preferences.shortcuts));
                if let Some(save)=editor.show(ui,&pal) {
                    if save {
                        c.ui_state_mut().vlc_preferences.shortcuts=editor.bindings.clone();
                        c.action_mut().vlc_settings=Some(c.ui_state().vlc_preferences.clone());
                    }
                    close=true;
                }
                return;
            }
            Dialog::Welcome => {
                welcome_modal(ui, c, s, &pal, &mut close);
                return;
            }
            Dialog::Sync => {
                ui.heading("Track synchronization");
                for (label, value) in ["Audio delay", "Subtitle delay"]
                    .into_iter()
                    .zip(&mut s.delays)
                {
                    ui.horizontal(|ui| {
                        ui.label(label);
                        ui.add(
                            egui::DragValue::new(value)
                                .speed(0.05)
                                .range(-60.0..=60.)
                                .fixed_decimals(2)
                                .suffix(" s"),
                        );
                    });
                }
                ui.horizontal(|ui| {
                    if ui.button("Reset").clicked() {
                        s.delays = [0.; 2];
                    }
                    if ui.button("Apply").clicked() {
                        c.ui_state_mut().audio_delay_secs = s.delays[0];
                        c.ui_state_mut().sub_delay_secs = s.delays[1];
                        c.raw_command(Cmd::SetAudioDelay {
                            token,
                            secs: s.delays[0],
                        });
                        c.raw_command(Cmd::SetSubDelay {
                            token,
                            secs: s.delays[1],
                        });
                        close = true;
                    }
                });
            }
            Dialog::Time => {
                ui.heading("Go to time");
                ui.label(fmt_time(s.destination));
                ui.add(
                    egui::DragValue::new(&mut s.destination)
                        .range(0.0..=c.duration.max(0.))
                        .suffix(" seconds"),
                );
                if ui.button("Go").clicked() {
                    c.seek(s.destination);
                    close = true;
                }
            }
            Dialog::About => {
                ui.vertical_centered(|ui| {
                    let (cr, _) = ui.allocate_exact_size(vec2(56., 56.), Sense::hover());
                    crate::shell::vlc::app_icon_sized(ui, cr.center(), 48.);
                    ui.add_space(6.);
                    ui.heading("Valor");
                    ui.label(format!("Version {}", env!("CARGO_PKG_VERSION")));
                    ui.label(RichText::new("Playback powered by mpv").color(pal.text_secondary));
                });
            }
            Dialog::Info => { close = media_information(ui, c, &pal); return; }
            Dialog::Messages => {
                ui.heading("Playback status");
                ui.label(format!(
                    "{:?}   ·   {}",
                    c.snapshot().state,
                    fmt_time(c.current_time)
                ));
                if let Some(error) = c.error() {
                    ui.label(error);
                }
                if let Some((text, _)) = &s.osd {
                    ui.label(text);
                }
            }
            Dialog::Preferences => unreachable!(),
            Dialog::Bookmarks => {
                ui.heading("Bookmarks");
                if let Some(fp) = c.ui_state().bookmark_fingerprint.clone() {
                    if ui.button("Bookmark current time").clicked() {
                        let now = chrono::Utc::now();
                        let bm = valor_core::models::Bookmark {
                            id: format!("vlc-{}", now.timestamp_micros()),
                            fingerprint: fp,
                            title: fmt_time(c.current_time),
                            start_secs: c.current_time,
                            end_secs: None,
                            category: "bookmark".into(),
                            created_at: now,
                        };
                        c.ui_state_mut().bookmarks.push(bm.clone());
                        c.action_mut().bookmarks_added.push(bm);
                    }
                }
                egui::ScrollArea::vertical()
                    .max_height(225.)
                    .show(ui, |ui| {
                        for bm in c.ui_state().bookmarks.clone() {
                            ui.horizontal(|ui| {
                                if ui
                                    .button(format!("{}   {}", fmt_time(bm.start_secs), bm.title))
                                    .clicked()
                                {
                                    c.seek(bm.start_secs);
                                    close = true;
                                }
                                if ui.button("Remove").clicked() {
                                    c.ui_state_mut().bookmarks.retain(|b| b.id != bm.id);
                                    c.action_mut().bookmarks_deleted.push(bm.id);
                                }
                            });
                        }
                    });
            }
        }
        ui.add_space(10.);
        ui.horizontal(|ui| {
            let label = if matches!(dialog, Dialog::Sync | Dialog::Time) {
                "Cancel"
            } else {
                "Close"
            };
            let btn_w = 88.;
            let lead = ((ui.available_width() - btn_w) * 0.5).max(0.);
            ui.add_space(lead);
            if components::button(ui, &pal.tokens, btn_w, None, label, false).clicked() {
                close = true;
            }
        });
    });
    if close || response.should_close() {
        s.shortcut_editor=None;
        s.dialog = None;
    }
}

/// 3-step Welcome onboarding modal matching Figma pages 15–25.
fn welcome_modal(
    ui: &mut Ui,
    c: &mut PlayerController<'_>,
    s: &mut VlcState,
    pal: &VlcPalette,
    close: &mut bool,
) {
    match s.welcome_step {
        0 => {
            ui.vertical_centered(|ui| {
                ui.add_space(12.);
                let (cr, _) = ui.allocate_exact_size(vec2(64., 64.), Sense::hover());
                draw_vlc_icon(ui.painter(), cr.center(), 54., 1., pal.accent, VlcIcon::VlcLogo);
                ui.add_space(8.);
                ui.label(RichText::new("Welcome to VLC!").size(22.).strong());
                ui.add_space(6.);
                ui.label(
                    RichText::new("A modern, customizable media player experience with library browsing, effects, subtitles, and playback controls.")
                        .size(13.)
                        .color(pal.text_secondary),
                );
                ui.add_space(16.);
                ui.label("Choose a Media Folder to get started with");
                ui.horizontal(|ui| {
                    if ui.button("Add Media Folder…").clicked() {
                        c.action_mut().vlc_action = Some(ShellAction::AddFolderPicker);
                    }
                });
            });
            ui.add_space(18.);
            ui.horizontal(|ui| {
                if ui.button("Close").clicked() {
                    *close = true;
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if panels::accent_button(ui, pal, "Next", true) {
                        s.welcome_step = 1;
                    }
                });
            });
        }
        1 => {
            ui.vertical_centered(|ui| {
                ui.add_space(8.);
                ui.label(
                    RichText::new("Select your preferred theme and color.")
                        .size(18.)
                        .strong(),
                );
                ui.add_space(16.);
                let mut prefs = c.ui_state().vlc_preferences.clone();
                let before = prefs.clone();
                ui.horizontal(|ui| {
                    ui.add_space((ui.available_width() - 320.).max(0.) * 0.5);
                    for (label, val, top_col, bot_col) in [
                        ("Light", "light", Color32::from_gray(205), Color32::from_gray(205)),
                        ("Dark", "dark", Color32::from_gray(38), Color32::from_gray(38)),
                        ("System", "system", Color32::from_gray(195), Color32::from_gray(38)),
                    ] {
                        let active = prefs.appearance.eq_ignore_ascii_case(val);
                        ui.vertical(|ui| {
                            let (card_r, resp) =
                                ui.allocate_exact_size(vec2(92., 84.), Sense::click());
                            ui.painter().rect_filled(card_r.shrink(5.), 10, bot_col);
                            if val == "system" {
                                let pts = vec![
                                    card_r.shrink(5.).left_top(),
                                    card_r.shrink(5.).right_top(),
                                    card_r.shrink(5.).right_bottom(),
                                ];
                                ui.painter().add(egui::Shape::convex_polygon(
                                    pts,
                                    top_col,
                                    Stroke::NONE,
                                ));
                            }
                            if active {
                                ui.painter().rect_stroke(
                                    card_r,
                                    14,
                                    Stroke::new(2.5, pal.accent),
                                    StrokeKind::Inside,
                                );
                            }
                            if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                                prefs.appearance = val.into();
                            }
                            ui.label(label);
                        });
                    }
                });
                ui.add_space(14.);
                panels::accent_swatch_row(ui, pal, &mut prefs.accent);
                if prefs != before {
                    c.ui_state_mut().vlc_preferences = prefs.clone();
                    c.action_mut().vlc_settings = Some(prefs);
                }
            });
            ui.add_space(14.);
            ui.horizontal(|ui| {
                if ui.button("Back").clicked() {
                    s.welcome_step = 0;
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if panels::accent_button(ui, pal, "Next", true) {
                        s.welcome_step = 2;
                    }
                });
            });
        }
        _ => {
            ui.vertical_centered(|ui| {
                ui.add_space(8.);
                ui.label(
                    RichText::new("Learn the basic keyboard shortcuts.")
                        .size(18.)
                        .strong(),
                );
            });
            ui.add_space(12.);
            for (left_k, left_v, right_k, right_v) in [
                ("Play / Pause", "Space", "Toggle Fullscreen", "F"),
                ("Seek Backward / Forward", "← / →", "Volume", "↑ / ↓"),
                ("Previous / Next Item", "P / N", "Show / Hide Queue", "L"),
                ("Effects & Filters", "E", "Viewing Options", "V"),
            ] {
                ui.horizontal(|ui| {
                    ui.allocate_ui(vec2(ui.available_width() * 0.48, 28.), |ui| {
                        ui.label(left_k);
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.monospace(left_v);
                        });
                    });
                    ui.add_space(16.);
                    ui.allocate_ui(vec2(ui.available_width(), 28.), |ui| {
                        ui.label(right_k);
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.monospace(right_v);
                        });
                    });
                });
            }
            ui.add_space(14.);
            ui.horizontal(|ui| {
                if ui.button("Back").clicked() {
                    s.welcome_step = 1;
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if panels::accent_button(ui, pal, "Finish", true) {
                        *close = true;
                    }
                });
            });
        }
    }
}
