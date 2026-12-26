use chrono::{Duration, Utc};
use std::collections::HashMap;
use tempfile::tempdir;

use valor_core::db::Database;
use valor_core::models::{Collection, FolderRecord, MediaItem, PlaybackPosition, WatchSession};
use valor_ui::view_models::{
    group_and_filter_series, group_watch_sessions, resolve_next_episode_to_play, FilterPill,
    HdrFilter, ResolutionFilter, SortOption,
};

#[test]
fn library_search_history_and_series_with_50000_items() {
    let temp_dir = tempdir().expect("Failed to create tempdir");
    let db_path = temp_dir.path().join("valor_50k.db");
    let db = Database::open(&db_path).expect("Failed to open SQLite database");

    let now = Utc::now();

    let movie_titles = [
        "Cosmic Odyssey",
        "Neon Horizon",
        "Starlight Voyage",
        "Quantum Paradox",
        "Cybernetic Dreams",
        "Solaris Station",
        "Interstellar Echo",
        "Velocity Vector",
        "Chronos Legacy",
        "Suborbital Horizon",
        "Gravity Well",
        "Aether Shift",
    ];

    let series_titles = [
        "Devs",
        "Foundation",
        "Severance",
        "Silom",
        "Dark Matter",
        "Expanse",
        "Counterpart",
        "Constellation",
        "Peripheral",
        "Pantheon",
    ];

    for s_idx in 0..500 {
        let s_title = series_titles[s_idx % series_titles.len()];
        let s_id = format!("series_{:03}", s_idx);
        db.save_series(&s_id, s_title, Some(2024))
            .expect("save series");
    }

    let total_items_count = 50_000;
    let mut items: Vec<MediaItem> = Vec::with_capacity(total_items_count);

    for i in 0..25_000 {
        let base_title = movie_titles[i % movie_titles.len()];
        let year = 1990 + ((i * 7) % 37) as u32;
        let is_4k = i % 3 == 0;
        let is_hdr = is_4k && (i % 2 == 0);
        let duration = 3600.0 + ((i * 123) % 7200) as f64;

        items.push(MediaItem {
            peer_metadata: None,
            id: format!("movie_{:05}", i),
            fingerprint: format!("fp_movie_{:05}", i),
            file_path: format!(
                "/media/movies/{}.{}.{}.mkv",
                base_title.replace(' ', "."),
                year,
                if is_4k { "2160p" } else { "1080p" }
            ),
            title: format!("{} ({})", base_title, year),
            duration,
            size_bytes: if is_4k { 8_500_000_000 } else { 2_200_000_000 },
            width: Some(if is_4k { 3840 } else { 1920 }),
            height: Some(if is_4k { 2160 } else { 1080 }),
            is_hdr,
            video_codec: Some(if is_4k { "HEVC".into() } else { "H.264".into() }),
            audio_codec: Some(if is_4k {
                "E-AC-3 5.1".into()
            } else {
                "AAC".into()
            }),
            series_id: None,
            season_number: None,
            episode_number: None,
            is_missing: i == 42,
            created_at: now - Duration::days((i % 365) as i64),
            updated_at: now,
        });
    }

    for s_idx in 0..500 {
        let s_title = series_titles[s_idx % series_titles.len()];
        let s_id = format!("series_{:03}", s_idx);
        for season in 1..=5 {
            for ep in 1..=10 {
                let ep_global_idx = s_idx * 50 + (season - 1) * 10 + (ep - 1);
                let duration = 2400.0 + ((ep_global_idx * 73) % 1800) as f64;

                items.push(MediaItem {
                    peer_metadata: None,
                    id: format!("ep_{:05}", ep_global_idx),
                    fingerprint: format!("fp_ep_{:05}", ep_global_idx),
                    file_path: format!(
                        "/media/shows/{}/Season {:02}/{}.S{:02}E{:02}.1080p.mkv",
                        s_title, season, s_title, season, ep
                    ),
                    title: format!("{} S{:02}E{:02} Episode {}", s_title, season, ep, ep),
                    duration,
                    size_bytes: 1_800_000_000,
                    width: Some(1920),
                    height: Some(1080),
                    is_hdr: season >= 4,
                    video_codec: Some("H.264".into()),
                    audio_codec: Some("AAC 5.1".into()),
                    series_id: Some(s_id.clone()),
                    season_number: Some(season as u32),
                    episode_number: Some(ep as u32),
                    is_missing: false,
                    created_at: now - Duration::days((ep_global_idx % 200) as i64),
                    updated_at: now,
                });
            }
        }
    }

    assert_eq!(items.len(), 50_000);

    for item in &items {
        db.upsert_item(item).expect("upsert item");
    }

    for c_idx in 0..200 {
        let coll = Collection {
            id: format!("coll_{:03}", c_idx),
            name: if c_idx == 0 {
                "Devs".to_string()
            } else {
                format!("Collection {:03}", c_idx)
            },
            collection_type: "playlist".into(),
            item_ids: (0..12)
                .map(|k| format!("ep_{:05}", (c_idx * 12 + k) % 25000))
                .collect(),
            current_index: (c_idx % 5),
            last_played_at: Some(now - Duration::hours(c_idx as i64 * 3)),
            is_pinned: c_idx < 5,
        };
        db.save_collection(&coll)
            .expect("Failed to save collection");
    }

    println!("Generating 1,000 watch sessions...");
    let mut watch_sessions = Vec::new();
    let mut positions_cache = HashMap::new();
    for w in 0..1000 {
        let it = &items[w % items.len()];
        let pos_secs = 60.0 + ((w * 137) % 3000) as f64;
        let completed = w % 4 == 0;
        let sess_date = now - Duration::hours((w % 72) as i64);

        let ws = WatchSession {
            id: format!("sess_{:04}", w),
            fingerprint: it.fingerprint.clone(),
            collection_id: Some("coll_000".into()),
            item_title: it.title.clone(),
            start_time: sess_date,
            end_time: sess_date + Duration::minutes(25),
            start_pos_secs: pos_secs,
            end_pos_secs: pos_secs + 1500.0,
            completed,
            stopped_early: !completed,
        };

        watch_sessions.push(ws);

        let pos = PlaybackPosition {
            fingerprint: it.fingerprint.clone(),
            position_secs: pos_secs,
            duration_secs: it.duration,
            completed,
            updated_at: sess_date,
        };
        db.save_playback_position(&pos).unwrap();
        positions_cache.insert(it.fingerprint.clone(), pos);
    }

    let folder_types = ["Movies", "Shows", "Music", "Other"];
    for f in 0..8 {
        let f_rec = FolderRecord {
            id: format!("folder_{}", f),
            path: format!("D:/Media/Library_{}", f),
            folder_type: folder_types[f % folder_types.len()].into(),
            enabled: true,
            ignore_globs: Some("*.sample.*, *sample.mkv, *.nfo".into()),
            last_scanned_at: Some(now - Duration::hours(f as i64 * 12)),
            created_at: now - Duration::days(30),
        };
        db.save_folder(&f_rec).expect("save folder");
    }
    db.record_watch_sessions_batch(&watch_sessions).unwrap();
    let (movies, series, total, _) = db.get_library_stats().unwrap();
    assert_eq!((movies, series, total), (25_000, 500, 50_000));
    assert_eq!(db.get_history(20).unwrap().len(), 20);
    assert_eq!(db.get_all_collections().unwrap().len(), 200);
    assert_eq!(db.get_watch_sessions(30).unwrap().len(), 30);
    assert_eq!(db.get_watch_sessions_count().unwrap(), 1000);
    assert_eq!(db.get_folders().unwrap().len(), 8);
    for query in [
        "Cosmic",
        "Horizon",
        "Odyssey",
        "2024",
        "Devs",
        "Episode",
        "Foundation",
        "Severance",
        "Quantum",
        "Cybernetic",
        "Solaris",
        "Station",
        "Paradox",
        "Voyage",
    ] {
        assert!(
            !db.search_items(query).unwrap().is_empty(),
            "no matches for {query}"
        );
    }
    assert!(db.search_items("UnknownNonExistent").unwrap().is_empty());
    let series_summaries = group_and_filter_series(
        &items,
        &positions_cache,
        FilterPill::All,
        SortOption::TitleAsc,
        ResolutionFilter::All,
        HdrFilter::All,
        "",
    );
    assert_eq!(
        series_summaries.len(),
        500,
        "Must correctly group 25,000 episodes into 500 series"
    );
    let first_series = &series_summaries[0];
    assert_eq!(first_series.season_count, 5);
    assert_eq!(first_series.episode_count, 50);

    let next_to_play =
        resolve_next_episode_to_play(first_series, &positions_cache).expect("next ep");
    assert!(next_to_play.season_number.is_some());
    let history_groups = group_watch_sessions(&watch_sessions);
    assert!(!history_groups.is_empty());
}
