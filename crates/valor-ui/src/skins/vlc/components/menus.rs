use egui::{vec2, CornerRadius, Sense, Stroke, Ui};

use super::super::tokens::VlcThemeTokens;
use super::{option_row, OptionRight, OptionState};

/// Entry inside a Figma floating menu.
#[derive(Debug, Clone, Copy)]
pub enum MenuEntry<'a> {
    Item {
        icon: Option<&'a str>,
        label: &'a str,
        right: OptionRight<'a>,
        state: OptionState,
    },
    Divider,
}

impl<'a> MenuEntry<'a> {
    pub const fn item(icon: &'a str, label: &'a str) -> Self {
        Self::Item {
            icon: Some(icon),
            label,
            right: OptionRight::None,
            state: OptionState::Default,
        }
    }

    pub const fn check_item(icon: Option<&'a str>, label: &'a str, selected: bool) -> Self {
        Self::Item {
            icon,
            label,
            right: OptionRight::Check,
            state: if selected {
                OptionState::Selected
            } else {
                OptionState::Default
            },
        }
    }

    pub const fn shortcut(icon: &'a str, label: &'a str, key: &'a str) -> Self {
        Self::Item {
            icon: Some(icon),
            label,
            right: OptionRight::Text(key),
            state: OptionState::Default,
        }
    }

    pub const fn submenu(icon: &'a str, label: &'a str) -> Self {
        Self::Item {
            icon: Some(icon),
            label,
            right: OptionRight::Icon("icons/chevron-right.svg"),
            state: OptionState::Default,
        }
    }
}

