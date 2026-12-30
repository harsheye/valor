mod history_json;
use crate::models::*;
use chrono::Utc;
use parking_lot::Mutex;
use rusqlite::{params, Connection, OptionalExtension};
use std::path::Path;
use std::sync::Arc;
use thiserror::Error;
use tracing::info;

use crate::path_utils::{normalize_path_string, path_is_within};
use std::collections::HashMap;

#[derive(Error, Debug)]
pub enum DbError {
    #[error("Filesystem error: {0}")]
    Io(#[from] std::io::Error),
    #[error("SQLite error: {0}")]
    Sqlite(#[from] rusqlite::Error),
    #[error("Item not found: {0}")]
    NotFound(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DemoDataRow {
    pub table: String,
    pub id: String,
}



#[derive(Clone)]
pub struct Database {
    conn: Arc<Mutex<Connection>>,
    history_writer: Arc<Mutex<()>>,
    path: Option<std::path::PathBuf>,
}

type TrackPreferences = (Option<i64>, Option<i64>);

impl Database {
    pub fn preview_demo_data(&self) -> Result<Vec<DemoDataRow>, DbError> {
        let conn = self.conn.lock();
        let mut statement = conn.prepare(
            "SELECT 'media_files', id FROM media_files WHERE is_demo = 1
             UNION ALL SELECT 'series', id FROM series WHERE is_demo = 1
             UNION ALL SELECT 'items', id FROM items WHERE is_demo = 1
             UNION ALL SELECT 'collections', id FROM collections WHERE is_demo = 1
             UNION ALL SELECT 'watch_sessions', id FROM watch_sessions WHERE is_demo = 1
             UNION ALL SELECT 'bookmarks', id FROM bookmarks WHERE is_demo = 1
             UNION ALL SELECT 'playback_positions', fingerprint FROM playback_positions WHERE is_demo = 1
             ORDER BY 1, 2",
        )?;
        let rows = statement.query_map([], |row| {
            Ok(DemoDataRow {
                table: row.get(0)?,
                id: row.get(1)?,
            })
        })?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    }

    pub fn remove_demo_data(&self) -> Result<usize, DbError> {
        let mut conn = self.conn.lock();
        let tx = conn.transaction()?;
        let mut removed = 0usize;
        for table in [
            "watch_sessions",
            "bookmarks",
            "playback_positions",
            "collection_items",
            "items",
            "media_files",
            "series",
            "collections",
        ] {
            let query = match table {
                "collection_items" => "DELETE FROM collection_items WHERE collection_id IN (SELECT id FROM collections WHERE is_demo = 1) OR item_id IN (SELECT id FROM items WHERE is_demo = 1)",
                _ => match table {
                    "playback_positions" => "DELETE FROM playback_positions WHERE is_demo = 1",
                    _ => "",
                },
            };
            let changed = if table == "collection_items" || table == "playback_positions" {
                tx.execute(query, [])?
            } else {
                tx.execute(&format!("DELETE FROM {table} WHERE is_demo = 1"), [])?
            };
            removed += changed;
        }
        tx.commit()?;
        drop(conn);
        self.sync_history_json();
        Ok(removed)
    }

    pub fn open<P: AsRef<Path>>(path: P) -> Result<Self, DbError> {
        let path_buf = path.as_ref().to_path_buf();
        let new_library = !path_buf.exists();
        let conn = Connection::open(&path_buf)?;
        conn.busy_timeout(std::time::Duration::from_millis(5000))?;
        if let Err(error) = conn.pragma_update(None, "journal_mode", "WAL") {
            tracing::warn!(%error, "Could not set SQLite journal_mode");
        }
        if let Err(error) = conn.pragma_update(None, "synchronous", "NORMAL") {
            tracing::warn!(%error, "Could not set SQLite synchronous");
        }
        conn.pragma_update(None, "foreign_keys", "ON")?;
        if let Err(error) = conn.pragma_update(None, "cache_size", -64000) {
            tracing::warn!(%error, "Could not set SQLite cache_size");
        }

        let db = Self {
            conn: Arc::new(Mutex::new(conn)),
            history_writer: Arc::default(),
            path: Some(path_buf),
        };
        db.run_migrations()?;
        if let Err(error) = db.purge_excluded_items() {
            tracing::warn!(%error, "Could not purge excluded library items");
        }
        db.prune_orphan_overrides();
        db.initialize_history_json(new_library);
        Ok(db)
    }

    pub fn in_memory() -> Result<Self, DbError> {
        let conn = Connection::open_in_memory()?;
        conn.busy_timeout(std::time::Duration::from_millis(5000))?;
        conn.pragma_update(None, "foreign_keys", "ON")?;
        let db = Self {
            conn: Arc::new(Mutex::new(conn)),
            history_writer: Arc::default(),
            path: None,
        };
        db.run_migrations()?;
        Ok(db)
    }

    /// A removed file may still have a manual match needed by History.
    pub fn prune_orphan_overrides(&self) {
        let conn = self.conn.lock();
        if let Err(error) = conn.execute(
            "DELETE FROM metadata_overrides WHERE fingerprint NOT LIKE 'zip-%'
             AND fingerprint NOT LIKE 'http://%' AND fingerprint NOT LIKE 'https://%'
             AND fingerprint NOT LIKE 'rtsp://%' AND fingerprint NOT LIKE 'rtmp://%'
             AND fingerprint NOT LIKE 'temporary-stream:%'
             AND fingerprint NOT IN (SELECT fingerprint FROM items UNION SELECT fingerprint FROM watch_sessions
                                     UNION SELECT fingerprint FROM playback_positions)",
            [],
        ) {
            tracing::warn!(%error, "Could not prune orphaned metadata overrides");
        }
    }

    pub fn open_reader(&self) -> Result<Connection, DbError> {
        if let Some(ref path) = self.path {
            let conn = Connection::open_with_flags(
                path,
                rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY
                    | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX,
            )?;
            conn.busy_timeout(std::time::Duration::from_millis(5000))?;
            conn.pragma_update(None, "query_only", "ON")?;
            Ok(conn)
        } else {
            let conn = Connection::open_in_memory()?;
            conn.busy_timeout(std::time::Duration::from_millis(5000))?;
            Ok(conn)
        }
    }

    fn run_migrations(&self) -> Result<(), DbError> {
        let mut conn = self.conn.lock();

        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS schema_migrations (
                version INTEGER PRIMARY KEY,
                applied_at TEXT NOT NULL
            );",
        )?;

        let current_version: i64 = conn
            .query_row(
                "SELECT COALESCE(MAX(version), 0) FROM schema_migrations",
                [],
                |row| row.get(0),
            )?;

        if current_version < 1 {
            info!("Applying schema migration v1");
            conn.execute_batch(
                "
                -- Watched library folders
                CREATE TABLE IF NOT EXISTS folders (
                    id TEXT PRIMARY KEY,
                    path TEXT UNIQUE NOT NULL,
                    folder_type TEXT NOT NULL DEFAULT 'Other', -- 'Movies', 'Shows', 'Music', 'Other'
                    enabled INTEGER NOT NULL DEFAULT 1,
                    ignore_globs TEXT,
                    last_scanned_at TEXT,
                    created_at TEXT NOT NULL
                );

                -- Raw scanned files on disk
                CREATE TABLE IF NOT EXISTS media_files (
                    id TEXT PRIMARY KEY,
                    folder_id TEXT REFERENCES folders(id) ON DELETE SET NULL,
                    path TEXT UNIQUE NOT NULL,
                    size_bytes INTEGER NOT NULL,
                    mtime_secs INTEGER NOT NULL,
                    fingerprint TEXT NOT NULL,
                    legacy_fingerprint TEXT,
                    is_missing INTEGER NOT NULL DEFAULT 0,
                    last_seen_at TEXT NOT NULL,
                    created_at TEXT NOT NULL
                );
                CREATE INDEX IF NOT EXISTS idx_media_files_fingerprint ON media_files(fingerprint);
                CREATE INDEX IF NOT EXISTS idx_media_files_legacy_fp ON media_files(legacy_fingerprint);
                CREATE INDEX IF NOT EXISTS idx_media_files_path ON media_files(path);

                -- TV Series metadata
                CREATE TABLE IF NOT EXISTS series (
                    id TEXT PRIMARY KEY,
                    title TEXT NOT NULL,
                    year INTEGER,
                    overview TEXT,
                    poster_path TEXT,
                    tmdb_id INTEGER,
                    created_at TEXT NOT NULL
                );

                -- Library items (movies, episodes, tracks)
                CREATE TABLE IF NOT EXISTS items (
                    id TEXT PRIMARY KEY,
                    file_id TEXT REFERENCES media_files(id) ON DELETE CASCADE,
                    fingerprint TEXT NOT NULL,
                    title TEXT NOT NULL,
                    duration REAL NOT NULL DEFAULT 0.0,
                    width INTEGER,
                    height INTEGER,
                    is_hdr INTEGER NOT NULL DEFAULT 0,
                    video_codec TEXT,
                    audio_codec TEXT,
                    series_id TEXT REFERENCES series(id) ON DELETE SET NULL,
                    season_number INTEGER,
                    episode_number INTEGER,
                    is_missing INTEGER NOT NULL DEFAULT 0,
                    created_at TEXT NOT NULL,
                    updated_at TEXT NOT NULL
                );
                CREATE INDEX IF NOT EXISTS idx_items_fingerprint ON items(fingerprint);
                CREATE INDEX IF NOT EXISTS idx_items_series ON items(series_id, season_number, episode_number);

                -- Playlists and collections
                CREATE TABLE IF NOT EXISTS collections (
                    id TEXT PRIMARY KEY,
                    name TEXT NOT NULL,
                    collection_type TEXT NOT NULL DEFAULT 'playlist', -- 'single', 'playlist', 'series'
                    current_index INTEGER NOT NULL DEFAULT 0,
                    is_pinned INTEGER NOT NULL DEFAULT 0,
                    last_played_at TEXT,
                    created_at TEXT NOT NULL,
                    updated_at TEXT NOT NULL
                );

                CREATE TABLE IF NOT EXISTS collection_items (
                    collection_id TEXT NOT NULL REFERENCES collections(id) ON DELETE CASCADE,
                    item_id TEXT NOT NULL REFERENCES items(id) ON DELETE CASCADE,
                    position_order INTEGER NOT NULL,
                    PRIMARY KEY (collection_id, item_id)
                );
                CREATE INDEX IF NOT EXISTS idx_coll_items_order ON collection_items(collection_id, position_order);

                -- Playback resume positions (keyed strictly by fingerprint)
                CREATE TABLE IF NOT EXISTS playback_positions (
                    fingerprint TEXT PRIMARY KEY,
                    position_secs REAL NOT NULL,
                    duration_secs REAL NOT NULL,
                    completed INTEGER NOT NULL DEFAULT 0,
                    updated_at TEXT NOT NULL
                );

                CREATE TABLE IF NOT EXISTS media_track_prefs (
                    fingerprint TEXT PRIMARY KEY,
                    audio_track_id INTEGER,
                    sub_track_id INTEGER,
                    updated_at TEXT NOT NULL
                );

                -- Cached thumbnails
                CREATE TABLE IF NOT EXISTS thumbnails (
                    fingerprint TEXT PRIMARY KEY,
                    thumbnail_path TEXT NOT NULL,
                    width INTEGER NOT NULL,
                    height INTEGER NOT NULL,
                    size_bytes INTEGER NOT NULL,
                    last_accessed_at TEXT NOT NULL
                );

                -- Scanner runs and errors
                CREATE TABLE IF NOT EXISTS scan_runs (
                    id TEXT PRIMARY KEY,
                    folder_id TEXT,
                    files_seen INTEGER NOT NULL DEFAULT 0,
                    files_new INTEGER NOT NULL DEFAULT 0,
                    files_updated INTEGER NOT NULL DEFAULT 0,
                    files_removed INTEGER NOT NULL DEFAULT 0,
                    errors_count INTEGER NOT NULL DEFAULT 0,
                    started_at TEXT NOT NULL,
                    finished_at TEXT
                );

                CREATE TABLE IF NOT EXISTS scan_errors (
                    id TEXT PRIMARY KEY,
                    scan_run_id TEXT REFERENCES scan_runs(id) ON DELETE CASCADE,
                    file_path TEXT NOT NULL,
                    error_message TEXT NOT NULL,
                    occurred_at TEXT NOT NULL
                );

                -- Generic settings key-value table
                CREATE TABLE IF NOT EXISTS settings_kv (
                    key TEXT PRIMARY KEY,
                    val TEXT NOT NULL,
                    updated_at TEXT NOT NULL
                );

                -- Installed skins registry
                CREATE TABLE IF NOT EXISTS skins_installed (
                    id TEXT PRIMARY KEY,
                    name TEXT NOT NULL,
                    version TEXT NOT NULL,
                    author TEXT,
                    is_active INTEGER NOT NULL DEFAULT 0,
                    folder_path TEXT NOT NULL,
                    installed_at TEXT NOT NULL
                );

                -- Full-Text Search (FTS5) table for instant search
                CREATE VIRTUAL TABLE IF NOT EXISTS library_fts USING fts5(
                    item_id UNINDEXED,
                    title,
                    series_title,
                    tokenize = 'porter unicode61'
                );

                INSERT INTO schema_migrations (version, applied_at) VALUES (1, datetime('now'));
                "
            )?;
        }

        if current_version < 2 {
            info!("Applying schema migration v2");
            conn.execute_batch(
                "
                CREATE TABLE IF NOT EXISTS bookmarks (
                    id TEXT PRIMARY KEY,
                    fingerprint TEXT NOT NULL,
                    title TEXT NOT NULL,
                    start_secs REAL NOT NULL,
                    end_secs REAL,
                    category TEXT NOT NULL DEFAULT 'custom',
                    created_at TEXT NOT NULL
                );
                CREATE INDEX IF NOT EXISTS idx_bookmarks_fingerprint ON bookmarks(fingerprint);

                INSERT INTO schema_migrations (version, applied_at) VALUES (2, datetime('now'));
                ",
            )?;
        }

        if current_version < 3 {
            info!("Applying schema migration v3");
            let has_legacy: bool = conn.query_row(
                "SELECT EXISTS(SELECT 1 FROM pragma_table_info('media_files') WHERE name = 'legacy_fingerprint')",
                [], |row| row.get(0),
            )?;
            if !has_legacy {
                conn.execute_batch("ALTER TABLE media_files ADD COLUMN legacy_fingerprint TEXT;")?;
            }
            conn.execute_batch("CREATE INDEX IF NOT EXISTS idx_media_files_legacy_fp ON media_files(legacy_fingerprint);")?;

            conn.execute_batch(
                "
                CREATE VIEW IF NOT EXISTS history_view AS
                SELECT 
                    c.id AS collection_id,
                    c.name AS collection_name,
                    c.collection_type AS collection_type,
                    c.current_index AS current_index,
                    c.last_played_at AS last_played_at,
                    i.id AS active_item_id,
                    i.title AS active_item_title,
                    i.fingerprint AS active_fingerprint,
                    i.duration AS total_duration_secs,
                    COALESCE(p.position_secs, 0.0) AS position_secs,
                    COALESCE(p.completed, 0) AS completed,
                    COALESCE(p.updated_at, c.updated_at) AS position_updated_at
                FROM collections c
                LEFT JOIN collection_items ci 
                    ON ci.collection_id = c.id AND ci.position_order = c.current_index
                LEFT JOIN items i 
                    ON i.id = ci.item_id
                LEFT JOIN playback_positions p 
                    ON p.fingerprint = i.fingerprint
                WHERE c.last_played_at IS NOT NULL
                ORDER BY c.last_played_at DESC;

                INSERT INTO schema_migrations (version, applied_at) VALUES (3, datetime('now'));
                ",
            )?;
        }

        if current_version < 4 {
            info!("Applying schema migration v4");
            conn.execute_batch(
                "
                -- Persistent analysis queue (V2 requirement)
                CREATE TABLE IF NOT EXISTS analysis_queue (
                    id INTEGER PRIMARY KEY AUTOINCREMENT,
                    file_id TEXT NOT NULL,
                    fingerprint TEXT NOT NULL,
                    path TEXT NOT NULL,
                    priority INTEGER NOT NULL DEFAULT 0, -- 0 = background, 100 = visible/focused
                    status TEXT NOT NULL DEFAULT 'pending', -- 'pending', 'processing', 'completed', 'failed'
                    retries INTEGER NOT NULL DEFAULT 0,
                    error_message TEXT,
                    created_at TEXT NOT NULL,
                    updated_at TEXT NOT NULL
                );
                CREATE INDEX IF NOT EXISTS idx_analysis_queue_status ON analysis_queue(status, priority DESC, id ASC);
                CREATE UNIQUE INDEX IF NOT EXISTS idx_analysis_queue_fp ON analysis_queue(fingerprint);

                -- FTS5 automatic synchronization triggers (V5 requirement)
                CREATE TRIGGER IF NOT EXISTS trg_items_ai AFTER INSERT ON items BEGIN
                    INSERT INTO library_fts (item_id, title, series_title)
                    VALUES (new.id, new.title, COALESCE((SELECT title FROM series WHERE id = new.series_id), ''));
                END;

                CREATE TRIGGER IF NOT EXISTS trg_items_ad AFTER DELETE ON items BEGIN
                    DELETE FROM library_fts WHERE item_id = old.id;
                END;

                CREATE TRIGGER IF NOT EXISTS trg_items_au AFTER UPDATE OF title, series_id ON items BEGIN
                    DELETE FROM library_fts WHERE item_id = old.id;
                    INSERT INTO library_fts (item_id, title, series_title)
                    VALUES (new.id, new.title, COALESCE((SELECT title FROM series WHERE id = new.series_id), ''));
                END;

                INSERT INTO schema_migrations (version, applied_at) VALUES (4, datetime('now'));
                ",
            )?;
        }

        if current_version < 5 {
            info!("Applying schema migration v5 (watch_sessions)");
            conn.execute_batch(
                "
                CREATE TABLE IF NOT EXISTS watch_sessions (
                    id TEXT PRIMARY KEY,
                    fingerprint TEXT NOT NULL,
                    collection_id TEXT,
                    item_title TEXT NOT NULL,
                    start_time TEXT NOT NULL,
                    end_time TEXT NOT NULL,
                    start_pos_secs REAL NOT NULL,
                    end_pos_secs REAL NOT NULL,
                    completed INTEGER NOT NULL DEFAULT 0,
                    stopped_early INTEGER NOT NULL DEFAULT 0
                );
                CREATE INDEX IF NOT EXISTS idx_watch_sessions_time ON watch_sessions(start_time DESC);

                INSERT INTO schema_migrations (version, applied_at) VALUES (5, datetime('now'));
                ",
            )?;
        }

        if current_version < 6 {
            info!("Applying schema migration v6 (metadata_overrides and hidden_entities)");
            conn.execute_batch(
                "
                CREATE TABLE IF NOT EXISTS metadata_overrides (
                    fingerprint TEXT PRIMARY KEY,
                    title TEXT,
                    year INTEGER,
                    series_title TEXT,
                    season_number INTEGER,
                    episode_number INTEGER,
                    updated_at TEXT NOT NULL
                );
                CREATE TABLE IF NOT EXISTS hidden_entities (
                    key TEXT PRIMARY KEY,
                    hidden INTEGER NOT NULL DEFAULT 1
                );

                INSERT INTO schema_migrations (version, applied_at) VALUES (6, datetime('now'));
                ",
            )?;
        }

        if current_version < 7 {
            info!("Applying schema migration v7 (demo markers and folder media counts)");
            conn.execute_batch(
                "
                ALTER TABLE media_files ADD COLUMN is_demo INTEGER NOT NULL DEFAULT 0;
                ALTER TABLE series ADD COLUMN is_demo INTEGER NOT NULL DEFAULT 0;
                ALTER TABLE items ADD COLUMN is_demo INTEGER NOT NULL DEFAULT 0;
                ALTER TABLE collections ADD COLUMN is_demo INTEGER NOT NULL DEFAULT 0;
                ALTER TABLE watch_sessions ADD COLUMN is_demo INTEGER NOT NULL DEFAULT 0;
                ALTER TABLE bookmarks ADD COLUMN is_demo INTEGER NOT NULL DEFAULT 0;
                ALTER TABLE playback_positions ADD COLUMN is_demo INTEGER NOT NULL DEFAULT 0;
                CREATE TABLE folder_media_counts (
                    path TEXT PRIMARY KEY,
                    parent TEXT,
                    media_count_direct INTEGER NOT NULL DEFAULT 0,
                    media_count_total INTEGER NOT NULL DEFAULT 0,
                    updated_at TEXT NOT NULL
                );
                CREATE INDEX idx_folder_media_counts_parent ON folder_media_counts(parent);

                -- Mark only rows whose identifiers match the former built-in seed implementation.
                UPDATE collections SET is_demo = 1 WHERE id IN ('coll_devs', 'col_perfect_lie', 'col_video', 'col_fight_club');
                UPDATE items SET is_demo = 1 WHERE id IN ('item_tpl_s1e8', 'item_video_1', 'item_fc_1') OR id GLOB 'item_[0-9]*';
                UPDATE series SET is_demo = 1 WHERE id = 'The Perfect Lie';
                UPDATE playback_positions SET is_demo = 1 WHERE fingerprint IN ('fp_tpl_s1e8', 'fp_video_1', 'fp_fc_1');
                UPDATE media_files SET is_demo = 1 WHERE path LIKE '%Cosmic.Odyssey.2024.1080p.mkv' OR path LIKE '%Anthology.Series.S01E01.1080p.mkv';
                UPDATE bookmarks SET is_demo = 1 WHERE id IN ('b1', 'b2');
                UPDATE watch_sessions SET is_demo = 1 WHERE id IN ('sess_today_1', 'sess_today_2', 'sess_today_3', 'sess_midnight') OR id GLOB 'sess_past_[0-9]*';

                INSERT INTO schema_migrations (version, applied_at) VALUES (7, datetime('now'));
                "
            )?;
        }

        if current_version < 8 {
            info!("Applying schema migration v8 (canonical folders and exclusions)");
            conn.execute_batch(
                "ALTER TABLE media_files ADD COLUMN status TEXT NOT NULL DEFAULT 'active';
                 CREATE TABLE IF NOT EXISTS excluded_paths (
                    root_id TEXT NOT NULL REFERENCES folders(id) ON DELETE CASCADE,
                    path TEXT NOT NULL,
                    PRIMARY KEY(root_id, path)
                 );
                 CREATE INDEX IF NOT EXISTS idx_excluded_paths_root ON excluded_paths(root_id);
                 INSERT INTO schema_migrations (version, applied_at) VALUES (8, datetime('now'));",
            )?;

            let folders: Vec<(String, String)> = {
                let mut statement = conn.prepare("SELECT id, path FROM folders")?;
                let rows = statement
                    .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
                    .collect::<Result<_, _>>()?;
                rows
            };
            for (id, path) in folders {
                conn.execute(
                    "UPDATE OR IGNORE folders SET path = ?1 WHERE id = ?2",
                    params![normalize_path_string(&path), id],
                )?;
            }
            let files: Vec<(String, String)> = {
                let mut statement = conn.prepare("SELECT id, path FROM media_files")?;
                let rows = statement
                    .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
                    .collect::<Result<_, _>>()?;
                rows
            };
            for (id, path) in files {
                conn.execute(
                    "UPDATE OR IGNORE media_files SET path = ?1 WHERE id = ?2",
                    params![normalize_path_string(&path), id],
                )?;
            }
            rebuild_folder_counts_in_conn(&mut conn)?;
        }

        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS media_telemetry (
                fingerprint TEXT PRIMARY KEY,
                last_played_at TEXT,
                time_spent_secs REAL NOT NULL DEFAULT 0.0,
                skips_used INTEGER NOT NULL DEFAULT 0,
                audio_lang TEXT NOT NULL DEFAULT '',
                sub_lang TEXT NOT NULL DEFAULT '',
                tmdb_id INTEGER,
                genres_json TEXT NOT NULL DEFAULT '[]',
                vote_average REAL NOT NULL DEFAULT 0.0
            );
            CREATE TRIGGER IF NOT EXISTS prune_rematched_segments
            AFTER UPDATE OF tmdb_id ON media_telemetry
            WHEN NEW.tmdb_id IS NOT OLD.tmdb_id
            BEGIN
                DELETE FROM bookmarks WHERE fingerprint = NEW.fingerprint
                    AND (id GLOB 'tidb-*' OR id GLOB 'introdb-*' OR
                        (id GLOB 'web-*' AND lower(category) IN ('intro','recap','credits','outro','post_credits')));
                DELETE FROM settings_kv WHERE key IN ('tvdb/' || NEW.fingerprint, 'tmdb-details/' || NEW.fingerprint);
            END;
            CREATE TABLE IF NOT EXISTS series_metadata_cache (
                series_key TEXT PRIMARY KEY,
                json_data TEXT NOT NULL,
                fetched_at INTEGER NOT NULL
            );
            CREATE TABLE IF NOT EXISTS episode_ratings (
                rating_key TEXT PRIMARY KEY,
                rating TEXT NOT NULL,
                updated_at TEXT NOT NULL
            );",
        )?;

        Ok(())
    }

    pub fn get_all_episode_ratings(&self) -> Result<HashMap<String, String>, DbError> {
        let conn = self.conn.lock();
        let mut stmt = conn.prepare("SELECT rating_key, rating FROM episode_ratings")?;
        let rows = stmt.query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })?;
        let mut map = HashMap::new();
        for r in rows {
            let (k, v) = r?;
            map.insert(k, v);
        }
        Ok(map)
    }

