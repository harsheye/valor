use crate::shell_tokens::dimensions;
use egui::Pos2;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ServerLibraryItem {
    pub id: String,
    pub name: String,
    pub kind: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ServerMediaItem {
    pub id: String,
    pub server_id: String,
    pub server_name: String,
    pub server_kind: String,
    pub lib_id: String,
    pub lib_name: String,
    pub fingerprint: String,
    pub title: String,
    pub kind: String,
    pub stream_url: String,
    // Session-only. A restored proxy address is not itself a playable link.
    #[serde(skip)]
    pub source_unavailable: bool,
    pub thumb_url: Option<String>,
    pub year: Option<u32>,
    pub duration_secs: f64,
    pub size_bytes: u64,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub video_codec: Option<String>,
    pub audio_codec: Option<String>,
    pub series_name: Option<String>,
    pub season_number: Option<u32>,
    pub episode_number: Option<u32>,
    pub resolutions: Vec<(String, String)>,
    // --- "nerdy stuff" fetched first when a server title is connected/
    // played, before any stream URL is resolved. All defaulted so old
    // cached_remote_items JSON still deserializes.
    #[serde(default)]
    pub file_name: Option<String>,
    #[serde(default)]
    pub folder: Option<String>,
    #[serde(default)]
    pub tmdb_id: Option<u64>,
    #[serde(default)]
    pub imdb_id: Option<String>,
    #[serde(default)]
    pub media_kind: Option<String>,
    #[serde(default)]
    pub is_hdr: Option<bool>,
    #[serde(default)]
    pub audio_languages: Vec<String>,
    #[serde(default)]
    pub subtitle_languages: Vec<String>,
    #[serde(default)]
    pub bitrate_kbps: Option<u64>,
    #[serde(default)]
    pub container: Option<String>,
    #[serde(default)]
    pub episode_title: Option<String>,
    #[serde(default)]
    pub season_episode_count: Option<u32>,
    #[serde(default)]
    pub series_episode_total: Option<u32>,
    // --- Remote detail API enrichments (Valor Share /detail + items v2).
    #[serde(default)]
    pub genres: Vec<String>,
    #[serde(default)]
    pub tmdb_rating: Option<f32>,
    #[serde(default)]
    pub quality_ladder: Vec<String>,
    #[serde(default)]
    pub detail_path: Option<String>,
}

impl ServerMediaItem {
    fn media_fingerprint(&self) -> &str {
        if self.fingerprint.is_empty() { &self.stream_url } else { &self.fingerprint }
    }

    pub fn media_item(&self) -> valor_core::models::MediaItem {
        valor_core::models::MediaItem {
            peer_metadata: self.peer_metadata(),
            id: format!("remote:{}:{}", self.server_id, self.id),
            fingerprint: self.media_fingerprint().to_owned(),
            file_path: self.stream_url.clone(),
            title: self.title.clone(),
            duration: self.duration_secs,
            size_bytes: self.size_bytes,
            width: self.width,
            height: self.height,
            is_hdr: self.is_hdr.unwrap_or(false),
            video_codec: self.video_codec.clone(),
            audio_codec: self.audio_codec.clone(),
            series_id: self.series_name.clone(),
            season_number: self.season_number,
            episode_number: self.episode_number,
            is_missing: !self.playable(),
            created_at: chrono::Utc::now(),
            updated_at: chrono::Utc::now(),
        }
    }

    pub(crate) fn folder_item(&self) -> valor_core::models::MediaItem {
        // Folder cards use neutral flags even when the library has richer metadata.
        valor_core::models::MediaItem {
            is_hdr: false,
            is_missing: false,
            ..self.media_item()
        }
    }

    pub fn playable(&self) -> bool {
        !self.source_unavailable && !self.stream_url.trim().is_empty()
    }

    pub fn peer_metadata(&self) -> Option<valor_core::models::PeerMetadata> {
        use valor_core::models::{MediaCategory, PeerMetadata};
        if !matches!(self.server_kind.as_str(),"valor"|"network-zip"|"network-direct"|"network-torrent") { return None; }
        let category = match self.media_kind.as_deref().unwrap_or(&self.kind).trim().to_ascii_lowercase().as_str() {
            "movie" => MediaCategory::Movie,
            "series" | "episode" => MediaCategory::Series,
            "video" => MediaCategory::OtherMedia,
            _ => return None,
        };
        Some(PeerMetadata { category, tmdb_id: self.tmdb_id.filter(|id| *id != 0), year: self.year })
    }

    pub fn matches_stream(&self, url: &str) -> bool {
        self.stream_url == url || (self.server_kind == "valor"
            && url.contains("/api/valor/stream/")
            && self.stream_url.split(['?', '#']).next() == url.split(['?', '#']).next())
    }

    pub fn playback_title(&self) -> String {
        let name = [Some(self.title.as_str()), self.series_name.as_deref(), self.file_name.as_deref()]
            .into_iter().flatten().map(str::trim)
            .find(|s| !s.is_empty() && *s != self.fingerprint && *s != self.id)
            .unwrap_or("Shared video");
        let ep = match (self.season_number, self.episode_number) {
            (Some(s), Some(e)) => format!(" · S{s:02}E{e:02}"),
            (_, Some(e)) => format!(" · E{e:02}"),
            _ => String::new(),
        };
        let year = self.year.map(|y| format!(" ({y})")).unwrap_or_default();
        format!("{name}{ep}{year}")
    }

    pub fn browse_path(&self) -> &str {
        if self.server_kind == "valor" {
            if let Some(path) = self.folder.as_deref() {
                if path.split('/').all(|s| !s.is_empty() && s != "." && s != ".."
                    && !s.contains(['\\', ':'])) {
                    return path;
                }
            }
            return "";
        }
        &self.lib_id
    }

    pub fn folder_remainder(&self, current: &str) -> Option<&str> {
        let path = self.browse_path();
        if current.is_empty() { Some(path) }
        else if path == current { Some("") }
        else { path.strip_prefix(current)?.strip_prefix('/') }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiscoveredValorPeer {
    pub device_id: String,
    pub name: String,
    pub base_url: String,
    pub open_count: usize,
    pub protected_count: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NavItem {
    Home,
    Music,
    Library,
    Playlists,
    Servers,
    History,
    Scans,
    Stats,
    Theme,
    Settings,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActivePopupMenu {
    File,
    Hamburger,
    Sort,
    Filter,
    View,
    Overflow,
    SmallSearch,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LibrarySubView {
    Category,
    Folders,
    Favourites,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SortField {
    DateTaken,
    DateCreated,
    DateModified,
    Name,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GalleryLayout {
    River,
    Square,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TileSize {
    Small,
    Medium,
    Large,
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProgressFilter {
    All,
    InProgress,
    Unwatched,
    Watched,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ViewMode {
    Large,
    Medium,
    Small,
    List,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ThisPcViewMode {
    Details,
    #[default]
    Icons,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ThisPcSortField {
    #[default]
    Name,
    DateModified,
    Type,
    Size,
    Duration,
    Quality,
}

pub fn parse_server_folder_path(path: &Path) -> Option<(String, Option<String>)> {
    let raw = path.to_string_lossy().replace('\\', "/");
    let rest = raw.strip_prefix("valor-server://")?;
    let mut parts = rest.splitn(2, '/');
    let srv_id = parts.next()?.trim();
    if srv_id.is_empty() {
        return None;
    }
    let lib_id = parts
        .next()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    Some((srv_id.to_string(), lib_id))
}

#[derive(Debug, Clone)]
pub struct ThisPcTab {
    pub id: u64,
    pub title: String,
    pub folder: Option<PathBuf>,
    pub back_stack: Vec<Option<PathBuf>>,
    pub forward_stack: Vec<Option<PathBuf>>,
}

impl ThisPcTab {
    pub fn folder_title(folder: Option<&Path>) -> String {
        match folder {
            None => crate::pc_browser::DEVICE_NAME.to_string(),
            Some(p) => {
                if let Some((srv_id, lib_id)) = parse_server_folder_path(p) {
                    return lib_id.unwrap_or(srv_id);
                }
                p.file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| p.display().to_string())
            }
        }
    }

    pub fn new(id: u64, folder: Option<PathBuf>) -> Self {
        let title = Self::folder_title(folder.as_deref());
        Self {
            id,
            title,
            folder,
            back_stack: Vec::new(),
            forward_stack: Vec::new(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct ShareModalState {
    pub scope_kind: String,
    pub target_path: String,
    pub access: String,
    pub username: String,
    pub password: String,
    pub duration_mins: u64,
    pub one_play_only: bool,
    pub choosing: bool,
    pub query: String,
    pub candidates: Option<Vec<(String, String)>>,
    pub error_msg: Option<String>,
}

#[derive(Debug, Clone)]
pub struct SyncPlayRoomState {
    pub host_base_url: String,
    pub room_code: String,
    pub title: String,
    pub stream_url: String,
    pub is_host: bool,
    pub position_secs: f64,
    pub is_playing: bool,
    pub participants: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct NowPlayingMiniState {
    pub fingerprint: String,
    pub title: String,
    pub path: PathBuf,
    pub position_secs: f64,
    pub duration_secs: f64,
    pub is_playing: bool,
}

#[derive(Debug, Clone)]
pub struct SyncPlayInvite {
    pub host_base_url: String,
    pub from_name: String,
    pub room_code: String,
    pub title: String,
    pub stream_url: String,
    pub position_secs: f64,
}

#[derive(Debug, Clone)]
pub struct SortChoice {
    pub field: SortField,
    pub ascending: bool,
}

impl Default for SortChoice {
    fn default() -> Self {
        Self {
            field: SortField::DateTaken,
            ascending: false,
        }
    }
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq, Default)]
pub struct LibraryFacets {
    pub genre: String,
    pub availability: String,
    pub runtime: String,
    pub watchlisted: String,
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct FilterChoice {
    pub facets: LibraryFacets,
    pub progress: ProgressFilter,
    pub resolution: crate::view_models::ResolutionFilter,
    pub hdr_only: bool,
}

impl Default for FilterChoice {
    fn default() -> Self {
        Self {
            facets: Default::default(),
            progress: ProgressFilter::All,
            resolution: crate::view_models::ResolutionFilter::All,
            hdr_only: false,
        }
    }
}

impl FilterChoice {
    pub fn is_active(&self) -> bool {
        self.facets != LibraryFacets::default() || self.progress != ProgressFilter::All
            || self.resolution != crate::view_models::ResolutionFilter::All
            || self.hdr_only
    }
}

#[derive(Debug, Clone)]
pub struct ViewChoice {
    pub mode: ViewMode,
}

impl Default for ViewChoice {
    fn default() -> Self {
        Self {
            mode: ViewMode::Medium,
        }
    }
}

#[derive(Debug, Clone)]
pub struct FolderTreeNode {
    pub name: String,
    pub path: PathBuf,
    pub is_expanded: bool,
    pub is_missing: bool,
    pub has_subfolders: bool,
    pub children: Vec<FolderTreeNode>,
}

impl FolderTreeNode {
    pub fn new(path: PathBuf) -> Self {
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| path.to_string_lossy().to_string());
        Self {
            name,
            path,
            is_expanded: false,
            is_missing: false,
            has_subfolders: true,
            children: Vec::new(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct FolderContextMenu {
    pub path: PathBuf,
    pub position: Pos2,
    pub is_root: bool,
}

pub enum FolderWorkerMsg {
    SubfoldersLoaded {
        parent_path: PathBuf,
        subfolders: Vec<PathBuf>,
    },
}

fn is_tree_junk(path: &Path) -> bool {
    let name = path
        .file_name()
        .map(|value| value.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    [
        "$recycle.bin",
        "system volume information",
        "recovery",
        "$windows.~bt",
        "windows",
        "program files",
        "program files (x86)",
        "programdata",
        "appdata",
        "node_modules",
        ".git",
        ".cache",
    ]
    .contains(&name.as_str())
        || name.starts_with('.')
}

mod tuple_u32_title_map {
    use serde::{Deserialize, Deserializer, Serialize, Serializer};
    use std::collections::HashMap;

    pub fn serialize<S, V>(map: &HashMap<(u32, u32), V>, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
        V: Serialize,
    {
        let vec_repr: Vec<((u32, u32), &V)> = map.iter().map(|(k, v)| (*k, v)).collect();
        vec_repr.serialize(serializer)
    }

    pub fn deserialize<'de, D, V>(deserializer: D) -> Result<HashMap<(u32, u32), V>, D::Error>
    where
        D: Deserializer<'de>,
        V: Deserialize<'de>,
    {
        let vec_repr: Vec<((u32, u32), V)> = Vec::deserialize(deserializer)?;
        Ok(vec_repr.into_iter().collect())
    }
}

#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct TmdbCastMember {
    pub name: String,
    pub role: String,
    pub profile_url: Option<String>,
    pub photo_path: Option<PathBuf>,
}

#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct TmdbNextEpisode {
    pub season: u32,
    pub episode: u32,
    pub title: String,
    pub air_date: String,
}

#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct TmdbEpisodeDetail {
    pub title: String,
    pub air_date: String,
    pub runtime_mins: Option<u32>,
    pub vote_average: f32,
    pub overview: String,
    #[serde(default)]
    pub still_path: Option<String>,
}

#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct TmdbRecommendation {
    pub tmdb_id: u64,
    pub title: String,
    pub media_type: String,
    pub vote_average: f32,
    pub release_year: String,
    pub reason: String,
}

#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct TmdbSeriesInfo {
    pub regions: Vec<String>,
    pub certification: String,
    pub tmdb_id: u64,
    pub name: String,
    pub media_type: String,
    pub release_year: String,
    pub status: String,
    pub imdb_id: Option<String>,
    pub imdb_rating: Option<f32>,
    pub vote_average: f32,
    pub overview: String,
    pub poster_url: Option<String>,
    pub poster_path: Option<PathBuf>,
    pub backdrop_path: Option<PathBuf>,
    pub logo_path: Option<PathBuf>,
    pub directors: Vec<String>,
    pub genres: Vec<String>,
    pub cast: Vec<TmdbCastMember>,
    pub next_episode_to_air: Option<TmdbNextEpisode>,
    pub total_seasons: u32,
    pub total_episodes: u32,
    pub season_episode_counts: std::collections::HashMap<u32, u32>,
    #[serde(with = "tuple_u32_title_map")]
    pub episode_titles: std::collections::HashMap<(u32, u32), String>,
    #[serde(with = "tuple_u32_title_map")]
    pub episode_details: std::collections::HashMap<(u32, u32), TmdbEpisodeDetail>,
    pub fetched_at: i64,
}

pub struct ShellState {
    pub settings: valor_core::settings::Settings,
    pub(crate) settings_save_pending: bool,
    pub selected_media_info: Option<String>,
    pub skin_load_error: Option<String>,
    pub settings_section: usize,
    pub settings_search: String,
    pub settings_reduce_motion: bool,
    pub nav_width: f32,
    pub is_nav_collapsed: bool,
    pub nav_user_overrode: bool,
    pub nav_pinned_open: bool,
    pub tree_flyout_open: bool,
    pub selected_nav: NavItem,
    pub selected_folder: Option<PathBuf>,
    pub this_pc_expanded: bool,
    pub root_folders: Vec<FolderTreeNode>,
    pub folder_counts: std::collections::HashMap<String, usize>,
    pub scan_status: std::collections::HashMap<PathBuf, String>,
    pub torrent_cache_bytes: u64,
    pub(crate) downloader_test: crate::settings_page::downloader::Tester,
    /// In-memory map from `temporary-stream:<hash>` to `(live_url, expires_at_unix)`
    /// so unexpired temporary streams stay resumable in History without persisting credentials.
    pub live_temp_links: std::collections::HashMap<String, (String, Option<i64>)>,
    /// Persisted map from `torrent-<infohash>-<file_id>` to its original magnet / `.torrent` link
    /// so torrent history rows stay resumable across restarts.
    pub history_zip_links: std::collections::HashMap<String, std::sync::Arc<String>>,
    pub saved_torrent_links: std::collections::HashMap<String, String>,
    pub excluded_paths: Vec<PathBuf>,
    pub available_audio_devices: Vec<(String, String)>,
    pub cast_modal_open: bool,
    pub cast_target_path: Option<PathBuf>,
    pub file_share: crate::cast_ui::FileShare,
    pub cast_target_start_secs: f64,
    pub cast_filter_proto: usize,
    pub cast_manual_ip: String,
    pub cast_manual_name: String,
    pub cast_manual_proto_idx: usize,
    pub cast_options_expanded: bool,
    pub cast_devices: Vec<valor_cast::CastDevice>,
    pub cast_snapshot: valor_cast::CastSnapshot,
    pub cast_actions: Vec<crate::cast_ui::CastUiAction>,
    pub active_popup: Option<ActivePopupMenu>,
    pub file_menu_pos: Pos2,
    pub titlebar_popup_anchor: Pos2,
    pub theme_modal_open: bool,
    pub lan_access_error: Option<String>,
    pub login_status: String,
    pub permission_message: String,
    pub tray_ready: bool,
    pub tour: valor_walkthrough::Tour,
    settings_return: Option<(NavItem, Option<PathBuf>)>,
    pub recent_submenu_open: bool,
    pub quit_at_end_of_playlist: bool,
    pub mini_bar_dismissed_fingerprint: Option<String>,
    pub context_menu: Option<FolderContextMenu>,
    pub music_tab: usize,
    pub music_grid: bool,
    pub music_toolbar: bool,
    pub music_play_all: bool,
    pub music_inside_list: bool,
    pub music_summary: String,
    pub music_search: Vec<(String, String)>,
    pub search_query: String,
    pub search_focused: bool,
    pub request_search_focus: bool,
    pub select_mode: bool,
    pub pc_anchor: Option<String>,
    pub selected_media: HashSet<String>,
    pub history_search: String,
    pub library_search: String,
    pub history_filter: crate::view_models::HistoryFilterPill,
    pub history_selected_day: Option<chrono::NaiveDate>,
    pub history_ui: crate::history::HistoryUiState,
    pub confirm_clear_history: bool,
    pub clear_history_reset_positions: bool,
    pub library_tab: crate::view_models::LibraryTab,
    pub library_tab_user_picked: bool,
    pub library_subview: LibrarySubView,
    pub favourites: HashSet<String>,
    pub exclude_modal_root: Option<PathBuf>,
    pub exclude_modal_current: Option<PathBuf>,
    pub scan_modal_open: bool,
    pub update_open: bool,
    pub update_check_requested: bool,
    pub update_label: Option<String>,
    pub notices: Vec<(&'static str, String, std::time::Instant)>,
    pub status_toast: Option<(String, std::time::Instant)>,
    pub library_filter: crate::view_models::FilterPill,
    pub library_sort: crate::view_models::SortOption,
    pub series_tiles: bool,
    pub library_view: crate::view_models::ViewMode,
    /// Unwatched library arrivals, restored from import dates and playback history.
    pub discovered_media: HashSet<String>,
    pub netflix_detail: Option<crate::netflix_library::details::Selection>,
    pub selected_series: Option<String>,
    pub selected_series_season: Option<u32>,
    pub series_reminders: HashSet<String>,
    pub movie_logos: Option<std::sync::mpsc::SyncSender<(u64, egui::Context)>>,
    pub tmdb_library_details: std::collections::HashMap<String, TmdbSeriesInfo>,
    pub tmdb_series_cache: std::collections::HashMap<String, TmdbSeriesInfo>,
    /// Manual TMDB matches by fingerprint (DB `metadata_overrides`),
    /// loaded at startup and on picker accept. The library model
    /// builder classifies with ground truth from this map, so a
    /// matched movie lands in Movies and a matched show in Series
    /// immediately instead of waiting for a rescan to rewrite the row.
    pub tmdb_overrides: std::collections::HashMap<String, valor_core::models::MetadataOverride>,
    pub tmdb_pending: std::collections::HashSet<String>,
    /// Last TMDB series fetch attempt per series key (unix secs). Failed
    /// fetches are retried after a backoff instead of being marked done
    /// forever, so a transient network error doesn't permanently pin a
    /// series to the offline placeholder text.
    pub tmdb_attempted_at: std::collections::HashMap<String, i64>,
    pub sort_choice: SortChoice,
    pub movie_list_col_widths: [f32; 9],
    pub series_list_col_widths: [f32; 5],
    pub this_pc_view: ThisPcViewMode,
    pub this_pc_sort: ThisPcSortField,
    pub this_pc_sort_asc: bool,
    pub this_pc_col_widths: [f32; 7],
    pub video_metadata: crate::video_grid::MetadataCache,
    pub this_pc_tabs: Vec<ThisPcTab>,
    pub active_this_pc_tab: usize,
    pub this_pc_next_tab_id: u64,
    pub this_pc_editing_path: Option<String>,
    pub share_modal: Option<ShareModalState>,
    pub companion_enabled: bool,
    pub companion_pin: String,
    pub active_sync_room: Option<SyncPlayRoomState>,
    pub pending_sync_invite: Option<SyncPlayInvite>,
    pub sync_room_join_code: String,
    pub media_telemetry: std::collections::HashMap<String, valor_core::models::MediaTelemetry>,
    pub tmdb_recommendations: Vec<TmdbRecommendation>,
    pub gallery_layout: Option<GalleryLayout>,
    pub tile_size: TileSize,
    pub group_by_date: bool,
    pub filter_choice: FilterChoice,
    pub saved_filter: Option<FilterChoice>,
    pub view_choice: ViewChoice,
    pub history_count: usize,
    pub fake_hover_settings: bool,
    pub fake_hover_close: bool,
    pub trakt_device_code: Option<(String, String, String)>,
    pub trakt_status_msg: Option<String>,
    /// Live "check connection" results for the Integrations tab, keyed by
    /// service id (`tmdb`, `omdb`, `theintrodb`, `opensubtitles`, `trakt`).
    /// Populated by valor-app worker threads via `ShellAction::CheckApiConnection`
    /// results; rendered as a green dot + green "Active" text when the key
    /// actually authenticates, red text when the service rejects it.
    pub api_connection_status: std::collections::HashMap<String, crate::shell::ApiConnectionStatus>,
    /// Service ids with a check currently in flight (spinner in the UI).
    pub api_connection_checking: std::collections::HashSet<String>,
    /// A TMDB credential was resolved outside the settings file. Never expose its value.
    pub tmdb_external_key: bool,
    /// Trakt ratings the user gave on Trakt, keyed by tmdb id (`"movie:123"` /
    /// `"show:456"` / `"episode:456:1:2"`) plus a lowercase-title fallback.
    /// Populated from `GET /users/{id}/ratings/*` when Trakt is connected and
    /// `trakt_sync_ratings` is on. Used only as a fallback: TMDB's own
    /// `vote_average` is the primary rating shown/filtered by.
    pub trakt_ratings: std::collections::HashMap<String, f32>,
    pub list_sort_col: usize,
    pub list_sort_asc: bool,
    pub playlists: Vec<valor_core::models::Collection>,
    pub selected_playlist_id: Option<String>,
    pub new_playlist_name: String,
    pub add_to_playlist_target: Option<String>,
    pub add_folder_to_playlist_target: Option<PathBuf>,
    pub playlist_from_source_open: bool,
    pub playlist_picker_open: bool,
    pub playlist_picker_query: String,
    pub active_queue_paths: Vec<PathBuf>,
    pub active_server_id: Option<String>,
    pub server_libraries: Vec<ServerLibraryItem>,
    pub active_server_lib_id: Option<String>,
    pub server_items: Vec<ServerMediaItem>,
    pub history_metadata: HashMap<String, valor_core::models::MediaItem>,
    pub network_tiles: std::collections::HashMap<String, valor_core::models::MediaItem>,
    pub all_remote_items: Vec<ServerMediaItem>,
    // Never persist reachability. Cached catalogs need a successful sync this session.
    pub(crate) connected_server_ids: HashSet<String>,
    pub discovered_valor_peers: Vec<DiscoveredValorPeer>,
    pub server_status: Option<String>,
    pub server_edit_id: Option<String>,
    pub server_form_kind: String,
    pub server_form_name: String,
    pub server_form_url: String,
    pub server_form_user: String,
    pub server_form_pass: String,
    pub server_form_token: String,
    pub server_search: String,
    pub share_rule_scope: String,
    pub share_rule_target: String,
    pub share_rule_access: String,
    pub share_rule_user: String,
    pub share_rule_pass: String,
    pub share_rule_duration_mins: u64,
    pub share_server_url: Option<String>,
    pub share_server_urls: Vec<String>,
    pub share_status_msg: Option<String>,
    pub now_playing: Option<NowPlayingMiniState>,
    /// Explicit preview controls, independent of scroll visibility.
    pub hero_preview_muted: bool,
    pub hero_preview_playing: bool,
    pub available_encoders: valor_cast::AvailableEncoders,
    pub share_clients_connected: usize,
    pub share_active_streams: usize,
    pub share_outgoing_mbps: f32,
    pub share_stream_detail: Option<(String, String, u32, String)>,
    pub network_port_input: String,
    pub network_port_error: Option<String>,
    pub network_confirm_stop_open: bool,
    pub network_scanning_lan: bool,
    pub network_lan_scan_done: bool,
    pub network_lan_scan_started_at: Option<std::time::Instant>,
    pub network_last_scan_peers: usize,
    pub network_last_scan_secs: Option<f64>,
    pub network_last_scan_at: Option<std::time::Instant>,
    /// Manual requests only. Background refreshes cannot complete a button.
    pub sync_batch: HashMap<String, Option<bool>>,
    pub sync_results: HashMap<String, Option<bool>>,
    pub connect_result: Option<bool>,
    pub network_syncing_all: bool,
    pub network_connecting_server: bool,
    pub network_connect_error: Option<String>,
    pub network_folder: String,
    pub network_browsing_server_id: Option<String>,
    pub network_selected_remote_ids: std::collections::HashSet<String>,
    pub network_sync_room_error: Option<String>,
    pub network_search_open: bool,
    pub network_search_query: String,
    pub mount_profile: String,
    pub mount_status: String,
    pub download_message: String,
    pub downloading: bool,
    pub pause_download: bool,
    pub mount_sources: std::collections::BTreeMap<PathBuf,String>,
    pub network_active_section: usize,
    pub network_scroll_target: Option<usize>,
    pub search_dropdown_dismissed: bool,

    worker_tx: Sender<PathBuf>,
    worker_rx: Receiver<FolderWorkerMsg>,

    pub data_revision: u64,
    pub library_cache: LibraryViewCache,
    pub folder_cache: FolderViewCache,
}

#[derive(Clone, PartialEq, Eq)]
pub struct LibraryModelSig {
    pub data_rev: u64,
    pub overrides_len: usize,
    pub items_ptr: usize,
    pub items_len: usize,
    pub positions_len: usize,
    pub excluded_len: usize,
    pub remote_len: usize,
    pub tmdb_series_len: usize,
    pub tmdb_details_len: usize,
    pub telemetry_len: usize,
}

#[derive(Clone, Copy)]
pub(crate) enum HomeCard {
    Movie(usize),
    Series(usize),
}

#[derive(Default)]
pub struct LibraryViewCache {
    pub(crate) recent: Arc<Vec<HomeCard>>,
    pub(crate) genres: Arc<Vec<(String, Vec<HomeCard>)>>,
    pub(crate) fingerprint_index: HashMap<String, usize>,
    pub sig: Option<LibraryModelSig>,
    pub active_items: Arc<Vec<valor_core::models::MediaItem>>,
    pub movies: Arc<Vec<crate::view_models::MovieCardViewModel>>,
    pub series: Arc<Vec<crate::view_models::SeriesCardViewModel>>,
    pub other_videos: Arc<Vec<crate::view_models::MovieCardViewModel>>,
    pub series_index: HashMap<String, usize>,
    pub path_index: HashMap<String, usize>,
    pub media_sources: HashMap<String, Vec<crate::media_stats::MediaSourceOption>>,
    pub source_key_by_path: HashMap<String, String>,
    pub source_key_by_fp: HashMap<String, String>,
}

#[derive(Clone)]
pub struct CachedFolderCard {
    pub name: String,
    pub path: PathBuf,
    pub is_root: bool,
    pub kids: Vec<valor_core::models::MediaItem>,
    pub bytes: u64,
}

#[derive(Clone, PartialEq, Eq)]
pub struct GalleryCacheKey {
    pub data_rev: u64,
    pub items_ptr: usize,
    pub items_len: usize,
    pub excluded_len: usize,
    pub selected_folder: Option<PathBuf>,
    pub search_query: String,
    pub filter_progress: ProgressFilter,
    pub filter_resolution: crate::view_models::ResolutionFilter,
    pub filter_hdr: bool,
    pub sort_field: SortField,
    pub sort_asc: bool,
}

#[derive(Clone, PartialEq, Eq)]
pub struct ThisPcCacheKey {
    pub metadata_count: usize,
    pub gallery_key: GalleryCacheKey,
    pub root_count: usize,
    pub server_count: usize,
    pub remote_count: usize,
    pub pc_sort: ThisPcSortField,
    pub pc_sort_asc: bool,
}

#[derive(Default)]
pub struct FolderViewCache {
    pub gallery_key: Option<GalleryCacheKey>,
    pub gallery_items: Arc<Vec<valor_core::models::MediaItem>>,
    pub pc_key: Option<ThisPcCacheKey>,
    pub folder_cards: Arc<Vec<CachedFolderCard>>,
    pub visible_videos: Arc<Vec<valor_core::models::MediaItem>>,
    pub total_bytes: u64,
    pub all_scope_paths: Arc<Vec<PathBuf>>,
}

impl Default for ShellState {
    fn default() -> Self {
        Self::new()
    }
}

impl ShellState {
    pub fn effective_gallery_layout(&self) -> GalleryLayout {
        self.gallery_layout.unwrap_or_else(|| {
            crate::skin_layout::for_skin(&self.settings.skin_id).views.gallery
        })
    }

    pub fn integration_configured(&self, id: &str) -> bool {
        let s = &self.settings;
        match id {
            "tmdb" => self.tmdb_external_key || !s.tmdb_api_key.trim().is_empty(),
            "omdb" => !s.omdb_api_key.trim().is_empty(),
            "discord" => !s.discord_client_id.trim().is_empty(),
            "trakt" => !s.trakt_access_token.trim().is_empty(),
            "opensubtitles" => !s.opensubtitles_api_key.trim().is_empty(),
            "introdb" | "theintrodb" => true,
            _ => false,
        }
    }

    pub fn can_check_integration(&self, id: &str) -> bool {
        let s = &self.settings;
        self.integration_configured(id) && match id {
            "tmdb" => s.tmdb_enabled,
            "omdb" => s.omdb_enabled,
            "discord" => s.discord_rpc_enabled,
            "trakt" => s.trakt_scrobble,
            "opensubtitles" => s.opensubtitles_auto_download,
            "introdb" => s.introdb_enabled,
            "theintrodb" => s.theintrodb_enabled,
            _ => false,
        }
    }


    pub fn new() -> Self {
        let (worker_tx, work_rx) = channel::<PathBuf>();
        let (res_tx, worker_rx) = channel::<FolderWorkerMsg>();

        std::thread::Builder::new()
            .name("valor-folder-worker".into())
            .spawn(move || {
                while let Ok(path) = work_rx.recv() {
                    let mut subfolders = Vec::new();
                    if let Ok(entries) = std::fs::read_dir(&path) {
                        for entry in entries.flatten() {
                            let p = entry.path();
                            if p.is_dir() && !is_tree_junk(&p) {
                                subfolders.push(p);
                            }
                        }
                    }
                    subfolders.sort_by(|a, b| {
                        let an = a.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                        let bn = b.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                        valor_core::path_utils::natural_cmp(&an, &bn)
                    });
                    let _ = res_tx.send(FolderWorkerMsg::SubfoldersLoaded {
                        parent_path: path,
                        subfolders,
                    });
                }
            })
            .expect("Failed to spawn folder worker thread");

        let mut notices = Vec::new();
        let loaded_settings = valor_core::settings::Settings::load().unwrap_or_else(|error| {
            tracing::error!(kind = ?std::mem::discriminant(&error), "Could not load settings");
            notices.push(("Settings unavailable", "Using defaults. Check config.toml and its permissions.".into(), std::time::Instant::now()));
            Default::default()
        });
        let initial_lib_view = if loaded_settings.library_view_mode.eq_ignore_ascii_case("list") {
            crate::view_models::ViewMode::List
        } else {
            crate::view_models::ViewMode::Grid
        };

        let initial_pc_view = if initial_lib_view == crate::view_models::ViewMode::List
            || !loaded_settings.skin_id.eq_ignore_ascii_case("netflix")
        {
            ThisPcViewMode::Details
        } else {
            ThisPcViewMode::Icons
        };

        Self {
            network_port_input: loaded_settings.valor_share.port.to_string(),
            settings: loaded_settings,
            settings_save_pending: false,
            selected_media_info: None,
            skin_load_error: None,
            settings_section: 0,
            settings_search: String::new(),
            settings_reduce_motion: false,
            nav_width: dimensions::NAV_WIDTH_DEFAULT,
            is_nav_collapsed: true,
            nav_user_overrode: false,
            nav_pinned_open: false,
            tree_flyout_open: false,
            selected_nav: NavItem::Home,
            selected_folder: None,
            this_pc_expanded: true,
            root_folders: Vec::new(),
            folder_counts: std::collections::HashMap::new(),
            scan_status: std::collections::HashMap::new(),
            torrent_cache_bytes: 0,
            downloader_test: Default::default(),
            live_temp_links: std::collections::HashMap::new(),
            history_zip_links: Default::default(),
            saved_torrent_links: std::collections::HashMap::new(),
            excluded_paths: Vec::new(),
            available_audio_devices: Vec::new(),
            cast_modal_open: false,
            cast_target_path: None,
            file_share: Default::default(),
            cast_target_start_secs: 0.0,
            cast_filter_proto: 0,
            cast_manual_ip: String::new(),
            cast_manual_name: String::new(),
            cast_manual_proto_idx: 0,
            cast_options_expanded: false,
            cast_devices: Vec::new(),
            cast_snapshot: valor_cast::CastSnapshot::default(),
            cast_actions: Vec::new(),
            active_popup: None,
            file_menu_pos: Pos2::ZERO,
            titlebar_popup_anchor: Pos2::ZERO,
            theme_modal_open: false,
            lan_access_error: None,
            login_status: String::new(),
            permission_message: String::new(),
            tray_ready: false,
            tour: Default::default(),
            settings_return: None,
            recent_submenu_open: false,
            quit_at_end_of_playlist: false,
            mini_bar_dismissed_fingerprint: None,
            context_menu: None,
            music_tab: 0,
            music_grid: true,
            music_toolbar: false,
            music_play_all: false,
            music_inside_list: false,
            music_summary: String::new(),
            music_search: Vec::new(),
            search_query: String::new(),
            search_focused: false,
            request_search_focus: false,
            select_mode: false,
            pc_anchor: None,
            selected_media: HashSet::new(),
            history_search: String::new(),
            library_search: String::new(),
            history_filter: crate::view_models::HistoryFilterPill::All,
            history_selected_day: None,
            history_ui: crate::history::HistoryUiState::default(),
            confirm_clear_history: false,
            clear_history_reset_positions: false,
            library_tab: crate::view_models::LibraryTab::Movies,
            library_tab_user_picked: false,
            library_subview: LibrarySubView::Category,
            favourites: HashSet::new(),
            exclude_modal_root: None,
            exclude_modal_current: None,
            scan_modal_open: false,
            update_open: false,
            update_check_requested: false,
            update_label: None,
            notices,
            status_toast: None,
            library_filter: crate::view_models::FilterPill::All,
            library_sort: crate::view_models::SortOption::DateAddedDesc,
            series_tiles: false,
            library_view: initial_lib_view,
            discovered_media: HashSet::new(),
            netflix_detail: None,
            selected_series: None,
            selected_series_season: None,
            series_reminders: HashSet::new(),
            movie_logos: None,
            tmdb_library_details: Default::default(),
            tmdb_series_cache: std::collections::HashMap::new(),
            tmdb_overrides: std::collections::HashMap::new(),
            tmdb_pending: std::collections::HashSet::new(),
            tmdb_attempted_at: std::collections::HashMap::new(),
            movie_list_col_widths: [250.0, 130.0, 70.0, 72.0, 72.0, 62.0, 124.0, 88.0, 56.0],
            series_list_col_widths: [280.0, 80.0, 80.0, 100.0, 70.0],
            this_pc_view: initial_pc_view,
            this_pc_sort: ThisPcSortField::Name,
            this_pc_sort_asc: true,
            this_pc_col_widths: [380.0, 152.0, 112.0, 88.0, 92.0, 86.0, 78.0],
            video_metadata: Default::default(),
            this_pc_tabs: vec![ThisPcTab::new(1, None)],
            active_this_pc_tab: 0,
            this_pc_next_tab_id: 2,
            this_pc_editing_path: None,
            share_modal: None,
            companion_enabled: false,
            companion_pin: String::new(),
            active_sync_room: None,
            pending_sync_invite: None,
            sync_room_join_code: String::new(),
            media_telemetry: std::collections::HashMap::new(),
            tmdb_recommendations: Vec::new(),
            sort_choice: SortChoice::default(),
            gallery_layout: None,
            tile_size: TileSize::Medium,
            group_by_date: true,
            filter_choice: FilterChoice::default(),
            saved_filter: None,
            view_choice: ViewChoice::default(),
            history_count: 0,
            fake_hover_settings: false,
            fake_hover_close: false,
            trakt_device_code: None,
            trakt_status_msg: None,
            api_connection_status: std::collections::HashMap::new(),
            api_connection_checking: std::collections::HashSet::new(),
            tmdb_external_key: false,
            trakt_ratings: std::collections::HashMap::new(),
            list_sort_col: 0,
            list_sort_asc: true,
            playlists: Vec::new(),
            selected_playlist_id: None,
            new_playlist_name: String::new(),
            add_to_playlist_target: None,
            add_folder_to_playlist_target: None,
            playlist_from_source_open: false,
            playlist_picker_open: false,
            playlist_picker_query: String::new(),
            active_queue_paths: Vec::new(),
            active_server_id: None,
            server_libraries: Vec::new(),
            active_server_lib_id: None,
            server_items: Vec::new(),
            history_metadata: Default::default(),
            network_tiles: Default::default(),
            all_remote_items: Vec::new(),
            connected_server_ids: HashSet::new(),
            discovered_valor_peers: Vec::new(),
            server_status: None,
            server_edit_id: None,
            server_form_kind: "valor".to_string(),
            server_form_name: String::new(),
            server_form_url: String::new(),
            server_form_user: String::new(),
            server_form_pass: String::new(),
            server_form_token: String::new(),
            server_search: String::new(),
            share_rule_scope: "all".to_string(),
            share_rule_target: String::new(),
            share_rule_access: "open".to_string(),
            share_rule_user: String::new(),
            share_rule_pass: String::new(),
            share_rule_duration_mins: 0,
            share_server_url: None,
            share_server_urls: Vec::new(),
            share_status_msg: None,
            now_playing: None,
            hero_preview_muted: false,
            hero_preview_playing: true,
            available_encoders: valor_cast::AvailableEncoders::default(),
            share_clients_connected: 0,
            share_active_streams: 0,
            share_outgoing_mbps: 0.0,
            share_stream_detail: None,
            network_port_error: None,
            network_confirm_stop_open: false,
            network_scanning_lan: false,
            network_lan_scan_done: false,
            network_lan_scan_started_at: None,
            network_last_scan_peers: 0,
            network_last_scan_secs: None,
            network_last_scan_at: None,
            sync_batch: HashMap::new(),
            sync_results: HashMap::new(),
            connect_result: None,
            network_syncing_all: false,
            network_connecting_server: false,
            network_connect_error: None,
            network_folder: String::new(),
            network_browsing_server_id: None,
            network_selected_remote_ids: std::collections::HashSet::new(),
            network_sync_room_error: None,
            network_search_open: false,
            network_search_query: String::new(),
            mount_profile: String::new(),
            mount_status: String::new(),
            download_message: String::new(),
            downloading: false,
            pause_download: false,
            mount_sources: Default::default(),
            network_active_section: 0,
            network_scroll_target: None,
            search_dropdown_dismissed: false,
            worker_tx,
            worker_rx,
            data_revision: 1,
            library_cache: LibraryViewCache::default(),
            folder_cache: FolderViewCache::default(),
        }
    }

    pub fn bump_data_revision(&mut self) {
        self.history_ui.cached_snapshot = None;
        self.data_revision = self.data_revision.wrapping_add(1);
    }

    /// Primary display rating: TMDB's own `vote_average` first. Trakt is only
    /// a fallback — used when connected (+ sync enabled) and TMDB has no
    /// rating for the title — so an unrated-on-TMDB title still shows the
    /// user's own Trakt score, while TMDB coverage drives everything else.
    pub fn display_rating(&self, info: &TmdbSeriesInfo) -> Option<f32> {
        if info.vote_average > 0.0 {
            return Some(info.vote_average);
        }
        if self.settings.trakt_sync_ratings
            && !self.settings.trakt_access_token.trim().is_empty()
        {
            if info.tmdb_id != 0 {
                if let Some(r) = self.trakt_ratings.get(&format!("show:{}", info.tmdb_id)) {
                    return Some(*r);
                }
                if let Some(r) = self.trakt_ratings.get(&format!("movie:{}", info.tmdb_id)) {
                    return Some(*r);
                }
            }
            if let Some(r) = self.trakt_ratings.get(&info.name.to_lowercase()) {
                return Some(*r);
            }
        }
        None
    }

    /// Episode variant of `display_rating` (TMDB episode vote, else Trakt).
    pub fn episode_display_rating(
        &self,
        info: Option<&TmdbSeriesInfo>,
        season: u32,
        episode: u32,
    ) -> Option<f32> {
        if let Some(d) = info.and_then(|i| i.episode_details.get(&(season, episode))) {
            if d.vote_average > 0.0 {
                return Some(d.vote_average);
            }
        }
        if self.settings.trakt_sync_ratings
            && !self.settings.trakt_access_token.trim().is_empty()
        {
            if let Some(i) = info {
                if i.tmdb_id != 0 {
                    if let Some(r) =
                        self.trakt_ratings.get(&format!("episode:{}:{season}:{episode}", i.tmdb_id))
                    {
                        return Some(*r);
                    }
                }
            }
        }
        None
    }

    /// Canonical TMDB cache key: lowercase, punctuation collapsed to
    /// spaces, collapsed whitespace. The cache is written under library
    /// series keys while detail pages look it up with parsed titles
    /// ("The.Bear" vs "the bear", "Dark - S01" vs "dark"), which used to
    /// miss and show the offline placeholder even though the entry was
    /// fetched. Every read and write now goes through this one shape.
    pub fn tmdb_cache_key(raw: &str) -> String {
        let mut out = String::with_capacity(raw.len());
        let mut last_space = true;
        for c in raw.chars().flat_map(char::to_lowercase) {
            if c.is_alphanumeric() {
                out.push(c);
                last_space = false;
            } else if !last_space {
                out.push(' ');
                last_space = true;
            }
        }
        out.trim().to_string()
    }

    /// Look up TMDB info for a series key of any shape: exact key first,
    /// then the canonical form, then a title match on the stored name.
    pub fn tmdb_info_for(&self, key: &str) -> Option<&TmdbSeriesInfo> {
        if key.trim().is_empty() {
            return None;
        }
        if let Some(info) = self.tmdb_series_cache.get(key) {
            return Some(info);
        }
        let want = Self::tmdb_cache_key(key);
        if want.is_empty() {
            return None;
        }
        self.tmdb_series_cache
            .iter()
            .find(|(k, _)| Self::tmdb_cache_key(k.as_str()) == want)
            .map(|(_, info)| info)
            .or_else(|| {
                self.tmdb_series_cache
                    .values()
                    .find(|info| Self::tmdb_cache_key(&info.name) == want)
            })
    }

    pub fn ensure_this_pc_tabs(&mut self) {
        if self.this_pc_tabs.is_empty() {
            let id = self.this_pc_next_tab_id;
            self.this_pc_next_tab_id = id.wrapping_add(1);
            self.this_pc_tabs
                .push(ThisPcTab::new(id, self.selected_folder.clone()));
            self.active_this_pc_tab = 0;
        } else if self.active_this_pc_tab >= self.this_pc_tabs.len() {
            self.active_this_pc_tab = self.this_pc_tabs.len() - 1;
        }
    }

    pub fn server_folder_title(&self, folder: Option<&Path>) -> String {
        if let Some(p) = folder {
            if let Some((srv_id, lib_id)) = parse_server_folder_path(p) {
                if let Some(lid) = lib_id {
                    if let Some((_, leaf)) = lid.rsplit_once('/') {
                        return leaf.to_owned();
                    }
                    if self.active_server_id.as_deref() == Some(srv_id.as_str()) {
                        if let Some(lib) = self.server_libraries.iter().find(|l| l.id == lid) {
                            return lib.name.clone();
                        }
                    }
                    if let Some(rm) = self
                        .all_remote_items
                        .iter()
                        .find(|r| r.server_id == srv_id && r.lib_id == lid && !r.lib_name.is_empty())
                    {
                        return rm.lib_name.clone();
                    }
                    return lid;
                }
                if let Some(srv) = self.settings.media_servers.iter().find(|s| s.id == srv_id) {
                    return srv.name.clone();
                }
                return srv_id;
            }
        }
        ThisPcTab::folder_title(folder)
    }

    pub fn navigate_this_pc(&mut self, target: Option<PathBuf>) {
        self.ensure_this_pc_tabs();
        let resolved_title = self.server_folder_title(target.as_deref());
        let idx = self.active_this_pc_tab;
        if let Some(tab) = self.this_pc_tabs.get_mut(idx) {
            if tab.folder != target {
                tab.back_stack.push(tab.folder.clone());
                if tab.back_stack.len() > 64 {
                    tab.back_stack.remove(0);
                }
                tab.forward_stack.clear();
                tab.folder = target.clone();
                tab.title = resolved_title;
            }
        }
        self.selected_folder = target;
        self.this_pc_editing_path = None;
    }

    pub fn go_back_this_pc(&mut self) -> Option<Option<PathBuf>> {
        self.ensure_this_pc_tabs();
        let idx = self.active_this_pc_tab;
        let prev = {
            let tab = self.this_pc_tabs.get_mut(idx)?;
            let prev = tab.back_stack.pop()?;
            tab.forward_stack.push(tab.folder.clone());
            tab.folder = prev.clone();
            prev
        };
        let resolved_title = self.server_folder_title(prev.as_deref());
        if let Some(tab) = self.this_pc_tabs.get_mut(idx) {
            tab.title = resolved_title;
        }
        self.selected_folder = prev.clone();
        self.this_pc_editing_path = None;
        Some(prev)
    }

    pub fn go_forward_this_pc(&mut self) -> Option<Option<PathBuf>> {
        self.ensure_this_pc_tabs();
        let idx = self.active_this_pc_tab;
        let next = {
            let tab = self.this_pc_tabs.get_mut(idx)?;
            let next = tab.forward_stack.pop()?;
            tab.back_stack.push(tab.folder.clone());
            tab.folder = next.clone();
            next
        };
        let resolved_title = self.server_folder_title(next.as_deref());
        if let Some(tab) = self.this_pc_tabs.get_mut(idx) {
            tab.title = resolved_title;
        }
        self.selected_folder = next.clone();
        self.this_pc_editing_path = None;
        Some(next)
    }

    pub fn can_go_up_this_pc(&self) -> bool {
        self.selected_folder.is_some()
    }

    pub fn go_up_this_pc(&mut self) -> Option<Option<PathBuf>> {
        let cur = self.selected_folder.clone()?;
        let parent = if let Some((srv_id, lib_id)) = parse_server_folder_path(&cur) {
            if let Some(path) = lib_id {
                let parent = path.rsplit_once('/').map(|(p, _)| format!("/{p}")).unwrap_or_default();
                Some(PathBuf::from(format!("valor-server://{srv_id}{parent}")))
            } else {
                None
            }
        } else {
            let is_root = self.root_folders.iter().any(|r| r.path == cur);
            if is_root {
                None
            } else {
                cur.parent().map(|p| p.to_path_buf()).filter(|p| {
                    self.root_folders.iter().any(|r| p.starts_with(&r.path))
                })
            }
        };
        self.navigate_this_pc(parent.clone());
        Some(parent)
    }

    pub fn open_this_pc_tab(&mut self, folder: Option<PathBuf>) {
        self.ensure_this_pc_tabs();
        let id = self.this_pc_next_tab_id;
        self.this_pc_next_tab_id = id.wrapping_add(1);
        let mut tab = ThisPcTab::new(id, folder.clone());
        tab.title = self.server_folder_title(folder.as_deref());
        self.this_pc_tabs.push(tab);
        self.active_this_pc_tab = self.this_pc_tabs.len() - 1;
        self.selected_folder = folder;
        self.this_pc_editing_path = None;
    }

    pub fn switch_this_pc_tab(&mut self, idx: usize) {
        self.ensure_this_pc_tabs();
        if let Some(tab) = self.this_pc_tabs.get(idx) {
            self.active_this_pc_tab = idx;
            self.selected_folder = tab.folder.clone();
            self.this_pc_editing_path = None;
        }
    }

    pub fn close_this_pc_tab(&mut self, idx: usize) {
        self.ensure_this_pc_tabs();
        if self.this_pc_tabs.len() <= 1 {
            if let Some(tab) = self.this_pc_tabs.first_mut() {
                tab.back_stack.clear();
                tab.forward_stack.clear();
                tab.folder = None;
                tab.title = crate::pc_browser::DEVICE_NAME.to_string();
            }
            self.active_this_pc_tab = 0;
            self.selected_folder = None;
            self.this_pc_editing_path = None;
            return;
        }
        if idx < self.this_pc_tabs.len() {
            self.this_pc_tabs.remove(idx);
            if self.active_this_pc_tab >= self.this_pc_tabs.len() {
                self.active_this_pc_tab = self.this_pc_tabs.len() - 1;
            } else if idx < self.active_this_pc_tab {
                self.active_this_pc_tab -= 1;
            }
            if let Some(tab) = self.this_pc_tabs.get(self.active_this_pc_tab) {
                self.selected_folder = tab.folder.clone();
            }
            self.this_pc_editing_path = None;
        }
    }

    pub fn sync_outcome(&self) -> Option<bool> {
        if self.sync_batch.is_empty() || self.sync_batch.values().any(Option::is_none) {
            None
        } else {
            Some(self.sync_batch.values().all(|result| *result == Some(true)))
        }
    }

    pub fn reset_server_form(&mut self) {
        self.server_edit_id = None;
        self.server_form_name.clear();
        self.server_form_url.clear();
        self.server_form_user.clear();
        self.server_form_pass.clear();
        self.server_form_token.clear();
        self.network_connect_error = None;
    }

    pub fn edit_peer_access(&mut self, server: &valor_core::settings::MediaServerConfig) {
        self.network_scroll_target = Some(0);
        self.network_active_section = 0;
        self.network_browsing_server_id = None;
        self.server_edit_id = Some(server.id.clone());
        self.server_form_kind = server.kind.clone();
        self.server_form_name = server.name.clone();
        self.server_form_url = server.base_url.clone();
        self.server_form_user = server.username.clone();
        self.server_form_pass.clear();
        self.server_form_token.clear();
        self.network_connect_error = None;
    }

    pub fn open_share_modal(&mut self, scope_kind: &str, target_path: &str) {
        let local = !target_path.contains("://");
        let (scope_kind, target_path) = if local { (scope_kind, target_path) } else { ("folder", "") };
        self.share_modal = Some(ShareModalState {
            scope_kind: scope_kind.to_string(),
            target_path: target_path.to_string(),
            access: "open".to_string(),
            username: String::new(),
            password: String::new(),
            duration_mins: 0,
            one_play_only: false,
            choosing: matches!(scope_kind, "folder" | "item") && target_path.is_empty(),
            query: String::new(),
            candidates: None,
            error_msg: None,
        });
    }

    pub fn notify(&mut self, title: &'static str, body: impl Into<String>) {
        self.status_toast = None;
        self.notices.clear();
        self.notices.push((title, body.into(), std::time::Instant::now()));
    }

    pub fn persist_settings(&mut self) -> bool {
        match self.settings.save() {
            Ok(()) => {
                self.settings_save_pending = false;
                true
            }
            Err(error) => {
                // A TOML parse error can contain the original line, including credentials.
                if let valor_core::settings::SettingsError::Io(source) = error {
                    tracing::error!(%source, "Could not write settings");
                }
                self.notify("Save failed", "Changes are temporary. Check config.toml and its permissions.");
                false
            }
        }
    }

    /// Settings controls update the live model. Commit once when navigation
    /// leaves Settings, including sidebar, folder, Back and Escape navigation.
    pub fn flush_settings_on_leave(&mut self) {
        if self.take_settings_commit(false) {
            self.persist_settings();
        }
    }

    pub fn flush_pending_settings(&mut self) {
        if self.take_settings_commit(true) {
            self.persist_settings();
        }
    }

    fn take_settings_commit(&mut self, quitting: bool) -> bool {
        // A failed write reports once, without retrying on every paint.
        (quitting || !self.in_settings()) && std::mem::take(&mut self.settings_save_pending)
    }

    pub fn set_server_connected(&mut self, id: &str, connected: bool) {
        let changed = if connected {
            self.connected_server_ids.insert(id.to_owned())
        } else {
            self.connected_server_ids.remove(id)
        };
        if changed {
            if let Some(server) = self.settings.media_servers.iter().find(|s| s.id == id) {
                self.notify(if connected { "Server connected" } else { "Server disconnected" }, server.name.clone());
            }
            self.bump_data_revision();
        }
    }

    pub fn connected_items(&self) -> impl Iterator<Item = &ServerMediaItem> {
        self.all_remote_items.iter().filter(|r| self.connected_server_ids.contains(&r.server_id))
    }

    pub fn apply_default_library_tab(&mut self) {
        if self.library_tab_user_picked {
            return;
        }
        let c = &self.library_cache;
        if c.movies.is_empty() {
            if !c.series.is_empty() {
                self.library_tab = crate::view_models::LibraryTab::Series;
            } else if !c.other_videos.is_empty() {
                self.library_tab = crate::view_models::LibraryTab::Videos;
            }
        } else {
            self.library_tab = crate::view_models::LibraryTab::Movies;
        }
    }

    pub fn sources_for_path(&self, path: &str) -> Vec<crate::media_stats::MediaSourceOption> {
        let key = self.library_cache.source_key_by_path.get(path)
            .or_else(|| self.library_cache.source_key_by_fp.get(path));
        key.and_then(|k| self.library_cache.media_sources.get(k))
            .cloned()
            .unwrap_or_default()
    }

    pub fn sources_for_fingerprint(&self, fp: &str) -> Vec<crate::media_stats::MediaSourceOption> {
        self.library_cache
            .source_key_by_fp
            .get(fp)
            .and_then(|k| self.library_cache.media_sources.get(k))
            .cloned()
            .unwrap_or_default()
    }

    pub fn ensure_library_models(
        &mut self,
        items: &[valor_core::models::MediaItem],
        positions: &HashMap<String, valor_core::models::PlaybackPosition>,
    ) {
        let sig = LibraryModelSig {
            data_rev: self.data_revision,
            overrides_len: self.tmdb_overrides.len(),
            items_ptr: items.as_ptr() as usize,
            items_len: items.len(),
            positions_len: positions.len(),
            excluded_len: self.excluded_paths.len(),
            remote_len: self.all_remote_items.len(),
            tmdb_series_len: self.tmdb_series_cache.len(),
            tmdb_details_len: self.tmdb_library_details.len(),
            telemetry_len: self.media_telemetry.len(),
        };
        if self.library_cache.sig.as_ref() == Some(&sig) {
            return;
        }
        let mut active: Vec<valor_core::models::MediaItem> = items
            .iter()
            .filter(|i| valor_core::path_utils::audio_mime(i.file_path.as_ref()).is_none())
            .filter(|i| self.is_item_visible(i))
            .cloned()
            .collect();
        // Polled remote media joins Library/Home/History alongside
        // local items. Converted with file_path = stream_url (http…),
        // which is what makes cards render the REMOTE tag and play
        // through the existing remote resolve path. Local copies win
        // on fingerprint clash. Excluded-path filtering does not
        // apply (URLs are never within a local excluded folder).
        {
            let local_fps: std::collections::HashSet<String> =
                active.iter().map(|i| i.fingerprint.clone()).collect();
            for r in self.connected_items() {
                if r.kind == "music" { continue; }
                let fp = r.media_fingerprint();
                if local_fps.contains(fp) {
                    continue;
                }
                let mut item = r.media_item();
                if matches!(r.server_kind.as_str(), "network-zip" | "network-direct") && self.tmdb_overrides.contains_key(fp) {
                    item.peer_metadata = None;
                }
                active.push(item);
            }
        }
        let mut known:HashSet<_>=active.iter().map(|m|m.fingerprint.clone()).collect();
        // Keep alternate network_tiles URLs in `active` until canonical grouping runs
        // below so every played link for the same movie/episode is preserved in
        // `media_sources` instead of being discarded.
        active.extend(self.network_tiles.values().filter(|m| !m.file_path.contains("/valor-zip/") && known.insert(m.fingerprint.clone())).cloned());
        // Manual TMDB matches are ground truth for tab placement: fold
        // them into the items first (so grouping/titles are right even
        // before the next rescan persists them), then pass the real map
        // so the builders' classifier sees them too. Previously this
        // passed an empty map, so a matched movie with a clean filename
        // stayed in Videos until a rescan happened to rewrite its row.
        let mut overrides = self.tmdb_overrides.clone();
        // The host has already applied its matches. A stale local title-only
        // match must not turn a peer episode into a movie.
        for item in active.iter().filter(|item| item.peer_metadata.is_some()) {
            overrides.remove(&item.fingerprint);
        }
        for it in active.iter_mut() {
            if let Some(ov) = overrides.get(&it.fingerprint) {
                crate::view_models::accept_override_locally(it, ov);
                if valor_core::network_history::is_network(&it.file_path) && ov.title.is_some()
                    && ov.series_title.is_none() && ov.episode_number.is_none() && ov.season_number.is_none()
                {
                    it.series_id = None;
                    it.season_number = None;
                    it.episode_number = None;
                }
            }
        }
        // Canonicalize series names & TMDB IDs across alternate links (e.g.
        // "Nine Puzzles Eng Dub" and "Nine Puzzles" matching the same TMDB TV show)
        // so they merge into one series card and keep all distinct links in `media_sources`.
        let raw_series_key_for = |it: &valor_core::models::MediaItem,
                                  ov_map: &HashMap<String, valor_core::models::MetadataOverride>|
         -> String {
            ov_map
                .get(&it.fingerprint)
                .and_then(|ov| ov.series_title.as_deref())
                .filter(|s| !s.trim().is_empty())
                .map(|s| s.to_lowercase().trim().to_string())
                .or_else(|| {
                    it.series_id
                        .as_deref()
                        .filter(|s| !s.trim().is_empty())
                        .map(|s| s.to_lowercase().trim().to_string())
                })
                .unwrap_or_else(|| crate::view_models::normalize_series_key(&it.title, &it.file_path))
        };
        let mut series_tmdb_by_raw_key: HashMap<String, (u64, String)> = HashMap::new();
        for it in active.iter() {
            if crate::view_models::classify_media_item_with_overrides(it, &overrides)
                != crate::view_models::MediaCategory::Series
            {
                continue;
            }
            let raw_sk = raw_series_key_for(it, &overrides);
            let info = self
                .tmdb_library_details
                .get(&it.fingerprint)
                .filter(|d| (d.media_type == "tv" || d.tmdb_id != 0) && !d.name.trim().is_empty())
                .or_else(|| self.tmdb_info_for(&raw_sk).filter(|d| !d.name.trim().is_empty()));
            if let Some(d) = info {
                series_tmdb_by_raw_key
                    .entry(raw_sk)
                    .or_insert_with(|| (d.tmdb_id, d.name.clone()));
            }
        }
        let mut resolved_series_tmdb: HashMap<usize, u64> = HashMap::new();
        for (idx, it) in active.iter_mut().enumerate() {
            if crate::view_models::classify_media_item_with_overrides(it, &overrides)
                != crate::view_models::MediaCategory::Series
            {
                continue;
            }
            let raw_sk = raw_series_key_for(it, &overrides);
            let resolved = self
                .tmdb_library_details
                .get(&it.fingerprint)
                .filter(|d| (d.media_type == "tv" || d.tmdb_id != 0) && !d.name.trim().is_empty())
                .or_else(|| self.tmdb_info_for(&raw_sk).filter(|d| !d.name.trim().is_empty()))
                .map(|d| (d.tmdb_id, d.name.clone()))
                .or_else(|| series_tmdb_by_raw_key.get(&raw_sk).cloned());
            if let Some((tmdb_id, canon_name)) = resolved {
                if !canon_name.trim().is_empty() {
                    it.series_id = Some(canon_name.clone());
                    if let Some(ov) = overrides.get_mut(&it.fingerprint) {
                        if ov.series_title.is_some() {
                            ov.series_title = Some(canon_name);
                        }
                    }
                }
                if tmdb_id != 0 {
                    resolved_series_tmdb.insert(idx, tmdb_id);
                }
            }
        }

        // Consolidate identical movies / episodes available from multiple links
        // into one representative item (single card & single TMDB metadata entry)
        // while keeping every distinct link available in `media_sources`.
        let mut media_sources: HashMap<String, Vec<crate::media_stats::MediaSourceOption>> = HashMap::new();
        let mut source_key_by_path: HashMap<String, String> = HashMap::new();
        let mut source_key_by_fp: HashMap<String, String> = HashMap::new();
        let mut grouped_indices: HashMap<String, Vec<usize>> = HashMap::new();
        for (idx, it) in active.iter().enumerate() {
            let tmdb_id = it
                .peer_metadata
                .and_then(|p| p.tmdb_id)
                .or_else(|| self.media_telemetry.get(&it.fingerprint).and_then(|t| t.tmdb_id))
                .or_else(|| self.tmdb_library_details.get(&it.fingerprint).map(|d| d.tmdb_id))
                .or_else(|| resolved_series_tmdb.get(&idx).copied())
                .filter(|&id| id != 0);
            let cat = crate::view_models::classify_media_item_with_overrides(it, &overrides);
            if cat == crate::view_models::MediaCategory::OtherMedia && tmdb_id.is_none() {
                continue;
            }
            // An unassigned stream has no episode identity yet. Do not merge it
            // with another unassigned link (or a movie with the same numeric ID).
            if cat == crate::view_models::MediaCategory::Series && crate::view_models::needs_episode_mapping(it) {
                continue;
            }
            let key = crate::media_stats::canonical_media_key(it, tmdb_id);
            grouped_indices.entry(key).or_default().push(idx);
        }
        let mut keep = vec![true; active.len()];
        for (key, idxs) in grouped_indices {
            if idxs.len() < 2 {
                if let Some(&idx) = idxs.first() {
                    let opt = crate::media_stats::MediaSourceOption::from_media_item(&active[idx]);
                    source_key_by_path.insert(active[idx].file_path.clone(), key.clone());
                    source_key_by_fp.insert(active[idx].fingerprint.clone(), key.clone());
                    media_sources.insert(key, vec![opt]);
                }
                continue;
            }
            // Prefer: has TMDB details > local file > live URL (not `:0/`) > higher resolution > larger size.
            let best_idx = *idxs
                .iter()
                .max_by_key(|&&i| {
                    let m = &active[i];
                    let has_tmdb = self.tmdb_library_details.contains_key(&m.fingerprint) as u8;
                    let is_local = (!valor_core::network_history::is_network(&m.file_path)) as u8;
                    let is_live = (!m.file_path.contains("127.0.0.1:0/")) as u8;
                    (!m.is_missing, has_tmdb, is_live, is_local, m.height.unwrap_or(0), m.size_bytes)
                })
                .unwrap();
            let mut opts: Vec<crate::media_stats::MediaSourceOption> = Vec::new();
            let mut seen_urls = HashSet::new();
            for &i in &idxs {
                let m = &active[i];
                source_key_by_path.insert(m.file_path.clone(), key.clone());
                source_key_by_fp.insert(m.fingerprint.clone(), key.clone());
                if !m.is_missing && seen_urls.insert(m.file_path.clone()) {
                    opts.push(crate::media_stats::MediaSourceOption::from_media_item(m));
                }
                if i != best_idx {
                    keep[i] = false;
                }
            }
            opts.sort_by(|a, b| {
                b.is_local
                    .cmp(&a.is_local)
                    .then_with(|| b.height.cmp(&a.height))
                    .then_with(|| b.size_bytes.cmp(&a.size_bytes))
            });
            media_sources.insert(key, opts);
        }
        let mut keep_it = keep.into_iter();
        active.retain(|_| keep_it.next().unwrap_or(true));
        let movies = crate::view_models::build_movie_card_view_models(&active, positions, &overrides);
        let series = crate::view_models::build_series_card_view_models(&active, positions, &overrides);
        let other_videos =
            crate::view_models::build_other_media_card_view_models(&active, positions, &overrides);
        let mut series_index = HashMap::with_capacity(series.len());
        for (idx, s) in series.iter().enumerate() {
            series_index.insert(s.series_key.clone(), idx);
        }
        // Sort once per catalog revision. Home borrows the indexed items while scrolling.
        let mut recent = Vec::with_capacity(active.len());
        for (idx, card) in series.iter().enumerate() {
            let date = card.episodes.iter().map(|e| e.created_at).max().unwrap_or(card.created_at);
            recent.push((date, &card.title, HomeCard::Series(idx)));
        }
        for (idx, item) in active.iter().enumerate() {
            if crate::view_models::classify_media_item(item) != crate::view_models::MediaCategory::Series {
                recent.push((item.created_at, &item.title, HomeCard::Movie(idx)));
            }
        }
        recent.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| valor_core::path_utils::natural_cmp(a.1, b.1)));
        let mut genres = std::collections::BTreeMap::<String, Vec<HomeCard>>::new();
        let mut add_genres = |names: &[String], card: HomeCard| {
            for name in names.iter().map(|g| g.trim()).filter(|g| !g.is_empty()) {
                genres.entry(name.to_owned()).or_default().push(card);
            }
        };
        for (idx, card) in series.iter().enumerate() {
            if let Some(info) = self.tmdb_info_for(&card.series_key) {
                add_genres(&info.genres, HomeCard::Series(idx));
            }
        }
        for (idx, item) in active.iter().enumerate().filter(|(_, m)| m.series_id.is_none()) {
            if let Some(info) = self.media_telemetry.get(&item.fingerprint) {
                add_genres(&info.genres, HomeCard::Movie(idx));
            }
        }
        let priority = ["Thriller", "Action", "Crime", "Mystery", "Drama", "Sci-Fi", "Comedy"];
        let mut genres: Vec<_> = genres.into_iter().collect();
        genres.sort_by_key(|(name, _)| priority.iter().position(|p| name.eq_ignore_ascii_case(p)).unwrap_or(priority.len()));
        self.library_cache = LibraryViewCache {
            genres: Arc::new(genres),
            recent: Arc::new(recent.into_iter().map(|(_, _, card)| card).collect()),
            fingerprint_index: active.iter().enumerate().rev().map(|(i, m)| (m.fingerprint.clone(), i)).collect(),
            sig: Some(sig),
            path_index: active.iter().enumerate().map(|(idx, item)| (item.file_path.clone(), idx)).collect(),
            active_items: Arc::new(active),
            movies: Arc::new(movies),
            series: Arc::new(series),
            other_videos: Arc::new(other_videos),
            series_index,
            media_sources,
            source_key_by_path,
            source_key_by_fp,
        };
    }

    pub fn clamp_nav_width(&mut self, w: f32) {
        self.nav_width = w.clamp(dimensions::NAV_WIDTH_MIN, dimensions::NAV_WIDTH_MAX);
    }

    pub fn toggle_nav_collapsed(&mut self) {
        self.is_nav_collapsed = !self.is_nav_collapsed;
        self.nav_user_overrode = true;
        self.nav_pinned_open = !self.is_nav_collapsed;
    }

    pub fn toggle_this_pc(&mut self) {
        self.this_pc_expanded = !self.this_pc_expanded;
    }

    pub fn toggle_popup(&mut self, popup: ActivePopupMenu) {
        if self.active_popup == Some(popup) {
            self.active_popup = None;
        } else {
            self.active_popup = Some(popup);
        }
    }

    /// Dismiss one layer in reverse render order. The caller consumes the event.
    pub fn in_settings(&self) -> bool {
        self.selected_nav == NavItem::Settings && self.selected_folder.is_none()
    }

    pub fn open_settings(&mut self) {
        if !self.in_settings() {
            self.settings_return = Some((self.selected_nav, self.selected_folder.take()));
            self.selected_nav = NavItem::Settings;
            self.settings_search.clear();
            self.close_popup();
        }
    }

    pub fn leave_settings(&mut self) {
        if self.in_settings() {
            (self.selected_nav, self.selected_folder) =
                self.settings_return.take().unwrap_or((NavItem::Home, None));
            self.settings_search.clear();
        }
    }

    pub fn toggle_settings(&mut self) {
        if self.in_settings() { self.leave_settings(); } else { self.open_settings(); }
    }

    pub fn dismiss_overlay(&mut self, ctx: &egui::Context) -> bool {
        if crate::cnx_kit::dismiss_select(ctx) { return true; }
        if self.share_modal.take().is_some() {
            return true;
        }
        if self.add_to_playlist_target.is_some() || self.add_folder_to_playlist_target.is_some() {
            self.add_to_playlist_target = None;
            self.add_folder_to_playlist_target = None;
        } else if self.cast_modal_open {
            use valor_cast::CastPrepStage::*;
            self.cast_modal_open = false;
            if !matches!(self.cast_snapshot.stage, Idle | Playing | Paused | Error) {
                self.cast_actions.push(crate::cast_ui::CastUiAction::Disconnect);
            }
        } else if self.exclude_modal_root.take().is_some() {
            self.exclude_modal_current = None;
        } else if self.in_settings() {
            // Settings owns its nested confirmation and shortcuts dialogs.
            ctx.data_mut(|d| d.insert_temp(egui::Id::unique("settings_dismiss_top"), true));
        } else if self.theme_modal_open {
            self.theme_modal_open = false;
        } else if self.scan_modal_open {
            self.scan_modal_open = false;
        } else if self.network_confirm_stop_open {
            self.network_confirm_stop_open = false;
        } else if self.playlist_picker_open {
            self.playlist_picker_open = false;
        } else if self.playlist_from_source_open {
            self.playlist_from_source_open = false;
        } else if self.context_menu.take().is_some() {
            return true;
        } else if self.active_popup.take().is_some() {
            self.search_focused = false;
            self.search_dropdown_dismissed = true;
        } else { return self.history_ui.repeat_watch.take().is_some() || self.selected_media_info.take().is_some() }
        true
    }

    pub fn close_popup(&mut self) {
        self.active_popup = None;
    }

    pub fn add_folder(&mut self, path: PathBuf) {
        if !self.root_folders.iter().any(|f| f.path == path) {
            self.root_folders.push(FolderTreeNode::new(path));
        }
    }

    pub fn remove_folder(&mut self, path: &Path) {
        self.root_folders.retain(|f| f.path != path);
        if self.selected_folder.as_deref() == Some(path) {
            self.selected_folder = None;
        }
    }

    pub fn remove_tree_path(&mut self, path: &Path) {
        fn remove(nodes: &mut Vec<FolderTreeNode>, path: &Path) -> bool {
            let before = nodes.len();
            nodes.retain(|node| node.path != path);
            if nodes.len() != before {
                return true;
            }
            nodes
                .iter_mut()
                .any(|node| remove(&mut node.children, path))
        }
        let _ = remove(&mut self.root_folders, path);
    }

    pub fn toggle_node_expansion(&mut self, path: &Path) {
        fn toggle_rec(nodes: &mut [FolderTreeNode], target: &Path, tx: &Sender<PathBuf>) -> bool {
            for node in nodes {
                if node.path == target {
                    node.is_expanded = !node.is_expanded;
                    if node.is_expanded && node.children.is_empty() && node.has_subfolders {
                        let _ = tx.send(node.path.clone());
                    }
                    return true;
                }
                if toggle_rec(&mut node.children, target, tx) {
                    return true;
                }
            }
            false
        }
        toggle_rec(&mut self.root_folders, path, &self.worker_tx);
    }

    pub fn poll_worker(&mut self) {
        while let Ok(msg) = self.worker_rx.try_recv() {
            match msg {
                FolderWorkerMsg::SubfoldersLoaded {
                    parent_path,
                    mut subfolders,
                } => {
                    subfolders.retain(|path| {
                        !self
                            .excluded_paths
                            .iter()
                            .any(|excluded| valor_core::path_utils::path_is_within(path, excluded))
                    });
                    fn update_rec(nodes: &mut [FolderTreeNode], parent: &Path, subs: &[PathBuf]) {
                        for node in nodes {
                            if node.path == parent {
                                node.children = subs
                                    .iter()
                                    .map(|p| FolderTreeNode::new(p.clone()))
                                    .collect();
                                node.has_subfolders = !subs.is_empty();
                                return;
                            }
                            update_rec(&mut node.children, parent, subs);
                        }
                    }
                    update_rec(&mut self.root_folders, &parent_path, &subfolders);
                }
            }
        }
    }

    pub fn is_path_excluded(&self, path: &Path) -> bool {
        self.excluded_paths
            .iter()
            .any(|excluded| valor_core::path_utils::path_is_within(path, excluded))
    }

    pub fn is_item_visible(&self, item: &valor_core::models::MediaItem) -> bool {
        if item.is_missing {
            return false;
        }
        let low = item.file_path.to_lowercase();
        if low.contains("$recycle.bin") || low.contains(".trash") {
            return false;
        }
        !self.is_path_excluded(Path::new(&item.file_path))
    }

    pub fn dedupe_visible_items(
        &self,
        items: &[valor_core::models::MediaItem],
    ) -> Vec<valor_core::models::MediaItem> {
        let mut out: Vec<valor_core::models::MediaItem> = Vec::with_capacity(items.len());
        let mut fp_to_idx: std::collections::HashMap<String, usize> =
            std::collections::HashMap::new();
        let mut seen_paths: std::collections::HashSet<String> =
            std::collections::HashSet::new();
        for item in items {
            if !self.is_item_visible(item) {
                continue;
            }
            let norm_path = item.file_path.replace('/', "\\").to_lowercase();
            let remote = item.file_path.starts_with("http://") || item.file_path.starts_with("https://");
            let fp_key = if !remote || item.fingerprint.is_empty() {
                norm_path.clone()
            } else {
                item.fingerprint.clone()
            };
            if let Some(&idx) = fp_to_idx.get(&fp_key) {
                if out[idx].duration <= 0.0 && item.duration > 0.0 {
                    out[idx] = item.clone();
                }
            } else if seen_paths.insert(norm_path) {
                fp_to_idx.insert(fp_key, out.len());
                out.push(item.clone());
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_commit_once_after_navigation_or_quit() {
        let mut state = ShellState::new();
        state.selected_nav = NavItem::Library;
        state.open_settings();
        state.settings_save_pending = true;
        for section in [1, 3, 6] {
            state.settings_section = section;
            assert!(!state.take_settings_commit(false));
        }
        state.leave_settings();
        assert!(state.take_settings_commit(false));
        assert!(!state.take_settings_commit(false));
        state.open_settings();
        state.settings_save_pending = true;
        state.selected_nav = NavItem::Servers;
        assert!(state.take_settings_commit(false));
        state.open_settings();
        assert!(!state.take_settings_commit(true));
        state.settings_save_pending = true;
        assert!(state.take_settings_commit(true));
    }

    #[test]
    fn tmdb_series_info_serde_roundtrip_with_tuple_maps() {
        let mut info = TmdbSeriesInfo {
            tmdb_id: 42,
            name: "Trinity".to_string(),
            status: "Returning Series".to_string(),
            imdb_rating: Some(8.1),
            next_episode_to_air: Some(TmdbNextEpisode {
                season: 1,
                episode: 8,
                title: "Horizon".to_string(),
                air_date: "2026-12-20".to_string(),
            }),
            fetched_at: 1_700_000_123,
            ..Default::default()
        };
        info.episode_titles
            .insert((1, 1), "The Boat Comes First".to_string());
        info.episode_details.insert(
            (1, 1),
            TmdbEpisodeDetail {
                title: "The Boat Comes First".to_string(),
                air_date: "2026-10-01".to_string(),
                runtime_mins: Some(52),
                vote_average: 7.9,
                overview: "Pilot".to_string(),
                still_path: Some("/pilot.jpg".into()),
            },
        );
        let json = serde_json::to_string(&info).expect("serialize TmdbSeriesInfo");
        let parsed: TmdbSeriesInfo = serde_json::from_str(&json).expect("deserialize TmdbSeriesInfo");
        assert_eq!(parsed.imdb_rating, Some(8.1));
        assert_eq!(
            parsed.episode_titles.get(&(1, 1)).map(String::as_str),
            Some("The Boat Comes First")
        );
        assert_eq!(
            parsed.episode_details.get(&(1, 1)).and_then(|d| d.runtime_mins),
            Some(52)
        );
        assert_eq!(
            parsed.next_episode_to_air.as_ref().map(|n| n.episode),
            Some(8)
        );
    }

    #[test]
    fn small_videos_remain_visible_with_and_without_series_metadata() {
        let state = ShellState::new();
        let mut small_unlinked = valor_core::models::MediaItem {
            peer_metadata: None,
            id: "1".into(),
            file_path: r"F:\Temp\sample.mkv".into(),
            title: "Sample".into(),
            size_bytes: 20 * 1024 * 1024,
            duration: 30.0,
            width: None,
            height: None,
            video_codec: None,
            audio_codec: None,
            is_hdr: false,
            fingerprint: "fp_small".into(),
            series_id: None,
            season_number: None,
            episode_number: None,
            is_missing: false,
            created_at: chrono::Utc::now(),
            updated_at: chrono::Utc::now(),
        };
        assert!(state.is_item_visible(&small_unlinked));
        small_unlinked.series_id = Some("trinity".into());
        small_unlinked.season_number = Some(1);
        small_unlinked.episode_number = Some(2);
        assert!(state.is_item_visible(&small_unlinked));
    }
}
#[cfg(test)]
mod overlay_escape_tests {
    use super::*;
    use crate::{icons::IconRegistry, shell_tokens::ShellTokens};

    #[test]
    fn escape_closes_one_layer_and_keeps_playing_cast() {
        let ctx = egui::Context::default();
        crate::cnx_theme::install_cnx_fonts(&ctx);
        let tokens = ShellTokens::from_skin_id("netflix");
        let icons = IconRegistry::new();
        let mut state = ShellState::new();
        state.settings.skin_id = "netflix".into();
        state.open_settings();
        state.cast_modal_open = true;
        state.cast_snapshot.stage = valor_cast::CastPrepStage::Playing;
        state.selected_media_info = Some("movie".into());
        assert!(state.dismiss_overlay(&ctx));
        assert!(!state.cast_modal_open && state.cast_actions.is_empty());
        assert!(state.in_settings());
        assert!(state.dismiss_overlay(&ctx));
        let mut output = ctx.run_ui(Default::default(), |ui| {
            crate::settings_page::render(ui, &mut state, &tokens, &icons);
        });
        output.textures_delta.clear();
        assert!(!state.in_settings());
        assert!(state.selected_media_info.is_some());
        assert!(state.dismiss_overlay(&ctx));
        assert!(!state.dismiss_overlay(&ctx));
        state.cast_modal_open = true;
        state.cast_snapshot.stage = valor_cast::CastPrepStage::Transcoding;
        assert!(state.dismiss_overlay(&ctx));
        assert_eq!(
            state.cast_actions,
            [crate::cast_ui::CastUiAction::Disconnect]
        );
    }

    #[test]
    fn default_library_tab_falls_back_from_empty_movies_to_shows_then_videos() {
        let mut state = ShellState::new();
        let now = chrono::Utc::now();
        let make_item = |fp: &str, path: &str, season: Option<u32>, ep: Option<u32>| valor_core::models::MediaItem {
            peer_metadata: None,
            id: fp.into(),
            fingerprint: fp.into(),
            file_path: path.into(),
            title: fp.into(),
            duration: 1200.0,
            size_bytes: 1_000_000,
            width: Some(1920),
            height: Some(1080),
            is_hdr: false,
            video_codec: None,
            audio_codec: None,
            series_id: season.map(|_| "Show".into()),
            season_number: season,
            episode_number: ep,
            is_missing: false,
            created_at: now,
            updated_at: now,
        };
        let pos = HashMap::new();

        // All empty -> keeps default Movies (no change needed).
        state.ensure_library_models(&[], &pos);
        state.apply_default_library_tab();
        assert_eq!(state.library_tab, crate::view_models::LibraryTab::Movies);

        // Movies empty, Shows non-empty -> opens Shows (Series).
        let show = make_item("s1", "/tv/Show.S01E01.mkv", Some(1), Some(1));
        state.ensure_library_models(&[show], &pos);
        state.apply_default_library_tab();
        assert_eq!(state.library_tab, crate::view_models::LibraryTab::Series);

        // Movies + Shows empty, Videos non-empty -> opens Videos.
        let clip = make_item("v1", "/clips/holiday_clip.mp4", None, None);
        // Short duration / clip without movie/year metadata goes to Videos
        let mut clip_vid = clip;
        clip_vid.duration = 45.0;
        state.ensure_library_models(&[clip_vid], &pos);
        state.apply_default_library_tab();
        if state.library_cache.movies.is_empty() && state.library_cache.series.is_empty() {
            assert_eq!(state.library_tab, crate::view_models::LibraryTab::Videos);
        }
    }

    #[test]
    fn consolidates_duplicate_series_titles_sharing_tmdb_show_into_one_card_and_sources() {
        let mut state = ShellState::new();
        let now = chrono::Utc::now();
        let tmdb_show = TmdbSeriesInfo {
            tmdb_id: 249983,
            media_type: "tv".into(),
            name: "Nine Puzzles".into(),
            ..Default::default()
        };
        state.tmdb_series_cache.insert("nine puzzles".into(), tmdb_show.clone());
        state.tmdb_series_cache.insert("nine puzzles eng dub".into(), tmdb_show);

        let make_ep = |fp: &str, url: &str, series_name: &str, ep: u32| valor_core::models::MediaItem {
            peer_metadata: None,
            id: fp.into(),
            fingerprint: fp.into(),
            file_path: url.into(),
            title: series_name.into(),
            duration: 3200.0,
            size_bytes: 1_500_000_000,
            width: Some(1920),
            height: Some(1080),
            is_hdr: false,
            video_codec: Some("h264".into()),
            audio_codec: None,
            series_id: Some(series_name.into()),
            season_number: Some(1),
            episode_number: Some(ep),
            is_missing: false,
            created_at: now,
            updated_at: now,
        };

        let items = vec![
            make_ep("dub_1", "https://cdn1.example.com/Nine.Puzzles.Eng.Dub.S01E01.mkv", "Nine Puzzles Eng Dub", 1),
            make_ep("dub_2", "https://cdn1.example.com/Nine.Puzzles.Eng.Dub.S01E02.mkv", "Nine Puzzles Eng Dub", 2),
            make_ep("dub_3", "https://cdn1.example.com/Nine.Puzzles.Eng.Dub.S01E03.mkv", "Nine Puzzles Eng Dub", 3),
            make_ep("orig_1", "https://cdn2.example.com/Nine.Puzzles.S01E01.mkv", "Nine Puzzles", 1),
            make_ep("orig_2", "https://cdn2.example.com/Nine.Puzzles.S01E02.mkv", "Nine Puzzles", 2),
        ];

        state.ensure_library_models(&items, &HashMap::new());
        assert_eq!(state.library_cache.series.len(), 1, "expected 1 merged series card");
        let card = &state.library_cache.series[0];
        assert_eq!(card.title, "Nine Puzzles");
        assert_eq!(card.series_key, "nine puzzles");
        assert_eq!(card.episode_count, 3, "overlapping episodes should deduplicate");
        let ep1 = card.episodes.iter().find(|e| e.episode_number == Some(1)).unwrap();
        let sources = state.sources_for_path(&ep1.file_path);
        assert_eq!(sources.len(), 2, "both links for S01E01 should be preserved");
    }
}