/// Render a floating menu container matching `Dark/BG/A3 Transparent`, r10, pad 4.
/// Returns the clicked item index (counting `MenuEntry::Item` entries only).
pub fn menu_panel(
    ui: &mut Ui,
    tk: &VlcThemeTokens,
    width: f32,
    entries: &[MenuEntry<'_>],
) -> Option<usize> {
    let mut clicked = None;
    let mut item_idx = 0usize;
    egui::Frame::new()
        .fill(tk.bg_a3_transparent)
        .corner_radius(CornerRadius::same(10))
        .inner_margin(egui::Margin::same(4))
        .show(ui, |ui| {
            let inner_w = width - 8.0;
            ui.set_width(inner_w);
            ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
            for entry in entries {
                match *entry {
                    MenuEntry::Divider => {
                        let (r, _) = ui.allocate_exact_size(vec2(inner_w, 1.0), Sense::hover());
                        ui.painter()
                            .hline(r.x_range(), r.center().y, Stroke::new(1.0, tk.divider_dim));
                    }
                    MenuEntry::Item {
                        icon,
                        label,
                        right,
                        state,
                    } => {
                        let idx = item_idx;
                        item_idx += 1;
                        let resp = option_row(
                            ui,
                            tk,
                            inner_w,
                            48.0,
                            icon,
                            true,
                            label,
                            None,
                            right,
                            state,
                            None,
                            6,
                        );
                        if resp.clicked() {
                            clicked = Some(idx);
                        }
                    }
                }
            }
        });
    clicked
}

/// Exact `View Options` menu (`design/screens/view-options.txt`: 265×104).
pub fn view_options_menu(ui: &mut Ui, tk: &VlcThemeTokens, list_view: bool) -> Option<usize> {
    let entries = [
        MenuEntry::check_item(Some("icons/grid.svg"), "Grid View", !list_view),
        MenuEntry::check_item(Some("icons/list.svg"), "List View", list_view),
    ];
    menu_panel(ui, tk, 265.0, &entries)
}

/// Exact `Sorting Options` menu (`design/screens/sorting-options.txt`: 265×776).
pub const SORTING_OPTIONS: [&str; 16] = [
    "Unwatched First",
    "Watched First",
    "Newest First",
    "Oldest First",
    "Title A-Z",
    "Title Z-A",
    "Artist A-Z",
    "Artist Z-A",
    "Album A-Z",
    "Album Z-A",
    "Track Number Ascending",
    "Track Number Descending",
    "URI Ascending",
    "URI Descending",
    "Disc Number Ascending",
    "Disc Number Descending",
];

pub fn sorting_options_menu(ui: &mut Ui, tk: &VlcThemeTokens, selected: usize) -> Option<usize> {
    let entries: Vec<MenuEntry<'_>> = SORTING_OPTIONS
        .iter()
        .enumerate()
        .map(|(i, lbl)| MenuEntry::check_item(None, lbl, i == selected))
        .collect();
    menu_panel(ui, tk, 265.0, &entries)
}

/// Exact `folder context menu` (`design/screens/folder-context-menu.txt`: 265×296).
pub fn folder_context_menu(ui: &mut Ui, tk: &VlcThemeTokens) -> Option<usize> {
    const ITEMS: [MenuEntry<'static>; 6] = [
        MenuEntry::item("icons/add.svg", "Add File"),
        MenuEntry::item("icons/new-folder-two-tone.svg", "Add Folder"),
        MenuEntry::item("icons/subtitles-two-tone.svg", "Edit Subtitle Tracks"),
        MenuEntry::item("icons/audio-two-tone.svg", "Edit Audio Tracks"),
        MenuEntry::item("icons/refresh-two-tone.svg", "Resync"),
        MenuEntry::item("icons/info-two-tone.svg", "Info"),
    ];
    menu_panel(ui, tk, 265.0, &ITEMS)
}

/// Exact `file context menu` (`design/screens/file-context-menu.txt`: 265×584).
pub fn file_context_menu(ui: &mut Ui, tk: &VlcThemeTokens) -> Option<usize> {
    const ITEMS: [MenuEntry<'static>; 12] = [
        MenuEntry::item("icons/playback-two-tone.svg", "Play"),
        MenuEntry::item("icons/check-selected-two-tone.svg", "Mark as Watched"),
        MenuEntry::item("icons/favorite-two-tone.svg", "Favorite"),
        MenuEntry::item("icons/streaming-two-tone.svg", "Stream"),
        MenuEntry::item("icons/swap-two-tone.svg", "Convert"),
        MenuEntry::item("icons/queue-two-tone.svg", "Add to Queue"),
        MenuEntry::item("icons/playlist-two-tone.svg", "Add to Playlist"),
        MenuEntry::item("icons/folder-two-tone.svg", "Show in File Explorer"),
        MenuEntry::item("icons/arrow-right-two-tone.svg", "Go to Source"),
        MenuEntry::item("icons/subtitles-two-tone.svg", "Add Subtitle Tracks"),
        MenuEntry::item("icons/audio-two-tone.svg", "Add Audio Tracks"),
        MenuEntry::item("icons/info-two-tone.svg", "Properties & Metadata"),
    ];
    menu_panel(ui, tk, 265.0, &ITEMS)
}

/// Exact `playlist context menu` (`design/screens/playlist-context-menu.txt`: 265×392).
pub fn playlist_context_menu(ui: &mut Ui, tk: &VlcThemeTokens) -> Option<usize> {
    const ITEMS: [MenuEntry<'static>; 8] = [
        MenuEntry::item("icons/playback-two-tone.svg", "Play"),
        MenuEntry::item("icons/favorite-two-tone.svg", "Favorite"),
        MenuEntry::item("icons/shuffle-right-two-tone.svg", "Shuffle"),
        MenuEntry::item("icons/save-two-tone.svg", "Export Playlist"),
        MenuEntry::item("icons/queue-two-tone.svg", "Add to Queue"),
        MenuEntry::item("icons/subtitles-two-tone.svg", "Add Subtitle Tracks"),
        MenuEntry::item("icons/audio-two-tone.svg", "Add Audio Tracks"),
        MenuEntry::item("icons/info-two-tone.svg", "Properties & Metadata"),
    ];
    menu_panel(ui, tk, 265.0, &ITEMS)
}

/// Exact `menu` (`design/screens/menu.txt`: 375×585).
pub fn main_menu(ui: &mut Ui, tk: &VlcThemeTokens, profile_label: &str) -> Option<usize> {
    let profile_text = format!("Profile ({profile_label})");
    let items = [
        MenuEntry::shortcut("icons/file-two-tone.svg", "Open File(s)", "Ctrl + O"),
        MenuEntry::shortcut("icons/folder-two-tone.svg", "Open Folder", "Ctrl + F"),
        MenuEntry::shortcut("icons/streaming-two-tone.svg", "Open Network Stream", "Ctrl + N"),
        MenuEntry::shortcut("icons/disc-two-tone.svg", "Open Disc", "Ctrl + D"),
        MenuEntry::shortcut("icons/capture-device-two-tone.svg", "Open Capture Device", "Ctrl + C"),
        MenuEntry::shortcut("icons/swap-two-tone.svg", "Convert", "Ctrl + R"),
        MenuEntry::submenu("icons/recent-two-tone.svg", "Open Recent"),
        MenuEntry::Divider,
        MenuEntry::submenu("icons/profile-two-tone.svg", &profile_text),
        MenuEntry::item("icons/hotkeys-two-tone.svg", "Keyboard Shortcuts"),
        MenuEntry::item("icons/paint-two-tone.svg", "Customize Player"),
        MenuEntry::shortcut("icons/settings-two-tone.svg", "Settings", "Ctrl + P"),
        MenuEntry::shortcut("icons/info-two-tone.svg", "About VLC", "Shift + F1"),
    ];
    menu_panel(ui, tk, 375.0, &items)
}

/// Exact `Profiles` submenu (`design/screens/profiles.txt`: 265×249).
pub fn profiles_submenu(ui: &mut Ui, tk: &VlcThemeTokens, active: usize) -> Option<usize> {
    let items = [
        MenuEntry::Item {
            icon: if active == 0 { Some("icons/check-active.svg") } else { None },
            label: "Movies",
            right: OptionRight::None,
            state: OptionState::Default,
        },
        MenuEntry::Item {
            icon: if active == 1 { Some("icons/check-active.svg") } else { None },
            label: "Shows",
            right: OptionRight::None,
            state: OptionState::Default,
        },
        MenuEntry::Item {
            icon: if active == 2 { Some("icons/check-active.svg") } else { None },
            label: "Music",
            right: OptionRight::None,
            state: OptionState::Default,
        },
        MenuEntry::Item {
            icon: if active == 3 { Some("icons/check-active.svg") } else { None },
            label: "Work",
            right: OptionRight::None,
            state: OptionState::Default,
        },
        MenuEntry::Divider,
        MenuEntry::item("icons/add.svg", "New"),
    ];
    menu_panel(ui, tk, 265.0, &items)
}

/// Exact `right-click menu` (`design/screens/right-click-menu.txt`: 292×683).
pub fn right_click_menu(ui: &mut Ui, tk: &VlcThemeTokens) -> Option<usize> {
    const ITEMS: [MenuEntry<'static>; 17] = [
        MenuEntry::shortcut("icons/playback-two-tone.svg", "Play", "Space"),
        MenuEntry::shortcut("icons/stop-two-tone.svg", "Stop", "S"),
        MenuEntry::shortcut("icons/previous-two-tone.svg", "Previous Item", "P"),
        MenuEntry::shortcut("icons/next-two-tone.svg", "Next Item", "N"),
        MenuEntry::shortcut("icons/record-two-tone.svg", "Record", "R"),
        MenuEntry::Divider,
        MenuEntry::shortcut("icons/ui.svg", "Hide UI", "Ctrl + \\"),
        MenuEntry::Divider,
        MenuEntry::submenu("icons/playback-selected-two-tone.svg", "Playback"),
        MenuEntry::submenu("icons/video-two-tone.svg", "Video"),
        MenuEntry::submenu("icons/audio-two-tone.svg", "Audio"),
        MenuEntry::submenu("icons/subtitles-two-tone.svg", "Subtitle"),
        MenuEntry::Divider,
        MenuEntry::submenu("icons/settings-two-tone.svg", "More Settings"),
        MenuEntry::submenu("icons/playlist-two-tone.svg", "Playlist"),
        MenuEntry::submenu("icons/file-two-tone.svg", "Open Media"),
        MenuEntry::shortcut("icons/quit-two-tone.svg", "Quit VLC", "Ctrl + Q"),
    ];
    menu_panel(ui, tk, 292.0, &ITEMS)
}