    pub fn set_episode_rating(&self, rating_key: &str, rating: Option<&str>) -> Result<(), DbError> {
        let key = rating_key.trim();
        if key.is_empty() {
            return Ok(());
        }
        let conn = self.conn.lock();
        if let Some(val) = rating.map(str::trim).filter(|s| !s.is_empty()) {
            let now = Utc::now().to_rfc3339();
            conn.execute(
                "INSERT INTO episode_ratings (rating_key, rating, updated_at)
                 VALUES (?1, ?2, ?3)
                 ON CONFLICT(rating_key) DO UPDATE SET
                    rating = excluded.rating,
                    updated_at = excluded.updated_at;",
                params![key, val, now],
            )?;
        } else {
            conn.execute("DELETE FROM episode_ratings WHERE rating_key = ?1", params![key])?;
        }
        Ok(())
    }

    pub fn get_all_media_telemetry(&self) -> Result<HashMap<String, MediaTelemetry>, DbError> {
        let conn = self.conn.lock();
        let mut stmt = conn.prepare(
            "SELECT fingerprint, last_played_at, time_spent_secs, skips_used, audio_lang, sub_lang, tmdb_id, genres_json, vote_average FROM media_telemetry",
        )?;
        let rows = stmt.query_map([], |row| {
            let last_str: Option<String> = row.get(1)?;
            let last_played_at = last_str
                .as_deref()
                .and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok())
                .map(|dt| dt.with_timezone(&Utc));
            let genres_json: String = row.get(7)?;
            let genres: Vec<String> = serde_json::from_str(&genres_json).unwrap_or_default();
            let tmdb_raw: Option<i64> = row.get(6)?;
            Ok(MediaTelemetry {
                fingerprint: row.get(0)?,
                last_played_at,
                time_spent_secs: row.get(2)?,
                skips_used: row.get::<_, i64>(3)?.max(0) as u64,
                audio_lang: row.get(4)?,
                sub_lang: row.get(5)?,
                tmdb_id: tmdb_raw.and_then(|v| (v > 0).then_some(v as u64)),
                genres,
                vote_average: row.get::<_, f64>(8)? as f32,
            })
        })?;
        let mut map = HashMap::new();
        for r in rows {
            let item = r?;
            map.insert(item.fingerprint.clone(), item);
        }
        Ok(map)
    }

    pub fn record_media_play(&self, fingerprint: &str) -> Result<(), DbError> {
        let conn = self.conn.lock();
        let now = Utc::now().to_rfc3339();
        conn.execute(
            "INSERT INTO media_telemetry (fingerprint, last_played_at)
             VALUES (?1, ?2)
             ON CONFLICT(fingerprint) DO UPDATE SET last_played_at = excluded.last_played_at;",
            params![fingerprint, now],
        )?;
        Ok(())
    }

    pub fn add_media_time_and_skips(
        &self,
        fingerprint: &str,
        delta_secs: f64,
        delta_skips: u64,
    ) -> Result<(), DbError> {
        let conn = self.conn.lock();
        let now = Utc::now().to_rfc3339();
        conn.execute(
            "INSERT INTO media_telemetry (fingerprint, last_played_at, time_spent_secs, skips_used)
             VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(fingerprint) DO UPDATE SET
                last_played_at = excluded.last_played_at,
                time_spent_secs = media_telemetry.time_spent_secs + excluded.time_spent_secs,
                skips_used = media_telemetry.skips_used + excluded.skips_used;",
            params![fingerprint, now, delta_secs.max(0.0), delta_skips as i64],
        )?;
        Ok(())
    }

    pub fn update_media_langs(
        &self,
        fingerprint: &str,
        audio_lang: &str,
        sub_lang: &str,
    ) -> Result<(), DbError> {
        Self::update_media_langs_in(&self.conn.lock(), fingerprint, audio_lang, sub_lang)
    }

    fn update_media_langs_in(conn: &Connection, fingerprint: &str, audio_lang: &str, sub_lang: &str) -> Result<(), DbError> {
        conn.execute(
            "INSERT INTO media_telemetry (fingerprint, audio_lang, sub_lang)
             VALUES (?1, ?2, ?3)
             ON CONFLICT(fingerprint) DO UPDATE SET
                audio_lang = CASE WHEN excluded.audio_lang != '' THEN excluded.audio_lang ELSE media_telemetry.audio_lang END,
                sub_lang = excluded.sub_lang;",
            params![fingerprint, audio_lang, sub_lang],
        )?;
        Ok(())
    }

    pub fn set_tmdb_matches(&self, files: &[String], id: u64) -> Result<(), DbError> {
        self.write_matches(files.iter().map(|s| s.as_str()), id, &[])
    }

    pub fn save_tmdb_mapping(&self, overrides: &[crate::models::MetadataOverride], id: u64) -> Result<(), DbError> {
        self.write_matches(overrides.iter().map(|o| o.fingerprint.as_str()), id, overrides)
    }

    fn write_matches<'a>(&self, files: impl Iterator<Item = &'a str>, id: u64,
        overrides: &[crate::models::MetadataOverride]) -> Result<(), DbError> {
        let mut conn = self.conn.lock();
        let tx = conn.transaction()?;
        for fp in files {
            // A first manual match can replace an inferred ID that was never persisted.
            tx.execute("INSERT OR IGNORE INTO media_telemetry (fingerprint) VALUES (?1)", params![fp])?;
            tx.execute(
                "INSERT INTO settings_kv (key, val, updated_at)
                 SELECT 'rematched/' || fingerprint, ?2, datetime('now') FROM media_telemetry
                 WHERE fingerprint = ?1 AND tmdb_id IS NOT ?2
                 ON CONFLICT(key) DO UPDATE SET val = excluded.val, updated_at = excluded.updated_at",
                params![fp, id],
            )?;
            tx.execute(
                "INSERT INTO media_telemetry (fingerprint, tmdb_id, genres_json, vote_average)
                 VALUES (?1, ?2, '[]', 0)
                 ON CONFLICT(fingerprint) DO UPDATE SET tmdb_id = excluded.tmdb_id,
                 genres_json = '[]', vote_average = 0",
                params![fp, id],
            )?;
        }
        for ov in overrides {
            Self::write_metadata_override(&tx, ov)?;
            if let Some(series) = &ov.series_title {
                tx.execute(
                    "INSERT OR IGNORE INTO series (id, title, created_at) VALUES (?1, ?1, ?2)",
                    params![series, ov.updated_at.to_rfc3339()],
                )?;
            }
            tx.execute(
                "UPDATE items SET title = COALESCE(NULLIF(?2, ''), NULLIF(?3, ''), title),
                    series_id = ?2, season_number = ?4, episode_number = ?5
                 WHERE fingerprint = ?1",
                params![ov.fingerprint, ov.series_title, ov.title, ov.season_number, ov.episode_number],
            )?;
            tx.execute("DELETE FROM settings_kv WHERE key = ?1", params![format!("tmdb-details/{}", ov.fingerprint)])?;
        }
        tx.commit()?;
        Ok(())
    }

    pub fn update_media_tmdb(
        &self,
        fingerprint: &str,
        tmdb_id: u64,
        genres: &[String],
        vote_average: f32,
    ) -> Result<(), DbError> {
        Self::update_media_tmdb_in(&self.conn.lock(), fingerprint, tmdb_id, genres, vote_average)
    }

    fn update_media_tmdb_in(conn: &Connection, fingerprint: &str, tmdb_id: u64, genres: &[String], vote_average: f32) -> Result<(), DbError> {
        let genres_json = serde_json::to_string(genres).unwrap_or_else(|_| "[]".to_string());
        conn.execute(
            "INSERT INTO media_telemetry (fingerprint, tmdb_id, genres_json, vote_average)
             VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(fingerprint) DO UPDATE SET
                tmdb_id = excluded.tmdb_id,
                genres_json = excluded.genres_json,
                vote_average = excluded.vote_average;",
            params![fingerprint, tmdb_id as i64, genres_json, vote_average as f64],
        )?;
        Ok(())
    }

    pub fn seed_media_tmdb_if_unset(&self, fingerprint: &str, tmdb_id: u64) -> Result<(), DbError> {
        if fingerprint.is_empty() || tmdb_id == 0 {
            return Ok(());
        }
        let conn = self.conn.lock();
        conn.execute(
            "INSERT INTO media_telemetry (fingerprint, tmdb_id)
             VALUES (?1, ?2)
             ON CONFLICT(fingerprint) DO UPDATE SET
                tmdb_id = COALESCE(media_telemetry.tmdb_id, excluded.tmdb_id);",
            params![fingerprint, tmdb_id as i64],
        )?;
        Ok(())
    }

    pub fn save_playback_position(&self, pos: &PlaybackPosition) -> Result<(), DbError> {
        self.save_playback_positions(std::slice::from_ref(pos))
    }

    pub fn save_playback_positions(&self, positions: &[PlaybackPosition]) -> Result<(), DbError> {
        let mut conn = self.conn.lock();
        let tx = conn.transaction()?;
        Self::write_positions(&tx, positions)?;
        tx.commit()?;
        Ok(())
    }

    fn write_positions(conn: &Connection, positions: &[PlaybackPosition]) -> rusqlite::Result<()> {
        let mut stmt = conn.prepare(
            "INSERT INTO playback_positions (fingerprint, position_secs, duration_secs, completed, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(fingerprint) DO UPDATE SET
                position_secs = excluded.position_secs,
                duration_secs = excluded.duration_secs,
                completed = excluded.completed,
                updated_at = excluded.updated_at;",
        )?;
        for pos in positions {
            stmt.execute(params![
                pos.fingerprint,
                pos.position_secs,
                pos.duration_secs,
                pos.completed as i32,
                pos.updated_at.to_rfc3339()
            ])?;
        }
        Ok(())
    }

    pub fn record_watch_session(
        &self,
        session: &crate::models::WatchSession,
    ) -> Result<(), DbError> {
        Self::write_sessions(&self.conn.lock(), std::slice::from_ref(session))?;
        self.sync_history_json();
        Ok(())
    }

    pub fn save_playback_session(
        &self,
        position: &PlaybackPosition,
        session: &crate::models::WatchSession,
    ) -> Result<(), DbError> {
        let mut conn = self.conn.lock();
        let tx = conn.transaction()?;
        Self::write_positions(&tx, std::slice::from_ref(position))?;
        Self::write_sessions(&tx, std::slice::from_ref(session))?;
        tx.commit()?;
        drop(conn);
        self.sync_history_json();
        Ok(())
    }

    pub fn record_watch_sessions_batch(
        &self,
        sessions: &[crate::models::WatchSession],
    ) -> Result<(), DbError> {
        let mut conn = self.conn.lock();
        let tx = conn.transaction()?;
        Self::write_sessions(&tx, sessions)?;
        tx.commit()?;
        drop(conn);
        self.sync_history_json();
        Ok(())
    }

    fn write_sessions(conn: &Connection, sessions: &[WatchSession]) -> rusqlite::Result<()> {
        let mut stmt = conn.prepare(
            "INSERT INTO watch_sessions (id, fingerprint, collection_id, item_title, start_time, end_time, start_pos_secs, end_pos_secs, completed, stopped_early)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10);"
        )?;
        for session in sessions {
            stmt.execute(params![
                session.id,
                session.fingerprint,
                session.collection_id,
                session.item_title,
                session.start_time.to_rfc3339(),
                session.end_time.to_rfc3339(),
                session.start_pos_secs,
                session.end_pos_secs,
                session.completed as i32,
                session.stopped_early as i32,
            ])?;
        }
        Ok(())
    }

    fn row_to_session(row: &rusqlite::Row) -> rusqlite::Result<WatchSession> {
        let start_str: String = row.get(4)?;
        let end_str: String = row.get(5)?;
        Ok(WatchSession {
            id: row.get(0)?,
            fingerprint: row.get(1)?,
            collection_id: row.get(2)?,
            item_title: row.get(3)?,
            start_time: chrono::DateTime::parse_from_rfc3339(&start_str)
                .map(|d| d.with_timezone(&chrono::Utc))
                .unwrap_or_else(|_| chrono::Utc::now()),
            end_time: chrono::DateTime::parse_from_rfc3339(&end_str)
                .map(|d| d.with_timezone(&chrono::Utc))
                .unwrap_or_else(|_| chrono::Utc::now()),
            start_pos_secs: row.get(6)?,
            end_pos_secs: row.get(7)?,
            completed: row.get::<_, i32>(8)? != 0,
            stopped_early: row.get::<_, i32>(9)? != 0,
        })
    }

    pub fn get_watch_sessions(
        &self,
        limit: usize,
    ) -> Result<Vec<crate::models::WatchSession>, DbError> {
        let conn = self.conn.lock();
        let mut stmt = conn.prepare(
            "SELECT id, fingerprint, collection_id, item_title, start_time, end_time, start_pos_secs, end_pos_secs, completed, stopped_early
             FROM watch_sessions ORDER BY start_time DESC, end_time DESC LIMIT ?1;"
        )?;
        let rows = stmt.query_map(params![limit as i64], Self::row_to_session)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Remove exactly the checkpoints represented by one History session.
    pub fn delete_watch_checkpoints(&self, checkpoints: &[WatchSession]) -> Result<(), DbError> {
        let mut conn = self.conn.lock();
        let tx = conn.transaction()?;
        {
            let mut stmt = tx.prepare("DELETE FROM watch_sessions WHERE id = ?1")?;
            for save in checkpoints {
                stmt.execute(params![save.id])?;
            }
        }
        tx.commit()?;
        drop(conn);
        self.sync_history_json();
        Ok(())
    }

    pub fn delete_watch_session(&self, id: &str) -> Result<(), DbError> {
        let conn = self.conn.lock();
        conn.execute("DELETE FROM watch_sessions WHERE id = ?1;", params![id])?;
        drop(conn);
        self.sync_history_json();
        Ok(())
    }

    pub fn get_watch_session_by_id(
        &self,
        id: &str,
    ) -> Result<Option<crate::models::WatchSession>, DbError> {
        let conn = self.conn.lock();
        let mut stmt = conn.prepare(
            "SELECT id, fingerprint, collection_id, item_title, start_time, end_time, start_pos_secs, end_pos_secs, completed, stopped_early
             FROM watch_sessions WHERE id = ?1;",
        )?;
        Ok(stmt.query_row(params![id], Self::row_to_session).optional()?)
    }

    pub fn get_watch_sessions_heatmap(&self) -> Result<Vec<(String, usize, f64)>, DbError> {
        let conn = self.conn.lock();
        let mut stmt = conn.prepare(
            "SELECT date(start_time, 'localtime') as day,
                    COUNT(*),
                    COALESCE(SUM(abs(end_pos_secs - start_pos_secs)), 0.0)
             FROM watch_sessions
             WHERE datetime(start_time) >= datetime('now', '-365 days')
             GROUP BY day
             ORDER BY day ASC;",
        )?;
        let rows = stmt.query_map([], |row| {
            let day: String = row.get(0)?;
            let count: i64 = row.get(1)?;
            let secs: f64 = row.get(2)?;
            Ok((day, count as usize, secs))
        })?;
        let mut res = Vec::new();
        for r in rows {
            res.push(r?);
        }
        Ok(res)
    }

    pub fn clear_watch_sessions(&self, reset_positions: bool) -> Result<(), DbError> {
        let mut conn = self.conn.lock();
        let tx = conn.transaction()?;
        tx.execute("DELETE FROM watch_sessions;", [])?;
        if reset_positions {
            tx.execute("DELETE FROM playback_positions;", [])?;
        }
        tx.commit()?;
        drop(conn);
        self.sync_history_json();
        Ok(())
    }

    pub fn get_watch_sessions_count(&self) -> Result<usize, DbError> {
        let conn = self.conn.lock();
        let count: i64 =
            conn.query_row("SELECT COUNT(*) FROM watch_sessions;", [], |r| r.get(0))?;
        Ok(count as usize)
    }

    pub fn get_watch_sessions_filtered(
        &self,
        search_query: Option<&str>,
        filter_pill: &str,
        day_filter: Option<&str>,
        offset: usize,
        limit: usize,
    ) -> Result<(Vec<crate::models::WatchSession>, usize), DbError> {
        let conn = self.conn.lock();

        let mut conditions = Vec::new();
        let mut params_vec: Vec<rusqlite::types::Value> = Vec::new();

        if let Some(q) = search_query {
            let trimmed = q.trim();
            if !trimmed.is_empty() {
                conditions.push("item_title LIKE ?".to_string());
                params_vec.push(rusqlite::types::Value::Text(format!("%{}%", trimmed)));
            }
        }

        match filter_pill.to_lowercase().as_str() {
            "stopped early" | "stopped_early" | "stoppedearly" => {
                conditions.push("stopped_early = 1".to_string());
            }
            "finished" => {
                conditions.push("completed = 1".to_string());
            }
            "local" => {
            }
            _ => {}
        }

        if let Some(day) = day_filter {
            let trimmed = day.trim();
            if !trimmed.is_empty() {
                conditions.push("date(start_time, 'localtime') = ?".to_string());
                params_vec.push(rusqlite::types::Value::Text(trimmed.to_string()));
            }
        }

        let where_clause = if conditions.is_empty() {
            String::new()
        } else {
            format!("WHERE {}", conditions.join(" AND "))
        };

        let count_sql = format!("SELECT COUNT(*) FROM watch_sessions {};", where_clause);
        let mut count_stmt = conn.prepare(&count_sql)?;
        let count_params = rusqlite::params_from_iter(params_vec.iter());
        let total_count: i64 = count_stmt.query_row(count_params, |r| r.get(0))?;

        let query_sql = format!(
            "SELECT id, fingerprint, collection_id, item_title, start_time, end_time, start_pos_secs, end_pos_secs, completed, stopped_early
             FROM watch_sessions {}
             ORDER BY start_time DESC LIMIT ? OFFSET ?;",
            where_clause
        );
        let mut query_stmt = conn.prepare(&query_sql)?;
        let mut query_params_vec = params_vec;
        query_params_vec.push(rusqlite::types::Value::Integer(limit as i64));
        query_params_vec.push(rusqlite::types::Value::Integer(offset as i64));

        let rows =
            query_stmt.query_map(rusqlite::params_from_iter(query_params_vec.iter()), Self::row_to_session)?;

        Ok((rows.collect::<rusqlite::Result<_>>()?, total_count as usize))
    }

    pub fn get_folders(&self) -> Result<Vec<FolderRecord>, DbError> {
        let conn = self.conn.lock();
        let mut stmt = conn.prepare(
            "SELECT id, path, folder_type, enabled, ignore_globs, last_scanned_at, created_at
             FROM folders ORDER BY created_at ASC;",
        )?;
        let rows = stmt.query_map([], |row| {
            let last_scanned_str: Option<String> = row.get(5)?;
            let created_str: String = row.get(6)?;
            Ok(FolderRecord {
                id: row.get(0)?,
                path: row.get(1)?,
                folder_type: row.get(2)?,
                enabled: row.get::<_, i32>(3)? != 0,
                ignore_globs: row.get(4)?,
                last_scanned_at: last_scanned_str
                    .and_then(|s| chrono::DateTime::parse_from_rfc3339(&s).ok())
                    .map(|d| d.with_timezone(&Utc)),
                created_at: chrono::DateTime::parse_from_rfc3339(&created_str)
                    .map(|d| d.with_timezone(&Utc))
                    .unwrap_or_else(|_| Utc::now()),
            })
        })?;
        let mut folders = Vec::new();
        for r in rows {
            folders.push(r?);
        }
        Ok(folders)
    }

    pub fn get_folder_by_path(&self, path: &Path) -> Result<Option<FolderRecord>, DbError> {
        let wanted = normalize_path_string(&path.to_string_lossy());
        Ok(self.get_folders()?.into_iter().find(|folder| {
            if cfg!(windows) {
                folder.path.eq_ignore_ascii_case(&wanted)
            } else {
                folder.path == wanted
            }
        }))
    }

    pub fn get_all_excluded_paths(&self) -> Result<Vec<String>, DbError> {
        let conn = self.conn.lock();
        let mut statement = conn.prepare("SELECT DISTINCT path FROM excluded_paths ORDER BY path")?;
        let rows = statement.query_map([], |row| row.get(0))?;
        Ok(rows.collect::<Result<Vec<String>, _>>()?)
    }

    pub fn get_excluded_paths(&self, root_id: &str) -> Result<Vec<String>, DbError> {
        let conn = self.conn.lock();
        let mut statement =
            conn.prepare("SELECT path FROM excluded_paths WHERE root_id = ?1 ORDER BY path")?;
        let rows = statement.query_map(params![root_id], |row| row.get(0))?;
        Ok(rows.collect::<Result<Vec<String>, _>>()?)
    }

    pub fn get_excluded_paths_under_root(&self, root: &Path) -> Result<Vec<String>, DbError> {
        match self.get_folder_by_path(root)? {
            Some(folder) => self.get_excluded_paths(&folder.id),
            None => Ok(Vec::new()),
        }
    }

    pub fn is_path_excluded(&self, path: &Path) -> Result<bool, DbError> {
        let excludes = self.get_all_excluded_paths()?;
        Ok(excludes
            .iter()
            .any(|excluded| path_is_within(path, Path::new(excluded))))
    }

    pub fn purge_excluded_items(&self) -> Result<usize, DbError> {
        let excluded_paths = self.get_all_excluded_paths()?;
        self.purge_items_matching(&excluded_paths, 0)
    }

    /// Startup purge: delete every indexed item that no longer belongs
    /// in the library —
    /// - its file lives under an excluded path, or
    /// - its file lives under a folder that is no longer in `folders`
    ///   (removed folder; soft-removed rows from older builds included),
    /// - or it is smaller than `min_size_bytes` (0 = no size floor).
    ///
    /// Runs once at startup (see shell_app::new) so stale rows from
    /// removed folders, excluded subfolders, and pre-rule scans
    /// (< 5 MiB) disappear from the DB instead of lingering forever.
    /// Returns the number of media_files rows deleted.
    pub fn purge_stale_items(&self, min_size_bytes: u64) -> Result<usize, DbError> {
        let excluded_paths = self.get_all_excluded_paths()?;
        let folder_roots: Vec<String> = {
            let conn = self.conn.lock();
            let mut stmt = conn.prepare("SELECT path FROM folders")?;
            let rows = stmt.query_map([], |row| row.get::<_, String>(0))?;
            rows.collect::<Result<Vec<String>, _>>()?
        };
        let removed = self.purge_items_matching(&excluded_paths, min_size_bytes)?;
        Ok(removed + self.purge_items_outside_folders(&folder_roots)?)
    }

    fn purge_items_outside_folders(&self, folder_roots: &[String]) -> Result<usize, DbError> {
        self.purge_files_where(|path, _| {
            !folder_roots.iter().any(|root| path_is_within(path, Path::new(root)))
        })
    }

    fn purge_items_matching(
        &self,
        excluded_paths: &[String],
        min_size_bytes: u64,
    ) -> Result<usize, DbError> {
        self.purge_files_where(|path, size_bytes| {
            let is_excluded = excluded_paths.iter().any(|ex| path_is_within(path, Path::new(ex)));
            let is_too_small = (size_bytes.max(0) as u64) < min_size_bytes
                && (size_bytes <= 0 || crate::path_utils::audio_mime(path).is_none());
            is_excluded || is_too_small
        })
    }

    fn purge_files_where(&self, remove: impl Fn(&Path, i64) -> bool) -> Result<usize, DbError> {
        let mut conn = self.conn.lock();
        let mut ids = Vec::new();
        let mut fingerprints = Vec::new();
        {
            let mut stmt = conn.prepare("SELECT id, path, fingerprint, size_bytes FROM media_files")?;
            let mut rows = stmt.query([])?;
            while let Some(row) = rows.next()? {
                let path: String = row.get(1)?;
                if remove(Path::new(&path), row.get(3)?) {
                    ids.push(row.get(0)?);
                    fingerprints.push(row.get(2)?);
                }
            }
        }
        let tx = conn.transaction()?;
        Self::delete_media_files(&tx, &ids, &fingerprints)?;
        // NULL NOT IN an empty table is true in SQLite. Direct opens have
        // no file_id even when their playlist membership is still valid.
        tx.execute(
            "DELETE FROM items WHERE file_id IS NOT NULL
             AND file_id NOT IN (SELECT id FROM media_files)
             AND fingerprint NOT IN (SELECT fingerprint FROM media_files)",
            [],
        )?;
        write_folder_counts(&tx)?;
        tx.commit()?;
        Ok(ids.len())
    }

    fn delete_media_files(tx: &Connection, ids: &[String], fingerprints: &[String]) -> Result<(), DbError> {
        for id in ids {
            tx.execute("DELETE FROM items WHERE file_id = ?1", params![id])?;
            tx.execute("DELETE FROM media_files WHERE id = ?1", params![id])?;
        }
        for fp in fingerprints {
            tx.execute("DELETE FROM items WHERE fingerprint = ?1 AND NOT EXISTS (SELECT 1 FROM media_files WHERE fingerprint = ?1)", params![fp])?;
            tx.execute("DELETE FROM analysis_queue WHERE fingerprint = ?1 AND NOT EXISTS (SELECT 1 FROM media_files WHERE fingerprint = ?1)", params![fp])?;
        }
        Ok(())
    }

    fn delete_media_under(tx: &Connection, roots: &[std::path::PathBuf]) -> Result<(), DbError> {
        let mut stmt = tx.prepare("SELECT id, path, fingerprint FROM media_files")?;
        let mut rows = stmt.query([])?;
        let mut ids = Vec::new();
        let mut fps = Vec::new();
        while let Some(row) = rows.next()? {
            let path: String = row.get(1)?;
            if roots.iter().any(|root| path_is_within(Path::new(&path), root)) {
                ids.push(row.get(0)?);
                fps.push(row.get(2)?);
            }
        }
        Self::delete_media_files(tx, &ids, &fps)
    }

    pub fn exclude_subfolder(&self, root_id: &str, path: &Path) -> Result<(), DbError> {
        let normalized = normalize_path_string(&path.to_string_lossy());
        let mut conn = self.conn.lock();
        let tx = conn.transaction()?;
        tx.execute(
            "INSERT OR IGNORE INTO excluded_paths(root_id, path) VALUES (?1, ?2)",
            params![root_id, normalized],
        )?;
        Self::delete_media_under(&tx, &[path.to_path_buf()])?;
        write_folder_counts(&tx)?;
        tx.commit()?;
        Ok(())
    }

    pub fn include_excluded_subfolder(&self, root_id: &str, path: &Path) -> Result<(), DbError> {
        let normalized = normalize_path_string(&path.to_string_lossy());
        let mut conn = self.conn.lock();
        let tx = conn.transaction()?;
        tx.execute(
            "DELETE FROM excluded_paths WHERE root_id = ?1 AND path = ?2",
            params![root_id, normalized],
        )?;
        let excludes: Vec<String> = {
            let mut statement = tx.prepare("SELECT path FROM excluded_paths WHERE root_id = ?1")?;
            let rows = statement
                .query_map(params![root_id], |row| row.get(0))?
                .collect::<Result<_, _>>()?;
            rows
        };
        let files: Vec<(String, String)> = {
            let mut statement = tx.prepare("SELECT id, path FROM media_files")?;
            let rows = statement
                .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
                .collect::<Result<_, _>>()?;
            rows
        };
        for (id, file_path) in files {
            let file = Path::new(&file_path);
            if path_is_within(file, path)
                && !excludes
                    .iter()
                    .any(|exclude| path_is_within(file, Path::new(exclude)))
            {
                tx.execute(
                    "UPDATE media_files SET status = 'active' WHERE id = ?1",
                    params![id],
                )?;
            }
        }
        write_folder_counts(&tx)?;
        tx.commit()?;
        Ok(())
    }

    pub fn restore_removed_media_under(&self, root: &Path) -> Result<(), DbError> {
        let mut conn = self.conn.lock();
        let tx = conn.transaction()?;
        Self::restore_removed_in(&tx, root)?;
        write_folder_counts(&tx)?;
        tx.commit()?;
        Ok(())
    }

    fn restore_removed_in(tx: &Connection, root: &Path) -> Result<(), DbError> {
        let files: Vec<(String, String)> = {
            let mut statement =
                tx.prepare("SELECT id, path FROM media_files WHERE status = 'removed'")?;
            let rows = statement
                .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
                .collect::<Result<_, _>>()?;
            rows
        };
        for (id, path) in files {
            if path_is_within(Path::new(&path), root) {
                tx.execute(
                    "UPDATE media_files SET status = 'active' WHERE id = ?1",
                    params![id],
                )?;
            }
        }
        Ok(())
    }

    pub fn remove_folder_from_library(&self, root: &Path) -> Result<(), DbError> {
        let Some(folder) = self.get_folder_by_path(root)? else {
            return Err(DbError::NotFound(root.display().to_string()));
        };
        let mut conn = self.conn.lock();
        let tx = conn.transaction()?;
        Self::delete_media_under(&tx, &[root.to_path_buf()])?;
        tx.execute(
            "DELETE FROM folder_media_counts WHERE path = ?1",
            params![folder.path],
        )?;
        tx.execute(
            "DELETE FROM excluded_paths WHERE root_id = ?1",
            params![folder.id],
        )?;
        tx.execute("DELETE FROM folders WHERE id = ?1", params![folder.id])?;
        write_folder_counts(&tx)?;
        tx.commit()?;
        Ok(())
    }

    pub fn folder_media_counts(&self) -> Result<HashMap<String, usize>, DbError> {
        let conn = self.conn.lock();
        let mut statement =
            conn.prepare("SELECT path, media_count_total FROM folder_media_counts")?;
        let rows = statement.query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?))
        })?;
        let mut counts = HashMap::new();
        for row in rows {
            let (path, count) = row?;
            counts.insert(normalize_path_string(&path), count.max(0) as usize);
        }
        Ok(counts)
    }

    pub fn rebuild_folder_media_counts(&self) -> Result<(), DbError> {
        let mut conn = self.conn.lock();
        rebuild_folder_counts_in_conn(&mut conn)?;
        Ok(())
    }

    pub fn save_folder(&self, folder: &FolderRecord) -> Result<(), DbError> {
        Self::save_folder_in(&self.conn.lock(), folder)
    }

    fn save_folder_in(conn: &Connection, folder: &FolderRecord) -> Result<(), DbError> {
        let normalized_path = normalize_path_string(&folder.path);
        conn.execute(
            "INSERT INTO folders (id, path, folder_type, enabled, ignore_globs, last_scanned_at, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
             ON CONFLICT(id) DO UPDATE SET
                path = excluded.path,
                folder_type = excluded.folder_type,
                enabled = excluded.enabled,
                ignore_globs = excluded.ignore_globs,
                last_scanned_at = excluded.last_scanned_at;",
            params![
                folder.id,
                normalized_path,
                folder.folder_type,
                folder.enabled as i32,
                folder.ignore_globs,
                folder.last_scanned_at.map(|t| t.to_rfc3339()),
                folder.created_at.to_rfc3339(),
            ],
        )?;
        Ok(())
    }

    pub fn add_folder_path(&self, path: &Path) -> Result<FolderRecord, DbError> {
        self.register_folder(path, false)
    }

    /// The sharing editor explicitly selects a tree. Keep existing exclusions
    /// but do not create new ones for each child of a newly registered root.
    pub fn add_shared_folder_tree(&self, path: &Path) -> Result<FolderRecord, DbError> {
        self.register_folder(path, true)
    }

    fn register_folder(&self, path: &Path, recursive: bool) -> Result<FolderRecord, DbError> {
        if let Some(folder) = self.get_folder_by_path(path)? {
            return Ok(folder);
        }
        let normalized = normalize_path_string(&path.to_string_lossy());
        let folder = FolderRecord {
            id: format!(
                "folder-{:016x}",
                normalized
                    .bytes()
                    .fold(0xcbf29ce484222325u64, |h, b| (h ^ b as u64)
                        .wrapping_mul(0x100000001b3))
            ),
            path: normalized,
            folder_type: "Other".to_owned(),
            enabled: true,
            ignore_globs: None,
            last_scanned_at: None,
            created_at: Utc::now(),
        };
        // A non-recursive registration must never publish a partially excluded tree.
        let mut exclusions = Vec::new();
        if !recursive && path.is_dir() {
            for entry in std::fs::read_dir(path)? {
                let child = entry?.path();
                if child.is_dir() {
                    exclusions.push(child);
                }
            }
        }
        let mut conn = self.conn.lock();
        let tx = conn.transaction()?;
        Self::save_folder_in(&tx, &folder)?;
        Self::restore_removed_in(&tx, path)?;
        for child in &exclusions {
            tx.execute(
                "INSERT OR IGNORE INTO excluded_paths(root_id, path) VALUES (?1, ?2)",
                params![folder.id, normalize_path_string(&child.to_string_lossy())],
            )?;
        }
        if !exclusions.is_empty() {
            Self::delete_media_under(&tx, &exclusions)?;
        }
        write_folder_counts(&tx)?;
        tx.commit()?;
        Ok(folder)
    }

    pub fn delete_folder(&self, id: &str) -> Result<(), DbError> {
        let conn = self.conn.lock();
        conn.execute("DELETE FROM folders WHERE id = ?1;", params![id])?;
        Ok(())
    }

    pub fn set_folder_enabled(&self, id: &str, enabled: bool) -> Result<(), DbError> {
        let conn = self.conn.lock();
        conn.execute(
            "UPDATE folders SET enabled = ?1 WHERE id = ?2;",
            params![enabled as i32, id],
        )?;
        Ok(())
    }

    pub fn relink_file_by_fingerprint(
        &self,
        fingerprint: &str,
        new_path: &str,
    ) -> Result<(), DbError> {
        self.relink_file_path("", new_path, fingerprint)
    }

    pub fn mark_items_missing_status(
        &self,
        missing: bool,
        fingerprints: &[String],
    ) -> Result<(), DbError> {
        let conn = self.conn.lock();
        for fp in fingerprints {
            conn.execute(
                "UPDATE media_files SET is_missing = ?1 WHERE fingerprint = ?2;",
                params![missing as i32, fp],
            )?;
            conn.execute(
                "UPDATE items SET is_missing = ?1 WHERE fingerprint = ?2;",
                params![missing as i32, fp],
            )?;
        }
        Ok(())
    }

    pub fn save_series(&self, id: &str, title: &str, year: Option<u32>) -> Result<(), DbError> {
        let conn = self.conn.lock();
        conn.execute(
            "INSERT INTO series (id, title, year, created_at) VALUES (?1, ?2, ?3, datetime('now'))
             ON CONFLICT(id) DO UPDATE SET title = excluded.title, year = excluded.year;",
            params![id, title, year],
        )?;
        Ok(())
    }

    pub fn get_library_stats(&self) -> Result<(usize, usize, usize, f64), DbError> {
        let conn = self.conn.lock();
        let movies_count: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM items WHERE series_id IS NULL;",
                [],
                |r| r.get(0),
            )?;

        let series_count: i64 = conn
            .query_row(
                "SELECT COUNT(DISTINCT series_id) FROM items WHERE series_id IS NOT NULL;",
                [],
                |r| r.get(0),
            )?;

        let total_items: i64 = conn
            .query_row("SELECT COUNT(*) FROM items;", [], |r| r.get(0))?;

        let total_duration: f64 = conn
            .query_row("SELECT COALESCE(SUM(duration), 0.0) FROM items;", [], |r| {
                r.get(0)
            })?;

        Ok((
            movies_count as usize,
            series_count as usize,
            total_items as usize,
            total_duration,
        ))
    }

    pub fn get_storage_stats(&self) -> Result<Vec<(String, u64, usize)>, DbError> {
        let conn = self.conn.lock();
        let mut stmt = conn.prepare(
            "SELECT COALESCE(f.path, 'Unlinked'), COALESCE(SUM(mf.size_bytes), 0), COUNT(mf.id)
             FROM media_files mf
             LEFT JOIN folders f ON f.id = mf.folder_id
             GROUP BY mf.folder_id;",
        )?;
        let rows = stmt.query_map([], |r| {
            let path: String = r.get(0)?;
            let bytes: i64 = r.get(1)?;
            let count: i64 = r.get(2)?;
            Ok((path, bytes as u64, count as usize))
        })?;
        let mut stats = Vec::new();
        for res in rows {
            stats.push(res?);
        }
        Ok(stats)
    }

    fn row_to_position(row: &rusqlite::Row) -> rusqlite::Result<PlaybackPosition> {
        let updated_str: String = row.get(4)?;
        let updated_at = chrono::DateTime::parse_from_rfc3339(&updated_str)
            .map(|dt| dt.with_timezone(&Utc))
            .unwrap_or_else(|_| Utc::now());

        Ok(PlaybackPosition {
            fingerprint: row.get(0)?,
            position_secs: row.get(1)?,
            duration_secs: row.get(2)?,
            completed: row.get::<_, i32>(3)? != 0,
            updated_at,
        })
    }

    pub fn get_playback_position(
        &self,
        fingerprint: &str,
    ) -> Result<Option<PlaybackPosition>, DbError> {
        let conn = self.conn.lock();
        let mut stmt = conn.prepare(
            "SELECT fingerprint, position_secs, duration_secs, completed, updated_at
             FROM playback_positions WHERE fingerprint = ?1",
        )?;
        let pos = stmt
            .query_row(params![fingerprint], Self::row_to_position)
            .optional()?;

        Ok(pos)
    }

    /// Replaying a completed episode must not make it new again.
    pub fn completed_fingerprints(&self) -> Result<std::collections::HashSet<String>, DbError> {
        let conn = self.conn.lock();
        let mut stmt = conn.prepare(
            "SELECT fingerprint FROM playback_positions WHERE completed = 1
             UNION SELECT fingerprint FROM watch_sessions WHERE completed = 1",
        )?;
        let rows = stmt.query_map([], |row| row.get(0))?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    pub fn get_all_playback_positions(
        &self,
    ) -> Result<std::collections::HashMap<String, PlaybackPosition>, DbError> {
        let conn = self.conn.lock();
        let mut stmt = conn.prepare(
            "SELECT fingerprint, position_secs, duration_secs, completed, updated_at
             FROM playback_positions",
        )?;
        let rows = stmt.query_map([], Self::row_to_position)?;

        let mut map = std::collections::HashMap::new();
        for res in rows {
            let pos = res?;
            map.insert(pos.fingerprint.clone(), pos);
        }
        Ok(map)
    }

    pub fn save_track_selection(
        &self, fp: &str, audio: Option<i64>, subtitles: Option<i64>,
        audio_lang: &str, sub_lang: &str,
    ) -> Result<(), DbError> {
        let mut conn = self.conn.lock();
        let tx = conn.transaction()?;
        Self::save_track_prefs_in(&tx, fp, audio, subtitles)?;
        Self::update_media_langs_in(&tx, fp, audio_lang, sub_lang)?;
        tx.commit()?;
        Ok(())
    }

    pub fn apply_bookmark_edits(&self, added: &[Bookmark], deleted: &[String]) -> Result<(), DbError> {
        let mut conn = self.conn.lock();
        let tx = conn.transaction()?;
        for bookmark in added {
            Self::save_bookmark_in(&tx, bookmark)?;
        }
        for id in deleted {
            tx.execute("DELETE FROM bookmarks WHERE id = ?1", params![id])?;
        }
        tx.commit()?;
        Ok(())
    }

    pub fn save_tmdb_details(
        &self, fp: &str, id: u64, genres: &[String], vote: f32, details: &str,
    ) -> Result<(), DbError> {
        let mut conn = self.conn.lock();
        let tx = conn.transaction()?;
        Self::update_media_tmdb_in(&tx, fp, id, genres, vote)?;
        Self::set_kv_in(&tx, &format!("tmdb-details/{fp}"), details)?;
        tx.commit()?;
        Ok(())
    }

    pub fn save_track_prefs(
        &self,
        fingerprint: &str,
        audio_track_id: Option<i64>,
        sub_track_id: Option<i64>,
    ) -> Result<(), DbError> {
        Self::save_track_prefs_in(&self.conn.lock(), fingerprint, audio_track_id, sub_track_id)
    }

    fn save_track_prefs_in(conn: &Connection, fingerprint: &str, audio_track_id: Option<i64>, sub_track_id: Option<i64>) -> Result<(), DbError> {
        conn.execute(
            "INSERT INTO media_track_prefs (fingerprint, audio_track_id, sub_track_id, updated_at)
             VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(fingerprint) DO UPDATE SET
               audio_track_id = COALESCE(?2, media_track_prefs.audio_track_id),
               sub_track_id = ?3,
               updated_at = ?4;",
            params![fingerprint, audio_track_id, sub_track_id, Utc::now().to_rfc3339()],
        )?;
        Ok(())
    }

    pub fn get_track_prefs(
        &self,
        fingerprint: &str,
    ) -> Result<Option<TrackPreferences>, DbError> {
        let conn = self.conn.lock();
        let mut stmt = conn.prepare(
            "SELECT audio_track_id, sub_track_id FROM media_track_prefs WHERE fingerprint = ?1;",
        )?;
        let res = stmt.query_row(params![fingerprint], |row| {
            Ok((row.get::<_, Option<i64>>(0)?, row.get::<_, Option<i64>>(1)?))
        });
        match res {
            Ok(pair) => Ok(Some(pair)),
            Err(rusqlite::Error::QueryReturnedNoRows) => Ok(None),
            Err(e) => Err(DbError::Sqlite(e)),
        }
    }

    pub fn get_all_metadata_overrides(
        &self,
    ) -> Result<std::collections::HashMap<String, crate::models::MetadataOverride>, DbError> {
        self.get_metadata_overrides()
    }

    pub fn get_metadata_overrides(
        &self,
    ) -> Result<std::collections::HashMap<String, crate::models::MetadataOverride>, DbError> {
        let conn = self.conn.lock();
        let mut stmt = conn.prepare(
            "SELECT fingerprint, title, year, series_title, season_number, episode_number, updated_at
             FROM metadata_overrides",
        )?;
        let rows = stmt.query_map([], |row| {
            let updated_str: String = row.get(6)?;
            let updated_at = chrono::DateTime::parse_from_rfc3339(&updated_str)
                .map(|dt| dt.with_timezone(&Utc))
                .unwrap_or_else(|_| Utc::now());

            Ok(crate::models::MetadataOverride {
                fingerprint: row.get(0)?,
                title: row.get(1)?,
                year: row.get(2)?,
                series_title: row.get(3)?,
                season_number: row.get(4)?,
                episode_number: row.get(5)?,
                updated_at,
            })
        })?;

        let mut map = std::collections::HashMap::new();
        for res in rows {
            let ov = res?;
            map.insert(ov.fingerprint.clone(), ov);
        }
        Ok(map)
    }

    pub fn save_metadata_override(
        &self,
        ov: &crate::models::MetadataOverride,
    ) -> Result<(), DbError> {
        let conn = self.conn.lock();
        Self::write_metadata_override(&conn, ov)
    }

    fn write_metadata_override(conn: &Connection, ov: &crate::models::MetadataOverride) -> Result<(), DbError> {
        conn.execute(
            "INSERT INTO metadata_overrides (fingerprint, title, year, series_title, season_number, episode_number, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
             ON CONFLICT(fingerprint) DO UPDATE SET
                title = excluded.title,
                year = excluded.year,
                series_title = excluded.series_title,
                season_number = excluded.season_number,
                episode_number = excluded.episode_number,
                updated_at = excluded.updated_at;",
            params![
                ov.fingerprint,
                ov.title,
                ov.year,
                ov.series_title,
                ov.season_number,
                ov.episode_number,
                ov.updated_at.to_rfc3339(),
            ],
        )?;
        Ok(())
    }

    pub fn set_series_hidden(&self, series_key: &str, hidden: bool) -> Result<(), DbError> {
        let conn = self.conn.lock();
        if hidden {
            conn.execute(
                "INSERT INTO hidden_entities (key, hidden) VALUES (?1, 1) ON CONFLICT(key) DO UPDATE SET hidden = 1;",
                params![series_key],
            )?;
        } else {
            conn.execute(
                "DELETE FROM hidden_entities WHERE key = ?1;",
                params![series_key],
            )?;
        }
        Ok(())
    }

    pub fn set_item_hidden(&self, fingerprint: &str, hidden: bool) -> Result<(), DbError> {
        let conn = self.conn.lock();
        if hidden {
            conn.execute(
                "INSERT INTO hidden_entities (key, hidden) VALUES (?1, 1) ON CONFLICT(key) DO UPDATE SET hidden = 1;",
                params![fingerprint],
            )?;
        } else {
            conn.execute(
                "DELETE FROM hidden_entities WHERE key = ?1;",
                params![fingerprint],
            )?;
        }
        Ok(())
    }

    pub fn delete_series(&self, series_key: &str) -> Result<(), DbError> {
        let conn = self.conn.lock();
        conn.execute(
            "DELETE FROM items WHERE series_id = ?1 OR title = ?1;",
            params![series_key],
        )?;
        // Series artwork and descriptions remain available to watch history.
        // Library membership is determined by items, not by this metadata row.
        Ok(())
    }

    pub fn delete_item_by_fingerprint(&self, fingerprint: &str) -> Result<(), DbError> {
        let conn = self.conn.lock();
        conn.execute(
            "DELETE FROM items WHERE fingerprint = ?1;",
            params![fingerprint],
        )?;
        Ok(())
    }

    pub fn get_history(&self, limit: usize) -> Result<Vec<HistoryEntry>, DbError> {
        let conn = self.conn.lock();
        let mut stmt = conn.prepare(
            "SELECT 
                c.id, c.name, c.collection_type, c.current_index, c.last_played_at,
                (SELECT COUNT(*) FROM collection_items ci WHERE ci.collection_id = c.id) as total_items,
                COALESCE(i.title, c.name) as current_title,
                COALESCE(i.fingerprint, '') as current_fingerprint,
                COALESCE(p.position_secs, 0.0) as pos_secs,
                COALESCE(p.duration_secs, 0.0) as dur_secs
             FROM collections c
             LEFT JOIN collection_items ci ON ci.collection_id = c.id AND ci.position_order = c.current_index
             LEFT JOIN items i ON i.id = ci.item_id
             LEFT JOIN playback_positions p ON p.fingerprint = i.fingerprint
             WHERE c.last_played_at IS NOT NULL
             ORDER BY c.last_played_at DESC
             LIMIT ?1"
        )?;

        let rows = stmt.query_map(params![limit as i64], |row| {
            let last_played_str: Option<String> = row.get(4)?;
            let last_played_at = last_played_str
                .and_then(|s| chrono::DateTime::parse_from_rfc3339(&s).ok())
                .map(|dt| dt.with_timezone(&Utc))
                .unwrap_or_else(Utc::now);

            let pos_secs: f64 = row.get(8)?;
            let dur_secs: f64 = row.get(9)?;
            let progress_ratio = if dur_secs > 0.0 {
                (pos_secs / dur_secs).clamp(0.0, 1.0)
            } else {
                0.0
            };

            Ok(HistoryEntry {
                collection_id: row.get(0)?,
                collection_name: row.get(1)?,
                collection_type: row.get(2)?,
                current_index: row.get::<_, i64>(3)? as usize,
                total_items: row.get::<_, i64>(5)? as usize,
                current_item_title: row.get(6)?,
                current_item_fingerprint: row.get(7)?,
                position_secs: pos_secs,
                duration_secs: dur_secs,
                progress_ratio,
                last_played_at,
            })
        })?;

        let mut history = Vec::new();
        for r in rows {
            history.push(r?);
        }
        Ok(history)
    }

    pub fn save_bookmark(&self, b: &Bookmark) -> Result<(), DbError> {
        Self::save_bookmark_in(&self.conn.lock(), b)
    }

    fn save_bookmark_in(conn: &Connection, b: &Bookmark) -> Result<(), DbError> {
        conn.execute(
            "INSERT INTO bookmarks (id, fingerprint, title, start_secs, end_secs, category, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
             ON CONFLICT(id) DO UPDATE SET
                title = excluded.title,
                start_secs = excluded.start_secs,
                end_secs = excluded.end_secs,
                category = excluded.category;",
            params![
                b.id,
                b.fingerprint,
                b.title,
                b.start_secs,
                b.end_secs,
                b.category,
                b.created_at.to_rfc3339()
            ],
        )?;
        Ok(())
    }

    pub fn history_bookmarks(&self) -> Result<std::collections::HashSet<String>, DbError> {
        let conn = self.conn.lock();
        let mut stmt = conn.prepare("SELECT DISTINCT fingerprint FROM bookmarks WHERE category = 'History' COLLATE NOCASE")?;
        let rows = stmt.query_map([], |row| row.get(0))?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    pub fn delete_history_bookmarks(&self, fingerprint: &str) -> Result<(), DbError> {
        self.conn.lock().execute(
            "DELETE FROM bookmarks WHERE fingerprint = ?1 AND category = 'History' COLLATE NOCASE",
            params![fingerprint],
        )?;
        Ok(())
    }

    pub fn get_bookmarks(&self, fingerprint: &str) -> Result<Vec<Bookmark>, DbError> {
        let conn = self.conn.lock();
        let mut stmt = conn.prepare(
            "SELECT id, fingerprint, title, start_secs, end_secs, category, created_at
             FROM bookmarks WHERE fingerprint = ?1 ORDER BY start_secs ASC",
        )?;

        let rows = stmt.query_map(params![fingerprint], |row| {
            let created_str: String = row.get(6)?;
            let created_at = chrono::DateTime::parse_from_rfc3339(&created_str)
                .map(|dt| dt.with_timezone(&Utc))
                .unwrap_or_else(|_| Utc::now());

            Ok(Bookmark {
                id: row.get(0)?,
                fingerprint: row.get(1)?,
                title: row.get(2)?,
                start_secs: row.get(3)?,
                end_secs: row.get(4)?,
                category: row.get(5)?,
                created_at,
            })
        })?;

        let mut list = Vec::new();
        for r in rows {
            list.push(r?);
        }
        Ok(list)
    }

    pub fn delete_bookmark(&self, id: &str) -> Result<(), DbError> {
        let conn = self.conn.lock();
        conn.execute("DELETE FROM bookmarks WHERE id = ?1", params![id])?;
        Ok(())
    }

    pub fn get_all_cached_file_info(
        &self,
    ) -> Result<std::collections::HashMap<String, CachedFileInfo>, DbError> {
        let conn = self.conn.lock();
        let mut stmt = conn.prepare(
            "SELECT mf.path, mf.size_bytes, mf.mtime_secs, mf.fingerprint
             FROM media_files mf JOIN items i ON i.file_id = mf.id AND i.fingerprint = mf.fingerprint
             WHERE mf.status = 'active' AND i.is_missing = 0",
        )?;
        let mut map = std::collections::HashMap::new();
        let rows = stmt.query_map([], |row| {
            let path: String = row.get(0)?;
            let size_bytes: i64 = row.get(1)?;
            let mtime_secs: i64 = row.get(2)?;
            let fingerprint: String = row.get(3)?;
            Ok((
                normalize_path_string(&path),
                CachedFileInfo {
                    size_bytes: size_bytes as u64,
                    mtime_secs,
                    fingerprint,
                },
            ))
        })?;
        for r in rows {
            let (path, info) = r?;
            map.insert(path, info);
        }
        Ok(map)
    }

    pub fn batch_upsert_scanned_files(&self, records: &[ScannedFileRecord]) -> Result<(), DbError> {
        if records.is_empty() {
            return Ok(());
        }

        let mut conn = self.conn.lock();
        let tx = conn.transaction()?;

        let excluded_paths: Vec<String> = {
            let mut stmt = tx.prepare("SELECT DISTINCT path FROM excluded_paths")?;
            let rows = stmt
                .query_map([], |row| row.get(0))?
                .collect::<Result<Vec<String>, _>>()?;
            rows
        };

        {
            let mut stmt_file = tx.prepare(
                "INSERT INTO media_files (id, path, size_bytes, mtime_secs, fingerprint, legacy_fingerprint, is_missing, last_seen_at, created_at, status)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, 0, ?7, ?8, 'active')
                 ON CONFLICT(path) DO UPDATE SET
                    size_bytes = excluded.size_bytes,
                    mtime_secs = excluded.mtime_secs,
                    fingerprint = excluded.fingerprint,
                    legacy_fingerprint = excluded.legacy_fingerprint,
                    is_missing = 0,
                    status = 'active',
                    last_seen_at = excluded.last_seen_at;"
            )?;

            let mut stmt_item = tx.prepare(
                "INSERT INTO items (id, fingerprint, title, duration, width, height, is_hdr, video_codec, audio_codec, series_id, season_number, episode_number, is_missing, created_at, updated_at, file_id)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, (SELECT id FROM media_files WHERE path = ?16))
                 ON CONFLICT(id) DO UPDATE SET
                    file_id = excluded.file_id,
                    fingerprint = excluded.fingerprint,
                    title = excluded.title,
                    duration = excluded.duration,
                    width = excluded.width,
                    height = excluded.height,
                    is_hdr = excluded.is_hdr,
                    video_codec = excluded.video_codec,
                    audio_codec = excluded.audio_codec,
                    series_id = COALESCE((SELECT series_title FROM metadata_overrides WHERE fingerprint = items.fingerprint), excluded.series_id),
                    season_number = COALESCE((SELECT season_number FROM metadata_overrides WHERE fingerprint = items.fingerprint), excluded.season_number),
                    episode_number = COALESCE((SELECT episode_number FROM metadata_overrides WHERE fingerprint = items.fingerprint), excluded.episode_number),
                    is_missing = excluded.is_missing,
                    updated_at = excluded.updated_at;"
            )?;

            let mut stmt_series = tx.prepare(
                "INSERT INTO series (id, title, created_at) VALUES (?1, ?2, ?3)
                 ON CONFLICT(id) DO NOTHING",
            )?;

            // The items triggers maintain library_fts for both inserts and updates.
            let mut stmt_queue = tx.prepare(
                "INSERT INTO analysis_queue (file_id, fingerprint, path, priority, status, retries, created_at, updated_at)
                 VALUES (?1, ?2, ?3, 0, 'pending', 0, ?4, ?4)
                 ON CONFLICT(fingerprint) DO NOTHING;",
            )?;

            let now = Utc::now().to_rfc3339();

            for r in records {
                let norm_rec_path = normalize_path_string(&r.path);
                if excluded_paths
                    .iter()
                    .any(|ex| path_is_within(Path::new(&norm_rec_path), Path::new(ex)))
                {
                    continue;
                }
                stmt_file.execute(params![
                    r.id,
                    norm_rec_path,
                    r.size_bytes as i64,
                    r.mtime_secs,
                    r.fingerprint,
                    r.legacy_fingerprint,
                    now,
                    now,
                ])?;

                if let Some(series_id) = r.item.series_id.as_deref() {
                    stmt_series.execute(params![
                        series_id,
                        series_id,
                        r.item.created_at.to_rfc3339()
                    ])?;
                }

                stmt_item.execute(params![
                    r.item.id,
                    r.item.fingerprint,
                    r.item.title,
                    r.item.duration,
                    r.item.width,
                    r.item.height,
                    r.item.is_hdr as i32,
                    r.item.video_codec,
                    r.item.audio_codec,
                    r.item.series_id,
                    r.item.season_number,
                    r.item.episode_number,
                    r.item.is_missing as i32,
                    r.item.created_at.to_rfc3339(),
                    r.item.updated_at.to_rfc3339(),
                    norm_rec_path,
                ])?;

                stmt_queue.execute(params![r.id, r.fingerprint, r.path, now])?;
            }
        }

        tx.commit()?;
        Ok(())
    }

    pub fn find_item_for_migration(
        &self,
        legacy_fp: Option<&str>,
        filename: &str,
        size_bytes: Option<u64>,
    ) -> Result<MigrationMatchResult, DbError> {
        let conn = self.conn.lock();

        if let Some(lfp) = legacy_fp {
            let mut stmt = conn.prepare(
                "SELECT i.id, i.fingerprint, mf.path, i.title, i.duration, mf.size_bytes,
                        i.width, i.height, i.is_hdr, i.video_codec, i.audio_codec, i.series_id,
                        i.season_number, i.episode_number, i.is_missing, i.created_at, i.updated_at
                 FROM media_files mf
                 JOIN items i ON i.fingerprint = mf.fingerprint
                 WHERE mf.legacy_fingerprint = ?1 OR mf.fingerprint = ?1
                 LIMIT 2",
            )?;
            let mut rows = stmt.query(params![lfp])?;
            let mut items = Vec::new();
            while let Some(row) = rows.next()? {
                items.push(self.row_to_item(row)?);
            }
            if items.len() == 1 {
                return Ok(MigrationMatchResult::Matched(
                    Box::new(items.remove(0)),
                    MigrationMatchKind::LegacyFingerprint,
                ));
            } else if items.len() > 1 {
                let paths = items.iter().map(|it| it.file_path.clone()).collect();
                return Ok(MigrationMatchResult::Ambiguous(paths));
            }
        }

        let pattern = format!("%{}", filename);
        if let Some(sz) = size_bytes {
            let mut stmt = conn.prepare(
                "SELECT i.id, i.fingerprint, mf.path, i.title, i.duration, mf.size_bytes,
                        i.width, i.height, i.is_hdr, i.video_codec, i.audio_codec, i.series_id,
                        i.season_number, i.episode_number, i.is_missing, i.created_at, i.updated_at
                 FROM media_files mf
                 JOIN items i ON i.fingerprint = mf.fingerprint
                 WHERE (mf.path LIKE ?1 OR mf.path = ?2) AND mf.size_bytes = ?3
                 LIMIT 5",
            )?;
            let mut rows = stmt.query(params![pattern, filename, sz as i64])?;
            let mut matches = Vec::new();
            while let Some(row) = rows.next()? {
                matches.push(self.row_to_item(row)?);
            }
            if matches.len() == 1 {
                return Ok(MigrationMatchResult::Matched(
                    Box::new(matches.remove(0)),
                    MigrationMatchKind::FilenameAndSize,
                ));
            } else if matches.len() > 1 {
                let paths = matches.into_iter().map(|it| it.file_path).collect();
                return Ok(MigrationMatchResult::Ambiguous(paths));
            }
        } else if !filename.is_empty() {
            let mut stmt = conn.prepare(
                "SELECT i.id, i.fingerprint, mf.path, i.title, i.duration, mf.size_bytes,
                        i.width, i.height, i.is_hdr, i.video_codec, i.audio_codec, i.series_id,
                        i.season_number, i.episode_number, i.is_missing, i.created_at, i.updated_at
                 FROM media_files mf
                 JOIN items i ON i.fingerprint = mf.fingerprint
                 WHERE (mf.path LIKE ?1 OR mf.path = ?2)
                 LIMIT 5",
            )?;
            let mut rows = stmt.query(params![pattern, filename])?;
            let mut matches = Vec::new();
            while let Some(row) = rows.next()? {
                matches.push(self.row_to_item(row)?);
            }
            if matches.len() == 1 {
                return Ok(MigrationMatchResult::Matched(
                    Box::new(matches.remove(0)),
                    MigrationMatchKind::FilenameOnly,
                ));
            } else if matches.len() > 1 {
                let paths = matches.into_iter().map(|it| it.file_path).collect();
                return Ok(MigrationMatchResult::Ambiguous(paths));
            }
        }

        Ok(MigrationMatchResult::Unmatched)
    }

    fn row_to_item(&self, row: &rusqlite::Row) -> Result<MediaItem, DbError> {
        let created_str: String = row.get(15)?;
        let updated_str: String = row.get(16)?;
        let created_at = chrono::DateTime::parse_from_rfc3339(&created_str)
            .map(|dt| dt.with_timezone(&Utc))
            .unwrap_or_else(|_| Utc::now());
        let updated_at = chrono::DateTime::parse_from_rfc3339(&updated_str)
            .map(|dt| dt.with_timezone(&Utc))
            .unwrap_or_else(|_| Utc::now());
        let size_bytes: i64 = row.get(5)?;
        let is_hdr: i32 = row.get(8)?;
        let is_missing: i32 = row.get(14)?;

        Ok(MediaItem {
            peer_metadata: None,
            id: row.get(0)?,
            fingerprint: row.get(1)?,
            file_path: row.get(2)?,
            title: row.get(3)?,
            duration: row.get(4)?,
            size_bytes: size_bytes as u64,
            width: row.get(6)?,
            height: row.get(7)?,
            is_hdr: is_hdr != 0,
            video_codec: row.get(9)?,
            audio_codec: row.get(10)?,
            series_id: row.get(11)?,
            season_number: row.get(12)?,
            episode_number: row.get(13)?,
            is_missing: is_missing != 0,
            created_at,
            updated_at,
        })
    }

    pub fn upsert_item(&self, item: &MediaItem) -> Result<(), DbError> {
        let conn = self.conn.lock();
        // Single-file opens and parser repairs need the same parent row as batch scans.
        if let Some(series) = item.series_id.as_deref() {
            conn.execute(
                "INSERT INTO series (id, title, created_at) VALUES (?1, ?1, ?2)
                 ON CONFLICT(id) DO NOTHING",
                params![series, item.created_at.to_rfc3339()],
            )?;
        }
        conn.execute(
            "INSERT INTO items (id, fingerprint, title, duration, width, height, is_hdr, video_codec, audio_codec, series_id, season_number, episode_number, is_missing, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15)
             ON CONFLICT(id) DO UPDATE SET
                title = excluded.title,
                duration = excluded.duration,
                width = excluded.width,
                height = excluded.height,
                is_hdr = excluded.is_hdr,
                video_codec = excluded.video_codec,
                audio_codec = excluded.audio_codec,
                series_id = COALESCE((SELECT series_title FROM metadata_overrides WHERE fingerprint = items.fingerprint), excluded.series_id),
                season_number = COALESCE((SELECT season_number FROM metadata_overrides WHERE fingerprint = items.fingerprint), excluded.season_number),
                episode_number = COALESCE((SELECT episode_number FROM metadata_overrides WHERE fingerprint = items.fingerprint), excluded.episode_number),
                is_missing = excluded.is_missing,
                updated_at = excluded.updated_at;",
            params![
                item.id,
                item.fingerprint,
                item.title,
                item.duration,
                item.width,
                item.height,
                item.is_hdr as i32,
                item.video_codec,
                item.audio_codec,
                item.series_id,
                item.season_number,
                item.episode_number,
                item.is_missing as i32,
                item.created_at.to_rfc3339(),
                item.updated_at.to_rfc3339(),
            ],
        )?;


        Ok(())
    }

    pub fn delete_item(&self, item_id: &str) -> Result<(), DbError> {
        let conn = self.conn.lock();
        conn.execute("DELETE FROM items WHERE id = ?1;", params![item_id])?;
        Ok(())
    }

    /// Change just this path, even when other copies share its fingerprint.
    pub fn apply_file_change(&self, old: &str, new: Option<&str>, title: Option<&str>) -> Result<(), DbError> {
        let mut conn = self.conn.lock();
        let tx = conn.transaction()?;
        let old = normalize_path_string(old);
        if let Some(new) = new {
            let new = normalize_path_string(new);
            tx.execute("DELETE FROM media_files WHERE path = ?1 AND path != ?2", params![new, old])?;
            tx.execute("UPDATE items SET title = COALESCE(?1, title) WHERE file_id IN (SELECT id FROM media_files WHERE path = ?2)", params![title, old])?;
            tx.execute("UPDATE media_files SET path = ?1, folder_id = NULL WHERE path = ?2", params![new, old])?;
        } else {
            tx.execute("DELETE FROM items WHERE file_id IN (SELECT id FROM media_files WHERE path = ?1)", params![old])?;
            tx.execute("DELETE FROM media_files WHERE path = ?1", params![old])?;
        }
        tx.commit()?;
        Ok(())
    }

    pub fn mark_file_missing(&self, path: &str) -> Result<(), DbError> {
        let mut conn = self.conn.lock();
        let tx = conn.transaction()?;
        let normalized = normalize_path_string(path);
        tx.execute(
            "UPDATE media_files SET is_missing = 1 WHERE path = ?1;",
            params![normalized],
        )?;
        tx.execute(
            "UPDATE items SET is_missing = 1 WHERE fingerprint IN (SELECT fingerprint FROM media_files WHERE path = ?1);",
            params![normalized],
        )?;
        tx.commit()?;
        Ok(())
    }

    pub fn find_item_by_fingerprint(
        &self,
        fingerprint: &str,
    ) -> Result<Option<MediaItem>, DbError> {
        let conn = self.conn.lock();
        let mut stmt = conn.prepare(
            "SELECT i.id, i.fingerprint, mf.path, i.title, i.duration, mf.size_bytes,
                    i.width, i.height, i.is_hdr, i.video_codec, i.audio_codec, i.series_id,
                    i.season_number, i.episode_number, i.is_missing, i.created_at, i.updated_at
             FROM media_files mf
             JOIN items i ON i.fingerprint = mf.fingerprint
             WHERE mf.fingerprint = ?1
             LIMIT 1;",
        )?;
        let mut rows = stmt.query(params![fingerprint])?;
        if let Some(row) = rows.next()? {
            return Ok(Some(self.row_to_item(row)?));
        }
        Ok(None)
    }

    pub fn relink_file_path(
        &self,
        old_path: &str,
        new_path: &str,
        fingerprint: &str,
    ) -> Result<(), DbError> {
        let mut conn = self.conn.lock();
        let tx = conn.transaction()?;
        let changed = tx.execute(
            "UPDATE media_files SET path = ?1, is_missing = 0, last_seen_at = datetime('now') WHERE fingerprint = ?2 AND path = ?3;",
            params![normalize_path_string(new_path), fingerprint, normalize_path_string(old_path)],
        )?;
        if changed == 0 { return Err(DbError::NotFound("original media file".into())); }
        tx.execute(
            "UPDATE items SET is_missing = 0, updated_at = datetime('now') WHERE fingerprint = ?1;",
            params![fingerprint],
        )?;
        tx.commit()?;
        Ok(())
    }

    pub fn enqueue_analysis(&self, items: &[AnalysisQueueItem]) -> Result<usize, DbError> {
        if items.is_empty() {
            return Ok(0);
        }
        let mut conn = self.conn.lock();
        let tx = conn.transaction()?;
        {
            let mut stmt = tx.prepare_cached(
                "INSERT INTO analysis_queue (file_id, fingerprint, path, priority, status, retries, created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, 'pending', 0, datetime('now'), datetime('now'))
                 ON CONFLICT(fingerprint) DO UPDATE SET
                    priority = MAX(analysis_queue.priority, excluded.priority),
                    updated_at = datetime('now');",
            )?;
            for it in items {
                stmt.execute(params![it.file_id, it.fingerprint, it.path, it.priority])?;
            }
        }
        tx.commit()?;
        Ok(items.len())
    }

    pub fn fetch_next_analysis_task(&self) -> Result<Option<AnalysisTask>, DbError> {
        let conn = self.conn.lock();
        let mut stmt = conn.prepare(
            "SELECT id, file_id, fingerprint, path, priority, status, retries, error_message
             FROM analysis_queue
             WHERE status = 'pending'
             ORDER BY priority DESC, id ASC
             LIMIT 1;",
        )?;
        let mut task = stmt
            .query_row([], |row| {
                Ok(AnalysisTask {
                    id: row.get(0)?,
                    file_id: row.get(1)?,
                    fingerprint: row.get(2)?,
                    path: row.get(3)?,
                    priority: row.get(4)?,
                    status: row.get(5)?,
                    retries: row.get(6)?,
                    error_message: row.get(7)?,
                })
            })
            .optional()?;

        if let Some(ref mut t) = task {
            conn.execute(
                "UPDATE analysis_queue SET status = 'processing', updated_at = datetime('now') WHERE id = ?1;",
                params![t.id],
            )?;
            t.status = "processing".into();
        }
        Ok(task)
    }

    pub fn update_analysis_status(
        &self,
        id: i64,
        status: &str,
        error: Option<&str>,
    ) -> Result<(), DbError> {
        let conn = self.conn.lock();
        conn.execute(
            "UPDATE analysis_queue SET status = ?1, error_message = ?2, updated_at = datetime('now') WHERE id = ?3;",
            params![status, error, id],
        )?;
        Ok(())
    }

    pub fn boost_analysis_priority(&self, fingerprint: &str, priority: i32) -> Result<(), DbError> {
        let conn = self.conn.lock();
        conn.execute(
            "UPDATE analysis_queue SET priority = MAX(priority, ?1), updated_at = datetime('now') WHERE fingerprint = ?2;",
            params![priority, fingerprint],
        )?;
        Ok(())
    }

    pub fn reset_processing_tasks_to_pending(&self) -> Result<usize, DbError> {
        let conn = self.conn.lock();
        let affected = conn.execute(
            "UPDATE analysis_queue SET status = 'pending', updated_at = datetime('now') WHERE status = 'processing';",
            [],
        )?;
        Ok(affected)
    }

    pub fn get_analysis_queue_counts(&self) -> Result<(usize, usize, usize, usize), DbError> {
        let conn = self.conn.lock();
        let mut stmt = conn.prepare(
            "SELECT 
                COALESCE(SUM(CASE WHEN status = 'pending' THEN 1 ELSE 0 END), 0),
                COALESCE(SUM(CASE WHEN status = 'processing' THEN 1 ELSE 0 END), 0),
                COALESCE(SUM(CASE WHEN status = 'completed' THEN 1 ELSE 0 END), 0),
                COALESCE(SUM(CASE WHEN status = 'failed' THEN 1 ELSE 0 END), 0)
             FROM analysis_queue;",
        )?;
        let (p, pr, c, f): (i64, i64, i64, i64) = stmt.query_row([], |row| {
            Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?))
        })?;
        Ok((p as usize, pr as usize, c as usize, f as usize))
    }

    // Direct opens have an item row but no scanned media_files row. Only
    // restore paths still referenced by a playlist, never unrelated history.
    pub fn direct_playlist_items(&self) -> Result<Vec<MediaItem>, DbError> {
        let excluded = self.get_all_excluded_paths()?;
        let conn = self.conn.lock();
        let mut stmt = conn.prepare(
            "SELECT i.id, i.fingerprint, kv.val, i.title, i.duration, 0,
                    i.width, i.height, i.is_hdr, i.video_codec, i.audio_codec, i.series_id,
                    i.season_number, i.episode_number, i.is_missing, i.created_at, i.updated_at
             FROM (SELECT DISTINCT item_id FROM collection_items) c
             JOIN items i ON i.id = c.item_id
             JOIN settings_kv kv ON kv.key = 'playlist-path/' || i.id
             WHERE i.file_id IS NULL AND i.fingerprint LIKE 'file:%' AND i.is_missing = 0",
        )?;
        let rows = stmt.query([])?;
        self.visible_items(rows, &excluded)
    }

    fn visible_items(&self, mut rows: rusqlite::Rows<'_>, excluded: &[String]) -> Result<Vec<MediaItem>, DbError> {
        let mut items = Vec::new();
        while let Some(row) = rows.next()? {
            let item = self.row_to_item(row)?;
            if !excluded.iter().any(|ex| path_is_within(Path::new(&item.file_path), Path::new(ex))) {
                items.push(item);
            }
        }
        Ok(items)
    }

    pub fn get_all_items(&self) -> Result<Vec<MediaItem>, DbError> {
        let excludes = self.get_all_excluded_paths()?;
        let conn = self.conn.lock();
        let mut stmt = conn.prepare(
            "SELECT i.id, i.fingerprint, COALESCE(mf.path, ''), i.title, i.duration, COALESCE(mf.size_bytes, 0),
                    i.width, i.height, i.is_hdr, i.video_codec, i.audio_codec, i.series_id,
                    i.season_number, i.episode_number, i.is_missing, i.created_at, i.updated_at
             FROM items i
             INNER JOIN media_files mf ON mf.id = i.file_id OR (i.file_id IS NULL AND mf.fingerprint = i.fingerprint)
             WHERE mf.status = 'active'
             ORDER BY i.title ASC",
        )?;

        let rows = stmt.query([])?;
        self.visible_items(rows, &excludes)
    }

    pub fn search_items(&self, query: &str) -> Result<Vec<MediaItem>, DbError> {
        let clean_query = query.trim().replace('"', "\"\"");
        if clean_query.is_empty() {
            return self.get_all_items();
        }
        let fts_query = format!("\"{}\"*", clean_query);

        let excludes = self.get_all_excluded_paths()?;
        let conn = self.conn.lock();
        let mut stmt = conn.prepare(
            "SELECT i.id, i.fingerprint, COALESCE(mf.path, ''), i.title, i.duration, COALESCE(mf.size_bytes, 0),
                    i.width, i.height, i.is_hdr, i.video_codec, i.audio_codec, i.series_id,
                    i.season_number, i.episode_number, i.is_missing, i.created_at, i.updated_at
             FROM library_fts fts
             JOIN items i ON i.id = fts.item_id
             LEFT JOIN media_files mf ON mf.fingerprint = i.fingerprint
             WHERE library_fts MATCH ?1 AND (mf.status IS NULL OR mf.status = 'active')
             ORDER BY rank
             LIMIT 100",
        )?;

        let rows = stmt.query(params![fts_query])?;
        self.visible_items(rows, &excludes)
    }

    pub fn save_collection(&self, coll: &Collection) -> Result<(), DbError> {
        let mut conn = self.conn.lock();
        let tx = conn.transaction()?;
        tx.execute(
            "INSERT INTO collections (id, name, collection_type, current_index, is_pinned, last_played_at, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, datetime('now'), datetime('now'))
             ON CONFLICT(id) DO UPDATE SET
                name = excluded.name,
                collection_type = excluded.collection_type,
                current_index = excluded.current_index,
                is_pinned = excluded.is_pinned,
                last_played_at = excluded.last_played_at,
                updated_at = datetime('now');",
            params![
                coll.id,
                coll.name,
                coll.collection_type,
                coll.current_index as i64,
                coll.is_pinned as i32,
                coll.last_played_at.map(|d| d.to_rfc3339()),
            ],
        )?;

        tx.execute(
            "DELETE FROM collection_items WHERE collection_id = ?1",
            params![coll.id],
        )?;
        let mut insert_item_stmt = tx.prepare(
            "INSERT INTO collection_items (collection_id, item_id, position_order) VALUES (?1, ?2, ?3)",
        )?;
        for (idx, item_id) in coll.item_ids.iter().enumerate() {
            insert_item_stmt.execute(params![coll.id, item_id, idx as i64])?;
        }

        drop(insert_item_stmt);
        tx.commit()?;
        Ok(())
    }

    fn row_to_collection(conn: &Connection, row: &rusqlite::Row) -> rusqlite::Result<Collection> {
        let id: String = row.get(0)?;
        let mut stmt = conn.prepare_cached(
            "SELECT item_id FROM collection_items WHERE collection_id = ?1 ORDER BY position_order ASC",
        )?;
        let item_ids = stmt.query_map(params![id], |item| item.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        Ok(Collection {
            id,
            name: row.get(1)?,
            collection_type: row.get(2)?,
            current_index: row.get::<_, i64>(3)? as usize,
            is_pinned: row.get::<_, i32>(4)? != 0,
            last_played_at: row.get::<_, Option<String>>(5)?
                .and_then(|s| chrono::DateTime::parse_from_rfc3339(&s).ok())
                .map(|dt| dt.with_timezone(&Utc)),
            item_ids,
        })
    }

    pub fn find_collections_for_item(
        &self,
        item_id: &str,
        fingerprint: &str,
    ) -> Result<Vec<(Collection, usize)>, DbError> {
        let conn = self.conn.lock();
        let mut stmt = conn.prepare(
            "SELECT c.id, c.name, c.collection_type, c.current_index, c.is_pinned, c.last_played_at, ci.position_order
             FROM collections c
             JOIN collection_items ci ON ci.collection_id = c.id
             JOIN items i ON i.id = ci.item_id
             WHERE i.id = ?1 OR i.fingerprint = ?2
             ORDER BY c.last_played_at DESC, c.name ASC;",
        )?;

        let rows = stmt.query_map(params![item_id, fingerprint], |row| {
            let position: i64 = row.get(6)?;
            Ok((Self::row_to_collection(&conn, row)?, position as usize))
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn get_item_by_id(&self, item_id: &str) -> Result<Option<MediaItem>, DbError> {
        let conn = self.conn.lock();
        let mut stmt = conn.prepare(
            "SELECT i.id, i.fingerprint, COALESCE(mf.path, ''), i.title, i.duration, COALESCE(mf.size_bytes, 0),
                    i.width, i.height, i.is_hdr, i.video_codec, i.audio_codec, i.series_id,
                    i.season_number, i.episode_number, i.is_missing, i.created_at, i.updated_at
             FROM items i
             LEFT JOIN media_files mf ON mf.fingerprint = i.fingerprint
             WHERE i.id = ?1
             LIMIT 1;",
        )?;
        let mut rows = stmt.query(params![item_id])?;
        if let Some(row) = rows.next()? {
            Ok(Some(self.row_to_item(row)?))
        } else {
            Ok(None)
        }
    }

    pub fn get_collection_by_id(&self, coll_id: &str) -> Result<Option<Collection>, DbError> {
        let conn = self.conn.lock();
        let mut stmt = conn.prepare(
            "SELECT id, name, collection_type, current_index, is_pinned, last_played_at
             FROM collections WHERE id = ?1 LIMIT 1;",
        )?;
        Ok(stmt.query_row(params![coll_id], |row| Self::row_to_collection(&conn, row)).optional()?)
    }

    pub fn get_all_collections(&self) -> Result<Vec<Collection>, DbError> {
        let conn = self.conn.lock();
        let mut stmt = conn.prepare(
            "SELECT id, name, collection_type, current_index, is_pinned, last_played_at
             FROM collections ORDER BY is_pinned DESC, last_played_at DESC, name ASC",
        )?;

        let rows = stmt.query_map([], |row| Self::row_to_collection(&conn, row))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn delete_collection(&self, id: &str) -> Result<(), DbError> {
        let conn = self.conn.lock();
        conn.execute("DELETE FROM collections WHERE id = ?1;", params![id])?;
        Ok(())
    }

    pub fn get_series_metadata_cache(&self, series_key: &str) -> Result<Option<(String, i64)>, DbError> {
        let conn = self.conn.lock();
        let res = conn
            .query_row(
                "SELECT json_data, fetched_at FROM series_metadata_cache WHERE series_key = ?1;",
                params![series_key],
                |row| Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?)),
            )
            .optional()?;
        Ok(res)
    }

    pub fn get_all_series_metadata_cache(&self) -> Result<Vec<(String, String, i64)>, DbError> {
        let conn = self.conn.lock();
        let mut stmt = conn.prepare(
            "SELECT series_key, json_data, fetched_at FROM series_metadata_cache;",
        )?;
        let rows = stmt
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    pub fn save_series_metadata_cache(
        &self,
        series_key: &str,
        json_data: &str,
        fetched_at: i64,
    ) -> Result<(), DbError> {
        let conn = self.conn.lock();
        conn.execute(
            "INSERT INTO series_metadata_cache (series_key, json_data, fetched_at)
             VALUES (?1, ?2, ?3)
             ON CONFLICT(series_key) DO UPDATE SET
                json_data = excluded.json_data,
                fetched_at = excluded.fetched_at;",
            params![series_key, json_data, fetched_at],
        )?;
        Ok(())
    }

    pub fn get_kv(&self, key: &str) -> Result<Option<String>, DbError> {
        let conn = self.conn.lock();
        let mut query = conn.prepare_cached("SELECT val FROM settings_kv WHERE key = ?1;")?;
        let val = query.query_row(params![key], |row| row.get(0)).optional()?;
        Ok(val)
    }

    pub fn set_kv(&self, key: &str, val: &str) -> Result<(), DbError> {
        Self::set_kv_in(&self.conn.lock(), key, val)
    }

    fn set_kv_in(conn: &Connection, key: &str, val: &str) -> Result<(), DbError> {
        conn.execute(
            "INSERT INTO settings_kv (key, val, updated_at)
             VALUES (?1, ?2, datetime('now'))
             ON CONFLICT(key) DO UPDATE SET
                val = excluded.val,
                updated_at = excluded.updated_at;",
            params![key, val],
        )?;
        Ok(())
    }

    pub fn migrate_fingerprint(
        &self,
        old_fp: &str,
        new_fp: &str,
        new_size: u64,
        new_mtime: i64,
    ) -> Result<(), DbError> {
        let mut conn = self.conn.lock();
        let tx = conn.transaction()?;

        if old_fp == new_fp {
            tx.execute(
                "UPDATE media_files SET size_bytes = ?1, mtime_secs = ?2 WHERE fingerprint = ?3;",
                params![new_size as i64, new_mtime, old_fp],
            )?;
            tx.commit()?;
            return Ok(());
        }

        tx.execute(
            "UPDATE media_files
             SET fingerprint = ?2,
                 size_bytes = ?3,
                 mtime_secs = ?4,
                 legacy_fingerprint = COALESCE(legacy_fingerprint, ?1)
             WHERE fingerprint = ?1;",
            params![old_fp, new_fp, new_size as i64, new_mtime],
        )?;
        tx.execute(
            "UPDATE items SET fingerprint = ?2, updated_at = datetime('now') WHERE fingerprint = ?1;",
            params![old_fp, new_fp],
        )?;
        tx.execute(
            "UPDATE bookmarks SET fingerprint = ?2 WHERE fingerprint = ?1;",
            params![old_fp, new_fp],
        )?;
        tx.execute(
            "UPDATE watch_sessions SET fingerprint = ?2 WHERE fingerprint = ?1;",
            params![old_fp, new_fp],
        )?;

        for table in [
            "playback_positions",
            "media_track_prefs",
            "thumbnails",
            "media_telemetry",
            "metadata_overrides",
        ] {
            let del_sql = format!(
                "DELETE FROM {table} WHERE fingerprint = ?2 AND EXISTS (SELECT 1 FROM {table} WHERE fingerprint = ?1);"
            );
            tx.execute(&del_sql, params![old_fp, new_fp])?;
            let upd_sql = format!("UPDATE {table} SET fingerprint = ?2 WHERE fingerprint = ?1;");
            tx.execute(&upd_sql, params![old_fp, new_fp])?;
        }
        tx.execute(
            "UPDATE thumbnails SET thumbnail_path = REPLACE(thumbnail_path, ?1, ?2) WHERE fingerprint = ?2;",
            params![old_fp, new_fp],
        )?;

        tx.commit()?;
        drop(conn);
        self.sync_history_json();
        Ok(())
    }
}

fn rebuild_folder_counts_in_conn(conn: &mut Connection) -> Result<(), rusqlite::Error> {
    let tx = conn.transaction()?;
    write_folder_counts(&tx)?;
    tx.commit()
}

fn write_folder_counts(conn: &Connection) -> Result<(), rusqlite::Error> {
    let excluded: Vec<String> = {
        let mut stmt = conn.prepare("SELECT DISTINCT path FROM excluded_paths")?;
        let rows = stmt
            .query_map([], |row| row.get(0))?
            .collect::<Result<Vec<String>, _>>()?;
        rows
    };
    let paths: Vec<String> = {
        let mut statement = conn.prepare("SELECT path FROM media_files WHERE status = 'active'")?;
        let rows = statement
            .query_map([], |row| row.get(0))?
            .collect::<Result<_, _>>()?;
        rows
    };
    let mut direct = HashMap::<String, i64>::new();
    let mut total = HashMap::<String, i64>::new();
    for path in paths {
        let normalized = normalize_path_string(&path);
        if excluded
            .iter()
            .any(|ex| path_is_within(Path::new(&normalized), Path::new(ex)))
        {
            continue;
        }
        let Some(parent) = Path::new(&normalized).parent() else {
            continue;
        };
        let mut ancestor = Some(parent.to_path_buf());
        if let Some(parent) = ancestor.as_ref() {
            *direct
                .entry(normalize_path_string(&parent.to_string_lossy()))
                .or_default() += 1;
        }
        while let Some(current) = ancestor {
            *total
                .entry(normalize_path_string(&current.to_string_lossy()))
                .or_default() += 1;
            ancestor = current.parent().map(Path::to_path_buf);
        }
    }

    conn.execute("DELETE FROM folder_media_counts", [])?;
    let updated_at = Utc::now().to_rfc3339();
    for (path, count) in total {
        let parent = Path::new(&path)
            .parent()
            .map(|value| normalize_path_string(&value.to_string_lossy()));
        conn.execute(
            "INSERT INTO folder_media_counts(path, parent, media_count_direct, media_count_total, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![path, parent, direct.get(&path).copied().unwrap_or(0), count, updated_at],
        )?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rematch_prunes_only_downloaded_skips_for_changed_files() {
        let db = Database::in_memory().unwrap();
        let files = vec!["a".to_string(), "b".to_string()];
        db.set_tmdb_matches(&files, 10).unwrap();
        for fp in &files {
            for prefix in ["tidb", "introdb", "web", "personal"] {
                db.save_bookmark(&Bookmark {
                    id: format!("{prefix}-{fp}"), fingerprint: fp.clone(), title: "Intro".into(),
                    category: "intro".into(), start_secs: 4., end_secs: Some(22.), created_at: Utc::now(),
                }).unwrap();
            }
        }
        db.set_kv("tvdb/a", "123").unwrap();
        db.set_tmdb_matches(&files, 10).unwrap();
        db.set_tmdb_matches(&files[..1], 11).unwrap();
        let left = db.get_bookmarks("a").unwrap();
        assert_eq!(left.len(), 1);
        assert_eq!(left[0].id, "personal-a");
        assert_eq!(db.get_bookmarks("b").unwrap().len(), 4);
        assert!(db.get_kv("tvdb/a").unwrap().is_none());
        assert_eq!(db.get_kv("rematched/a").unwrap().as_deref(), Some("11"));
    }

    #[test]
    fn tmdb_mapping_keeps_link_position_and_replaces_episode() {
        let db = Database::in_memory().unwrap();
        let fp = "https://example.org/stream";
        db.save_playback_position(&PlaybackPosition {
            fingerprint: fp.into(), position_secs: 122., duration_secs: 900.,
            completed: false, updated_at: Utc::now(),
        }).unwrap();
        for (id, episode) in [(11, 1), (22, 7)] {
            let ov = crate::models::MetadataOverride {
                fingerprint: fp.into(), title: Some("Show".into()), year: None,
                series_title: Some("Show".into()), season_number: Some(2),
                episode_number: Some(episode), updated_at: Utc::now(),
            };
            db.save_tmdb_mapping(&[ov], id).unwrap();
            let saved = &db.get_all_metadata_overrides().unwrap()[fp];
            assert_eq!((saved.season_number, saved.episode_number), (Some(2), Some(episode)));
            assert_eq!(db.get_all_media_telemetry().unwrap()[fp].tmdb_id, Some(id));
            assert_eq!(db.get_playback_position(fp).unwrap().unwrap().position_secs, 122.);
        }
    }

    #[test]
    fn folder_changes_roll_back_on_exclusion_and_count_failures() {
        let db = Database::in_memory().unwrap();
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join("child")).unwrap();
        db.conn.lock().execute_batch(
            "CREATE TEMP TRIGGER reject_child BEFORE INSERT ON excluded_paths
             BEGIN SELECT RAISE(ABORT, 'excluded'); END;"
        ).unwrap();
        assert!(db.add_folder_path(dir.path()).is_err());
        assert!(db.get_folders().unwrap().is_empty());
        db.conn.lock().execute_batch("DROP TRIGGER reject_child").unwrap();
        let folder = db.add_folder_path(dir.path()).unwrap();
        db.conn.lock().execute_batch(
            "INSERT INTO folder_media_counts(path, media_count_direct, media_count_total, updated_at)
             VALUES ('test', 1, 1, 'now');
             CREATE TEMP TRIGGER reject_counts BEFORE DELETE ON folder_media_counts
             BEGIN SELECT RAISE(ABORT, 'counts'); END;"
        ).unwrap();
        assert!(db.remove_folder_from_library(dir.path()).is_err());
        assert_eq!(db.get_folders().unwrap().len(), 1);
        assert_eq!(db.get_excluded_paths(&folder.id).unwrap().len(), 1);
    }

    #[test]
    fn failed_language_or_details_write_preserves_previous_selection() {
        let db = Database::in_memory().unwrap();
        db.save_track_selection("fp", Some(1), Some(2), "en", "fr").unwrap();
        db.save_tmdb_details("fp", 17, &[], 4., "old").unwrap();
        db.conn.lock().execute_batch(
            "CREATE TEMP TRIGGER reject_lang BEFORE UPDATE OF audio_lang ON media_telemetry
             BEGIN SELECT RAISE(ABORT, 'language'); END;
             CREATE TEMP TRIGGER reject_details BEFORE UPDATE ON settings_kv
             BEGIN SELECT RAISE(ABORT, 'details'); END;"
        ).unwrap();
        assert!(db.save_track_selection("fp", Some(3), Some(-1), "de", "off").is_err());
        assert_eq!(db.get_track_prefs("fp").unwrap(), Some((Some(1), Some(2))));
        assert!(db.save_tmdb_details("fp", 17, &[], 9., "new").is_err());
        let telemetry = db.get_all_media_telemetry().unwrap();
        assert_eq!(telemetry["fp"].audio_lang, "en");
        assert_eq!(telemetry["fp"].vote_average, 4.);
        assert_eq!(db.get_kv("tmdb-details/fp").unwrap().as_deref(), Some("old"));
    }

    #[test]
    fn failed_bookmark_delete_rolls_back_same_frame_addition() {
        let db = Database::in_memory().unwrap();
        let mut bookmark = Bookmark {
            id: "old".into(), fingerprint: "fp".into(), title: "mark".into(),
            start_secs: 42., end_secs: None, category: "custom".into(), created_at: Utc::now(),
        };
        db.save_bookmark(&bookmark).unwrap();
        bookmark.id = "new".into();
        db.conn.lock().execute_batch(
            "CREATE TEMP TRIGGER reject_delete BEFORE DELETE ON bookmarks
             BEGIN SELECT RAISE(ABORT, 'delete'); END;"
        ).unwrap();
        assert!(db.apply_bookmark_edits(&[bookmark], &["old".into()]).is_err());
        let bookmarks = db.get_bookmarks("fp").unwrap();
        assert_eq!(bookmarks.len(), 1);
        assert_eq!(bookmarks[0].id, "old");
    }

    #[test]
    fn failed_edits_leave_history_and_playlist_intact_after_reopen() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("library.db");
        let db = Database::open(&path).unwrap();
        let mut playlist = Collection {
            id: "p".into(), name: "original".into(), collection_type: "playlist".into(),
            item_ids: vec![], current_index: 0, last_played_at: None, is_pinned: false,
        };
        db.save_collection(&playlist).unwrap();
        playlist.name = "unsaved".into();
        playlist.item_ids.push("unknown".into());
        assert!(db.save_collection(&playlist).is_err());

        let now = Utc::now();
        db.save_playback_session(&PlaybackPosition {
            fingerprint: "fp".into(), position_secs: 5., duration_secs: 60.,
            completed: false, updated_at: now,
        }, &WatchSession {
            id: "s".into(), fingerprint: "fp".into(), collection_id: None,
            item_title: "title".into(), start_time: now, end_time: now,
            start_pos_secs: 0., end_pos_secs: 5., completed: false, stopped_early: true,
        }).unwrap();
        db.conn.lock().execute_batch(
            "CREATE TEMP TRIGGER reject_reset BEFORE DELETE ON playback_positions
             BEGIN SELECT RAISE(ABORT, 'reset failed'); END;"
        ).unwrap();
        assert!(db.clear_watch_sessions(true).is_err());
        drop(db);
        let db = Database::open(&path).unwrap();
        assert_eq!(db.get_all_collections().unwrap()[0].name, "original");
        let session = db.get_watch_session_by_id("s").unwrap().unwrap();
        assert_eq!(db.get_watch_sessions(1).unwrap().as_slice(), std::slice::from_ref(&session));
        let (filtered, count) = db.get_watch_sessions_filtered(None, "All", None, 0, 1).unwrap();
        assert_eq!(count, 1);
        assert_eq!(filtered.as_slice(), std::slice::from_ref(&session));
        let mut changed = db.get_playback_position("fp").unwrap().unwrap();
        changed.position_secs = 55.;
        assert!(db.save_playback_session(&changed, &session).is_err());
        assert_eq!(db.get_all_playback_positions().unwrap()["fp"].position_secs, 5.);
        db.delete_watch_session("s").unwrap();
        db.record_watch_session(&session).unwrap();
        assert_eq!(db.get_watch_sessions_count().unwrap(), 1);
        let mut checkpoint = session.clone();
        checkpoint.id = "checkpoint".into();
        db.record_watch_session(&checkpoint).unwrap();
        let group = [session, checkpoint];
        db.delete_watch_checkpoints(&group).unwrap();
        assert_eq!(db.get_watch_sessions_count().unwrap(), 0);
        db.record_watch_sessions_batch(&group).unwrap();
        assert_eq!(db.get_watch_sessions_count().unwrap(), 2);
        db.clear_watch_sessions(false).unwrap();
        assert!(db.get_playback_position("fp").unwrap().is_some());
        db.clear_watch_sessions(true).unwrap();
        assert!(db.get_playback_position("fp").unwrap().is_none());
    }

    #[test]
    fn direct_playlist_path_survives_restart_only_while_referenced() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("library.db");
        let db = Database::open(&path).unwrap();
        let now = Utc::now();
        let item = MediaItem {
            peer_metadata: None, id: "item-direct".into(), fingerprint: "file:/mixed.mp4".into(),
            file_path: "/Mixed.mp4".into(), title: "Mixed".into(), duration: 0., size_bytes: 1,
            width: None, height: None, is_hdr: false, video_codec: None, audio_codec: None,
            series_id: None, season_number: None, episode_number: None, is_missing: false,
            created_at: now, updated_at: now,
        };
        db.upsert_item(&item).unwrap();
        db.set_kv("playlist-path/item-direct", &item.file_path).unwrap();
        db.save_collection(&Collection {
            id: "p".into(), name: "Playlist".into(), collection_type: "playlist".into(),
            item_ids: vec![item.id], current_index: 0, last_played_at: None, is_pinned: false,
        }).unwrap();
        drop(db);
        let db = Database::open(&path).unwrap();
        db.purge_stale_items(1024).unwrap();
        let restored = db.direct_playlist_items().unwrap();
        assert_eq!(restored.len(), 1);
        assert_eq!(restored[0].file_path, item.file_path);
        db.delete_collection("p").unwrap();
        assert!(db.direct_playlist_items().unwrap().is_empty());
    }

    #[test]
    fn test_collections_and_history_one_entry_per_playlist() {
        let db = Database::in_memory().expect("in-memory db failed");
        let now = Utc::now();

        for i in 1..=3 {
            let item = MediaItem {
                peer_metadata: None,
                id: format!("ep_{}", i),
                fingerprint: format!("fp_{}", i),
                file_path: format!("/path/to/Devs.S01E0{}.mkv", i),
                title: format!("Episode {}", i),
                duration: 3000.0,
                size_bytes: 1_000_000_000,
                width: Some(1920),
                height: Some(1080),
                is_hdr: false,
                video_codec: Some("H.264".into()),
                audio_codec: Some("AAC".into()),
                series_id: None,
                season_number: Some(1),
                episode_number: Some(i),
                is_missing: false,
                created_at: now,
                updated_at: now,
            };
            db.upsert_item(&item).expect("upsert item failed");
        }

        let coll = Collection {
            id: "coll_devs".into(),
            name: "Devs".into(),
            collection_type: "playlist".into(),
            item_ids: vec!["ep_1".into(), "ep_2".into(), "ep_3".into()],
            current_index: 1,
            last_played_at: Some(now),
            is_pinned: true,
        };
        db.save_collection(&coll).expect("save collection failed");

        let mut invalid = coll.clone();
        invalid.name = "Failed rename".into();
        invalid.item_ids.push("missing_item".into());
        assert!(db.save_collection(&invalid).is_err());
        assert_eq!(db.get_collection_by_id(&coll.id).unwrap(), Some(coll.clone()));

        let pos = PlaybackPosition {
            fingerprint: "fp_2".into(),
            position_secs: 140.0,
            duration_secs: 3000.0,
            completed: false,
            updated_at: now,
        };
        db.save_playback_position(&pos)
            .expect("save position failed");

        let history = db.get_history(10).expect("get history failed");
        assert_eq!(
            history.len(),
            1,
            "History query must return one entry per playlist"
        );
        assert_eq!(history[0].collection_name, "Devs");
        assert_eq!(history[0].total_items, 3);
        assert_eq!(history[0].current_index, 1);
        assert_eq!(history[0].current_item_fingerprint, "fp_2");
        assert_eq!(history[0].position_secs, 140.0);

        let bm1 = Bookmark {
            id: "bm_intro".into(),
            fingerprint: "fp_2".into(),
            title: "Intro".into(),
            start_secs: 90.0,
            end_secs: Some(120.0),
            category: "intro".into(),
            created_at: now,
        };
        let bm2 = Bookmark {
            id: "bm_credits".into(),
            fingerprint: "fp_2".into(),
            title: "Credits".into(),
            start_secs: 2900.0,
            end_secs: Some(3000.0),
            category: "credits".into(),
            created_at: now,
        };
        db.save_bookmark(&bm1).expect("save bookmark failed");
        db.save_bookmark(&bm2).expect("save bookmark failed");

        let history = Bookmark {
            id: "history-test".into(),
            category: "History".into(),
            ..bm1
        };
        db.save_bookmark(&history).unwrap();
        assert!(db.history_bookmarks().unwrap().contains("fp_2"));
        db.delete_history_bookmarks("fp_2").unwrap();
        assert!(db.history_bookmarks().unwrap().is_empty());

        let bms = db.get_bookmarks("fp_2").expect("get bookmarks failed");
        assert_eq!(bms.len(), 2);
        assert_eq!(bms[0].title, "Intro");
        assert_eq!(bms[1].title, "Credits");

        db.delete_bookmark("bm_intro")
            .expect("delete bookmark failed");
        let remaining = db.get_bookmarks("fp_2").expect("get remaining failed");
        assert_eq!(remaining.len(), 1);
        assert_eq!(remaining[0].title, "Credits");

        let search_results = db.search_items("Episode").expect("fts search failed");
        assert_eq!(search_results.len(), 3);
    }

    #[test]
    fn test_w3_membership_lookup_and_collection_deduplication() {
        let db = Database::in_memory().expect("in-memory db failed");
        let now = Utc::now();

        for i in 1..=6 {
            let item = MediaItem {
                peer_metadata: None,
                id: format!("item_anthology_s1e{}", i),
                fingerprint: format!("fp_anthology_s1e{}", i),
                file_path: format!("/path/to/Anthology.S01E0{}.1080p.mkv", i),
                title: format!("Anthology S1E{}", i),
                duration: 3200.0,
                size_bytes: 2_000_000_000,
                width: Some(1920),
                height: Some(1080),
                is_hdr: false,
                video_codec: Some("H.264".into()),
                audio_codec: Some("AAC".into()),
                series_id: None,
                season_number: Some(1),
                episode_number: Some(i),
                is_missing: false,
                created_at: now,
                updated_at: now,
            };
            db.upsert_item(&item).expect("upsert item failed");
        }

        let coll = Collection {
            id: "coll_anthology".into(),
            name: "Anthology Series".into(),
            collection_type: "playlist".into(),
            item_ids: (1..=6)
                .map(|i| format!("item_anthology_s1e{}", i))
                .collect(),
            current_index: 0,
            last_played_at: Some(now),
            is_pinned: true,
        };
        db.save_collection(&coll).expect("save collection failed");

        let matches_ep4 = db
            .find_collections_for_item("item_anthology_s1e4", "fp_anthology_s1e4")
            .expect("lookup failed");
        assert_eq!(matches_ep4.len(), 1);
        let (coll_found, pos_idx) = &matches_ep4[0];
        assert_eq!(coll_found.id, "coll_anthology");
        assert_eq!(*pos_idx, 3);

        let mut coll_update = coll_found.clone();
        coll_update.current_index = *pos_idx;
        coll_update.last_played_at = Some(now + chrono::Duration::seconds(10));
        db.save_collection(&coll_update)
            .expect("update collection failed");

        db.save_playback_position(&PlaybackPosition {
            fingerprint: "fp_anthology_s1e4".into(),
            position_secs: 420.0,
            duration_secs: 3200.0,
            completed: false,
            updated_at: now + chrono::Duration::seconds(10),
        })
        .expect("save pos failed");

        let matches_ep6 = db
            .find_collections_for_item("item_anthology_s1e6", "fp_anthology_s1e6")
            .expect("lookup failed");
        assert_eq!(matches_ep6.len(), 1);
        let (coll_found_6, pos_idx_6) = &matches_ep6[0];
        assert_eq!(coll_found_6.id, "coll_anthology");
        assert_eq!(*pos_idx_6, 5);

        let mut coll_update_6 = coll_found_6.clone();
        coll_update_6.current_index = *pos_idx_6;
        coll_update_6.last_played_at = Some(now + chrono::Duration::seconds(20));
        db.save_collection(&coll_update_6)
            .expect("update collection failed");

        let history = db.get_history(10).expect("get history failed");
        assert_eq!(
            history.len(),
            1,
            "Duplicate collection entries must NOT occur in history!"
        );
        assert_eq!(history[0].collection_name, "Anthology Series");
        assert_eq!(history[0].total_items, 6);
        assert_eq!(history[0].current_index, 5);
        assert_eq!(history[0].current_item_fingerprint, "fp_anthology_s1e6");
    }

    #[test]
    fn share_tree_registration_preserves_existing_folder_exclusions() {
        let dir = tempfile::tempdir().unwrap();
        let db = Database::open(dir.path().join("tree.db")).unwrap();
        let regular = dir.path().join("regular");
        let shared = dir.path().join("shared");
        for path in [&regular, &shared] {
            std::fs::create_dir_all(path.join("child")).unwrap();
        }
        db.add_folder_path(&regular).unwrap();
        db.add_shared_folder_tree(&regular).unwrap();
        db.add_shared_folder_tree(&shared).unwrap();
        assert!(db.is_path_excluded(&regular.join("child")).unwrap());
        assert!(!db.is_path_excluded(&shared.join("child")).unwrap());
    }

    #[test]
    fn test_series_metadata_cache_and_kv_roundtrip() {
        let dir = tempfile::tempdir().unwrap();
        let db = Database::open(dir.path().join("meta_test.db")).unwrap();

        assert!(db.get_series_metadata_cache("trinity").unwrap().is_none());
        db.save_series_metadata_cache("trinity", r#"{"name":"Trinity"}"#, 1_700_000_000)
            .unwrap();
        let cached = db.get_series_metadata_cache("trinity").unwrap().unwrap();
        assert_eq!(cached.0, r#"{"name":"Trinity"}"#);
        assert_eq!(cached.1, 1_700_000_000);

        let all = db.get_all_series_metadata_cache().unwrap();
        assert_eq!(all.len(), 1);
        assert_eq!(all[0].0, "trinity");

        assert!(db.get_kv("series_reminders").unwrap().is_none());
        db.set_kv("series_reminders", r#"["trinity"]"#).unwrap();
        assert_eq!(
            db.get_kv("series_reminders").unwrap().as_deref(),
            Some(r#"["trinity"]"#)
        );
    }

    #[test]
    fn test_migrate_fingerprint_across_tables_and_seed_tmdb() {
        let dir = tempfile::tempdir().unwrap();
        let db = Database::open(dir.path().join("mig_test.db")).unwrap();
        let now = Utc::now();

        let rec = crate::models::ScannedFileRecord {
            id: "f1".into(),
            path: "F:\\Movies\\Test.mkv".into(),
            size_bytes: 1000,
            mtime_secs: 100,
            fingerprint: "fp_old".into(),
            legacy_fingerprint: None,
            item: crate::models::MediaItem {
                peer_metadata: None,
                id: "item_1".into(),
                fingerprint: "fp_old".into(),
                file_path: "F:\\Movies\\Test.mkv".into(),
                title: "Test".into(),
                duration: 120.0,
                size_bytes: 1000,
                width: Some(1920),
                height: Some(1080),
                is_hdr: false,
                video_codec: None,
                audio_codec: None,
                series_id: None,
                season_number: None,
                episode_number: None,
                is_missing: false,
                created_at: now,
                updated_at: now,
            },
        };
        db.batch_upsert_scanned_files(&[rec]).unwrap();
        db.seed_media_tmdb_if_unset("fp_old", 550).unwrap();
        db.update_media_tmdb("fp_old", 550, &["Drama".into()], 8.4).unwrap();
        db.seed_media_tmdb_if_unset("fp_old", 999).unwrap();
        let t_before = db.get_all_media_telemetry().unwrap().remove("fp_old").unwrap();
        assert_eq!(t_before.tmdb_id, Some(550));
        assert_eq!(t_before.genres, vec!["Drama".to_string()]);

        db.save_playback_position(&PlaybackPosition {
            fingerprint: "fp_old".into(),
            position_secs: 45.0,
            duration_secs: 120.0,
            completed: false,
            updated_at: now,
        })
        .unwrap();
        db.save_bookmark(&Bookmark {
            id: "bm_1".into(),
            fingerprint: "fp_old".into(),
            title: "Intro".into(),
            start_secs: 5.0,
            end_secs: Some(30.0),
            category: "intro".into(),
            created_at: now,
        })
        .unwrap();

        db.migrate_fingerprint("fp_old", "fp_new", 1256, 200).unwrap();

        assert!(db.get_all_playback_positions().unwrap().contains_key("fp_new"));
        assert!(!db.get_all_playback_positions().unwrap().contains_key("fp_old"));
        assert_eq!(db.get_bookmarks("fp_new").unwrap().len(), 1);
        assert!(db.get_bookmarks("fp_old").unwrap().is_empty());
        let tele_after = db.get_all_media_telemetry().unwrap();
        assert_eq!(tele_after.get("fp_new").and_then(|t| t.tmdb_id), Some(550));
        let cached = db.get_all_cached_file_info().unwrap();
        let entry = cached.values().next().unwrap();
        assert_eq!(entry.fingerprint, "fp_new");
        assert_eq!(entry.size_bytes, 1256);
    }
}

#[cfg(test)]
mod episode_rating_tests {
    use super::*;

    #[test]
    fn episode_ratings_persist_update_and_clear() {
        let db = Database::in_memory().unwrap();
        assert!(db.get_all_episode_ratings().unwrap().is_empty());

        db.set_episode_rating("ep-fp-1", Some("like_plus")).unwrap();
        db.set_episode_rating("ep-fp-2", Some("handshake")).unwrap();
        let all = db.get_all_episode_ratings().unwrap();
        assert_eq!(all.get("ep-fp-1").map(String::as_str), Some("like_plus"));
        assert_eq!(all.get("ep-fp-2").map(String::as_str), Some("handshake"));

        db.set_episode_rating("ep-fp-1", Some("dislike_plus")).unwrap();
        db.set_episode_rating("ep-fp-2", None).unwrap();
        let all = db.get_all_episode_ratings().unwrap();
        assert_eq!(all.get("ep-fp-1").map(String::as_str), Some("dislike_plus"));
        assert!(!all.contains_key("ep-fp-2"));
    }
}
