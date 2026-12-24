use crate::icons::IconRegistry;
use crate::layout;
use crate::shell_state::{
    ActivePopupMenu, FolderTreeNode, GalleryLayout, NavItem, ProgressFilter, ShellState, SortField,
    TileSize,
};
use crate::shell_tokens::{dimensions, radii, spacing, typography, ShellTokens};
use egui::{
    vec2, Align, Align2, Color32, CornerRadius, CursorIcon, FontId, Key, Layout, Pos2, Rect, Sense,
    Stroke, StrokeKind, Ui,
};
use std::path::PathBuf;
use valor_core::models::{HistoryEntry, MediaItem};

#[derive(Debug, Clone, PartialEq)]
pub enum ShellAction {
    Permission(&'static str),
    SaveLibraryFilter,
    None,
    CloseWindow,
    QuitApplication,
    PlayMedia(PathBuf),
    CastMedia(PathBuf),
    EnqueueMedia(Vec<PathBuf>),
    PlayMediaFromMiniBar {
        path: PathBuf,
        start_secs: f64,
        audio_only: bool,
    },
    OpenWithApp(PathBuf),
    LocateEpisodeFile {
        series_key: String,
        season: u32,
        episode: u32,
    },
    MarkSeriesWatched {
        series_key: String,
        mark_watched: bool,
    },
    ToggleSeriesReminder(String),
    /// Series detail page: force a fresh TMDB fetch for this series key
    /// (clears the retry backoff so a failed lookup can be re-run on demand).
    RefreshSeriesTmdb(String),
    ChangeTmdb(String),
    MapEpisode(String),
    ToggleFavourite(String),
    ShufflePlay(Vec<PathBuf>),
    ShufflePlaylist(String),
    OpenAddFolderToPlaylistModal(PathBuf),
    MinimizeWindow,
    ToggleMaximizeWindow,
    AddFolderPicker,
    ClearTorrentCache,
    MountProfile(String),
    Download(String,String),
    ExcludeSubfolderInRoot(PathBuf),
    SelectNav(NavItem),
    SelectFolder(PathBuf),
    RescanFolder(PathBuf),
    LocateFolder(PathBuf),
    RemoveFolder(PathBuf),
    ExcludeSubfolder(PathBuf),
    IncludeSubfolder(PathBuf),
    RenameFile(PathBuf),
    MoveFile(PathBuf),
    MoveFiles(Vec<PathBuf>, Option<PathBuf>),
    ImportFiles(Vec<PathBuf>, Option<PathBuf>),
    DeleteFiles(Vec<PathBuf>),
    DeleteFile(PathBuf),
    ScanFolder(PathBuf),
    ScanAllFolders,
    OpenInExplorer(PathBuf),
    ToggleSubfolders(PathBuf),
    Search(String),
    ClearHistory { reset_positions: bool },
    DeleteHistorySession(String),
    UndoDeleteHistorySession(String),
    MarkTraktWatched(crate::history::trakt::TraktMarkPayload),
    SyncTraktHistory,
    ExportHistory(u8),
    SaveBookmark(crate::history::BookmarkRequest),
    DeleteBookmark(String),
    OpenFilePicker,
    OpenMultipleFilesPicker,
    OpenFolderPicker,
    OpenDiscDialog,
    OpenNetworkStreamDialog,
    OpenCaptureDeviceDialog,
    OpenLocationFromClipboard,
    SavePlaylistToFile,
    ConvertSaveDialog,
    StreamDialog,
    ToggleQuitAtEndOfPlaylist,
    LoadSkinPicker,
    ResetSkin,
    StartTraktDeviceAuth,
    PollTraktDeviceToken,
    DisconnectTrakt,
    /// Integrations tab: live-check one API key (`tmdb`, `omdb`,
    /// `theintrodb`, `opensubtitles`, `trakt`). valor-app runs the probe
    /// on a worker thread and reports back through `trakt_tx`-style
    /// channels / `api_connection_status` on ShellState.
    CheckApiConnection(String),
    CheckAllApiConnections,
    CreatePlaylist(String),
    CreatePlaylistWithItems {
        name: String,
        item_paths: Vec<String>,
    },
    RenamePlaylist { playlist_id: String, name: String },
    DeletePlaylist(String),
    AddToPlaylist { playlist_id: String, item_path: String },
    AddItemsToPlaylist {
        playlist_id: String,
        item_paths: Vec<String>,
    },
    RemoveFromPlaylist { playlist_id: String, item_id: String },
    PlayPlaylist(String),
    OpenAddToPlaylistModal(String),
    ConnectNewServer,
    BrowseServer(String),
    SelectServerLibrary { server_id: String, lib_id: String },
    DeleteServer(String),
    PlayServerStream { title: String, url: String },
    SyncAllServers,
    DiscoverValorPeers,
    SaveValorShareSettings,
    CopyPlexToken(usize, String),
    BrowseShareFolder,
    AddValorShareRule {
        scope_kind: String,
        target_path: String,
        label: String,
        access_mode: String,
        username: String,
        password: String,
        duration_mins: u64,
        one_play_only: bool,
    },
    ToggleValorShareRule(String),
    DeleteValorShareRule(String),
    QuickSharePath {
        scope_kind: String,
        target_path: String,
    },
    StartSyncPlay {
        title: String,
        media_fp: String,
        stream_path: String,
    },
    JoinSyncPlay {
        host_base_url: String,
        room_code: String,
    },
    InvitePeerToSyncPlay {
        peer_base_url: String,
    },
    AcceptSyncInvite,
    DeclineSyncInvite,
    LeaveSyncPlay,
    CreateSyncPlayRoom,
    AddRemoteItemsToLibrary {
        server_id: String,
        item_ids: Vec<String>,
    },
    SaveTranscodeSettings,
    RegisterFileAssociations,
    OpenDefaultAppsSettings,
}

/// Result of a live Integrations "Check connection" probe, stored on
/// `ShellState::api_connection_status` keyed by service id.
#[derive(Debug, Clone, PartialEq)]
pub enum ApiConnectionStatus {
    /// The key authenticated successfully.
    Active,
    /// The service rejected the key (401/403) or returned an error body.
    Invalid(String),
    /// Could not reach the service (network error / timeout).
    Unreachable(String),
}

pub struct ShellRenderer<'a> {
    pub tokens: &'a ShellTokens,
    pub icons: &'a IconRegistry,
}

#[derive(Clone)]
#[allow(dead_code)]
struct FlatTreeNode {
    name: String,
    path: PathBuf,
    depth: usize,
    is_expanded: bool,
    is_missing: bool,
    has_subfolders: bool,
}

#[allow(dead_code)]
fn flatten_tree(nodes: &[FolderTreeNode]) -> Vec<FlatTreeNode> {
    fn append(nodes: &[FolderTreeNode], depth: usize, output: &mut Vec<FlatTreeNode>) {
        for node in nodes {
            output.push(FlatTreeNode {
                name: node.name.clone(),
                path: node.path.clone(),
                depth,
                is_expanded: node.is_expanded,
                is_missing: node.is_missing,
                has_subfolders: node.has_subfolders,
            });
            if node.is_expanded {
                append(&node.children, depth + 1, output);
            }
        }
    }
    let mut rows = Vec::new();
    append(nodes, 0, &mut rows);
    rows
}

pub(crate) fn format_gallery_duration(seconds: f64) -> String {
    let seconds = seconds as u64;
    let hours = seconds / 3600;
    let minutes = (seconds % 3600) / 60;
    let secs = seconds % 60;
    if hours > 0 {
        format!("{hours}:{minutes:02}:{secs:02}")
    } else {
        format!("{minutes:02}:{secs:02}")
    }
}

pub(crate) fn paint_curved_skip_arrow(
    painter: &egui::Painter,
    center: Pos2,
    radius: f32,
    forward: bool,
    label: &str,
    color: Color32,
) {
    use std::f32::consts::PI;
    let steps = 14;
    let arc_center = Pos2::new(center.x, center.y - 1.0);
    let (start_a, end_a) = if forward {
        (-PI * 0.82, -PI * 0.18)
    } else {
        (-PI * 0.18, -PI * 0.82)
    };
    let mut pts = Vec::with_capacity(steps + 1);
    for i in 0..=steps {
        let t = i as f32 / steps as f32;
        let a = start_a + (end_a - start_a) * t;
        pts.push(Pos2::new(arc_center.x + radius * a.cos(), arc_center.y + radius * a.sin()));
    }
    painter.add(egui::Shape::line(pts.clone(), Stroke::new(1.7, color)));
    if let Some(&tip) = pts.last() {
        let head = 3.5;
        if forward {
            painter.line_segment([tip, Pos2::new(tip.x - head, tip.y - 1.2)], Stroke::new(1.7, color));
            painter.line_segment([tip, Pos2::new(tip.x - 0.5, tip.y - head)], Stroke::new(1.7, color));
        } else {
            painter.line_segment([tip, Pos2::new(tip.x + head, tip.y - 1.2)], Stroke::new(1.7, color));
            painter.line_segment([tip, Pos2::new(tip.x + 0.5, tip.y - head)], Stroke::new(1.7, color));
        }
    }
    painter.text(
        Pos2::new(center.x, center.y + 3.5),
        Align2::CENTER_CENTER,
        label,
        FontId::proportional(9.5),
        color,
    );
}

pub(crate) fn stream_button(ui: &mut Ui, rect: Rect, tokens: &ShellTokens) -> bool {
    let resp = ui.interact(rect, ui.id().with("open_network_stream"), Sense::click())
        .on_hover_text("Open network stream (Ctrl+N)")
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    if resp.hovered() || resp.has_focus() {
        ui.painter().rect_filled(rect, 12, tokens.hover_fill);
    }
    crate::icons::paint_asset(ui.painter(), Rect::from_center_size(rect.center(),vec2(20.,20.)),
        "cloud", if resp.hovered() { tokens.accent } else { tokens.text_primary });
    resp.clicked()
}

pub fn format_file_size(bytes: u64) -> String {
    if bytes >= 1024 * 1024 * 1024 {
        format!("{:.1} GB", bytes as f64 / (1024.0 * 1024.0 * 1024.0))
    } else if bytes >= 1024 * 1024 {
        format!("{:.0} MB", bytes as f64 / (1024.0 * 1024.0))
    } else if bytes > 0 {
        format!("{} KB", bytes / 1024)
    } else {
        String::new()
    }
}

pub(crate) fn format_resolution(width: Option<u32>, height: Option<u32>) -> &'static str {
    match height.or(width) {
        Some(h) if h >= 2160 => "4K",
        Some(h) if h >= 1440 => "1440p",
        Some(h) if h >= 1080 => "1080p",
        Some(h) if h >= 720 => "720p",
        Some(h) if h >= 480 => "480p",
        _ => "HD",
    }
}

fn extract_year_from_path(path: &str) -> Option<String> {
    let fname = std::path::Path::new(path)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or(path);
    for token in fname.split(|c: char| !c.is_ascii_digit()) {
        if token.len() == 4 {
            if let Ok(y) = token.parse::<u32>() {
                if (1920..=2035).contains(&y) {
                    return Some(token.to_string());
                }
            }
        }
    }
    None
}

pub(crate) fn format_home_title(item: &MediaItem) -> String {
    let mut title = item.title.trim().to_string();
    if let (Some(s), Some(e)) = (item.season_number, item.episode_number) {
        let tag = format!("S{s:02}E{e:02}");
        if !title.to_uppercase().contains(&tag) {
            title.push(' ');
            title.push_str(&tag);
        }
    } else if let Some(y_str) = extract_year_from_path(&item.file_path) {
        if !title.contains(&y_str) {
            title.push_str(&format!(" ({y_str})"));
        }
    }
    title
}

impl<'a> ShellRenderer<'a> {
    pub fn new(tokens: &'a ShellTokens, icons: &'a IconRegistry) -> Self {
        Self { tokens, icons }
    }

    pub fn show_titlebar(&self, ui: &mut Ui, state: &mut ShellState) -> ShellAction {
        crate::cnx_theme::install_cnx_fonts(ui.ctx());
        crate::ui_kit::install_palette(ui.ctx(), &self.tokens);
        let rect = ui.max_rect();
        let titlebar =
            Rect::from_min_size(rect.min, vec2(rect.width(), dimensions::TITLEBAR_HEIGHT));
        let action = self.render_titlebar(ui, titlebar, state, None, None);
        ui.painter().hline(
            rect.x_range(),
            rect.min.y + dimensions::TITLEBAR_HEIGHT,
            Stroke::new(1.0, self.tokens.divider),
        );
        action
    }

    pub fn show(
        &self,
        ui: &mut Ui,
        state: &mut ShellState,
        total_videos: usize,
        _total_photos: usize,
    ) -> ShellAction {
        let mut textures = crate::texture_cache::LruTextureCache::new();
        self.show_with_data(
            ui,
            state,
            total_videos,
            0,
            &[],
            &[],
            &[],
            &std::collections::HashMap::new(),
            &mut textures,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn show_with_data(
        &self,
        ui: &mut Ui,
        state: &mut ShellState,
        total_videos: usize,
        _total_photos: usize,
        items: &[MediaItem],
        history: &[HistoryEntry],
        sessions: &[valor_core::models::WatchSession],
        positions: &std::collections::HashMap<String, valor_core::models::PlaybackPosition>,
        textures: &mut crate::texture_cache::LruTextureCache,
    ) -> ShellAction {
        self.show_with_hero(ui, state, total_videos, _total_photos, items, history, sessions, positions, textures, None::<&mut dyn crate::hero_preview::HeroPreviewSource>)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn show_with_hero(
        &self,
        ui: &mut Ui,
        state: &mut ShellState,
        total_videos: usize,
        _total_photos: usize,
        items: &[MediaItem],
        history: &[HistoryEntry],
        sessions: &[valor_core::models::WatchSession],
        positions: &std::collections::HashMap<String, valor_core::models::PlaybackPosition>,
        textures: &mut crate::texture_cache::LruTextureCache,
        hero: Option<&mut dyn crate::hero_preview::HeroPreviewSource>,
    ) -> ShellAction {
        self.show_with_music(ui,state,total_videos,_total_photos,items,history,sessions,positions,textures,hero,|_,_|{})
    }

    #[allow(clippy::too_many_arguments)]
    pub fn show_with_music(
        &self,
        ui: &mut Ui,
        state: &mut ShellState,
        total_videos: usize,
        _total_photos: usize,
        items: &[MediaItem],
        history: &[HistoryEntry],
        sessions: &[valor_core::models::WatchSession],
        positions: &std::collections::HashMap<String, valor_core::models::PlaybackPosition>,
        textures: &mut crate::texture_cache::LruTextureCache,
        hero: Option<&mut dyn crate::hero_preview::HeroPreviewSource>,
        music: impl FnOnce(&mut Ui, &mut ShellState),
    ) -> ShellAction {
        crate::cnx_theme::install_cnx_fonts(ui.ctx());
        crate::ui_kit::install_palette(ui.ctx(), &self.tokens);
        ui.ctx().all_styles_mut(|style| {
            crate::ui_helpers::apply_slim_dark_scrollbar_style(style);
        });
        state.poll_worker();

        let mut action = ShellAction::None;
        let available_rect = ui.max_rect();
        // Below 960px the expanded sidebar would eat too much content:
        // fall back to the icon rail (unless the user explicitly pinned
        // it open — their choice wins at any width).
        if available_rect.width() < 960.0 && !state.nav_pinned_open {
            state.is_nav_collapsed = true;
        }

        ui.painter()
            .rect_filled(available_rect, CornerRadius::ZERO, self.tokens.window_bg);

        if !state.settings_modal_open
            && !state.theme_modal_open
            && state.exclude_modal_root.is_none()
            && ui.input(|i| {
                (i.key_pressed(Key::Slash) && !state.search_focused)
                    || i.events.iter().any(|e| matches!(e, egui::Event::Key {
                        key: Key::K, pressed: true, modifiers, ..
                    } if modifiers.command || modifiers.ctrl))
            })
        {
            state.active_popup = Some(ActivePopupMenu::SmallSearch);
            state.request_search_focus = true;
            state.search_dropdown_dismissed = false;
        }

        if !state.settings_modal_open && ui.input(|i| i.key_pressed(Key::Escape)) {
            state.close_popup();
            state.search_focused = false;
            state.search_dropdown_dismissed = true;
            state.context_menu = None;
            state.theme_modal_open = false;
            state.exclude_modal_root = None;
        }

        let is_netflix_theme = state.settings.skin_id.eq_ignore_ascii_case("netflix");
        if state.selected_nav != NavItem::Library || state.library_tab != crate::view_models::LibraryTab::Movies {
            ui.ctx().data_mut(|d| d.remove::<String>(egui::Id::new("library_movie")));
        }
        let titlebar_rect = Rect::from_min_size(
            available_rect.min,
            vec2(available_rect.width(), if is_netflix_theme { 0.0 } else { dimensions::TITLEBAR_HEIGHT }),
        );
        state.ensure_library_models(items, positions);
        if state.selected_nav == NavItem::Library
            && state.library_subview == crate::shell_state::LibrarySubView::Category
            && state.selected_series.is_none()
            && state.selected_folder.is_none()
        {
            state.apply_default_library_tab();
        }
        let active_items = std::sync::Arc::clone(&state.library_cache.active_items);
        let visible_total_videos = if items.is_empty() {
            total_videos
        } else {
            active_items.len()
        };
        let this_pc_active: bool = ui
            .ctx()
            .data(|d| d.get_temp(egui::Id::new("valor_this_pc_main_view")))
            .unwrap_or(false);
        let library_active_count: usize = ui
            .ctx()
            .data(|d| d.get_temp(egui::Id::new("valor_library_active_count")))
            .unwrap_or(visible_total_videos);

        let title_summary_owned: Option<String> = if let Some(folder) = &state.selected_folder {
            let cnt = if let Some((srv_id, maybe_lib_id)) =
                crate::shell_state::parse_server_folder_path(folder)
            {
                active_items
                    .iter()
                    .filter(|item| {
                        state.all_remote_items.iter().any(|r| {
                            r.server_id == srv_id
                                && maybe_lib_id.as_ref().is_none_or(|lid| r.folder_remainder(lid).is_some())
                                && (r.fingerprint == item.fingerprint
                                    || r.stream_url == item.file_path)
                        })
                    })
                    .count()
            } else {
                active_items
                    .iter()
                    .filter(|item| {
                        valor_core::path_utils::path_is_within(
                            PathBuf::from(&item.file_path).as_path(),
                            folder,
                        )
                    })
                    .count()
            };
            Some(format!("{cnt} items"))
        } else if this_pc_active {
            Some(format!("{visible_total_videos} items"))
        } else {
            let local_cnt = active_items
                .iter()
                .filter(|i| {
                    !i.file_path.starts_with("http://") && !i.file_path.starts_with("https://")
                })
                .count();
            let remote_cnt = active_items.len().saturating_sub(local_cnt);
            match state.selected_nav {
                NavItem::Home => {
                    if remote_cnt > 0 {
                        Some(format!("{local_cnt} local · {remote_cnt} remote"))
                    } else {
                        Some(format!("{visible_total_videos} items"))
                    }
                }
                NavItem::Library => match state.library_subview {
                    crate::shell_state::LibrarySubView::Folders => {
                        let srv_cnt = state.settings.media_servers.len();
                        if srv_cnt > 0 {
                            Some(format!("{} folders · {srv_cnt} servers", state.root_folders.len()))
                        } else {
                            Some(format!("{} folders", state.root_folders.len()))
                        }
                    }
                    crate::shell_state::LibrarySubView::Favourites => {
                        let fav_cnt = active_items
                            .iter()
                            .filter(|i| state.favourites.contains(&i.fingerprint))
                            .count();
                        Some(format!("{fav_cnt} items"))
                    }
                    crate::shell_state::LibrarySubView::Category => {
                        if remote_cnt > 0 {
                            Some(format!("{local_cnt} local · {remote_cnt} remote"))
                        } else {
                            Some(format!("{library_active_count} items"))
                        }
                    }
                },
                NavItem::Music => Some(state.music_summary.clone()),
                NavItem::Playlists => {
                    let pc = state
                        .playlists
                        .iter()
                        .filter(|c| c.collection_type == "playlist")
                        .count();
                    Some(format!("{pc} playlists"))
                }
                NavItem::History => Some(format!("{} sessions", history.len())),
                NavItem::Scans => Some(format!("{} folders", state.root_folders.len())),
                NavItem::Servers => None,
                _ => None,
            }
        };
        let history_stats = if state.selected_folder.is_none() && state.selected_nav == NavItem::History {
            Some(crate::media_pages::compute_history_summary(sessions))
        } else {
            None
        };
        if !is_netflix_theme {
            let titlebar_action = self.render_titlebar(
                ui,
                titlebar_rect,
                state,
                title_summary_owned.as_deref(),
                history_stats.as_ref(),
            );
            if titlebar_action != ShellAction::None {
                action = titlebar_action;
            }
        }

        let _ = (sessions, history, positions);
        let active_mini = state.now_playing.as_ref().filter(|np| {
            state.mini_bar_dismissed_fingerprint.as_deref() != Some(np.fingerprint.as_str())
        }).cloned();

        let is_narrow_shell = !is_netflix_theme && available_rect.width() < 520.;
        let bottom_bar_h = if is_narrow_shell { 56.0 } else { 0.0 };
        let body_bottom = available_rect.max.y - bottom_bar_h;

        let body_top = available_rect.min.y
            + if is_netflix_theme { 0.0 } else { dimensions::TITLEBAR_HEIGHT };
        let body_rect = Rect::from_min_max(
            Pos2::new(available_rect.min.x, body_top),
            Pos2::new(available_rect.max.x, body_bottom),
        );

        if is_netflix_theme {
            // Register first so page controls and resize handles win overlapping hits.
            if state.active_popup.is_none() && !state.settings_modal_open
                && state.selected_media_info.is_none() && state.history_ui.repeat_watch.is_none()
                && !ui.input(|i| i.viewport().fullscreen.unwrap_or(false))
            {
                let strip = Rect::from_min_max(
                    body_rect.min + vec2(8., 8.),
                    body_rect.right_top() + vec2(-8., 42.),
                );
                let drag = ui.interact(strip, ui.id().with("netflix_drag"), Sense::click_and_drag());
                if drag.drag_started_by(egui::PointerButton::Primary) {
                    ui.ctx().send_viewport_cmd(egui::ViewportCommand::StartDrag);
                }
            }
            let slot = ui.painter().rect_filled(body_rect,0,self.tokens.window_bg);
            ui.ctx().data_mut(|d|d.insert_temp(egui::Id::new("showcase_bg"),(slot,body_rect)));
            let hero_slot = ui.painter().add(egui::Shape::Noop);
            ui.ctx().data_mut(|d|d.insert_temp(egui::Id::new("movie_hero_bg"),(hero_slot,body_rect)));
        }
        let movie = ui.ctx().data(|d| d.get_temp::<String>(egui::Id::new("library_movie")));
        let detail = (movie, state.selected_series.clone(),
            state.selected_series_season, state.selected_folder.clone(), state.selected_playlist_id.clone());
        let pc = state.selected_folder.is_some()
            || (state.selected_nav == NavItem::Library
                && state.library_subview == crate::shell_state::LibrarySubView::Folders);
        let netflix_lib_browse = is_netflix_theme
            && state.selected_nav == NavItem::Library
            && !pc
            && detail.0.is_none()
            && detail.1.is_none();
        let music_page = state.selected_nav == NavItem::Music && state.selected_folder.is_none();
        let network_page = is_netflix_theme
            && state.selected_nav == NavItem::Servers
            && state.selected_folder.is_none();
        let this_pc_page = is_netflix_theme && pc;
        let netflix_ambient_glow = if is_netflix_theme {
            if music_page {
                Some(Color32::from_rgb(98, 22, 36)) // Rich Crimson (Music)
            } else if netflix_lib_browse {
                Some(Color32::from_rgb(52, 30, 108)) // Rich Indigo-Violet (Library)
            } else if network_page {
                Some(Color32::from_rgb(16, 76, 94)) // Rich Ocean Teal (Network)
            } else if this_pc_page {
                Some(Color32::from_rgb(18, 80, 56)) // Rich Emerald (This PC)
            } else {
                None
            }
        } else {
            None
        };
        if music_page || netflix_ambient_glow.is_some() {
            let bg = if is_netflix_theme {
                Color32::from_rgb(12, 12, 15)
            } else {
                self.tokens.content_surface
            };
            ui.painter().rect_filled(body_rect, 0, bg);
            if let Some(glow) = netflix_ambient_glow {
                let mut mesh = egui::Mesh::default();
                let cols = 8u32;
                let rows = 5u32;
                for y in 0..=rows {
                    for x in 0..=cols {
                        let u = x as f32 / cols as f32;
                        let v = y as f32 / rows as f32;
                        // Full-bleed smooth radial-diagonal wash spanning behind sidebar and top bar.
                        let d_tl = (u * 0.78).powi(2) + (v * 0.88).powi(2);
                        let t = (1.0 - d_tl.sqrt()).max(0.0).powf(1.35);
                        let mix = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * t).round() as u8;
                        let c = Color32::from_rgb(
                            mix(bg.r(), glow.r()),
                            mix(bg.g(), glow.g()),
                            mix(bg.b(), glow.b()),
                        );
                        mesh.colored_vertex(
                            body_rect.min + vec2(u * body_rect.width(), v * body_rect.height()),
                            c,
                        );
                        if x > 0 && y > 0 {
                            let n = y * (cols + 1) + x;
                            mesh.add_triangle(n - (cols + 2), n - (cols + 1), n);
                            mesh.add_triangle(n - (cols + 2), n, n - 1);
                        }
                    }
                }
                ui.painter().add(mesh);
            }
        } else if !is_netflix_theme {
            crate::page_style::paint(ui, body_rect, state, self.tokens.is_light_mode);
        }
        let sidebar_expanded = !state.is_nav_collapsed;
        let expanded_w = state.nav_width.clamp(dimensions::NAV_WIDTH_MIN, dimensions::NAV_WIDTH_MAX);
        let expansion = if is_netflix_theme && !state.settings_reduce_motion {
            ui.ctx().animate_bool_with_time(egui::Id::new("netflix_sidebar"), sidebar_expanded, 0.24)
        } else {
            f32::from(sidebar_expanded)
        };
        let width_t = if is_netflix_theme && !state.settings_reduce_motion {
            ui.ctx().animate_bool_with_time(egui::Id::new("netflix_sidebar_width"), sidebar_expanded, 0.10)
        } else {
            expansion
        };
        let spread = expansion * expansion * (3. - 2. * expansion);
        let nav_w = egui::lerp(dimensions::NAV_WIDTH_COLLAPSED..=expanded_w, width_t);
        let content_rect = if is_narrow_shell {
            body_rect
        } else {
            let nav_rect = Rect::from_min_size(
                body_rect.min,
                vec2(nav_w, body_rect.height()),
            );
            if is_netflix_theme && state.selected_folder.is_none()
                && matches!(state.selected_nav, NavItem::History | NavItem::Scans) {
                crate::history::netflix::paint_background(ui, body_rect);
            }
            let nav_action = if is_netflix_theme {
                self.netflix_sidebar(ui, nav_rect, state, expanded_w, expansion, spread)
            } else {
                self.render_sidebar(ui, nav_rect, state)
            };
            if nav_action != ShellAction::None {
                action = nav_action;
            }
            Rect::from_min_max(
                Pos2::new(nav_rect.max.x, body_top),
                Pos2::new(available_rect.max.x, body_bottom),
            )
        };
        let content_rect = if netflix_lib_browse || (state.selected_folder.is_none()
            && matches!(state.selected_nav, NavItem::History | NavItem::Servers | NavItem::Scans | NavItem::Music)) {
            let width = if state.selected_nav == NavItem::Music || netflix_lib_browse {1440.} else {1280.};
            Rect::from_center_size(content_rect.center(),vec2(content_rect.width().min(width),content_rect.height()))
        } else { content_rect };
        let netflix_music = is_netflix_theme && music_page;
        let netflix_network = is_netflix_theme && network_page;
        let page = (
            state.selected_nav,
            if netflix_lib_browse { None } else { Some(state.library_subview) },
            detail,
            if netflix_lib_browse { None } else { Some(state.library_tab) },
            if netflix_music { None } else { Some(state.music_tab) },
            if netflix_music { None } else { Some(state.music_inside_list) },
            if netflix_music { None } else { Some(state.music_grid) },
            if netflix_network { None } else { Some(state.network_folder.clone()) },
            state.library_view,
        );
        let (page_opacity, offset) = crate::ui_helpers::arke_cue_transition(
            ui, egui::Id::new("shell_navigation_transition"), page, state.settings_reduce_motion);
        let (page_opacity, offset) = if is_netflix_theme {
            edge_scroll::transition(ui, state, (page_opacity,offset*2.))
        } else { (page_opacity, offset) };
        if is_netflix_theme && (page_opacity < 0.05 || state.settings_modal_open) {
            crate::showcase::dismiss_preview(ui.ctx());
        }
        let bounds = content_rect.translate(vec2(0., offset));
        let mut content_ui = ui.new_child(egui::UiBuilder::new().max_rect(bounds));
        content_ui.set_clip_rect(content_rect);
        content_ui.set_opacity(page_opacity);
        crate::motion::page(ui.ctx(), page_opacity, state.settings_reduce_motion);
        let original_view=state.library_view;
        if is_netflix_theme && !pc {state.library_view=crate::view_models::ViewMode::Grid;}
        let scanning = items.is_empty() && state.scan_status.values().any(|s| s.starts_with("Scanning"));
        let content_action = if scanning && matches!(state.selected_nav, NavItem::Home | NavItem::Library) && !pc {
            crate::motion::skeleton_grid(&mut content_ui, state.settings_reduce_motion);
            ShellAction::None
        } else if state.selected_nav == NavItem::Music {
            music(&mut content_ui, state);
            ShellAction::None
        } else {
            self.render_content(
                &mut content_ui,
                bounds,
                state,
                total_videos,
                _total_photos,
                items,
                history,
                sessions,
                positions,
                textures,
                hero,
            )
        };
        if content_action != ShellAction::None {
            action = content_action;
        }
        if is_netflix_theme && !pc {state.library_view=original_view;}
        if is_netflix_theme && action == ShellAction::None {
            action = edge_scroll::update(ui, content_rect, state, pc);
        }
        if state.selected_media_info.is_some() || state.history_ui.repeat_watch.is_some() {
            crate::showcase::dismiss_preview(ui.ctx());
        } else if !state.settings_modal_open {
            crate::showcase::previews(ui, state, textures, &mut action);
        }

        if is_narrow_shell {
            let bottom_rect = Rect::from_min_max(
                Pos2::new(available_rect.min.x, body_bottom),
                Pos2::new(available_rect.max.x, available_rect.max.y),
            );
            let bottom_action = self.render_bottom_nav_bar(ui, bottom_rect, state);
            if bottom_action != ShellAction::None {
                action = bottom_action;
            }
        }

        if let Some(ref np) = active_mini {
            let mut mini_action = ShellAction::None;
            let card_w = 290.0_f32.min((available_rect.width() - 32.0).max(220.0));
            let card_h = 84.0_f32;
            let card_pos = Pos2::new(
                (available_rect.right() - card_w - 16.0).max(available_rect.left() + 16.0),
                (body_bottom - card_h - 16.0).max(available_rect.top() + 16.0),
            );
            let card_rect = Rect::from_min_size(card_pos, vec2(card_w, card_h));
            self.render_floating_mini_player(ui, card_rect, state, np, &mut mini_action);
            let pointer_in_mini = ui.input(|i| {
                i.pointer.hover_pos().or(i.pointer.interact_pos()).is_some_and(|p| card_rect.contains(p))
            });
            if pointer_in_mini || mini_action != ShellAction::None {
                action = mini_action;
            }
        }

        self.render_popups_and_context(ui, state, items, history, &mut action);
        if state.theme_modal_open {
            self.render_theme_modal(ui, available_rect, state);
        }
        if state.settings_modal_open {
            let settings_action =
                crate::settings_page::render_modal(ui, available_rect, state, self.tokens, self.icons);
            if settings_action != ShellAction::None {
                action = settings_action;
            }
        }
        crate::exclusion_picker::show(ui.ctx(), state, &mut action);
        self.render_notification(ui, available_rect, state);
        crate::cast_ui::render_active_cast_bar(ui, available_rect, state, self.tokens);
        crate::cast_ui::render_cast_picker_modal(ui, available_rect, state, self.tokens);
        crate::playlists_tab::render_add_to_playlist_modal(
            ui.ctx(),
            state,
            items,
            self.tokens,
            &mut action,
        );
        share_rule::show(ui.ctx(), state, items, self.tokens, &mut action);
        if let Some(inv) = state.pending_sync_invite.clone() {
            let bw = (available_rect.width() - 40.0).clamp(320.0, 520.0);
            let br = Rect::from_min_size(
                Pos2::new(available_rect.center().x - bw * 0.5, available_rect.top() + 58.0),
                vec2(bw, 56.0),
            );
            egui::Area::new(ui.scope_id().with("sync_play_invite_banner"))
                .order(egui::Order::Foreground)
                .fixed_pos(br.min)
                .show(ui.ctx(), |ui| {
                    egui::Frame::new()
                        .fill(Color32::from_rgb(0x16, 0x18, 0x24))
                        .stroke(Stroke::new(1.5, Color32::from_rgb(0x2D, 0xD4, 0xBF)))
                        .corner_radius(CornerRadius::same(12))
                        .inner_margin(egui::Margin::symmetric(14, 10))
                        .show(ui, |ui| {
                            ui.set_width(bw - 28.0);
                            ui.horizontal(|ui| {
                                ui.vertical(|ui| {
                                    ui.label(
                                        egui::RichText::new(format!("Sync Play Invite from {}", inv.from_name))
                                            .size(12.5)
                                            .strong()
                                            .color(Color32::from_rgb(0x2D, 0xD4, 0xBF)),
                                    );
                                    ui.label(
                                        egui::RichText::new(format!("{} · Room {}", inv.title, inv.room_code))
                                            .size(11.5)
                                            .color(self.tokens.text_primary),
                                    );
                                });
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    ui.spacing_mut().item_spacing.x = 8.0;
                                    if ui
                                        .add(
                                            egui::Button::new(
                                                egui::RichText::new("Decline")
                                                    .size(11.5)
                                                    .color(self.tokens.text_secondary),
                                            )
                                            .fill(self.tokens.field_fill)
                                            .corner_radius(CornerRadius::same(7)),
                                        )
                                        .clicked()
                                    {
                                        action = ShellAction::DeclineSyncInvite;
                                    }
                                    if ui
                                        .add(
                                            egui::Button::new(
                                                egui::RichText::new("Accept & Sync")
                                                    .size(11.5)
                                                    .strong()
                                                    .color(Color32::WHITE),
                                            )
                                            .fill(Color32::from_rgb(0x0D, 0x94, 0x88))
                                            .corner_radius(CornerRadius::same(7)),
                                        )
                                        .clicked()
                                    {
                                        action = ShellAction::AcceptSyncInvite;
                                    }
                                });
                            });
                        });
                });
        }
        self.render_search_results_dropdown(
            ui,
            available_rect,
            state,
            items,
            positions,
            history,
            textures,
            &mut action,
        );
        crate::page_style::dialogs(ui, state, self.tokens, items, &mut action);
        self.render_resize_edges(ui, available_rect);
        if is_netflix_theme && state.active_popup.is_none()
            && state.selected_media_info.is_none() && state.history_ui.repeat_watch.is_none()
        {
            crate::showcase::window_controls(ui, &mut action, state.settings.valor_share.run_in_background && state.settings.valor_share.enabled);
        }

        if state.tour.active() && !state.settings_modal_open {
            use valor_walkthrough::{Step, Outcome};
            let steps=[
                Step{title:"Window controls",icon:"desktop",body:if is_netflix_theme {
                    "Hold the pointer in the top-right corner for half a second to reveal minimize, full screen and close."
                } else {
                    "Use the buttons at the top right to minimize, maximize or close Valor."
                }},
                Step{title:"Find your way around",icon:"list",body:"Open the three-line menu at the top left to see the sidebar labels. Select Library for videos or Music for audio."},
                Step{title:"Find and play media",icon:"play",body:"Press Ctrl+K to search for a movie, show or song. In Library, the cloud opens a network stream and the sliders change your filters."},
                Step{title:"Local network access",icon:"cloud",body:"Open Network or Cast to discover nearby devices. Allow local network access when prompted. For hosting, use Settings → Permissions to review firewall access on trusted networks."},
                Step{title:"Background and sign-in",icon:"gear-six",body:"In Settings → Permissions, choose whether Valor starts at sign-in or keeps running after you close the window. Use Quit Valor in the tray or menu bar to stop sharing."},
                Step{title:"Folder access",icon:"folder",body:"Choose only the folders you want scanned. Allow access when prompted. If a drive is disconnected, reconnect it and retry in Settings → Permissions."},
                Step{title:"Add your library",icon:"folder-plus",body:"Choose a folder containing your media. Valor scans its subfolders too. Open Scans & exclusions in the sidebar to add more folders or rescan later."},
            ];
            let palette=crate::music_eq::palette(self.tokens,is_netflix_theme);
            let prefs=&mut state.settings.valor_share;
            if let Some(Outcome::Finish)=state.tour.show(ui.ctx(),&steps,palette.accent,palette.text_on_accent,"Add folder",|ui,index|{
                match index {
                    3 => {
                        if ui.button("Scan nearby devices").clicked(){action=ShellAction::Permission("scan");}
                        if state.network_scanning_lan {ui.label("Scanning…");}
                        else if let Some(error)=&state.lan_access_error {ui.label(error);}
                        else if state.network_lan_scan_done {ui.label(format!("{} Valor peers found",state.discovered_valor_peers.len()));}
                    }
                    4 => {
                        let bg=ui.checkbox(&mut prefs.run_in_background,"Run in background").changed();
                        let login=ui.checkbox(&mut prefs.start_at_sign_in,"Start at sign-in").changed();
                        if bg || login {action=ShellAction::SaveValorShareSettings;}
                        ui.label(&state.login_status);
                    }
                    5 => {if ui.button("Open file privacy settings").clicked(){action=ShellAction::Permission("files");}}
                    _=>{}
                }
            },|p,r,name|{
                crate::icons::paint_asset(p,r,name,palette.text_on_accent);
            }) { action=ShellAction::AddFolderPicker; }
        }
        action
    }

    pub fn show_notices(&self, ui: &Ui, state: &mut ShellState) {
        state.notices.retain(|(_, _, at)| at.elapsed().as_secs() < 5);
        if state.notices.is_empty() { return; }
        let bounds = ui.ctx().content_rect();
        let max_w = (bounds.width() - 32.).clamp(150., 256.);
        let mut top = bounds.top() + if state.status_toast.is_some() { 132. } else { 14. };
        for (title, body, at) in &state.notices {
            let age = at.elapsed().as_secs();
            let age_text = if age == 0 { "now".into() } else { format!("{age}s") };
            let ink = Color32::from_rgb(21, 24, 32);
            let muted = Color32::from_rgb(57, 65, 81);
            let painter = ui.painter();
            let age_w = painter
                .layout_no_wrap(age_text.clone(), FontId::proportional(10.5), muted)
                .size()
                .x;
            let title_g = painter.layout_no_wrap((*title).to_owned(), FontId::proportional(12.5), ink);
            let text_max_w = (max_w - 50.).max(80.);
            let mut body_job = egui::text::LayoutJob::simple(
                body.clone(),
                FontId::proportional(11.5),
                muted,
                text_max_w,
            );
            body_job.wrap.max_rows = 2;
            let body_g = painter.layout_job(body_job);
            let content_w = (title_g.size().x + age_w + 14.).max(body_g.size().x);
            let width = (content_w + 54.).clamp(156., max_w);
            let height = (body_g.size().y + 30.).clamp(46., 64.);
            let response = egui::Area::new(egui::Id::new(("valor-notice", at)))
                .order(egui::Order::Tooltip).interactable(false).movable(false)
                .fixed_pos(egui::pos2(bounds.right() - width - 12., top))
                .show(ui.ctx(), |ui| {
                    let (rect, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
                    let p = ui.painter().clone();
                    p.add(egui::Shadow { offset: [0,3], blur: 10, spread: 0,
                        color: Color32::from_black_alpha(44) }.as_shape(rect, 9));
                    p.rect_filled(rect, 9, Color32::from_rgb(233,233,235));
                    let icon = Rect::from_min_size(rect.min + vec2(8., (height - 28.) * 0.5), vec2(28., 28.));
                    p.rect_filled(icon, 7, ink);
                    let glyph = match *title {
                        "Playing from link" => "play",
                        "Marked watched" => "check",
                        "Settings saved" => "settings",
                        _ => "info",
                    };
                    self.icons.paint_icon(ui, glyph, icon.shrink(6.), Color32::WHITE);
                    p.text(rect.right_top() + vec2(-9., 8.), Align2::RIGHT_TOP,
                        age_text, FontId::proportional(10.5), muted);
                    p.galley(rect.min + vec2(44., 8.), title_g, ink);
                    p.galley(rect.min + vec2(44., 24.), body_g, muted);
                });
            top = response.response.rect.bottom() + 8.;
        }
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(250));
    }

    fn render_notification(&self, ui: &Ui, bounds: Rect, state: &mut ShellState) {
        let Some((message, created)) = state.status_toast.as_ref() else { return };
        let id = ui.scope_id().with("valor_status_toast");
        let (mut expanded, mut last_active) = ui.ctx().data_mut(|data| {
            data.get_temp::<(std::time::Instant, bool, std::time::Instant)>(id)
                .filter(|(stamp, _, _)| stamp == created)
                .map(|(_, open, active)| (open, active))
                .unwrap_or((false, *created))
        });
        if !expanded && last_active.elapsed().as_secs_f32() >= 5.0 {
            state.status_toast = None;
            return;
        }

        let width = (bounds.width() - 36.0).clamp(150.0, 356.0);
        let (summary, details) = message.split_once('\n')
            .or_else(|| message.split_once(" · "))
            .unwrap_or((message, ""));
        let mut dismiss = false;
        let card = egui::Area::new(id)
            .order(egui::Order::Foreground)
            .fixed_pos(bounds.right_top() + vec2(-width - 18.0, 48.0))
            .movable(false)
            .show(ui.ctx(), |ui| {
                egui::Frame::new()
                    .fill(self.tokens.nav_surface)
                    .stroke(Stroke::new(1.0, self.tokens.divider_strong))
                    .corner_radius(16)
                    .shadow(egui::Shadow {
                        offset: [0, 5], blur: 18, spread: 0,
                        color: Color32::from_black_alpha(64),
                    })
                    .inner_margin(14)
                    .show(ui, |ui| {
                        ui.set_width(width - 30.0);
                        let top = ui.cursor().min;
                        let icon = Rect::from_min_size(top, vec2(32.0, 32.0));
                        ui.painter().rect_filled(icon, 9, self.tokens.active_nav_tint);
                        self.icons.paint_icon(ui, "info", icon.shrink(6.0), self.tokens.accent);
                        let close = Rect::from_center_size(
                            top + vec2(width - 40.0, 9.0), vec2(22.0, 22.0),
                        );
                        let response = ui.interact(close, id.with("close"), Sense::click())
                            .on_hover_text("Close notification");
                        dismiss = response.clicked();
                        ui.painter().circle_filled(close.center(), 10.0,
                            if response.hovered() { self.tokens.hover_fill } else { self.tokens.field_fill });
                        for y in [-3.5, 3.5] {
                            let d = vec2(3.5, y);
                            ui.painter().line_segment([close.center() - d, close.center() + d],
                                Stroke::new(1.5, self.tokens.text_primary));
                        }
                        ui.horizontal_top(|ui| {
                            ui.add_space(42.0);
                            ui.vertical(|ui| {
                                ui.set_width(width - 102.0);
                                ui.label(egui::RichText::new("Valor").strong().size(14.0).color(self.tokens.text_primary));
                                let mut job = egui::text::LayoutJob::simple(
                                    summary.to_owned(), FontId::proportional(13.0),
                                    self.tokens.text_primary, ui.available_width(),
                                );
                                job.wrap.max_rows = 2;
                                let preview = ui.painter().layout_job(job);
                                let clipped = preview.elided;
                                if expanded {
                                    egui::ScrollArea::vertical()
                                        .id_salt(created)
                                        .max_height((bounds.height() * 0.4).min(220.0))
                                        .show(ui, |ui| {
                                            ui.label(egui::RichText::new(message).size(13.0).color(self.tokens.text_primary));
                                        });
                                } else {
                                    let (rect, _) = ui.allocate_exact_size(preview.size(), Sense::hover());
                                    ui.painter().galley(rect.min, preview, self.tokens.text_primary);
                                }
                                if clipped || !details.is_empty() {
                                    ui.add_space(3.0);
                                    let label = if expanded { "Show less" } else { "Show more" };
                                    if ui.button(egui::RichText::new(label).size(12.0)).clicked() {
                                        expanded = !expanded;
                                        last_active = std::time::Instant::now();
                                    }
                                }
                            });
                        });
                    });
            });
        if card.response.contains_pointer() {
            last_active = std::time::Instant::now();
        }
        ui.ctx().data_mut(|data| data.insert_temp(id, (*created, expanded, last_active)));
        if dismiss {
            state.status_toast = None;
        } else if !expanded {
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(250));
        }
    }

    fn render_resize_edges(&self, ui: &mut Ui, rect: Rect) {
        if ui.input(|input| input.viewport().maximized.unwrap_or(false)) {
            return;
        }
        let edge = 8.0;
        let zones = [
            (
                Rect::from_min_size(rect.min, vec2(edge, edge)),
                egui::ResizeDirection::NorthWest,
                CursorIcon::ResizeNwSe,
            ),
            (
                Rect::from_min_size(Pos2::new(rect.max.x - edge, rect.min.y), vec2(edge, edge)),
                egui::ResizeDirection::NorthEast,
                CursorIcon::ResizeNeSw,
            ),
            (
                Rect::from_min_size(Pos2::new(rect.min.x, rect.max.y - edge), vec2(edge, edge)),
                egui::ResizeDirection::SouthWest,
                CursorIcon::ResizeNeSw,
            ),
            (
                Rect::from_min_size(rect.max - vec2(edge, edge), vec2(edge, edge)),
                egui::ResizeDirection::SouthEast,
                CursorIcon::ResizeNwSe,
            ),
            (
                Rect::from_min_max(
                    Pos2::new(rect.min.x + edge, rect.min.y),
                    Pos2::new(rect.max.x - edge, rect.min.y + edge),
                ),
                egui::ResizeDirection::North,
                CursorIcon::ResizeVertical,
            ),
            (
                Rect::from_min_max(
                    Pos2::new(rect.min.x + edge, rect.max.y - edge),
                    Pos2::new(rect.max.x - edge, rect.max.y),
                ),
                egui::ResizeDirection::South,
                CursorIcon::ResizeVertical,
            ),
            (
                Rect::from_min_max(
                    Pos2::new(rect.min.x, rect.min.y + edge),
                    Pos2::new(rect.min.x + edge, rect.max.y - edge),
                ),
                egui::ResizeDirection::West,
                CursorIcon::ResizeHorizontal,
            ),
            (
                Rect::from_min_max(
                    Pos2::new(rect.max.x - edge, rect.min.y + edge),
                    Pos2::new(rect.max.x, rect.max.y - edge),
                ),
                egui::ResizeDirection::East,
                CursorIcon::ResizeHorizontal,
            ),
        ];
        for (zone_idx, (zone, direction, cursor)) in zones.into_iter().enumerate() {
            // `interact`, not `allocate_rect`: allocate_rect *reserves*
            // its rect in the layout, pushing a phantom cursor far past
            // the window edge, and egui's hit-testing then let these
            // invisible resize strips steal clicks meant for the
            // titlebar controls (min/max/close) drawn underneath them.
            // interact() hit-tests without touching layout.
            // (ResizeDirection doesn't implement Hash, so salt by index.)
            let response = ui.interact(
                zone,
                ui.scope_id().with(("win_resize_zone", zone_idx)),
                Sense::click_and_drag(),
            );
            if response.hovered() {
                ui.ctx().set_cursor_icon(cursor);
            }
            if response.drag_started() {
                ui.ctx()
                    .send_viewport_cmd(egui::ViewportCommand::BeginResize(direction));
            }
        }
    }

    #[allow(dead_code)]
    fn render_tree_flyout(
        &self,
        ui: &mut Ui,
        window: Rect,
        nav: Rect,
        state: &mut ShellState,
        action: &mut ShellAction,
    ) {
        if !state.is_nav_collapsed || !state.tree_flyout_open {
            return;
        }
        let row_h = layout::ROW_PITCH;
        let tree_top =
            nav.min.y + layout::PANE_TOP_PAD + 3.0 * layout::ROW_PITCH + layout::DIVIDER_BLOCK_H;
        let anchor = Rect::from_min_size(Pos2::new(nav.min.x + 4.0, tree_top), vec2(40.0, 40.0));
        let popup_height = (window.height() * 0.60)
            .min(window.max.y - tree_top - layout::PANE_BOTTOM_PAD)
            .max(96.0);
        let popup = Rect::from_min_size(Pos2::new(nav.max.x, tree_top), vec2(280.0, popup_height));

        let hover_pos = ui.input(|input| input.pointer.hover_pos());
        let anchor_expanded = anchor.expand2(vec2(12.0, 12.0));
        let popup_expanded = popup.expand2(vec2(12.0, 12.0));
        if let Some(pos) = hover_pos {
            if !popup_expanded.contains(pos) && !anchor_expanded.contains(pos) {
                state.tree_flyout_open = false;
                return;
            }
        } else {
            state.tree_flyout_open = false;
            return;
        }

        egui::Area::new(ui.scope_id().with("this_pc_flyout_area"))
            .order(egui::Order::Foreground)
            .fixed_pos(popup.min)
            .show(ui.ctx(), |ui| {
                let (fly_rect, _) = ui.allocate_exact_size(popup.size(), Sense::hover());
                ui.painter().rect_filled(
                    fly_rect,
                    CornerRadius::same(radii::PANELS),
                    self.tokens.content_surface,
                );
                ui.painter().rect_stroke(
                    fly_rect,
                    CornerRadius::same(radii::PANELS),
                    Stroke::new(1.0, self.tokens.divider_strong),
                    StrokeKind::Inside,
                );
                let header_pitch = Rect::from_min_size(
                    fly_rect.min + vec2(layout::PANE_TOP_PAD, layout::PANE_TOP_PAD),
                    vec2(fly_rect.width() - layout::PANE_TOP_PAD * 2.0, row_h),
                );
                let header = Rect::from_min_size(
                    header_pitch.min + vec2(layout::ROW_INSET_X, 2.0),
                    vec2(
                        header_pitch.width() - layout::ROW_INSET_X * 2.0,
                        layout::ROW_FILL_H,
                    ),
                );
                let header_response = ui.allocate_rect(header_pitch, Sense::click());
                if header_response.hovered() {
                    ui.painter().rect_filled(
                        header,
                        CornerRadius::same(radii::CONTROLS),
                        self.tokens.hover_fill,
                    );
                }
                self.icons.paint_icon(
                    ui,
                    "computer",
                    Rect::from_min_size(
                        header.min
                            + vec2(
                                layout::ROW_PAD_X,
                                (layout::ROW_FILL_H - layout::ICON_BOX) * 0.5,
                            ),
                        vec2(layout::ICON_BOX, layout::ICON_BOX),
                    ),
                    self.tokens.text_secondary,
                );
                ui.painter().text(
                    Pos2::new(header_pitch.min.x + layout::LABEL_X, header.center().y),
                    Align2::LEFT_CENTER,
                    "This PC",
                    FontId::proportional(typography::NAV_ITEM),
                    self.tokens.text_primary,
                );
                let chevron = if state.this_pc_expanded {
                    "chevron-up"
                } else {
                    "chevron-down"
                };
                let add = Rect::from_min_size(
                    Pos2::new(
                        header.max.x - layout::ROW_PAD_X - 32.0,
                        header.center().y - 16.0,
                    ),
                    vec2(32.0, 32.0),
                );
                let chevron_rect = Rect::from_min_size(
                    Pos2::new(add.min.x - 4.0 - 16.0, header.center().y - 8.0),
                    vec2(16.0, 16.0),
                );
                self.icons
                    .paint_icon(ui, chevron, chevron_rect, self.tokens.text_secondary);
                let add_response = ui
                    .allocate_rect(add, Sense::click())
                    .on_hover_text("Add a folder");
                if add_response.hovered() {
                    ui.painter().rect_filled(
                        add,
                        CornerRadius::same(radii::CONTROLS),
                        self.tokens.hover_fill,
                    );
                }
                self.icons.paint_icon(
                    ui,
                    "folder-plus",
                    Rect::from_center_size(add.center(), vec2(layout::ICON_BOX, layout::ICON_BOX)),
                    self.tokens.text_secondary,
                );
                if add_response.clicked() {
                    *action = ShellAction::AddFolderPicker;
                }
                if header_response.clicked() && !add_response.clicked() {
                    state.this_pc_expanded = !state.this_pc_expanded;
                }
                let rows = flatten_tree(&state.root_folders);
                let list_rect = Rect::from_min_max(
                    Pos2::new(fly_rect.min.x + layout::PANE_TOP_PAD, header_pitch.max.y),
                    Pos2::new(
                        fly_rect.max.x - layout::PANE_BOTTOM_PAD,
                        fly_rect.max.y - layout::PANE_BOTTOM_PAD,
                    ),
                );
                let mut list_ui = ui.new_child(egui::UiBuilder::new().max_rect(list_rect));
                list_ui.set_clip_rect(list_rect);
                egui::ScrollArea::vertical()
                    .id_salt("this_pc_flyout")
                    .auto_shrink([false, false])
                    .max_height(list_rect.height())
                    .show_rows(&mut list_ui, row_h, rows.len(), |list_ui, visible| {
                for index in visible {
                    let node = &rows[index];
                    let (pitch, response) = list_ui.allocate_exact_size(
                        vec2(list_ui.available_width(), row_h),
                        Sense::click(),
                    );
                    let row = Rect::from_min_size(
                        pitch.min + vec2(layout::ROW_INSET_X, 2.0),
                        vec2(
                            (pitch.width() - layout::ROW_INSET_X * 2.0).max(0.0),
                            layout::ROW_FILL_H,
                        ),
                    );
                    let selected = state.selected_folder.as_ref() == Some(&node.path);
                    if response.hovered() && !selected {
                        list_ui.painter().rect_filled(
                            row,
                            CornerRadius::same(radii::CONTROLS),
                            if response.is_pointer_button_down_on() {
                                self.tokens.pressed_fill
                            } else {
                                self.tokens.hover_fill
                            },
                        );
                    }
                    if selected {
                        list_ui.painter().rect_filled(
                            row,
                            CornerRadius::same(radii::CONTROLS),
                            self.tokens.selected_fill,
                        );
                        list_ui.painter().rect_filled(
                            Rect::from_min_size(
                                Pos2::new(
                                    row.min.x + layout::PILL_LEFT,
                                    row.center().y - layout::PILL_H * 0.5,
                                ),
                                vec2(layout::PILL_W, layout::PILL_H),
                            ),
                            CornerRadius::same(2),
                            self.tokens.accent,
                        );
                    }
                    let indent_x = node.depth as f32 * layout::TREE_INDENT;
                    let icon_rect = Rect::from_min_size(
                        Pos2::new(
                            row.min.x + layout::ROW_PAD_X + indent_x,
                            row.center().y - layout::ICON_BOX * 0.5,
                        ),
                        vec2(layout::ICON_BOX, layout::ICON_BOX),
                    );
                    self.icons.paint_icon(
                        list_ui,
                        if node.is_missing {
                            "warning"
                        } else if node.is_expanded {
                            "folder-open"
                        } else {
                            "folder"
                        },
                        icon_rect,
                        if selected {
                            self.tokens.text_primary
                        } else {
                            self.tokens.text_secondary
                        },
                    );
                    let mut chevron_clicked = false;
                    if node.has_subfolders {
                        let chev = Rect::from_min_size(
                            Pos2::new(row.max.x - layout::ROW_PAD_X - 16.0, row.center().y - 8.0),
                            vec2(16.0, 16.0),
                        );
                        let chev_response = list_ui.interact(
                            chev,
                            list_ui.scope_id().with(("flyout-tree-chevron", &node.path)),
                            Sense::click(),
                        );
                        self.icons.paint_icon(
                            list_ui,
                            if node.is_expanded {
                                "chevron-up"
                            } else {
                                "chevron-down"
                            },
                            chev,
                            self.tokens.text_secondary,
                        );
                        if chev_response.clicked() {
                            state.toggle_node_expansion(&node.path);
                            chevron_clicked = true;
                        }
                    }
                    let reserve_right = if node.has_subfolders {
                        layout::ROW_PAD_X + 16.0 + 8.0
                    } else {
                        layout::ROW_PAD_X
                    };
                    let text_rect = Rect::from_min_max(
                        Pos2::new(header_pitch.min.x + layout::LABEL_X + indent_x, row.min.y),
                        Pos2::new(row.max.x - reserve_right, row.max.y),
                    );
                    let mut label = node.name.clone();
                    let font = FontId::proportional(typography::BODY);
                    while !label.is_empty()
                        && list_ui
                            .painter()
                            .layout_no_wrap(label.clone(), font.clone(), self.tokens.text_secondary)
                            .size()
                            .x
                            > text_rect.width()
                    {
                        label.pop();
                    }
                    if label.len() < node.name.len() {
                        label.push('…');
                    }
                    let galley =
                        list_ui
                            .painter()
                            .layout_no_wrap(label, font, self.tokens.text_secondary);
                    list_ui.painter().galley(
                        Pos2::new(text_rect.min.x, row.center().y - galley.size().y * 0.5),
                        galley,
                        if selected {
                            self.tokens.text_primary
                        } else {
                            self.tokens.text_secondary
                        },
                    );
                    let response = response.on_hover_text(node.path.display().to_string());
                    if response.clicked() && !chevron_clicked {
                        if node.has_subfolders {
                            state.toggle_node_expansion(&node.path);
                        } else {
                            state.selected_folder = Some(node.path.clone());
                            state.tree_flyout_open = false;
                            *action = ShellAction::SelectFolder(node.path.clone());
                        }
                    }
                }
            });
            });
    }

    fn render_titlebar(
        &self,
        ui: &mut Ui,
        rect: Rect,
        state: &mut ShellState,
        title_summary: Option<&str>,
        _history_stats: Option<&(String, usize)>,
    ) -> ShellAction {
        let mut action = ShellAction::None;
        let paint_focus = |painter: &egui::Painter, r: Rect, cr: CornerRadius, focused: bool| {
            if focused {
                painter.rect_stroke(
                    r.expand(2.0),
                    cr,
                    Stroke::new(2.0, self.tokens.accent),
                    StrokeKind::Outside,
                );
            }
        };

        ui.painter()
            .rect_filled(rect, CornerRadius::ZERO, self.tokens.chrome_bg);
        ui.painter().hline(
            rect.min.x..=rect.max.x,
            rect.max.y - 0.5,
            Stroke::new(1.0, self.tokens.divider),
        );

        let cy = rect.center().y;
        let mut left_cursor = rect.min.x + 12.0;

        let ham_r = Rect::from_min_size(Pos2::new(left_cursor, cy - 17.0), vec2(34.0, 34.0));
        // The titlebar hamburger expands/collapses the sidebar in place
        // (Trakt-style); it no longer opens the old modal popup.
        let ham_open = !state.is_nav_collapsed;
        let ham_resp = ui
            .allocate_rect(ham_r, Sense::click())
            .on_hover_text("Menu")
            .on_hover_cursor(CursorIcon::PointingHand);
        if ham_resp.hovered() {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }
        if ham_open {
            ui.painter()
                .rect_filled(ham_r, CornerRadius::same(8), self.tokens.soft_accent);
        } else if ham_resp.hovered() {
            ui.painter()
                .rect_filled(ham_r, CornerRadius::same(8), self.tokens.hover_fill);
        }
        paint_focus(ui.painter(), ham_r, CornerRadius::same(8), ham_resp.has_focus());
        let h_col = if ham_open {
            self.tokens.accent
        } else if ham_resp.hovered() {
            self.tokens.text_primary
        } else {
            self.tokens.text_secondary
        };
        for dy in [-4.5_f32, 0.0, 4.5] {
            ui.painter().line_segment(
                [Pos2::new(ham_r.center().x - 6.5, cy + dy), Pos2::new(ham_r.center().x + 6.5, cy + dy)],
                Stroke::new(1.7, h_col),
            );
        }
        if ham_resp.clicked() {
            state.theme_modal_open = false;
            state.close_popup();
            state.toggle_nav_collapsed();
        }
        left_cursor = ham_r.max.x + 6.0;

        let file_r = Rect::from_min_size(Pos2::new(left_cursor, cy - 16.0), vec2(42.0, 32.0));
        let is_file_open = state.active_popup == Some(ActivePopupMenu::File);
        let file_resp = ui
            .allocate_rect(file_r, Sense::click())
            .on_hover_text("File")
            .on_hover_cursor(CursorIcon::PointingHand);
        if file_resp.hovered() {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }
        if is_file_open {
            ui.painter()
                .rect_filled(file_r, CornerRadius::same(8), self.tokens.soft_accent);
        } else if file_resp.hovered() {
            ui.painter()
                .rect_filled(file_r, CornerRadius::same(8), self.tokens.hover_fill);
        }
        paint_focus(ui.painter(), file_r, CornerRadius::same(8), file_resp.has_focus());
        ui.painter().text(
            file_r.center(),
            Align2::CENTER_CENTER,
            "File",
            FontId::proportional(13.0),
            if is_file_open {
                self.tokens.accent
            } else if file_resp.hovered() {
                self.tokens.text_primary
            } else {
                self.tokens.text_secondary
            },
        );
        if file_resp.clicked() {
            state.theme_modal_open = false;
            state.file_menu_pos = Pos2::new(file_r.min.x, rect.max.y + 4.0);
            state.recent_submenu_open = false;
            state.toggle_popup(ActivePopupMenu::File);
        }
        left_cursor = file_r.max.x + 8.0;

        let this_pc_active: bool = ui
            .ctx()
            .data(|d| d.get_temp(egui::Id::new("valor_this_pc_main_view")))
            .unwrap_or(false);
        let page_title = if state.selected_folder.is_some() || this_pc_active {
            "Folders"
        } else {
            match state.selected_nav {
                NavItem::Home => "Home",
                NavItem::Library => match state.library_subview {
                    crate::shell_state::LibrarySubView::Category => "Library",
                    crate::shell_state::LibrarySubView::Folders => "Folders",
                    crate::shell_state::LibrarySubView::Favourites => "Favourites",
                },
                NavItem::Music => "Music",
                NavItem::Playlists => "Playlists",
                NavItem::Servers => "Network",
                NavItem::History => "History",
                NavItem::Scans => "Scans",
                NavItem::Stats => "Stats",
                NavItem::Theme => "Themes",
                NavItem::Settings => "Settings",
            }
        };
        if rect.width() >= 520.0 {
            let tg = ui.painter().layout_no_wrap(
                page_title.to_string(),
                FontId::proportional(14.0),
                self.tokens.text_primary,
            );
            let tw = tg.size().x;
            let tp = Pos2::new(left_cursor, cy - tg.size().y * 0.5);
            ui.painter().galley(tp, tg.clone(), self.tokens.text_primary);
            ui.painter().galley(Pos2::new(tp.x + 0.35, tp.y), tg, self.tokens.text_primary);
            left_cursor += tw + 10.0;

            if rect.width() >= 900.0 {
                if let Some(summary) = title_summary {
                    let sg = ui.painter().layout_no_wrap(
                        summary.to_string(),
                        FontId::proportional(12.5),
                        self.tokens.text_secondary,
                    );
                    let sw = sg.size().x;
                    ui.painter().galley(
                        Pos2::new(left_cursor, cy - sg.size().y * 0.5),
                        sg,
                        self.tokens.text_secondary,
                    );
                    left_cursor += sw + 14.0;
                }
            }
        }

        let btn_w = dimensions::WINDOW_BUTTON_WIDTH;
        let close_rect = Rect::from_min_size(
            Pos2::new(rect.max.x - btn_w, rect.min.y),
            vec2(btn_w, rect.height()),
        );
        let max_rect = close_rect.translate(vec2(-btn_w, 0.0));
        let min_rect = max_rect.translate(vec2(-btn_w, 0.0));
        let is_maximized = ui.input(|i| i.viewport().maximized.unwrap_or(false));

        // `ui.interact` (not `allocate_rect`): allocate_rect registers the
        // rect with the layout cursor, so these three buttons advanced the
        // parent Ui's cursor far right and every control allocated AFTER
        // them (settings/cast/theme/search) landed off-screen to the right.
        // interact() hit-tests without consuming layout space.
        let min_resp = ui
            .interact(min_rect, ui.id().with("win_minimize"), Sense::click())
            .on_hover_text("Minimize")
            .on_hover_cursor(CursorIcon::PointingHand);
        let max_resp = ui
            .interact(max_rect, ui.id().with("win_maximize"), Sense::click())
            .on_hover_text(if is_maximized { "Restore" } else { "Maximize" })
            .on_hover_cursor(CursorIcon::PointingHand);
        let close_resp = ui
            .interact(close_rect, ui.id().with("win_close"), Sense::click())
            .on_hover_text(if state.settings.valor_share.run_in_background && state.settings.valor_share.enabled { "Hide to tray" } else { "Quit Valor" })
            .on_hover_cursor(CursorIcon::PointingHand);

        for (response, area) in [(&min_resp, min_rect), (&max_resp, max_rect)] {
            if response.hovered() || response.is_pointer_button_down_on() {
                ui.painter().rect_filled(
                    area,
                    CornerRadius::ZERO,
                    if response.is_pointer_button_down_on() {
                        self.tokens.pressed_fill
                    } else {
                        self.tokens.hover_fill
                    },
                );
            }
            paint_focus(ui.painter(), area.shrink(4.0), CornerRadius::same(6), response.has_focus());
        }
        if min_resp.clicked() {
            action = ShellAction::MinimizeWindow;
        }
        if max_resp.clicked() {
            action = ShellAction::ToggleMaximizeWindow;
        }
        if close_resp.hovered() || close_resp.is_pointer_button_down_on() {
            ui.painter().rect_filled(
                close_rect,
                CornerRadius { ne: if is_maximized { 0 } else { 12 }, ..Default::default() },
                if close_resp.is_pointer_button_down_on() {
                    self.tokens.close_pressed
                } else {
                    self.tokens.close_hover
                },
            );
        }
        if close_resp.clicked() {
            action = ShellAction::CloseWindow;
        }
        let win_col = |hov: bool| {
            if hov {
                self.tokens.text_primary
            } else {
                self.tokens.text_secondary
            }
        };
        let mm = min_rect.center();
        ui.painter().hline(
            (mm.x - 5.0)..=(mm.x + 5.0),
            mm.y.floor() + 0.5,
            Stroke::new(1.5, win_col(min_resp.hovered())),
        );
        let xm = max_rect.center();
        if is_maximized {
            ui.painter().rect_stroke(
                Rect::from_min_size(Pos2::new(xm.x - 3.0, xm.y - 5.0), vec2(8.0, 8.0)),
                CornerRadius::ZERO,
                Stroke::new(1.3, win_col(max_resp.hovered())),
                StrokeKind::Inside,
            );
            ui.painter().line_segment(
                [Pos2::new(xm.x - 5.0, xm.y - 3.0), Pos2::new(xm.x - 5.0, xm.y + 5.0)],
                Stroke::new(1.3, win_col(max_resp.hovered())),
            );
            ui.painter().line_segment(
                [Pos2::new(xm.x - 5.0, xm.y + 5.0), Pos2::new(xm.x + 3.0, xm.y + 5.0)],
                Stroke::new(1.3, win_col(max_resp.hovered())),
            );
        } else {
            ui.painter().rect_stroke(
                Rect::from_center_size(xm, vec2(9.0, 9.0)),
                CornerRadius::ZERO,
                Stroke::new(1.3, win_col(max_resp.hovered())),
                StrokeKind::Inside,
            );
        }
        let cm = close_rect.center();
        let ccol = if close_resp.hovered() {
            Color32::WHITE
        } else {
            self.tokens.text_secondary
        };
        ui.painter()
            .line_segment([cm + vec2(-4.5, -4.5), cm + vec2(4.5, 4.5)], Stroke::new(1.5, ccol));
        ui.painter()
            .line_segment([cm + vec2(4.5, -4.5), cm + vec2(-4.5, 4.5)], Stroke::new(1.5, ccol));

        let mut right_cursor = min_rect.min.x - 8.0;
        ui.painter().vline(
            right_cursor,
            (cy - 10.0)..=(cy + 10.0),
            Stroke::new(1.0, self.tokens.divider),
        );
        right_cursor -= 8.0;

        let settings_r = Rect::from_min_size(Pos2::new(right_cursor - 34.0, cy - 17.0), vec2(34.0, 34.0));
        let settings_active = state.settings_modal_open;
        let settings_resp = ui
            .allocate_rect(settings_r, Sense::click())
            .on_hover_text("Settings");
        if settings_resp.hovered() {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }
        if settings_active {
            ui.painter()
                .rect_filled(settings_r, CornerRadius::same(8), self.tokens.soft_accent);
        } else if settings_resp.hovered() {
            ui.painter()
                .rect_filled(settings_r, CornerRadius::same(8), self.tokens.hover_fill);
        }
        paint_focus(ui.painter(), settings_r, CornerRadius::same(8), settings_resp.has_focus());
        self.icons.paint_icon(
            ui,
            "settings",
            Rect::from_center_size(settings_r.center(), vec2(17.0, 17.0)),
            if settings_active {
                self.tokens.accent
            } else if settings_resp.hovered() {
                self.tokens.text_primary
            } else {
                self.tokens.text_secondary
            },
        );
        if settings_resp.clicked() {
            state.theme_modal_open = false;
            state.close_popup();
            state.settings_modal_open = !state.settings_modal_open;
        }
        right_cursor = settings_r.min.x - 4.0;

        let cast_active = state.cast_modal_open
            || state.cast_snapshot.stage != valor_cast::CastPrepStage::Idle;
        let cast_r = Rect::from_min_size(Pos2::new(right_cursor - 34.0, cy - 17.0), vec2(34.0, 34.0));
        let cast_tip = if let Some(ref dev) = state.cast_snapshot.device {
            if state.cast_snapshot.stage != valor_cast::CastPrepStage::Idle {
                format!("Casting to {} ({})", dev.name, dev.protocol.label())
            } else {
                "Casting Devices".to_string()
            }
        } else {
            "Casting Devices".to_string()
        };
        let cast_resp = ui
            .allocate_rect(cast_r, Sense::click())
            .on_hover_text(cast_tip)
            .on_hover_cursor(CursorIcon::PointingHand);
        if cast_resp.hovered() {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }
        if cast_active {
            ui.painter()
                .rect_filled(cast_r, CornerRadius::same(8), self.tokens.soft_accent);
        } else if cast_resp.hovered() {
            ui.painter()
                .rect_filled(cast_r, CornerRadius::same(8), self.tokens.hover_fill);
        }
        paint_focus(ui.painter(), cast_r, CornerRadius::same(8), cast_resp.has_focus());
        crate::cnx_kit::draw_cnx_icon(
            ui.painter(),
            Rect::from_center_size(cast_r.center(), vec2(17.0, 17.0)),
            crate::cnx_kit::CnxIcon::Cast,
            if cast_active {
                self.tokens.accent
            } else if cast_resp.hovered() {
                self.tokens.text_primary
            } else {
                self.tokens.text_secondary
            },
            1.7,
        );
        if cast_resp.clicked() {
            state.settings_modal_open = false;
            state.theme_modal_open = false;
            state.close_popup();
            state.cast_target_path = None;
            state.cast_modal_open = !state.cast_modal_open;
            if state.cast_modal_open {
                state.cast_actions.push(crate::cast_ui::CastUiAction::Rescan);
            }
        }
        right_cursor = cast_r.min.x - 4.0;

        let theme_r = Rect::from_min_size(Pos2::new(right_cursor - 34.0, cy - 17.0), vec2(34.0, 34.0));
        let theme_active = state.theme_modal_open;
        let theme_resp = ui
            .allocate_rect(theme_r, Sense::click())
            .on_hover_text("Accent theme & mode");
        if theme_resp.hovered() {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }
        if theme_active {
            ui.painter()
                .rect_filled(theme_r, CornerRadius::same(8), self.tokens.soft_accent);
        } else if theme_resp.hovered() {
            ui.painter()
                .rect_filled(theme_r, CornerRadius::same(8), self.tokens.hover_fill);
        }
        paint_focus(ui.painter(), theme_r, CornerRadius::same(8), theme_resp.has_focus());
        self.icons.paint_icon(
            ui,
            "nav.theme",
            Rect::from_center_size(theme_r.center(), vec2(17.0, 17.0)),
            if theme_active {
                self.tokens.accent
            } else if theme_resp.hovered() {
                self.tokens.text_primary
            } else {
                self.tokens.text_secondary
            },
        );
        if theme_resp.clicked() {
            state.settings_modal_open = false;
            state.close_popup();
            state.titlebar_popup_anchor = Pos2::new(theme_r.max.x, rect.max.y + 6.0);
            state.theme_modal_open = !state.theme_modal_open;
        }
        right_cursor = theme_r.min.x - 8.0;
        if right_cursor - left_cursor > 340. {
            let stream = Rect::from_min_size(Pos2::new(right_cursor - 34., cy - 17.), vec2(34.,34.));
            if stream_button(ui, stream, self.tokens) {
                state.close_popup();
                action = ShellAction::OpenNetworkStreamDialog;
            }
            right_cursor = stream.left() - 4.;
        }

        let show_titlebar_view_sort = state.selected_nav == NavItem::Library
            && state.selected_folder.is_none()
            && !this_pc_active
            && state.selected_series.is_none();

        if show_titlebar_view_sort {
            ui.painter().vline(
                right_cursor,
                (cy - 10.0)..=(cy + 10.0),
                Stroke::new(1.0, self.tokens.divider),
            );
            right_cursor -= 8.0;

            let series = matches!(state.library_tab, crate::view_models::LibraryTab::Series | crate::view_models::LibraryTab::Movies);
            let gl_w = if series { 105.0 } else { 72.0 };
            let tools_right = right_cursor;
            let gl_r = Rect::from_min_size(Pos2::new(right_cursor - gl_w - 80., cy - 17.0), vec2(gl_w, 34.0));
            ui.painter().rect(
                gl_r,
                CornerRadius::same(10),
                self.tokens.field_fill,
                Stroke::new(1.0, self.tokens.divider),
                StrokeKind::Inside,
            );
            let list = state.library_view == crate::view_models::ViewMode::List;
            let view_key = if list { 1 } else if series && state.series_tiles { 2 } else { 0 };
            let mut view_slots: Vec<(bool, &str, &str, Rect, egui::Response, bool)> = Vec::new();
            let mut view_active_rect = None;
            for (idx, (is_list, ico_name, tip)) in
                [(false, "view-grid", "Grid view"), (true, "view-list", "List view"),
                 (false, "film-strip", "Poster tiles")]
                    .into_iter().take(if series { 3 } else { 2 })
                    .enumerate()
            {
                let active = idx == view_key;
                let br = Rect::from_min_size(
                    Pos2::new(gl_r.min.x + 3.0 + idx as f32 * 33.0, gl_r.min.y + 3.0),
                    vec2(32.0, 28.0),
                );
                let b_resp = ui
                    .allocate_rect(br, Sense::click())
                    .on_hover_text(tip)
                    .on_hover_cursor(CursorIcon::PointingHand);
                if b_resp.hovered() {
                    ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                }
                if active {
                    view_active_rect = Some(br);
                } else if b_resp.hovered() {
                    ui.painter()
                        .rect_filled(br, CornerRadius::same(7), self.tokens.hover_fill);
                }
                view_slots.push((is_list, ico_name, tip, br, b_resp, active));
            }
            if let Some(glide_r) = crate::ui_helpers::arke_glide_rect(
                ui,
                egui::Id::new("valor_view_toggle_glide"),
                Some(view_key),
                view_active_rect,
                state.settings_reduce_motion,
            ) {
                // Solid accent pill like the library tabs (was soft tint).
                ui.painter()
                    .rect_filled(glide_r, CornerRadius::same(7), self.tokens.accent);
            }
            for (is_list, ico_name, _tip, br, b_resp, active) in view_slots {
                paint_focus(ui.painter(), br, CornerRadius::same(7), b_resp.has_focus());
                self.icons.paint_icon(
                    ui,
                    ico_name,
                    Rect::from_center_size(br.center(), vec2(15.0, 15.0)),
                    if active {
                        self.tokens.text_on_accent
                    } else if b_resp.hovered() {
                        self.tokens.text_primary
                    } else {
                        self.tokens.text_secondary
                    },
                );
                if b_resp.clicked() {
                    if series { state.series_tiles = ico_name == "film-strip"; }
                    state.library_view = if is_list {
                        crate::view_models::ViewMode::List
                    } else {
                        crate::view_models::ViewMode::Grid
                    };
                    state.this_pc_view = if is_list {
                        crate::shell_state::ThisPcViewMode::Details
                    } else {
                        crate::shell_state::ThisPcViewMode::Icons
                    };
                    state.settings.library_view_mode = if is_list {
                        "list".to_string()
                    } else {
                        "grid".to_string()
                    };
                    let _ = state.settings.save();
                }
            }
            right_cursor = tools_right;

            let sf_w = 72.0;
            let sf_r = Rect::from_min_size(Pos2::new(right_cursor - sf_w, cy - 17.0), vec2(sf_w, 34.0));
            let sort_r = Rect::from_min_size(Pos2::new(sf_r.min.x + 3.0, sf_r.min.y + 3.0), vec2(32.0, 28.0));
            let sort_open = state.active_popup == Some(ActivePopupMenu::Sort);
            let sort_resp = ui
                .allocate_rect(sort_r, Sense::click())
                .on_hover_text("Sort")
                .on_hover_cursor(CursorIcon::PointingHand);
            if sort_resp.hovered() {
                ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
            }
            if sort_open {
                ui.painter()
                    .rect_filled(sort_r, CornerRadius::same(7), self.tokens.soft_accent);
            } else if sort_resp.hovered() {
                ui.painter()
                    .rect_filled(sort_r, CornerRadius::same(7), self.tokens.hover_fill);
            }
            paint_focus(ui.painter(), sort_r, CornerRadius::same(7), sort_resp.has_focus());
            self.icons.paint_icon(
                ui,
                "sort",
                Rect::from_center_size(sort_r.center(), vec2(15.0, 15.0)),
                if sort_open {
                    self.tokens.accent
                } else {
                    self.tokens.text_secondary
                },
            );
            if sort_resp.clicked() {
                state.theme_modal_open = false;
                state.titlebar_popup_anchor = Pos2::new(sort_r.min.x, rect.max.y + 6.0);
                state.toggle_popup(ActivePopupMenu::Sort);
            }

            let filter_r = Rect::from_min_size(
                Pos2::new(sort_r.max.x + 2.0, sf_r.min.y + 3.0),
                vec2(32.0, 28.0),
            );
            let filter_open = state.active_popup == Some(ActivePopupMenu::Filter);
            let filter_active = filter_open || state.filter_choice.is_active();
            let filter_resp = ui
                .allocate_rect(filter_r, Sense::click())
                .on_hover_text("Filter & tools");
            if filter_resp.hovered() {
                ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
            }
            paint_focus(ui.painter(), filter_r, CornerRadius::same(7), filter_resp.has_focus());
            self.icons.paint_icon(
                ui,
                "filter",
                Rect::from_center_size(filter_r.center(), vec2(20.0, 20.0)),
                if filter_active {
                    self.tokens.accent
                } else {
                    self.tokens.text_secondary
                },
            );
            if filter_resp.clicked() {
                state.theme_modal_open = false;
                state.titlebar_popup_anchor = Pos2::new(filter_r.min.x, rect.max.y + 6.0);
                state.toggle_popup(ActivePopupMenu::Filter);
            }
            right_cursor = gl_r.min.x - 10.0;
        } else {
            right_cursor -= 2.0;
        }

        state.music_toolbar = state.selected_nav == NavItem::Music
            && !state.settings_modal_open && right_cursor - left_cursor >= 284.;
        if state.music_toolbar {
            let space = right_cursor - left_cursor;
            let width = (space - if space >= 565. { 184. } else { 48. }).min(420.);
            let tools = Rect::from_min_size(Pos2::new(left_cursor, cy - 17.), vec2(width, 34.));
            self.music_toolbar(ui, state, tools);
            left_cursor = tools.right() + 8.;
        }
        let compact_search = rect.width() < 740.0 || (state.music_toolbar && right_cursor - left_cursor < 168.);
        let search_w = if compact_search {
            34.0
        } else if rect.width() < 960.0 {
            170.0_f32.min((right_cursor - left_cursor - 20.0).max(34.0))
        } else {
            ((right_cursor - left_cursor) * 0.42).clamp(170.0, 320.0)
        };
        let search_r = Rect::from_min_size(
            Pos2::new((right_cursor - search_w).max(left_cursor + 4.0), cy - 17.0),
            vec2(search_w, dimensions::SEARCH_HEIGHT),
        );
        ui.ctx()
            .data_mut(|d| d.insert_temp(egui::Id::new("valor_search_bar_rect"), search_r));

        if search_w <= 42.0 {
            let s_open = state.active_popup == Some(ActivePopupMenu::SmallSearch)
                || !state.search_query.is_empty();
            let s_resp = ui
                .allocate_rect(search_r, Sense::click())
                .on_hover_text("Search (Ctrl+K)");
            if s_resp.hovered() {
                ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
            }
            ui.painter().rect(
                search_r,
                CornerRadius::same(10),
                if s_open {
                    self.tokens.soft_accent
                } else {
                    self.tokens.field_fill
                },
                Stroke::new(
                    1.0,
                    if s_open {
                        self.tokens.accent
                    } else {
                        self.tokens.divider
                    },
                ),
                StrokeKind::Inside,
            );
            paint_focus(ui.painter(), search_r, CornerRadius::same(10), s_resp.has_focus());
            self.icons.paint_icon(
                ui,
                "search",
                Rect::from_center_size(search_r.center(), vec2(15.0, 15.0)),
                if s_open {
                    self.tokens.accent
                } else {
                    self.tokens.text_secondary
                },
            );
            if s_resp.clicked() {
                state.theme_modal_open = false;
                state.titlebar_popup_anchor = Pos2::new(search_r.min.x, rect.max.y + 6.0);
                state.toggle_popup(ActivePopupMenu::SmallSearch);
                if state.active_popup == Some(ActivePopupMenu::SmallSearch) {
                    state.request_search_focus = true;
                }
            }
        } else {
            // Default theme parity with Netflix: the wide titlebar field is
            // a launcher for the centered modal search (red ring + results
            // card), not an inline editor with an anchored dropdown.
            // Clicking (or focusing) it opens SmallSearch, which owns the
            // real input via `render_search_header_input`.
            let launcher_resp = ui.allocate_rect(search_r, Sense::click());
            if launcher_resp.clicked() || launcher_resp.has_focus() {
                state.theme_modal_open = false;
                state.active_popup = Some(ActivePopupMenu::SmallSearch);
                state.request_search_focus = true;
                state.search_dropdown_dismissed = false;
            }
            if launcher_resp.hovered() {
                ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
            }
            ui.painter().rect_filled(
                search_r,
                CornerRadius::same(10),
                self.tokens.field_fill,
            );
            ui.painter().rect_stroke(
                search_r,
                CornerRadius::same(10),
                Stroke::new(
                    if state.search_focused { 2.0 } else { 1.0 },
                    if state.search_focused {
                        self.tokens.accent
                    } else {
                        self.tokens.field_border
                    },
                ),
                StrokeKind::Inside,
            );
            let search_icon_r = Rect::from_min_size(
                Pos2::new(search_r.min.x + 10.0, cy - 7.5),
                vec2(15.0, 15.0),
            );
            self.icons
                .paint_icon(ui, "search", search_icon_r, self.tokens.text_tertiary);

            let show_ctrl_k = rect.width() >= 900.0 && search_w >= 210.0;
            let right_inset = if !state.search_query.is_empty() {
                26.0
            } else if show_ctrl_k && !state.search_focused {
                54.0
            } else {
                10.0
            };
            let text_input_rect = Rect::from_min_max(
                Pos2::new(search_icon_r.max.x + 7.0, cy - 10.0),
                Pos2::new((search_r.max.x - right_inset).max(search_icon_r.max.x + 30.0), cy + 10.0),
            );
            let mut text_ui = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(text_input_rect)
                    .layout(Layout::left_to_right(Align::Center)),
            );
            let edit_id = text_ui.scope_id().with("titlebar_search");
            // The field mirrors the shared query but is never edited in
            // place: focus/typing hands off to the centered modal (which
            // renders the same `state.search_query`). Requested focus from
            // the sidebar Search row opens the modal directly.
            if state.request_search_focus && state.active_popup != Some(ActivePopupMenu::SmallSearch) {
                state.active_popup = Some(ActivePopupMenu::SmallSearch);
                state.search_dropdown_dismissed = false;
            }
            let edit_resp = text_ui.add(
                egui::TextEdit::singleline(&mut state.search_query)
                    .id(edit_id)
                    .hint_text("Search")
                    .font(FontId::proportional(13.0))
                    .text_color(self.tokens.text_primary)
                    .margin(egui::Margin::ZERO)
                    .align(egui::Align2::LEFT_CENTER)
                    .frame(egui::Frame::NONE),
            );
            if !state.search_query.is_empty() {
                let clear_r = Rect::from_min_size(
                    Pos2::new(search_r.right() - 24.0, cy - 9.0),
                    vec2(18.0, 18.0),
                );
                let clear_resp = ui
                    .allocate_rect(clear_r, Sense::click())
                    .on_hover_cursor(CursorIcon::PointingHand);
                ui.painter().text(
                    clear_r.center(),
                    Align2::CENTER_CENTER,
                    "×",
                    FontId::proportional(14.0),
                    if clear_resp.hovered() {
                        self.tokens.text_primary
                    } else {
                        self.tokens.text_secondary
                    },
                );
                if clear_resp.clicked() {
                    state.search_query.clear();
                    state.search_dropdown_dismissed = false;
                }
            } else if show_ctrl_k && state.search_query.is_empty() && !edit_resp.has_focus() {
                let chip_r = Rect::from_min_size(
                    Pos2::new(search_r.right() - 48.0, cy - 9.0),
                    vec2(40.0, 18.0),
                );
                ui.painter().rect(
                    chip_r,
                    CornerRadius::same(4),
                    self.tokens.chrome_bg,
                    Stroke::new(1.0, self.tokens.divider),
                    StrokeKind::Inside,
                );
                ui.painter().text(
                    chip_r.center(),
                    Align2::CENTER_CENTER,
                    "Ctrl K",
                    FontId::proportional(10.0),
                    self.tokens.text_secondary,
                );
            }
            // Focus/typing in the titlebar field hands off to the centered
            // modal (same shared query); the field itself is a mirror.
            if edit_resp.has_focus() && state.active_popup != Some(ActivePopupMenu::SmallSearch) {
                state.active_popup = Some(ActivePopupMenu::SmallSearch);
                state.request_search_focus = true;
                state.search_dropdown_dismissed = false;
            }
            if edit_resp.changed() {
                state.active_popup = Some(ActivePopupMenu::SmallSearch);
                state.request_search_focus = true;
                state.search_dropdown_dismissed = false;
                action = ShellAction::Search(state.search_query.clone());
            }
            state.search_focused = edit_resp.has_focus()
                || state.active_popup == Some(ActivePopupMenu::SmallSearch);
        }

        let gap_for_tabs = (search_r.min.x - 10.0 - left_cursor).max(0.0);
        let mut drew_lib_tabs = false;
        let this_pc_active: bool = ui
            .ctx()
            .data(|d| d.get_temp(egui::Id::new("valor_this_pc_main_view")))
            .unwrap_or(false);
        let on_library_or_this_pc = !state.settings_modal_open
            && state.selected_nav == NavItem::Library
            && state.library_subview != crate::shell_state::LibrarySubView::Favourites
            && (state.library_subview == crate::shell_state::LibrarySubView::Category
                || state.library_subview == crate::shell_state::LibrarySubView::Folders
                || state.selected_folder.is_some()
                || this_pc_active);
        let tabs = [
            (crate::view_models::LibraryTab::Movies, "Movies"),
            (crate::view_models::LibraryTab::Series, "Series"),
            (crate::view_models::LibraryTab::Playlists, "Playlists"),
            (crate::view_models::LibraryTab::Videos, "Videos"),
        ];
        if on_library_or_this_pc && gap_for_tabs >= 216.0 {
            drew_lib_tabs = true;
            let track_w = gap_for_tabs.min(268.0);
            let track_r = Rect::from_min_size(
                Pos2::new(left_cursor, cy - 17.0),
                vec2(track_w, 34.0),
            );
            ui.painter().rect(
                track_r,
                CornerRadius::same(10),
                self.tokens.field_fill,
                Stroke::new(1.0, self.tokens.divider),
                StrokeKind::Inside,
            );
            let seg_w = (track_w - 6.0) / 4.0;
            let is_category_mode = state.selected_nav == NavItem::Library
                && state.library_subview == crate::shell_state::LibrarySubView::Category
                && state.selected_folder.is_none();
            let mut seg_slots: Vec<(crate::view_models::LibraryTab, &str, Rect, egui::Response, bool)> =
                Vec::with_capacity(tabs.len());
            let mut active_tab_key = None;
            let mut active_tab_rect = None;

            for (idx, (tab, lbl)) in tabs.into_iter().enumerate() {
                let sr = Rect::from_min_size(
                    Pos2::new(track_r.min.x + 3.0 + idx as f32 * seg_w, track_r.min.y + 3.0),
                    vec2(seg_w, 28.0),
                );
                let resp = ui.allocate_rect(sr, Sense::click());
                if resp.hovered() {
                    ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                }
                let active = is_category_mode && state.library_tab == tab;
                if active {
                    active_tab_key = Some(tab);
                    active_tab_rect = Some(sr);
                } else if resp.hovered() {
                    ui.painter()
                        .rect_filled(sr, CornerRadius::same(7), self.tokens.hover_fill);
                }
                seg_slots.push((tab, lbl, sr, resp, active));
            }

            if let Some(glide_r) = crate::ui_helpers::arke_glide_rect(
                ui,
                egui::Id::new("valor_titlebar_lib_tabs_glide"),
                active_tab_key,
                active_tab_rect,
                state.settings_reduce_motion,
            ) {
                ui.painter()
                    .rect_filled(glide_r, CornerRadius::same(7), self.tokens.accent);
            }

            for (idx, (tab, lbl, sr, resp, active)) in seg_slots.into_iter().enumerate() {
                paint_focus(ui.painter(), sr, CornerRadius::same(7), resp.has_focus());
                ui.painter().text(
                    sr.center(),
                    Align2::CENTER_CENTER,
                    lbl,
                    FontId::proportional(12.5),
                    if active {
                        self.tokens.text_on_accent
                    } else if resp.hovered() {
                        self.tokens.text_primary
                    } else {
                        self.tokens.text_secondary
                    },
                );
                if resp.has_focus() {
                    if ui.input(|i| i.key_pressed(Key::ArrowRight)) {
                        let next_idx = (idx + 1) % tabs.len();
                        state.selected_nav = NavItem::Library;
                        state.library_subview = crate::shell_state::LibrarySubView::Category;
                        state.selected_folder = None;
                        state.library_tab = tabs[next_idx].0;
                        state.library_tab_user_picked = true;
                        state.selected_series = None;
                    } else if ui.input(|i| i.key_pressed(Key::ArrowLeft)) {
                        let prev_idx = (idx + tabs.len() - 1) % tabs.len();
                        state.selected_nav = NavItem::Library;
                        state.library_subview = crate::shell_state::LibrarySubView::Category;
                        state.selected_folder = None;
                        state.library_tab = tabs[prev_idx].0;
                        state.library_tab_user_picked = true;
                        state.selected_series = None;
                    }
                }
                if resp.clicked() || (resp.has_focus() && ui.input(|i| i.key_pressed(Key::Enter))) {
                    state.selected_nav = NavItem::Library;
                    state.library_subview = crate::shell_state::LibrarySubView::Category;
                    state.selected_folder = None;
                    state.library_tab = tab;
                    state.library_tab_user_picked = true;
                    state.selected_series = None;
                    ui.ctx()
                        .data_mut(|d| d.insert_temp(egui::Id::new("valor_this_pc_main_view"), false));
                }
            }
            left_cursor = track_r.max.x + 8.0;
        }

        if search_r.min.x > left_cursor + 4.0 {
            let drag_rect = Rect::from_min_max(
                Pos2::new(left_cursor, rect.min.y),
                Pos2::new(search_r.min.x, rect.max.y),
            );
            let drag_resp = ui.allocate_rect(drag_rect, Sense::click_and_drag());
            if drag_resp.drag_started() {
                ui.ctx().send_viewport_cmd(egui::ViewportCommand::StartDrag);
            }
            if drag_resp.double_clicked() {
                action = ShellAction::ToggleMaximizeWindow;
            }
        }

        ui.ctx()
            .data_mut(|d| d.insert_temp(egui::Id::new("valor_titlebar_has_lib_tabs"), drew_lib_tabs));
        action
    }

    fn music_toolbar(&self, ui: &mut Ui, state: &mut ShellState, tools: Rect) {
        let compact = tools.width() < 376.;
        let view_width = if compact { 58. } else { 72. };
        let t = self.tokens;
        let play = Rect::from_min_size(
            Pos2::new(tools.right() - view_width - 40., tools.top()),
            vec2(34., 34.),
        );
        let tabs = Rect::from_min_max(tools.min, Pos2::new(play.left() - 5., tools.bottom()));
        let views = Rect::from_min_max(
            Pos2::new(tools.right() - view_width, tools.top()),
            tools.max,
        );
        for (group, strip, count, selected) in [
            (0, tabs, 4, state.music_tab),
            (1, views, 2, usize::from(!state.music_grid)),
        ] {
            ui.painter().rect(
                strip,
                10,
                t.field_fill,
                Stroke::new(1., t.divider),
                StrokeKind::Inside,
            );
            let w = (strip.width() - 6.) / count as f32;
            let slot = |i: usize| {
                Rect::from_min_size(strip.min + vec2(3. + i as f32 * w, 3.), vec2(w, 28.))
            };
            if let Some(active) = crate::ui_helpers::arke_glide_rect(
                ui,
                egui::Id::new(("music_tools", group)),
                Some(selected),
                Some(slot(selected)),
                state.settings_reduce_motion,
            ) {
                ui.painter().rect_filled(active, 7, t.accent);
            }
            for i in 0..count {
                let r = slot(i);
                let color = if selected == i {
                    t.text_on_accent
                } else {
                    t.text_secondary
                };
                let label = if group == 0 {
                    ["Tracks", "Favourites", "Queue", "Playlists"][i]
                } else {
                    ["Grid", "List"][i]
                };
                if group == 0 && w >= 65. {
                    ui.painter().text(
                        r.center(),
                        Align2::CENTER_CENTER,
                        label,
                        FontId::proportional(12.5),
                        color,
                    );
                } else {
                    let glyph = if group == 1 {
                        ["view-grid", "view-list"][i]
                    } else {
                        ["transport.audio", "heart", "queue", "folder-plus"][i]
                    };
                    self.icons.paint_icon(
                        ui,
                        glyph,
                        Rect::from_center_size(r.center(), vec2(17., 17.)),
                        color,
                    );
                }
                let response = ui
                    .interact(r, ui.id().with(("music_tools", group, i)), Sense::click())
                    .on_hover_cursor(CursorIcon::PointingHand);
                response.widget_info(|| {
                    egui::WidgetInfo::selected(egui::WidgetType::Button, true, i == selected, label)
                });
                if response.clicked() {
                    if group == 0 {
                        state.music_tab = i;
                        state.music_inside_list = false;
                    } else {
                        state.music_grid = i == 0;
                    }
                    ui.ctx().request_repaint();
                }
            }
        }
        if state.music_tab != 3 || state.music_inside_list {
            self.icons
                .paint_icon(ui, "transport.play", play.shrink(8.), t.text_primary);
            state.music_play_all = ui
                .interact(play, ui.id().with("music_play_all"), Sense::click())
                .on_hover_cursor(CursorIcon::PointingHand)
                .clicked();
        }
    }

    fn netflix_sidebar(&self, ui: &mut Ui, rect: Rect, state: &mut ShellState,
        expanded_w: f32, expansion: f32, spread: f32) -> ShellAction {
        let x = rect.left() + dimensions::NAV_WIDTH_COLLAPSED * 0.5;
        let center = Pos2::new(x, rect.top() + 36.);
        let hit = Rect::from_center_size(center, vec2(44., 40.));
        let response = ui.interact(hit, ui.id().with("netflix_menu"), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand)
            .on_hover_text(if state.is_nav_collapsed { "Expand sidebar" } else { "Collapse sidebar" });
        let color = if response.hovered() { self.tokens.text_primary } else { self.tokens.text_secondary };
        self.icons.paint_icon(ui, "menu", Rect::from_center_size(center, vec2(22.,22.)), color);
        if expansion > 0. {
            self.icons.paint_icon(ui, "chevron-left",
                Rect::from_center_size(center + vec2(15. + 3. * expansion, 0.), vec2(18.,18.)),
                color.gamma_multiply(expansion));
        }
        if response.clicked() {
            state.close_popup();
            state.toggle_nav_collapsed();
            ui.ctx().request_repaint();
        }

        let alpha = egui::remap_clamp(rect.width(),
            dimensions::NAV_WIDTH_COLLAPSED..=expanded_w, 0.0..=1.0);
        let mut action = ShellAction::None;
        if alpha > 0. {
            let full = Rect::from_min_size(rect.min, vec2(expanded_w, rect.height()));
            let mut panel = ui.new_child(egui::UiBuilder::new().id_salt("netflix_labels").max_rect(full));
            panel.shrink_clip_rect(rect);
            if expansion < 1. { panel.disable(); }
            panel.set_opacity(alpha * (0.45 + spread * 0.55));
            panel.painter().text(Pos2::new(x + 30., center.y), Align2::LEFT_CENTER,
                "VALOR", FontId::proportional(20.), self.tokens.text_primary);
            action = self.render_expanded_sidebar(&mut panel, full, state, action, spread);
        }
        if alpha < 1. {
            let mut rail = ui.new_child(egui::UiBuilder::new().id_salt("netflix_rail").max_rect(rect));
            if expansion > 0. { rail.disable(); }
            rail.set_opacity(1. - alpha);
            let ui = &mut rail;
            let mid = rect.center().y;
            let history = state.selected_nav == NavItem::History && state.selected_folder.is_none();
            let pitch = (48.0 + spread * (rect.height() * 0.14 - 48.0).max(0.)).min(((rect.height() - 150.) / 5.).max(36.));
            let pill = Rect::from_center_size(Pos2::new(x, mid), vec2(48.0, pitch * 5. + 60.));
            if state.selected_nav != NavItem::Music { ui.painter().rect_filled(pill, 24, if history { Color32::from_rgb(35, 24, 31) } else { self.tokens.chrome_bg }); }
            let pc = egui::Id::new("valor_this_pc_main_view");
            let folders = state.selected_folder.is_some() || ui.ctx().data(|d| d.get_temp::<bool>(pc)).unwrap_or(false);
            let rail_items: [(&str, &str, bool, f32); 7] = [
                ("search", "Search", state.search_focused, mid-2.5*pitch),
                ("home", "Home", !folders && state.selected_nav == NavItem::Home, mid-1.5*pitch),
                ("nav.library", "Library", !folders && state.selected_nav == NavItem::Library, mid-0.5*pitch),
                ("transport.audio", "Music", state.selected_nav == NavItem::Music, mid+0.5*pitch),
                ("computer", "This PC", folders && !history, mid+1.5*pitch),
                ("globe", "Network", state.selected_nav == NavItem::Servers, mid+2.5*pitch),
                ("settings", "Settings", state.settings_modal_open, rect.bottom()-36.0),
            ];
            // Glide the active red disc between slots (same arke pill
            // animation as the library tabs); hover paints instantly.
            let mut rail_active_key: Option<&'static str> = None;
            let mut rail_active_rect = None;
            for (icon, _label, active, yy) in rail_items {
                if active {
                    rail_active_key = Some(icon);
                    rail_active_rect = Some(Rect::from_center_size(Pos2::new(x, yy), vec2(38.0, 38.0)));
                }
            }
            if let Some(glide_r) = crate::ui_helpers::arke_glide_rect(
                ui,
                egui::Id::new("valor_netflix_rail_glide"),
                rail_active_key,
                rail_active_rect,
                state.settings_reduce_motion,
            ) {
                ui.painter().circle_filled(glide_r.center(), glide_r.width() * 0.5, self.tokens.accent);
            }
            for (icon, label, active, y) in rail_items {
                let c = Pos2::new(x,y);
                let hit = Rect::from_center_size(c, vec2(40.0,40.0));
                let r = ui.interact(hit, ui.id().with(("netflix",icon)), Sense::click())
                    .on_hover_cursor(CursorIcon::PointingHand).on_hover_text(label);
                if !active && (r.hovered() || icon == "settings") {
                    ui.painter().circle_filled(c,19.0, if history { Color32::from_rgb(49, 31, 39) } else { self.tokens.card_fill });
                }
                let tint = if active { self.tokens.text_on_accent } else { self.tokens.text_primary };
                self.icons.paint_icon(ui, icon, hit.shrink(10.0), tint);
                if r.clicked() {
                    match icon {
                        "search" => {
                            state.titlebar_popup_anchor = Pos2::new(rect.right(),rect.top()+12.);
                            state.request_search_focus = true;
                            state.toggle_popup(ActivePopupMenu::SmallSearch);
                        }
                        "settings" => state.settings_modal_open = true,
                        _ => {
                            return edge_scroll::select(ui.ctx(), state, icon);
                        }
                    }
                }
            }
        }
        action
    }

    fn scroll_nav(&self, ui: &mut Ui, rect: Rect, required: f32, paint: impl FnOnce(&mut Ui, Rect) -> ShellAction) -> ShellAction {
        if required <= rect.height() { return paint(ui, rect); }
        let mut viewport = ui.new_child(egui::UiBuilder::new().max_rect(rect));
        viewport.shrink_clip_rect(rect);
        egui::ScrollArea::vertical().id_salt("sidebar_overflow")
            .auto_shrink([false,false]).max_height(rect.height()).show(&mut viewport, |ui| {
                let full = Rect::from_min_size(ui.cursor().min, vec2(ui.available_width(),required));
                ui.set_min_height(required);
                paint(ui,full)
            }).inner
    }

    fn render_sidebar(&self, ui:&mut Ui, rect:Rect, state:&mut ShellState)->ShellAction {
        if rect.width() >= dimensions::NAV_WIDTH_MIN {
            return self.render_expanded_sidebar(ui, rect, state, ShellAction::None, 1.);
        }
        self.scroll_nav(ui,rect,368.+48.*state.settings.media_servers.len() as f32,
            |ui,r| self.render_rail(ui,r,state))
    }

    fn render_rail(&self, ui: &mut Ui, rect: Rect, state: &mut ShellState) -> ShellAction {
        if rect.width() >= dimensions::NAV_WIDTH_MIN {
            return self.render_expanded_sidebar(ui, rect, state, ShellAction::None, 1.);
        }
        if state.selected_nav != NavItem::Music {
            ui.painter().rect_filled(rect, CornerRadius::ZERO, self.tokens.chrome_bg);
        }
        ui.painter().vline(
            rect.max.x - 0.5,
            rect.min.y..=rect.max.y,
            Stroke::new(1.0, self.tokens.divider),
        );

        let mut action = ShellAction::None;
        let sidebar_expanded = rect.width() >= dimensions::NAV_WIDTH_MIN;
        let this_pc_active: bool = sidebar_expanded
            || ui
                .ctx()
                .data(|d| d.get_temp(egui::Id::new("valor_this_pc_main_view")))
                .unwrap_or(false);

        let paint_rail_btn = |ui: &mut Ui,
                              slot_y: f32,
                              icon: &str,
                              tooltip: &str,
                              selected: bool|
         -> bool {
            let btn_size = 40.0;
            let hit = Rect::from_center_size(
                Pos2::new(rect.center().x, slot_y),
                vec2(btn_size, btn_size),
            );
            let resp = ui.allocate_rect(hit, Sense::click()).on_hover_text(tooltip);
            if resp.hovered() {
                ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
            }
            if selected {
                // The pill itself is painted by the rail glide below.
                let bar = Rect::from_min_size(
                    Pos2::new(rect.min.x, hit.center().y - 10.0),
                    vec2(3.0, 20.0),
                );
                ui.painter()
                    .rect_filled(bar, CornerRadius::same(2), self.tokens.accent);
            } else if resp.hovered() {
                ui.painter()
                    .rect_filled(hit, CornerRadius::same(10), self.tokens.hover_fill);
            }
            if resp.has_focus() {
                ui.painter().rect_stroke(
                    hit.expand(2.0),
                    CornerRadius::same(10),
                    Stroke::new(2.0, self.tokens.accent),
                    StrokeKind::Outside,
                );
            }
            self.icons.paint_icon(
                ui,
                icon,
                Rect::from_center_size(hit.center(), vec2(20.0, 20.0)),
                if selected {
                    self.tokens.accent
                } else if resp.hovered() {
                    self.tokens.text_primary
                } else {
                    self.tokens.text_secondary
                },
            );
            resp.clicked() || (resp.has_focus() && ui.input(|i| i.key_pressed(Key::Enter)))
        };

        let mut y = rect.min.y + 30.0;
        let pitch = 48.0;

        // Glide the selected pill down the rail (library-tab animation).
        {
            let rail_glide_key: Option<&'static str> = if state.selected_nav == NavItem::Home
                && state.selected_folder.is_none() && !this_pc_active {
                Some("home")
            } else if (state.selected_nav == NavItem::Library || state.selected_nav == NavItem::Playlists)
                && state.selected_folder.is_none() && !this_pc_active {
                Some("library")
            } else if state.selected_nav == NavItem::History {
                Some("history")
            } else if state.selected_nav == NavItem::Music {
                Some("music")
            } else if (state.selected_folder.is_some() || this_pc_active)
                && state.selected_folder.as_deref()
                    .and_then(crate::shell_state::parse_server_folder_path).is_none()
                && state.selected_nav != NavItem::Servers {
                Some("devices")
            } else if state.selected_nav == NavItem::Servers && state.selected_folder.is_none() {
                Some("network")
            } else {
                state.selected_folder.as_deref()
                    .and_then(crate::shell_state::parse_server_folder_path)
                    .map(|_| "server")
            };
            let rail_slot_y = |key: &str| -> f32 {
                let yy = rect.min.y + 30.0;
                match key {
                    "home" => yy + pitch,
                    "library" => yy + pitch * 2.,
                    "music" => yy + pitch * 3.,
                    "devices" => yy + pitch * 4.,
                    "network" => yy + pitch * 5.,
                    "history" => yy + pitch * 5. + 62.,
                    _ => yy + pitch * 6. + 62.,
                }
            };
            let rail_target = rail_glide_key.map(|k| {
                Rect::from_center_size(Pos2::new(rect.center().x, rail_slot_y(k)), vec2(40.0, 40.0))
            });
            if let Some(glide_r) = crate::ui_helpers::arke_glide_rect(
                ui,
                egui::Id::new("valor_rail_glide"),
                rail_glide_key,
                rail_target,
                state.settings_reduce_motion,
            ) {
                ui.painter().rect_filled(glide_r, CornerRadius::same(10), self.tokens.soft_accent);
            }
        }

        if paint_rail_btn(ui, y, "search", "Search", state.search_focused) {
            state.titlebar_popup_anchor = Pos2::new(rect.right(), rect.top() + 12.);
            state.request_search_focus = true;
            state.toggle_popup(ActivePopupMenu::SmallSearch);
        }
        y += pitch;
        let is_home = state.selected_nav == NavItem::Home
            && state.selected_folder.is_none()
            && !this_pc_active;
        if paint_rail_btn(ui, y, "home", "Home", is_home) {
            state.selected_nav = NavItem::Home;
            state.selected_folder = None;
            state.selected_series = None;
            ui.ctx()
                .data_mut(|d| d.insert_temp(egui::Id::new("valor_this_pc_main_view"), false));
            action = ShellAction::SelectNav(NavItem::Home);
        }
        y += pitch;

        let is_library = (state.selected_nav == NavItem::Library
            || state.selected_nav == NavItem::Playlists)
            && state.selected_folder.is_none()
            && !this_pc_active;
        if paint_rail_btn(ui, y, "nav.library", "Library", is_library) {
            state.selected_nav = NavItem::Library;
            state.library_subview = crate::shell_state::LibrarySubView::Category;
            state.selected_folder = None;
            state.selected_series = None;
            ui.ctx()
                .data_mut(|d| d.insert_temp(egui::Id::new("valor_this_pc_main_view"), false));
            action = ShellAction::SelectNav(NavItem::Library);
        }
        y += pitch;
        if paint_rail_btn(ui, y, "transport.audio", "Music", state.selected_nav == NavItem::Music) {
            action = edge_scroll::select(ui.ctx(), state, "transport.audio");
        }
        y += pitch;
        let is_server_selected = state
            .selected_folder
            .as_deref()
            .and_then(crate::shell_state::parse_server_folder_path)
            .is_some();
        let is_devices = (state.selected_folder.is_some() || this_pc_active)
            && !is_server_selected
            && state.selected_nav != NavItem::Servers;
        if paint_rail_btn(ui, y, "computer", "This PC · Devices & Folders", is_devices) {
            state.selected_nav = NavItem::Library;
            state.library_subview = crate::shell_state::LibrarySubView::Folders;
            state.selected_folder = None;
            ui.ctx()
                .data_mut(|d| d.insert_temp(egui::Id::new("valor_this_pc_main_view"), true));
        }
        y += pitch;

        let is_network = state.selected_nav == NavItem::Servers && state.selected_folder.is_none();
        if paint_rail_btn(ui, y, "globe", "Network (Valor / Jellyfin / Plex)", is_network) {
            state.selected_nav = NavItem::Servers;
            state.selected_folder = None;
            state.selected_series = None;
            ui.ctx()
                .data_mut(|d| d.insert_temp(egui::Id::new("valor_this_pc_main_view"), false));
            action = ShellAction::SelectNav(NavItem::Servers);
        }
        y += 32.0;

        ui.painter().hline(
            (rect.min.x + 14.0)..=(rect.max.x - 14.0),
            layout::snap_to_pixel(y, ui.ctx().pixels_per_point()),
            Stroke::new(1.0, self.tokens.divider),
        );
        y += 30.0;

        if paint_rail_btn(ui, y, "history", "History", state.selected_nav == NavItem::History) {
            state.selected_nav = NavItem::History;
            state.selected_folder = None;
            state.selected_series = None;
            ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new("valor_this_pc_main_view"), false));
            action = ShellAction::SelectNav(NavItem::History);
        }
        y += pitch;


        let servers_snapshot: Vec<(String, String, String)> = state
            .settings
            .media_servers
            .iter()
            .map(|s| (s.id.clone(), s.name.clone(), s.kind.clone()))
            .collect();
        for (srv_id, srv_name, srv_kind) in servers_snapshot {
            if y + 24.0 > rect.max.y - 8.0 {
                break;
            }
            let srv_path = PathBuf::from(format!("valor-server://{srv_id}"));
            let is_srv_active = state.selected_nav != NavItem::Servers
                && state
                    .selected_folder
                    .as_deref()
                    .and_then(crate::shell_state::parse_server_folder_path)
                    .is_some_and(|(sid, _)| sid == srv_id);
            let tooltip = format!("{srv_name} ({})", srv_kind.to_uppercase());
            if paint_rail_btn(ui, y, "folder", &tooltip, is_srv_active) {
                state.selected_nav = NavItem::Library;
                state.library_subview = crate::shell_state::LibrarySubView::Folders;
                state.selected_series = None;
                state.navigate_this_pc(Some(srv_path));
                ui.ctx()
                    .data_mut(|d| d.insert_temp(egui::Id::new("valor_this_pc_main_view"), true));
            }
            y += pitch;
        }

        let _ = (sidebar_expanded, this_pc_active);
        action
    }

    /// Trakt-style expanded sidebar: used when the hamburger is toggled on.
    /// Flat full-height panel (same chrome surface as the rail, so the
    /// accent gradient in the content area stops cleanly at its right
    /// edge), icon + label rows, group sub-items indented under their
    /// header. Replaces the old free-floating "VALOR" modal popup.
    fn render_expanded_sidebar(&self, ui:&mut Ui, rect:Rect, state:&mut ShellState, action:ShellAction, spread:f32)->ShellAction {
        let required = 650. + 36. * state.settings.media_servers.len() as f32;
        let mut viewport = rect;
        let pinned = if state.settings.skin_id.eq_ignore_ascii_case("netflix") { 58. } else { 0. };
        viewport.min.y += pinned;
        self.scroll_nav(ui, viewport, required - pinned, |ui, mut rows| {
            rows.min.y -= pinned;
            self.expanded_rows(ui, rows, state, action, spread)
        })
    }

    fn expanded_rows(
        &self,
        ui: &mut Ui,
        rect: Rect,
        state: &mut ShellState,
        mut action: ShellAction,
        spread: f32,
    ) -> ShellAction {
        use crate::shell_state::LibrarySubView;

        // Same surface as the content area: no separate dark panel.
        // The window_bg base + content gradient already painted under
        // this rect; painting chrome_bg here made the expanded sidebar
        // read as its own black box.
        ui.painter().vline(
            ui.clip_rect().right().min(rect.right()) - 0.5,
            (rect.center().y - rect.height()*0.5*spread)..=(rect.center().y + rect.height()*0.5*spread),
            Stroke::new(1.0, self.tokens.divider.gamma_multiply(spread)),
        );

        let pc_id = egui::Id::new("valor_this_pc_main_view");
        let this_pc_active: bool = state.selected_folder.is_some()
            || ui.ctx().data(|d| d.get_temp(pc_id)).unwrap_or(false);

        let go = |state: &mut ShellState,
                  ui: &Ui,
                  nav: NavItem,
                  sub: Option<LibrarySubView>,
                  pc: bool,
                  act: &mut ShellAction| {
            state.selected_nav = nav.clone();
            if let Some(s) = sub {
                state.library_subview = s;
            }
            state.selected_folder = None;
            state.selected_series = None;
            state.selected_series_season = None;
            ui.ctx().data_mut(|d| d.insert_temp(pc_id, pc));
            *act = ShellAction::SelectNav(nav);
        };

        if !state.settings.skin_id.eq_ignore_ascii_case("netflix") {
            let header_rect = Rect::from_min_size(
                Pos2::new(rect.min.x + 20.0, rect.min.y + 14.0),
                vec2(rect.width() - 40.0, 30.0),
            );
            ui.painter().text(
                header_rect.left_center(),
                Align2::LEFT_CENTER,
                "VALOR",
                FontId::proportional(20.0),
                self.tokens.text_primary,
            );
            let close_r = Rect::from_center_size(
                Pos2::new(header_rect.max.x - 14.0, header_rect.center().y),
                vec2(28.0, 28.0),
            );
            let close_resp = ui
                .allocate_rect(close_r, Sense::click())
                .on_hover_text("Collapse sidebar")
                .on_hover_cursor(CursorIcon::PointingHand);
            if close_resp.hovered() {
                ui.painter().rect_filled(
                    close_r,
                    CornerRadius::same(7),
                    self.tokens.hover_fill,
                );
            }
            let cc = close_r.center();
            let cs = Stroke::new(1.7, self.tokens.text_secondary);
            ui.painter().line_segment(
                [cc + vec2(-5.0, -5.0), cc + vec2(5.0, 5.0)],
                cs,
            );
            ui.painter().line_segment(
                [cc + vec2(5.0, -5.0), cc + vec2(-5.0, 5.0)],
                cs,
            );
            if close_resp.clicked() {
                state.toggle_nav_collapsed();
            }
        }

        let mut y = rect.min.y + 78.;
        // Reveal each group from the rail while keeping its final baseline.
        let slide = |y: f32| {
            let delay = 0.32 * ((y - rect.top()) / rect.height().max(1.)).clamp(0.,1.);
            let phase = ((spread - delay) / (1. - delay)).clamp(0., 1.);
            -24. * (1. - phase).powi(2)
        };
        // Leave room for all destinations and the pinned settings row above the audio bar.
        let row_h = 36.0;
        let header_h = 30.0;
        let icon_box = 22.0;
        let text_x = rect.min.x + 56.0;

        // A row: [icon] Label .... trailing (shortcut / count / chevron)
        // Selected row's rect/key are collected at capture time and the
        // soft-accent pill is painted once, gliding between rows.
        let mut rows_active_key: Option<String> = None;
        let mut rows_active_rect: Option<Rect> = None;
        let mut row = |ui: &mut Ui,
                       _state: &mut ShellState,
                       y: &mut f32,
                       icon: Option<&str>,
                       label: &str,
                       trailing: &str,
                       selected: bool,
                       accent_label: bool|
         -> bool {
            let dx = slide(*y);
            let r = Rect::from_min_size(
                Pos2::new(rect.min.x + 12.0 + dx, *y),
                vec2(rect.width() - 24.0, row_h),
            );
            let resp = ui
                .allocate_rect(r, Sense::click())
                .on_hover_cursor(CursorIcon::PointingHand);
            if selected {
                rows_active_key = Some(label.to_string());
                rows_active_rect = Some(r);
                let bar = Rect::from_min_size(
                    Pos2::new(r.min.x, r.center().y - 9.0),
                    vec2(3.0, 18.0),
                );
                ui.painter()
                    .rect_filled(bar, CornerRadius::same(2), self.tokens.accent);
            } else if resp.hovered() {
                ui.painter()
                    .rect_filled(r, CornerRadius::same(8), self.tokens.hover_fill);
            }
            if resp.has_focus() {
                ui.painter().rect_stroke(
                    r.expand(1.0),
                    CornerRadius::same(8),
                    Stroke::new(2.0, self.tokens.accent),
                    StrokeKind::Outside,
                );
            }
            let col = if selected || accent_label {
                self.tokens.accent
            } else if resp.hovered() {
                self.tokens.text_primary
            } else {
                self.tokens.text_secondary
            };
            if let Some(icon) = icon {
                self.icons.paint_icon(
                    ui,
                    icon,
                    Rect::from_center_size(
                        Pos2::new(rect.min.x + 35.0 + dx, r.center().y),
                        vec2(icon_box, icon_box),
                    ),
                    col,
                );
            }
            ui.painter().text(
                Pos2::new(text_x + dx, r.center().y),
                Align2::LEFT_CENTER,
                label,
                FontId::proportional(15.0),
                col,
            );
            if !trailing.is_empty() {
                ui.painter().text(
                    Pos2::new(r.max.x - 14.0, r.center().y),
                    Align2::RIGHT_CENTER,
                    trailing,
                    FontId::proportional(11.0),
                    self.tokens.text_tertiary,
                );
            }
            *y += row_h;
            resp.clicked()
                || (resp.has_focus() && ui.input(|i| i.key_pressed(Key::Enter)))
        };

        // Group headers are icon + bold label rows (Trakt-style:
        // every entry carries an icon). Closures draw a small
        // downward chevron for the collapsible groups we model as
        // headers; the entries below them have their own icons.
        let header = |ui: &mut Ui, y: &mut f32, icon: &str, label: &str| {
            let c = Pos2::new(rect.min.x + 35.0 + slide(*y), *y + header_h * 0.5);
            self.icons.paint_icon(
                ui,
                icon,
                Rect::from_center_size(c, vec2(icon_box, icon_box)),
                self.tokens.text_primary,
            );
            ui.painter().text(
                Pos2::new(text_x + slide(*y), c.y),
                Align2::LEFT_CENTER,
                label,
                FontId::proportional(15.0),
                self.tokens.text_primary,
            );
            *y += header_h;
        };

        // Search (with Ctrl K hint, like the reference)
        if row(ui, state, &mut y, Some("search"), "Search", "Ctrl K", false, false) {
            state.titlebar_popup_anchor = Pos2::new(rect.right(), rect.top() + 12.0);
            state.request_search_focus = true;
            state.toggle_popup(ActivePopupMenu::SmallSearch);
        }
        y += 18.;

        // Single-active rule: exactly one row may carry the accent
        // selection treatment. Everything else is driven off the
        // same `active_row` key so destinations
        // can never light up together (the old code passed
        // `home_active` to two rows and `lib_active` included
        // Playlists, giving double/triple bars).
        #[derive(PartialEq, Clone, Copy)]
        enum Row {
            Home,
            Playlists,
            Favourites,
            Library,
            History,
            ThisPc,
            Network,
            Scans,
            Server,
        }
        let active_row: Option<Row> = if this_pc_active {
            if state.selected_folder.is_some() {
                Some(Row::Server)
            } else {
                Some(Row::ThisPc)
            }
        } else {
            match state.selected_nav {
                NavItem::Home => Some(Row::Home),
                NavItem::Playlists => Some(Row::Playlists),
                NavItem::Servers => Some(Row::Network),
                NavItem::History => Some(Row::History),
                NavItem::Scans => Some(Row::Scans),
                NavItem::Library => match state.library_subview {
                    LibrarySubView::Favourites => Some(Row::Favourites),
                    LibrarySubView::Folders => Some(Row::ThisPc),
                    LibrarySubView::Category => Some(Row::Library),
                },
                _ => None,
            }
        };
        let is = |r: Row| active_row == Some(r);

        if row(ui, state, &mut y, Some("home"), "Home", "", is(Row::Home), is(Row::Home)) {
            go(state, ui, NavItem::Home, None, false, &mut action);
        }
        if row(ui, state, &mut y, Some("nav.library"), "Library", "", is(Row::Library), is(Row::Library)) {
            go(state, ui, NavItem::Library, Some(LibrarySubView::Category), false, &mut action);
        }
        if row(ui, state, &mut y, Some("transport.audio"), "Music", "", state.selected_nav == NavItem::Music, state.selected_nav == NavItem::Music) {
            go(state, ui, NavItem::Music, None, false, &mut action);
        }
        if row(ui, state, &mut y, Some("computer"), "This PC", "", is(Row::ThisPc), is(Row::ThisPc)) {
            go(state, ui, NavItem::Library, Some(LibrarySubView::Folders), true, &mut action);
        }
        if row(ui, state, &mut y, Some("globe"), "Network", "", is(Row::Network), is(Row::Network)) {
            go(state, ui, NavItem::Servers, None, false, &mut action);
        }
        y += 22.;
        // Lists group
        header(ui, &mut y, "action.list", "Lists");
        if row(ui, state, &mut y, None, "Playlists", "", is(Row::Playlists), is(Row::Playlists)) {
            go(state, ui, NavItem::Playlists, None, false, &mut action);
        }
        if row(ui, state, &mut y, None, "Favourites", "", is(Row::Favourites), is(Row::Favourites)) {
            go(state, ui, NavItem::Library, Some(LibrarySubView::Favourites), false, &mut action);
        }

        let hist_label = if state.history_count > 0 {
            format!("History ({})", state.history_count)
        } else {
            "History".to_string()
        };
        if row(ui, state, &mut y, None, &hist_label, "", is(Row::History), is(Row::History)) {
            go(state, ui, NavItem::History, None, false, &mut action);
        }
        y += 22.;

        if row(ui, state, &mut y, None, "Scans & exclusions", "", is(Row::Scans), is(Row::Scans)) {
            go(state, ui, NavItem::Scans, None, false, &mut action);
        }

        // Connected server shortcuts under Devices (same targets as rail)
        let servers_snapshot: Vec<(String, String, String)> = state
            .settings
            .media_servers
            .iter()
            .map(|s| (s.id.clone(), s.name.clone(), s.kind.clone()))
            .collect();
        for (srv_id, srv_name, srv_kind) in servers_snapshot {

            let srv_path = PathBuf::from(format!("valor-server://{srv_id}"));
            let is_srv_active = state.selected_nav != NavItem::Servers
                && state
                    .selected_folder
                    .as_deref()
                    .and_then(crate::shell_state::parse_server_folder_path)
                    .is_some_and(|(sid, _)| sid == srv_id);
            let label = format!("{} ({})", srv_name, srv_kind.to_uppercase());
            if row(ui, state, &mut y, None, &label, "", is_srv_active, is_srv_active) {
                state.selected_nav = NavItem::Library;
                state.library_subview = LibrarySubView::Folders;
                state.selected_series = None;
                state.navigate_this_pc(Some(srv_path));
                ui.ctx().data_mut(|d| d.insert_temp(pc_id, true));
            }
        }

        // Settings pinned to the bottom, like the reference.
        let settings_y = rect.max.y - 12.0 - row_h;
        if settings_y > y {
            ui.painter().hline(
                (rect.min.x + 14.0)..=(rect.min.x + 14. + (rect.width() - 28.) * spread),
                layout::snap_to_pixel(settings_y - 10.0, ui.ctx().pixels_per_point()),
                Stroke::new(1.0, self.tokens.divider),
            );
            let mut sy = settings_y;
            if row(ui, state, &mut sy, Some("settings"), "Settings", "", state.settings_modal_open, false) {
                state.settings_modal_open = true;
            }
        }

        drop(row);
        if let Some(glide_r) = crate::ui_helpers::arke_glide_rect(
            ui,
            egui::Id::new("valor_sidebar_rows_glide"),
            rows_active_key.clone(),
            rows_active_rect,
            state.settings_reduce_motion,
        ) {
            ui.painter().rect_filled(glide_r, CornerRadius::same(8), self.tokens.soft_accent);
        }

        action
    }

    #[allow(dead_code)]
    fn render_nav_legacy(&self, ui: &mut Ui, rect: Rect, state: &mut ShellState) -> ShellAction {
        let mut action = ShellAction::None;

        ui.painter()
            .rect_filled(rect, CornerRadius::ZERO, self.tokens.nav_surface);

        let mut current_y = rect.min.y + 8.0;

        let hamburger_rect = Rect::from_min_size(
            Pos2::new(rect.min.x + 8.0, current_y),
            vec2(dimensions::HAMBURGER_SIZE, dimensions::HAMBURGER_SIZE),
        );
        let ham_resp = ui
            .allocate_rect(hamburger_rect, Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        if ham_resp.hovered() {
            ui.painter().rect_filled(
                hamburger_rect,
                CornerRadius::same(radii::CONTROLS),
                self.tokens.hover_fill,
            );
        }
        self.icons.paint_icon(
            ui,
            "hamburger",
            hamburger_rect.shrink(6.0),
            if ham_resp.hovered() {
                self.tokens.text_primary
            } else {
                self.tokens.text_secondary
            },
        );
        if ham_resp.clicked() {
            state.toggle_nav_collapsed();
        }

        current_y += dimensions::HAMBURGER_SIZE + 8.0;

        let nav_items = [
            (NavItem::Home, "home", "Home"),
            (NavItem::Library, "nav.library", "Library"),
            (NavItem::Playlists, "folder-plus", "Playlists"),
            (NavItem::History, "history", "History"),
            (NavItem::Scans, "folder-open", "Scans"),
            (NavItem::Stats, "dock.studio", "Stats"),
        ];

        for (item, icon, label) in nav_items {
            let is_selected = state.selected_nav == item && state.selected_folder.is_none();
            let row_rect = Rect::from_min_size(
                Pos2::new(rect.min.x + 8.0, current_y),
                vec2(rect.width() - 16.0, dimensions::NAV_ROW_HEIGHT),
            );
            let row_resp = ui
                .allocate_rect(row_rect, Sense::click())
                .on_hover_cursor(CursorIcon::PointingHand);

            if row_resp.hovered() {
                ui.painter().rect_filled(
                    row_rect,
                    CornerRadius::same(radii::CONTROLS),
                    self.tokens.hover_fill,
                );
            }
            if is_selected {
                ui.painter().rect_filled(
                    row_rect,
                    CornerRadius::same(radii::CONTROLS),
                    self.tokens.selected_fill,
                );
                let pill_rect = Rect::from_min_size(
                    Pos2::new(
                        row_rect.min.x,
                        row_rect.center().y - (dimensions::ACCENT_PILL_HEIGHT / 2.0),
                    ),
                    vec2(
                        dimensions::ACCENT_PILL_WIDTH,
                        dimensions::ACCENT_PILL_HEIGHT,
                    ),
                );
                ui.painter()
                    .rect_filled(pill_rect, CornerRadius::same(2), self.tokens.accent);
            }

            let icon_rect = Rect::from_min_size(
                Pos2::new(
                    row_rect.min.x + 10.0,
                    row_rect.center().y - (dimensions::ICON_SIZE_NAV / 2.0),
                ),
                vec2(dimensions::ICON_SIZE_NAV, dimensions::ICON_SIZE_NAV),
            );
            self.icons.paint_icon(
                ui,
                icon,
                icon_rect,
                if is_selected {
                    self.tokens.accent
                } else {
                    self.tokens.text_secondary
                },
            );

            if !state.is_nav_collapsed {
                let text_label = if item == NavItem::History && state.history_count > 0 {
                    format!("{} ({})", label, state.history_count)
                } else {
                    label.to_string()
                };
                ui.painter().text(
                    Pos2::new(icon_rect.max.x + 12.0, row_rect.center().y),
                    Align2::LEFT_CENTER,
                    text_label,
                    FontId::proportional(typography::NAV_ITEM),
                    if is_selected {
                        self.tokens.text_primary
                    } else {
                        self.tokens.text_secondary
                    },
                );
            }

            if row_resp.clicked() {
                state.selected_nav = item;
                state.selected_folder = None;
                action = ShellAction::SelectNav(item);
            }

            current_y += dimensions::NAV_ROW_HEIGHT + 4.0;
        }

        current_y += 4.0;
        ui.painter().hline(
            (rect.min.x + 8.0)..=(rect.max.x - 8.0),
            current_y,
            Stroke::new(1.0, self.tokens.divider),
        );
        current_y += 8.0;

        if !state.is_nav_collapsed {
            let this_pc_row = Rect::from_min_size(
                Pos2::new(rect.min.x + 8.0, current_y),
                vec2(rect.width() - 16.0, dimensions::NAV_ROW_HEIGHT),
            );
            let this_pc_resp = ui.allocate_rect(this_pc_row, Sense::click());
            if this_pc_resp.hovered() {
                ui.painter().rect_filled(
                    this_pc_row,
                    CornerRadius::same(radii::CONTROLS),
                    self.tokens.hover_fill,
                );
            }

            let pc_icon_rect = Rect::from_min_size(
                Pos2::new(
                    this_pc_row.min.x + 10.0,
                    this_pc_row.center().y - (dimensions::ICON_SIZE_NAV / 2.0),
                ),
                vec2(dimensions::ICON_SIZE_NAV, dimensions::ICON_SIZE_NAV),
            );
            self.icons
                .paint_icon(ui, "computer", pc_icon_rect, self.tokens.text_secondary);

            ui.painter().text(
                Pos2::new(pc_icon_rect.max.x + 12.0, this_pc_row.center().y),
                Align2::LEFT_CENTER,
                "This PC",
                FontId::proportional(typography::NAV_ITEM),
                self.tokens.text_primary,
            );

            let chevron_icon = if state.this_pc_expanded {
                "chevron-up"
            } else {
                "chevron-down"
            };
            let chevron_rect = Rect::from_min_size(
                Pos2::new(this_pc_row.max.x - 54.0, this_pc_row.center().y - 8.0),
                vec2(16.0, 16.0),
            );
            self.icons
                .paint_icon(ui, chevron_icon, chevron_rect, self.tokens.text_secondary);

            let add_btn_rect = Rect::from_min_size(
                Pos2::new(this_pc_row.max.x - 30.0, this_pc_row.center().y - 12.0),
                vec2(24.0, 24.0),
            );
            let add_resp = ui.allocate_rect(add_btn_rect, Sense::click());
            if add_resp.hovered() {
                ui.painter().rect_filled(
                    add_btn_rect,
                    CornerRadius::same(radii::CONTROLS),
                    self.tokens.hover_fill,
                );
            }
            self.icons.paint_icon(
                ui,
                "folder-plus",
                add_btn_rect.shrink(4.0),
                if add_resp.hovered() {
                    self.tokens.text_primary
                } else {
                    self.tokens.text_secondary
                },
            );
            if add_resp.clicked() {
                action = ShellAction::AddFolderPicker;
            }

            if this_pc_resp.clicked() && !add_resp.clicked() {
                state.toggle_this_pc();
            }

            current_y += dimensions::NAV_ROW_HEIGHT + 4.0;

            if state.this_pc_expanded {
                if state.root_folders.is_empty() {
                    let empty_row = Rect::from_min_size(
                        Pos2::new(rect.min.x + 24.0, current_y),
                        vec2(rect.width() - 32.0, dimensions::NAV_ROW_HEIGHT),
                    );
                    ui.painter().text(
                        Pos2::new(empty_row.min.x, empty_row.center().y),
                        Align2::LEFT_CENTER,
                        "No folders added · ",
                        FontId::proportional(typography::SECONDARY),
                        self.tokens.text_secondary,
                    );
                    let add_inline_rect = Rect::from_min_size(
                        Pos2::new(empty_row.min.x + 104.0, empty_row.center().y - 12.0),
                        vec2(80.0, 24.0),
                    );
                    let add_inline_resp = ui.allocate_rect(add_inline_rect, Sense::click());
                    if add_inline_resp.hovered() {
                        ui.painter().rect_filled(
                            add_inline_rect,
                            CornerRadius::same(radii::CONTROLS),
                            self.tokens.hover_fill,
                        );
                    }
                    ui.painter().text(
                        add_inline_rect.center(),
                        Align2::CENTER_CENTER,
                        "Add folder",
                        FontId::proportional(typography::SECONDARY),
                        self.tokens.accent,
                    );
                    if add_inline_resp.clicked() {
                        action = ShellAction::AddFolderPicker;
                    }
                } else {
                    let mut tree_actions = Vec::new();
                    let root_nodes = state.root_folders.clone();
                    for node in &root_nodes {
                        self.render_tree_node(
                            ui,
                            rect,
                            node,
                            0,
                            &mut current_y,
                            state,
                            &mut tree_actions,
                        );
                    }
                    if let Some(act) = tree_actions.into_iter().next() {
                        action = act;
                    }
                }
            }
        }

        let bottom_pad = 8.0;
        let settings_row = Rect::from_min_size(
            Pos2::new(
                rect.min.x + 8.0,
                rect.max.y - bottom_pad - dimensions::NAV_ROW_HEIGHT,
            ),
            vec2(rect.width() - 16.0, dimensions::NAV_ROW_HEIGHT),
        );
        let theme_row = Rect::from_min_size(
            Pos2::new(
                rect.min.x + 8.0,
                settings_row.min.y - dimensions::NAV_ROW_HEIGHT - 4.0,
            ),
            vec2(rect.width() - 16.0, dimensions::NAV_ROW_HEIGHT),
        );

        ui.painter().hline(
            (rect.min.x + 8.0)..=(rect.max.x - 8.0),
            theme_row.min.y - 8.0,
            Stroke::new(1.0, self.tokens.divider),
        );

        let theme_resp = ui
            .allocate_rect(theme_row, Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        if theme_resp.hovered() {
            ui.painter().rect_filled(
                theme_row,
                CornerRadius::same(radii::CONTROLS),
                self.tokens.hover_fill,
            );
        }
        let theme_icon_rect = Rect::from_min_size(
            Pos2::new(
                theme_row.min.x + 10.0,
                theme_row.center().y - (dimensions::ICON_SIZE_NAV / 2.0),
            ),
            vec2(dimensions::ICON_SIZE_NAV, dimensions::ICON_SIZE_NAV),
        );
        self.icons
            .paint_icon(ui, "palette", theme_icon_rect, self.tokens.text_secondary);
        if !state.is_nav_collapsed {
            ui.painter().text(
                Pos2::new(theme_icon_rect.max.x + 12.0, theme_row.center().y),
                Align2::LEFT_CENTER,
                "Theme",
                FontId::proportional(typography::NAV_ITEM),
                self.tokens.text_secondary,
            );
        }
        if theme_resp.clicked() {
            state.selected_nav = NavItem::Theme;
            action = ShellAction::SelectNav(NavItem::Theme);
        }

        let set_resp = ui
            .allocate_rect(settings_row, Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        if set_resp.hovered() {
            ui.painter().rect_filled(
                settings_row,
                CornerRadius::same(radii::CONTROLS),
                self.tokens.hover_fill,
            );
        }
        let set_icon_rect = Rect::from_min_size(
            Pos2::new(
                settings_row.min.x + 10.0,
                settings_row.center().y - (dimensions::ICON_SIZE_NAV / 2.0),
            ),
            vec2(dimensions::ICON_SIZE_NAV, dimensions::ICON_SIZE_NAV),
        );
        self.icons
            .paint_icon(ui, "settings", set_icon_rect, self.tokens.text_secondary);
        if !state.is_nav_collapsed {
            ui.painter().text(
                Pos2::new(set_icon_rect.max.x + 12.0, settings_row.center().y),
                Align2::LEFT_CENTER,
                "Settings",
                FontId::proportional(typography::NAV_ITEM),
                self.tokens.text_secondary,
            );
        }
        if set_resp.clicked() {
            state.theme_modal_open = false;
            state.close_popup();
            state.settings_modal_open = true;
        }

        action
    }

    #[allow(clippy::too_many_arguments)]
    fn render_tree_node(
        &self,
        ui: &mut Ui,
        nav_rect: Rect,
        node: &FolderTreeNode,
        depth: usize,
        current_y: &mut f32,
        state: &mut ShellState,
        actions: &mut Vec<ShellAction>,
    ) {
        let indent = 16.0 + (depth as f32 * dimensions::TREE_INDENT_PER_LEVEL);
        let row_rect = Rect::from_min_size(
            Pos2::new(nav_rect.min.x + 8.0, *current_y),
            vec2(nav_rect.width() - 16.0, dimensions::TREE_ROW_HEIGHT),
        );

        let is_selected = state.selected_folder.as_ref() == Some(&node.path);
        let row_resp = ui.allocate_rect(row_rect, Sense::click_and_drag());

        if row_resp.hovered() {
            ui.painter().rect_filled(
                row_rect,
                CornerRadius::same(radii::CONTROLS),
                self.tokens.hover_fill,
            );
        }
        if is_selected {
            ui.painter().rect_filled(
                row_rect,
                CornerRadius::same(radii::CONTROLS),
                self.tokens.selected_fill,
            );
            ui.painter().rect_stroke(
                row_rect.shrink(0.5),
                CornerRadius::same(radii::CONTROLS),
                Stroke::new(1.0, self.tokens.accent),
                StrokeKind::Inside,
            );
            let indicator = Rect::from_min_size(
                Pos2::new(row_rect.min.x + indent - 10.0, row_rect.center().y - 8.0),
                vec2(3.0, 16.0),
            );
            ui.painter().rect_filled(indicator, CornerRadius::same(1), self.tokens.accent);
        }

        let folder_icon_rect = Rect::from_min_size(
            Pos2::new(
                row_rect.min.x + indent,
                row_rect.center().y - (dimensions::ICON_SIZE_TREE / 2.0),
            ),
            vec2(dimensions::ICON_SIZE_TREE, dimensions::ICON_SIZE_TREE),
        );

        if node.is_missing {
            self.icons
                .paint_icon(ui, "warning", folder_icon_rect, self.tokens.warning);
        } else {
            let icon_id = if node.is_expanded {
                "folder-open"
            } else {
                "folder"
            };
            self.icons.paint_icon(
                ui,
                icon_id,
                folder_icon_rect,
                if is_selected {
                    self.tokens.accent
                } else {
                    self.tokens.text_secondary
                },
            );
        }

        let name_pos = Pos2::new(folder_icon_rect.max.x + 8.0, row_rect.center().y);
        let count_key = valor_core::path_utils::normalize_path_string(&node.path.to_string_lossy());
        let count_suffix = state
            .folder_counts
            .get(&count_key)
            .map(|count| format!(" ({count})"))
            .unwrap_or_default();
        let label_text = if node.is_missing {
            format!("{} (Missing){}", node.name, count_suffix)
        } else {
            format!("{}{}", node.name, count_suffix)
        };

        let galley = ui.painter().layout_no_wrap(
            label_text,
            FontId::proportional(typography::BODY),
            if is_selected {
                self.tokens.text_primary
            } else {
                self.tokens.text_secondary
            },
        );
        ui.painter().galley(
            name_pos - vec2(0.0, galley.size().y / 2.0),
            galley,
            self.tokens.text_primary,
        );

        let mut chevron_toggled = false;
        if node.has_subfolders {
            let chevron_icon = if node.is_expanded {
                "chevron-up"
            } else {
                "chevron-down"
            };
            let chevron_rect = Rect::from_min_size(
                Pos2::new(row_rect.max.x - 24.0, row_rect.center().y - 8.0),
                vec2(16.0, 16.0),
            );
            let chev_resp = ui.allocate_rect(chevron_rect, Sense::click());
            self.icons
                .paint_icon(ui, chevron_icon, chevron_rect, self.tokens.text_secondary);
            if chev_resp.clicked() {
                state.toggle_node_expansion(&node.path);
                chevron_toggled = true;
            }
        }

        if row_resp.secondary_clicked() {
            state.context_menu = Some(crate::shell_state::FolderContextMenu {
                path: node.path.clone(),
                position: row_resp.interact_pointer_pos().unwrap_or(row_rect.center()),
                is_root: depth == 0,
            });
        }

        if (row_resp.clicked() || row_resp.double_clicked()) && !chevron_toggled {
            state.selected_folder = Some(node.path.clone());
            actions.push(ShellAction::SelectFolder(node.path.clone()));
        }

        *current_y += dimensions::TREE_ROW_HEIGHT;

        if node.is_expanded {
            for child in &node.children {
                self.render_tree_node(ui, nav_rect, child, depth + 1, current_y, state, actions);
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn render_content(
        &self,
        ui: &mut Ui,
        rect: Rect,
        state: &mut ShellState,
        total_videos: usize,
        _total_photos: usize,
        items: &[MediaItem],
        history: &[HistoryEntry],
        sessions: &[valor_core::models::WatchSession],
        positions: &std::collections::HashMap<String, valor_core::models::PlaybackPosition>,
        textures: &mut crate::texture_cache::LruTextureCache,
        hero: Option<&mut dyn crate::hero_preview::HeroPreviewSource>,
    ) -> ShellAction {
        let mut action = ShellAction::None;

        if state.selected_folder.is_none() && state.selected_nav == NavItem::History {
            let catalog = state.library_cache.active_items.clone();
            let live = if state.all_remote_items.is_empty() && state.network_tiles.is_empty() { items } else { catalog.as_slice() };
            let mut history_items = std::borrow::Cow::Borrowed(live);
            if !state.history_metadata.is_empty() {
                let present: std::collections::HashSet<_> = live.iter().map(|m| &m.fingerprint).collect();
                for (fp, saved) in &state.history_metadata {
                    if !present.contains(fp) { history_items.to_mut().push(saved.clone()); }
                }
            }
            let items = history_items.as_ref();
            // Two History designs, one per theme family: the Netflix
            // skin gets the heatmap/analytics redesign; every other
            // theme keeps the classic day-grouped page.
            if state.settings.skin_id.eq_ignore_ascii_case("netflix") {
                return crate::history::netflix::render_history_page(
                    ui, textures, state, sessions, items,
                );
            }
            return crate::history::render_history_page(ui, textures, state, sessions, items);
        }
        if state.selected_folder.is_none()
            && state.selected_nav == NavItem::Library
            && state.library_subview != crate::shell_state::LibrarySubView::Folders
        {
            return crate::media_pages::render_library(
                ui,
                state,
                items,
                positions,
                self.tokens,
                textures,
            );
        }
        if state.selected_folder.is_none() && state.selected_nav == NavItem::Settings {
            state.selected_nav = NavItem::Home;
            state.settings_modal_open = true;
        }

        let content_pad_x = if state.selected_nav == NavItem::Home && state.settings.skin_id.eq_ignore_ascii_case("netflix") {
            18.
        } else if ui.ctx().content_rect().width() >= layout::PAGE_PAD_WIDE_THRESHOLD {
            layout::PAGE_PAD_X_WIDE
        } else {
            layout::PAGE_PAD_X_NARROW
        };

        let header_top = rect.min.y + layout::PAGE_PAD_TOP;
        let header_left = rect.min.x + content_pad_x;

        let (page_title, page_icon) = if let Some(path) = &state.selected_folder {
            let name = path
                .file_name()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_else(|| "Folder".into());
            (name, "folder")
        } else {
            match state.selected_nav {
                NavItem::Home => ("Home".to_string(), "home"),
                NavItem::Library => ("Library".to_string(), "nav.library"),
                NavItem::Music => ("Music".into(), "transport.audio"),
                NavItem::Playlists => ("Playlists".to_string(), "folder-plus"),
                NavItem::Servers => ("Servers".to_string(), "globe"),
                NavItem::History => ("History".to_string(), "history"),
                NavItem::Scans => ("Scans".to_string(), "folder-open"),
                NavItem::Stats => ("Stats".to_string(), "dock.studio"),
                NavItem::Theme => ("Themes".to_string(), "nav.theme"),
                NavItem::Settings => ("Settings".to_string(), "settings"),
            }
        };

        let this_pc_main_view_top: bool = ui
            .ctx()
            .data(|d| d.get_temp(egui::Id::new("valor_this_pc_main_view")))
            .unwrap_or(false)
            || (state.selected_nav == NavItem::Library
                && state.library_subview == crate::shell_state::LibrarySubView::Folders);
        let is_compact_home = state.selected_nav == NavItem::Home
            || state.selected_folder.is_some()
            || this_pc_main_view_top
            || (state.selected_nav == NavItem::Playlists && state.selected_folder.is_none())
            || (state.selected_nav == NavItem::Servers && state.selected_folder.is_none())
            || (state.selected_nav == NavItem::Scans && state.selected_folder.is_none());

        let divider_y = if is_compact_home {
            rect.min.y + 4.0
        } else {
            let title_icon_rect = Rect::from_min_size(
                Pos2::new(header_left, header_top + 4.0),
                vec2(layout::TITLE_ICON_SIZE, layout::TITLE_ICON_SIZE),
            );
            self.icons
                .paint_icon(ui, page_icon, title_icon_rect, self.tokens.text_primary);

            let title_pos = Pos2::new(title_icon_rect.max.x + layout::ICON_GAP, header_top);
            let title_font = FontId::proportional(layout::TITLE_SIZE);
            let title_text_right =
                rect.max.x - content_pad_x - layout::TOOLBAR_BASE_W - layout::TIMELINE_RESERVE_W;
            let title_text_width = (title_text_right - title_pos.x).max(0.0);
            let painter = ui.painter();
            let mut visible_title = page_title.clone();
            while !visible_title.is_empty()
                && painter
                    .layout_no_wrap(
                        visible_title.clone(),
                        title_font.clone(),
                        self.tokens.text_primary,
                    )
                    .size()
                    .x
                    > title_text_width
            {
                visible_title.pop();
            }
            if visible_title.len() < page_title.len() && title_text_width > 0.0 {
                visible_title.push('…');
            }
            painter.text(
                title_pos,
                Align2::LEFT_TOP,
                visible_title,
                title_font,
                self.tokens.text_primary,
            );

            let summary_text = if state.selected_folder.is_some() {
                format!(
                    "{} videos",
                    items
                        .iter()
                        .filter(|item| valor_core::path_utils::path_is_within(
                            PathBuf::from(&item.file_path).as_path(),
                            state.selected_folder.as_ref().unwrap(),
                        ))
                        .count()
                )
            } else if state.selected_nav == NavItem::History {
                format!("{} recent sessions", history.len())
            } else if state.selected_nav == NavItem::Home || state.selected_nav == NavItem::Library {
                format!("{} videos", total_videos)
            } else {
                String::new()
            };
            let summary_pos = Pos2::new(
                header_left,
                header_top + layout::TITLE_SIZE + layout::TITLE_TO_SUMMARY,
            );
            if !summary_text.is_empty() {
                ui.painter().text(
                    summary_pos,
                    Align2::LEFT_TOP,
                    summary_text,
                    FontId::proportional(typography::SUMMARY_TEXT),
                    self.tokens.text_secondary,
                );
            }

            let toolbar_h = dimensions::TOOLBAR_HEIGHT;
            let mut tb_right = rect.max.x - content_pad_x;
            let show_gallery_toolbar = state.selected_folder.is_some();

        if show_gallery_toolbar && state.select_mode {
            let selected_count = state.selected_media.len();
            ui.painter().text(
                Pos2::new(header_left, header_top + 12.0),
                Align2::LEFT_CENTER,
                format!("{selected_count} selected"),
                FontId::proportional(typography::BODY),
                self.tokens.text_primary,
            );
            let clear = Rect::from_min_size(
                Pos2::new(tb_right - 72.0, header_top),
                vec2(72.0, toolbar_h),
            );
            let clear_resp = ui.allocate_rect(clear, Sense::click());
            ui.painter().text(
                clear.center(),
                Align2::CENTER_CENTER,
                "Clear",
                FontId::proportional(typography::BODY),
                self.tokens.text_secondary,
            );
            if clear_resp.clicked() {
                state.selected_media.clear();
                state.select_mode = false;
            }
        } else if !show_gallery_toolbar {
        } else {
            let more_rect = Rect::from_min_size(
                Pos2::new(tb_right - dimensions::TOOLBAR_BUTTON_SIZE, header_top),
                vec2(dimensions::TOOLBAR_BUTTON_SIZE, toolbar_h),
            );
            let more_resp = ui.allocate_rect(more_rect, Sense::click());
            if more_resp.hovered() {
                ui.painter().rect_filled(
                    more_rect,
                    CornerRadius::same(radii::CONTROLS),
                    self.tokens.hover_fill,
                );
            }
            self.icons.paint_icon(
                ui,
                "more-horizontal",
                more_rect.shrink(6.0),
                self.tokens.text_secondary,
            );
            if more_resp.clicked() {
                state.toggle_popup(ActivePopupMenu::Overflow);
            }
            tb_right -= dimensions::TOOLBAR_BUTTON_SIZE + spacing::TOOLBAR_GAP;

            let view_w = layout::TOOLBAR_DROPDOWN_W;
            let view_rect = Rect::from_min_size(
                Pos2::new(tb_right - view_w, header_top),
                vec2(view_w, toolbar_h),
            );
            let view_resp = ui.allocate_rect(view_rect, Sense::click());
            if view_resp.hovered() {
                ui.painter().rect_filled(
                    view_rect,
                    CornerRadius::same(radii::CONTROLS),
                    self.tokens.hover_fill,
                );
            }
            let view_icon = if state.gallery_layout == GalleryLayout::River {
                "view-grid"
            } else {
                "view-grid"
            };
            self.icons.paint_icon(
                ui,
                view_icon,
                Rect::from_min_size(
                    view_rect.min
                        + vec2(
                            layout::TOOLBAR_DROPDOWN_PAD,
                            (toolbar_h - layout::ICON_BOX) * 0.5,
                        ),
                    vec2(layout::ICON_BOX, layout::ICON_BOX),
                ),
                self.tokens.text_secondary,
            );
            self.icons.paint_icon(
                ui,
                "chevron-down",
                Rect::from_min_size(
                    view_rect.min
                        + vec2(
                            layout::TOOLBAR_DROPDOWN_PAD + layout::ICON_BOX + layout::TOOLBAR_GAP,
                            (toolbar_h - layout::TOOLBAR_CHEVRON_SIZE) * 0.5,
                        ),
                    vec2(layout::TOOLBAR_CHEVRON_SIZE, layout::TOOLBAR_CHEVRON_SIZE),
                ),
                self.tokens.text_secondary,
            );
            if view_resp.clicked() {
                state.toggle_popup(ActivePopupMenu::View);
            }
            tb_right -= view_w + spacing::TOOLBAR_GAP;

            for (is_list, ico_name, tip) in [(true, "view-list", "List view"), (false, "view-grid", "Grid view")] {
                let active = (state.library_view == crate::view_models::ViewMode::List) == is_list;
                let bw = 30.0;
                let b_rect = Rect::from_min_size(
                    Pos2::new(tb_right - bw, header_top + 2.0),
                    vec2(bw, toolbar_h - 4.0),
                );
                let b_resp = ui.allocate_rect(b_rect, Sense::click()).on_hover_text(tip);
                if b_resp.hovered() {
                    ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                }
                ui.painter().rect(
                    b_rect,
                    CornerRadius::same(6),
                    if active {
                        self.tokens.accent
                    } else if b_resp.hovered() {
                        self.tokens.hover_fill
                    } else {
                        self.tokens.field_fill
                    },
                    Stroke::new(1.0, if active { self.tokens.accent } else { self.tokens.divider }),
                    StrokeKind::Inside,
                );
                self.icons.paint_icon(
                    ui,
                    ico_name,
                    Rect::from_center_size(b_rect.center(), vec2(14.0, 14.0)),
                    if active { Color32::WHITE } else { self.tokens.text_secondary },
                );
                if b_resp.clicked() {
                    state.library_view = if is_list {
                        crate::view_models::ViewMode::List
                    } else {
                        crate::view_models::ViewMode::Grid
                    };
                }
                tb_right -= bw + 4.0;
            }
            tb_right -= spacing::TOOLBAR_GAP;

            let filter_w = view_w;
            let filter_rect = Rect::from_min_size(
                Pos2::new(tb_right - filter_w, header_top),
                vec2(filter_w, toolbar_h),
            );
            let filter_resp = ui.allocate_rect(filter_rect, Sense::click());
            if filter_resp.hovered() {
                ui.painter().rect_filled(
                    filter_rect,
                    CornerRadius::same(radii::CONTROLS),
                    self.tokens.hover_fill,
                );
            }
            self.icons.paint_icon(
                ui,
                "filter",
                Rect::from_min_size(
                    filter_rect.min
                        + vec2(
                            layout::TOOLBAR_DROPDOWN_PAD,
                            (toolbar_h - layout::ICON_BOX) * 0.5,
                        ),
                    vec2(layout::ICON_BOX, layout::ICON_BOX),
                ),
                if state.filter_choice.is_active() {
                    self.tokens.accent
                } else {
                    self.tokens.text_secondary
                },
            );
            if filter_resp.clicked() {
                state.toggle_popup(ActivePopupMenu::Filter);
            }
            tb_right -= filter_w + spacing::TOOLBAR_GAP;

            let sort_w = view_w;
            let sort_rect = Rect::from_min_size(
                Pos2::new(tb_right - sort_w, header_top),
                vec2(sort_w, toolbar_h),
            );
            let sort_resp = ui.allocate_rect(sort_rect, Sense::click());
            if sort_resp.hovered() {
                ui.painter().rect_filled(
                    sort_rect,
                    CornerRadius::same(radii::CONTROLS),
                    self.tokens.hover_fill,
                );
            }
            self.icons.paint_icon(
                ui,
                "sort",
                Rect::from_min_size(
                    sort_rect.min
                        + vec2(
                            layout::TOOLBAR_DROPDOWN_PAD,
                            (toolbar_h - layout::ICON_BOX) * 0.5,
                        ),
                    vec2(layout::ICON_BOX, layout::ICON_BOX),
                ),
                self.tokens.text_secondary,
            );
            self.icons.paint_icon(
                ui,
                "chevron-down",
                Rect::from_min_size(
                    sort_rect.min
                        + vec2(
                            layout::TOOLBAR_DROPDOWN_PAD + layout::ICON_BOX + layout::TOOLBAR_GAP,
                            (toolbar_h - layout::TOOLBAR_CHEVRON_SIZE) * 0.5,
                        ),
                    vec2(layout::TOOLBAR_CHEVRON_SIZE, layout::TOOLBAR_CHEVRON_SIZE),
                ),
                self.tokens.text_secondary,
            );
            if sort_resp.clicked() {
                state.toggle_popup(ActivePopupMenu::Sort);
            }
            tb_right -= sort_w + spacing::TOOLBAR_GAP;

            let select_w = 84.0;
            let select_rect = Rect::from_min_size(
                Pos2::new(tb_right - select_w, header_top),
                vec2(select_w, toolbar_h),
            );
            let select_resp = ui.allocate_rect(select_rect, Sense::click());
            if select_resp.hovered() {
                ui.painter().rect_filled(
                    select_rect,
                    CornerRadius::same(radii::CONTROLS),
                    self.tokens.hover_fill,
                );
                if state.select_mode {
                    ui.painter().rect_filled(
                        select_rect,
                        CornerRadius::same(radii::CONTROLS),
                        self.tokens.selected_fill,
                    );
                    ui.painter().rect_stroke(
                        select_rect,
                        CornerRadius::same(radii::CONTROLS),
                        Stroke::new(1.0, self.tokens.accent),
                        StrokeKind::Inside,
                    );
                }
                self.icons.paint_icon(
                    ui,
                    "check-square",
                    Rect::from_min_size(
                        Pos2::new(select_rect.min.x + 8.0, select_rect.center().y - 8.0),
                        vec2(16.0, 16.0),
                    ),
                    if state.select_mode {
                        self.tokens.accent
                    } else {
                        self.tokens.text_secondary
                    },
                );
                ui.painter().text(
                    Pos2::new(select_rect.min.x + 30.0, select_rect.center().y),
                    Align2::LEFT_CENTER,
                    "Select",
                    FontId::proportional(typography::BODY),
                    if state.select_mode {
                        self.tokens.text_primary
                    } else {
                        self.tokens.text_secondary
                    },
                );
                if select_resp.clicked() {
                    state.select_mode = !state.select_mode;
                    if !state.select_mode {
                        state.selected_media.clear();
                    }
                }
            }
        }

            let dy = summary_pos.y + layout::SUMMARY_LINE_H + layout::SUMMARY_TO_FIRST_HEADING;
            ui.painter().hline(
                (rect.min.x + content_pad_x)..=(rect.max.x - content_pad_x),
                layout::snap_to_pixel(dy, ui.ctx().pixels_per_point()),
                Stroke::new(1.0, self.tokens.divider),
            );
            dy
        };

        let body_y = divider_y + if is_compact_home { 12.0 } else { layout::HEADING_TO_CONTENT };
        if state.selected_nav == NavItem::Scans && state.selected_folder.is_none() {
            let body_rect = Rect::from_min_max(
                Pos2::new(header_left, body_y),
                Pos2::new(rect.max.x, rect.max.y),
            );
            let mut body = ui.new_child(egui::UiBuilder::new().max_rect(body_rect));
            crate::ui_helpers::slim_vscroll(&mut body, "scans_redesign_scroll", |ui| {
                egui::Frame::new()
                    .inner_margin(egui::Margin {
                        left: 0,
                        right: content_pad_x as i8,
                        top: 4,
                        bottom: 18,
                    })
                    .show(ui, |ui| {
                        let valid_scanned = state.dedupe_visible_items(items);

                        let total_scanned_bytes: u64 = valid_scanned.iter().map(|i| i.size_bytes).sum();
                        let on_accent = crate::ui_kit::contrast_on_accent(self.tokens.accent);
                        let avail_w = ui.available_width().max(280.0);

                        let render_scan_header_buttons = |ui: &mut Ui, action: &mut ShellAction| {
                            let rescan_btn = egui::Button::new(
                                egui::RichText::new("↻ Rescan all")
                                    .size(13.0)
                                    .strong()
                                    .color(self.tokens.text_primary),
                            )
                            .fill(self.tokens.field_fill)
                            .stroke(Stroke::new(1.0, self.tokens.divider))
                            .corner_radius(CornerRadius::same(8))
                            .min_size(vec2(112.0, 36.0));
                            let r_resp = ui.add(rescan_btn).on_hover_cursor(CursorIcon::PointingHand);
                            if r_resp.has_focus() {
                                ui.painter().rect_stroke(r_resp.rect.expand(1.5), CornerRadius::same(9), Stroke::new(2.0, self.tokens.accent), StrokeKind::Outside);
                            }
                            if r_resp.clicked() {
                                *action = ShellAction::ScanAllFolders;
                            }

                            let add_btn = egui::Button::new(
                                egui::RichText::new("+ Add folder")
                                    .size(13.0)
                                    .strong()
                                    .color(on_accent),
                            )
                            .fill(self.tokens.accent)
                            .corner_radius(CornerRadius::same(8))
                            .min_size(vec2(120.0, 36.0));
                            let a_resp = ui.add(add_btn).on_hover_cursor(CursorIcon::PointingHand);
                            if a_resp.has_focus() {
                                ui.painter().rect_stroke(a_resp.rect.expand(1.5), CornerRadius::same(9), Stroke::new(2.0, self.tokens.accent), StrokeKind::Outside);
                            }
                            if a_resp.clicked() {
                                *action = ShellAction::AddFolderPicker;
                            }
                        };

                        let cinema = state.settings.skin_id.eq_ignore_ascii_case("netflix");
                        if cinema {
                            let red = Color32::from_rgb(229,9,20);
                            let add = |ui: &mut Ui| ui.add(egui::Button::new(
                                egui::RichText::new("+ Add folder").strong().color(Color32::WHITE))
                                .fill(red).stroke(Stroke::NONE).corner_radius(18)
                                .min_size(vec2(132.,38.))).on_hover_cursor(CursorIcon::PointingHand).clicked();
                            if state.root_folders.is_empty() {
                                ui.add_space(((body_rect.height()-236.)*0.5).max(8.));
                                ui.vertical_centered(|ui| {
                                    let (icon,_) = ui.allocate_exact_size(vec2(76.,76.),Sense::hover());
                                    ui.painter().circle_filled(icon.center(),38.,Color32::from_rgb(63,18,29));
                                    crate::icons::paint_asset(ui.painter(),icon.shrink(19.),"folder-plus",Color32::from_rgb(255,71,83));
                                    ui.add_space(12.);
                                    ui.label(egui::RichText::new("Folder Scans").size(27.).strong().color(Color32::WHITE));
                                    ui.label(egui::RichText::new("Add a folder to scan for movies, shows and music.").size(14.).color(self.tokens.text_secondary));
                                    ui.add_space(16.);
                                    if add(ui) { action = ShellAction::AddFolderPicker; }
                                });
                            } else {
                                ui.horizontal_wrapped(|ui| {
                                    ui.label(egui::RichText::new("Folder Scans").size(26.).strong().color(Color32::WHITE));
                                    if ui.available_width() < 265. { ui.end_row(); }
                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        if add(ui) { action = ShellAction::AddFolderPicker; }
                                        if ui.add(egui::Button::new("Rescan all").fill(Color32::from_gray(45))
                                            .corner_radius(18).min_size(vec2(110.,38.))).clicked() {
                                            action = ShellAction::ScanAllFolders;
                                        }
                                    });
                                });
                                ui.add_space(14.);
                                egui::Frame::new().fill(Color32::from_rgb(30,25,30)).corner_radius(14).inner_margin(16).show(ui, |ui| {
                                    ui.set_width(ui.available_width());
                                    ui.horizontal_wrapped(|ui| {
                                        ui.spacing_mut().item_spacing = vec2(20.,10.);
                                        for (label,value) in [("Folders",state.root_folders.len().to_string()),("Media files",valid_scanned.len().to_string()),("Excluded",state.excluded_paths.len().to_string()),("Total size",if total_scanned_bytes==0 {"0 B".into()} else {format_file_size(total_scanned_bytes)})] {
                                            ui.vertical(|ui| {
                                                ui.set_width(((avail_w-94.)/4.).max(92.));
                                                ui.label(egui::RichText::new(label).size(12.).color(self.tokens.text_secondary));
                                                ui.label(egui::RichText::new(value).size(19.).strong().color(Color32::WHITE));
                                            });
                                        }
                                    });
                                });
                                ui.add_space(18.);
                                ui.label(egui::RichText::new("Watched folders").size(17.).strong());
                                ui.add_space(6.);
                            }
                        } else {
                        if avail_w >= 620.0 {
                            let right_btns_w = 248.0;
                            let left_hdr_w = (avail_w - right_btns_w - 16.0).max(220.0);
                            let hdr_h = 54.0;
                            ui.allocate_ui_with_layout(vec2(avail_w, hdr_h), Layout::left_to_right(Align::Center), |ui| {
                                ui.allocate_ui_with_layout(vec2(left_hdr_w, hdr_h), Layout::top_down(Align::Min), |ui| {
                                    ui.set_min_width(left_hdr_w);
                                    ui.set_max_width(left_hdr_w);
                                    ui.label(
                                        egui::RichText::new("Folder Scans")
                                            .size(26.0)
                                            .strong()
                                            .color(self.tokens.text_primary),
                                    );
                                    ui.add_space(4.0);
                                    ui.label(
                                        egui::RichText::new("Manage watched folders, monitor scan results, and restore excluded subfolders.")
                                            .size(13.0)
                                            .color(self.tokens.text_secondary),
                                    );
                                });
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    ui.spacing_mut().item_spacing = vec2(10.0, 8.0);
                                    let add_btn = egui::Button::new(
                                        egui::RichText::new("+ Add folder")
                                            .size(13.0)
                                            .strong()
                                            .color(on_accent),
                                    )
                                    .fill(self.tokens.accent)
                                    .corner_radius(CornerRadius::same(8))
                                    .min_size(vec2(120.0, 36.0));
                                    let a_resp = ui.add(add_btn).on_hover_cursor(CursorIcon::PointingHand);
                                    if a_resp.has_focus() {
                                        ui.painter().rect_stroke(a_resp.rect.expand(1.5), CornerRadius::same(9), Stroke::new(2.0, self.tokens.accent), StrokeKind::Outside);
                                    }
                                    if a_resp.clicked() {
                                        action = ShellAction::AddFolderPicker;
                                    }

                                    let rescan_btn = egui::Button::new(
                                        egui::RichText::new("↻ Rescan all")
                                            .size(13.0)
                                            .strong()
                                            .color(self.tokens.text_primary),
                                    )
                                    .fill(self.tokens.field_fill)
                                    .stroke(Stroke::new(1.0, self.tokens.divider))
                                    .corner_radius(CornerRadius::same(8))
                                    .min_size(vec2(112.0, 36.0));
                                    let r_resp = ui.add(rescan_btn).on_hover_cursor(CursorIcon::PointingHand);
                                    if r_resp.has_focus() {
                                        ui.painter().rect_stroke(r_resp.rect.expand(1.5), CornerRadius::same(9), Stroke::new(2.0, self.tokens.accent), StrokeKind::Outside);
                                    }
                                    if r_resp.clicked() {
                                        action = ShellAction::ScanAllFolders;
                                    }
                                });
                            });
                        } else {
                            ui.label(
                                egui::RichText::new("Folder Scans")
                                    .size(26.0)
                                    .strong()
                                    .color(self.tokens.text_primary),
                            );
                            ui.add_space(4.0);
                            ui.label(
                                egui::RichText::new("Manage watched folders, monitor scan results, and restore excluded subfolders.")
                                    .size(13.0)
                                    .color(self.tokens.text_secondary),
                            );
                            ui.add_space(10.0);
                            ui.horizontal_wrapped(|ui| {
                                ui.spacing_mut().item_spacing = vec2(10.0, 8.0);
                                render_scan_header_buttons(ui, &mut action);
                            });
                        }

                        ui.add_space(18.0);
                        let stats = [
                            ("Folders", state.root_folders.len().to_string(), "folder", self.tokens.accent),
                            ("Media files", valid_scanned.len().to_string(), "film-strip", self.tokens.success),
                            ("Excluded", state.excluded_paths.len().to_string(), "eye-slash", self.tokens.warning),
                        ];
                        ui.columns(3, |cols| {
                            for (col, (label, value, icon, color)) in cols.iter_mut().zip(stats) {
                                let width = col.available_width();
                                let (rect, _) = col.allocate_exact_size(vec2(width, 64.), Sense::hover());
                                let tint = crate::history::row::lerp_color(self.tokens.card_fill, color, 0.12);
                                crate::history::row::paint_rounded_h_gradient(col.painter(), rect, CornerRadius::same(12),
                                    tint, self.tokens.card_fill);
                                col.painter().rect_stroke(rect, 12, Stroke::new(1., self.tokens.card_border), StrokeKind::Inside);
                                col.painter().text(rect.min + vec2(10., 17.), Align2::LEFT_CENTER,
                                    label, FontId::proportional(11.5), self.tokens.text_secondary);
                                col.painter().text(rect.min + vec2(10., 40.), Align2::LEFT_CENTER,
                                    value, FontId::proportional(19.), self.tokens.text_primary);
                                if width > 116. {
                                    self.icons.paint_icon(col, icon, Rect::from_center_size(
                                        rect.right_center() - vec2(24., 0.), vec2(22., 22.)), color);
                                }
                            }
                        });
                        ui.add_space(12.);
                        ui.label(egui::RichText::new(format!("{} across all watched folders", format_file_size(total_scanned_bytes)))
                            .size(12.).color(self.tokens.text_secondary));
                        ui.add_space(12.0);
                        ui.label(
                            egui::RichText::new("WATCHED FOLDERS")
                                .size(11.5)
                                .strong()
                                .color(self.tokens.text_secondary),
                        );
                        ui.add_space(8.0);

                        }
                        if state.root_folders.is_empty() && !cinema {
                            egui::Frame::new()
                                .fill(self.tokens.card_fill)
                                .stroke(Stroke::new(1.0, self.tokens.divider))
                                .corner_radius(CornerRadius::same(12))
                                .inner_margin(20.0)
                                .show(ui, |ui| {
                                    ui.set_width(ui.available_width());
                                    ui.label(
                                        egui::RichText::new("No watched folders yet. Click \"+ Add folder\" above to add your media folders.")
                                            .size(13.0)
                                            .color(self.tokens.text_secondary),
                                    );
                                });
                        } else if !state.root_folders.is_empty() {
                            let columns = if avail_w >= 1000. && state.root_folders.len() > 1 { 2 } else { 1 };
                            for roots in state.root_folders.chunks(columns) {
                                ui.columns(columns, |cols| {
                                for (ui, root) in cols.iter_mut().zip(roots) {
                                let status = state
                                    .scan_status
                                    .get(&root.path)
                                    .map(String::as_str)
                                    .unwrap_or("Ready");
                                let status_lower = status.to_lowercase();
                                let is_scanning = status_lower.contains("scanning");
                                let is_warn = status_lower.contains("error")
                                    || status_lower.contains("missing")
                                    || status_lower.contains("fail");
                                let folder_items: Vec<&MediaItem> = valid_scanned
                                    .iter()
                                    .filter(|i| {
                                        valor_core::path_utils::path_is_within(
                                            std::path::Path::new(&i.file_path),
                                            &root.path,
                                        )
                                    })
                                    .collect();
                                let folder_count = folder_items.len();
                                let folder_bytes: u64 = folder_items.iter().map(|i| i.size_bytes).sum();

                                let card_border = if is_scanning {
                                    Stroke::new(1.5, self.tokens.accent)
                                } else if is_warn {
                                    Stroke::new(1.0, self.tokens.warning.gamma_multiply(0.5))
                                } else {
                                    Stroke::new(1.0, self.tokens.divider)
                                };
                                let status_col = if is_scanning {
                                    self.tokens.accent
                                } else if is_warn {
                                    self.tokens.warning
                                } else {
                                    self.tokens.success
                                };

                                egui::Frame::new()
                                    .fill(if cinema {Color32::from_rgb(29,26,31)} else {self.tokens.card_fill})
                                    .stroke(card_border)
                                    .corner_radius(CornerRadius::same(12))
                                    .inner_margin(12.0)
                                    .show(ui, |ui| {
                                        ui.set_width(ui.available_width());
                                        let inner_w = ui.available_width().max(220.0);
                                        let actions_min_w = 352.0;
                                        let side_by_side = inner_w >= 660.0;
                                        let left_col_w = if side_by_side {
                                            (inner_w - actions_min_w - 16.0).max(200.0)
                                        } else {
                                            inner_w
                                        };

                                        let render_left_info = |ui: &mut Ui, max_w: f32| {
                                            ui.set_max_width(max_w);
                                            ui.horizontal(|ui| {
                                                let (f_icon_r, _) = ui.allocate_exact_size(vec2(38.0, 38.0), Sense::hover());
                                                ui.painter().rect(
                                                    f_icon_r,
                                                    CornerRadius::same(10),
                                                    self.tokens.soft_accent,
                                                    Stroke::new(1.0, self.tokens.accent.gamma_multiply(0.35)),
                                                    StrokeKind::Inside,
                                                );
                                                self.icons.paint_icon(
                                                    ui,
                                                    "folder",
                                                    f_icon_r.shrink(9.0),
                                                    self.tokens.accent,
                                                );
                                                ui.add_space(8.0);
                                                let txt_max_w = (max_w - 50.0).max(120.0);
                                                ui.vertical(|ui| {
                                                    ui.set_max_width(txt_max_w);
                                                    let name_txt = crate::ui_helpers::truncate_text_exact(
                                                        ui.painter(),
                                                        &root.name,
                                                        FontId::proportional(15.5),
                                                        txt_max_w,
                                                    );
                                                    ui.label(
                                                        egui::RichText::new(name_txt)
                                                            .size(15.5)
                                                            .strong()
                                                            .color(self.tokens.text_primary),
                                                    );
                                                    let path_full = root.path.display().to_string();
                                                    let path_txt = crate::ui_helpers::truncate_text_exact(
                                                        ui.painter(),
                                                        &path_full,
                                                        FontId::proportional(12.0),
                                                        txt_max_w,
                                                    );
                                                    ui.label(
                                                        egui::RichText::new(path_txt)
                                                            .size(12.0)
                                                            .color(self.tokens.text_secondary),
                                                    );
                                                });
                                            });

                                            ui.add_space(10.0);
                                            ui.horizontal_wrapped(|ui| {
                                                ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                                                let paint_chip = |ui: &mut Ui, label: &str, col: Color32, bg: Color32| {
                                                    let font = FontId::proportional(11.5);
                                                    let max_txt = (max_w - 28.0).max(60.0);
                                                    let clipped = crate::ui_helpers::truncate_text_exact(
                                                        ui.painter(),
                                                        label,
                                                        font.clone(),
                                                        max_txt,
                                                    );
                                                    let galley = ui.painter().layout_no_wrap(clipped, font, col);
                                                    let pill_w = galley.size().x + 18.0;
                                                    let pill_h = 22.0;
                                                    let (pr, _) = ui.allocate_exact_size(vec2(pill_w, pill_h), Sense::hover());
                                                    ui.painter().rect(
                                                        pr,
                                                        CornerRadius::same(11),
                                                        bg,
                                                        Stroke::new(1.0, col.gamma_multiply(0.38)),
                                                        StrokeKind::Inside,
                                                    );
                                                    ui.painter().galley(
                                                        Pos2::new(pr.left() + 9.0, pr.center().y - galley.size().y * 0.5),
                                                        galley,
                                                        col,
                                                    );
                                                };

                                                paint_chip(
                                                    ui,
                                                    &format!("{folder_count} indexed · {}", format_file_size(folder_bytes)),
                                                    self.tokens.text_primary,
                                                    self.tokens.field_fill,
                                                );

                                                let parts: Vec<&str> = status
                                                    .split('·')
                                                    .map(str::trim)
                                                    .filter(|s| !s.is_empty())
                                                    .collect();
                                                if parts.is_empty() {
                                                    paint_chip(ui, status, status_col, status_col.gamma_multiply(0.14));
                                                } else {
                                                    for (p_idx, part) in parts.iter().enumerate() {
                                                        let lower = part.to_lowercase();
                                                        let p_col = if lower.contains("error") && !lower.starts_with("0 ") {
                                                            self.tokens.warning
                                                        } else if lower.contains("fail") || lower.contains("missing") {
                                                            self.tokens.danger_text
                                                        } else if p_idx == 0 {
                                                            status_col
                                                        } else {
                                                            self.tokens.text_secondary
                                                        };
                                                        let p_bg = if p_idx == 0 || (lower.contains("error") && !lower.starts_with("0 ")) || lower.contains("fail") {
                                                            p_col.gamma_multiply(0.14)
                                                        } else {
                                                            self.tokens.field_fill
                                                        };
                                                        let text = (*part).to_string();
                                                        paint_chip(ui, &text, p_col, p_bg);
                                                    }
                                                }
                                            });
                                        };

                                        let render_folder_buttons = |ui: &mut Ui, action: &mut ShellAction, rtl: bool| {
                                            let mk_btn = |label: &str, fill: Color32, stroke: Stroke, text_col: Color32, bold: bool| {
                                                let rt = if bold {
                                                    egui::RichText::new(label).size(12.5).strong().color(text_col)
                                                } else {
                                                    egui::RichText::new(label).size(12.5).color(text_col)
                                                };
                                                egui::Button::new(rt)
                                                    .fill(fill)
                                                    .stroke(stroke)
                                                    .corner_radius(CornerRadius::same(8))
                                                    .min_size(vec2(74.0, 34.0))
                                            };
                                            let btn_scan = mk_btn(
                                                "Scan now",
                                                self.tokens.accent,
                                                Stroke::NONE,
                                                on_accent,
                                                true,
                                            );
                                            let btn_open = mk_btn(
                                                "Open",
                                                self.tokens.field_fill,
                                                Stroke::new(1.0, self.tokens.divider),
                                                self.tokens.text_primary,
                                                false,
                                            );
                                            let btn_excl = mk_btn(
                                                "Exclude…",
                                                self.tokens.warning.gamma_multiply(0.12),
                                                Stroke::new(1.0, self.tokens.warning.gamma_multiply(0.38)),
                                                self.tokens.warning,
                                                false,
                                            );
                                            let btn_rm = mk_btn(
                                                "Remove",
                                                self.tokens.danger_bg,
                                                Stroke::new(1.0, self.tokens.danger_border),
                                                self.tokens.danger_text,
                                                false,
                                            );

                                            let focus_paint = |ui: &Ui, resp: &egui::Response| {
                                                if resp.has_focus() {
                                                    ui.painter().rect_stroke(resp.rect.expand(1.5), CornerRadius::same(9), Stroke::new(2.0, self.tokens.accent), StrokeKind::Outside);
                                                }
                                            };

                                            if rtl {
                                                let r4 = ui.add(btn_rm);
                                                focus_paint(ui, &r4);
                                                if r4.clicked() {
                                                    *action = ShellAction::RemoveFolder(root.path.clone());
                                                }
                                                let r3 = ui.add(btn_excl);
                                                focus_paint(ui, &r3);
                                                if r3.clicked() {
                                                    *action = ShellAction::ExcludeSubfolderInRoot(root.path.clone());
                                                }
                                                let r2 = ui.add(btn_open);
                                                focus_paint(ui, &r2);
                                                if r2.clicked() {
                                                    *action = ShellAction::OpenInExplorer(root.path.clone());
                                                }
                                                let r1 = ui.add(btn_scan);
                                                focus_paint(ui, &r1);
                                                if r1.clicked() {
                                                    *action = ShellAction::ScanFolder(root.path.clone());
                                                }
                                            } else {
                                                let r1 = ui.add(btn_scan);
                                                focus_paint(ui, &r1);
                                                if r1.clicked() {
                                                    *action = ShellAction::ScanFolder(root.path.clone());
                                                }
                                                let r2 = ui.add(btn_open);
                                                focus_paint(ui, &r2);
                                                if r2.clicked() {
                                                    *action = ShellAction::OpenInExplorer(root.path.clone());
                                                }
                                                let r3 = ui.add(btn_excl);
                                                focus_paint(ui, &r3);
                                                if r3.clicked() {
                                                    *action = ShellAction::ExcludeSubfolderInRoot(root.path.clone());
                                                }
                                                let r4 = ui.add(btn_rm);
                                                focus_paint(ui, &r4);
                                                if r4.clicked() {
                                                    *action = ShellAction::RemoveFolder(root.path.clone());
                                                }
                                            }
                                        };

                                        if side_by_side {
                                            ui.horizontal_top(|ui| {
                                                ui.allocate_ui_with_layout(
                                                    vec2(left_col_w, 0.0),
                                                    Layout::top_down(Align::Min),
                                                    |ui| {
                                                        ui.set_min_width(left_col_w);
                                                        render_left_info(ui, left_col_w);
                                                    },
                                                );
                                                ui.allocate_ui_with_layout(
                                                    vec2(actions_min_w, 40.0),
                                                    Layout::right_to_left(Align::Center),
                                                    |ui| {
                                                        ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
                                                        render_folder_buttons(ui, &mut action, true);
                                                    },
                                                );
                                            });
                                        } else {
                                            render_left_info(ui, left_col_w);
                                            ui.add_space(12.0);
                                            ui.horizontal_wrapped(|ui| {
                                                ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
                                                render_folder_buttons(ui, &mut action, false);
                                            });
                                        }
                                    });
                                }
                                });
                                ui.add_space(10.);
                            }
                        }
                    });
            });
        } else if state.selected_nav == NavItem::History && state.selected_folder.is_none() {
            if history.is_empty() {
                ui.painter().text(
                    Pos2::new(header_left, body_y),
                    Align2::LEFT_TOP,
                    "Nothing in your history yet.",
                    FontId::proportional(typography::BODY),
                    self.tokens.text_secondary,
                );
            } else {
                self.render_history_rows(
                    ui,
                    header_left,
                    body_y,
                    rect.max.x - content_pad_x,
                    history,
                    &mut action,
                );
            }
        } else if state.selected_nav == NavItem::Playlists && state.selected_folder.is_none() {
            let content_rect = Rect::from_min_max(
                Pos2::new(header_left, body_y),
                Pos2::new(rect.max.x, rect.max.y),
            );
            let mut sub_ui = ui.new_child(egui::UiBuilder::new().max_rect(content_rect));
            sub_ui.set_clip_rect(content_rect);
            crate::playlists_tab::render_playlists_view(
                &mut sub_ui,
                state,
                items,
                &self.tokens,
                textures,
                &mut action,
            );
        } else if state.selected_nav == NavItem::Servers && state.selected_folder.is_none() {
            let content_rect = Rect::from_min_max(
                Pos2::new(header_left, body_y),
                Pos2::new(rect.max.x, rect.max.y),
            );
            let mut sub_ui = ui.new_child(egui::UiBuilder::new().max_rect(content_rect));
            sub_ui.set_clip_rect(content_rect);
            crate::servers_page::render_servers_page(
                &mut sub_ui,
                state,
                &self.tokens,
                items,
                textures,
                &mut action,
            );
        } else if state.selected_nav == NavItem::Theme && state.selected_folder.is_none() {
            let content_rect = Rect::from_min_max(
                Pos2::new(header_left, body_y),
                Pos2::new(rect.max.x, rect.max.y),
            );
            let mut sub_ui = ui.new_child(egui::UiBuilder::new().max_rect(content_rect));
            crate::ui_helpers::slim_vscroll(&mut sub_ui, "themes_nav_scroll", |ui| {
                egui::Frame::new()
                    .inner_margin(egui::Margin {
                        left: 0,
                        right: content_pad_x as i8,
                        top: 0,
                        bottom: 16,
                    })
                    .show(ui, |ui| {
                        let before = state.settings.clone();
                        if let Some(next) = crate::settings_page::appearance(ui, state, self.tokens) {
                            action = next;
                        }
                        if before != state.settings {
                            let _ = state.settings.save();
                        }
                    });
                });
        } else if state.selected_nav == NavItem::Home
            && state.selected_folder.is_none()
            && !this_pc_main_view_top
        {
            let home_top = if state.settings.skin_id.eq_ignore_ascii_case("netflix") {
                body_y
            } else {
                rect.min.y
            };
            let content_rect = Rect::from_min_max(
                Pos2::new(header_left, home_top),
                Pos2::new(rect.max.x, rect.max.y),
            );
            let mut home_ui = ui.new_child(egui::UiBuilder::new().max_rect(content_rect));
            action = self.render_home_page(
                &mut home_ui,
                content_pad_x,
                state,
                items,
                history,
                positions,
                textures,
                hero,
            );
        } else if state.selected_nav == NavItem::Home
            || state.selected_nav == NavItem::Library
            || state.selected_folder.is_some()
        {
            let gallery_key = crate::shell_state::GalleryCacheKey {
                data_rev: state.data_revision,
                items_ptr: items.as_ptr() as usize,
                items_len: items.len(),
                excluded_len: state.excluded_paths.len(),
                selected_folder: state.selected_folder.clone(),
                search_query: String::new(),
                filter_progress: state.filter_choice.progress,
                filter_resolution: state.filter_choice.resolution,
                filter_hdr: state.filter_choice.hdr_only,
                sort_field: state.sort_choice.field,
                sort_asc: state.sort_choice.ascending,
            };
            let gallery_items: std::sync::Arc<Vec<MediaItem>> = if state.folder_cache.gallery_key.as_ref() == Some(&gallery_key) {
                std::sync::Arc::clone(&state.folder_cache.gallery_items)
            } else {
                let mut built: Vec<MediaItem> = items
                    .iter()
                    .filter(|item| {
                        if !state.is_item_visible(item)
                        {
                            return false;
                        }
                        let item_path = PathBuf::from(&item.file_path);
                        state.selected_folder.as_ref().is_none_or(|folder| {
                            if let Some((srv_id, maybe_lib_id)) =
                                crate::shell_state::parse_server_folder_path(folder)
                            {
                                return state.all_remote_items.iter().any(|r| {
                                    r.server_id == srv_id
                                        && maybe_lib_id
                                            .as_ref()
                                            .is_none_or(|lid| r.folder_remainder(lid).is_some())
                                        && (r.fingerprint == item.fingerprint
                                            || r.stream_url == item.file_path)
                                });
                            }
                            valor_core::path_utils::path_is_within(&item_path, folder)
                        })
                    })
                    .cloned()
                    .collect();
                built = state.dedupe_visible_items(&built);
                if state.filter_choice.progress != ProgressFilter::All
                    || state.filter_choice.resolution != crate::view_models::ResolutionFilter::All
                    || state.filter_choice.hdr_only
                {
                    built.retain(|item| {
                        let progress = history
                            .iter()
                            .find(|entry| entry.current_item_fingerprint == item.fingerprint)
                            .map(|entry| entry.progress_ratio);
                        let prog_ok = match state.filter_choice.progress {
                            ProgressFilter::All => true,
                            ProgressFilter::InProgress => {
                                progress.is_some_and(|value| value > 0.0 && value < 1.0)
                            }
                            ProgressFilter::Unwatched => progress.is_none_or(|value| value <= 0.0),
                            ProgressFilter::Watched => progress.is_some_and(|value| value >= 1.0),
                        };
                        let h = item.height.unwrap_or(0);
                        let res_ok = match state.filter_choice.resolution {
                            crate::view_models::ResolutionFilter::All => true,
                            crate::view_models::ResolutionFilter::Res4K => h >= 2100,
                            crate::view_models::ResolutionFilter::Res1080p => h >= 1000 && h < 2100,
                            crate::view_models::ResolutionFilter::Res720p => h > 0 && h < 1000,
                        };
                        let hdr_ok = !state.filter_choice.hdr_only || item.is_hdr;
                        prog_ok && res_ok && hdr_ok
                    });
                }
                match state.sort_choice.field {
                    SortField::Name => built.sort_by(|a, b| {
                        valor_core::path_utils::natural_cmp(&a.title, &b.title)
                    }),
                    SortField::DateModified => built.sort_by_key(|item| item.updated_at),
                    SortField::DateCreated | SortField::DateTaken => {
                        built.sort_by_key(|item| item.created_at)
                    }
                }
                if !state.sort_choice.ascending {
                    built.reverse();
                }
                let arc = std::sync::Arc::new(built);
                if state.filter_choice.progress == ProgressFilter::All {
                    state.folder_cache.gallery_key = Some(gallery_key);
                    state.folder_cache.gallery_items = std::sync::Arc::clone(&arc);
                }
                arc
            };
            let this_pc_main_view: bool = ui
                .ctx()
                .data(|d| d.get_temp(egui::Id::new("valor_this_pc_main_view")))
                .unwrap_or(false)
                || (state.selected_nav == NavItem::Library
                    && state.library_subview == crate::shell_state::LibrarySubView::Folders);
            let use_this_pc_explorer = this_pc_main_view || state.selected_folder.is_some();

            if gallery_items.is_empty() && !use_this_pc_explorer {
                return self.empty_library(ui,rect.center(),state.root_folders.is_empty());
            } else {
                if !use_this_pc_explorer && state.select_mode
                    && ui.input(|input| input.modifiers.command && input.key_pressed(Key::A))
                {
                    state.selected_media =
                        gallery_items.iter().map(|item| item.id.clone()).collect();
                }
                if use_this_pc_explorer {
                    let inset = if state.settings.skin_id.eq_ignore_ascii_case("netflix") { 16. } else { content_pad_x.min(24.) };
                    let content_rect = Rect::from_min_max(
                        Pos2::new(rect.left() + inset, body_y),
                        Pos2::new(rect.right() - inset, rect.bottom()),
                    );
                    let mut folder_ui = ui.new_child(egui::UiBuilder::new().max_rect(content_rect));
                    action = self.render_this_pc_folder_page(
                        &mut folder_ui,
                        state,
                        &gallery_items,
                        positions,
                        textures,
                    );
                } else if state.library_view == crate::view_models::ViewMode::List {
                    self.render_gallery_list(
                        ui,
                        header_left,
                        body_y,
                        rect.max.x - content_pad_x,
                        &gallery_items,
                        state,
                        &mut action,
                    );
                } else {
                    self.render_gallery_tiles(
                        ui,
                        header_left,
                        body_y,
                        rect.max.x - content_pad_x,
                        &gallery_items,
                        state,
                        &mut action,
                        textures,
                    );
                }
            }
        }

        action
    }

    #[allow(clippy::too_many_arguments)]
    fn render_gallery_list(
        &self,
        ui: &mut Ui,
        left: f32,
        top: f32,
        right: f32,
        items: &[MediaItem],
        state: &mut ShellState,
        action: &mut ShellAction,
    ) {
        let content_rect = Rect::from_min_max(
            Pos2::new(left, top),
            Pos2::new(ui.max_rect().max.x, ui.max_rect().max.y),
        );
        let mut list_ui = ui.new_child(egui::UiBuilder::new().max_rect(content_rect));
        let avail_w = (right - left).max(list_ui.available_width() - 20.0);
        let total_table_w = state.movie_list_col_widths.iter().sum::<f32>().max(avail_w);
        let header_titles = [
            "Name",
            "Date",
            "Type",
            "Size",
            "Length",
            "Quality",
            "Last Played",
            "Time Spent",
            "Skips",
        ];

        let mut sorted: Vec<&MediaItem> = items.iter().collect();
        sorted.sort_by(|a, b| {
            let ord = match state.list_sort_col {
                0 => valor_core::path_utils::natural_cmp(&a.title, &b.title),
                1 => a.created_at.cmp(&b.created_at),
                2 => a
                    .file_path
                    .rsplit('.')
                    .next()
                    .unwrap_or("")
                    .cmp(b.file_path.rsplit('.').next().unwrap_or("")),
                3 => a.size_bytes.cmp(&b.size_bytes),
                4 => a.duration.total_cmp(&b.duration),
                5 => a.height.cmp(&b.height),
                6 => {
                    let ta = state.media_telemetry.get(&a.fingerprint).and_then(|t| t.last_played_at);
                    let tb = state.media_telemetry.get(&b.fingerprint).and_then(|t| t.last_played_at);
                    ta.cmp(&tb)
                }
                7 => {
                    let ta = state.media_telemetry.get(&a.fingerprint).map(|t| t.time_spent_secs).unwrap_or(0.0);
                    let tb = state.media_telemetry.get(&b.fingerprint).map(|t| t.time_spent_secs).unwrap_or(0.0);
                    ta.total_cmp(&tb)
                }
                8 => {
                    let ta = state.media_telemetry.get(&a.fingerprint).map(|t| t.skips_used).unwrap_or(0);
                    let tb = state.media_telemetry.get(&b.fingerprint).map(|t| t.skips_used).unwrap_or(0);
                    ta.cmp(&tb)
                }
                _ => std::cmp::Ordering::Equal,
            };
            if state.list_sort_asc { ord } else { ord.reverse() }
        });

        egui::ScrollArea::horizontal()
            .id_salt("home_list_hscroll")
            .show(&mut list_ui, |ui| {
                ui.set_min_width(total_table_w);
                let (header_rect, _) =
                    ui.allocate_exact_size(vec2(total_table_w, 28.0), Sense::hover());
                ui.painter()
                    .rect_filled(header_rect, CornerRadius::ZERO, self.tokens.field_fill);

                let mut col_x = header_rect.left();
                for i in 0..9 {
                    let col_w = state.movie_list_col_widths[i];
                    let cell_rect = Rect::from_min_size(
                        Pos2::new(col_x, header_rect.top()),
                        vec2((col_w - 6.0).max(20.0), header_rect.height()),
                    );
                    let cell_resp = ui.interact(
                        cell_rect,
                        ui.scope_id().with(("home_col_sort", i)),
                        Sense::click(),
                    );
                    let is_active = state.list_sort_col == i;
                    if cell_resp.hovered() {
                        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                        ui.painter()
                            .rect_filled(cell_rect, CornerRadius::ZERO, self.tokens.hover_fill);
                    } else if is_active {
                        ui.painter().rect_filled(
                            cell_rect,
                            CornerRadius::ZERO,
                            self.tokens.selected_fill,
                        );
                    }
                    let galley = ui.painter().layout_no_wrap(
                        header_titles[i].to_string(),
                        FontId::proportional(11.5),
                        if is_active {
                            Color32::WHITE
                        } else {
                            self.tokens.text_tertiary
                        },
                    );
                    let t_pos =
                        Pos2::new(col_x + 10.0, header_rect.center().y - galley.size().y * 0.5);
                    let icon_x = t_pos.x + galley.size().x + 8.0;
                    ui.painter()
                        .galley(t_pos, galley, self.tokens.text_tertiary);
                    if is_active {
                        let cy = header_rect.center().y;
                        let dir = if state.list_sort_asc { -1.0 } else { 1.0 };
                        ui.painter().line_segment(
                            [Pos2::new(icon_x, cy - 2.0 * dir), Pos2::new(icon_x + 3.5, cy + 2.0 * dir)],
                            Stroke::new(1.4, self.tokens.accent),
                        );
                        ui.painter().line_segment(
                            [Pos2::new(icon_x + 3.5, cy + 2.0 * dir), Pos2::new(icon_x + 7.0, cy - 2.0 * dir)],
                            Stroke::new(1.4, self.tokens.accent),
                        );
                    }
                    if cell_resp.clicked() {
                        if state.list_sort_col == i {
                            state.list_sort_asc = !state.list_sort_asc;
                        } else {
                            state.list_sort_col = i;
                            state.list_sort_asc = true;
                        }
                    }

                    let div_rect = Rect::from_min_size(
                        Pos2::new(col_x + col_w - 4.0, header_rect.top()),
                        vec2(8.0, header_rect.height()),
                    );
                    let div_resp = ui.interact(
                        div_rect,
                        ui.scope_id().with(("home_col_div", i)),
                        Sense::drag(),
                    );
                    if div_resp.hovered() || div_resp.dragged() {
                        ui.ctx().set_cursor_icon(CursorIcon::ResizeHorizontal);
                    }
                    if div_resp.dragged() {
                        state.movie_list_col_widths[i] =
                            (state.movie_list_col_widths[i] + div_resp.drag_delta().x).max(40.0);
                    }
                    ui.painter().line_segment(
                        [
                            Pos2::new(col_x + col_w, header_rect.top() + 4.0),
                            Pos2::new(col_x + col_w, header_rect.bottom() - 4.0),
                        ],
                        Stroke::new(1.0, self.tokens.divider),
                    );
                    col_x += col_w;
                }

                crate::ui_helpers::slim_vscroll_rows(
                    ui,
                    "home_list_vscroll",
                    30.0,
                    sorted.len(),
                    |ui, row_range| {
                        for idx in row_range {
                            let item = sorted[idx];
                            let (row_rect, row_resp) = ui.allocate_exact_size(
                                vec2(total_table_w, 30.0),
                                Sense::click(),
                            );
                            if row_resp.hovered() {
                                ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                                ui.painter().rect_filled(
                                    row_rect,
                                    CornerRadius::ZERO,
                                    self.tokens.hover_fill,
                                );
                            } else if idx % 2 == 1 {
                                ui.painter().rect_filled(
                                    row_rect,
                                    CornerRadius::ZERO,
                                    Color32::from_white_alpha(4),
                                );
                            }
                            let mut cx = row_rect.left();
                            let w = &state.movie_list_col_widths;
                            let display_name = format_home_title(item);
                            let ext = item
                                .file_path
                                .rsplit('.')
                                .next()
                                .unwrap_or("")
                                .to_ascii_uppercase();
                            let size_gb = (item.size_bytes as f64) / (1024.0 * 1024.0 * 1024.0);
                            let size_str = if size_gb >= 1.0 {
                                format!("{size_gb:.1} GB")
                            } else {
                                format!("{} MB", item.size_bytes / (1024 * 1024))
                            };
                            let dur = item.duration.max(0.0) as u64;
                            let dur_str = if dur > 0 {
                                format!("{}:{:02}:{:02}", dur / 3600, (dur % 3600) / 60, dur % 60)
                            } else {
                                "-".to_string()
                            };
                            let h = item.height.unwrap_or(0);
                            let (qual, qual_col) = if h >= 2160 {
                                ("4K", Color32::from_rgb(251, 191, 36))
                            } else if h >= 1080 {
                                ("1080p", Color32::from_rgb(96, 165, 250))
                            } else if h >= 720 {
                                ("720p", Color32::from_rgb(45, 212, 191))
                            } else {
                                ("SD", self.tokens.text_secondary)
                            };
                            let type_col = match ext.as_str() {
                                "MKV" => Color32::from_rgb(96, 165, 250),
                                "MP4" => Color32::from_rgb(74, 222, 128),
                                "AVI" | "WMV" | "MOV" => Color32::from_rgb(251, 191, 36),
                                _ => self.tokens.text_secondary,
                            };
                            let tele = state.media_telemetry.get(&item.fingerprint);
                            let last_played = tele
                                .and_then(|t| t.last_played_at)
                                .map(|dt| dt.format("%Y-%m-%d").to_string())
                                .unwrap_or_else(|| "-".to_string());
                            let time_secs = tele.map(|t| t.time_spent_secs as u64).unwrap_or(0);
                            let time_spent = if time_secs >= 60 {
                                format!("{}m", time_secs / 60)
                            } else if time_secs > 0 {
                                format!("{time_secs}s")
                            } else {
                                "-".to_string()
                            };
                            let skips_cnt = tele.map(|t| t.skips_used).unwrap_or(0);
                            let skips = skips_cnt.to_string();
                            let date_str = item.created_at.format("%Y-%m-%d").to_string();
                            let cols: [(&str, Color32); 9] = [
                                (&display_name, self.tokens.text_primary),
                                (&date_str, self.tokens.text_secondary),
                                (&ext, type_col),
                                (&size_str, self.tokens.text_secondary),
                                (&dur_str, self.tokens.text_secondary),
                                (qual, qual_col),
                                (&last_played, self.tokens.text_secondary),
                                (
                                    &time_spent,
                                    if time_secs > 0 {
                                        Color32::from_rgb(74, 222, 128)
                                    } else {
                                        self.tokens.text_tertiary
                                    },
                                ),
                                (
                                    &skips,
                                    if skips_cnt > 0 {
                                        Color32::from_rgb(251, 191, 36)
                                    } else {
                                        self.tokens.text_tertiary
                                    },
                                ),
                            ];
                            for (ci, (text, col)) in cols.iter().enumerate() {
                                let mut text_left = cx + 10.0;
                                if ci == 0 {
                                    let icon_name = if item.season_number.is_some()
                                        || item.episode_number.is_some()
                                    {
                                        "tv"
                                    } else {
                                        "film"
                                    };
                                    let icon_col = if item.season_number.is_some() {
                                        Color32::from_rgb(167, 139, 250)
                                    } else {
                                        Color32::from_rgb(96, 165, 250)
                                    };
                                    let icon_r = Rect::from_center_size(
                                        Pos2::new(cx + 16.0, row_rect.center().y),
                                        vec2(14.0, 14.0),
                                    );
                                    self.icons.paint_icon(ui, icon_name, icon_r, icon_col);
                                    text_left = cx + 30.0;
                                }
                                let cell_r = Rect::from_min_size(
                                    Pos2::new(text_left, row_rect.top()),
                                    vec2((cx + w[ci] - text_left - 6.0).max(16.0), row_rect.height()),
                                );
                                ui.painter().with_clip_rect(cell_r).text(
                                    Pos2::new(cell_r.left(), row_rect.center().y),
                                    Align2::LEFT_CENTER,
                                    *text,
                                    FontId::proportional(12.0),
                                    *col,
                                );
                                cx += w[ci];
                            }
                            if row_resp.clicked() {
                                *action = ShellAction::PlayMedia(PathBuf::from(&item.file_path));
                            }
                            crate::media_pages::attach_media_context_menu(
                                &row_resp,
                                &item.file_path,
                                &item.fingerprint,
                                &mut state.selected_media_info,
                                action,
                            );
                        }
                    });
            });
    }

    #[allow(clippy::too_many_arguments)]
    fn render_gallery_tiles(
        &self,
        ui: &mut Ui,
        left: f32,
        top: f32,
        right: f32,
        items: &[MediaItem],
        state: &mut ShellState,
        _action: &mut ShellAction,
        textures: &mut crate::texture_cache::LruTextureCache,
    ) {
        let target_tile_w = match state.tile_size {
            TileSize::Small => 240.0,
            TileSize::Medium => 300.0,
            TileSize::Large => 380.0,
        };
        let gap = 16.0;
        let square = state.gallery_layout == GalleryLayout::Square;
        let width = (right - left).max(200.0);
        if !square {
            let area = Rect::from_min_max(Pos2::new(left, top), Pos2::new(right, ui.max_rect().bottom()));
            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(area));
            crate::ui_helpers::slim_vscroll(&mut child, "home_river", |ui| {
                crate::video_grid::show(ui, &items.iter().collect::<Vec<_>>(), width, target_tile_w * 0.5625,
                    state, self.tokens, textures, _action, None, "river");
            });
            return;
        }
        let columns = (((width + gap) / (target_tile_w + gap)).floor() as usize).max(1);
        let tile_width = ((width - (gap * (columns - 1) as f32)) / columns as f32).max(120.0);
        let thumb_height = if square {
            tile_width
        } else {
            (tile_width * 9.0 / 16.0).round()
        };
        let text_h = 62.0;
        let card_h = thumb_height + text_h;
        let row_count = items.len().div_ceil(columns);
        let grid_rect = Rect::from_min_max(
            Pos2::new(left, top),
            Pos2::new(ui.max_rect().max.x, ui.max_rect().max.y),
        );
        let mut grid_ui = ui.new_child(egui::UiBuilder::new().max_rect(grid_rect));
        crate::ui_helpers::slim_vscroll_rows(
            &mut grid_ui,
            "home_video_gallery",
            card_h + gap,
            row_count,
            |row_ui, visible| {
                for row_index in visible {
                    let (_, row_rect) = row_ui.allocate_space(vec2(width, card_h + gap));
                    let start = row_index * columns;
                    let end = (start + columns).min(items.len());
                    for (col_idx, item) in items[start..end].iter().enumerate() {
                        let col_x = left + col_idx as f32 * (tile_width + gap);
                        let card_rect = Rect::from_min_size(
                            Pos2::new(col_x, row_rect.min.y),
                            vec2(tile_width, card_h),
                        );
                        let full_filename = std::path::Path::new(&item.file_path)
                            .file_name()
                            .and_then(|s| s.to_str())
                            .unwrap_or(&item.title);
                        let title_base = format_home_title(item);
                        let res = format_resolution(item.width, item.height);
                        let size = format_file_size(item.size_bytes);
                        let ext = std::path::Path::new(&item.file_path)
                            .extension()
                            .and_then(|e| e.to_str())
                            .map(|e| e.to_uppercase())
                            .unwrap_or_default();
                        let mut parts = Vec::new();
                        if !res.is_empty() { parts.push(res.to_string()); }
                        if !ext.is_empty() { parts.push(ext); }
                        if !size.is_empty() { parts.push(size); }
                        let meta_text = parts.join(" · ");
                        let ep_tag = match (item.season_number, item.episode_number) {
                            (Some(s), Some(e)) => Some(format!("S{s:02}E{e:02}")),
                            _ => None,
                        };
                        let tooltip = format!(
                            "{}\nFile: {}\nSize: {}\nPath: {}\nAdded: {}",
                            item.title,
                            full_filename,
                            format_file_size(item.size_bytes),
                            item.file_path,
                            item.created_at.format("%B %d, %Y")
                        );
                        let card = crate::media_pages::UnifiedMediaCard {
                            id: &item.id,
                            title: &title_base,
                            file_path: &item.file_path,
                            fingerprint: &item.fingerprint,
                            meta_line: &meta_text,
                            duration_secs: item.duration,
                            is_hdr: item.is_hdr,
                            episode_tag: ep_tag,
                            progress: None,
                            resume_pos_secs: None,
                            is_watched: false,
                            tooltip: Some(tooltip),
                            is_remote: crate::media_pages::card_is_remote(&item.file_path),
                        };
                        crate::media_pages::render_unified_media_card(
                            row_ui,
                            card_rect,
                            thumb_height,
                            &card,
                            state,
                            &self.tokens,
                            textures,
                            _action,
                            "home",
                        );
                    }
                }
            });
    }

    fn render_history_rows(
        &self,
        ui: &mut Ui,
        left: f32,
        mut y: f32,
        right: f32,
        entries: &[HistoryEntry],
        _action: &mut ShellAction,
    ) {
        let width = (right - left).max(120.0);
        for entry in entries.iter() {
            let row = Rect::from_min_size(Pos2::new(left, y), vec2(width, 50.0));
            let response = ui.allocate_rect(row, Sense::click());
            if response.hovered() {
                ui.painter().rect_filled(
                    row,
                    CornerRadius::same(radii::PANELS),
                    self.tokens.hover_fill,
                );
            }
            ui.painter()
                .rect_filled(row, CornerRadius::ZERO, self.tokens.window_bg);
            ui.painter().rect_stroke(
                row,
                CornerRadius::ZERO,
                Stroke::new(1.0, self.tokens.divider),
                StrokeKind::Inside,
            );
            ui.painter().text(
                row.min + vec2(12.0, 9.0),
                Align2::LEFT_TOP,
                &entry.current_item_title,
                FontId::proportional(typography::BODY),
                self.tokens.text_primary,
            );
            let date = entry.last_played_at.format("%b %d, %Y · %H:%M").to_string();
            let progress = format!(
                "{}  ·  {:.0}%",
                date,
                entry.progress_ratio.clamp(0.0, 1.0) * 100.0
            );
            ui.painter().text(
                row.min + vec2(12.0, 29.0),
                Align2::LEFT_TOP,
                progress,
                FontId::proportional(typography::SECONDARY),
                self.tokens.text_secondary,
            );
            y += 58.0;
            if y > ui.max_rect().bottom() - 20.0 {
                break;
            }
        }
    }

    fn render_bottom_nav_bar(
        &self,
        ui: &mut Ui,
        rect: Rect,
        state: &mut ShellState,
    ) -> ShellAction {
        let mut action = ShellAction::None;
        ui.painter()
            .rect_filled(rect, CornerRadius::ZERO, self.tokens.nav_surface);
        ui.painter().hline(
            rect.min.x..=rect.max.x,
            rect.min.y,
            Stroke::new(1.0, self.tokens.divider),
        );

        let this_pc_active: bool = ui
            .ctx()
            .data(|d| d.get_temp(egui::Id::new("valor_this_pc_main_view")))
            .unwrap_or(false);

        let items = [
            (
                "home",
                "Home",
                state.selected_nav == NavItem::Home && state.selected_folder.is_none() && !this_pc_active,
                0usize,
            ),
            (
                "nav.library",
                "Library",
                (state.selected_nav == NavItem::Library || state.selected_nav == NavItem::Playlists)
                    && state.selected_folder.is_none()
                    && !this_pc_active,
                1usize,
            ),
            (
                "history",
                "History",
                state.selected_nav == NavItem::History && state.selected_folder.is_none(),
                2usize,
            ),
            (
                "computer",
                "This PC",
                (state.selected_folder.is_some() || this_pc_active) && state.selected_nav != NavItem::Servers,
                3usize,
            ),
            (
                "globe",
                "Network",
                state.selected_nav == NavItem::Servers && state.selected_folder.is_none(),
                4usize,
            ),
        ];

        let slot_w = (rect.width() / items.len() as f32).max(48.0);
        // Glide the selected pill along the bottom bar.
        {
            let mut b_key: Option<usize> = None;
            let mut b_rect = None;
            for (idx, (_i, _t, selected, _k)) in items.iter().enumerate() {
                if *selected {
                    b_key = Some(idx);
                    let cx = rect.min.x + slot_w * (idx as f32 + 0.5);
                    b_rect = Some(Rect::from_center_size(Pos2::new(cx, rect.center().y), vec2(44.0, 40.0)));
                }
            }
            if let Some(glide_r) = crate::ui_helpers::arke_glide_rect(
                ui,
                egui::Id::new("valor_bottom_nav_glide"),
                b_key,
                b_rect,
                state.settings_reduce_motion,
            ) {
                ui.painter().rect_filled(glide_r, CornerRadius::same(10), self.tokens.soft_accent);
            }
        }
        for (idx, (icon, tip, selected, kind)) in items.iter().enumerate() {
            let cx = rect.min.x + slot_w * (idx as f32 + 0.5);
            let hit = Rect::from_center_size(Pos2::new(cx, rect.center().y), vec2(44.0, 40.0));
            let resp = ui.allocate_rect(hit, Sense::click()).on_hover_text(*tip);
            if resp.hovered() {
                ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
            }
            if *selected {
                // Painted by the glide above.
            } else if resp.hovered() {
                ui.painter()
                    .rect_filled(hit, CornerRadius::same(10), self.tokens.hover_fill);
            }
            if resp.has_focus() {
                ui.painter().rect_stroke(
                    hit.expand(2.0),
                    CornerRadius::same(10),
                    Stroke::new(2.0, self.tokens.accent),
                    StrokeKind::Outside,
                );
            }
            self.icons.paint_icon(
                ui,
                icon,
                Rect::from_center_size(hit.center(), vec2(20.0, 20.0)),
                if *selected {
                    self.tokens.accent
                } else {
                    self.tokens.text_secondary
                },
            );
            if resp.clicked() {
                match *kind {
                    0 => {
                        state.selected_nav = NavItem::Home;
                        state.selected_folder = None;
                        state.selected_series = None;
                        ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new("valor_this_pc_main_view"), false));
                        action = ShellAction::SelectNav(NavItem::Home);
                    }
                    1 => {
                        state.selected_nav = NavItem::Library;
                        state.library_subview = crate::shell_state::LibrarySubView::Category;
                        state.selected_folder = None;
                        state.selected_series = None;
                        ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new("valor_this_pc_main_view"), false));
                        action = ShellAction::SelectNav(NavItem::Library);
                    }
                    2 => {
                        state.selected_nav = NavItem::History;
                        state.selected_folder = None;
                        state.selected_series = None;
                        ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new("valor_this_pc_main_view"), false));
                        action = ShellAction::SelectNav(NavItem::History);
                    }
                    3 => {
                        state.selected_nav = NavItem::Library;
                        state.library_subview = crate::shell_state::LibrarySubView::Folders;
                        state.selected_folder = None;
                        ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new("valor_this_pc_main_view"), true));
                    }
                    _ => {
                        state.selected_nav = NavItem::Servers;
                        state.selected_folder = None;
                        state.selected_series = None;
                        ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new("valor_this_pc_main_view"), false));
                        action = ShellAction::SelectNav(NavItem::Servers);
                    }
                }
            }
        }
        action
    }

    fn render_floating_mini_player(
        &self,
        ui: &mut Ui,
        card_rect: Rect,
        state: &mut ShellState,
        np: &crate::shell_state::NowPlayingMiniState,
        action: &mut ShellAction,
    ) {
        let total_dur = np.duration_secs.max(1.0);
        let prog_frac = (np.position_secs / total_dur).clamp(0.0, 1.0) as f32;

        egui::Area::new(egui::Id::new("valor_floating_mini_player"))
            .order(egui::Order::Foreground)
            .fixed_pos(card_rect.min)
            .show(ui.ctx(), |ui| {
                ui.painter().add(
                    crate::cnx_theme::panel_shadow()
                        .as_shape(card_rect, CornerRadius::same(14)),
                );
                ui.painter().rect_filled(
                    card_rect,
                    CornerRadius::same(14),
                    self.tokens.card_fill,
                );
                ui.painter().rect_stroke(
                    card_rect,
                    CornerRadius::same(14),
                    Stroke::new(1.0, self.tokens.card_border),
                    StrokeKind::Inside,
                );

                let inner = card_rect.shrink2(vec2(14.0, 12.0));
                let close_r = Rect::from_min_size(
                    Pos2::new(inner.right() - 26.0, inner.top()),
                    vec2(26.0, 26.0),
                );
                let exp_r = Rect::from_min_size(
                    Pos2::new(close_r.left() - 68.0, inner.top()),
                    vec2(62.0, 26.0),
                );

                let c_resp = ui
                    .allocate_rect(close_r, Sense::click())
                    .on_hover_text("Close mini player");
                if c_resp.hovered() {
                    ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                }
                ui.painter().rect_filled(
                    close_r,
                    CornerRadius::same(7),
                    if c_resp.hovered() {
                        self.tokens.hover_fill
                    } else {
                        self.tokens.control_track
                    },
                );
                if c_resp.has_focus() {
                    crate::settings_components::paint_focus_ring(ui, close_r, 7, self.tokens.accent);
                }
                crate::cnx_kit::draw_cnx_icon(
                    ui.painter(),
                    Rect::from_center_size(close_r.center(), vec2(11.0, 11.0)),
                    crate::cnx_kit::CnxIcon::CloseX,
                    self.tokens.text_primary,
                    1.75,
                );
                if c_resp.clicked() {
                    state.mini_bar_dismissed_fingerprint = Some(np.fingerprint.clone());
                }

                let exp_resp = ui
                    .allocate_rect(exp_r, Sense::click())
                    .on_hover_text("Expand player");
                if exp_resp.hovered() {
                    ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                }
                ui.painter().rect_filled(
                    exp_r,
                    CornerRadius::same(7),
                    if exp_resp.hovered() {
                        self.tokens.hover_fill
                    } else {
                        self.tokens.control_track
                    },
                );
                if exp_resp.has_focus() {
                    crate::settings_components::paint_focus_ring(ui, exp_r, 7, self.tokens.accent);
                }
                ui.painter().text(
                    exp_r.center(),
                    Align2::CENTER_CENTER,
                    "Expand",
                    FontId::proportional(11.5),
                    self.tokens.text_primary,
                );
                if exp_resp.clicked() {
                    *action = ShellAction::PlayMediaFromMiniBar {
                        path: np.path.clone(),
                        start_secs: np.position_secs.max(0.0),
                        audio_only: false,
                    };
                }

                let title_w = (exp_r.left() - inner.left() - 8.0).max(60.0);
                let disp_title = crate::ui_helpers::truncate_text_exact(
                    ui.painter(),
                    &np.title,
                    FontId::proportional(13.5),
                    title_w,
                );
                ui.painter().text(
                    Pos2::new(inner.left(), inner.top() + 13.0),
                    Align2::LEFT_CENTER,
                    disp_title,
                    FontId::proportional(13.5),
                    self.tokens.text_primary,
                );

                let bar_y = inner.bottom() - 6.0;
                let bar_r = Rect::from_min_max(
                    Pos2::new(inner.left(), bar_y - 2.0),
                    Pos2::new(inner.right(), bar_y + 2.0),
                );
                ui.painter()
                    .rect_filled(bar_r, CornerRadius::same(2), self.tokens.control_track);
                if prog_frac > 0.0 {
                    ui.painter().rect_filled(
                        Rect::from_min_size(bar_r.min, vec2(bar_r.width() * prog_frac, 4.0)),
                        CornerRadius::same(2),
                        self.tokens.accent,
                    );
                }
            });
    }

    #[allow(dead_code)]
    fn render_continue_watching_bar(
        &self,
        ui: &mut Ui,
        avail_rect: Rect,
        state: &mut ShellState,
        pos_secs: f64,
        dur_secs: f64,
        item: &MediaItem,
        textures: &mut crate::LruTextureCache,
        action: &mut ShellAction,
    ) {
        let card_w = 320.0_f32.min((avail_rect.width() - 32.0).max(240.0));
        let card_h = 276.0_f32;
        let card_pos = Pos2::new(
            (avail_rect.right() - card_w - 16.0).max(avail_rect.left() + 16.0),
            (avail_rect.bottom() - card_h - 16.0).max(avail_rect.top() + 16.0),
        );
        let path = PathBuf::from(&item.file_path);
        let resume_pos = pos_secs.max(0.0);
        let total_dur = dur_secs.max(item.duration).max(1.0);
        let prog_frac = (resume_pos / total_dur).clamp(0.0, 1.0) as f32;

        egui::Area::new(egui::Id::new("cnx_floating_mini_player"))
            .order(egui::Order::Foreground)
            .fixed_pos(card_pos)
            .show(ui.ctx(), |ui| {
                let card_rect = Rect::from_min_size(card_pos, vec2(card_w, card_h));
                ui.painter().add(crate::cnx_theme::panel_shadow().as_shape(card_rect, CornerRadius::same(16)));
                ui.painter().rect_filled(card_rect, CornerRadius::same(16), self.tokens.card_fill);
                ui.painter().rect_stroke(card_rect, CornerRadius::same(16), Stroke::new(1.0, self.tokens.divider), StrokeKind::Inside);

                let preview_rect = Rect::from_min_size(card_pos, vec2(card_w, 168.0));
                let series_poster = if crate::view_models::classify_media_item(item)
                    == crate::view_models::MediaCategory::Series
                {
                    let sk = crate::view_models::normalize_series_key(&item.title, &item.file_path);
                    state
                        .tmdb_info_for(&sk)
                        .and_then(|i| i.backdrop_path.as_ref())
                        .filter(|p| p.is_file())
                        .map(|p| (format!("series_backdrop_{sk}"), p.clone()))
                } else {
                    None
                };
                let (tex_key, tex_path) = if let Some((sk_key, p)) = series_poster {
                    (sk_key, Some(p))
                } else {
                    (
                        item.fingerprint.clone(),
                        crate::media_pages::thumbnail_path(&item.fingerprint),
                    )
                };
                if let Some(tex) = textures.get_or_request(ui.ctx(), &tex_key, tex_path.as_ref()) {
                    ui.painter().rect_filled(preview_rect, CornerRadius { nw: 16, ne: 16, sw: 0, se: 0 }, Color32::BLACK);
                    ui.painter().image(
                        tex.id(),
                        preview_rect,
                        Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                        Color32::WHITE,
                    );
                } else {
                    ui.painter().rect_filled(preview_rect, CornerRadius { nw: 16, ne: 16, sw: 0, se: 0 }, Color32::BLACK);
                }
                let close_r = Rect::from_min_size(Pos2::new(preview_rect.right() - 36.0, preview_rect.top() + 10.0), vec2(26.0, 26.0));
                let exp_r = Rect::from_min_size(Pos2::new(close_r.left() - 72.0, preview_rect.top() + 10.0), vec2(64.0, 26.0));

                let c_resp = ui.allocate_rect(close_r, Sense::click());
                if c_resp.hovered() { ui.ctx().set_cursor_icon(CursorIcon::PointingHand); }
                ui.painter().rect_filled(close_r, CornerRadius::same(8), Color32::from_rgba_unmultiplied(16, 18, 22, 220));
                crate::cnx_kit::draw_cnx_icon(ui.painter(), Rect::from_center_size(close_r.center(), vec2(12.0, 12.0)), crate::cnx_kit::CnxIcon::CloseX, self.tokens.text_primary, 1.75);
                if c_resp.clicked() {
                    state.mini_bar_dismissed_fingerprint = Some(item.fingerprint.clone());
                }

                let exp_resp = ui.allocate_rect(exp_r, Sense::click());
                if exp_resp.hovered() { ui.ctx().set_cursor_icon(CursorIcon::PointingHand); }
                ui.painter().rect_filled(exp_r, CornerRadius::same(8), Color32::from_rgba_unmultiplied(16, 18, 22, 220));
                ui.painter().text(exp_r.center(), Align2::CENTER_CENTER, "Expand", FontId::proportional(12.0), self.tokens.text_primary);

                let prev_hit = Rect::from_min_max(
                    Pos2::new(preview_rect.left(), preview_rect.top() + 42.0),
                    preview_rect.max,
                );
                let prev_resp = ui.allocate_rect(prev_hit, Sense::click());
                if prev_resp.hovered() {
                    ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                }
                if exp_resp.clicked() || prev_resp.clicked() {
                    *action = ShellAction::PlayMediaFromMiniBar {
                        path: path.clone(),
                        start_secs: resume_pos,
                        audio_only: false,
                    };
                }

                let body_r = Rect::from_min_max(Pos2::new(card_rect.left() + 14.0, preview_rect.bottom() + 10.0), Pos2::new(card_rect.right() - 14.0, card_rect.bottom() - 12.0));
                let ep_tag = match (item.season_number, item.episode_number) {
                    (Some(s), Some(e)) => format!("S{s:02}E{e:02} · "),
                    _ => String::new(),
                };
                let disp_title = crate::ui_helpers::truncate_text_exact(
                    ui.painter(),
                    &format!("{ep_tag}{}", item.title),
                    FontId::proportional(14.0),
                    body_r.width(),
                );
                ui.painter().text(Pos2::new(body_r.left(), body_r.top() + 8.0), Align2::LEFT_CENTER, disp_title, FontId::proportional(14.0), self.tokens.text_primary);

                let time_txt = format!("{} / {} · Paused", format_gallery_duration(resume_pos), format_gallery_duration(total_dur));
                ui.painter().text(Pos2::new(body_r.left(), body_r.top() + 27.0), Align2::LEFT_CENTER, time_txt, FontId::monospace(11.0), self.tokens.text_secondary);

                let bar_y = body_r.top() + 44.0;
                let bar_r = Rect::from_min_max(Pos2::new(body_r.left(), bar_y - 1.5), Pos2::new(body_r.right(), bar_y + 1.5));
                ui.painter().rect_filled(bar_r, CornerRadius::same(2), self.tokens.field_fill);
                if prog_frac > 0.0 {
                    ui.painter().rect_filled(Rect::from_min_size(bar_r.min, vec2(bar_r.width() * prog_frac, 3.0)), CornerRadius::same(2), self.tokens.accent);
                }

                let cy = body_r.bottom() - 14.0;
                let prev_btn = Rect::from_center_size(Pos2::new(body_r.left() + 14.0, cy), vec2(28.0, 28.0));
                let play_btn = Rect::from_center_size(Pos2::new(body_r.left() + 52.0, cy), vec2(34.0, 34.0));
                let next_btn = Rect::from_center_size(Pos2::new(body_r.left() + 90.0, cy), vec2(28.0, 28.0));

                crate::cnx_kit::draw_cnx_icon(ui.painter(), Rect::from_center_size(prev_btn.center(), vec2(16.0, 16.0)), crate::cnx_kit::CnxIcon::Prev, self.tokens.text_primary, 1.75);
                let p_resp = ui.interact(play_btn, ui.scope_id().with("mini_play"), Sense::click());
                if p_resp.hovered() { ui.ctx().set_cursor_icon(CursorIcon::PointingHand); }
                ui.painter().rect_filled(play_btn, CornerRadius::same(8), self.tokens.accent);
                crate::cnx_kit::draw_cnx_icon(ui.painter(), Rect::from_center_size(play_btn.center(), vec2(15.0, 15.0)), crate::cnx_kit::CnxIcon::PlayFilled, crate::ui_kit::contrast_on_accent(self.tokens.accent), 1.8);
                if p_resp.clicked() {
                    *action = ShellAction::PlayMediaFromMiniBar {
                        path: path.clone(),
                        start_secs: resume_pos,
                        audio_only: false,
                    };
                }
                crate::cnx_kit::draw_cnx_icon(ui.painter(), Rect::from_center_size(next_btn.center(), vec2(16.0, 16.0)), crate::cnx_kit::CnxIcon::Next, self.tokens.text_primary, 1.75);

                let sound_r = Rect::from_center_size(Pos2::new(body_r.right() - 34.0, cy), vec2(68.0, 30.0));
                let s_resp = ui.interact(sound_r, ui.scope_id().with("mini_sound"), Sense::click());
                if s_resp.hovered() { ui.ctx().set_cursor_icon(CursorIcon::PointingHand); }
                ui.painter().rect_filled(sound_r, CornerRadius::same(8), if s_resp.hovered() { self.tokens.hover_fill } else { self.tokens.field_fill });
                ui.painter().text(sound_r.center(), Align2::CENTER_CENTER, "Audio", FontId::proportional(12.0), self.tokens.text_primary);
                if s_resp.clicked() {
                    *action = ShellAction::PlayMediaFromMiniBar {
                        path,
                        start_secs: resume_pos,
                        audio_only: true,
                    };
                }
            });
        return;
        #[allow(unreachable_code)]
        {
        let rect = avail_rect;
        let mut bar_ui = ui.new_child(egui::UiBuilder::new().max_rect(rect));
        bar_ui.set_clip_rect(rect);
        let ui = &mut bar_ui;
        ui.painter().rect_filled(rect, CornerRadius::ZERO, self.tokens.chrome_bg);
        ui.painter().hline(
            rect.left()..=rect.right(),
            rect.top() + 0.5,
            Stroke::new(1.0, self.tokens.divider),
        );

        let path = PathBuf::from(&item.file_path);
        let resume_pos = pos_secs.max(0.0);
        let total_dur = dur_secs.max(item.duration).max(1.0);
        let prog_frac = (resume_pos / total_dur).clamp(0.0, 1.0) as f32;

        let thumb_rect = Rect::from_min_size(
            Pos2::new(rect.left() + 14.0, rect.center().y - 22.0),
            vec2(76.0, 44.0),
        );
        let thumb_path = crate::media_pages::thumbnail_path(&item.fingerprint);
        if let Some(tex) = textures.get_or_request(ui.ctx(), &item.fingerprint, thumb_path.as_ref()) {
            ui.painter().rect_filled(thumb_rect, CornerRadius::same(4), Color32::BLACK);
            ui.painter().image(
                tex.id(),
                thumb_rect,
                Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                Color32::WHITE,
            );
        } else {
            ui.painter().rect_filled(thumb_rect, CornerRadius::same(4), self.tokens.card_fill);
            ui.painter().text(
                thumb_rect.center(),
                Align2::CENTER_CENTER,
                "▶",
                FontId::proportional(14.0),
                self.tokens.text_secondary,
            );
        }
        let thumb_resp = ui.allocate_rect(thumb_rect, Sense::click());
        if thumb_resp.hovered() {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }
        if thumb_resp.clicked() {
            *action = ShellAction::PlayMediaFromMiniBar {
                path: path.clone(),
                start_secs: resume_pos,
                audio_only: false,
            };
        }

        let text_left = thumb_rect.right() + 12.0;
        let center_w = (rect.width() * 0.42).clamp(280.0, 460.0);
        let center_left = (rect.center().x - center_w * 0.5).max(text_left + 160.0);
        let title_max_w = (center_left - text_left - 16.0).max(80.0);

        let ep_tag = match (item.season_number, item.episode_number) {
            (Some(s), Some(e)) => format!("S{s:02}E{e:02} · "),
            _ => String::new(),
        };
        let disp_title = crate::ui_helpers::truncate_text_exact(
            ui.painter(),
            &format!("{ep_tag}{}", item.title),
            FontId::proportional(13.0),
            title_max_w,
        );
        ui.painter().text(
            Pos2::new(text_left, rect.center().y - 9.0),
            Align2::LEFT_CENTER,
            disp_title,
            FontId::proportional(13.0),
            self.tokens.text_primary,
        );
        let sub_text = format!(
            "Continue at {} · {:.0}%",
            format_gallery_duration(resume_pos),
            prog_frac * 100.0
        );
        let disp_sub = crate::ui_helpers::truncate_text_exact(
            ui.painter(),
            &sub_text,
            FontId::proportional(11.0),
            title_max_w,
        );
        ui.painter().text(
            Pos2::new(text_left, rect.center().y + 9.0),
            Align2::LEFT_CENTER,
            disp_sub,
            FontId::proportional(11.0),
            self.tokens.text_muted,
        );

        let btn_y = rect.top() + 24.0;
        let cx = rect.center().x;

        let skip = state.settings.skip_secs.max(1) as f64;
        let skip_str = (skip as u32).to_string();
        let controls = [
            (-44.0, -1, format!("Backward {}s", skip as u32), -skip),
            (0.0, 1, "Play / Resume".to_string(), 0.0),
            (44.0, 2, format!("Forward {}s", skip as u32), skip),
        ];

        for (dx, kind, tip, offset) in controls {
            let is_primary = dx == 0.0;
            let sz = if is_primary { 32.0 } else { 28.0 };
            let btn_rect = Rect::from_center_size(Pos2::new(cx + dx, btn_y), vec2(sz, sz));
            let resp = ui
                .allocate_rect(btn_rect, Sense::click())
                .on_hover_text(tip);
            if resp.hovered() {
                ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
            }
            if is_primary {
                ui.painter().rect_filled(
                    Rect::from_center_size(btn_rect.center(), vec2(32.0, 32.0)),
                    CornerRadius::ZERO,
                    if resp.hovered() {
                        self.tokens.accent_hover
                    } else {
                        self.tokens.accent
                    },
                );
                self.icons.paint_icon(
                    ui,
                    "transport.play",
                    Rect::from_center_size(btn_rect.center(), vec2(16.0, 16.0)),
                    Color32::WHITE,
                );
            } else {
                if resp.hovered() {
                    ui.painter().rect_filled(
                        btn_rect,
                        CornerRadius::ZERO,
                        self.tokens.hover_fill,
                    );
                }
                let col = if resp.hovered() {
                    self.tokens.text_primary
                } else {
                    self.tokens.text_secondary
                };
                match kind {
                    -1 => paint_curved_skip_arrow(ui.painter(), btn_rect.center(), 8.0, false, &skip_str, col),
                    2 => paint_curved_skip_arrow(ui.painter(), btn_rect.center(), 8.0, true, &skip_str, col),
                    _ => {}
                }
            }
            if resp.clicked() {
                let target_secs = (resume_pos + offset).clamp(0.0, total_dur);
                *action = ShellAction::PlayMediaFromMiniBar {
                    path: path.clone(),
                    start_secs: target_secs,
                    audio_only: false,
                };
            }
        }

        let bar_y = rect.bottom() - 16.0;
        let bar_left = cx - center_w * 0.5 + 42.0;
        let bar_right = cx + center_w * 0.5 - 42.0;
        let bar_w = (bar_right - bar_left).max(60.0);

        ui.painter().text(
            Pos2::new(bar_left - 8.0, bar_y),
            Align2::RIGHT_CENTER,
            format_gallery_duration(resume_pos),
            FontId::proportional(10.5),
            self.tokens.text_muted,
        );
        ui.painter().text(
            Pos2::new(bar_right + 8.0, bar_y),
            Align2::LEFT_CENTER,
            format_gallery_duration(total_dur),
            FontId::proportional(10.5),
            self.tokens.text_muted,
        );

        let track_hit = Rect::from_min_max(
            Pos2::new(bar_left, bar_y - 6.0),
            Pos2::new(bar_right, bar_y + 6.0),
        );
        let track_resp = ui.allocate_rect(track_hit, Sense::click());
        if track_resp.hovered() {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }
        let track_vis = Rect::from_min_size(Pos2::new(bar_left, bar_y - 2.0), vec2(bar_w, 4.0));
        ui.painter().rect_filled(track_vis, CornerRadius::ZERO, self.tokens.divider);
        let fill_vis = Rect::from_min_size(
            Pos2::new(bar_left, bar_y - 2.0),
            vec2(bar_w * prog_frac, 4.0),
        );
        ui.painter().rect_filled(
            fill_vis,
            CornerRadius::ZERO,
            self.tokens.accent,
        );
        if track_resp.clicked() {
            if let Some(pos) = track_resp.interact_pointer_pos() {
                let frac = ((pos.x - bar_left) / bar_w).clamp(0.0, 1.0) as f64;
                *action = ShellAction::PlayMediaFromMiniBar {
                    path: path.clone(),
                    start_secs: frac * total_dur,
                    audio_only: false,
                };
            }
        }

        let sound_btn = Rect::from_center_size(
            Pos2::new(rect.right() - 96.0, rect.center().y),
            vec2(96.0, 28.0),
        );
        let s_resp = ui
            .allocate_rect(sound_btn, Sense::click())
            .on_hover_text("Play audio only (hide video)");
        if s_resp.hovered() {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }
        ui.painter().rect(
            sound_btn,
            CornerRadius::ZERO,
            if s_resp.hovered() {
                self.tokens.hover_fill
            } else {
                self.tokens.field_fill
            },
            Stroke::new(1.0, self.tokens.divider),
            StrokeKind::Inside,
        );
        self.icons.paint_icon(
            ui,
            "transport.volume",
            Rect::from_center_size(Pos2::new(sound_btn.left() + 16.0, sound_btn.center().y), vec2(14.0, 14.0)),
            self.tokens.accent,
        );
        ui.painter().text(
            Pos2::new(sound_btn.left() + 28.0, sound_btn.center().y),
            Align2::LEFT_CENTER,
            "Sound Only",
            FontId::proportional(11.0),
            self.tokens.text_primary,
        );
        if s_resp.clicked() {
            *action = ShellAction::PlayMediaFromMiniBar {
                path,
                start_secs: resume_pos,
                audio_only: true,
            };
        }

        let close_btn = Rect::from_center_size(
            Pos2::new(rect.right() - 28.0, rect.center().y),
            vec2(28.0, 28.0),
        );
        let c_resp = ui
            .allocate_rect(close_btn, Sense::click())
            .on_hover_text("Dismiss Continue Watching bar");
        if c_resp.hovered() {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
            ui.painter().rect_filled(
                close_btn,
                CornerRadius::same(14),
                Color32::from_rgba_unmultiplied(239, 68, 68, 36),
            );
        }
        let x_col = if c_resp.hovered() {
            Color32::from_rgb(248, 113, 113)
        } else {
            Color32::from_rgb(239, 68, 68)
        };
        let xc = close_btn.center();
        let xr = 5.0;
        ui.painter().line_segment([Pos2::new(xc.x - xr, xc.y - xr), Pos2::new(xc.x + xr, xc.y + xr)], Stroke::new(1.8, x_col));
        ui.painter().line_segment([Pos2::new(xc.x - xr, xc.y + xr), Pos2::new(xc.x + xr, xc.y - xr)], Stroke::new(1.8, x_col));
        if c_resp.clicked() {
            state.mini_bar_dismissed_fingerprint = Some(item.fingerprint.clone());
        }
        }
    }

    fn render_popups_and_context(
        &self,
        ui: &mut Ui,
        state: &mut ShellState,
        items: &[MediaItem],
        history: &[HistoryEntry],
        action: &mut ShellAction,
    ) {
        let (menu_t, _) = crate::ui_helpers::arke_cue_transition(ui, egui::Id::unique("list_menu_morph"),
            state.active_popup, state.settings_reduce_motion);
        if let Some(popup) = state.active_popup {
            let page_pad_x = if ui.ctx().content_rect().width() >= 1100.0 {
                layout::PAGE_PAD_X_WIDE
            } else {
                layout::PAGE_PAD_X_NARROW
            };
            let top_bar_y = ui.max_rect().min.y
                + dimensions::TITLEBAR_HEIGHT
                + layout::PAGE_PAD_TOP
                + layout::TOOLBAR_BTN_H;
            let right_x = ui.max_rect().max.x - page_pad_x;
            let menu_w = 200.0;
            let is_titlebar_media_popup = matches!(
                popup,
                ActivePopupMenu::Sort | ActivePopupMenu::Filter | ActivePopupMenu::SmallSearch
            );
            let menu_pos = if is_titlebar_media_popup && state.titlebar_popup_anchor != Pos2::ZERO {
                Pos2::new(
                    state.titlebar_popup_anchor.x.min(ui.max_rect().max.x - menu_w - 8.0),
                    state.titlebar_popup_anchor.y,
                )
            } else {
                Pos2::new(right_x - menu_w, top_bar_y)
            };

            match popup {
                // The hamburger no longer opens a popup: it expands the
                // sidebar in place (see render_sidebar /
                // render_expanded_sidebar). This arm is kept only so the
                // match stays exhaustive if a stale popup state lingers.
                ActivePopupMenu::Hamburger => {
                    state.close_popup();
                }
                ActivePopupMenu::SmallSearch => {
                    let screen = ui.ctx().content_rect();
                    let s_w = (screen.width() * 0.5).clamp(430., 534.).min(screen.width()-24.);
                    let pos = Pos2::new(screen.center().x - s_w * 0.5,
                        screen.top() + (screen.height() * 0.09).min(74.));
                    ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new("valor_search_modal_bounds"),
                        Rect::from_min_size(pos,vec2(s_w,(screen.bottom()-pos.y-20.).min(640.)))));
                    egui::Area::new(egui::Id::new("search_modal_backdrop"))
                        .order(egui::Order::Foreground).fixed_pos(screen.min)
                        .show(ui.ctx(), |ui| {
                            let response = ui.allocate_rect(screen, Sense::click());
                            ui.painter().rect_filled(screen, 0, Color32::from_rgba_unmultiplied(8, 7, 12, 151));
                            let bottom = if state.search_query.trim().is_empty() {
                                pos.y + 56.
                            } else {
                                ui.ctx().data(|d|d.get_temp::<f32>(egui::Id::new("search_result_bottom")))
                                    .unwrap_or(screen.bottom())
                            };
                            let dialog = Rect::from_min_max(pos,Pos2::new(pos.x+s_w,bottom));
                            if response.clicked() && response.interact_pointer_pos().is_some_and(|p| !dialog.contains(p)) {
                                state.close_popup();
                                state.search_focused = false;
                                state.search_dropdown_dismissed = true;
                            }
                        });
                    egui::Area::new(ui.scope_id().with("small_search_pop"))
                        .order(egui::Order::Foreground)
                        .fixed_pos(pos)
                        .show(ui.ctx(), |ui| {
                            crate::motion::dropdown(ui, vec2(s_w,640.), menu_t);
                            egui::Frame::new()
                                .fill(crate::search_overlay::PANEL_BG)
                                .stroke(Stroke::new(1.0, crate::search_overlay::PANEL_STROKE))
                                .shadow(egui::Shadow {
                                    offset: [0, 8],
                                    blur: 22,
                                    spread: 0,
                                    color: Color32::from_black_alpha(180),
                                })
                                .corner_radius(CornerRadius {nw:12, ne:12, sw:if state.search_query.trim().is_empty(){12}else{0}, se:if state.search_query.trim().is_empty(){12}else{0}})
                                .inner_margin(egui::Margin::symmetric(9, 9))
                                .show(ui, |ui| {
                                    ui.set_width(s_w - 20.);
                                    let mut submit = false;
                                    let mut changed = false;
                                    crate::search_overlay::render_search_header_input(
                                        ui,
                                        state,
                                        &self.tokens,
                                        "Search movies, shows, videos or music…",
                                        &mut || { submit = true; },
                                        &mut || { changed = true; },
                                    );
                                    if changed {
                                        state.search_dropdown_dismissed = false;
                                        *action = ShellAction::Search(state.search_query.clone());
                                    }
                                    if submit {
                                        *action = ShellAction::Search(state.search_query.clone());
                                    }
                                    if state.request_search_focus {
                                        ui.memory_mut(|m| {
                                            m.request_focus(egui::Id::new("centered_library_search"));
                                        });
                                        state.request_search_focus = false;
                                        state.search_dropdown_dismissed = false;
                                    }
                                    state.search_focused = true;
                                });
                        });
                }
                ActivePopupMenu::File => {
                    let file_menu_w = 290.0;
                    let row_h = 28.0;
                    let sep_h = 9.0;
                    let menu_h = 10.0 * row_h + 2.0 * sep_h + (dimensions::POPUP_PADDING * 2.0);
                    let menu_rect = Rect::from_min_size(state.file_menu_pos, vec2(file_menu_w, menu_h));

                    egui::Area::new(ui.scope_id().with("file_menu_popup"))
                        .order(egui::Order::Foreground)
                        .fixed_pos(menu_rect.min)
                        .show(ui.ctx(), |ui| {
                            crate::motion::dropdown(ui, menu_rect.size(), menu_t);
                            let (rect, _) = ui.allocate_exact_size(menu_rect.size(), Sense::hover());
                            ui.painter().rect_filled(
                                rect,
                                CornerRadius::same(radii::PANELS),
                                self.tokens.window_bg,
                            );
                            ui.painter().rect_stroke(
                                rect,
                                CornerRadius::same(radii::PANELS),
                                Stroke::new(1.0, self.tokens.divider),
                                StrokeKind::Inside,
                            );

                            enum FileEntry {
                                Item {
                                    label: &'static str,
                                    shortcut: &'static str,
                                    icon: Option<&'static str>,
                                    has_submenu: bool,
                                    checked: bool,
                                    cmd: Option<ShellAction>,
                                },
                                Separator,
                            }

                            let entries = [
                                FileEntry::Item {
                                    label: "Open File...",
                                    shortcut: "Ctrl+O",
                                    icon: Some("nav.select_media"),
                                    has_submenu: false,
                                    checked: false,
                                    cmd: Some(ShellAction::OpenFilePicker),
                                },
                                FileEntry::Item {
                                    label: "Open Multiple Files...",
                                    shortcut: "Ctrl+Shift+O",
                                    icon: Some("nav.library"),
                                    has_submenu: false,
                                    checked: false,
                                    cmd: Some(ShellAction::OpenMultipleFilesPicker),
                                },
                                FileEntry::Item {
                                    label: "Open Folder...",
                                    shortcut: "Ctrl+F",
                                    icon: Some("folder-open"),
                                    has_submenu: false,
                                    checked: false,
                                    cmd: Some(ShellAction::OpenFolderPicker),
                                },
                                FileEntry::Item {
                                    label: "Manage Folders...",
                                    shortcut: "",
                                    icon: Some("folder-plus"),
                                    has_submenu: false,
                                    checked: false,
                                    cmd: Some(ShellAction::SelectNav(NavItem::Scans)),
                                },
                                FileEntry::Separator,
                                FileEntry::Item {
                                    label: "Open Network Stream...",
                                    shortcut: "Ctrl+N",
                                    icon: Some("nav.stream"),
                                    has_submenu: false,
                                    checked: false,
                                    cmd: Some(ShellAction::OpenNetworkStreamDialog),
                                },
                                FileEntry::Item {
                                    label: "Share to Network...",
                                    shortcut: "",
                                    icon: Some("globe"),
                                    has_submenu: false,
                                    checked: false,
                                    cmd: Some(if let Some(ref f) = state.selected_folder {
                                        ShellAction::QuickSharePath {
                                            scope_kind: "folder".to_string(),
                                            target_path: f.display().to_string(),
                                        }
                                    } else {
                                        ShellAction::QuickSharePath {
                                            scope_kind: "folder".to_string(),
                                            target_path: String::new(),
                                        }
                                    }),
                                },
                                FileEntry::Item {
                                    label: "Open Location from Clipboard",
                                    shortcut: "Ctrl+V",
                                    icon: Some("play"),
                                    has_submenu: false,
                                    checked: false,
                                    cmd: Some(ShellAction::OpenLocationFromClipboard),
                                },
                                FileEntry::Item {
                                    label: "Open Recent Media",
                                    shortcut: "",
                                    icon: Some("history"),
                                    has_submenu: true,
                                    checked: false,
                                    cmd: None,
                                },
                                FileEntry::Separator,
                                FileEntry::Item {
                                    label: "Quit at the end of playlist",
                                    shortcut: "",
                                    icon: None,
                                    has_submenu: false,
                                    checked: state.quit_at_end_of_playlist,
                                    cmd: Some(ShellAction::ToggleQuitAtEndOfPlaylist),
                                },
                                FileEntry::Item {
                                    label: "Quit",
                                    shortcut: "Ctrl+Q",
                                    icon: Some("close"),
                                    has_submenu: false,
                                    checked: false,
            cmd: Some(ShellAction::QuitApplication),
                                },
                            ];

                            let mut item_y = rect.min.y + dimensions::POPUP_PADDING;
                            let mut recent_row_rect = Rect::NOTHING;

                            for entry in entries {
                                match entry {
                                    FileEntry::Separator => {
                                        let sep_y = item_y + sep_h * 0.5;
                                        ui.painter().hline(
                                            (rect.min.x + 8.0)..=(rect.max.x - 8.0),
                                            sep_y,
                                            Stroke::new(1.0, self.tokens.divider),
                                        );
                                        item_y += sep_h;
                                    }
                                    FileEntry::Item {
                                        label,
                                        shortcut,
                                        icon,
                                        has_submenu,
                                        checked,
                                        cmd,
                                    } => {
                                        let item_rect = Rect::from_min_size(
                                            Pos2::new(rect.min.x + dimensions::POPUP_PADDING, item_y),
                                            vec2(file_menu_w - dimensions::POPUP_PADDING * 2.0, row_h),
                                        );
                                        let resp = ui.allocate_rect(item_rect, Sense::click());
                                        if resp.hovered() {
                                            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                                            ui.painter().rect_filled(
                                                item_rect,
                                                CornerRadius::same(radii::CONTROLS),
                                                self.tokens.hover_fill,
                                            );
                                            if has_submenu {
                                                state.recent_submenu_open = true;
                                            } else {
                                                state.recent_submenu_open = false;
                                            }
                                        }
                                        if has_submenu {
                                            recent_row_rect = item_rect;
                                        }
                                        if checked {
                                            self.icons.paint_icon(
                                                ui,
                                                "check",
                                                Rect::from_min_size(
                                                    Pos2::new(item_rect.min.x + 6.0, item_rect.center().y - 7.0),
                                                    vec2(14.0, 14.0),
                                                ),
                                                self.tokens.accent,
                                            );
                                        } else if let Some(icon_name) = icon {
                                            self.icons.paint_icon(
                                                ui,
                                                icon_name,
                                                Rect::from_min_size(
                                                    Pos2::new(item_rect.min.x + 6.0, item_rect.center().y - 7.0),
                                                    vec2(14.0, 14.0),
                                                ),
                                                self.tokens.text_secondary,
                                            );
                                        }
                                        ui.painter().text(
                                            Pos2::new(item_rect.min.x + 28.0, item_rect.center().y),
                                            Align2::LEFT_CENTER,
                                            label,
                                            FontId::proportional(typography::BODY),
                                            if resp.hovered() {
                                                self.tokens.text_primary
                                            } else {
                                                self.tokens.text_secondary
                                            },
                                        );
                                        if !shortcut.is_empty() {
                                            ui.painter().text(
                                                Pos2::new(item_rect.max.x - 10.0, item_rect.center().y),
                                                Align2::RIGHT_CENTER,
                                                shortcut,
                                                FontId::proportional(11.5),
                                                self.tokens.text_muted,
                                            );
                                        } else if has_submenu {
                                            ui.painter().text(
                                                Pos2::new(item_rect.max.x - 10.0, item_rect.center().y),
                                                Align2::RIGHT_CENTER,
                                                "▶",
                                                FontId::proportional(9.5),
                                                self.tokens.text_muted,
                                            );
                                        }
                                        if resp.clicked() {
                                            if has_submenu {
                                                state.recent_submenu_open = !state.recent_submenu_open;
                                            } else if let Some(act) = cmd {
                                                *action = act;
                                                state.close_popup();
                                                state.recent_submenu_open = false;
                                            }
                                        }
                                        item_y += row_h;
                                    }
                                }
                            }

                            let mut sub_rect = Rect::NOTHING;
                            if state.recent_submenu_open {
                                let sub_w = 280.0;
                                let recent_entries: Vec<&HistoryEntry> = history.iter().take(10).collect();
                                let sub_rows = recent_entries.len().max(1);
                                let sub_h = sub_rows as f32 * row_h + dimensions::POPUP_PADDING * 2.0;
                                let sub_pos = Pos2::new(rect.max.x + 2.0, recent_row_rect.min.y);
                                sub_rect = Rect::from_min_size(sub_pos, vec2(sub_w, sub_h));
                                egui::Area::new(ui.scope_id().with("file_recent_submenu"))
                                    .order(egui::Order::Foreground)
                                    .fixed_pos(sub_pos)
                                    .show(ui.ctx(), |ui| {
                                        let (srect, _) = ui.allocate_exact_size(sub_rect.size(), Sense::hover());
                                        ui.painter().rect_filled(
                                            srect,
                                            CornerRadius::same(radii::PANELS),
                                            self.tokens.window_bg,
                                        );
                                        ui.painter().rect_stroke(
                                            srect,
                                            CornerRadius::same(radii::PANELS),
                                            Stroke::new(1.0, self.tokens.divider),
                                            StrokeKind::Inside,
                                        );
                                        let mut sy = srect.min.y + dimensions::POPUP_PADDING;
                                        if recent_entries.is_empty() {
                                            let r = Rect::from_min_size(
                                                Pos2::new(srect.min.x + dimensions::POPUP_PADDING, sy),
                                                vec2(sub_w - dimensions::POPUP_PADDING * 2.0, row_h),
                                            );
                                            ui.painter().text(
                                                Pos2::new(r.min.x + 8.0, r.center().y),
                                                Align2::LEFT_CENTER,
                                                "No recent media",
                                                FontId::proportional(typography::BODY),
                                                self.tokens.text_muted,
                                            );
                                        } else {
                                            for (r_idx, entry) in recent_entries.iter().enumerate() {
                                                let r = Rect::from_min_size(
                                                    Pos2::new(srect.min.x + dimensions::POPUP_PADDING, sy),
                                                    vec2(sub_w - dimensions::POPUP_PADDING * 2.0, row_h),
                                                );
                                                let r_resp = ui.allocate_rect(r, Sense::click());
                                                if r_resp.hovered() {
                                                    ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                                                    ui.painter().rect_filled(
                                                        r,
                                                        CornerRadius::same(radii::CONTROLS),
                                                        self.tokens.hover_fill,
                                                    );
                                                }
                                                let title = crate::ui_helpers::truncate_text_exact(
                                                    ui.painter(),
                                                    &format!("{}. {}", r_idx + 1, entry.current_item_title),
                                                    FontId::proportional(typography::BODY),
                                                    r.width() - 16.0,
                                                );
                                                ui.painter().text(
                                                    Pos2::new(r.min.x + 8.0, r.center().y),
                                                    Align2::LEFT_CENTER,
                                                    title,
                                                    FontId::proportional(typography::BODY),
                                                    if r_resp.hovered() {
                                                        self.tokens.text_primary
                                                    } else {
                                                        self.tokens.text_secondary
                                                    },
                                                );
                                                if r_resp.clicked() {
                                                    if let Some(m_item) = items.iter().find(|i| i.fingerprint == entry.current_item_fingerprint) {
                                                        *action = ShellAction::PlayMedia(PathBuf::from(&m_item.file_path));
                                                    }
                                                    state.close_popup();
                                                    state.recent_submenu_open = false;
                                                }
                                                sy += row_h;
                                            }
                                        }
                                    });
                            }

                            if ui.input(|i| i.pointer.any_click()) {
                                if let Some(pos) = ui.input(|i| i.pointer.latest_pos()) {
                                    let in_title_btn = pos.y < state.file_menu_pos.y
                                        && pos.x >= state.file_menu_pos.x
                                        && pos.x <= state.file_menu_pos.x + 48.0;
                                    if !rect.contains(pos) && !sub_rect.contains(pos) && !in_title_btn {
                                        state.close_popup();
                                        state.recent_submenu_open = false;
                                    }
                                }
                            }
                        });
                }
                ActivePopupMenu::Sort => {
                    use crate::shell_state::ThisPcSortField;
                    let sort_items = [
                        (crate::view_models::SortOption::DateAddedDesc, SortField::DateCreated, ThisPcSortField::DateModified, false, "Recently added / Modified"),
                        (crate::view_models::SortOption::TitleAsc, SortField::Name, ThisPcSortField::Name, true, "Name (A–Z)"),
                        (crate::view_models::SortOption::TitleDesc, SortField::Name, ThisPcSortField::Name, false, "Name (Z–A)"),
                        (crate::view_models::SortOption::DurationDesc, SortField::DateTaken, ThisPcSortField::Duration, false, "Length / Duration"),
                        (crate::view_models::SortOption::FileSizeDesc, SortField::DateModified, ThisPcSortField::Size, false, "File size"),
                    ];
                    let menu_w = 224.0;
                    let menu_h = (sort_items.len() as f32 * dimensions::POPUP_ROW_HEIGHT)
                        + (dimensions::POPUP_PADDING * 2.0);
                    let menu_rect = Rect::from_min_size(menu_pos, vec2(menu_w, menu_h));
                    let pop_area = egui::Area::new(ui.scope_id().with("sort_popover_menu"))
                        .order(egui::Order::Foreground)
                        .fixed_pos(menu_rect.min)
                        .show(ui.ctx(), |ui| {
                            crate::motion::dropdown(ui, menu_rect.size(), menu_t);
                            let (r, _) = ui.allocate_exact_size(menu_rect.size(), Sense::hover());
                            ui.painter().rect_filled(r, CornerRadius::same(12), self.tokens.chrome_bg);
                            ui.painter().rect_stroke(r, CornerRadius::same(12), Stroke::new(1.0, self.tokens.divider), StrokeKind::Inside);

                            let mut item_y = r.min.y + dimensions::POPUP_PADDING;
                            for (lib_opt, fld_opt, pc_opt, asc, label) in sort_items {
                                let item_rect = Rect::from_min_size(
                                    Pos2::new(r.min.x + dimensions::POPUP_PADDING, item_y),
                                    vec2(menu_w - dimensions::POPUP_PADDING * 2.0, dimensions::POPUP_ROW_HEIGHT),
                                );
                                let item_resp = ui.allocate_rect(item_rect, Sense::click());
                                let is_active = state.library_sort == lib_opt
                                    || (state.library_sort == crate::view_models::SortOption::RecentlyAdded
                                        && lib_opt == crate::view_models::SortOption::DateAddedDesc);
                                if item_resp.hovered() {
                                    ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                                    ui.painter().rect_filled(item_rect, CornerRadius::same(8), self.tokens.hover_fill);
                                }
                                if item_resp.has_focus() {
                                    ui.painter().rect_stroke(item_rect, CornerRadius::same(8), Stroke::new(2.0, self.tokens.accent), StrokeKind::Outside);
                                }
                                if is_active {
                                    ui.painter().rect_filled(item_rect, CornerRadius::same(8), self.tokens.soft_accent);
                                    self.icons.paint_icon(
                                        ui,
                                        "check",
                                        Rect::from_min_size(Pos2::new(item_rect.min.x + 8.0, item_rect.center().y - 7.0), vec2(14.0, 14.0)),
                                        self.tokens.accent,
                                    );
                                }
                                ui.painter().text(
                                    Pos2::new(item_rect.min.x + 30.0, item_rect.center().y),
                                    Align2::LEFT_CENTER,
                                    label,
                                    FontId::proportional(13.0),
                                    if is_active { self.tokens.text_primary } else { self.tokens.text_secondary },
                                );
                                if item_resp.clicked() || (item_resp.has_focus() && ui.input(|i| i.key_pressed(Key::Enter))) {
                                    state.library_sort = lib_opt;
                                    state.sort_choice.field = fld_opt;
                                    state.sort_choice.ascending = asc;
                                    state.this_pc_sort = pc_opt;
                                    state.this_pc_sort_asc = asc;
                                    state.close_popup();
                                }
                                item_y += dimensions::POPUP_ROW_HEIGHT;
                            }
                        });
                    let opened_this_frame = ui
                        .ctx()
                        .data(|d| d.get_temp::<bool>(egui::Id::new("valor_popup_opened_this_frame")))
                        .unwrap_or(false);
                    if !opened_this_frame
                        && ui.input(|i| i.pointer.any_click())
                        && !pop_area.response.contains_pointer()
                        && ui.input(|i| i.pointer.latest_pos().is_none_or(|p| p.y >= dimensions::TITLEBAR_HEIGHT))
                    {
                        state.close_popup();
                    }
                    ui.ctx().data_mut(|d| {
                        d.insert_temp(egui::Id::new("valor_popup_opened_this_frame"), false);
                    });
                }
                ActivePopupMenu::Filter if state.selected_nav == NavItem::Library => {
                    let mut open = true;
                    let previous = (state.filter_choice.clone(), state.library_tab, state.library_filter);
                    let view_id = egui::Id::unique("library_filter_advanced");
                    let mut advanced = ui.ctx().data(|d| d.get_temp::<bool>(view_id)).unwrap_or(false);
                    let was_advanced = advanced;
                    let screen = ui.ctx().content_rect();
                    let width = (screen.width()-40.).min(392.);
                    let max_height = (screen.height() - 8.).max(1.);
                    let compact = screen.height() < 690.;
                    let edge = Color32::from_rgb(53,50,61);
                    let surface = Color32::from_rgb(26,25,31);
                    let netflix = state.settings.skin_id.eq_ignore_ascii_case("netflix");
                    let selection = if netflix {Color32::from_rgb(84,16,29)} else {Color32::from_rgb(47,38,74)};
                    let outline = if netflix {Color32::from_rgb(225,41,59)} else {Color32::from_rgb(143,112,245)};
                    let pill = |ui: &mut Ui, text: &str, selected: bool, width: f32| -> bool {
                        let color = if selected {Color32::WHITE} else {Color32::from_gray(173)};
                        ui.add(egui::Button::new(egui::RichText::new(text).size(14.).strong().color(color))
                            .min_size(vec2(width,32.)).corner_radius(18)
                            .fill(if selected {selection} else {Color32::TRANSPARENT})
                            .stroke(if selected {Stroke::new(1.,outline)} else {Stroke::NONE})).on_hover_cursor(CursorIcon::PointingHand).clicked()
                    };
                    egui::Area::new(egui::Id::unique("library_filters")).fade_in(false)
                        .order(egui::Order::Foreground).movable(false)
                        .anchor(egui::Align2::RIGHT_TOP,vec2(-4.,4.))
                        .show(ui.ctx(), |ui| {
                            // An Area otherwise starts at egui's 400-point default, which
                            // constrains the scroll viewport even on a tall display.
                            ui.set_max_height(max_height);
                            crate::motion::dropdown(ui, vec2(width + 32., max_height), menu_t);
                        egui::Frame::new().fill(Color32::from_rgb(22,21,27)).inner_margin(15)
                            .corner_radius(18).stroke(Stroke::new(1.,edge)).show(ui,|ui| {
                            ui.set_width(width);
                            ui.visuals_mut().override_text_color = Some(Color32::from_gray(239));
                            ui.visuals_mut().selection.bg_fill = selection;
                            ui.visuals_mut().widgets.inactive.weak_bg_fill = Color32::from_rgb(36,34,42);
                            ui.visuals_mut().widgets.inactive.corner_radius = CornerRadius::same(16);
                            ui.visuals_mut().window_fill = surface;
                            ui.spacing_mut().item_spacing = vec2(5., if compact { 4. } else { 7. });
                            ui.visuals_mut().widgets.noninteractive.bg_stroke = Stroke::new(1.,edge);
                            ui.horizontal(|ui| {
                                ui.set_height(38.);
                                let (heading, _) = ui.allocate_exact_size(vec2(64., 38.), Sense::hover());
                                ui.painter().text(heading.left_center(), Align2::LEFT_CENTER, "Filters",
                                    FontId::proportional(19.), Color32::WHITE);
                                let icon_button = |ui: &mut Ui, icon: &str, label: &str, selected: bool| {
                                    let (r, response) = ui.allocate_exact_size(vec2(38.,38.), Sense::click());
                                    if selected || response.hovered() {
                                        ui.painter().rect_filled(r, 10., if selected { selection } else {edge});
                                    }
                                    self.icons.paint_icon(ui, icon, r.shrink(8.), Color32::WHITE);
                                    response.on_hover_cursor(CursorIcon::PointingHand).on_hover_text(label).clicked()
                                };
                                let saved = state.saved_filter.as_ref() == Some(&state.filter_choice);
                                if icon_button(ui, if saved { "bookmark-fill" } else { "action.bookmark" },
                                    if saved { "Remove default filters" } else { "Save current filters as default" }, saved) {
                                    *action = ShellAction::SaveLibraryFilter;
                                }
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    if icon_button(ui,"close","Close filters",false) { open=false; }
                                    ui.separator();
                                    use crate::view_models::LibraryTab;
                                    for (tab,label,icon) in [(LibraryTab::Movies,"Movies","video"),(LibraryTab::Series,"Shows","tv"),(LibraryTab::Videos,"Media","play")] {
                                        if icon_button(ui,icon,label,state.library_tab==tab) {
                                            state.library_tab=tab;
                                            state.library_tab_user_picked = true;
                                            state.library_subview=crate::shell_state::LibrarySubView::Category;
                                            state.selected_series=None;
                                        }
                                    }
                                });
                            });
                            egui::Frame::new().fill(surface).corner_radius(22).stroke(Stroke::new(1.,edge)).inner_margin(4).show(ui,|ui| {
                                ui.horizontal(|ui| {
                                    let w = (ui.available_width()-6.)/2.;
                                    if pill(ui,"Simple",!advanced,w) {advanced=false;}
                                    if pill(ui,"Advanced",advanced,w) {advanced=true;}
                                });
                            });
                            let remaining = ui.available_height();
                            let _body = egui::ScrollArea::vertical().id_salt(("filter_body", advanced))
                                .auto_shrink([false, true]).max_height(remaining).show(ui, |ui| {
                                let card = egui::Frame::new().fill(surface).corner_radius(13).stroke(Stroke::new(1.,edge))
                                    .inner_margin(egui::Margin::symmetric(11, if compact { 6 } else { 11 }));
                                if advanced {
                                    use crate::view_models::ResolutionFilter::*;
                                    let choice = &mut state.filter_choice;
                                    ui.weak("VIDEO QUALITY & PROGRESS");
                                    card.show(ui, |ui| {
                                        ui.set_width(ui.available_width());
                                        ui.label("Resolution");
                                        ui.horizontal(|ui| {
                                            let w = (ui.available_width()-16.)/4.;
                                            for (v,label) in [(All,"Any"),(Res720p,"720p"),(Res1080p,"1080p"),(Res4K,"4K")] {
                                                if pill(ui,label,choice.resolution==v,w) { choice.resolution=v; }
                                            }
                                        });
                                        ui.separator();
                                        ui.horizontal(|ui| {
                                            let width = (ui.available_width()-6.) * 0.5;
                                            if pill(ui, "HDR only", choice.hdr_only, width) {
                                                choice.hdr_only = !choice.hdr_only;
                                            }
                                            let in_progress = choice.progress == ProgressFilter::InProgress;
                                            if pill(ui, "In progress", in_progress, width) {
                                                choice.progress = if in_progress {ProgressFilter::All} else {ProgressFilter::InProgress};
                                            }
                                        });
                                    });
                                }
                                ui.weak("DETAILS");
                                card.show(ui, |ui| {
                                ui.spacing_mut().item_spacing.y = if compact { 2. } else { 6. };
                                let choice = &mut state.filter_choice;
                                let f = &mut choice.facets;
                                let details = &state.tmdb_library_details;
                                fn strings(values: &[&str]) -> Vec<String> { values.iter().map(|s| s.to_string()).collect() }
                                fn row(ui: &mut Ui, label: &str, value: &mut String, options: impl FnOnce() -> Vec<String>) {
                                    ui.horizontal(|ui| {
                                        let (r, _) = ui.allocate_exact_size(vec2(122.,34.), Sense::hover());
                                        ui.painter().text(r.left_center(), Align2::LEFT_CENTER, label, FontId::proportional(14.), Color32::from_gray(190));
                                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center),|ui| {
                                        ui.spacing_mut().interact_size.y=30.;
                                        let mut options = options();
                                        options.retain(|s| !s.is_empty());
                                        options.sort_unstable();
                                        options.dedup();
                                        let labels: Vec<_> = std::iter::once("All").chain(options.iter().map(String::as_str)).collect();
                                        let cur = if value.is_empty() { "All" } else { value.as_str() };
                                        if let Some(i) = crate::cnx_kit::cnx_select(ui, ui.make_persistent_id(label), (ui.available_width()-4.).min(158.), 34., cur, &labels, false) {
                                            *value = if i == 0 { String::new() } else { options[i-1].clone() };
                                        }
                                            });
                                    });
                                }
                                if state.settings.skin_id.eq_ignore_ascii_case("netflix") {
                                    use crate::view_models::SortOption::*;
                                    let options = [(RecentlyAdded,"Recently added"),(TitleAsc,"Name (A–Z)"),(TitleDesc,"Name (Z–A)"),
                                        (DurationDesc,"Duration"),(FileSizeDesc,"File size"),(LastWatched,"Last watched")];
                                    ui.horizontal(|ui| {
                                        let (r, _) = ui.allocate_exact_size(vec2(122.,34.), Sense::hover());
                                        ui.painter().text(r.left_center(), Align2::LEFT_CENTER, "Sort by", FontId::proportional(14.), Color32::from_gray(190));
                                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                            ui.spacing_mut().interact_size.y = 30.;
                                            let cur = options.iter().find(|(v,_)| *v==state.library_sort).map_or("Recently added", |o|o.1);
                                            if let Some(i) = crate::cnx_kit::cnx_select(ui, ui.make_persistent_id("library_order"), (ui.available_width()-4.).min(158.), 34., cur, &options.map(|o| o.1), false) {
                                                state.library_sort = options[i].0;
                                            }
                                        });
                                    });
                                }
                                row(ui,"Genre",&mut f.genre,|| details.values().flat_map(|i|i.genres.iter().cloned()).collect());
                                row(ui,"Availability",&mut f.availability,|| strings(&["On this PC","Remote"]));
                                row(ui,"Runtime",&mut f.runtime,|| strings(&["Under 1 hour","1-2 hours","2+ hours"]));
                                });
                                ui.weak("DISPLAY");
                                let choice = &mut state.filter_choice;
                                card.show(ui,|ui| {
                                    for watched in [true,false] {
                                        ui.horizontal(|ui| {
                                            ui.add_sized([94.,32.],egui::Label::new(if watched {"Watched"} else {"Watchlisted"}).halign(egui::Align::Min));
                                            let w=(ui.available_width()-12.)/3.;
                                            for (label,v,key) in [("Default",ProgressFilter::All,""),("Yes",ProgressFilter::Watched,"Yes"),("No",ProgressFilter::Unwatched,"No")] {
                                                let selected=if watched {choice.progress==v} else {choice.facets.watchlisted==key};
                                                if pill(ui,label,selected,w) {
                                                    if watched {choice.progress=v;} else {choice.facets.watchlisted=key.into();}
                                                }
                                            }
                                        });
                                    }
                                });
                                let reset = egui::Button::new("Reset filters").frame(false)
                                    .min_size(vec2(ui.available_width(), 32.));
                                if ui.add(reset).on_hover_cursor(CursorIcon::PointingHand).clicked() {
                                    state.filter_choice = Default::default();
                                    state.library_filter = crate::view_models::FilterPill::All;
                                }
                            });
                            #[cfg(test)]
                            ui.ctx().data_mut(|d| d.insert_temp(egui::Id::unique("filter_overflow"),
                                _body.content_size.y - _body.inner_rect.height()));
                        });
                    });
                    if was_advanced != advanced || previous.0 != state.filter_choice
                        || previous.1 != state.library_tab || previous.2 != state.library_filter {
                        ui.ctx().request_repaint();
                    }
                    ui.ctx().data_mut(|d| d.insert_temp(view_id,advanced));
                    if !open || ui.input(|i|i.key_pressed(egui::Key::Escape)) { state.close_popup(); ui.ctx().request_repaint(); }
                }
                ActivePopupMenu::Filter => {
                    let res_items = [
                        (crate::view_models::ResolutionFilter::All, "All resolutions"),
                        (crate::view_models::ResolutionFilter::Res4K, "4K UHD"),
                        (crate::view_models::ResolutionFilter::Res1080p, "1080p HD"),
                        (crate::view_models::ResolutionFilter::Res720p, "720p"),
                    ];
                    let prog_items = [
                        (ProgressFilter::All, "All watched states"),
                        (ProgressFilter::InProgress, "In progress"),
                        (ProgressFilter::Unwatched, "Unwatched"),
                        (ProgressFilter::Watched, "Watched"),
                    ];
                    let f_w = 224.0;
                    let pos = Pos2::new(menu_pos.x.min(ui.max_rect().max.x - f_w - 8.0), menu_pos.y);
                    let row_h = 30.0;
                    let total_rows = res_items.len() + 1 + prog_items.len() + 3;
                    let menu_h = total_rows as f32 * row_h + 44.0;
                    let pop_area = egui::Area::new(ui.scope_id().with("filter_popover_menu"))
                        .order(egui::Order::Foreground)
                        .fixed_pos(pos)
                        .show(ui.ctx(), |ui| {
                            crate::motion::dropdown(ui, vec2(f_w,menu_h), menu_t);
                            let (r, _) = ui.allocate_exact_size(vec2(f_w, menu_h), Sense::hover());
                            ui.painter().rect_filled(r, CornerRadius::same(12), self.tokens.chrome_bg);
                            ui.painter().rect_stroke(r, CornerRadius::same(12), Stroke::new(1.0, self.tokens.divider), StrokeKind::Inside);

                            let mut y = r.min.y + 8.0;
                            let draw_opt = |ui: &mut Ui, lbl: &str, active: bool, y_pos: &mut f32| -> bool {
                                let ir = Rect::from_min_size(Pos2::new(r.min.x + 8.0, *y_pos), vec2(f_w - 16.0, row_h));
                                let resp = ui.allocate_rect(ir, Sense::click());
                                if resp.hovered() {
                                    ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                                    ui.painter().rect_filled(ir, CornerRadius::same(7), self.tokens.hover_fill);
                                }
                                if active {
                                    ui.painter().rect_filled(ir, CornerRadius::same(7), self.tokens.soft_accent);
                                    self.icons.paint_icon(
                                        ui,
                                        "check",
                                        Rect::from_min_size(Pos2::new(ir.min.x + 8.0, ir.center().y - 7.0), vec2(14.0, 14.0)),
                                        self.tokens.accent,
                                    );
                                }
                                ui.painter().text(
                                    Pos2::new(ir.min.x + 28.0, ir.center().y),
                                    Align2::LEFT_CENTER,
                                    lbl,
                                    FontId::proportional(12.5),
                                    if active { self.tokens.text_primary } else { self.tokens.text_secondary },
                                );
                                *y_pos += row_h;
                                resp.clicked() || (resp.has_focus() && ui.input(|i| i.key_pressed(Key::Enter)))
                            };

                            for (rf, lbl) in res_items {
                                if draw_opt(ui, lbl, state.filter_choice.resolution == rf, &mut y) {
                                    state.filter_choice.resolution = rf;
                                }
                            }
                            if draw_opt(ui, "HDR only", state.filter_choice.hdr_only, &mut y) {
                                state.filter_choice.hdr_only = !state.filter_choice.hdr_only;
                            }
                            y += 4.0;
                            ui.painter().hline((r.min.x + 10.0)..=(r.max.x - 10.0), y, Stroke::new(1.0, self.tokens.divider));
                            y += 6.0;
                            for (pf, lbl) in prog_items {
                                if draw_opt(ui, lbl, state.filter_choice.progress == pf, &mut y) {
                                    state.filter_choice.progress = pf;
                                    state.library_filter = match pf {
                                        ProgressFilter::All => crate::view_models::FilterPill::All,
                                        ProgressFilter::InProgress => crate::view_models::FilterPill::InProgress,
                                        ProgressFilter::Unwatched => crate::view_models::FilterPill::Unwatched,
                                        ProgressFilter::Watched => crate::view_models::FilterPill::Watched,
                                    };
                                }
                            }
                            y += 4.0;
                            ui.painter().hline((r.min.x + 10.0)..=(r.max.x - 10.0), y, Stroke::new(1.0, self.tokens.divider));
                            y += 6.0;
                            if draw_opt(
                                ui,
                                if state.select_mode { "Exit Select Mode" } else { "Select items" },
                                state.select_mode,
                                &mut y,
                            ) {
                                state.select_mode = !state.select_mode;
                                if !state.select_mode {
                                    state.selected_media.clear();
                                }
                                state.close_popup();
                            }
                            if draw_opt(ui, "Rescan library", false, &mut y) {
                                *action = ShellAction::ScanAllFolders;
                                state.close_popup();
                            }
                            if draw_opt(ui, "Clear filters", false, &mut y) {
                                state.filter_choice = crate::shell_state::FilterChoice::default();
                                state.library_filter = crate::view_models::FilterPill::All;
                                state.close_popup();
                            }
                        });
                    let opened_this_frame = ui
                        .ctx()
                        .data(|d| d.get_temp::<bool>(egui::Id::new("valor_popup_opened_this_frame")))
                        .unwrap_or(false);
                    if !opened_this_frame
                        && ui.input(|i| i.pointer.any_click())
                        && !pop_area.response.contains_pointer()
                        && ui.input(|i| i.pointer.latest_pos().is_none_or(|p| p.y >= dimensions::TITLEBAR_HEIGHT))
                    {
                        state.close_popup();
                    }
                    ui.ctx().data_mut(|d| {
                        d.insert_temp(egui::Id::new("valor_popup_opened_this_frame"), false);
                    });
                }
                ActivePopupMenu::View => {
                    use crate::shell_state::ThisPcViewMode;
                    let this_pc_active: bool = ui
                        .ctx()
                        .data(|d| d.get_temp(egui::Id::new("valor_this_pc_main_view")))
                        .unwrap_or(false)
                        || (state.selected_nav == NavItem::Library
                            && (state.library_subview == crate::shell_state::LibrarySubView::Folders
                                || state.selected_folder.is_some()));
                    let items: Vec<&str> = if this_pc_active {
                        vec!["Details", "Icons", "Columns", "Tiles"]
                    } else {
                        vec!["River", "Square", "Small", "Medium", "Large"]
                    };
                    let menu_h = (items.len() as f32 * dimensions::POPUP_ROW_HEIGHT)
                        + (dimensions::POPUP_PADDING * 2.0);
                    let menu_rect = Rect::from_min_size(menu_pos, vec2(menu_w, menu_h));

                    ui.painter().rect_filled(
                        menu_rect,
                        CornerRadius::same(radii::PANELS),
                        self.tokens.window_bg,
                    );
                    ui.painter().rect_stroke(
                        menu_rect,
                        CornerRadius::same(radii::PANELS),
                        Stroke::new(1.0, self.tokens.divider),
                        StrokeKind::Inside,
                    );

                    let mut item_y = menu_rect.min.y + dimensions::POPUP_PADDING;
                    for (index, label) in items.into_iter().enumerate() {
                        let item_rect = Rect::from_min_size(
                            Pos2::new(menu_rect.min.x + dimensions::POPUP_PADDING, item_y),
                            vec2(
                                menu_w - (dimensions::POPUP_PADDING * 2.0),
                                dimensions::POPUP_ROW_HEIGHT,
                            ),
                        );
                        let item_resp = ui.allocate_rect(item_rect, Sense::click());
                        let is_active = if this_pc_active {
                            match index {
                                0 => state.this_pc_view == ThisPcViewMode::Details,
                                1 => state.this_pc_view == ThisPcViewMode::Icons,
                                2 => state.this_pc_view == ThisPcViewMode::Columns,
                                _ => state.this_pc_view == ThisPcViewMode::Tiles,
                            }
                        } else {
                            match index {
                                0 => state.gallery_layout == GalleryLayout::River,
                                1 => state.gallery_layout == GalleryLayout::Square,
                                2 => state.tile_size == TileSize::Small,
                                3 => state.tile_size == TileSize::Medium,
                                _ => state.tile_size == TileSize::Large,
                            }
                        };

                        if item_resp.hovered() {
                            ui.painter().rect_filled(
                                item_rect,
                                CornerRadius::same(radii::CONTROLS),
                                self.tokens.hover_fill,
                            );
                        }
                        if is_active {
                            ui.painter().rect_filled(
                                item_rect,
                                CornerRadius::same(radii::CONTROLS),
                                self.tokens.selected_fill,
                            );
                            self.icons.paint_icon(
                                ui,
                                "check",
                                Rect::from_min_size(
                                    Pos2::new(item_rect.min.x + 8.0, item_rect.center().y - 8.0),
                                    vec2(16.0, 16.0),
                                ),
                                self.tokens.accent,
                            );
                        }

                        ui.painter().text(
                            Pos2::new(item_rect.min.x + 32.0, item_rect.center().y),
                            Align2::LEFT_CENTER,
                            label,
                            FontId::proportional(typography::BODY),
                            if is_active {
                                self.tokens.text_primary
                            } else {
                                self.tokens.text_secondary
                            },
                        );

                        if item_resp.clicked() {
                            if this_pc_active {
                                state.this_pc_view = match index {
                                    0 => {
                                        state.library_view = crate::view_models::ViewMode::List;
                                        ThisPcViewMode::Details
                                    }
                                    1 => {
                                        state.library_view = crate::view_models::ViewMode::Grid;
                                        ThisPcViewMode::Icons
                                    }
                                    2 => ThisPcViewMode::Columns,
                                    _ => ThisPcViewMode::Tiles,
                                };
                            } else {
                                match index {
                                    0 => state.gallery_layout = GalleryLayout::River,
                                    1 => state.gallery_layout = GalleryLayout::Square,
                                    2 => state.tile_size = TileSize::Small,
                                    3 => state.tile_size = TileSize::Medium,
                                    _ => state.tile_size = TileSize::Large,
                                }
                            }
                            state.close_popup();
                        }
                        item_y += dimensions::POPUP_ROW_HEIGHT;
                    }
                }
                ActivePopupMenu::Overflow => {
                    let menu_h =
                        (2.0 * dimensions::POPUP_ROW_HEIGHT) + (dimensions::POPUP_PADDING * 2.0);
                    let menu_rect = Rect::from_min_size(menu_pos, vec2(menu_w, menu_h));

                    ui.painter().rect_filled(
                        menu_rect,
                        CornerRadius::same(radii::PANELS),
                        self.tokens.window_bg,
                    );
                    ui.painter().rect_stroke(
                        menu_rect,
                        CornerRadius::same(radii::PANELS),
                        Stroke::new(1.0, self.tokens.divider),
                        StrokeKind::Inside,
                    );

                    for (idx, lbl) in ["Rescan all", "Share to Network…"].into_iter().enumerate() {
                        let item_rect = Rect::from_min_size(
                            Pos2::new(
                                menu_rect.min.x + dimensions::POPUP_PADDING,
                                menu_rect.min.y
                                    + dimensions::POPUP_PADDING
                                    + idx as f32 * dimensions::POPUP_ROW_HEIGHT,
                            ),
                            vec2(
                                menu_w - (dimensions::POPUP_PADDING * 2.0),
                                dimensions::POPUP_ROW_HEIGHT,
                            ),
                        );
                        let item_resp = ui.allocate_rect(item_rect, Sense::click());
                        if item_resp.hovered() {
                            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                            ui.painter().rect_filled(
                                item_rect,
                                CornerRadius::same(radii::CONTROLS),
                                self.tokens.hover_fill,
                            );
                        }
                        ui.painter().text(
                            Pos2::new(item_rect.min.x + 12.0, item_rect.center().y),
                            Align2::LEFT_CENTER,
                            lbl,
                            FontId::proportional(typography::BODY),
                            self.tokens.text_primary,
                        );
                        if item_resp.clicked() {
                            if idx == 0 {
                                *action = ShellAction::ScanAllFolders;
                            } else if let Some(ref folder) = state.selected_folder {
                                *action = ShellAction::QuickSharePath {
                                    scope_kind: "folder".to_string(),
                                    target_path: folder.display().to_string(),
                                };
                            } else {
                                *action = ShellAction::QuickSharePath {
                                    scope_kind: "folder".to_string(),
                                    target_path: String::new(),
                                };
                            }
                            state.close_popup();
                        }
                    }
                }
            }
        }

        if let Some(ctx_menu) = state.context_menu.clone() {
            let menu_w = 216.0;
            let mut items = vec![
                ("Scan this folder", 1),
                ("Share to Network…", 5),
                ("Open in Explorer", 2),
            ];
            if ctx_menu.path.is_absolute() { items.push(("Exclude subfolder…", 8)); }
            if ctx_menu.is_root {
                items.push(("Remove from library", 3));
            } else {
                items.push(("Exclude from library", 4));
            }
            let folder = state.folder_cache.folder_cards.iter().find(|f| f.path == ctx_menu.path && !f.kids.is_empty());
            if folder.is_some() {
                items.splice(0..0, [("Play all", 6), ("Add to Queue", 7)]);
            }
            let menu_h = (items.len() as f32 * dimensions::POPUP_ROW_HEIGHT)
                + (dimensions::POPUP_PADDING * 2.0);
            let menu_rect = Rect::from_min_size(ctx_menu.position, vec2(menu_w, menu_h));

            ui.painter().rect_filled(
                menu_rect,
                CornerRadius::same(radii::PANELS),
                self.tokens.window_bg,
            );
            ui.painter().rect_stroke(
                menu_rect,
                CornerRadius::same(radii::PANELS),
                Stroke::new(1.0, self.tokens.divider),
                StrokeKind::Inside,
            );

            let mut item_y = menu_rect.min.y + dimensions::POPUP_PADDING;
            for (label, id) in items {
                let item_rect = Rect::from_min_size(
                    Pos2::new(menu_rect.min.x + dimensions::POPUP_PADDING, item_y),
                    vec2(
                        menu_w - (dimensions::POPUP_PADDING * 2.0),
                        dimensions::POPUP_ROW_HEIGHT,
                    ),
                );
                let item_resp = ui.allocate_rect(item_rect, Sense::click());
                if item_resp.hovered() {
                    ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                    ui.painter().rect_filled(
                        item_rect,
                        CornerRadius::same(radii::CONTROLS),
                        self.tokens.hover_fill,
                    );
                }
                ui.painter().text(
                    Pos2::new(item_rect.min.x + 12.0, item_rect.center().y),
                    Align2::LEFT_CENTER,
                    label,
                    FontId::proportional(typography::BODY),
                    self.tokens.text_primary,
                );

                if item_resp.clicked() {
                    match id {
                        6 | 7 => if let Some(f) = folder {
                            let paths: Vec<_> = f.kids.iter().map(|m| PathBuf::from(&m.file_path)).collect();
                            *action = if id == 6 && paths.len() == 1 {
                                ShellAction::PlayMedia(paths[0].clone())
                            } else { ShellAction::EnqueueMedia(paths) };
                        },
                        1 => *action = ShellAction::ScanFolder(ctx_menu.path.clone()),
                        2 => *action = ShellAction::OpenInExplorer(ctx_menu.path.clone()),
                        3 => *action = ShellAction::RemoveFolder(ctx_menu.path.clone()),
                        8 => *action = ShellAction::ExcludeSubfolderInRoot(ctx_menu.path.clone()),
                        4 => *action = ShellAction::ExcludeSubfolder(ctx_menu.path.clone()),
                        5 => {
                            *action = ShellAction::QuickSharePath {
                                scope_kind: "folder".to_string(),
                                target_path: ctx_menu.path.display().to_string(),
                            };
                        }
                        _ => {}
                    }
                    state.context_menu = None;
                }
                item_y += dimensions::POPUP_ROW_HEIGHT;
            }
            if ui.input(|i| i.pointer.any_click())
                && !ui
                    .input(|i| i.pointer.latest_pos())
                    .is_some_and(|p| menu_rect.contains(p))
            {
                state.context_menu = None;
            }
        }
    }

    fn render_theme_modal(&self, ui: &mut Ui, window_rect: Rect, state: &mut ShellState) {
        use crate::shell_tokens::AccentTheme;

        let pop_w = 248.0;
        let skin_mode = !matches!(state.settings.skin_id.as_str(), "" | "amber-dark" | "cnx")
            || !state.settings.custom_skin_path.is_empty();
        let pop_h = if skin_mode { 82.0 } else { 152.0 };
        let anchor = if state.titlebar_popup_anchor != Pos2::ZERO {
            state.titlebar_popup_anchor
        } else {
            Pos2::new(window_rect.right() - 120.0, window_rect.top() + 58.0)
        };
        let pop_pos = Pos2::new(
            (anchor.x - pop_w).clamp(window_rect.left() + 12.0, (window_rect.right() - pop_w - 12.0).max(12.0)),
            anchor.y.min((window_rect.bottom() - pop_h - 12.0).max(12.0)),
        );
        let pop_rect = Rect::from_min_size(pop_pos, vec2(pop_w, pop_h));

        let area_resp = egui::Area::new(ui.scope_id().with("theme_accent_popover"))
            .order(egui::Order::Foreground)
            .fixed_pos(pop_pos)
            .show(ui.ctx(), |ui| {
                ui.painter().rect_filled(
                    pop_rect.translate(vec2(0.0, 6.0)),
                    CornerRadius::same(14),
                    Color32::from_black_alpha(95),
                );
                let (card, _) = ui.allocate_exact_size(pop_rect.size(), Sense::hover());
                ui.painter().rect(
                    card,
                    CornerRadius::same(12),
                    self.tokens.chrome_bg,
                    Stroke::new(1.0, self.tokens.divider),
                    StrokeKind::Inside,
                );

                let pad = 16.0;
                ui.painter().text(
                    Pos2::new(card.min.x + pad, card.min.y + 20.0),
                    Align2::LEFT_CENTER,
                    "Accent theme",
                    FontId::proportional(12.5),
                    self.tokens.text_secondary,
                );

                let cur_accent = AccentTheme::from_id(&state.settings.theme_accent);
                let sw_y = card.min.y + 52.0;
                let sw_gap = (pop_w - 2. * (pad + 14.)) / (AccentTheme::ALL.len() - 1) as f32;
                let sw_x0 = card.min.x + pad + 14.0;
                for (idx, theme) in AccentTheme::ALL.into_iter().enumerate() {
                    let cx = sw_x0 + idx as f32 * sw_gap;
                    let hit = Rect::from_center_size(Pos2::new(cx, sw_y), vec2(32.0, 32.0));
                    let resp = ui
                        .allocate_rect(hit, Sense::click())
                        .on_hover_text(theme.label());
                    if resp.hovered() {
                        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                    }
                    let selected = if state.settings.accent_color.is_empty() {
                        theme == cur_accent && state.settings.skin_id == "amber-dark"
                    } else {
                        theme.color(self.tokens.is_light_mode) == self.tokens.accent
                    };
                    let col = theme.color(self.tokens.is_light_mode);
                    if selected {
                        ui.painter().circle_stroke(
                            hit.center(),
                            14.0,
                            Stroke::new(2.0, self.tokens.text_primary),
                        );
                    } else if resp.hovered() {
                        ui.painter().circle_stroke(
                            hit.center(),
                            14.0,
                            Stroke::new(1.5, self.tokens.text_secondary),
                        );
                    }
                    if resp.has_focus() {
                        ui.painter().circle_stroke(
                            hit.center(),
                            16.5,
                            Stroke::new(2.0, self.tokens.accent),
                        );
                        if ui.input(|i| i.key_pressed(Key::ArrowRight)) {
                            let next = AccentTheme::ALL[(idx + 1) % AccentTheme::ALL.len()];
                            state.settings.theme_accent = next.id().to_string();
                            let color = next.color(self.tokens.is_light_mode);
                            state.settings.accent_color = format!("#{:02X}{:02X}{:02X}", color.r(), color.g(), color.b());
                            let _ = state.settings.save();
                        } else if ui.input(|i| i.key_pressed(Key::ArrowLeft)) {
                            let prev = AccentTheme::ALL[(idx + AccentTheme::ALL.len() - 1) % AccentTheme::ALL.len()];
                            state.settings.theme_accent = prev.id().to_string();
                            let color = prev.color(self.tokens.is_light_mode);
                            state.settings.accent_color = format!("#{:02X}{:02X}{:02X}", color.r(), color.g(), color.b());
                            let _ = state.settings.save();
                        }
                    }
                    ui.painter().circle_filled(hit.center(), 11.5, col);

                    if resp.clicked() || (resp.has_focus() && ui.input(|i| i.key_pressed(Key::Enter))) {
                        state.settings.theme_accent = theme.id().to_string();
                        let color = theme.color(self.tokens.is_light_mode);
                        state.settings.accent_color = format!("#{:02X}{:02X}{:02X}", color.r(), color.g(), color.b());
                        let _ = state.settings.save();
                    }
                }

                if skin_mode { return; }
                ui.painter().text(
                    Pos2::new(card.min.x + pad, card.min.y + 88.0),
                    Align2::LEFT_CENTER,
                    "Mode",
                    FontId::proportional(12.5),
                    self.tokens.text_secondary,
                );

                let mode_r = Rect::from_min_size(
                    Pos2::new(card.min.x + pad, card.min.y + 102.0),
                    vec2(pop_w - pad * 2.0, 34.0),
                );
                ui.painter().rect(
                    mode_r,
                    CornerRadius::same(10),
                    self.tokens.field_fill,
                    Stroke::new(1.0, self.tokens.divider),
                    StrokeKind::Inside,
                );
                let half_w = (mode_r.width() - 6.0) * 0.5;
                let cur_light = self.tokens.is_light_mode;
                for (m_idx, (mode_val, label, is_light_btn)) in
                    [("dark", "Dark", false), ("light", "Light", true)]
                        .into_iter()
                        .enumerate()
                {
                    let sr = Rect::from_min_size(
                        Pos2::new(mode_r.min.x + 3.0 + m_idx as f32 * half_w, mode_r.min.y + 3.0),
                        vec2(half_w, 28.0),
                    );
                    let resp = ui.allocate_rect(sr, Sense::click());
                    if resp.hovered() {
                        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                    }
                    let active = cur_light == is_light_btn;
                    if active {
                        ui.painter().rect(
                            sr,
                            CornerRadius::same(7),
                            self.tokens.chrome_bg,
                            Stroke::new(1.0, self.tokens.divider),
                            StrokeKind::Inside,
                        );
                    } else if resp.hovered() {
                        ui.painter().rect_filled(sr, CornerRadius::same(7), self.tokens.hover_fill);
                    }
                    if resp.has_focus() {
                        ui.painter().rect_stroke(
                            sr,
                            CornerRadius::same(7),
                            Stroke::new(2.0, self.tokens.accent),
                            StrokeKind::Outside,
                        );
                    }
                    ui.painter().text(
                        sr.center(),
                        Align2::CENTER_CENTER,
                        label,
                        FontId::proportional(13.0),
                        if active {
                            self.tokens.text_primary
                        } else {
                            self.tokens.text_secondary
                        },
                    );
                    if resp.clicked() || (resp.has_focus() && ui.input(|i| i.key_pressed(Key::Enter))) {
                        state.settings.theme_mode = mode_val.to_string();
                        state.settings.theme_background.clear();
                        ui.ctx().request_repaint();
                        let _ = state.settings.save();
                    }
                }
            });

        if ui.input(|i| i.pointer.any_click())
            && !area_resp.response.contains_pointer()
            && ui.input(|i| i.pointer.latest_pos().is_none_or(|p| p.y >= dimensions::TITLEBAR_HEIGHT))
        {
            state.theme_modal_open = false;
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn render_this_pc_folder_page(
        &self,
        ui: &mut Ui,
        state: &mut ShellState,
        gallery_items: &[MediaItem],
        positions: &std::collections::HashMap<String, valor_core::models::PlaybackPosition>,
        textures: &mut crate::texture_cache::LruTextureCache,
    ) -> ShellAction {

        let mut action = ShellAction::None;
        // No flat fill: the page sits on the shell's window_bg base +
        // accent gradient painted in show_with_data. A solid
        // window_bg rect here still read as "basic black" next to the
        // gradient pages because the mesh is alpha-blended over it.

        state.ensure_this_pc_tabs();
        if let Some(tab) = state.this_pc_tabs.get_mut(state.active_this_pc_tab) {
            if tab.folder != state.selected_folder {
                tab.folder = state.selected_folder.clone();
                tab.title = crate::shell_state::ThisPcTab::folder_title(tab.folder.as_deref());
            }
        }

        let pc_key = crate::shell_state::ThisPcCacheKey {
            metadata_count: if state.this_pc_sort == crate::shell_state::ThisPcSortField::DateModified {
                state.video_metadata.read().len()
            } else { 0 },
            gallery_key: state
                .folder_cache
                .gallery_key
                .clone()
                .unwrap_or(crate::shell_state::GalleryCacheKey {
                    data_rev: state.data_revision,
                    items_ptr: gallery_items.as_ptr() as usize,
                    items_len: gallery_items.len(),
                    excluded_len: state.excluded_paths.len(),
                    selected_folder: state.selected_folder.clone(),
                    search_query: String::new(),
                    filter_progress: state.filter_choice.progress,
                    filter_resolution: state.filter_choice.resolution,
                    filter_hdr: state.filter_choice.hdr_only,
                    sort_field: state.sort_choice.field,
                    sort_asc: state.sort_choice.ascending,
                }),
            root_count: state.root_folders.len(),
            server_count: state.settings.media_servers.len(),
            remote_count: state.all_remote_items.len(),
            pc_sort: state.this_pc_sort,
            pc_sort_asc: state.this_pc_sort_asc,
        };

        if state.folder_cache.pc_key.as_ref() != Some(&pc_key) {
            let mut folder_cards: Vec<crate::shell_state::CachedFolderCard> = Vec::new();
            let mut visible_videos: Vec<MediaItem> = Vec::new();
            let mut total_bytes: u64 = 0;

            if let Some(folder) = state.selected_folder.clone() {
                if let Some((srv_id, maybe_lib_id)) =
                    crate::shell_state::parse_server_folder_path(&folder)
                {
                    let to_media_item = |r: &crate::shell_state::ServerMediaItem| MediaItem {
                        peer_metadata: r.peer_metadata(),
                        id: format!("remote:{}:{}", r.server_id, r.id),
                        fingerprint: if r.fingerprint.is_empty() {
                            r.stream_url.clone()
                        } else {
                            r.fingerprint.clone()
                        },
                        file_path: r.stream_url.clone(),
                        title: r.title.clone(),
                        duration: r.duration_secs,
                        size_bytes: r.size_bytes,
                        width: r.width,
                        height: r.height,
                        is_hdr: false,
                        video_codec: r.video_codec.clone(),
                        audio_codec: r.audio_codec.clone(),
                        series_id: r.series_name.clone(),
                        season_number: r.season_number,
                        episode_number: r.episode_number,
                        is_missing: false,
                        created_at: chrono::Utc::now(),
                        updated_at: chrono::Utc::now(),
                    };
                    let remote_matches: Vec<(&crate::shell_state::ServerMediaItem, MediaItem)> =
                        state
                            .connected_items()
                            .filter(|r| {
                                r.server_id == srv_id
                                    && maybe_lib_id.as_ref().is_none_or(|lid| r.folder_remainder(lid).is_some())
                            })
                            .map(|r| (r, to_media_item(r)))
                            .collect();

                    let current = maybe_lib_id.as_deref().unwrap_or_default();
                    let mut folders = std::collections::BTreeMap::new();
                    let single_external_library = remote_matches.first().is_some_and(|(first, _)|
                        first.server_kind != "valor" && remote_matches.iter().all(|(r, _)| r.lib_id == first.lib_id));
                    for (remote, item) in remote_matches {
                        total_bytes = total_bytes.saturating_add(item.size_bytes);
                        let remaining = remote.folder_remainder(current).unwrap_or_default();
                        if remaining.is_empty() || single_external_library {
                            visible_videos.push(item);
                            continue;
                        }
                        let child = remaining.split('/').next().unwrap_or_default();
                        let card = folders.entry(child).or_insert_with(|| {
                            let path = if current.is_empty() { child.to_owned() } else { format!("{current}/{child}") };
                            crate::shell_state::CachedFolderCard {
                                name: if remote.server_kind != "valor" && !remote.lib_name.is_empty() {
                                    remote.lib_name.clone()
                                } else { child.to_owned() },
                                path: PathBuf::from(format!("valor-server://{srv_id}/{path}")),
                                is_root: false, kids: Vec::new(), bytes: 0,
                            }
                        });
                        card.bytes = card.bytes.saturating_add(item.size_bytes);
                        card.kids.push(item);
                    }
                    folder_cards.extend(folders.into_values());
                } else {
                    let mut sub_map: std::collections::BTreeMap<String, (PathBuf, Vec<MediaItem>, u64)> =
                        std::collections::BTreeMap::new();
                    for item in gallery_items {
                        let path = std::path::Path::new(&item.file_path);
                        let Ok(relative) = path.strip_prefix(&folder) else { continue };
                        let Some(first) = relative.components().next() else { continue };
                        if path.parent() != Some(folder.as_path()) {
                            // Deeper descendants establish the folder even when it has no files of its own.
                            let name = first.as_os_str().to_string_lossy().into_owned();
                            let entry = sub_map.entry(name)
                                .or_insert_with(|| (folder.join(first), Vec::new(), 0));
                            if path.parent() == Some(entry.0.as_path()) {
                                entry.1.push(item.clone());
                                entry.2 = entry.2.saturating_add(item.size_bytes);
                            }
                            continue;
                        }
                        total_bytes = total_bytes.saturating_add(item.size_bytes);
                        visible_videos.push(item.clone());
                    }
                    for (name, (p, kids, b)) in sub_map {
                        folder_cards.push(crate::shell_state::CachedFolderCard {
                            name,
                            path: p,
                            is_root: false,
                            kids,
                            bytes: b,
                        });
                    }
                }
            } else {
                for r in &state.root_folders {
                    let mut kids = Vec::new();
                    let mut bytes = 0u64;
                    for item in gallery_items {
                        if std::path::Path::new(&item.file_path).parent() == Some(r.path.as_path()) {
                            kids.push(item.clone());
                            bytes = bytes.saturating_add(item.size_bytes);
                        }
                    }
                    folder_cards.push(crate::shell_state::CachedFolderCard {
                        name: r.name.clone(),
                        path: r.path.clone(),
                        is_root: true,
                        kids,
                        bytes,
                    });
                }
                for srv in &state.settings.media_servers {
                    let mut kids = Vec::new();
                    let mut bytes = 0u64;
                    for r in state.connected_items() {
                        if r.server_id == srv.id {
                            bytes = bytes.saturating_add(r.size_bytes);
                            kids.push(MediaItem {
                                peer_metadata: r.peer_metadata(),
                                id: format!("remote:{}:{}", r.server_id, r.id),
                                fingerprint: if r.fingerprint.is_empty() {
                                    r.stream_url.clone()
                                } else {
                                    r.fingerprint.clone()
                                },
                                file_path: r.stream_url.clone(),
                                title: r.title.clone(),
                                duration: r.duration_secs,
                                size_bytes: r.size_bytes,
                                width: r.width,
                                height: r.height,
                                is_hdr: false,
                                video_codec: r.video_codec.clone(),
                                audio_codec: r.audio_codec.clone(),
                                series_id: r.series_name.clone(),
                                season_number: r.season_number,
                                episode_number: r.episode_number,
                                is_missing: false,
                                created_at: chrono::Utc::now(),
                                updated_at: chrono::Utc::now(),
                            });
                        }
                    }
                    folder_cards.push(crate::shell_state::CachedFolderCard {
                        name: srv.name.clone(),
                        path: PathBuf::from(format!("valor-server://{}", srv.id)),
                        is_root: true,
                        kids,
                        bytes,
                    });
                }
            }

            let metadata = state.video_metadata.read();
            let modified = |m: &MediaItem| metadata.get(&m.file_path).and_then(|info| info.modified);
            folder_cards.sort_by(|a, b| {
                use crate::shell_state::ThisPcSortField;
                let ord = match state.this_pc_sort {
                    ThisPcSortField::DateModified => {
                        let da = a.kids.iter().filter_map(modified).max();
                        let db = b.kids.iter().filter_map(modified).max();
                        da.cmp(&db)
                    }
                    ThisPcSortField::Size => a.bytes.cmp(&b.bytes),
                    ThisPcSortField::Duration => {
                        let da: f64 = a.kids.iter().map(|m| m.duration).sum();
                        let db: f64 = b.kids.iter().map(|m| m.duration).sum();
                        da.total_cmp(&db)
                    }
                    ThisPcSortField::Quality => {
                        let qa = a.kids.iter().filter_map(|m| m.height).max().unwrap_or(0);
                        let qb = b.kids.iter().filter_map(|m| m.height).max().unwrap_or(0);
                        qa.cmp(&qb)
                    }
                    ThisPcSortField::Name | ThisPcSortField::Type => {
                        valor_core::path_utils::natural_cmp(&a.name, &b.name)
                    }
                };
                if state.this_pc_sort_asc { ord } else { ord.reverse() }
            });
            visible_videos.sort_by(|a, b| {
                use crate::shell_state::ThisPcSortField;
                let ord = match state.this_pc_sort {
                    ThisPcSortField::Name => valor_core::path_utils::natural_cmp(&a.title, &b.title),
                    ThisPcSortField::DateModified => modified(a).cmp(&modified(b)),
                    ThisPcSortField::Type => {
                        let ea = std::path::Path::new(&a.file_path).extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
                        let eb = std::path::Path::new(&b.file_path).extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
                        ea.cmp(&eb).then_with(|| valor_core::path_utils::natural_cmp(&a.title, &b.title))
                    }
                    ThisPcSortField::Size => a.size_bytes.cmp(&b.size_bytes),
                    ThisPcSortField::Duration => a.duration.total_cmp(&b.duration),
                    ThisPcSortField::Quality => a.height.unwrap_or(0).cmp(&b.height.unwrap_or(0)),
                };
                if state.this_pc_sort_asc { ord } else { ord.reverse() }
            });

            let all_scope_paths: Vec<PathBuf> = visible_videos
                .iter()
                .map(|item| PathBuf::from(&item.file_path))
                .collect();
            state.folder_cache.pc_key = Some(pc_key);
            state.folder_cache.folder_cards = std::sync::Arc::new(folder_cards);
            state.folder_cache.visible_videos = std::sync::Arc::new(visible_videos);
            state.folder_cache.total_bytes = total_bytes;
            state.folder_cache.all_scope_paths = std::sync::Arc::new(all_scope_paths);
        }

        let folder_cards = std::sync::Arc::clone(&state.folder_cache.folder_cards);
        let visible_videos = std::sync::Arc::clone(&state.folder_cache.visible_videos);
        if !state.selected_media.is_empty() {
            let visible: std::collections::HashSet<_> = crate::pc_selection::files(state).iter().map(|v|v.id.clone()).collect();
            state.selected_media.retain(|id| visible.contains(id));
        }
        let total_bytes = state.folder_cache.total_bytes;
        let all_scope_paths = std::sync::Arc::clone(&state.folder_cache.all_scope_paths);

        let mut segs: Vec<(String, Option<PathBuf>)> = vec![("This PC".to_string(), None)];
        if let Some(folder) = state.selected_folder.as_ref() {
            if let Some((srv_id, maybe_lib_id)) =
                crate::shell_state::parse_server_folder_path(folder)
            {
                let srv_path = PathBuf::from(format!("valor-server://{srv_id}"));
                let srv_name = state.server_folder_title(Some(srv_path.as_path()));
                segs.push((srv_name, Some(srv_path)));
                if let Some(lib_id) = maybe_lib_id {
                    let mut path = format!("valor-server://{srv_id}");
                    for part in lib_id.split('/') {
                        path.push('/');
                        path.push_str(part);
                        let folder = PathBuf::from(&path);
                        segs.push((state.server_folder_title(Some(&folder)), Some(folder)));
                    }
                }
            } else if let Some(root) = state
                .root_folders
                .iter()
                .find(|r| valor_core::path_utils::path_is_within(folder, &r.path))
            {
                let root_label = {
                    let trimmed = root.name.trim_end_matches(&['\\', '/'][..]);
                    if !trimmed.is_empty() {
                        trimmed.to_string()
                    } else {
                        root.path
                            .file_name()
                            .map(|n| n.to_string_lossy().to_string())
                            .filter(|s| !s.is_empty())
                            .unwrap_or_else(|| root.path.display().to_string())
                    }
                };
                segs.push((root_label, Some(root.path.clone())));
                if let Ok(rel) = folder.strip_prefix(&root.path) {
                    let mut acc = root.path.clone();
                    for c in rel.components() {
                        let part = c.as_os_str().to_string_lossy().into_owned();
                        acc = acc.join(&part);
                        segs.push((part, Some(acc.clone())));
                    }
                }
            } else {
                for c in folder.components() {
                    let part = c.as_os_str().to_string_lossy().into_owned();
                    let trimmed = part.trim_end_matches(&['\\', '/'][..]);
                    if !trimmed.is_empty() {
                        segs.push((trimmed.to_string(), Some(folder.clone())));
                    }
                }
            }
        }

        ui.add_space(6.0);

                let mut tab_switch: Option<usize> = None;
                let mut tab_close: Option<usize> = None;
                let mut open_new_tab = false;
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing = vec2(6.0, 4.0);
                    let tw = ((ui.available_width() - 42.) / state.this_pc_tabs.len().max(1) as f32 - 6.).clamp(86., 200.);
                    for (t_idx, tab) in state.this_pc_tabs.iter().enumerate() {
                        let active = t_idx == state.active_this_pc_tab;
                        let title_txt = crate::ui_helpers::truncate_text_exact(
                            ui.painter(),
                            &tab.title,
                            FontId::proportional(12.5),
                            tw - 56.,
                        );

                        let (tr, tresp) = ui.allocate_exact_size(vec2(tw, 30.0), Sense::click());
                        if tresp.hovered() {
                            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                        }
                        let close_r = Rect::from_center_size(
                            Pos2::new(tr.right() - 14.0, tr.center().y),
                            vec2(18.0, 18.0),
                        );
                        let close_resp = ui.interact(
                            close_r,
                            ui.scope_id().with(("pc_tab_close", tab.id)),
                            Sense::click(),
                        );
                        if active || tresp.hovered() {
                            ui.painter().rect(tr, CornerRadius::same(8),
                                if active { self.tokens.field_fill } else { self.tokens.hover_fill },
                                Stroke::new(1., self.tokens.divider), StrokeKind::Inside);
                        }
                        let icon = Rect::from_center_size(Pos2::new(tr.left()+15., tr.center().y), vec2(14.,14.));
                        if tab.folder.is_some() {
                            crate::video_grid::folder_icon(ui, icon);
                        } else {
                            self.icons.paint_icon(ui, "computer", icon, self.tokens.text_secondary);
                        }
                        ui.painter().text(
                            Pos2::new(tr.left() + 26.0, tr.center().y),
                            Align2::LEFT_CENTER,
                            title_txt,
                            FontId::proportional(12.5),
                            if active {
                                self.tokens.text_primary
                            } else {
                                self.tokens.text_secondary
                            },
                        );
                        let show_close = active || tresp.hovered() || close_resp.hovered();
                        if show_close {
                            if close_resp.hovered() {
                                ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                                ui.painter().rect_filled(close_r, CornerRadius::same(4), self.tokens.hover_fill);
                            }
                            let xc = close_r.center();
                            let x_col = if close_resp.hovered() {
                                self.tokens.text_primary
                            } else {
                                self.tokens.text_muted
                            };
                            ui.painter().line_segment(
                                [Pos2::new(xc.x - 3.0, xc.y - 3.0), Pos2::new(xc.x + 3.0, xc.y + 3.0)],
                                Stroke::new(1.3, x_col),
                            );
                            ui.painter().line_segment(
                                [Pos2::new(xc.x + 3.0, xc.y - 3.0), Pos2::new(xc.x - 3.0, xc.y + 3.0)],
                                Stroke::new(1.3, x_col),
                            );
                        }
                        if show_close && close_resp.clicked() {
                            tab_close = Some(t_idx);
                        } else if tresp.clicked() {
                            tab_switch = Some(t_idx);
                        }
                    }

                    let (add_r, add_resp) = ui.allocate_exact_size(vec2(30.0, 30.0), Sense::click());
                    let add_resp = add_resp.on_hover_text("New Explorer tab");
                    if add_resp.hovered() {
                        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                    }
                    ui.painter().rect(
                        add_r,
                        CornerRadius::same(8),
                        if add_resp.hovered() { self.tokens.hover_fill } else { Color32::TRANSPARENT },
                        Stroke::NONE,
                        StrokeKind::Inside,
                    );
                    let ac = add_r.center();
                    let acol = if add_resp.hovered() { self.tokens.text_primary } else { self.tokens.text_secondary };
                    ui.painter().line_segment([Pos2::new(ac.x - 4.5, ac.y), Pos2::new(ac.x + 4.5, ac.y)], Stroke::new(1.5, acol));
                    ui.painter().line_segment([Pos2::new(ac.x, ac.y - 4.5), Pos2::new(ac.x, ac.y + 4.5)], Stroke::new(1.5, acol));
                    if add_resp.clicked() {
                        open_new_tab = true;
                    }
                });
                if let Some(ci) = tab_close {
                    state.close_this_pc_tab(ci);
                    let sel = state.selected_folder.clone();
                    ui.ctx().data_mut(|d| {
                        d.insert_temp(egui::Id::new("valor_this_pc_main_view"), sel.is_none());
                    });
                    if let Some(p) = sel {
                        action = ShellAction::SelectFolder(p);
                    }
                } else if let Some(si) = tab_switch {
                    state.switch_this_pc_tab(si);
                    let sel = state.selected_folder.clone();
                    ui.ctx().data_mut(|d| {
                        d.insert_temp(egui::Id::new("valor_this_pc_main_view"), sel.is_none());
                    });
                    if let Some(p) = sel {
                        action = ShellAction::SelectFolder(p);
                    }
                } else if open_new_tab {
                    state.open_this_pc_tab(None);
                    ui.ctx().data_mut(|d| {
                        d.insert_temp(egui::Id::new("valor_this_pc_main_view"), true);
                    });
                }

                ui.add_space(6.0);

                let can_back = state
                    .this_pc_tabs
                    .get(state.active_this_pc_tab)
                    .is_some_and(|t| !t.back_stack.is_empty());
                let can_fwd = state
                    .this_pc_tabs
                    .get(state.active_this_pc_tab)
                    .is_some_and(|t| !t.forward_stack.is_empty());
                let can_up = state.can_go_up_this_pc();
                let cur_path_text = segs
                    .iter()
                    .map(|(lbl, _)| lbl.as_str())
                    .collect::<Vec<_>>()
                    .join("\\");

                let bar_w = ui.available_width().max(300.0);
                egui::Frame::new()
                    .fill(self.tokens.chrome_bg)
                    .stroke(Stroke::new(1.0, self.tokens.divider))
                    .corner_radius(CornerRadius::same(10))
                    .inner_margin(egui::Margin::symmetric(8, 6))
                    .show(ui, |ui| {
                        ui.set_width((bar_w - 18.0).max(260.0));
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing = vec2(6.0, 4.0);

                            let nav_btn = |ui: &mut Ui, icon: &str, tip: &str, enabled: bool| -> bool {
                                let (r, resp) = ui
                                    .allocate_exact_size(vec2(28.0, 28.0), if enabled { Sense::click() } else { Sense::hover() });
                                let resp = resp.on_hover_text(tip);
                                if enabled && resp.hovered() {
                                    ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                                    ui.painter().rect_filled(r, CornerRadius::same(6), self.tokens.hover_fill);
                                }
                                let col = if !enabled {
                                    self.tokens.text_muted.gamma_multiply(0.45)
                                } else if resp.hovered() {
                                    self.tokens.text_primary
                                } else {
                                    self.tokens.text_secondary
                                };
                                self.icons.paint_icon(
                                    ui,
                                    icon,
                                    Rect::from_center_size(r.center(), vec2(14.0, 14.0)),
                                    col,
                                );
                                enabled && resp.clicked()
                            };

                            if nav_btn(ui, "chevron-left", "Back", can_back) {
                                if let Some(target) = state.go_back_this_pc() {
                                    ui.ctx().data_mut(|d| {
                                        d.insert_temp(egui::Id::new("valor_this_pc_main_view"), target.is_none());
                                    });
                                    if let Some(p) = target {
                                        action = ShellAction::SelectFolder(p);
                                    }
                                }
                            }
                            if nav_btn(ui, "chevron-right", "Forward", can_fwd) {
                                if let Some(target) = state.go_forward_this_pc() {
                                    ui.ctx().data_mut(|d| {
                                        d.insert_temp(egui::Id::new("valor_this_pc_main_view"), target.is_none());
                                    });
                                    if let Some(p) = target {
                                        action = ShellAction::SelectFolder(p);
                                    }
                                }
                            }
                            if nav_btn(ui, "chevron-up", "Up one level", can_up) {
                                if let Some(target) = state.go_up_this_pc() {
                                    ui.ctx().data_mut(|d| {
                                        d.insert_temp(egui::Id::new("valor_this_pc_main_view"), target.is_none());
                                    });
                                    if let Some(p) = target {
                                        action = ShellAction::SelectFolder(p);
                                    }
                                }
                            }

                            // The three bulk actions live at the right end of
                            // this bar (the old page header above the list
                            // was removed): play/queue/shuffle everything in
                            // the current scope.
                            let right_controls_w = 462.0;
                            let loc_w = (ui.available_width() - right_controls_w).max(60.0);
                            let (loc_r, _) = ui.allocate_exact_size(vec2(loc_w, 34.0), Sense::hover());
                            let is_editing = state.this_pc_editing_path.is_some();
                            ui.painter().rect(
                                loc_r,
                                CornerRadius::same(8),
                                self.tokens.field_fill,
                                Stroke::new(
                                    1.0,
                                    if is_editing {
                                        self.tokens.accent
                                    } else {
                                        self.tokens.divider
                                    },
                                ),
                                StrokeKind::Inside,
                            );
                            if let Some(mut edit_txt) = state.this_pc_editing_path.clone() {
                        let edit_rect = Rect::from_center_size(loc_r.center(), vec2((loc_r.width()-22.).max(1.),20.));
                                let resp = ui.put(
                                    edit_rect,
                                    egui::TextEdit::singleline(&mut edit_txt)
                                        .id_salt("valor_this_pc_loc_input")
                                        .frame(egui::Frame::NONE)
                                .font(FontId::proportional(14.))
                                .vertical_align(egui::Align::Center)
                                .hint_text("Enter a folder path")
                                        .desired_width(edit_rect.width()),
                                );
                                let need_focus = ui
                                    .ctx()
                                    .data(|d| d.get_temp::<bool>(egui::Id::new("valor_pc_loc_focus_once")))
                                    .unwrap_or(false);
                                if need_focus {
                                    resp.request_focus();
                                    ui.ctx().data_mut(|d| {
                                        d.insert_temp(egui::Id::new("valor_pc_loc_focus_once"), false);
                                    });
                                }
                                state.this_pc_editing_path = Some(edit_txt.clone());
                                if ui.input(|i| i.key_pressed(Key::Escape)) {
                                    state.this_pc_editing_path = None;
                                } else if resp.lost_focus() || ui.input(|i| i.key_pressed(Key::Enter)) {
                                    if ui.input(|i| i.key_pressed(Key::Enter)) {
                                        let trimmed = edit_txt.trim();
                                        let mut resolved: Option<Option<PathBuf>> = None;
                                        if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("This PC") {
                                            resolved = Some(None);
                                        } else if let Some(rest) = trimmed
                                            .strip_prefix("This PC\\")
                                            .or_else(|| trimmed.strip_prefix("This PC/"))
                                            .or_else(|| trimmed.strip_prefix("this pc\\"))
                                            .or_else(|| trimmed.strip_prefix("this pc/"))
                                        {
                                            let parts: Vec<&str> = rest
                                                .split(['\\', '/'])
                                                .map(str::trim)
                                                .filter(|s| !s.is_empty())
                                                .collect();
                                            if let Some(first) = parts.first() {
                                                if let Some(srv) = state.settings.media_servers.iter().find(|s| s.name.eq_ignore_ascii_case(first)) {
                                                    let p = if parts.len() > 1 {
                                                        PathBuf::from(format!("valor-server://{}/{}", srv.id, parts[1..].join("/")))
                                                    } else {
                                                        PathBuf::from(format!("valor-server://{}", srv.id))
                                                    };
                                                    resolved = Some(Some(p));
                                                } else if let Some(root) = state.root_folders.iter().find(|r| {
                                                    r.name.trim_end_matches(&['\\', '/'][..]).eq_ignore_ascii_case(first)
                                                }) {
                                                    let mut acc = root.path.clone();
                                                    for sub in &parts[1..] {
                                                        acc = acc.join(sub);
                                                    }
                                                    if acc.exists() {
                                                        resolved = Some(Some(acc));
                                                    }
                                                }
                                            }
                                        } else if trimmed.starts_with("valor-server://") {
                                            resolved = Some(Some(PathBuf::from(trimmed)));
                                        } else {
                                            let cand = PathBuf::from(trimmed);
                                            if cand.exists() {
                                                resolved = Some(Some(cand));
                                            }
                                        }
                                        if let Some(target) = resolved {
                                            state.navigate_this_pc(target.clone());
                                            ui.ctx().data_mut(|d| {
                                                d.insert_temp(egui::Id::new("valor_this_pc_main_view"), target.is_none());
                                            });
                                            if let Some(p) = target {
                                                action = ShellAction::SelectFolder(p);
                                            }
                                        }
                                    }
                                    state.this_pc_editing_path = None;
                                }
                            } else {
                                let inner_r = loc_r.shrink2(vec2(8.0, 2.0));
                                self.icons.paint_icon(
                                    ui,
                                    "computer",
                                    Rect::from_center_size(
                                        Pos2::new(inner_r.left() + 8.0, inner_r.center().y),
                                        vec2(13.0, 13.0),
                                    ),
                                    self.tokens.accent,
                                );
                                let edit_btn_r = Rect::from_center_size(
                                    Pos2::new(inner_r.right() - 10.0, inner_r.center().y),
                                    vec2(22.0, 22.0),
                                );
                                let edit_resp = ui
                                    .interact(edit_btn_r, ui.scope_id().with("pc_loc_edit_btn"), Sense::click())
                                    .on_hover_text("Edit location");
                                if edit_resp.hovered() {
                                    ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                                    ui.painter().rect_filled(edit_btn_r, CornerRadius::same(5), self.tokens.hover_fill);
                                }
                                let ec = edit_btn_r.center();
                                let ecol = if edit_resp.hovered() { self.tokens.text_primary } else { self.tokens.text_muted };
                                ui.painter().line_segment([Pos2::new(ec.x - 4.0, ec.y - 2.0), Pos2::new(ec.x, ec.y + 2.5)], Stroke::new(1.4, ecol));
                                ui.painter().line_segment([Pos2::new(ec.x, ec.y + 2.5), Pos2::new(ec.x + 4.0, ec.y - 2.0)], Stroke::new(1.4, ecol));

                                let mut bx = inner_r.left() + 22.0;
                                let max_bx = edit_btn_r.left() - 6.0;
                                let last_idx = segs.len().saturating_sub(1);
                        let mut enter_edit = edit_resp.clicked() || ui.input(|i| i.modifiers.command && i.key_pressed(Key::L));
                        let mut first = last_idx;
                        let mut remaining = max_bx - bx;
                        for (idx,(label,_)) in segs.iter().enumerate().rev() {
                            remaining -= ui.painter().layout_no_wrap(label.clone(),FontId::proportional(12.5),Color32::WHITE).size().x + 22.;
                            if remaining < 0. { break; }
                            first = idx;
                        }
                        for (idx, (lbl, target_path)) in segs.iter().enumerate().skip(first) {
                                    if bx >= max_bx {
                                        break;
                                    }
                                    if idx > 0 {
                                        let arrow_r = Rect::from_min_size(Pos2::new(bx, inner_r.top()), vec2(12.0, inner_r.height()));
                                        ui.painter().text(
                                            arrow_r.center(),
                                            Align2::CENTER_CENTER,
                                            "›",
                                            FontId::proportional(13.0),
                                            self.tokens.text_muted,
                                        );
                                        bx += 12.0;
                                    }
                                    let is_last = idx == last_idx;
                                    let font = FontId::proportional(12.5);
                                    let avail_seg = (max_bx - bx - 4.0).max(18.0);
                                    let clip_lbl = crate::ui_helpers::truncate_text_exact(
                                        ui.painter(),
                                        lbl,
                                        font.clone(),
                                        avail_seg,
                                    );
                                    let gw = ui.painter().layout_no_wrap(clip_lbl.clone(), font.clone(), Color32::WHITE).size().x + 10.0;
                                    let seg_r = Rect::from_min_size(Pos2::new(bx, inner_r.top() + 2.0), vec2(gw.min(max_bx - bx), inner_r.height() - 4.0));
                                    let sresp = ui.interact(seg_r, ui.scope_id().with(("pc_crumb", idx)), Sense::click());
                                    if let Some(path) = target_path { crate::pc_selection::target(ui, &sresp, path, self.tokens.accent, &mut action); }
                                    if sresp.hovered() {
                                        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                                        ui.painter().rect_filled(seg_r, CornerRadius::same(5), self.tokens.hover_fill);
                                    }
                                    ui.painter().text(
                                        seg_r.center(),
                                        Align2::CENTER_CENTER,
                                        clip_lbl,
                                        font,
                                        if sresp.hovered() && !is_last {
                                            self.tokens.accent
                                        } else if is_last {
                                            self.tokens.text_primary
                                        } else {
                                            self.tokens.text_secondary
                                        },
                                    );
                                    if sresp.clicked() {
                                        if is_last {
                                            enter_edit = true;
                                        } else {
                                            state.navigate_this_pc(target_path.clone());
                                            ui.ctx().data_mut(|d| {
                                                d.insert_temp(egui::Id::new("valor_this_pc_main_view"), target_path.is_none());
                                            });
                                            if let Some(p) = target_path {
                                                action = ShellAction::SelectFolder(p.clone());
                                            }
                                        }
                                    }
                                    bx += seg_r.width() + 2.0;
                                }

                                if bx < edit_btn_r.left() {
                                    let empty_r = Rect::from_min_max(
                                        Pos2::new(bx, loc_r.top()),
                                        Pos2::new(edit_btn_r.left(), loc_r.bottom()),
                                    );
                                    let eresp = ui.interact(empty_r, ui.scope_id().with("pc_loc_empty"), Sense::click());
                                    if eresp.hovered() {
                                        ui.ctx().set_cursor_icon(CursorIcon::Text);
                                    }
                                    if eresp.clicked() {
                                        enter_edit = true;
                                    }
                                }
                                if enter_edit {
                            state.this_pc_editing_path = Some(state.selected_folder.as_ref()
                                .filter(|p| p.is_absolute()).map(|p|p.to_string_lossy().into_owned()).unwrap_or_else(||cur_path_text.clone()));
                                    ui.ctx().data_mut(|d| {
                                        d.insert_temp(egui::Id::new("valor_pc_loc_focus_once"), true);
                                    });
                                }
                            }

                            let (ref_r, ref_resp) = ui.allocate_exact_size(vec2(28.0, 28.0), Sense::click());
                            let ref_resp = ref_resp.on_hover_text("Refresh / Rescan");
                            if ref_resp.hovered() {
                                ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                                ui.painter().rect_filled(ref_r, CornerRadius::same(6), self.tokens.hover_fill);
                            }
                            {
                        let col = if ref_resp.hovered() { self.tokens.text_primary } else { self.tokens.text_secondary };
                        self.icons.paint_icon(ui, "refresh", Rect::from_center_size(ref_r.center(),vec2(18.,18.)),col);
                            }
                            if ref_resp.clicked() {
                                if let Some(ref f) = state.selected_folder {
                                    if let Some((srv_id, _)) =
                                        crate::shell_state::parse_server_folder_path(f)
                                    {
                                        action = ShellAction::BrowseServer(srv_id);
                                    } else {
                                        action = ShellAction::ScanFolder(f.clone());
                                    }
                                } else {
                                    action = ShellAction::ScanAllFolders;
                                }
                            }

                            let (shr_r, shr_resp) = ui.allocate_exact_size(vec2(28.0, 28.0), Sense::click());
                            let shr_resp = shr_resp.on_hover_text("Share this location to Network");
                            if shr_resp.hovered() {
                                ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                                ui.painter().rect_filled(shr_r, CornerRadius::same(6), self.tokens.hover_fill);
                            }
                            self.icons.paint_icon(
                                ui,
                                "globe",
                                Rect::from_center_size(shr_r.center(), vec2(14.0, 14.0)),
                                if shr_resp.hovered() { self.tokens.accent } else { self.tokens.text_secondary },
                            );
                            if shr_resp.clicked() {
                                action = if let Some(ref folder) = state.selected_folder {
                                    ShellAction::QuickSharePath {
                                        scope_kind: "folder".to_string(),
                                        target_path: folder.display().to_string(),
                                    }
                                } else {
                                    ShellAction::QuickSharePath {
                                        scope_kind: "folder".to_string(),
                                        target_path: String::new(),
                                    }
                                };
                            }

                            use crate::shell_state::ThisPcViewMode;
                            let sort_label = match state.this_pc_sort {
                                crate::shell_state::ThisPcSortField::Name => "Name",
                                crate::shell_state::ThisPcSortField::DateModified => "Date",
                                crate::shell_state::ThisPcSortField::Type => "Type",
                                crate::shell_state::ThisPcSortField::Size => "Size",
                                crate::shell_state::ThisPcSortField::Duration => "Length",
                                crate::shell_state::ThisPcSortField::Quality => "Quality",
                            };
                            let dir_arrow = if state.this_pc_sort_asc { "↑" } else { "↓" };
                            let sort_open = state.active_popup == Some(ActivePopupMenu::Sort);
                            let (sort_btn_r, sort_btn_resp) = ui.allocate_exact_size(vec2(88.0, 30.0), Sense::click());
                            let sort_btn_resp = sort_btn_resp.on_hover_text("Sort folders and videos");
                            if sort_btn_resp.hovered() {
                                ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                            }
                            ui.painter().rect(
                                sort_btn_r,
                                CornerRadius::same(8),
                                if sort_open {
                                    self.tokens.soft_accent
                                } else if sort_btn_resp.hovered() {
                                    self.tokens.hover_fill
                                } else {
                                    self.tokens.field_fill
                                },
                                Stroke::new(1.0, if sort_open { self.tokens.accent } else { self.tokens.divider }),
                                StrokeKind::Inside,
                            );
                            ui.painter().text(
                                sort_btn_r.center(),
                                Align2::CENTER_CENTER,
                                format!("⇅ {sort_label} {dir_arrow}"),
                                FontId::proportional(12.0),
                                if sort_open { self.tokens.accent } else { self.tokens.text_primary },
                            );
                            if sort_btn_resp.clicked() {
                                state.theme_modal_open = false;
                                state.titlebar_popup_anchor = Pos2::new(sort_btn_r.left(), sort_btn_r.bottom() + 6.0);
                                state.toggle_popup(ActivePopupMenu::Sort);
                                ui.ctx().data_mut(|d| {
                                    d.insert_temp(egui::Id::new("valor_popup_opened_this_frame"), true);
                                });
                            }

                            let filt_open = state.active_popup == Some(ActivePopupMenu::Filter);
                            let filt_active = filt_open || state.filter_choice.is_active();
                            let (filt_btn_r, filt_btn_resp) = ui.allocate_exact_size(vec2(30.0, 30.0), Sense::click());
                            let filt_btn_resp = filt_btn_resp.on_hover_text("Filter by resolution, HDR, watched");
                            if filt_btn_resp.hovered() {
                                ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                            }
                            self.icons.paint_icon(
                                ui,
                                "filter",
                                Rect::from_center_size(filt_btn_r.center(), vec2(20.0, 20.0)),
                                if filt_active { Color32::from_rgb(0x2D, 0xD4, 0xBF) } else { self.tokens.text_secondary },
                            );
                            if filt_btn_resp.clicked() {
                                state.theme_modal_open = false;
                                state.titlebar_popup_anchor = Pos2::new(filt_btn_r.left() - 120.0, filt_btn_r.bottom() + 6.0);
                                state.toggle_popup(ActivePopupMenu::Filter);
                                ui.ctx().data_mut(|d| {
                                    d.insert_temp(egui::Id::new("valor_popup_opened_this_frame"), true);
                                });
                            }

                            let modes = [
                                (ThisPcViewMode::Details, "Details (List)"),
                                (ThisPcViewMode::Icons, "Icons (Grid)"),
                                (ThisPcViewMode::Columns, "Columns (Miller)"),
                                (ThisPcViewMode::Tiles, "Large Tiles"),
                            ];
                            let pill_w = modes.len() as f32 * 30.0 + 6.0;
                            let (pill_r, _) = ui.allocate_exact_size(vec2(pill_w, 30.0), Sense::hover());
                            ui.painter().rect(
                                pill_r,
                                CornerRadius::same(8),
                                self.tokens.field_fill,
                                Stroke::new(1.0, self.tokens.divider),
                                StrokeKind::Inside,
                            );
                            for (idx, (mode, tip)) in modes.iter().enumerate() {
                                let br = Rect::from_min_size(
                                    Pos2::new(pill_r.left() + 3.0 + idx as f32 * 30.0, pill_r.top() + 3.0),
                                    vec2(28.0, 24.0),
                                );
                                let resp = ui.allocate_rect(br, Sense::click()).on_hover_text(*tip);
                                if resp.hovered() {
                                    ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                                }
                                let active = state.this_pc_view == *mode;
                                if active {
                                    ui.painter().rect_filled(br, CornerRadius::same(6), self.tokens.selected_fill);
                                } else if resp.hovered() {
                                    ui.painter().rect_filled(br, CornerRadius::same(6), self.tokens.hover_fill);
                                }
                                let ic = if active { self.tokens.text_primary } else { self.tokens.text_secondary };
                                let c = br.center();
                                let st = Stroke::new(1.3, ic);
                                match mode {
                                    ThisPcViewMode::Details => {
                                        for row in [-4.0_f32, 0.0, 4.0] {
                                            ui.painter().rect_filled(
                                                Rect::from_center_size(Pos2::new(c.x - 4.5, c.y + row), vec2(2.2, 2.2)),
                                                CornerRadius::ZERO,
                                                ic,
                                            );
                                            ui.painter().line_segment(
                                                [Pos2::new(c.x - 1.0, c.y + row), Pos2::new(c.x + 6.0, c.y + row)],
                                                st,
                                            );
                                        }
                                    }
                                    ThisPcViewMode::Icons => {
                                        for (dx, dy) in [(-3.2, -3.2), (3.2, -3.2), (-3.2, 3.2), (3.2, 3.2)] {
                                            ui.painter().rect_stroke(
                                                Rect::from_center_size(Pos2::new(c.x + dx, c.y + dy), vec2(4.6, 4.6)),
                                                CornerRadius::same(1),
                                                st,
                                                StrokeKind::Inside,
                                            );
                                        }
                                    }
                                    ThisPcViewMode::Columns => {
                                        ui.painter().rect_stroke(
                                            Rect::from_center_size(c, vec2(12.0, 10.5)),
                                            CornerRadius::same(1),
                                            st,
                                            StrokeKind::Inside,
                                        );
                                        ui.painter().line_segment([Pos2::new(c.x - 2.0, c.y - 5.0), Pos2::new(c.x - 2.0, c.y + 5.0)], st);
                                        ui.painter().line_segment([Pos2::new(c.x + 2.0, c.y - 5.0), Pos2::new(c.x + 2.0, c.y + 5.0)], st);
                                    }
                                    ThisPcViewMode::Tiles => {
                                        ui.painter().rect_stroke(
                                            Rect::from_center_size(Pos2::new(c.x - 3.2, c.y), vec2(5.2, 10.0)),
                                            CornerRadius::same(1),
                                            st,
                                            StrokeKind::Inside,
                                        );
                                        ui.painter().rect_stroke(
                                            Rect::from_center_size(Pos2::new(c.x + 3.2, c.y), vec2(5.2, 10.0)),
                                            CornerRadius::same(1),
                                            st,
                                            StrokeKind::Inside,
                                        );
                                    }
                                }
                                if resp.clicked() {
                                    state.this_pc_view = *mode;
                                    match mode {
                                        ThisPcViewMode::Details => {
                                            state.library_view = crate::view_models::ViewMode::List;
                                        }
                                        ThisPcViewMode::Icons | ThisPcViewMode::Tiles => {
                                            state.library_view = crate::view_models::ViewMode::Grid;
                                        }
                                        ThisPcViewMode::Columns => {}
                                    }
                                }
                            }

                            ui.add_space(4.0);
                            for (icon, tip) in [("play", "Play all"), ("queue", "Queue all"), ("shuffle", "Shuffle")] {
                                let enabled = !all_scope_paths.is_empty();
                                let (r, response) = ui.allocate_exact_size(vec2(28., 28.), if enabled { Sense::click() } else { Sense::hover() });
                                let response = response.on_hover_text(tip);
                                if enabled && response.hovered() {
                                    ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                                    ui.painter().rect_filled(r, CornerRadius::same(6), self.tokens.hover_fill);
                                }
                                self.icons.paint_icon(ui, icon, r.shrink(6.), if enabled { self.tokens.text_primary } else { self.tokens.text_muted });
                                if response.clicked() && enabled {
                                    action = match icon {
                                        "shuffle" => ShellAction::ShufflePlay((*all_scope_paths).clone()),
                                        "play" if all_scope_paths.len() == 1 => ShellAction::PlayMedia(all_scope_paths[0].clone()),
                                        _ => ShellAction::EnqueueMedia((*all_scope_paths).clone()),
                                    };
                                }
                            }
                        });
                    });

                ui.add_space(if state.this_pc_view == crate::shell_state::ThisPcViewMode::Details { 4.0 } else { 10.0 });
                // The scroll gets the page height minus the permanent
                // status bar's strip, so the bar is always visible at the
                // bottom instead of being pushed out by the list.
                let avail = ui.available_size();
                ui.allocate_ui_with_layout(
                    vec2(avail.x, (avail.y - 30.0).max(0.0)),
                    Layout::top_down(Align::Min),
                    |ui| {
                let avail_w = ui.available_width().max(300.0);

                // Pinned column header (Details view): drawn before the
                // scrolling body so it never moves; only the rows scroll.
                if state.this_pc_view == crate::shell_state::ThisPcViewMode::Details {
                    use crate::shell_state::ThisPcSortField;
                    // Same 16px right inset the rows get from their Frame,
                    // so header columns line up with row columns.
                    let header_avail_w = (avail_w - 16.0).max(300.0);
                    let total_table_w = state.this_pc_col_widths.iter().sum::<f32>().max(header_avail_w);
                    let headers = [
                        "Name",
                        "Date modified",
                        "Type",
                        "Extension",
                        "Size",
                        "Length",
                        "Quality",
                    ];
                    let mut details_sort_asc = state.this_pc_sort_asc;
                    let mut details_sort_col = match state.this_pc_sort {
                        ThisPcSortField::Name => 0,
                        ThisPcSortField::DateModified => 1,
                        ThisPcSortField::Type => 2,
                        ThisPcSortField::Size => 4,
                        ThisPcSortField::Duration => 5,
                        ThisPcSortField::Quality => 6,
                    };
                    egui::ScrollArea::horizontal()
                        .id_salt("this_pc_details_hscroll")
                        .auto_shrink([false; 2])
                        .show(ui, |ui| {
                            ui.set_min_width(total_table_w);
                            crate::media_pages::render_explorer_table_header(
                                ui,
                                "pc_det_col",
                                &headers,
                                &mut state.this_pc_col_widths,
                                &mut details_sort_col,
                                &mut details_sort_asc,
                                total_table_w,
                                &self.tokens,
                            );
                    state.this_pc_sort_asc = details_sort_asc;
                    state.this_pc_sort = match details_sort_col {
                        1 => ThisPcSortField::DateModified,
                        2 | 3 => ThisPcSortField::Type,
                        4 => ThisPcSortField::Size,
                        5 => ThisPcSortField::Duration,
                        6 => ThisPcSortField::Quality,
                        _ => ThisPcSortField::Name,
                    };
                    ui.add_space(4.0);
                        crate::ui_helpers::slim_vscroll(ui, "pc_detail_rows", |ui| {
                            ui.spacing_mut().item_spacing.y = 1.0;
                            let w = state.this_pc_col_widths;


                            if state.selected_folder.is_none() && crate::video_grid::add_folder_row(ui, total_table_w, &self.tokens) {
                                action = ShellAction::AddFolderPicker;
                            }
                            for fc in folder_cards.iter() {
                                let f_name = &fc.name;
                                let f_path = &fc.path;
                                let kids = &fc.kids;
                                let bytes = &fc.bytes;
                                let (rr, resp) = ui.allocate_exact_size(vec2(total_table_w, 32.0), Sense::click());
                                crate::pc_selection::target(ui, &resp, f_path, self.tokens.accent, &mut action);
                                if !ui.is_rect_visible(rr) {
                                    continue;
                                }
                                if resp.hovered() {
                                    ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                                    ui.painter().rect_filled(rr.shrink2(vec2(0.0, 2.0)), CornerRadius::same(8), self.tokens.hover_fill);
                                }
                                let mut rx = rr.left();
                                crate::video_grid::folder_icon(ui, Rect::from_center_size(Pos2::new(rx + 15.0, rr.center().y), vec2(15.0, 15.0)));
                                let name_txt = crate::ui_helpers::truncate_text_exact(
                                    ui.painter(),
                                    f_name,
                                    FontId::proportional(13.0),
                                    (w[0] - 40.0).max(20.0),
                                );
                                ui.painter().text(
                                    Pos2::new(rx + 32.0, rr.center().y),
                                    Align2::LEFT_CENTER,
                                    name_txt,
                                    FontId::proportional(13.0),
                                    if resp.hovered() { self.tokens.accent } else { self.tokens.text_primary },
                                );
                                rx += w[0];
                                let metadata = state.video_metadata.read();
                                let date_s = kids.iter().filter_map(|m| metadata.get(&m.file_path)?.modified)
                                    .max().map(|d| d.format("%d %b %Y %H:%M").to_string()).unwrap_or_else(|| "—".into());
                                drop(metadata);
                                let sz_s = format_file_size(*bytes);
                                let cnt_s = format!("{} items", kids.len());
                                for (ci, val) in [date_s.as_str(), "File folder", "-", sz_s.as_str(), cnt_s.as_str(), "-"].iter().enumerate() {
                                    ui.painter().text(
                                        Pos2::new(rx + 9.0, rr.center().y),
                                        Align2::LEFT_CENTER,
                                        *val,
                                        FontId::proportional(12.0),
                                        self.tokens.text_secondary,
                                    );
                                    rx += w[ci + 1];
                                }
                                if resp.secondary_clicked() {
                                    if let Some(pos) = resp.interact_pointer_pos() {
                                        state.context_menu = Some(crate::shell_state::FolderContextMenu {
                                            path: f_path.clone(),
                                            position: pos,
                                            is_root: fc.is_root,
                                        });
                                    }
                                }
                                if resp.clicked() {
                                    state.navigate_this_pc(Some(f_path.clone()));
                                    ui.ctx().data_mut(|d| {
                                        d.insert_temp(egui::Id::new("valor_this_pc_main_view"), false);
                                    });
                                    action = ShellAction::SelectFolder(f_path.clone());
                                }

                            }

                            for item in visible_videos.iter() {
                                let (rr, resp) = ui.allocate_exact_size(vec2(total_table_w, 32.0), Sense::click_and_drag());
                                if !ui.is_rect_visible(rr) {
                                    continue;
                                }
                                if resp.hovered() {
                                    ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                                    ui.painter().rect_filled(rr.shrink2(vec2(0.0, 2.0)), CornerRadius::same(8), self.tokens.hover_fill);
                                }
                                let mut rx = rr.left();
                                let ext = std::path::Path::new(&item.file_path)
                                    .extension()
                                    .and_then(|e| e.to_str())
                                    .map(|e| e.to_ascii_uppercase())
                                    .unwrap_or_else(|| "VIDEO".into());
                                let qual = format_resolution(item.width, item.height);
                                let qual_col = match item.height.unwrap_or(0) {
                                    h if h >= 2160 => Color32::from_rgb(251, 191, 36),
                                    h if h >= 1080 => self.tokens.text_secondary,
                                    h if h >= 720 => Color32::from_rgb(45, 212, 191),
                                    _ => self.tokens.text_secondary,
                                };
                                let icon_name = if item.season_number.is_some() || item.episode_number.is_some() { "tv" } else { "film" };
                                self.icons.paint_icon(
                                    ui,
                                    icon_name,
                                    Rect::from_center_size(Pos2::new(rx + 15.0, rr.center().y), vec2(14.0, 14.0)),
                                    self.tokens.accent,
                                );
                                let ep_suffix = match (item.season_number, item.episode_number) {
                                    (Some(s), Some(e)) => format!(" · S{s:02}E{e:02}"),
                                    (None, Some(e)) => format!(" · E{e:02}"),
                                    _ => String::new(),
                                };
                                let year_suffix = state
                                    .all_remote_items
                                    .iter()
                                    .find(|r| {
                                        r.stream_url == item.file_path
                                            || (!item.fingerprint.is_empty() && r.fingerprint == item.fingerprint)
                                    })
                                    .and_then(|r| r.year)
                                    .map(|y| format!(" ({y})"))
                                    .unwrap_or_default();
                                let full_name = format!("{}{ep_suffix}{year_suffix}", item.title);
                                let name_txt = crate::ui_helpers::truncate_text_exact(
                                    ui.painter(),
                                    &full_name,
                                    FontId::proportional(13.0),
                                    (w[0] - 40.0).max(20.0),
                                );
                                ui.painter().text(
                                    Pos2::new(rx + 32.0, rr.center().y),
                                    Align2::LEFT_CENTER,
                                    name_txt,
                                    FontId::proportional(13.0),
                                    if resp.hovered() { self.tokens.accent } else { self.tokens.text_primary },
                                );
                                rx += w[0];
                                let date_s = state.video_metadata.read().get(&item.file_path)
                                    .and_then(|m| m.modified).map(|d| d.format("%d %b %Y %H:%M").to_string())
                                    .unwrap_or_else(|| "—".into());
                                let ext_dot = format!(".{}", ext.to_ascii_lowercase());
                                let sz_s = format_file_size(item.size_bytes);
                                let dur_s = if item.duration > 1.0 { format_gallery_duration(item.duration) } else { "-".into() };
                                let ftype = if item.series_id.is_some() || item.season_number.is_some() { "Episode" } else { "Video" };
                                let q_txt = if qual.is_empty() { "-" } else { qual };
                                let cells: [(&str, Color32); 6] = [
                                    (&date_s, self.tokens.text_secondary),
                                    (ftype, self.tokens.text_secondary),
                                    (&ext_dot, self.tokens.text_secondary),
                                    (&sz_s, self.tokens.text_secondary),
                                    (&dur_s, self.tokens.text_secondary),
                                    (q_txt, qual_col),
                                ];
                                for (ci, (val, col)) in cells.iter().enumerate() {
                                    let txt = crate::ui_helpers::truncate_text_exact(
                                        ui.painter(),
                                        val,
                                        FontId::proportional(12.0),
                                        (w[ci + 1] - 14.0).max(12.0),
                                    );
                                    ui.painter().text(
                                        Pos2::new(rx + 9.0, rr.center().y),
                                        Align2::LEFT_CENTER,
                                        txt,
                                        FontId::proportional(12.0),
                                        *col,
                                    );
                                    rx += w[ci + 1];
                                }
                                crate::media_pages::attach_file_menu(
                                    &resp,
                                    &item.file_path,
                                    &item.fingerprint,
                                    &mut state.selected_media_info,
                                    &mut action,
                                    true,
                                );
                                let handled = crate::pc_selection::interact(ui, &resp, state, &item.id, &item.file_path, self.tokens.accent);
                                if resp.clicked() && !handled {
                                    action = ShellAction::PlayMedia(PathBuf::from(&item.file_path));
                                }

                            }
                        });
                    });
                    return;
                }
                crate::ui_helpers::slim_vscroll(ui, "this_pc_redesign_scroll", |ui| {
                    egui::Frame::new()
                        .inner_margin(egui::Margin {
                            left: 0,
                            right: 16,
                            top: 0,
                            bottom: 12,
                        })
                        .show(ui, |ui| {

                if state.this_pc_view == crate::shell_state::ThisPcViewMode::Columns {
                    ui.add_space(12.0);
                    ui.spacing_mut().item_spacing = vec2(4., 0.);
                    let avail_w = ui.available_width();
                    let left_w = (avail_w * 0.25).clamp(150.0, 240.0);
                    let split = ui.cursor().min.x + left_w;
                    ui.painter().vline(split, ui.clip_rect().y_range(), Stroke::new(1., self.tokens.divider));
                    let right_w = (avail_w - left_w - 16.0).max(120.0);
                    ui.horizontal_top(|ui| {
                        ui.allocate_ui_with_layout(vec2(left_w, 420.0), Layout::top_down(Align::Min), |ui| {
                            egui::Frame::new()
                                .inner_margin(8.0)
                                .show(ui, |ui| {
                                    if state.selected_folder.is_none() && crate::video_grid::add_folder_row(ui, left_w - 20., &self.tokens) {
                                        action = ShellAction::AddFolderPicker;
                                    }
                                    for fc in folder_cards.iter() {
                                        let f_name = &fc.name;
                                        let f_path = &fc.path;
                                        let is_sel = state.this_pc_column_selected.as_ref() == Some(f_path);
                                        let (rr, resp) = ui.allocate_exact_size(vec2(left_w - 20.0, 32.0), Sense::click());
                                        crate::pc_selection::target(ui, &resp, f_path, self.tokens.accent, &mut action);
                                        if resp.hovered() {
                                            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                                        }
                                        if is_sel || resp.hovered() {
                                            ui.painter().rect_filled(
                                                rr,
                                                CornerRadius::same(6),
                                                if is_sel { self.tokens.selected_fill } else { self.tokens.hover_fill },
                                            );
                                        }
                                        crate::video_grid::folder_icon(ui, Rect::from_center_size(Pos2::new(rr.left() + 14.0, rr.center().y), vec2(15.0, 15.0)));
                                        let txt = crate::ui_helpers::truncate_text_exact(
                                            ui.painter(),
                                            f_name,
                                            FontId::proportional(13.0),
                                            (rr.width() - 48.0).max(24.0),
                                        );
                                        ui.painter().text(
                                            Pos2::new(rr.left() + 30.0, rr.center().y),
                                            Align2::LEFT_CENTER,
                                            txt,
                                            FontId::proportional(13.0),
                                            self.tokens.text_primary,
                                        );
                                        ui.painter().text(
                                            Pos2::new(rr.right() - 10.0, rr.center().y),
                                            Align2::RIGHT_CENTER,
                                            "›",
                                            FontId::proportional(14.0),
                                            self.tokens.text_secondary,
                                        );
                                        if resp.secondary_clicked() {
                                            if let Some(pos) = resp.interact_pointer_pos() {
                                                state.context_menu = Some(crate::shell_state::FolderContextMenu {
                                                    path: f_path.clone(),
                                                    position: pos,
                                                    is_root: fc.is_root,
                                                });
                                            }
                                        }
                                        if resp.double_clicked() {
                                            state.navigate_this_pc(Some(f_path.clone()));
                                            ui.ctx().data_mut(|d| {
                                                d.insert_temp(egui::Id::new("valor_this_pc_main_view"), false);
                                            });
                                            action = ShellAction::SelectFolder(f_path.clone());
                                        } else if resp.clicked() {
                                            state.this_pc_column_selected = Some(f_path.clone());
                                        }
                                    }
                                    if folder_cards.is_empty() && state.selected_folder.is_some() {
                                        ui.label(egui::RichText::new("No subfolders").size(12.5).color(self.tokens.text_secondary));
                                    }
                                });
                        });
                        ui.add_space(6.0);
                        ui.allocate_ui_with_layout(vec2(right_w, 420.0), Layout::top_down(Align::Min), |ui| {
                            let col_videos: Vec<&MediaItem> = if let Some(ref sel) = state.this_pc_column_selected {
                                folder_cards
                                    .iter()
                                    .find(|fc| &fc.path == sel)
                                    .map(|fc| fc.kids.iter().collect())
                                    .unwrap_or_else(|| visible_videos.iter().collect())
                            } else {
                                visible_videos.iter().collect()
                            };
                            egui::Frame::new()
                                .inner_margin(8.0)
                                .show(ui, |ui| {
                                    for item in &col_videos {
                                        let (rr, resp) = ui.allocate_exact_size(vec2(right_w - 20.0, 32.0), Sense::click_and_drag());
                                        if resp.hovered() {
                                            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                                            ui.painter().rect_filled(rr, CornerRadius::same(6), self.tokens.hover_fill);
                                        }
                                        let icon_name = if item.season_number.is_some() || item.episode_number.is_some() { "tv" } else { "film" };
                                        self.icons.paint_icon(
                                            ui,
                                            icon_name,
                                            Rect::from_center_size(Pos2::new(rr.left() + 14.0, rr.center().y), vec2(14.0, 14.0)),
                                            self.tokens.accent,
                                        );
                                        let txt = crate::ui_helpers::truncate_text_exact(
                                            ui.painter(),
                                            &item.title,
                                            FontId::proportional(13.0),
                                            (rr.width() - 40.0).max(24.0),
                                        );
                                        ui.painter().text(
                                            Pos2::new(rr.left() + 30.0, rr.center().y),
                                            Align2::LEFT_CENTER,
                                            txt,
                                            FontId::proportional(13.0),
                                            if resp.hovered() { self.tokens.accent } else { self.tokens.text_primary },
                                        );
                                        crate::media_pages::attach_file_menu(
                                            &resp,
                                            &item.file_path,
                                            &item.fingerprint,
                                            &mut state.selected_media_info,
                                            &mut action,
                                            true,
                                        );
                                        let handled = crate::pc_selection::interact(ui, &resp, state, &item.id, &item.file_path, self.tokens.accent);
                                        if resp.clicked() && !handled {
                                            action = ShellAction::PlayMedia(PathBuf::from(&item.file_path));
                                        }
                                    }
                                    if col_videos.is_empty() {
                                        ui.label(egui::RichText::new("No videos in this view").size(12.5).color(self.tokens.text_secondary));
                                    }
                                });
                        });
                    });
                    return;
                }

                let large = state.this_pc_view == crate::shell_state::ThisPcViewMode::Tiles;
                let width = ui.available_width();
                let target = if large { 230. } else { 158. };
                let (cols, cell, h) = crate::video_grid::pc_grid(width, target);
                let icon = h * 0.63;
                let offset = usize::from(state.selected_folder.is_none());
                let count = folder_cards.len() + offset;
                for start in (0..count).step_by(cols) {
                    let (_, strip) = ui.allocate_space(vec2(width, h + 54.));
                    if !ui.is_rect_visible(strip) { continue; }
                    for col in 0..cols.min(count - start) {
                        let r = Rect::from_min_size(strip.min + vec2(col as f32 * (cell + 8.), 0.), vec2(cell, h + 46.));
                        let face = Rect::from_min_size(r.min, vec2(cell, h));
                        ui.painter().rect_filled(face, 8, self.tokens.card_fill);
                        let Some(index) = (start + col).checked_sub(offset) else {
                            let resp = ui.interact(r, ui.scope_id().with("pc_add_folder"), Sense::click())
                                .on_hover_cursor(CursorIcon::PointingHand)
                                .on_hover_text("Add a folder to the library");
                            if resp.hovered() || resp.has_focus() {
                                ui.painter().rect_filled(r, 7, self.tokens.hover_fill);
                            }
                            crate::video_grid::add_folder_icon(ui, Rect::from_center_size(face.center(), vec2(icon, icon)));
                            ui.painter().text(Pos2::new(r.left()+3., face.bottom()+7.), Align2::LEFT_TOP,
                                "Add folder", FontId::proportional(13.), self.tokens.text_primary);
                            if resp.clicked() { action = ShellAction::AddFolderPicker; }
                            continue;
                        };
                        let folder = &folder_cards[index];
                        let resp = ui.interact(r, ui.scope_id().with(("pc_folder", &folder.path)), Sense::click())
                            .on_hover_text(format!("{}\n{} videos · {}", folder.name, folder.kids.len(), format_file_size(folder.bytes)));
                        crate::pc_selection::target(ui, &resp, &folder.path, self.tokens.accent, &mut action);
                        if resp.hovered() || resp.has_focus() {
                            ui.painter().rect_filled(r, CornerRadius::same(7), self.tokens.hover_fill);
                            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                        }
                        crate::video_grid::folder_icon(ui, Rect::from_center_size(
                                face.center(), vec2(icon, icon)));
                            let label = crate::ui_helpers::truncate_text_exact(ui.painter(), &folder.name, FontId::proportional(13.), r.width()-8.);
                            ui.painter().text(Pos2::new(r.left()+3., face.bottom()+7.), Align2::LEFT_TOP,
                                label, FontId::proportional(13.), self.tokens.text_primary);
                            ui.painter().text(Pos2::new(r.left()+3., face.bottom()+27.), Align2::LEFT_TOP,
                                format!("{} videos · {}", folder.kids.len(),format_file_size(folder.bytes)),FontId::proportional(11.),self.tokens.text_secondary);
                        if resp.secondary_clicked() {
                            state.context_menu = Some(crate::shell_state::FolderContextMenu {
                                path: folder.path.clone(), position: resp.interact_pointer_pos().unwrap_or(r.center()), is_root: folder.is_root,
                            });
                        } else if resp.clicked() {
                            state.navigate_this_pc(Some(folder.path.clone()));
                            ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new("valor_this_pc_main_view"), false));
                            action = ShellAction::SelectFolder(folder.path.clone());
                        }
                    }
                }
                crate::video_grid::show(ui, &visible_videos.iter().collect::<Vec<_>>(), width,
                    if large { 230. } else { 158. }, state, self.tokens, textures, &mut action, Some(positions), "this_pc");
                });
            });
                    },
                );

        // Permanent explorer status bar: item counts, total size and the
        // current selection, always visible at the bottom of the page.
        crate::pc_selection::explorer_drop(ui, state, &mut action);
        if crate::pc_selection::footer(ui, state, &mut action) {
            return action;
        }
        self.render_this_pc_status_bar(
            ui,
            state,
            folder_cards.len(),
            visible_videos.len(),
            total_bytes,
            &visible_videos[..],
        );

        action
    }

    /// Always-on footer for the This PC explorer: folder/video counts,
    /// total size and the current selection summary. Pinned at the
    /// bottom of the page, outside the scrolling list.
    fn render_this_pc_status_bar(
        &self,
        ui: &mut Ui,
        state: &mut ShellState,
        folder_count: usize,
        video_count: usize,
        total_bytes: u64,
        videos: &[MediaItem],
    ) {
        let (bar_rect, _) = ui.allocate_exact_size(
            vec2(ui.available_width(), 30.0),
            Sense::hover(),
        );
        ui.painter().rect_filled(
            bar_rect,
            CornerRadius::ZERO,
            self.tokens.chrome_bg,
        );
        ui.painter().hline(
            bar_rect.x_range(),
            bar_rect.top(),
            Stroke::new(1.0, self.tokens.divider),
        );

        if bar_rect.width() > 360. && crate::pc_selection::files(state).iter().any(|v| std::path::Path::new(&v.file_path).is_absolute()) {
            let button = Rect::from_center_size(
                Pos2::new(bar_rect.right() - 46., bar_rect.center().y), vec2(76., 24.));
            if ui.place(button, egui::Button::new("Select")).clicked() {
                state.select_mode = true;
                state.pc_anchor = None;
            }
        }
        let mut parts: Vec<String> = Vec::new();
        parts.push(format!(
            "{} folder{}",
            folder_count,
            if folder_count == 1 { "" } else { "s" }
        ));
        parts.push(format!(
            "{} video{}",
            video_count,
            if video_count == 1 { "" } else { "s" }
        ));
        let total = format_file_size(total_bytes);
        if !total.is_empty() {
            parts.push(total);
        }
        let sel_cnt = state.selected_media.len();
        if sel_cnt > 0 {
            let sel_bytes: u64 = videos
                .iter()
                .filter(|v| state.selected_media.contains(&v.id))
                .map(|v| v.size_bytes)
                .sum();
            parts.push(format!(
                "{} selected · {}",
                sel_cnt,
                format_file_size(sel_bytes)
            ));
        }
        ui.painter().text(
            Pos2::new(bar_rect.left() + 14.0, bar_rect.center().y),
            Align2::LEFT_CENTER,
            parts.join("   ·   "),
            FontId::proportional(12.0),
            self.tokens.text_secondary,
        );
    }

    fn empty_library(&self, ui:&mut Ui, center:Pos2, no_roots:bool) -> ShellAction {
        self.icons.paint_icon(ui,"folder-plus",Rect::from_center_size(center-vec2(0.,76.),vec2(42.,42.)),self.tokens.accent);
        ui.painter().text(center-vec2(0.,26.),Align2::CENTER_CENTER,"Your library has no videos yet",FontId::proportional(20.),self.tokens.text_primary);
        ui.painter().text(center+vec2(0.,4.),Align2::CENTER_CENTER,
            if no_roots {"Add a folder to start building your library."} else {"Scan your folders to find new videos."},
            FontId::proportional(14.),self.tokens.text_secondary);
        let mut action=ShellAction::None;
        for (offset,label,fill,ink,cmd) in [
            (-70.,"Add folder",self.tokens.accent,self.tokens.text_on_accent,ShellAction::AddFolderPicker),
            (70.,"Folder Scans",self.tokens.field_fill,self.tokens.text_primary,ShellAction::SelectNav(NavItem::Scans))] {
            let rect=Rect::from_center_size(center+vec2(offset,54.),vec2(128.,38.));
            if ui.place(rect,egui::Button::new(egui::RichText::new(label).color(ink)).min_size(rect.size()).fill(fill).corner_radius(9)).clicked(){action=cmd;}
        }
        action
    }

    #[allow(clippy::too_many_arguments)]
    fn render_home_page(
        &self,
        ui: &mut Ui,
        content_pad_x: f32,
        state: &mut ShellState,
        items: &[MediaItem],
        history: &[HistoryEntry],
        positions: &std::collections::HashMap<String, valor_core::models::PlaybackPosition>,
        textures: &mut crate::texture_cache::LruTextureCache,
        mut hero: Option<&mut dyn crate::hero_preview::HeroPreviewSource>,
    ) -> ShellAction {
        let mut action = ShellAction::None;
        let netflix = state.settings.skin_id.eq_ignore_ascii_case("netflix");
        let orange_play = Color32::from_rgb(0xE8, 0x87, 0x3A);
        let purple = self.tokens.accent;

        state.ensure_library_models(items, positions);
        if state.selected_nav == NavItem::Library
            && state.library_subview == crate::shell_state::LibrarySubView::Category
            && state.selected_series.is_none()
            && state.selected_folder.is_none()
        {
            state.apply_default_library_tab();
        }
        let (active_items_arc, series_cards_arc): (
            std::sync::Arc<Vec<MediaItem>>,
            std::sync::Arc<Vec<crate::view_models::SeriesCardViewModel>>,
        ) = (
            std::sync::Arc::clone(&state.library_cache.active_items),
            std::sync::Arc::clone(&state.library_cache.series),
        );
        let active_items: &[MediaItem] = &active_items_arc;
        let series_cards: &[crate::view_models::SeriesCardViewModel] = &series_cards_arc;

        enum HomeContinueCard {
            Movie {
                item: MediaItem,
                pos_secs: f64,
                dur_secs: f64,
                last_played: chrono::DateTime<chrono::Utc>,
            },
            Series {
                card: crate::view_models::SeriesCardViewModel,
                active_ep: MediaItem,
                pos_secs: f64,
                ep_dur: f64,
                last_played: chrono::DateTime<chrono::Utc>,
            },
        }

        impl HomeContinueCard {
            fn last_played(&self) -> chrono::DateTime<chrono::Utc> {
                match self {
                    Self::Movie { last_played, .. } | Self::Series { last_played, .. } => *last_played,
                }
            }
            fn resume_target(&self) -> (PathBuf, f64, String) {
                match self {
                    Self::Movie { item, pos_secs, .. } => {
                        let title = if !item.title.trim().is_empty() {
                            item.title.clone()
                        } else {
                            std::path::Path::new(&item.file_path)
                                .file_stem()
                                .map(|s| s.to_string_lossy().to_string())
                                .unwrap_or_else(|| "Media".to_string())
                        };
                        (PathBuf::from(&item.file_path), *pos_secs, title)
                    }
                    Self::Series {
                        card,
                        active_ep,
                        pos_secs,
                        ..
                    } => {
                        let s_num = active_ep.season_number.unwrap_or(1);
                        let e_num = active_ep.episode_number.unwrap_or(1);
                        let title = format!("{} · S{s_num:02}E{e_num:02}", card.title);
                        (PathBuf::from(&active_ep.file_path), *pos_secs, title)
                    }
                }
            }
        }

        let mut continue_items: Vec<HomeContinueCard> = Vec::new();
        for sc in series_cards.iter() {
            let mut best_ep = crate::view_models::series_play_target(&sc.episodes, positions)
                .and_then(|ep| {
                    let pos = positions.get(&ep.fingerprint)?;
                    (!pos.completed && pos.position_secs > 0.).then(|| (
                        ep.clone(), pos.position_secs, ep.duration.max(pos.duration_secs).max(1.), pos.updated_at
                    ))
                });
            // A history-only entry can fill a missing position, but must not
            // resurrect an episode that has since been completed or reset.
            for ep in sc.episodes.iter().filter(|ep| !ep.is_missing && !positions.contains_key(&ep.fingerprint)) {
                for entry in history {
                    if entry.progress_ratio > 0.01
                        && entry.progress_ratio < 0.96
                        && !entry.current_item_fingerprint.is_empty()
                        && entry.current_item_fingerprint == ep.fingerprint
                        && sc.last_watched_at.is_none_or(|last| entry.last_played_at > last)
                    {
                        let dur = ep.duration.max(entry.duration_secs).max(1.0);
                        let pos_secs = if entry.position_secs > 5.0 {
                            entry.position_secs
                        } else {
                            dur * entry.progress_ratio
                        };
                        if best_ep.as_ref().is_none_or(|b| entry.last_played_at > b.3) {
                            best_ep = Some((ep.clone(), pos_secs, dur, entry.last_played_at));
                        }
                    }
                }
            }
            if let Some((active_ep, pos_secs, ep_dur, last_played)) = best_ep {
                continue_items.push(HomeContinueCard::Series {
                    card: sc.clone(),
                    active_ep,
                    pos_secs,
                    ep_dur,
                    last_played,
                });
            }
        }

        let mut seen_cw_fp: std::collections::HashSet<String> = std::collections::HashSet::new();
        for item in active_items.iter() {
            if crate::video_grid::local_clip(item, state) || crate::view_models::classify_media_item(item) == crate::view_models::MediaCategory::Series {
                continue;
            }
            if let Some(pos) = positions.get(&item.fingerprint) {
                let dur = item.duration.max(pos.duration_secs);
                if !pos.completed && pos.position_secs > 5.0 && (dur <= 0.0 || pos.position_secs / dur < 0.96) {
                    if seen_cw_fp.insert(item.fingerprint.clone()) {
                        continue_items.push(HomeContinueCard::Movie {
                            item: item.clone(),
                            pos_secs: pos.position_secs,
                            dur_secs: dur.max(1.0),
                            last_played: pos.updated_at,
                        });
                    }
                }
            }
        }
        for entry in history {
            if entry.progress_ratio > 0.01 && entry.progress_ratio < 0.96 && !entry.current_item_fingerprint.is_empty() {
                if let Some(item) = active_items
                    .iter()
                    .find(|i| i.fingerprint == entry.current_item_fingerprint)
                {
                    if crate::video_grid::local_clip(item, state) || crate::view_models::classify_media_item(item) == crate::view_models::MediaCategory::Series {
                        continue;
                    }
                    if seen_cw_fp.insert(item.fingerprint.clone()) {
                        let dur = item.duration.max(entry.duration_secs).max(1.0);
                        let pos_secs = if entry.position_secs > 5.0 {
                            entry.position_secs
                        } else {
                            dur * entry.progress_ratio
                        };
                        continue_items.push(HomeContinueCard::Movie {
                            item: item.clone(),
                            pos_secs,
                            dur_secs: dur,
                            last_played: entry.last_played_at,
                        });
                    }
                }
            }
        }
        for (url, item) in &state.network_tiles {
            if crate::view_models::classify_media_item_with_overrides(item, &state.tmdb_overrides) == crate::view_models::MediaCategory::Series {
                continue;
            }
            let Some(pos) = positions.get(url) else { continue };
            if !pos.completed && pos.position_secs > 0. && seen_cw_fp.insert(url.clone()) {
                continue_items.push(HomeContinueCard::Movie {
                    item: item.clone(), pos_secs: pos.position_secs,
                    dur_secs: pos.duration_secs.max(pos.position_secs), last_played: pos.updated_at,
                });
            }
        }
        continue_items.sort_by(|a, b| b.last_played().cmp(&a.last_played()));

        let display_name_for_item = |item: &MediaItem| -> String {
            if let Some(sc) = series_cards
                .iter()
                .find(|sc| sc.episodes.iter().any(|ep| ep.fingerprint == item.fingerprint))
            {
                let s_num = item.season_number.unwrap_or(1);
                let e_num = item.episode_number.unwrap_or(1);
                return format!("{} · S{s_num:02}E{e_num:02}", sc.title);
            }
            if !item.title.trim().is_empty() {
                return item.title.clone();
            }
            std::path::Path::new(&item.file_path)
                .file_stem()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_else(|| "Media".to_string())
        };

        let resume_target: Option<(PathBuf, f64, String)> = continue_items
            .first()
            .map(HomeContinueCard::resume_target)
            .or_else(|| {
                history.iter().find_map(|entry| {
                    active_items
                        .iter()
                        .find(|i| !entry.current_item_fingerprint.is_empty() && i.fingerprint == entry.current_item_fingerprint && !crate::video_grid::local_clip(i, state))
                        .map(|i| {
                            let start = positions
                                .get(&i.fingerprint)
                                .filter(|pos| !pos.completed && pos.position_secs > 5.0)
                                .map(|pos| pos.position_secs)
                                .unwrap_or(entry.position_secs.max(0.0));
                            (PathBuf::from(&i.file_path), start, display_name_for_item(i))
                        })
                })
            })
            .or_else(|| {
                active_items
                    .first()
                    .map(|i| (PathBuf::from(&i.file_path), 0.0, display_name_for_item(i)))
            });

        enum HomeRecentCard {
            Movie(MediaItem),
            Series {
                card: crate::view_models::SeriesCardViewModel,
                latest_created: chrono::DateTime<chrono::Utc>,
            },
        }
        let mut recent_items: Vec<HomeRecentCard> = Vec::new();
        for sc in series_cards.iter() {
            let latest_created = sc
                .episodes
                .iter()
                .map(|e| e.created_at)
                .max()
                .unwrap_or(sc.created_at);
            recent_items.push(HomeRecentCard::Series {
                card: sc.clone(),
                latest_created,
            });
        }
        for item in active_items.iter() {
            if crate::view_models::classify_media_item(item) != crate::view_models::MediaCategory::Series {
                recent_items.push(HomeRecentCard::Movie(item.clone()));
            }
        }
        recent_items.sort_by(|a, b| {
            let (ca, ta) = match a {
                HomeRecentCard::Movie(m) => (m.created_at, m.title.as_str()),
                HomeRecentCard::Series { latest_created, card, .. } => (*latest_created, card.title.as_str()),
            };
            let (cb, tb) = match b {
                HomeRecentCard::Movie(m) => (m.created_at, m.title.as_str()),
                HomeRecentCard::Series { latest_created, card, .. } => (*latest_created, card.title.as_str()),
            };
            cb.cmp(&ca).then_with(|| valor_core::path_utils::natural_cmp(ta, tb))
        });

        let fav_items: Vec<MediaItem> = active_items
            .iter()
            .filter(|i| !i.fingerprint.is_empty() && state.favourites.contains(&i.fingerprint))
            .cloned()
            .collect();

        let all_paths: Vec<PathBuf> = active_items.iter().map(|i| PathBuf::from(&i.file_path)).collect();

        // --- Hero (Netflix billboard) data ---------------------------------
        // The billboard and its preview always refer to the same file and position.
        let hero_card = continue_items.first();
        let hero_target = hero_card.map(HomeContinueCard::resume_target).or_else(|| {
            let item = active_items.iter().find(|item| !item.is_missing)?;
            Some((PathBuf::from(&item.file_path), 0., item.title.clone()))
        });
        let hero_has_resume = hero_card.is_some();
        let hero_item: Option<MediaItem> = hero_card.map(|c| match c {
            HomeContinueCard::Movie { item, .. } => item.clone(),
            HomeContinueCard::Series { active_ep, .. } => active_ep.clone(),
        }).or_else(|| active_items.iter().find(|item| !item.is_missing).cloned());
        let hero_series_key: Option<String> = match hero_card {
            Some(HomeContinueCard::Series { card, .. }) => Some(card.series_key.clone()),
            _ => hero_item.as_ref().and_then(|item| {
                series_cards
                    .iter()
                    .find(|sc| sc.episodes.iter().any(|e| e.fingerprint == item.fingerprint))
                    .map(|sc| sc.series_key.clone())
                    .or_else(|| item.series_id.as_ref().map(|s| s.to_lowercase().trim().to_string()))
                    .or_else(|| {
                        let k = crate::view_models::normalize_series_key(&item.title, &item.file_path);
                        state.tmdb_info_for(&k).map(|_| k)
                    })
            }),
        };
        let hero_left_secs: f64 = match hero_card {
            Some(HomeContinueCard::Movie { pos_secs, dur_secs, .. }) => (*dur_secs - *pos_secs).max(0.0),
            Some(HomeContinueCard::Series { pos_secs, ep_dur, .. }) => (*ep_dur - *pos_secs).max(0.0),
            None => 0.0,
        };
        let hero_is_favourite: bool = hero_item
            .as_ref()
            .is_some_and(|i| !i.fingerprint.is_empty() && state.favourites.contains(&i.fingerprint));

        let open_series_page = |ui: &mut Ui, state: &mut ShellState, series_key: String| {
            state.selected_nav = NavItem::Library;
            state.library_subview = crate::shell_state::LibrarySubView::Category;
            state.library_tab = crate::view_models::LibraryTab::Series;
            state.selected_folder = None;
            state.selected_series = Some(series_key);
            ui.ctx()
                .data_mut(|d| d.insert_temp(egui::Id::new("valor_this_pc_main_view"), false));
        };

        let open_favourites = |ui: &mut Ui, state: &mut ShellState| {
            state.selected_nav = NavItem::Library;
            state.library_subview = crate::shell_state::LibrarySubView::Favourites;
            state.selected_folder = None;
            state.selected_series = None;
            ui.ctx()
                .data_mut(|d| d.insert_temp(egui::Id::new("valor_this_pc_main_view"), false));
        };

        let open_all_library = |ui: &mut Ui, state: &mut ShellState| {
            state.selected_nav = NavItem::Library;
            state.library_subview = crate::shell_state::LibrarySubView::Category;
            state.selected_folder = None;
            ui.ctx()
                .data_mut(|d| d.insert_temp(egui::Id::new("valor_this_pc_main_view"), false));
        };

        if continue_items.is_empty() && recent_items.is_empty() && fav_items.is_empty() && active_items.is_empty() {
            let center=ui.max_rect().center()-vec2(content_pad_x*0.5,0.);
            return self.empty_library(ui,center,state.root_folders.is_empty());
        }

        crate::ui_helpers::slim_vscroll(ui, "home_dashboard_scroll", |ui| {
            egui::Frame::new()
                .inner_margin(egui::Margin {
                    left: 0,
                    right: if netflix {12} else {content_pad_x as i8},
                    top: if netflix {0} else {12},
                    bottom: 24,
                })
                .show(ui, |ui| {
                    let avail_w = ui.available_width().max(280.0);

                    // ================= Netflix-style hero billboard =================
                    if netflix {
                        let feature = hero_item.as_ref();
                        if let Some(item) = feature {
                            let series = series_cards.iter().find(|s| s.episodes.iter().any(|e| e.fingerprint == item.fingerprint));
                            let title = series.map_or(item.title.as_str(), |s| s.title.as_str());
                            let start = hero_card.map(|c| c.resume_target().1).unwrap_or_default();
                            if crate::showcase::feature(ui,state,textures,item,series.map(|s|s.series_key.as_str()),title,start,true,hero.take()) {
                                action = ShellAction::PlayMediaFromMiniBar {path:item.file_path.clone().into(),start_secs:start,audio_only:false};
                            }
                        }
                    } else {
                        let hero_rect = crate::hero_preview::billboard(ui, avail_w);
                        let hero_resp = ui.interact(hero_rect, ui.id().with("home_billboard"), Sense::click());
                        if hero_resp.hovered() {
                            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                        }
                        let hero_rad = CornerRadius::same(14);
                        let prev_clip = ui.clip_rect();
                        ui.set_clip_rect(hero_rect.intersect(prev_clip));

                        // 1) Poster underlay (permanent fallback for remote
                        //    items / when no preview source is wired).
                        let mut painted_poster = false;
                        if let Some(item) = &hero_item {
                            let poster_tex: Option<egui::TextureHandle> = (|| {
                                if let Some(sk) = &hero_series_key {
                                    if let Some(p) = state
                                        .tmdb_info_for(sk)
                                        .and_then(|i| i.backdrop_path.as_ref())
                                        .filter(|p| p.is_file())
                                    {
                                        let key = format!("series_backdrop_{sk}");
                                        if let Some(t) = textures.get_or_request(ui.ctx(), &key, Some(p)) {
                                            return Some(t.clone());
                                        }
                                    }
                                }
                                if let Some(path) = state.tmdb_library_details.get(&item.fingerprint).and_then(|i| i.backdrop_path.as_ref()) {
                                    if let Some(t) = textures.get_or_request(ui.ctx(), &path.to_string_lossy(), Some(path)) {
                                        return Some(t.clone());
                                    }
                                }
                                if let Some(p) = crate::media_pages::thumbnail_path(&item.fingerprint) {
                                    if let Some(t) = textures.get_or_request(ui.ctx(), &item.fingerprint, Some(&p)) {
                                        return Some(t.clone());
                                    }
                                }
                                None
                            })();
                            if let Some(tex) = poster_tex {
                                crate::design_tokens::paint_cover_image(ui, &tex, hero_rect, hero_rad);
                                painted_poster = true;
                            }
                        }
                        if !painted_poster {
                            ui.painter().rect_filled(hero_rect, hero_rad, self.tokens.chrome_bg);
                            let label = if hero_has_resume { "▶" } else { "⇄" };
                            ui.painter().text(
                                hero_rect.center(),
                                Align2::CENTER_CENTER,
                                label,
                                FontId::proportional(44.0),
                                self.tokens.text_tertiary,
                            );
                        }

                        // 2) Preview behind the controls once the visibility delay elapses.
                        let mut preview_visible = false;
                        if let (Some(src), Some((path, start, _))) = (hero.take(), &hero_target) {
                            if let Some(shape) = src.preview(ui, hero_rect, path, *start) {
                                preview_visible = state.hero_preview_playing && src.ready_for(path);
                                ui.painter().add(shape);
                            }
                        }

                        // Match the gradient to the rounded preview surface.
                        for (horizontal, alpha) in [(true, 184.), (false, 196.)] {
                            crate::hero_preview::scrim(ui, hero_rect, 14., horizontal, alpha);
                        }
                        ui.painter().rect_stroke(
                            hero_rect,
                            hero_rad,
                            Stroke::new(1.5, Color32::from_black_alpha(155)),
                            StrokeKind::Inside,
                        );
                        ui.set_clip_rect(prev_clip);

                        // 4) Bottom-left copy + actions.
                        let pad = 26.0_f32;
                        let text_max_w = (hero_rect.width() - pad * 2.0 - 190.0).max(180.0);
                        let eyebrow = if hero_has_resume {
                            "CONTINUE WATCHING"
                        } else if active_items.is_empty() {
                            "YOUR LIBRARY"
                        } else {
                            "SHUFFLE SOMETHING"
                        };
                        let hero_title = hero_target
                            .as_ref()
                            .map(|(_, _, n)| n.clone())
                            .unwrap_or_else(|| {
                                if active_items.is_empty() {
                                    "Nothing here yet".to_string()
                                } else {
                                    "Surprise me".to_string()
                                }
                            });
                        let meta_line: String = {
                            let mut parts: Vec<String> = Vec::new();
                            if let Some(item) = &hero_item {
                                let res = format_resolution(item.width, item.height);
                                if !res.is_empty() { parts.push(res.to_string()); }
                                if item.is_hdr { parts.push("HDR".to_string()); }
                                if let Some(codec) = &item.video_codec {
                                    if !codec.is_empty() { parts.push(codec.to_uppercase()); }
                                }
                                if hero_has_resume && hero_left_secs > 0.0 {
                                    parts.push(format!(
                                        "{} left",
                                        crate::view_models::format_duration_compact(hero_left_secs)
                                    ));
                                }
                            }
                            if let Some(sk) = &hero_series_key {
                                if let Some(info) = state.tmdb_info_for(sk) {
                                    if info.vote_average > 0.0 {
                                        parts.push(format!("★ {:.1}", info.vote_average));
                                    }
                                    for g in info.genres.iter().take(2) {
                                        parts.push(g.clone());
                                    }
                                }
                            }
                            parts.join(" · ")
                        };
                        let overview: String = hero_series_key
                            .as_ref()
                            .and_then(|sk| state.tmdb_info_for(sk))
                            .map(|i| i.overview.clone())
                            .unwrap_or_default();

                        let title_font = FontId::proportional(34.0);
                        let title_clip = crate::ui_helpers::truncate_text_exact(
                            ui.painter(), &hero_title, title_font.clone(), text_max_w,
                        );
                        let title_h = 40.0_f32;
                        let meta_h = if meta_line.is_empty() { 0.0 } else { 22.0 };
                        let ov_h = if overview.is_empty() { 0.0 } else { 34.0 };
                        let transition = ui.ctx().animate_bool_with_time(
                            hero_resp.id.with(("preview", &hero_title)), preview_visible,
                            if state.settings_reduce_motion { 0. } else { 0.32 });
                        let block_h = 18. + title_h + meta_h + (ov_h + 66.) * (1. - transition);
                        let block_top = (hero_rect.bottom() - pad - block_h).max(hero_rect.top() + 12.0);
                        let tx = hero_rect.left() + pad;
                        let mut cy = block_top;

                        ui.painter().text(
                            Pos2::new(tx, cy + 9.0),
                            Align2::LEFT_CENTER,
                            eyebrow,
                            FontId::proportional(11.0),
                            orange_play,
                        );
                        cy += 18.0;
                        ui.painter().text(
                            Pos2::new(tx, cy + title_h * 0.5),
                            Align2::LEFT_CENTER,
                            title_clip,
                            title_font,
                            Color32::WHITE,
                        );
                        cy += title_h;
                        if !meta_line.is_empty() {
                            ui.painter().text(
                                Pos2::new(tx, cy + 11.0),
                                Align2::LEFT_CENTER,
                                crate::ui_helpers::truncate_text_exact(
                                    ui.painter(), &meta_line, FontId::proportional(12.5), text_max_w,
                                ),
                                FontId::proportional(12.5),
                                Color32::from_white_alpha(205),
                            );
                            cy += meta_h;
                        }
                        let (watch_clicked, shuffle_clicked) = if transition < 0.99 {
                            let mut fading = ui.painter().clone();
                            fading.set_opacity(1. - transition);
                            if !overview.is_empty() {
                                fading.text(
                                    Pos2::new(tx, cy + 10.0),
                                    Align2::LEFT_TOP,
                                    crate::ui_helpers::truncate_text_exact(
                                        ui.painter(), &overview, FontId::proportional(12.5), text_max_w,
                                    ),
                                    FontId::proportional(12.5),
                                    Color32::from_white_alpha(180),
                                );
                                cy += ov_h;
                            }
                            cy += 14.0;

                            // Watch / Resume (white Netflix primary) + Shuffle.
                            let btn_y = cy;
                            let resume_label = if hero_has_resume {
                                format!(
                                    "▶  Resume · {}",
                                    crate::view_models::format_duration_compact(
                                        hero_target.as_ref().map(|(_, s, _)| *s).unwrap_or(0.0)
                                    )
                                )
                            } else {
                                "▶  Play".to_string()
                            };
                            let watch_w = 190.0_f32;
                            let watch_r = Rect::from_min_size(Pos2::new(tx, btn_y), vec2(watch_w, 42.0));
                            let watch_resp = ui.interact(
                                watch_r,
                                ui.scope_id().with("home_hero_watch"),
                                Sense::click(),
                            );
                            fading.rect_filled(
                                watch_r,
                                CornerRadius::same(6),
                                if watch_resp.hovered() { Color32::from_white_alpha(210) } else { Color32::WHITE },
                            );
                            fading.text(
                                watch_r.center(),
                                Align2::CENTER_CENTER,
                                resume_label,
                                FontId::proportional(15.0),
                                Color32::BLACK,
                            );
                            if watch_resp.hovered() {
                                ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                            }

                            let shuffle_r = Rect::from_min_size(
                                Pos2::new(tx + watch_w + 10.0, btn_y),
                                vec2(150.0, 42.0),
                            );
                            let shuffle_resp = ui.interact(
                                shuffle_r,
                                ui.scope_id().with("home_hero_shuffle"),
                                Sense::click(),
                            );
                            fading.rect_filled(
                                shuffle_r,
                                CornerRadius::same(6),
                                if shuffle_resp.hovered() {
                                    Color32::from_white_alpha(70)
                                } else {
                                    Color32::from_white_alpha(45)
                                },
                            );
                            fading.text(
                                shuffle_r.center(),
                                Align2::CENTER_CENTER,
                                "⇄  Shuffle",
                                FontId::proportional(14.0),
                                Color32::WHITE,
                            );
                            if shuffle_resp.hovered() {
                                ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                            }

                            (watch_resp.clicked(), shuffle_resp.clicked())
                        } else { (false, false) };

                        let mut hero_mute_clicked = false;
                        if hero_target.is_some() {
                            let mute_r = Rect::from_center_size(
                                Pos2::new(hero_rect.right()-pad-72.,hero_rect.top()+pad+20.),vec2(40.,40.));
                            let mute_resp = ui
                                .interact(
                                    mute_r,
                                    ui.scope_id().with("home_hero_mute_toggle"),
                                    Sense::click(),
                                )
                                .on_hover_text(if state.hero_preview_muted {
                                    "Unmute preview"
                                } else {
                                    "Mute preview"
                                });
                            if mute_resp.hovered() { ui.ctx().set_cursor_icon(CursorIcon::PointingHand); }
                            crate::cnx_kit::draw_cnx_icon(
                                ui.painter(),
                                Rect::from_center_size(mute_r.center(), vec2(21.0, 21.0)),
                                if state.hero_preview_muted {
                                    crate::cnx_kit::CnxIcon::Mute
                                } else {
                                    crate::cnx_kit::CnxIcon::Volume
                                },
                                Color32::WHITE,
                                1.8,
                            );
                            hero_mute_clicked = mute_resp.clicked();
                            if hero_mute_clicked {
                                state.hero_preview_muted = !state.hero_preview_muted;
                            }
                        }


                        // Favourite heart, top-right.
                        if hero_item.is_some() {
                            let heart_r = Rect::from_center_size(
                                Pos2::new(hero_rect.right() - pad - 20.0, hero_rect.top() + pad + 20.0),
                                vec2(40.0, 40.0),
                            );
                            let heart_resp = ui.interact(
                                heart_r,
                                ui.scope_id().with("home_hero_favourite"),
                                Sense::click(),
                            );
                            ui.painter().circle_filled(heart_r.center(), 20.0, Color32::from_black_alpha(140));
                            crate::icons::paint_asset(ui.painter(), heart_r.shrink(9.),
                                crate::icons::love_icon(hero_is_favourite, heart_resp.hovered(), heart_resp.is_pointer_button_down_on()),
                                if hero_is_favourite { Color32::LIGHT_RED } else { Color32::WHITE });
                            let heart_resp = heart_resp.on_hover_text(if hero_is_favourite {
                                "Remove from favourites"
                            } else {
                                "Add to favourites"
                            });
                            if heart_resp.hovered() {
                                ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                            }
                            if heart_resp.clicked() {
                                if let Some(item) = &hero_item {
                                    action = ShellAction::ToggleFavourite(item.fingerprint.clone());
                                }
                            }
                        }

                        // Actions: Watch (exact saved position) > Shuffle >
                        // whole-hero click-through to Watch / series page.
                        if watch_clicked {
                            if let Some((path, start_secs, _)) = &hero_target {
                                action = ShellAction::PlayMediaFromMiniBar {
                                    path: path.clone(),
                                    start_secs: *start_secs,
                                    audio_only: false,
                                };
                            } else if let Some((path, start_secs, _)) = &resume_target {
                                action = ShellAction::PlayMediaFromMiniBar {
                                    path: path.clone(),
                                    start_secs: *start_secs,
                                    audio_only: false,
                                };
                            }
                        }
                        if shuffle_clicked && !all_paths.is_empty() {
                            action = ShellAction::ShufflePlay(all_paths.clone());
                        }
                        if hero_resp.clicked()
                            && !watch_clicked
                            && !shuffle_clicked
                            && !hero_mute_clicked
                        {
                            if let Some((path, start_secs, _)) = &hero_target {
                                action = ShellAction::PlayMediaFromMiniBar {
                                    path: path.clone(),
                                    start_secs: *start_secs,
                                    audio_only: false,
                                };
                            } else if let Some(sk) = &hero_series_key {
                                open_series_page(ui, state, sk.clone());
                            }
                        }
                    }
                    ui.add_space(6.0);

                    let render_section_header = |ui: &mut Ui, title: &str, link_label: &str| -> bool {
                        let mut link_clicked = false;
                        ui.add_space(10.0);
                        ui.horizontal(|ui| {
                            ui.label(
                                egui::RichText::new(title)
                                    .size(18.0)
                                    .strong()
                                    .color(self.tokens.text_primary),
                            );
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                let galley = ui.painter().layout_no_wrap(
                                    link_label.to_string(),
                                    FontId::proportional(13.0),
                                    purple,
                                );
                                let (lr, resp) = ui.allocate_exact_size(
                                    vec2(galley.size().x + 12.0, 26.0),
                                    Sense::click(),
                                );
                                if resp.hovered() {
                                    ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                                    ui.painter().rect_filled(lr, CornerRadius::same(6), self.tokens.soft_accent);
                                }
                                if resp.has_focus() {
                                    ui.painter().rect_stroke(lr, CornerRadius::same(6), Stroke::new(2.0, purple), StrokeKind::Outside);
                                }
                                ui.painter().text(
                                    lr.center(),
                                    Align2::CENTER_CENTER,
                                    link_label,
                                    FontId::proportional(13.0),
                                    purple,
                                );
                                if resp.clicked() || (resp.has_focus() && ui.input(|i| i.key_pressed(Key::Enter))) {
                                    link_clicked = true;
                                }
                            });
                        });
                        ui.add_space(10.0);
                        link_clicked
                    };

                    let card_gap = 16.0;
                    let min_card_w = 210.0;
                    let cols = (((avail_w + card_gap) / (min_card_w + card_gap)).floor() as usize).max(1);
                    let card_w = ((avail_w - (cols - 1) as f32 * card_gap) / cols as f32).clamp(190.0, 380.0);
                    let thumb_h = (card_w * 9.0 / 16.0).round();

                    if netflix {
                        use crate::showcase::{lane,Entry};
                        let start=|m:&MediaItem|positions.get(&m.fingerprint).filter(|p|!p.completed).map_or(0.,|p|p.position_secs);
                        if !continue_items.is_empty(){
                        if render_section_header(ui, "Continue watching", "See history →") {
                            state.selected_nav = NavItem::History;
                            state.selected_folder = None;
                            action = ShellAction::SelectNav(NavItem::History);
                        }
                            let entries=continue_items.iter().map(|c|match c {
                                HomeContinueCard::Series{card,active_ep,pos_secs,ep_dur,..}=>Entry(active_ep,Some(&card.series_key),&card.title,*pos_secs,*ep_dur),
                                HomeContinueCard::Movie{item,pos_secs,dur_secs,..}=>Entry(item,None,&item.title,*pos_secs,*dur_secs),
                            }).collect::<Vec<_>>();
                            lane(ui,state,textures,&mut action,"continue",&entries);
                        }
                        if !recent_items.is_empty(){
                        if render_section_header(ui, "Recently added", "All library →") {
                            open_all_library(ui, state);
                        }
                            let entries=recent_items.iter().filter_map(|c|match c {
                                HomeRecentCard::Series{card,..}=>card.next_episode_item.as_ref().or_else(||card.episodes.first()).map(|e|Entry(e,Some(&card.series_key),&card.title,start(e),e.duration)),
                                HomeRecentCard::Movie(m)=>Some(Entry(m,None,&m.title,start(m),m.duration)),
                            }).collect::<Vec<_>>();
                            lane(ui,state,textures,&mut action,"recent",&entries);
                        }
                        if !fav_items.is_empty(){
                        if render_section_header(ui, "Favourites", "View all →") {
                            open_favourites(ui, state);
                        }
                            let entries=fav_items.iter().map(|m|{
                                let series=series_cards.iter().find(|c|c.episodes.iter().any(|e|e.fingerprint==m.fingerprint));
                                Entry(m,series.map(|c|c.series_key.as_str()),series.map_or(&m.title,|c|&c.title),start(m),m.duration)
                            }).collect::<Vec<_>>();
                            lane(ui,state,textures,&mut action,"favourites",&entries);
                        }
                    }else{
                    if !continue_items.is_empty() {
                        if render_section_header(ui, "Continue watching", "See history →") {
                            state.selected_nav = NavItem::History;
                            state.selected_folder = None;
                            action = ShellAction::SelectNav(NavItem::History);
                        }
                        let cw_h = thumb_h + if netflix { 12.0 } else { 62.0 };
                        let (_, row_r) = ui.allocate_space(vec2(avail_w, cw_h));
                        for (c_idx, cw) in continue_items.iter().take(cols).enumerate() {
                            let cx = row_r.min.x + c_idx as f32 * (card_w + card_gap);
                            let card_r = Rect::from_min_size(Pos2::new(cx, row_r.min.y), vec2(card_w, cw_h));
                            let thumb_r = Rect::from_min_size(card_r.min, vec2(card_w, thumb_h));

                            let (salt_key, item_ref, card_title, ep_badge, sub_str, ratio, is_series) = match cw {
                                HomeContinueCard::Movie { item, pos_secs, dur_secs, .. } => {
                                    let secs_left = (*dur_secs - *pos_secs).max(0.0);
                                    let left_str = format!(
                                        "{} left",
                                        crate::view_models::format_duration_compact(secs_left)
                                    );
                                    let ratio = (*pos_secs / *dur_secs).clamp(0.02, 1.0) as f32;
                                    (
                                        format!("cw_m_{}", item.id),
                                        item,
                                        item.title.clone(),
                                        None,
                                        left_str,
                                        ratio,
                                        false,
                                    )
                                }
                                HomeContinueCard::Series { card, active_ep, pos_secs, ep_dur, .. } => {
                                    let s_num = active_ep.season_number.unwrap_or(1);
                                    let e_num = active_ep.episode_number.unwrap_or(1);
                                    let secs_left = (*ep_dur - *pos_secs).max(0.0);
                                    let ep_tag = format!("S{s_num:02}E{e_num:02}");
                                    let left_str = format!(
                                        "{} left · {}/{} watched",
                                        crate::view_models::format_duration_compact(secs_left),
                                        card.watched_count,
                                        card.episode_count,
                                    );
                                    (
                                        format!("cw_s_{}", card.series_key),
                                        active_ep,
                                        card.title.clone(),
                                        Some(ep_tag),
                                        left_str,
                                        card.progress.clamp(0.02, 1.0),
                                        true,
                                    )
                                }
                            };

                            let resp = ui.interact(
                                card_r,
                                ui.scope_id().with(("home_cw_card", &salt_key)),
                                Sense::click(),
                            );
                            let card_hovered = resp.hovered();
                            if resp.hovered() {
                                ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                            }
                            crate::media_pages::attach_media_context_menu(
                                &resp,
                                &item_ref.file_path,
                                &item_ref.fingerprint,
                                &mut state.selected_media_info,
                                &mut action,
                            );

                            let tile_rad = CornerRadius::same(10);
                            match cw {
                                HomeContinueCard::Series { card, active_ep, .. } => {
                                    let poster_path = state
                                        .tmdb_info_for(&card.series_key)
                                        .and_then(|i| i.poster_path.as_ref())
                                        .filter(|p| p.is_file())
                                        .cloned();
                                    let (tex_key, img_path) = if let Some(p) = poster_path {
                                        (format!("series_poster_{}", card.series_key), Some(p))
                                    } else if let Some(p) = crate::media_pages::thumbnail_path(&active_ep.fingerprint) {
                                        (active_ep.fingerprint.clone(), Some(p))
                                    } else if let Some((fp, p)) = card.episodes.iter().find_map(|e| {
                                        crate::media_pages::thumbnail_path(&e.fingerprint)
                                            .map(|p| (e.fingerprint.clone(), p))
                                    }) {
                                        (fp, Some(p))
                                    } else {
                                        (String::new(), None)
                                    };
                                    if let Some(tex) = img_path
                                        .as_ref()
                                        .and_then(|p| textures.get_or_request(ui.ctx(), &tex_key, Some(p)))
                                    {
                                        crate::design_tokens::paint_cover_image(ui, tex, thumb_r, tile_rad);
                                        ui.painter().rect_stroke(
                                            thumb_r,
                                            tile_rad,
                                            Stroke::new(1.0, if card_hovered { purple } else { self.tokens.divider }),
                                            StrokeKind::Inside,
                                        );
                                    } else {
                                        crate::media_pages::render_named_poster_card(
                                            ui,
                                            thumb_r,
                                            &card.title,
                                            None,
                                            None,
                                            false,
                                            &self.tokens,
                                        );
                                        if card_hovered {
                                            ui.painter().rect_stroke(
                                                thumb_r,
                                                tile_rad,
                                                Stroke::new(1.5, purple),
                                                StrokeKind::Inside,
                                            );
                                        }
                                    }
                                }
                                HomeContinueCard::Movie { item, .. } => {
                                    if let Some(tex) = crate::showcase::art(ui, state, textures, &item.fingerprint, None, false)
                                    {
                                        crate::design_tokens::paint_cover_image(ui, &tex, thumb_r, tile_rad);
                                    } else {
                                        ui.painter().rect_filled(thumb_r, tile_rad, self.tokens.chrome_bg);
                                        let initial = item.title.chars().next().unwrap_or('▶').to_string();
                                        ui.painter().text(
                                            thumb_r.center(),
                                            Align2::CENTER_CENTER,
                                            initial,
                                            FontId::proportional(30.0),
                                            self.tokens.text_secondary,
                                        );
                                    }
                                    ui.painter().rect_stroke(
                                        thumb_r,
                                        tile_rad,
                                        Stroke::new(1.0, if card_hovered { purple } else { self.tokens.divider }),
                                        StrokeKind::Inside,
                                    );
                                }
                            }

                            if card_hovered && state.network_tiles.contains_key(&item_ref.fingerprint) {
                                if let Some(details) = state.tmdb_library_details.get(&item_ref.fingerprint).filter(|d| !d.overview.is_empty()) {
                                    resp.clone().on_hover_text(&details.overview);
                                }
                            }
                            if resp.has_focus() {
                                ui.painter().rect_stroke(
                                    thumb_r.expand(1.5),
                                    CornerRadius::same(11),
                                    Stroke::new(2.0, purple),
                                    StrokeKind::Outside,
                                );
                            }



                            let bar_track = Rect::from_min_size(
                                Pos2::new(thumb_r.left() + 8.0, thumb_r.bottom() - 8.0),
                                vec2((thumb_r.width() - 16.0).max(10.0), 4.0),
                            );
                            ui.painter().rect_filled(bar_track, CornerRadius::same(2), Color32::from_white_alpha(70));
                            let bar_fill = Rect::from_min_size(
                                bar_track.min,
                                vec2(bar_track.width() * ratio, 4.0),
                            );
                            ui.painter().rect_filled(bar_fill, CornerRadius::same(2), orange_play);

                            let font=FontId::proportional(14.);
                            let mut title_width=card_w;
                            if let Some(tag)=ep_badge {
                                let galley=ui.painter().layout_no_wrap(tag,FontId::proportional(12.),self.tokens.accent);
                                title_width -= galley.size().x+12.;
                                ui.painter().galley(Pos2::new(card_r.right()-galley.size().x,thumb_r.bottom()+9.),galley,self.tokens.accent);
                            }
                            let title=crate::ui_helpers::truncate_text_exact(ui.painter(),&card_title,font.clone(),title_width.max(1.));
                            ui.painter().text(Pos2::new(card_r.left(), thumb_r.bottom()+8.),Align2::LEFT_TOP,title,font,
                                if card_hovered {self.tokens.accent} else {self.tokens.text_primary});
                            let sub_clip = crate::ui_helpers::truncate_text_exact(
                                ui.painter(),
                                &sub_str,
                                FontId::proportional(12.0),
                                card_w,
                            );
                            ui.painter().text(
                                Pos2::new(card_r.left(), thumb_r.bottom() + 29.0),
                                Align2::LEFT_TOP,
                                sub_clip,
                                FontId::proportional(12.0),
                                self.tokens.text_secondary,
                            );

                            if resp.clicked() || (resp.has_focus() && ui.input(|i| i.key_pressed(Key::Enter))) {
                                if is_series {
                                    if let HomeContinueCard::Series { card, .. } = cw {
                                        open_series_page(ui, state, card.series_key.clone());
                                    }
                                } else {
                                    let (path, start_secs, _) = cw.resume_target();
                                    action = ShellAction::PlayMediaFromMiniBar {
                                        path,
                                        start_secs,
                                        audio_only: false,
                                    };
                                }
                            }
                        }
                        ui.add_space(12.0);
                    }

                    if !recent_items.is_empty() {
                        if render_section_header(ui, "Recently added", "All library →") {
                            open_all_library(ui, state);
                        }
                        let card_h = thumb_h + 74.0;
                        let (_, row_r) = ui.allocate_space(vec2(avail_w, card_h));
                        for (c_idx, entry) in recent_items.iter().take(cols).enumerate() {
                            let cx = row_r.min.x + c_idx as f32 * (card_w + card_gap);
                            let card_r = Rect::from_min_size(Pos2::new(cx, row_r.min.y), vec2(card_w, card_h));
                            match entry {
                                HomeRecentCard::Series { card: sc, .. } => {
                                    let thumb_r = Rect::from_min_size(card_r.min, vec2(card_w, thumb_h));
                                    let next_ep = sc.next_episode_item.as_ref().or_else(|| sc.episodes.first());
                                    let resp = ui.interact(
                                        card_r,
                                        ui.scope_id().with(("home_recent_series", &sc.series_key)),
                                        Sense::click(),
                                    );
                                    let card_hovered = resp.hovered();
                                    if resp.hovered() {
                                        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                                    }
                                    if let Some(ep) = next_ep {
                                        crate::media_pages::attach_media_context_menu(
                                            &resp,
                                            &ep.file_path,
                                            &ep.fingerprint,
                                            &mut state.selected_media_info,
                                            &mut action,
                                        );
                                    }
                                    let tile_rad = CornerRadius::same(10);
                                    let poster_path = state
                                        .tmdb_info_for(&sc.series_key)
                                        .and_then(|i| i.poster_path.as_ref())
                                        .filter(|p| p.is_file())
                                        .cloned();
                                    let (tex_key, img_path) = if let Some(p) = poster_path {
                                        (format!("series_poster_{}", sc.series_key), Some(p))
                                    } else if let Some(ep) = next_ep {
                                        if let Some(p) = crate::media_pages::thumbnail_path(&ep.fingerprint) {
                                            (ep.fingerprint.clone(), Some(p))
                                        } else if let Some((fp, p)) = sc.episodes.iter().find_map(|e| {
                                            crate::media_pages::thumbnail_path(&e.fingerprint)
                                                .map(|p| (e.fingerprint.clone(), p))
                                        }) {
                                            (fp, Some(p))
                                        } else {
                                            (String::new(), None)
                                        }
                                    } else {
                                        (String::new(), None)
                                    };
                                    if let Some(tex) = img_path
                                        .as_ref()
                                        .and_then(|p| textures.get_or_request(ui.ctx(), &tex_key, Some(p)))
                                    {
                                        crate::design_tokens::paint_cover_image(ui, tex, thumb_r, tile_rad);
                                        ui.painter().rect_stroke(
                                            thumb_r,
                                            tile_rad,
                                            Stroke::new(1.0, if card_hovered { purple } else { self.tokens.divider }),
                                            StrokeKind::Inside,
                                        );
                                    } else {
                                        crate::media_pages::render_named_poster_card(
                                            ui,
                                            thumb_r,
                                            &sc.title,
                                            None,
                                            None,
                                            false,
                                            &self.tokens,
                                        );
                                        if card_hovered {
                                            ui.painter().rect_stroke(
                                                thumb_r,
                                                tile_rad,
                                                Stroke::new(1.5, purple),
                                                StrokeKind::Inside,
                                            );
                                        }
                                    }
                                    if resp.has_focus() {
                                        ui.painter().rect_stroke(
                                            thumb_r.expand(1.5),
                                            CornerRadius::same(11),
                                            Stroke::new(2.0, purple),
                                            StrokeKind::Outside,
                                        );
                                    }
                                    let title_str = crate::ui_helpers::truncate_text_exact(
                                        ui.painter(),
                                        &sc.title,
                                        FontId::proportional(13.5),
                                        card_w,
                                    );
                                    ui.painter().text(
                                        Pos2::new(card_r.left(), thumb_r.bottom() + 8.0),
                                        Align2::LEFT_TOP,
                                        title_str,
                                        FontId::proportional(13.5),
                                        self.tokens.text_primary,
                                    );
                                    let sub_str = format!(
                                        "{}/{} watched · {} season{} · {} eps",
                                        sc.watched_count,
                                        sc.episode_count,
                                        sc.season_count,
                                        if sc.season_count == 1 { "" } else { "s" },
                                        sc.episode_count,
                                    );
                                    ui.painter().text(
                                        Pos2::new(card_r.left(), thumb_r.bottom() + 29.0),
                                        Align2::LEFT_TOP,
                                        crate::ui_helpers::truncate_text_exact(ui.painter(), &sub_str, FontId::proportional(12.0), card_w),
                                        FontId::proportional(12.0),
                                        self.tokens.text_secondary,
                                    );
                                    if resp.clicked() || (resp.has_focus() && ui.input(|i| i.key_pressed(Key::Enter))) {
                                        open_series_page(ui, state, sc.series_key.clone());
                                    }
                                }
                                HomeRecentCard::Movie(item) => {
                                    let res = format_resolution(item.width, item.height);
                                    let size = format_file_size(item.size_bytes);
                                    let ext = std::path::Path::new(&item.file_path)
                                        .extension()
                                        .and_then(|e| e.to_str())
                                        .map(|e| e.to_uppercase())
                                        .unwrap_or_default();
                                    let meta_line = [res, ext.as_str(), size.as_str()]
                                        .into_iter()
                                        .filter(|s| !s.is_empty())
                                        .collect::<Vec<_>>()
                                        .join(" · ");
                                    let pos_entry = positions.get(&item.fingerprint).filter(|_| !crate::video_grid::local_clip(item, state));
                                    let prog = pos_entry.and_then(|p| {
                                        let d = item.duration.max(p.duration_secs).max(1.0);
                                        (!p.completed && p.position_secs > 5.0)
                                            .then_some((p.position_secs / d) as f32)
                                    });
                                    let resume_pos_secs = pos_entry.and_then(|p| {
                                        (!p.completed && p.position_secs > 5.0).then_some(p.position_secs)
                                    });
                                    let is_watched = pos_entry.is_some_and(|p| p.completed);
                                    let card = crate::media_pages::UnifiedMediaCard {
                                        id: &item.id,
                                        title: &item.title,
                                        file_path: &item.file_path,
                                        fingerprint: &item.fingerprint,
                                        meta_line: &meta_line,
                                        duration_secs: item.duration,
                                        is_hdr: item.is_hdr,
                                        episode_tag: None,
                                        progress: prog,
                                        resume_pos_secs,
                                        is_watched,
                                        tooltip: None,
                                        is_remote: crate::media_pages::card_is_remote(&item.file_path),
                                    };
                                    crate::media_pages::render_unified_media_card(
                                        ui,
                                        card_r,
                                        thumb_h,
                                        &card,
                                        state,
                                        &self.tokens,
                                        textures,
                                        &mut action,
                                        "home_recent",
                                    );
                                }
                            }
                        }
                        ui.add_space(12.0);
                    }

                    if !fav_items.is_empty() {
                        if render_section_header(ui, "Favourites", "View all →") {
                            open_favourites(ui, state);
                        }
                        let card_h = thumb_h + 74.0;
                        let (_, row_r) = ui.allocate_space(vec2(avail_w, card_h));
                        for (slot_idx, item) in fav_items.iter().take(cols).enumerate() {
                            let cx = row_r.min.x + slot_idx as f32 * (card_w + card_gap);
                            let card_r = Rect::from_min_size(Pos2::new(cx, row_r.min.y), vec2(card_w, card_h));
                            let res = format_resolution(item.width, item.height);
                            let size = format_file_size(item.size_bytes);
                            let ext = std::path::Path::new(&item.file_path)
                                .extension()
                                .and_then(|e| e.to_str())
                                .map(|e| e.to_uppercase())
                                .unwrap_or_default();
                            let meta_line = [res, ext.as_str(), size.as_str()]
                                .into_iter()
                                .filter(|s| !s.is_empty())
                                .collect::<Vec<_>>()
                                .join(" · ");
                            let ep_tag = match (item.season_number, item.episode_number) {
                                (Some(s), Some(e)) => Some(format!("S{s:02}E{e:02}")),
                                _ => None,
                            };
                            let pos_entry = positions.get(&item.fingerprint).filter(|_| !crate::video_grid::local_clip(item, state));
                            let prog = pos_entry.and_then(|p| {
                                let d = item.duration.max(p.duration_secs).max(1.0);
                                (!p.completed && p.position_secs > 5.0)
                                    .then_some((p.position_secs / d) as f32)
                            });
                            let resume_pos_secs = pos_entry.and_then(|p| {
                                (!p.completed && p.position_secs > 5.0).then_some(p.position_secs)
                            });
                            let is_watched = pos_entry.is_some_and(|p| p.completed);
                            let card = crate::media_pages::UnifiedMediaCard {
                                id: &item.id,
                                title: &item.title,
                                file_path: &item.file_path,
                                fingerprint: &item.fingerprint,
                                meta_line: &meta_line,
                                duration_secs: item.duration,
                                is_hdr: item.is_hdr,
                                episode_tag: ep_tag,
                                progress: prog,
                                resume_pos_secs,
                                is_watched,
                                tooltip: None,
                                is_remote: crate::media_pages::card_is_remote(&item.file_path),
                            };
                            crate::media_pages::render_unified_media_card(
                                ui,
                                card_r,
                                thumb_h,
                                &card,
                                state,
                                &self.tokens,
                                textures,
                                &mut action,
                                "home_fav",
                            );
                        }
                        ui.add_space(12.0);
                    }

                    }
                    if netflix {
                        enum NfCard<'a> {
                            Series(&'a crate::view_models::SeriesCardViewModel),
                            Movie(&'a MediaItem),
                        }
                        let mut genre_map: std::collections::BTreeMap<String, Vec<NfCard<'_>>> =
                            std::collections::BTreeMap::new();

                        for sc in series_cards {
                            if let Some(info) = state.tmdb_info_for(&sc.series_key) {
                                for g in &info.genres {
                                    let g_name = g.trim();
                                    if !g_name.is_empty() {
                                        genre_map
                                            .entry(g_name.to_string())
                                            .or_default()
                                            .push(NfCard::Series(sc));
                                    }
                                }
                            }
                        }
                        for item in active_items {
                            if item.series_id.is_some() {
                                continue;
                            }
                            if let Some(tele) = state.media_telemetry.get(&item.fingerprint) {
                                for g in &tele.genres {
                                    let g_name = g.trim();
                                    if !g_name.is_empty() {
                                        genre_map
                                            .entry(g_name.to_string())
                                            .or_default()
                                            .push(NfCard::Movie(item));
                                    }
                                }
                            }
                        }

                        // Order Thriller & popular genres first
                        let priority = ["Thriller", "Action", "Crime", "Mystery", "Drama", "Sci-Fi", "Comedy"];
                        let mut ordered_genres: Vec<String> = Vec::new();
                        for p in priority {
                            if let Some(k) = genre_map.keys().find(|k| k.eq_ignore_ascii_case(p)).cloned() {
                                ordered_genres.push(k);
                            }
                        }
                        for k in genre_map.keys() {
                            if !ordered_genres.contains(k) {
                                ordered_genres.push(k.clone());
                            }
                        }

                        for genre in ordered_genres {
                            let Some(cards) = genre_map.get(&genre) else {
                                continue;
                            };
                            if cards.is_empty() {
                                continue;
                            }
                            render_section_header(ui, &genre, "");
                            let entries=cards.iter().filter_map(|card|{
                                let (m,key,title)=match card {
                                    NfCard::Movie(m)=>(*m,None,m.title.as_str()),
                                    NfCard::Series(sc)=>(sc.next_episode_item.as_ref().or_else(||sc.episodes.first())?,Some(sc.series_key.as_str()),sc.title.as_str()),
                                };
                                let start=positions.get(&m.fingerprint).filter(|p|!p.completed).map_or(0.,|p|p.position_secs);
                                Some(crate::showcase::Entry(m,key,title,start,m.duration))
                            }).collect::<Vec<_>>();
                            crate::showcase::lane(ui,state,textures,&mut action,&genre,&entries);
                        }
                    }


                });
        });

        action
    }

    #[allow(clippy::too_many_arguments)]
    fn render_search_results_dropdown(
        &self,
        ui: &mut Ui,
        window_rect: Rect,
        state: &mut ShellState,
        active_items: &[MediaItem],
        positions: &std::collections::HashMap<String, valor_core::models::PlaybackPosition>,
        history: &[HistoryEntry],
        textures: &mut crate::texture_cache::LruTextureCache,
        action: &mut ShellAction,
    ) {
        let q_raw = state.search_query.trim().to_string();
        if q_raw.is_empty() && !state.search_focused {
            return;
        }
        crate::search_overlay::render_search_overlay(
            ui,
            window_rect,
            state,
            &self.tokens,
            active_items,
            positions,
            history,
            textures,
            action,
        );
    }
}

#[cfg(test)]
mod redesign_tests {
    use super::*;
    use chrono::Utc;
    use valor_core::models::PlaybackPosition;

    fn sample_item(id: &str, title: &str, fp: &str, path: &str) -> MediaItem {
        let now = Utc::now();
        MediaItem {
            peer_metadata: None,
            id: id.into(),
            file_path: path.into(),
            title: title.into(),
            size_bytes: 2_500_000_000,
            duration: 5400.0,
            width: Some(1920),
            height: Some(1080),
            video_codec: Some("h264".into()),
            audio_codec: Some("aac".into()),
            is_hdr: false,
            fingerprint: fp.into(),
            series_id: None,
            season_number: None,
            episode_number: None,
            is_missing: false,
            created_at: now,
            updated_at: now,
        }
    }

    #[test]
    fn netflix_history_info_uses_watch_data_and_protects_stream_urls() {
        use chrono::Datelike;
        let now = Utc::now();
        let session = valor_core::models::WatchSession {
            id: "session".into(), fingerprint: "a".into(), collection_id: None,
            item_title: "the S01E08".into(), start_time: now - chrono::Duration::minutes(2),
            end_time: now, start_pos_secs: 0., end_pos_secs: 120., completed: false, stopped_early: true,
        };
        for remote in [false, true] {
            let ctx = egui::Context::default();
            let mut state = ShellState::new();
            state.settings.skin_id = "netflix".into();
            state.selected_nav = NavItem::History;
            state.selected_media_info = Some("a".into());
            let path = if remote { "https://example.org/stream?token=private".to_string() }
                else { format!("F:/{}/The.Substitute.S01E08.1080p.mkv", "longfolder".repeat(10)) };
            let mut clip = sample_item("1", "the", "a", &path);
            clip.season_number = Some(1);
            clip.episode_number = Some(8);
            let items = [clip];
            state.history_ui.cached_snapshot = Some(crate::history::data::build_history_snapshot(
                std::slice::from_ref(&session), &items, &Default::default(), &Default::default(), &Default::default(),
                &Default::default(), &Default::default(), chrono::Local::now().year(), false));
            let mut labels = Vec::new();
            for _ in 0..3 {
                let mut out = ctx.run_ui(egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(420., 1050.))),
                    ..Default::default()
                }, |ui| {
                    crate::page_style::dialogs(ui, &mut state, &ShellTokens::default(), &items, &mut ShellAction::None);
                });
                out.textures_delta.clear();
                labels = out.shapes.into_iter().filter_map(|s| match s.shape {
                    egui::Shape::Text(t) => Some(t.galley.text().to_owned()),
                    _ => None,
                }).collect();
            }
            let text = labels.join("\n");
            for label in ["WATCH HISTORY","S01E08","Last watched","% complete","Resolution"] {
                assert!(text.contains(label), "{text}");
            }
            assert_eq!(text.contains("Copy file path"), !remote, "{text}");
            assert_eq!(text.contains(&path), !remote, "{text}");
            if !remote { assert!(text.contains("The Substitute"), "{text}"); }
        }
    }

    #[test]
    fn history_info_shows_local_file_details() {
        let ctx = egui::Context::default();
        let mut state = ShellState::new();
        state.settings.skin_id = "amber-dark".into();
        state.selected_nav = NavItem::History;
        state.selected_media_info = Some("a".into());
        let items = [sample_item("1", "Clip", "a", "F:/Clip.mp4")];
        let mut labels = Vec::new();
        for _ in 0..2 {
            let mut out = ctx.run_ui(egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1024., 640.))),
                ..Default::default()
            }, |ui| {
                crate::page_style::dialogs(ui, &mut state, &ShellTokens::default(), &items, &mut ShellAction::None);
            });
            out.textures_delta.clear();
            labels = out.shapes.into_iter().filter_map(|s| match s.shape {
                egui::Shape::Text(t) => Some(t.galley.text().to_owned()),
                _ => None,
            }).collect();
        }
        for label in ["Media information", "Clip", "F:/Clip.mp4", "h264", "Copy file path"] {
            assert!(labels.iter().any(|text| text == label), "{label} missing in {labels:?}");
        }
    }

    #[test]
    fn clips_movies_and_series_have_separate_tabs() {
        use crate::view_models::{classify_media_item, MediaCategory, build_other_media_card_view_models};
        let mut clip = sample_item("1", "Clip", "a", "F:/20260209 CourteousQu.mp4");
        clip.duration = 5.0;
        let movie = sample_item("2", "Colony", "b", "F:/Colony.2160p.mkv");
        let episode = sample_item("3", "Tantara", "c", "F:/Tantara.S01E01.mkv");
        assert_eq!(classify_media_item(&clip), MediaCategory::OtherMedia);
        assert_eq!(classify_media_item(&movie), MediaCategory::Movie);
        assert_eq!(classify_media_item(&episode), MediaCategory::Series);
        let state = ShellState::new();
        assert!(crate::video_grid::local_clip(&clip, &state));
        assert!(!crate::video_grid::local_clip(&movie, &state));
        assert!(!crate::video_grid::local_clip(&episode, &state));
        let mut remote = clip.clone();
        remote.file_path = "https://media.example/clip.mp4".into();
        assert!(!crate::video_grid::local_clip(&remote, &state));
        let videos = build_other_media_card_view_models(&[clip, movie, episode], &Default::default(), &Default::default());
        assert_eq!(videos.len(), 1);
    }

    #[test]
    fn this_pc_portrait_clip_shows_capture_date_without_saved_progress() {
        let ctx = egui::Context::default();
        let tokens = ShellTokens::default();
        let icons = IconRegistry::new();
        let renderer = ShellRenderer::new(&tokens, &icons);
        let mut state = ShellState::new();
        state.navigate_this_pc(Some(PathBuf::from("F:/")));
        state.this_pc_view = crate::shell_state::ThisPcViewMode::Icons;
        let mut clip = sample_item("c", "Trip", "clip", "F:/IMG_6022.MOV");
        clip.duration = 46.;
        state.video_metadata.write().insert(clip.file_path.clone(), crate::video_grid::VideoMetadata {
            date: "14 Dec 2026".into(),
            aspect: Some(9. / 16.),
            ..Default::default()
        });
        let positions = std::collections::HashMap::from([(clip.fingerprint.clone(), PlaybackPosition {
            fingerprint: clip.fingerprint.clone(), position_secs: 24., duration_secs: 46.,
            completed: false, updated_at: Utc::now(),
        })]);
        let mut textures = crate::texture_cache::LruTextureCache::new();
        let items = [clip, sample_item("w", "Wide", "wide", "F:/Wide.mkv"),
            sample_item("z", "Zoom", "zoom", "F:/Zoom.mkv")];
        let mut out = ctx.run_ui(egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1100., 700.))),
            ..Default::default()
        }, |ui| {
            renderer.render_this_pc_folder_page(ui, &mut state, &items, &positions, &mut textures);
        });
        out.textures_delta.clear();
        let mut labels = std::collections::HashMap::new();
        for shape in out.shapes {
            if let egui::Shape::Text(text) = shape.shape {
                labels.insert(text.galley.text().to_owned(), text.pos);
            }
        }
        assert!(!labels.keys().any(|s| s.contains("Resume")));
        assert!(labels.keys().any(|s| s.starts_with("14 Dec 2026")), "{labels:?}");
        let gap = labels["Wide"].x - labels["Trip"].x;
        // Portrait clips and landscape videos now occupy equal This PC cells.
        let wide_gap = labels["Zoom"].x - labels["Wide"].x;
        assert!(gap > 0. && (gap - wide_gap).abs() < 2., "{labels:?}");
    }

    #[test]
    fn notification_stack_coalesces_saves_and_expires() {
        let ctx = egui::Context::default();
        let tokens = ShellTokens::default();
        let icons = IconRegistry::new();
        let renderer = ShellRenderer::new(&tokens, &icons);
        let mut state = ShellState::new();
        state.notify("Server connected", "Office");
        state.notify("Settings saved", "Saved");
        state.notify("Settings saved", "Saved");
        state.notify("Marked watched", "Pilot");
        assert_eq!(state.notices.len(), 3);
        state.notices[2].2 -= std::time::Duration::from_secs(6);
        let mut out = ctx.run_ui(Default::default(), |ui| renderer.show_notices(ui, &mut state));
        out.textures_delta.clear();
        assert_eq!(state.notices.len(), 2);
        assert_eq!(state.notices[0].1, "Pilot");
    }

    #[test]
    fn notification_expands_and_closes_at_top_right() {
        let ctx = egui::Context::default();
        let tokens = ShellTokens::default();
        let icons = IconRegistry::new();
        let renderer = ShellRenderer::new(&tokens, &icons);
        let mut state = ShellState::new();
        state.status_toast = Some(("Offline\n/Volumes/Movies".into(), std::time::Instant::now()));
        let mut frame = |click: Option<Pos2>| {
            let mut input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(800., 600.))),
                ..Default::default()
            };
            if let Some(pos) = click {
                input.events.push(egui::Event::PointerMoved(pos));
                for pressed in [true, false] {
                    input.events.push(egui::Event::PointerButton {
                        pos, pressed, button: egui::PointerButton::Primary, modifiers: Default::default(),
                    });
                }
            }
            let mut out = ctx.run_ui(input, |ui| renderer.render_notification(ui, ui.max_rect(), &mut state));
            out.textures_delta.clear();
            out.shapes.into_iter().filter_map(|shape| {
                if let egui::Shape::Text(t) = shape.shape {
                    Some((t.galley.text().to_owned(), t.pos + t.galley.size() * 0.5))
                } else { None }
            }).collect::<std::collections::HashMap<_, _>>()
        };
        frame(None);
        frame(None);
        let labels = frame(None);
        let more = labels["Show more"];
        assert!(more.x > 400. && more.y < 200.);
        assert!(!labels.keys().any(|s| s.contains("/Volumes")));
        frame(Some(more));
        let expanded = frame(None);
        assert!(expanded.keys().any(|s| s.contains("/Volumes")), "{expanded:?}");
        frame(Some(egui::pos2(757., 72.)));
        assert!(state.status_toast.is_none());
    }

    #[test]
    fn library_filters_fit_without_scrolling() {
        let tokens = ShellTokens::from_skin_id("netflix");
        let icons = IconRegistry::new();
        let renderer = ShellRenderer::new(&tokens, &icons);
        let mut state = ShellState::new();
        state.settings.skin_id = "netflix".into();
        state.selected_nav = NavItem::Library;
        state.active_popup = Some(ActivePopupMenu::Filter);
        for height in [600., 640., 690., 720., 900., 1080.] {
            let ctx = egui::Context::default();
            crate::cnx_theme::install_cnx_fonts(&ctx);
            for advanced in [false, true] {
                ctx.data_mut(|d| d.insert_temp(egui::Id::unique("library_filter_advanced"), advanced));
                for _ in 0..3 {
                    let mut out = ctx.run_ui(egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1024., height))),
                        ..Default::default()
                    }, |ui| {
                        renderer.render_popups_and_context(ui, &mut state, &[], &[], &mut ShellAction::None);
                    });
                    out.textures_delta.clear();
                }
                let overflow = ctx.data(|d| d.get_temp::<f32>(egui::Id::unique("filter_overflow"))).unwrap();
                assert!(overflow <= 0.5, "height {height}, advanced {advanced}, overflow {overflow}");
            }
        }
    }

    #[test]
    fn advanced_filters_are_visible_after_click() {
        let ctx = egui::Context::default();
        let tokens = ShellTokens::from_skin_id("netflix");
        let icons = IconRegistry::new();
        let renderer = ShellRenderer::new(&tokens, &icons);
        let mut state = ShellState::new();
        state.settings.skin_id = "netflix".into();
        state.selected_nav = NavItem::Library;
        state.active_popup = Some(ActivePopupMenu::Filter);
        let mut frame = |events| {
            let out = ctx.run_ui(egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(960., 600.))),
                events,
                ..Default::default()
            }, |ui| {
                renderer.render_popups_and_context(ui, &mut state, &[], &[], &mut ShellAction::None);
            });
            let mut delta = out.textures_delta;
            delta.clear();
            out.shapes.into_iter().filter_map(|shape| {
                if let egui::Shape::Text(t) = shape.shape {
                    let center = t.pos + t.galley.size() * 0.5;
                    if shape.clip_rect.contains(center) {
                        return Some((t.galley.text().to_owned(), center));
                    }
                }
                None
            }).collect::<std::collections::HashMap<_,_>>()
        };
        frame(vec![]);
        let simple = frame(vec![]);
        assert!(!simple.contains_key("Resolution"));
        assert!(simple.contains_key("Reset filters"), "{simple:?}");
        let pos = simple["Advanced"];
        for pressed in [true, false] {
            frame(vec![egui::Event::PointerMoved(pos), egui::Event::PointerButton {
                pos, button: egui::PointerButton::Primary, pressed, modifiers: Default::default()
            }]);
        }
        let advanced = frame(vec![]);
        assert!(advanced.contains_key("Resolution"));
        assert!(advanced.contains_key("Reset filters"), "{advanced:?}");
        for label in ["Region", "Status", "Trakt rating", "Decade", "Certification (US)"] {
            assert!(!advanced.contains_key(label));
        }
        for label in ["HDR only", "In progress"] {
            let pos = advanced[label];
            for pressed in [true, false] {
                frame(vec![egui::Event::PointerMoved(pos), egui::Event::PointerButton {
                    pos, button: egui::PointerButton::Primary, pressed, modifiers: Default::default()
                }]);
            }
        }
        drop(frame);
        assert!(state.filter_choice.hdr_only);
        assert_eq!(state.filter_choice.progress, ProgressFilter::InProgress);
    }

    #[test]
    fn this_pc_only_lists_direct_files() {
        let ctx = egui::Context::default();
        let tokens = ShellTokens::default();
        let icons = IconRegistry::new();
        let renderer = ShellRenderer::new(&tokens, &icons);
        let mut state = ShellState::new();
        state.add_folder(PathBuf::from("/media"));
        let mut textures = crate::texture_cache::LruTextureCache::new();
        let items = [
            sample_item("a", "A", "a", "/media/a.mp4"),
            sample_item("b", "B", "b", "/media/sub/b.mp4"),
            sample_item("c", "C", "c", "/media/sub/deep/c.mp4"),
        ];
        for (folder, expected) in [(None, None), (Some("/media"), Some("a")),
            (Some("/media/sub"), Some("b")), (Some("/media/sub/deep"), Some("c"))] {
            state.navigate_this_pc(folder.map(PathBuf::from));
            let mut output = ctx.run_ui(Default::default(), |ui| {
                renderer.render_this_pc_folder_page(ui, &mut state, &items, &Default::default(), &mut textures);
            });
            output.textures_delta.clear();
            let cache = &state.folder_cache;
            assert_eq!(cache.visible_videos.len(), expected.iter().count());
            assert_eq!(cache.visible_videos.first().map(|v| v.id.as_str()), expected);
            assert_eq!(cache.all_scope_paths.len(), cache.visible_videos.len());
            if expected != Some("c") {
                assert_eq!(cache.folder_cards[0].kids.len(), 1);
            }
        }
    }

    #[test]
    fn this_pc_select_and_drag_files() {
        let ctx = egui::Context::default();
        let mut state = ShellState::new();
        state.this_pc_view = crate::shell_state::ThisPcViewMode::Details;
        let root = std::env::temp_dir().join("valor-ui-test");
        state.navigate_this_pc(Some(root.clone()));
        let items = ["Alpha", "Beta", "Gamma", "Albums/Nested"].map(|name|
            sample_item(name, name, name, &root.join(format!("{name}.mp4")).to_string_lossy()));
        let tokens = ShellTokens::default();
        let icons = IconRegistry::new();
        let renderer = ShellRenderer::new(&tokens, &icons);
        let mut textures = crate::texture_cache::LruTextureCache::new();
        let mut frame = |events, modifiers| {
            let mut action = ShellAction::None;
            let mut out = ctx.run_ui(egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1200., 700.))),
                events: std::iter::once(egui::Event::ModifiersChanged(modifiers)).chain(events).collect(), ..Default::default()
            }, |ui| {
                action = renderer.render_this_pc_folder_page(
                    ui, &mut state, &items, &Default::default(), &mut textures);
            });
            out.textures_delta.clear();
            let labels = out.shapes.into_iter().filter_map(|shape| {
                if let egui::Shape::Text(t) = shape.shape {
                    Some((t.galley.text().to_owned(), t.pos + t.galley.size() * 0.5))
                } else { None }
            }).collect::<std::collections::HashMap<_,_>>();
            (action, labels, state.selected_media.len())
        };
        let none = egui::Modifiers::NONE;
        let (_, labels, _) = frame(vec![], none);
        let a = labels["Alpha"];
        let target = labels["Albums"];
        let pointer = |pos, pressed, modifiers| vec![egui::Event::PointerMoved(pos),
            egui::Event::PointerButton {pos, button: egui::PointerButton::Primary, pressed, modifiers}];
        for (pos, mods, expected) in [(a, egui::Modifiers::COMMAND, 1),
            (labels["Gamma"], egui::Modifiers::SHIFT, 3), (labels["Beta"], egui::Modifiers::COMMAND, 2)] {
            frame(pointer(pos, true, mods), mods);
            let (action, _, count) = frame(pointer(pos, false, mods), mods);
            assert!(matches!(action, ShellAction::None));
            assert_eq!(count, expected);
        }
        let (_, labels, _) = frame(vec![], none);
        let delete = labels["Delete…"];
        frame(pointer(delete, true, none), none);
        let (delete_action, _, _) = frame(pointer(delete, false, none), none);
        assert!(matches!(delete_action, ShellAction::DeleteFiles(paths) if paths.len() == 2));
        frame(pointer(a, true, none), none);
        frame(vec![egui::Event::PointerMoved(a + vec2(15., 0.))], none);
        frame(vec![egui::Event::PointerMoved(target)], none);
        let (action, _, _) = frame(pointer(target, false, none), none);
        let ShellAction::MoveFiles(paths, Some(folder)) = action else {panic!("No drop")};
        assert_eq!(folder, root.join("Albums"));
        assert_eq!(paths.len(), 2);
        assert!(paths.contains(&root.join("Alpha.mp4")) && paths.contains(&root.join("Gamma.mp4")));
    }

    #[test]
    fn this_pc_add_folder_opens_picker_before_sorted_folders() {
        use crate::shell_state::ThisPcViewMode::*;
        let tokens = ShellTokens::default();
        let icons = IconRegistry::new();
        let renderer = ShellRenderer::new(&tokens, &icons);
        for mode in [Tiles, Icons, Columns, Details] {
            let ctx = egui::Context::default();
            let mut state = ShellState::new();
            state.this_pc_view = mode;
            state.add_folder(PathBuf::from("/media/Albums"));
            let mut textures = crate::texture_cache::LruTextureCache::new();
            let mut frame = |events| {
                let mut action = ShellAction::None;
                let mut out = ctx.run_ui(egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1200., 700.))),
                    events,
                    ..Default::default()
                }, |ui| {
                    action = renderer.render_this_pc_folder_page(
                        ui, &mut state, &[], &Default::default(), &mut textures);
                });
                out.textures_delta.clear();
                let labels = out.shapes.into_iter().filter_map(|shape| {
                    if let egui::Shape::Text(t) = shape.shape {
                        Some((t.galley.text().to_owned(), t.pos + t.galley.size() * 0.5))
                    } else { None }
                }).collect::<std::collections::HashMap<_,_>>();
                (action, labels)
            };
            let (_, labels) = frame(vec![]);
            let pos = labels["Add folder"];
            let folder = labels["Albums"];
            assert!(pos.x < folder.x || pos.y < folder.y);
            for pressed in [true, false] {
                let (action, _) = frame(vec![egui::Event::PointerMoved(pos), egui::Event::PointerButton {
                    pos, button: egui::PointerButton::Primary, pressed, modifiers: Default::default()
                }]);
                if !pressed { assert!(matches!(action, ShellAction::AddFolderPicker)); }
            }
            assert_eq!(state.folder_cache.folder_cards.len(), 1);
        }
    }

    #[test]
    fn details_rows_start_under_header() {
        let mut state = ShellState::new();
        state.navigate_this_pc(Some(PathBuf::from("F:/")));
        state.settings.skin_id = "amber-dark".into();
        state.selected_nav = NavItem::Library;
        state.library_subview = crate::shell_state::LibrarySubView::Folders;
        state.this_pc_view = crate::shell_state::ThisPcViewMode::Details;
        let ctx = egui::Context::default();
        ctx.data_mut(|d| d.insert_temp(egui::Id::unique("valor_this_pc_main_view"), true));
        let tokens = ShellTokens::default();
        let icons = IconRegistry::new();
        let renderer = ShellRenderer::new(&tokens, &icons);
        let mut textures = crate::texture_cache::LruTextureCache::new();
        let mut items: Vec<_> = (0..21).map(|i| sample_item(&i.to_string(), &format!("Row{i:02}"), &i.to_string(), &format!("F:/Row{i}.mkv"))).collect();
        items.push(sample_item("nested", "Nested", "nested", "F:/Albums/Nested.mkv"));
        for width in [1280., 1920.] {
            let out = ctx.run_ui(egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(width, 760.))),
                ..Default::default()
            }, |ui| {
                renderer.show_with_data(ui, &mut state, items.len(), 0, &items, &[], &[], &Default::default(), &mut textures);
            });
            let mut delta = out.textures_delta;
            delta.clear();
            let mut rows = vec![];
            let mut header = None;
            let mut first_entry = None;
            for shape in out.shapes {
                if let egui::Shape::Text(t) = shape.shape {
                    if t.galley.text() == "Date modified" { header = Some(t.pos.y); }
                    if t.galley.text() == "Albums" && shape.clip_rect.contains(t.pos) {
                        first_entry.get_or_insert(t.pos.y);
                    }
                    if t.galley.text().starts_with("Row") && shape.clip_rect.contains(t.pos) { rows.push(t.pos.y); }
                }
            }
            assert!(rows.len() >= 12, "{rows:?}");
            assert!((rows[0] - first_entry.unwrap() - 33.).abs() < 2.);
            assert!((0.0..50.0).contains(&(first_entry.unwrap() - header.unwrap())), "{header:?} {first_entry:?} {rows:?}");
        }
    }

    #[test]
    fn default_landing_page_is_home_and_renders_empty_and_populated() {
        let mut state = ShellState::new();
        assert_eq!(state.selected_nav, NavItem::Home);

        let ctx = egui::Context::default();
        crate::cnx_theme::install_cnx_fonts(&ctx);
        let tokens = ShellTokens::from_accent_and_mode("orchid", "dark", false);
        let icons = IconRegistry::new();
        let renderer = ShellRenderer::new(&tokens, &icons);
        let mut textures = crate::texture_cache::LruTextureCache::new();
        let raw_input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1280.0, 800.0))),
            ..Default::default()
        };

        let mut out = ctx.run_ui(raw_input.clone(), |ui| {
            let act = renderer.show_with_data(
                ui,
                &mut state,
                0,
                0,
                &[],
                &[],
                &[],
                &std::collections::HashMap::new(),
                &mut textures,
            );
            assert_eq!(act, ShellAction::None);
        });
        out.textures_delta.clear();

        state.add_folder(PathBuf::from("F:/Movies"));
        state.scan_status.insert(
            PathBuf::from("F:/Movies"),
            "Scan complete · 126 media files · 0 added/updated · 1 errors".into(),
        );
        state.favourites.insert("fp_1".into());
        let items = vec![
            sample_item("id1", "Interstellar", "fp_1", "F:/Movies/Interstellar.mkv"),
            sample_item("id2", "Dune Part Two", "fp_2", "F:/Movies/Dune2.mkv"),
        ];
        let mut positions = std::collections::HashMap::new();
        positions.insert(
            "fp_2".into(),
            PlaybackPosition {
                fingerprint: "fp_2".into(),
                position_secs: 1800.0,
                duration_secs: 5400.0,
                completed: false,
                updated_at: Utc::now(),
            },
        );

        let mut out2 = ctx.run_ui(raw_input, |ui| {
            let act = renderer.show_with_data(
                ui,
                &mut state,
                items.len(),
                0,
                &items,
                &[],
                &[],
                &positions,
                &mut textures,
            );
            assert_eq!(act, ShellAction::None);
        });
        assert!(!out2.shapes.is_empty());
        out2.textures_delta.clear();
    }

    #[test]
    fn scans_page_and_hamburger_menu_render_cleanly_at_narrow_and_wide() {
        let ctx = egui::Context::default();
        crate::cnx_theme::install_cnx_fonts(&ctx);
        let tokens = ShellTokens::from_accent_and_mode("orchid", "dark", false);
        let icons = IconRegistry::new();
        let renderer = ShellRenderer::new(&tokens, &icons);
        let mut textures = crate::texture_cache::LruTextureCache::new();

        for width in [620.0_f32, 1280.0, 1680.0] {
            let mut state = ShellState::new();
            state.selected_nav = NavItem::Scans;
            state.add_folder(PathBuf::from("G:/Movies"));
            // Hamburger now expands the sidebar instead of opening a
            // popup; start expanded so the test covers that path too.
            state.is_nav_collapsed = false;
            state.nav_user_overrode = false;
            state.add_folder(PathBuf::from("F:/"));
            state.scan_status.insert(
                PathBuf::from("F:/"),
                "Scan complete · 126 media files · 0 added/updated · 1 errors".into(),
            );
            state.excluded_paths.push(PathBuf::from("F:\\!!Gym Stuffs"));
            state.excluded_paths.push(PathBuf::from("F:\\Chrome"));

            let items = vec![sample_item("id1", "Movie One", "fp_m", "F:/MovieOne.mkv")];
            let raw_input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(width, 760.0))),
                ..Default::default()
            };
            let mut out = ctx.run_ui(raw_input, |ui| {
                let _ = renderer.show_with_data(
                    ui,
                    &mut state,
                    1,
                    0,
                    &items,
                    &[],
                    &[],
                    &std::collections::HashMap::new(),
                    &mut textures,
                );
            });
            assert!(!out.shapes.is_empty());
            out.textures_delta.clear();

            let esc_input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(width, 760.0))),
                events: vec![egui::Event::Key {
                    key: egui::Key::Escape,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::NONE,
                }],
                ..Default::default()
            };
            let mut out_esc = ctx.run_ui(esc_input, |ui| {
                let _ = renderer.show_with_data(
                    ui,
                    &mut state,
                    1,
                    0,
                    &items,
                    &[],
                    &[],
                    &std::collections::HashMap::new(),
                    &mut textures,
                );
            });
            assert!(state.active_popup.is_none());
            out_esc.textures_delta.clear();
        }
    }

    #[test]
    fn recent_series_badge_tracks_new_episode_even_when_an_older_episode_is_next() {
        let ctx = egui::Context::default();
        let mut state = ShellState::new();
        let mut textures = crate::texture_cache::LruTextureCache::new();
        let items = [1, 2].map(|n| {
            let name = format!("Test S01E0{n}");
            let mut item = sample_item(&name, &name, &name, &format!("F:/Shows/{name}.mkv"));
            item.series_id = Some("test".into());
            item.episode_number = Some(n);
            item.season_number = Some(1);
            item
        });
        state.ensure_library_models(&items, &Default::default());
        let key = state.library_cache.series[0].series_key.clone();
        for pending in [true, false] {
            state.discovered_media.clear();
            if pending { state.discovered_media.insert(items[1].fingerprint.clone()); }
            let mut out = ctx.run_ui(egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1100., 650.))),
                ..Default::default()
            }, |ui| {
                crate::showcase::lane(ui, &mut state, &mut textures, &mut ShellAction::None,
                    "recent", &[crate::showcase::Entry(&items[0], Some(&key), "Test", 0., 100.)]);
            });
            out.textures_delta.clear();
            assert_eq!(out.shapes.iter().any(|s| matches!(&s.shape,
                egui::Shape::Text(t) if t.galley.text() == "New Episode")), pending);
        }
    }

    #[test]
    fn watch_now_opens_new_episode_and_card_keeps_resume_target() {
        let ctx = egui::Context::default();
        let mut state = ShellState::new();
        let mut textures = crate::texture_cache::LruTextureCache::new();
        let items = [1,2].map(|n| {
            let title = format!("Show S01E0{n}");
            let mut item = sample_item(&title,&title,&title,&format!("F:/Show/{title}.mkv"));
            item.series_id = Some("show".into());
            item.episode_number = Some(n);
            item.season_number = Some(1);
            item
        });
        state.ensure_library_models(&items,&Default::default());
        state.discovered_media.insert(items[1].fingerprint.clone());
        let key = state.library_cache.series[0].series_key.clone();
        let rect = Rect::from_min_size(egui::pos2(40.,40.),vec2(318.,179.));
        for (point, badge) in [(rect.center_bottom()-vec2(0.,12.),true),(rect.center(),false)] {
            let mut action = ShellAction::None;
            for pressed in [None,Some(true),Some(false)] {
                let mut events = vec![egui::Event::PointerMoved(point)];
                if let Some(pressed)=pressed {
                    events.push(egui::Event::PointerButton{pos:point,button:egui::PointerButton::Primary,pressed,modifiers:Default::default()});
                }
                let mut output = ctx.run_ui(egui::RawInput{events,..Default::default()},|ui|{
                    let response=ui.interact(rect,ui.id().with("arrival"),Sense::click());
                    if crate::showcase::resume(ui,&state,&mut textures,&items[0],Some(&key),"Show",rect,&response,40.,90.,&mut action) {
                        action=ShellAction::PlayMedia(items[0].file_path.clone().into());
                    }
                });
                output.textures_delta.clear();
            }
            assert_eq!(action,ShellAction::PlayMedia(items[usize::from(badge)].file_path.clone().into()));
        }
    }

    #[test]
    #[ignore = "local release frame timing"]
    fn benchmark_library_reveal() {
        let ctx=egui::Context::default();
        crate::cnx_theme::install_cnx_fonts(&ctx);
        let tokens=ShellTokens::from_skin_id("netflix");
        let icons=IconRegistry::new();
        let renderer=ShellRenderer::new(&tokens,&icons);
        let mut state=ShellState::new();
        state.settings.skin_id="netflix".into();
        state.settings_reduce_motion=false;
        state.selected_nav=NavItem::Library;
        state.library_tab=crate::view_models::LibraryTab::Movies;
        let mut textures=crate::texture_cache::LruTextureCache::new();
        let items=(0..5000).map(|i|{
            let name=format!("Title {i}");
            let mut item=sample_item(&name,&name,&name,&format!("/Movies/{name}.mkv"));
            item.duration=7200.;
            item
        }).collect::<Vec<_>>();
        let positions=Default::default();
        let mut timings=Vec::new();
        for n in 0..121 {
            let start=std::time::Instant::now();
            let mut out=ctx.run_ui(egui::RawInput{
                time:Some(n as f64/60.),
                screen_rect:Some(Rect::from_min_size(Pos2::ZERO,vec2(1440.,900.))),
                ..Default::default()
            },|ui|{
                crate::motion::player(ui, n%24!=0, true, false);
                renderer.show_with_data(ui,&mut state,items.len(),0,&items,&[],&[],&positions,&mut textures);
                crate::motion::skeleton(ui,Rect::from_min_size(Pos2::ZERO,vec2(220.,125.)),false);
            });
            if n==1 {
                let titles=out.shapes.iter().filter(|s|matches!(&s.shape,egui::Shape::Text(t) if t.galley.text().contains("Title "))).count();
                assert!(titles>0, "benchmark requires visible movie cards");
            }
            let _=ctx.tessellate(out.shapes,out.pixels_per_point);
            out.textures_delta.clear();
            let ms=start.elapsed().as_secs_f64()*1000.;
            if n==0 {eprintln!("Cold frame {ms:.2} ms");} else {timings.push(ms);}
        }
        timings.sort_by(f64::total_cmp);
        eprintln!("Library CPU frames, {} movies, p95 {:.2} ms, max {:.2} ms",state.library_cache.movies.len(),timings[113],timings[119]);
    }

    #[test]
    fn home_groups_series_episodes_into_poster_and_sums_episode_progress() {
        let mut ep1 = sample_item("e1", "Trinity S01E01", "fp_e1", "F:/Shows/Trinity.S01E01.mkv");
        ep1.series_id = Some("trinity".into());
        ep1.season_number = Some(1);
        ep1.episode_number = Some(1);
        ep1.duration = 3000.0;

        let mut ep2 = sample_item("e2", "Trinity S01E02", "fp_e2", "F:/Shows/Trinity.S01E02.mkv");
        ep2.series_id = Some("trinity".into());
        ep2.season_number = Some(1);
        ep2.episode_number = Some(2);
        ep2.duration = 3000.0;

        let mut ep3 = sample_item("e3", "Trinity S01E03", "fp_e3", "F:/Shows/Trinity.S01E03.mkv");
        ep3.series_id = Some("trinity".into());
        ep3.season_number = Some(1);
        ep3.episode_number = Some(3);
        ep3.duration = 3000.0;

        let mut ep4 = sample_item("e4", "Trinity S01E04", "fp_e4", "F:/Shows/Trinity.S01E04.mkv");
        ep4.series_id = Some("trinity".into());
        ep4.season_number = Some(1);
        ep4.episode_number = Some(4);
        ep4.duration = 3000.0;

        let items = vec![ep1, ep2, ep3, ep4];
        let mut positions = std::collections::HashMap::new();
        positions.insert(
            "fp_e1".into(),
            PlaybackPosition {
                fingerprint: "fp_e1".into(),
                position_secs: 2900.0,
                duration_secs: 3000.0,
                completed: true,
                updated_at: Utc::now(),
            },
        );
        positions.insert(
            "fp_e2".into(),
            PlaybackPosition {
                fingerprint: "fp_e2".into(),
                position_secs: 1500.0,
                duration_secs: 3000.0,
                completed: false,
                updated_at: Utc::now(),
            },
        );
        positions.insert(
            "fp_e4".into(),
            PlaybackPosition {
                fingerprint: "fp_e4".into(),
                position_secs: 750.0,
                duration_secs: 3000.0,
                completed: false,
                updated_at: Utc::now(),
            },
        );

        let cards = crate::view_models::build_series_card_view_models(
            &items,
            &positions,
            &std::collections::HashMap::new(),
        );
        assert_eq!(cards.len(), 1);
        assert_eq!(cards[0].watched_count, 1);
        assert!((cards[0].progress - 0.4375).abs() < 0.001);

        let ctx = egui::Context::default();
        crate::cnx_theme::install_cnx_fonts(&ctx);
        let tokens = ShellTokens::from_accent_and_mode("orchid", "dark", false);
        let icons = IconRegistry::new();
        let renderer = ShellRenderer::new(&tokens, &icons);
        let mut state = ShellState::new();
        let mut textures = crate::texture_cache::LruTextureCache::new();
        let raw_input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1280.0, 800.0))),
            ..Default::default()
        };
        let mut out = ctx.run_ui(raw_input, |ui| {
            let act = renderer.show_with_data(
                ui,
                &mut state,
                items.len(),
                0,
                &items,
                &[],
                &[],
                &positions,
                &mut textures,
            );
            assert_eq!(act, ShellAction::None);
        });
        assert!(!out.shapes.is_empty());
        out.textures_delta.clear();
    }

    #[test]
    fn network_resume_is_visible_without_a_local_library() {
        for skin in ["netflix", "cnx"] {
            let ctx = egui::Context::default();
            crate::cnx_theme::install_cnx_fonts(&ctx);
            let tokens = ShellTokens::from_skin_id(skin);
            let icons = IconRegistry::new();
            let renderer = ShellRenderer::new(&tokens, &icons);
            let mut state = ShellState::new();
            state.settings.skin_id = skin.into();
            let url = "https://example.org/Interstellar.mp4";
            state.network_tiles.insert(url.into(), sample_item("stream", "Interstellar", url, url));
            let positions = std::collections::HashMap::from([(url.to_owned(), PlaybackPosition {
                fingerprint: url.into(), position_secs: 120., duration_secs: 3600.,
                completed: false, updated_at: Utc::now(),
            })]);
            let mut textures = crate::texture_cache::LruTextureCache::new();
            let mut output = ctx.run_ui(egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1440., 1100.))),
                ..Default::default()
            }, |ui| {
                renderer.show_with_data(ui, &mut state, 0, 0, &[], &[], &[], &positions, &mut textures);
            });
            output.textures_delta.clear();
            assert!(output.shapes.iter().any(|s| matches!(&s.shape, egui::Shape::Text(t)
                if t.galley.text().to_lowercase().contains("continue watching"))), "{skin}");
        }
    }

    #[test]
    fn home_preview_receives_the_episode_resume_position() {
        #[derive(Default)]
        struct Preview {
            gate: crate::hero_preview::HeroAutoplay,
            request: Option<(PathBuf, f64)>,
        }
        impl crate::hero_preview::HeroPreviewSource for Preview {
            fn preview(&mut self, ui: &Ui, rect: Rect, path: &std::path::Path, start: f64) -> Option<egui::Shape> {
                if self.gate.update(ui, rect, path) {
                    self.request = Some((path.to_owned(), start));
                }
                None
            }
        }
        let ctx = egui::Context::default();
        let tokens = ShellTokens::from_skin_id("netflix");
        let icons = IconRegistry::new();
        let renderer = ShellRenderer::new(&tokens, &icons);
        let mut state = ShellState::new();
        state.settings.skin_id = "netflix".into();
        state.selected_nav = NavItem::Home;
        state.settings_reduce_motion = true;
        let mut textures = crate::texture_cache::LruTextureCache::new();
        let mut ep = sample_item("ep", "Show", "fp", "F:/Shows/Show.S02E01.mkv");
        ep.series_id = Some("show".into());
        ep.season_number = Some(2);
        ep.episode_number = Some(1);
        let positions = std::collections::HashMap::from([("fp".to_owned(), PlaybackPosition {
            fingerprint: "fp".into(), position_secs: 1320., duration_secs: ep.duration,
            completed: false, updated_at: Utc::now(),
        })]);
        let mut source = Preview::default();
        for time in [0., 2.99, 3.01] {
            let mut output = ctx.run_ui(egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1280., 800.))),
                time: Some(time), ..Default::default()
            }, |ui| {
                renderer.show_with_hero(ui, &mut state, 1, 0, std::slice::from_ref(&ep), &[], &[],
                    &positions, &mut textures, Some(&mut source));
            });
            output.textures_delta.clear();
            assert_eq!(source.request.is_some(), time >= 3.);
        }
        assert_eq!(source.request, Some((ep.file_path.into(), 1320.)));
        assert!(state.hero_preview_playing && !state.hero_preview_muted);
    }

    #[test]
    fn netflix_corner_requires_half_second() {
        let left = cfg!(target_os = "macos");
        let ctx = egui::Context::default();
        for time in [0.,0.49,0.51,0.7,0.8] {
            let mut out = ctx.run_ui(egui::RawInput {
                time: Some(time),
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO,vec2(900.,700.))),
                events: vec![egui::Event::PointerMoved(Pos2::new(if left { 10. } else { 890. },12.))],
                ..Default::default()
            }, |ui| crate::showcase::window_controls(ui,&mut ShellAction::None, false));
            let visible = out.shapes.iter().any(|s|matches!(&s.shape,egui::Shape::LineSegment{..}));
            if time >= 0.8 {
                assert!(out.shapes.iter().any(|s| matches!(&s.shape, egui::Shape::Rect(r)
                    if r.rect.left_top() == Pos2::new(if left { 0. } else { 762. }, 0.)
                        && r.rect.size() == vec2(138., 42.)
                        && (if left { r.corner_radius.nw == 12 && r.corner_radius.se == 12 }
                            else { r.corner_radius.ne == 12 && r.corner_radius.sw == 12 }))));
            }
            out.textures_delta.clear();
            if time < 0.5 || time >= 0.8 { assert_eq!(visible,time>=0.5); }
        }
    }

    #[test]
    fn netflix_details_stay_in_parent_and_open_series() {
        let ctx=egui::Context::default();
        let mut state=ShellState::new();
        state.settings.skin_id="netflix".into();
        state.settings_reduce_motion=true;
        let mut textures=crate::texture_cache::LruTextureCache::new();
        let movie=sample_item("test","Test","test","F:/Test.mkv");
        let bounds=Rect::from_min_max(Pos2::new(90.,100.),Pos2::new(870.,660.));
        let mut pointer=Pos2::new(120.,130.);
        for frame in 0..6 {
            let mut events=vec![egui::Event::PointerMoved(pointer)];
            if frame>=4 {events.push(egui::Event::PointerButton{pos:pointer,button:egui::PointerButton::Primary,pressed:frame==4,modifiers:Default::default()});}
            let mut out=ctx.run_ui(egui::RawInput{
                screen_rect:Some(Rect::from_min_size(Pos2::ZERO,vec2(900.,700.))),events,..Default::default()
            },|ui|{
                ui.set_clip_rect(bounds);
                let r=Rect::from_min_size(bounds.min,vec2(220.,124.));
                let resp=ui.interact(r,ui.id().with("test"),Sense::click());
                crate::showcase::tile(ui,&state,&movie,Some("show"),"Test",r,&resp,0.);
                crate::showcase::previews(ui,&mut state,&mut textures,&mut ShellAction::None);
            });
            out.textures_delta.clear();
            for shape in out.shapes {
                match shape.shape {
                    egui::Shape::Rect(r) if r.fill==Color32::from_gray(24)=>{
                        assert_eq!(r.rect.min,bounds.min);
                        assert!(bounds.contains_rect(r.rect));
                    }
                    // The details affordance is now a chevron icon button:
                    // find its filled circle instead of the old text label.
                    egui::Shape::Circle(c) if c.fill==Color32::from_gray(47)||c.fill==Color32::from_gray(85) && c.center.x>bounds.min.x+100. =>pointer=c.center,
                    _=>{}
                }
            }
        }
        assert_eq!(state.selected_series.as_deref(),Some("show"));
    }

    #[test]
    fn netflix_lane_pages_only_on_arrow_click() {
        let ctx=egui::Context::default();
        for frame in 0..5 {
            let pos=Pos2::new(885.,68.);
            let mut events=vec![egui::Event::PointerMoved(pos)];
            if frame==2 || frame==3 {events.push(egui::Event::PointerButton{pos,button:egui::PointerButton::Primary,pressed:frame==2,modifiers:Default::default()});}
            let mut range=0..0;
            let mut out=ctx.run_ui(egui::RawInput{screen_rect:Some(Rect::from_min_size(Pos2::ZERO,vec2(900.,700.))),events,..Default::default()},|ui|{
                range=crate::showcase::lane_range(ui,ui.id().with("test"),10,4,136.);
            });
            out.textures_delta.clear();
            assert_eq!(range,if frame<3{0..4}else{4..8});
        }
    }

    #[test]
    fn netflix_preview_switches_after_close() {
        let ctx=egui::Context::default();
        let mut state=ShellState::new();
        state.settings.skin_id="netflix".into();
        state.settings_reduce_motion=false;
        let mut textures=crate::texture_cache::LruTextureCache::new();
        // Move between cards and verify that only one preview owns the pointer.
        for time in [0.,0.1,0.4,0.75,0.9,1.0,1.15,1.4,1.65] {
            let mut out=ctx.run_ui(egui::RawInput{
                time:Some(time),
                screen_rect:Some(Rect::from_min_size(Pos2::ZERO,vec2(900.,700.))),
                events:vec![egui::Event::PointerMoved(Pos2::new(if time<0.9{90.}else{800.},280.))],
                ..Default::default()
            },|ui|{
                for (x,title) in [(10.,"First"),(590.,"Second")] {
                    let r=Rect::from_min_size(Pos2::new(x,200.),vec2(300.,169.));
                    let resp=ui.interact(r,ui.id().with(title),Sense::click());
                    let m=sample_item(title,title,title,title);
                    crate::showcase::tile(ui,&state,&m,None,title,r,&resp,0.);
                }
                crate::showcase::previews(ui,&mut state,&mut textures,&mut ShellAction::None);
            });
            out.textures_delta.clear();
            let panels:Vec<_>=out.shapes.iter().filter_map(|s|match &s.shape {
                egui::Shape::Rect(r) if r.fill==Color32::from_gray(24)=>Some(r.rect),
                _=>None
            }).collect();
            assert!(panels.len()<=1);
            if time==0.75 {assert_eq!(panels[0].left(),10.);}
            if time==1.0 {assert!(panels[0].width()<456.);}
            if time==1.65 {assert_eq!(panels[0].right(),890.);}
        }
    }

    #[test]
    fn netflix_local_clip_preview_replaces_progress_with_metadata() {
        let ctx = egui::Context::default();
        let mut state = ShellState::new();
        state.settings.skin_id = "netflix".into();
        state.settings_reduce_motion = true;
        let mut textures = crate::texture_cache::LruTextureCache::new();
        let mut clip = sample_item("clip", "VID-20220808", "clip", "F:/Telegram Desktop/VID-20220808-WA0011.mp4");
        clip.duration = 46.;
        clip.size_bytes = 7672083;
        let date = chrono::NaiveDate::from_ymd_opt(2024, 9, 18).unwrap().and_hms_opt(23, 46, 9).unwrap();
        for tagged in [false, true] {
            crate::showcase::dismiss_preview(&ctx);
            state.video_metadata.write().insert(clip.file_path.clone(), crate::video_grid::VideoMetadata {
                recorded: tagged.then_some(date),
                modified: date.and_local_timezone(chrono::Local).single(),
                location: tagged.then(|| "London".into()),
                ..Default::default()
            });
            let mut action = ShellAction::None;
            for frame in 0..4 {
                let pos = Pos2::new(130., 140.);
                let mut events = vec![egui::Event::PointerMoved(pos)];
                if frame >= 2 {
                    events.push(egui::Event::PointerButton {
                        pos, button: egui::PointerButton::Primary, pressed: frame == 2,
                        modifiers: Default::default(),
                    });
                }
                let mut out = ctx.run_ui(egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(900., 700.))),
                    events, ..Default::default()
                }, |ui| {
                    let r = Rect::from_min_size(Pos2::new(100., 100.), vec2(224., 126.));
                    let resp = ui.interact(r, ui.scope_id().with("local_clip"), Sense::click());
                    crate::showcase::resume(ui, &state, &mut textures, &clip, None, &clip.title, r, &resp, 25., clip.duration, &mut action);
                    crate::showcase::previews(ui, &mut state, &mut textures, &mut action);
                });
                out.textures_delta.clear();
                if frame != 1 { continue; }
                let mut labels = Vec::new();
                for shape in out.shapes {
                    match shape.shape {
                        egui::Shape::Text(t) => labels.push(t.galley.text().to_owned()),
                        egui::Shape::LineSegment { stroke, .. } => assert_ne!(stroke.width, 3.),
                        egui::Shape::Rect(r) if r.fill == Color32::from_gray(24) => {
                            let footer = r.rect.height() - 0.5625 * r.rect.width();
                            assert!((footer - if tagged { 122. } else { 140. }).abs() < 1.);
                        }
                        _ => {}
                    }
                }
                let labels = labels.join(" | ");
                assert!(!labels.contains(" of "), "{labels}");
                assert!(labels.contains("MP4 · 7 MB"), "{labels}");
                if tagged {
                    assert!(labels.contains("Recorded  18 Sep 2024 · 23:46"), "{labels}");
                    assert!(labels.contains("Near  London"), "{labels}");
                } else {
                    assert!(labels.contains("08 Aug 2022 · From filename"), "{labels}");
                    assert!(labels.contains("Modified  18 Sep 2024 · 23:46"), "{labels}");
                    assert!(labels.contains("Folder  Telegram Desktop"), "{labels}");
                }
            }
            assert!(matches!(action, ShellAction::PlayMediaFromMiniBar { start_secs: 0., .. }), "{action:?}");
        }
    }

    #[test]
    fn netflix_preview_keeps_wheel_scrolling() {
        let ctx = egui::Context::default();
        let mut state = ShellState::new();
        state.settings.skin_id = "netflix".into();
        state.settings_reduce_motion = true;
        let mut textures = crate::texture_cache::LruTextureCache::new();
        let movie = sample_item("test", "Test Film", "test", "F:/Test Film.mkv");
        let mut offset = 0.;
        let mut preview = false;
        for frame in 0..6 {
            let mut input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO,vec2(900.,700.))),
                ..Default::default()
            };
            input.events.push(egui::Event::PointerMoved(Pos2::new(200.,280.)));
            if frame == 3 {
                input.events.push(egui::Event::MouseWheel {
                    phase: egui::TouchPhase::Move, source: egui::MouseWheelSource::Unknown,
                    unit: egui::MouseWheelUnit::Point, delta: vec2(0.,-48.), modifiers: Default::default()
                });
            }
            let mut out = ctx.run_ui(input, |ui| {
                offset = egui::ScrollArea::vertical().show(ui, |ui| {
                    ui.add_space(210.);
                    let (r,resp)=ui.allocate_exact_size(vec2(300.,169.),Sense::click());
                    crate::showcase::resume(ui,&state,&mut textures,&movie,None,"Test Film",r,&resp,600.,3600.,&mut ShellAction::None);
                    ui.add_space(1000.);
                }).state.clamped_offset().y;
                crate::showcase::previews(ui,&mut state,&mut textures,&mut ShellAction::None);
            });
            if preview {
                assert!(!out.shapes.iter().any(|s| matches!(&s.shape,
                    egui::Shape::LineSegment { points, stroke }
                        if stroke.color == Color32::LIGHT_GRAY
                        && (points[1].x - points[0].x - 180.).abs() < 0.1)),
                    "collapsed progress track leaked under the preview");
            }
            preview |= out.shapes.iter().any(|s| matches!(&s.shape,
                egui::Shape::Rect(r) if r.fill == Color32::from_gray(24) && r.rect.width() > 300.));
            assert!(!out.shapes.iter().any(|s| matches!(&s.shape,
                egui::Shape::Text(t) if t.galley.text().contains(" of 60m"))));
            out.textures_delta.clear();
        }
        assert!(preview);
        assert!(offset > 0.);
    }

    #[test]
    fn netflix_header_starts_window_drag() {
        let ctx = egui::Context::default();
        crate::cnx_theme::install_cnx_fonts(&ctx);
        let tokens = ShellTokens::from_skin_id("netflix");
        let icons = IconRegistry::new();
        let renderer = ShellRenderer::new(&tokens, &icons);
        let mut state = ShellState::new();
        state.settings.skin_id = "netflix".into();
        state.is_nav_collapsed = true;
        state.settings_reduce_motion = false;
        let mut textures = crate::texture_cache::LruTextureCache::new();
        for frame in 0..3 {
            let pos = Pos2::new(if frame == 2 { 670. } else { 640. }, 24.);
            let mut events = vec![egui::Event::PointerMoved(pos)];
            if frame == 1 {
                events.push(egui::Event::PointerButton {
                    pos, button: egui::PointerButton::Primary, pressed: true,
                    modifiers: Default::default(),
                });
            }
            let mut output = ctx.run_ui(egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1280., 800.))),
                events, ..Default::default()
            }, |ui| {
                renderer.show_with_data(ui, &mut state, 0, 0, &[], &[], &[],
                    &Default::default(), &mut textures);
            });
            output.textures_delta.clear();
            assert_eq!(output.viewport_output.values().any(|v| v.commands.iter()
                .any(|cmd| matches!(cmd, egui::ViewportCommand::StartDrag))), frame == 2);
        }
    }

    #[test]
    fn netflix_sidebar_toggles_at_one_fixed_position() {
        let ctx = egui::Context::default();
        crate::cnx_theme::install_cnx_fonts(&ctx);
        let tokens = ShellTokens::from_skin_id("netflix");
        let icons = IconRegistry::new();
        let renderer = ShellRenderer::new(&tokens, &icons);
        let mut state = ShellState::new();
        state.settings.skin_id = "netflix".into();
        state.is_nav_collapsed = true;
        state.settings_reduce_motion = false;
        let mut textures = crate::texture_cache::LruTextureCache::new();
        let pos = Pos2::new(dimensions::NAV_WIDTH_COLLAPSED * 0.5, 36.);
        for frame in 0..48 {
            let mut events = vec![egui::Event::PointerMoved(pos)];
            if matches!(frame, 2 | 3 | 24 | 25) {
                events.push(egui::Event::PointerButton {
                    pos, button: egui::PointerButton::Primary, pressed: frame % 2 == 0,
                    modifiers: Default::default(),
                });
            }
            let mut output = ctx.run_ui(egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1280.,800.))),
                time: Some(frame as f64 / 60.), events, ..Default::default()
            }, |ui| {
                renderer.show_with_data(ui, &mut state, 0, 0, &[], &[], &[],
                    &Default::default(), &mut textures);
            });
            output.textures_delta.clear();
            if frame == 22 || frame == 47 {
                assert_eq!(state.is_nav_collapsed, frame == 47);
                let wordmark = output.shapes.iter().any(|shape| matches!(&shape.shape,
                    egui::Shape::Text(text) if text.galley.text() == "VALOR"));
                assert_eq!(wordmark, frame == 22);
            }
        }
    }

    #[test]
    fn accent_popup_keeps_series_tabs_in_the_titlebar() {
        let ctx = egui::Context::default();
        let tokens = ShellTokens::default();
        let icons = IconRegistry::new();
        let renderer = ShellRenderer::new(&tokens, &icons);
        let mut state = ShellState::new();
        state.settings.skin_id = "amber-dark".into();
        state.selected_nav = NavItem::Library;
        state.library_subview = crate::shell_state::LibrarySubView::Category;
        state.library_tab = crate::view_models::LibraryTab::Series;
        let mut textures = crate::texture_cache::LruTextureCache::new();
        for open in [false, true, false] {
            state.theme_modal_open = open;
            let mut out = ctx.run_ui(egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1540., 850.))),
                ..Default::default()
            }, |ui| {
                renderer.show_with_data(ui, &mut state, 0, 0, &[], &[], &[], &Default::default(), &mut textures);
            });
            out.textures_delta.clear();
            assert_eq!(ctx.data(|d| d.get_temp::<bool>(egui::Id::new("valor_titlebar_has_lib_tabs"))), Some(true));
        }
    }

    #[test]
    fn home_resume_hides_only_during_a_ready_preview() {
        struct Video(bool);
        impl crate::hero_preview::HeroPreviewSource for Video {
            fn ready_for(&self, _: &std::path::Path) -> bool { self.0 }
            fn preview(&mut self, _: &Ui, _: Rect, _: &std::path::Path, _: f64) -> Option<egui::Shape> {
                Some(egui::Shape::Noop)
            }
        }
        let ctx = egui::Context::default();
        let mut state = ShellState::new();
        state.settings_reduce_motion = true;
        let mut textures = crate::texture_cache::LruTextureCache::new();
        let item = sample_item("movie", "Movie", "fp", "F:/Movie.mkv");
        for (ready, playing) in [(false, true), (true, true), (true, false)] {
            state.hero_preview_playing = playing;
            let mut out = ctx.run_ui(egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1280., 800.))),
                ..Default::default()
            }, |ui| {
                crate::showcase::feature(ui, &mut state, &mut textures, &item, None,
                    "Movie", 42., true, Some(&mut Video(ready)));
            });
            out.textures_delta.clear();
            let resume = out.shapes.iter().any(|s| matches!(&s.shape,
                egui::Shape::Text(t) if t.galley.text().contains("Resume")));
            assert_eq!(resume, !(ready && playing));
        }
    }

    #[test]
    fn music_toolbar_switches_tab_and_view_without_opening_search() {
        let ctx = egui::Context::default();
        crate::cnx_theme::install_cnx_fonts(&ctx);
        let tokens = ShellTokens::default();
        let icons = IconRegistry::new();
        let renderer = ShellRenderer::new(&tokens, &icons);
        for width in [300., 420.] {
            let mut state = ShellState::new();
            state.selected_nav = NavItem::Music;
            state.music_tab = 3;
            state.music_inside_list = true;
            let rect = Rect::from_min_size(Pos2::new(10., 10.), vec2(width, 34.));
            let mut frame = |events| {
                let mut output = ctx.run_ui(
                    egui::RawInput {
                        events,
                        ..Default::default()
                    },
                    |ui| {
                        renderer.music_toolbar(ui, &mut state, rect);
                    },
                );
                output.textures_delta.clear();
            };
            frame(vec![]);
            let tab = if width < 376. { 125. } else { 190. };
            for x in [tab, width - 6.] {
                let pos = Pos2::new(x, 27.);
                for pressed in [true, false] {
                    frame(vec![
                        egui::Event::PointerMoved(pos),
                        egui::Event::PointerButton {
                            pos,
                            button: egui::PointerButton::Primary,
                            pressed,
                            modifiers: Default::default(),
                        },
                    ]);
                }
            }
            assert_eq!(state.music_tab, 2);
            assert!(!state.music_inside_list);
            assert!(!state.music_grid);
            assert!(!state.music_play_all);
            assert!(state.active_popup.is_none());
        }
    }

    #[test]
    fn netflix_switch_restores_standard_chrome() {
        let ctx = egui::Context::default();
        crate::cnx_theme::install_cnx_fonts(&ctx);
        let tokens = ShellTokens::default();
        let icons = IconRegistry::new();
        let renderer = ShellRenderer::new(&tokens, &icons);
        let mut state = ShellState::new();
        let mut textures = crate::texture_cache::LruTextureCache::new();
        let items = [sample_item("film", "Test Film", "movie", "F:/Test Film.mkv")];
        for skin in ["amber-dark", "netflix", "amber-dark"] {
            state.settings.skin_id = skin.into();
            let mut out = ctx.run_ui(egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1280.,800.))),
                ..Default::default()
            }, |ui| {
                renderer.show_with_data(ui,&mut state,1,0,&items,&[],&[],&Default::default(),&mut textures);
            });
            let rail = out.shapes.iter().any(|s| matches!(&s.shape,egui::Shape::Rect(r) if r.rect.size()==vec2(48.,300.) && r.rect.center().y==400.));
            out.textures_delta.clear();
            assert_eq!(rail, skin=="netflix");
            let hero = out.shapes.iter().any(|s| matches!(&s.shape,egui::Shape::Rect(r) if r.rect.width()>1150. && (r.rect.height()-560.).abs()<1. && r.corner_radius.nw==22));
            assert_eq!(hero,skin=="netflix");
        }
    }

    #[test]
    fn switching_from_this_pc_to_library_nav_shows_library() {
        for (skin, library_y) in [("amber-dark", 178.), ("netflix", 376.)] {
        let ctx = egui::Context::default();
        crate::cnx_theme::install_cnx_fonts(&ctx);
        let tokens = ShellTokens::from_accent_and_mode("orchid", "dark", false);
        let icons = IconRegistry::new();
        let renderer = ShellRenderer::new(&tokens, &icons);
        let mut state = ShellState::new();
        state.settings.skin_id = skin.into();
        state.selected_nav = NavItem::Library;
        state.library_subview = crate::shell_state::LibrarySubView::Folders;
        ctx.data_mut(|d| d.insert_temp(egui::Id::new("valor_this_pc_main_view"), true));

        let mut textures = crate::texture_cache::LruTextureCache::new();
        let screen = Some(Rect::from_min_size(Pos2::ZERO, vec2(1280.0, 800.0)));
        let mut out0 = ctx.run_ui(
            egui::RawInput {
                screen_rect: screen,
                ..Default::default()
            },
            |ui| {
                let _ = renderer.show_with_data(
                    ui,
                    &mut state,
                    0,
                    0,
                    &[],
                    &[],
                    &[],
                    &std::collections::HashMap::new(),
                    &mut textures,
                );
            },
        );
        out0.textures_delta.clear();

        let click_pos = Pos2::new(
            crate::shell_tokens::dimensions::NAV_WIDTH_COLLAPSED * 0.5,
            library_y,
        );
        for pressed in [true, false] {
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: screen,
                    events: vec![
                        egui::Event::PointerMoved(click_pos),
                        egui::Event::PointerButton {
                            pos: click_pos,
                            button: egui::PointerButton::Primary,
                            pressed,
                            modifiers: egui::Modifiers::NONE,
                        },
                    ],
                    ..Default::default()
                },
                |ui| {
                    let _ = renderer.show_with_data(
                        ui,
                        &mut state,
                        0,
                        0,
                        &[],
                        &[],
                        &[],
                        &std::collections::HashMap::new(),
                        &mut textures,
                    );
                },
            );
            out.textures_delta.clear();
        }
        assert_eq!(state.selected_nav, NavItem::Library);
        assert_eq!(
            state.library_subview,
            crate::shell_state::LibrarySubView::Category
        );
        let this_pc_flag: bool = ctx
            .data(|d| d.get_temp(egui::Id::new("valor_this_pc_main_view")))
            .unwrap_or(false);
        assert!(!this_pc_flag);
        }
    }

    #[test]
    fn centered_search_focus_typing_and_escape_across_skins() {
        for skin in ["netflix", "cnx", "amber-dark", "youtube"] {
            let ctx = egui::Context::default();
            let mut state = ShellState::new();
            state.settings.skin_id = skin.into();
            state.selected_nav = NavItem::Servers;
            let tokens = ShellTokens::default();
            let icons = IconRegistry::new();
            let renderer = ShellRenderer { tokens: &tokens, icons: &icons };
            let mut textures = crate::texture_cache::LruTextureCache::new();
            let screen = Rect::from_min_size(Pos2::ZERO, vec2(960., 600.));
            state.music_search.push(("Severance theme".into(), "file.flac".into()));
            let ctrl = egui::Modifiers { ctrl: true, command: true, ..Default::default() };
            let key = |key, modifiers| egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers };
            for (frame, events) in [
                vec![],
                vec![key(Key::K, ctrl), egui::Event::ModifiersChanged(Default::default())],
                vec![egui::Event::ModifiersChanged(egui::Modifiers::default()), egui::Event::Text("Severance".into())],
                vec![egui::Event::ModifiersChanged(ctrl), key(Key::K, ctrl)],
                vec![key(Key::Escape, egui::Modifiers::default())],
            ].into_iter().enumerate() {
                let mut out = ctx.run_ui(egui::RawInput {
                    screen_rect: Some(screen),
                    events, ..Default::default()
                }, |ui| {
                    renderer.show_with_data(ui, &mut state, 0, 0, &[], &[], &[],
                        &std::collections::HashMap::new(), &mut textures);
                });
                out.textures_delta.clear();
                if frame == 1 {
                    assert_eq!(state.active_popup, Some(ActivePopupMenu::SmallSearch), "{skin}");
                    assert_eq!(ctx.memory(|m| m.focused()), Some(egui::Id::new("centered_library_search")), "{skin}");
                    assert!(!state.network_search_open);
                }
                if frame == 2 {assert_eq!(state.search_query, "Severance", "{skin}");}
                if frame == 3 {
                    let slot: Rect = ctx.data(|d| d.get_temp(egui::Id::new("valor_search_bar_rect"))).unwrap();
                    assert!(slot.width() <= 462. && slot.height() <= 36., "{skin} {slot:?}");
                    let bottom: f32 = ctx.data(|d| d.get_temp(egui::Id::new("search_result_bottom"))).unwrap();
                    assert!(bottom < 330., "{skin} search ends at {bottom}");
                    assert!(out.shapes.iter().any(|s| matches!(&s.shape,egui::Shape::Text(t)
                        if t.galley.text() == "Severance theme" && t.galley.size().y <= 20.)), "{skin}");
                    assert_eq!(state.active_popup, Some(ActivePopupMenu::SmallSearch), "{skin}");
                    assert_eq!(state.search_query, "Severance", "{skin}");
                }
                if frame == 4 {
                    assert!(state.active_popup.is_none(), "{skin}");
                    assert!(state.search_dropdown_dismissed);
                }
            }
        }
    }

    #[test]
    fn network_page_renders_and_search_dropdown_keeps_library_intact() {
        let mut state = ShellState::new();
        state.selected_nav = NavItem::Servers;
        state.search_query = "Severance".to_string();
        state.discovered_valor_peers.push(crate::shell_state::DiscoveredValorPeer {
            device_id: "dev_test_1".into(),
            name: "LivingRoomPC".into(),
            base_url: "http://192.168.1.25:9472".into(),
            open_count: 5,
            protected_count: 2,
        });

        let mut ep1 = sample_item("e1", "Good News About Hell", "fp_sev_1", "http://192.168.1.25:9472/api/valor/stream/e1");
        ep1.series_id = Some("Severance".into());
        ep1.season_number = Some(1);
        ep1.episode_number = Some(1);
        let mov = sample_item("m1", "Heat 1995 Extended Director Cut", "fp_mov_1", "F:\\Movies\\Heat.mkv");

        let mut positions = std::collections::HashMap::new();
        positions.insert(
            "fp_sev_1".to_string(),
            PlaybackPosition {
                fingerprint: "fp_sev_1".to_string(),
                position_secs: 640.0,
                duration_secs: 3200.0,
                completed: false,
                updated_at: Utc::now(),
            },
        );

        let ctx = egui::Context::default();
        crate::cnx_theme::install_cnx_fonts(&ctx);
        let tokens = ShellTokens::default();
        let icons = IconRegistry::new();
        let renderer = ShellRenderer { tokens: &tokens, icons: &icons };
        let mut textures = crate::texture_cache::LruTextureCache::new();
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(1280.0, 720.0));
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            },
            |ui| {
                let _ = renderer.show_with_data(
                    ui,
                    &mut state,
                    2,
                    0,
                    &[ep1.clone(), mov.clone()],
                    &[],
                    &[],
                    &positions,
                    &mut textures,
                );
            },
        );
        out.textures_delta.clear();
        assert_eq!(out.pixels_per_point > 0.0, true);
        assert_eq!(state.selected_nav, NavItem::Servers);
        assert_eq!(state.library_cache.active_items.len(), 2);
    }

    #[test]
    fn share_rule_dropdowns_start_collapsed_and_search_accepts_keyboard_selection() {
        let ctx = egui::Context::default();
        let mut state = ShellState::new();
        state.open_share_modal("folder", "");
        let files = [
            sample_item("1", "A", "a", "Movies/Drama/One.mkv"),
            sample_item("2", "B", "b", "Movies/Drama Two/Two.mkv"),
        ];
        let tokens = ShellTokens::default();
        for frame in 0..6 {
            let mut input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(960., 720.))),
                ..Default::default()
            };
            if frame == 2 { input.events.push(egui::Event::Text("drama mov".into())); }
            if frame == 3 || frame == 4 {
                input.events.push(egui::Event::Key {
                    key: if frame == 3 { Key::ArrowDown } else { Key::Enter },
                    physical_key: None, pressed: true, repeat: false, modifiers: Default::default(),
                });
            }
            let mut result = ctx.run_ui(input, |ui| {
                share_rule::show(ui.ctx(), &mut state, &files, &tokens, &mut ShellAction::None);
            });
            result.textures_delta.clear();
            if frame == 5 {
                let labels: Vec<_> = result.shapes.iter().filter_map(|s| match &s.shape {
                    egui::Shape::Text(t) => Some(t.galley.text()),
                    _ => None,
                }).collect();
                for selected in ["Folder and subfolders", "Anyone on this network", "Always"] {
                    assert!(labels.contains(&selected), "{labels:?}");
                }
                for hidden in ["Entire library", "Require password", "24 hours"] {
                    assert!(!labels.contains(&hidden));
                }
            }
        }
        let draft = state.share_modal.as_ref().unwrap();
        assert_eq!(draft.target_path, "Movies/Drama Two");
        assert!(!draft.choosing);
    }

    #[test]
    fn share_rule_search_selects_only_local_folders_and_preserves_access() {
        let ctx = egui::Context::default();
        let mut state = ShellState::new();
        state.root_folders = vec![FolderTreeNode::new("Movies".into())];
        state.open_share_modal("folder", "");
        let draft = state.share_modal.as_mut().unwrap();
        draft.query = "drAMA".into();
        draft.access = "password".into();
        draft.duration_mins = 60;
        let files = [
            sample_item("1", "A", "a", "Movies/Drama/One.mkv"),
            sample_item("2", "B", "b", "Movies/Drama/Two.mkv"),
            sample_item("3", "C", "c", "https://peer/Drama/remote.mp4"),
        ];
        let tokens = ShellTokens::default();
        let mut hit = None;
        for frame in 0..6 {
            let mut input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(960., 720.))),
                ..Default::default()
            };
            if frame >= 3 {
                let pos = hit.expect("matching folder should be selectable");
                input.events.push(egui::Event::PointerMoved(pos));
                if frame >= 4 {
                    input.events.push(egui::Event::PointerButton { pos, button: egui::PointerButton::Primary,
                        pressed: frame == 4, modifiers: Default::default() });
                }
            }
            let mut result = ctx.run_ui(input, |ui| {
                share_rule::show(ui.ctx(), &mut state, &files, &tokens, &mut ShellAction::None);
            });
            result.textures_delta.clear();
            for shape in result.shapes {
                if let egui::Shape::Text(t) = shape.shape {
                    if t.galley.text() == "Movies/Drama" {
                        hit = Some(t.pos + t.galley.size() * 0.5);
                    }
                }
            }
        }
        let draft = state.share_modal.as_ref().unwrap();
        assert!(!draft.choosing);
        assert_eq!(draft.target_path, "Movies/Drama");
        assert_eq!(draft.candidates.as_ref().unwrap().len(), 2);
        assert_eq!(draft.access, "password");
        assert_eq!(draft.duration_mins, 60);
    }

    #[test]
    fn arke_this_pc_tabs_navigation_and_direct_share_modal_render_cleanly() {
        let mut state = ShellState::new();
        state.selected_nav = NavItem::Library;
        state.library_subview = crate::shell_state::LibrarySubView::Folders;
        let root_p = PathBuf::from(r"F:\Movies");
        let sub_p = PathBuf::from(r"F:\Movies\Action");
        state.root_folders.push(FolderTreeNode::new(root_p.clone()));
        state.navigate_this_pc(Some(root_p.clone()));
        state.navigate_this_pc(Some(sub_p.clone()));
        assert_eq!(state.selected_folder.as_ref(), Some(&sub_p));
        assert_eq!(state.go_back_this_pc(), Some(Some(root_p.clone())));
        assert_eq!(state.go_forward_this_pc(), Some(Some(sub_p.clone())));
        state.open_this_pc_tab(None);
        assert_eq!(state.this_pc_tabs.len(), 2);
        state.switch_this_pc_tab(0);
        assert_eq!(state.selected_folder.as_ref(), Some(&sub_p));
        state.open_share_modal("folder", r"F:\Movies\Action");
        assert!(state.share_modal.is_some());

        let mov = sample_item("m1", "Heat", "fp_heat", r"F:\Movies\Action\Heat.mkv");
        let ctx = egui::Context::default();
        crate::cnx_theme::install_cnx_fonts(&ctx);
        ctx.data_mut(|d| d.insert_temp(egui::Id::new("valor_this_pc_main_view"), false));
        let tokens = ShellTokens::default();
        let icons = IconRegistry::new();
        let renderer = ShellRenderer { tokens: &tokens, icons: &icons };
        let mut textures = crate::texture_cache::LruTextureCache::new();
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(1280.0, 720.0));
        for mode in [
            crate::shell_state::ThisPcViewMode::Details,
            crate::shell_state::ThisPcViewMode::Icons,
            crate::shell_state::ThisPcViewMode::Columns,
            crate::shell_state::ThisPcViewMode::Tiles,
        ] {
            state.this_pc_view = mode;
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(screen),
                    ..Default::default()
                },
                |ui| {
                    let _ = renderer.show_with_data(
                        ui,
                        &mut state,
                        1,
                        0,
                        &[mov.clone()],
                        &[],
                        &[],
                        &std::collections::HashMap::new(),
                        &mut textures,
                    );
                },
            );
            out.textures_delta.clear();
        }
        assert!(state.share_modal.is_some());
    }

    #[test]
    fn this_pc_shows_connected_servers_as_folders_and_sidebar_shortcuts() {
        let mut state = ShellState::new();
        state.selected_nav = NavItem::Library;
        state.library_subview = crate::shell_state::LibrarySubView::Folders;
        state.root_folders.clear();
        state.settings.media_servers.clear();
        state.settings.media_servers.push(valor_core::settings::MediaServerConfig {
            id: "srv1".into(),
            device_id: String::new(),
            kind: "valor".into(),
            name: "Nordic Beacon 22".into(),
            base_url: "http://192.168.31.10:9472".into(),
            token: String::new(),
            user_id: String::new(),
            username: String::new(),
            password: String::new(),
            auto_sync: true,
            last_seen_at: 0,
        });
        state.set_server_connected("srv1", true);
        state.all_remote_items.push(crate::shell_state::ServerMediaItem {
            id: "e1".into(),
            server_id: "srv1".into(),
            server_name: "Nordic Beacon 22".into(),
            server_kind: "valor".into(),
            lib_id: "libA".into(),
            lib_name: "F:\\".into(),
            title: "Between Steps".into(),
            kind: "Episode".into(),
            series_name: Some("Between Steps".into()),
            season_number: Some(1),
            episode_number: Some(3),
            duration_secs: 2400.0,
            size_bytes: 0,
            width: Some(1920),
            height: Some(1080),
            video_codec: None,
            audio_codec: None,
            thumb_url: None,
            year: None,
            source_unavailable: false,
            stream_url: "http://192.168.31.10:9472/api/valor/stream/e1".into(),
            fingerprint: "fp_remote_1".into(),
            resolutions: vec![],
            file_name: None,
            folder: None,
            tmdb_id: None,
            imdb_id: None,
            media_kind: None,
            is_hdr: None,
            audio_languages: Vec::new(),
            subtitle_languages: Vec::new(),
            bitrate_kbps: None,
            container: None,
            episode_title: None,
            season_episode_count: None,
            series_episode_total: None,
            genres: Vec::new(),
            tmdb_rating: None,
            quality_ladder: Vec::new(),
            detail_path: None,
        });
        let mut peer = state.all_remote_items[0].clone();
        peer.folder = Some("Shows/Between Steps/Season 1".into());
        assert_eq!(peer.folder_remainder("Shows"), Some("Between Steps/Season 1"));
        assert_eq!(peer.folder_remainder("Show"), None);
        assert_eq!(peer.folder_remainder("Shows/Between Steps/Season 1"), Some(""));
        assert!(peer.matches_stream(&format!("{}?st=new&quality=auto", peer.stream_url)));
        assert!(!peer.matches_stream(&format!("{}2", peer.stream_url)));
        peer.title = peer.fingerprint.clone();
        assert_eq!(peer.playback_title(), "Between Steps · S01E03");
        state.navigate_this_pc(Some("valor-server://srv1/Shows/Between Steps/Season 1".into()));
        assert_eq!(state.go_up_this_pc(), Some(Some("valor-server://srv1/Shows/Between Steps".into())));
        let mut remote_mi = sample_item(
            "srv:srv1:e1",
            "Between Steps",
            "srv:srv1:e1",
            "http://192.168.31.10:9472/api/valor/stream/e1",
        );
        remote_mi.size_bytes = 0;
        remote_mi.duration = 2400.0;
        remote_mi.height = Some(1080);

        let srv_p = PathBuf::from("valor-server://srv1");
        let lib_p = PathBuf::from("valor-server://srv1/libA");
        assert_eq!(
            crate::shell_state::parse_server_folder_path(&lib_p),
            Some(("srv1".into(), Some("libA".into())))
        );
        assert_eq!(state.server_folder_title(Some(&srv_p)), "Nordic Beacon 22");
        assert_eq!(state.server_folder_title(Some(&lib_p)), "F:\\");

        state.navigate_this_pc(Some(srv_p.clone()));
        state.navigate_this_pc(Some(lib_p.clone()));
        assert_eq!(state.go_up_this_pc(), Some(Some(srv_p.clone())));
        assert_eq!(state.go_up_this_pc(), Some(None));

        let ctx = egui::Context::default();
        crate::cnx_theme::install_cnx_fonts(&ctx);
        ctx.data_mut(|d| d.insert_temp(egui::Id::new("valor_this_pc_main_view"), true));
        let tokens = ShellTokens::default();
        let icons = IconRegistry::new();
        let renderer = ShellRenderer { tokens: &tokens, icons: &icons };
        let mut textures = crate::texture_cache::LruTextureCache::new();
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(1280.0, 720.0));

        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            },
            |ui| {
                let _ = renderer.show_with_data(
                    ui,
                    &mut state,
                    1,
                    0,
                    &[remote_mi.clone()],
                    &[],
                    &[],
                    &std::collections::HashMap::new(),
                    &mut textures,
                );
            },
        );
        out.textures_delta.clear();
        assert_eq!(state.folder_cache.folder_cards.len(), 1);
        assert_eq!(state.folder_cache.folder_cards[0].name, "Nordic Beacon 22");
        assert_eq!(state.folder_cache.visible_videos.len(), 0);

        state.navigate_this_pc(Some(srv_p));
        let mut out2 = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            },
            |ui| {
                let _ = renderer.show_with_data(
                    ui,
                    &mut state,
                    1,
                    0,
                    &[remote_mi.clone()],
                    &[],
                    &[],
                    &std::collections::HashMap::new(),
                    &mut textures,
                );
            },
        );
        out2.textures_delta.clear();
        assert_eq!(state.folder_cache.visible_videos.len(), 1);
        assert_eq!(state.folder_cache.visible_videos[0].title, "Between Steps");

        state.all_remote_items[0] = peer;
        state.bump_data_revision();
        for (path, child) in [
            ("srv1", Some("Shows")),
            ("srv1/Shows", Some("Between Steps")),
            ("srv1/Shows/Between Steps", Some("Season 1")),
            ("srv1/Shows/Between Steps/Season 1", None),
        ] {
            state.navigate_this_pc(Some(format!("valor-server://{path}").into()));
            let mut frame = ctx.run_ui(egui::RawInput { screen_rect: Some(screen), ..Default::default() }, |ui| {
                let _ = renderer.show_with_data(ui, &mut state, 1, 0, &[remote_mi.clone()],
                    &[], &[], &std::collections::HashMap::new(), &mut textures);
            });
            frame.textures_delta.clear();
            assert_eq!(state.folder_cache.folder_cards.first().map(|c| c.name.as_str()), child);
            assert_eq!(state.folder_cache.visible_videos.len(), usize::from(child.is_none()));
        }
    }
}

#[path = "share_rule.rs"]
mod share_rule;

#[path = "edge_scroll.rs"]
mod edge_scroll;
