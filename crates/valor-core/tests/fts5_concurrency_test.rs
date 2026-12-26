use chrono::Utc;
use std::sync::Arc;
use std::sync::Barrier;
use std::thread;
use std::time::{Duration, Instant};
use tempfile::tempdir;
use valor_core::db::Database;
use valor_core::models::{AnalysisQueueItem, MediaItem};

#[test]
fn test_v5_fts5_triggers_sync_and_20k_row_timing() {
    let dir = tempdir().expect("tempdir failed");
    let db_path = dir.path().join("fts5_eval.db");
    let db = Database::open(&db_path).expect("open db failed");

    let now = Utc::now();

    println!("--- Testing FTS5 Automatic Triggers Sync ---");
    let test_item = MediaItem {
        peer_metadata: None,
        id: "item_trg_1".into(),
        fingerprint: "fp_trg_1".into(),
        file_path: "/media/Blade.Runner.2049.mkv".into(),
        title: "Blade Runner 2049".into(),
        duration: 9820.0,
        size_bytes: 4_500_000_000,
        width: Some(3840),
        height: Some(2160),
        is_hdr: true,
        video_codec: Some("HEVC".into()),
        audio_codec: Some("E-AC3".into()),
        series_id: None,
        season_number: None,
        episode_number: None,
        is_missing: false,
        created_at: now,
        updated_at: now,
    };

    db.upsert_item(&test_item).expect("upsert item failed");
    let hits = db.search_items("Blade").expect("search Blade failed");
    assert_eq!(hits.len(), 1, "INSERT trigger must add item to library_fts");
    assert_eq!(hits[0].id, "item_trg_1");

    let prefix_hits = db.search_items("Bla").expect("prefix search Bla failed");
    assert_eq!(
        prefix_hits.len(),
        1,
        "Prefix search 'Bla*' must match 'Blade'"
    );

    db.batch_upsert_scanned_files(&[valor_core::models::ScannedFileRecord {
        id: "file_trg".into(),
        path: test_item.file_path.clone(),
        size_bytes: test_item.size_bytes,
        mtime_secs: 1,
        fingerprint: test_item.fingerprint.clone(),
        legacy_fingerprint: None,
        item: test_item.clone(),
    }]).unwrap();
    let listed = db.get_all_items().unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].series_id, None);
    assert_eq!(listed[0].size_bytes, test_item.size_bytes);
    assert_eq!(db.search_items("Blade").unwrap(), listed);

    let mut updated_item = test_item;
    updated_item.title = "Cyberpunk 2077 Edgerunners".into();
    db.upsert_item(&updated_item).expect("update item failed");

    let old_hits = db.search_items("Blade").expect("search old failed");
    assert_eq!(
        old_hits.len(),
        0,
        "Old title must be removed from library_fts on update"
    );
    let new_hits = db.search_items("Cyberpunk").expect("search new failed");
    assert_eq!(
        new_hits.len(),
        1,
        "New title must be indexed in library_fts on update"
    );

    let writer_del = Database::open(&db_path).expect("writer");
    writer_del
        .delete_item("item_trg_1")
        .expect("delete item failed");
    let del_hits = db.search_items("Cyberpunk").expect("search deleted failed");
    assert_eq!(
        del_hits.len(),
        0,
        "DELETE trigger must remove item from library_fts"
    );

    println!("\n--- Populating 20,000 Media Items for FTS5 Performance Timing ---");
    let start_pop = Instant::now();

    {
        let db_writer = Database::open(&db_path).expect("open writer");
        for chunk_idx in 0..20 {
            for i in 0..1000 {
                let id_num = chunk_idx * 1000 + i;
                let title = match id_num % 5 {
                    0 => format!("Quantum Odyssey Season 01 Episode {:02}", (id_num % 8) + 1),
                    1 => format!("Cybernetic Simulation Part {}", id_num),
                    2 => format!("Cosmic Horizon Edition {:04}", id_num),
                    3 => format!("Neon Future Cut {:04}", id_num),
                    _ => format!("Episode {:05} of Mystery Series", id_num),
                };
                let item = MediaItem {
                    peer_metadata: None,
                    id: format!("item_{:05}", id_num),
                    fingerprint: format!("fp_{:05}", id_num),
                    file_path: format!("/media/videos/item_{:05}.mkv", id_num),
                    title,
                    duration: 3600.0,
                    size_bytes: 2_000_000_000,
                    width: Some(1920),
                    height: Some(1080),
                    is_hdr: false,
                    video_codec: Some("H.264".into()),
                    audio_codec: Some("AAC".into()),
                    series_id: None,
                    season_number: Some(1),
                    episode_number: Some((id_num % 24) as u32 + 1),
                    is_missing: false,
                    created_at: now,
                    updated_at: now,
                };
                db_writer.upsert_item(&item).expect("upsert failed");
            }
        }
    }
    let pop_time = start_pop.elapsed();
    println!(
        "Populated 20,000 items with trigger updates in {:?}",
        pop_time
    );

    println!("\n--- Benchmarking FTS5 Prefix and Exact Queries on 20,000 Rows ---");
    let test_queries = [
        "Quantum",
        "Quantum*",
        "Cybernetic",
        "Cosmic*",
        "Episode*",
        "Neon",
    ];

    for q in &test_queries {
        let q_start = Instant::now();
        let results = db.search_items(q).expect("search failed");
        let q_dur = q_start.elapsed();
        println!(
            "  • Query {:<15} -> matched {:>4} rows in {:>6.2} ms ({:>6} µs)",
            format!("\"{}\"", q),
            results.len(),
            q_dur.as_secs_f64() * 1000.0,
            q_dur.as_micros()
        );
        assert!(!results.is_empty(), "Query '{}' should yield matches", q);
    }
}

#[test]
fn test_v6_sqlite_wal_busy_timeout_concurrent_readers_during_scan() {
    let dir = tempdir().expect("tempdir failed");
    let db_path = dir.path().join("concurrency_eval.db");
    let db = Database::open(&db_path).expect("open db failed");

    let start = Arc::new(Barrier::new(5));
    let reader_db = db.clone();
    let writer_start = start.clone();
    let writer_handle = thread::spawn(move || {
        writer_start.wait();
        let now = Utc::now();
        for idx in 0..250 {
            let item = MediaItem {
                peer_metadata: None,
                id: format!("writer_item_{}", idx),
                fingerprint: format!("writer_fp_{}", idx),
                file_path: format!("/media/scan/clip_{}.mkv", idx),
                title: format!("Scanning Title Clip {}", idx),
                duration: 120.0 + (idx as f64),
                size_bytes: 1_000_000 + (idx as u64),
                width: Some(1920),
                height: Some(1080),
                is_hdr: false,
                video_codec: Some("H.264".into()),
                audio_codec: Some("AAC".into()),
                series_id: None,
                season_number: None,
                episode_number: None,
                is_missing: false,
                created_at: now,
                updated_at: now,
            };
            db.upsert_item(&item).expect("concurrent write");
            thread::sleep(Duration::from_micros(200));
        }
    });

    let readers: Vec<_> = (0..4)
        .map(|_| {
            let conn = reader_db.open_reader().unwrap();
            let start = start.clone();
            thread::spawn(move || {
                start.wait();
                let mode: String = conn
                    .query_row("PRAGMA journal_mode", [], |r| r.get(0))
                    .unwrap();
                let timeout: i64 = conn
                    .query_row("PRAGMA busy_timeout", [], |r| r.get(0))
                    .unwrap();
                assert_eq!(mode, "wal");
                assert_eq!(timeout, 5000);
                for _ in 0..100 {
                    let (items, indexed): (i64, i64) = conn
                        .query_row(
                            "SELECT (SELECT COUNT(*) FROM items),
                            (SELECT COUNT(*) FROM library_fts WHERE library_fts MATCH 'Scanning*')",
                            [],
                            |row| Ok((row.get(0)?, row.get(1)?)),
                        )
                        .expect("concurrent snapshot read");
                    assert_eq!(items, indexed);
                    thread::sleep(Duration::from_millis(1));
                }
            })
        })
        .collect();
    writer_handle.join().unwrap();
    for reader in readers {
        reader.join().unwrap();
    }
    let count: i64 = reader_db
        .open_reader()
        .unwrap()
        .query_row("SELECT COUNT(*) FROM items", [], |r| r.get(0))
        .unwrap();
    assert_eq!(count, 250);
}

#[test]
fn test_persistent_analysis_queue_prioritization_and_recovery() {
    let dir = tempdir().expect("tempdir failed");
    let db_path = dir.path().join("queue_eval.db");
    let db = Database::open(&db_path).expect("open db failed");

    let queue_items: Vec<AnalysisQueueItem> = (0..5)
        .map(|i| AnalysisQueueItem {
            file_id: format!("file_{}", i),
            fingerprint: format!("fp_{}", i),
            path: format!("/media/clip_{}.mkv", i),
            priority: 0,
        })
        .collect();

    let enqueued = db.enqueue_analysis(&queue_items).expect("enqueue failed");
    assert_eq!(enqueued, 5);

    db.boost_analysis_priority("fp_3", 100)
        .expect("boost failed");

    let next_task = db
        .fetch_next_analysis_task()
        .expect("fetch failed")
        .expect("some task");
    assert_eq!(
        next_task.fingerprint, "fp_3",
        "Highest priority task must be dispatched first"
    );
    assert_eq!(next_task.priority, 100);
    assert_eq!(next_task.status, "processing");

    let reopened_db = Database::open(&db_path).expect("reopen failed");
    let recovered = reopened_db
        .reset_processing_tasks_to_pending()
        .expect("reset failed");
    assert_eq!(
        recovered, 1,
        "Tasks left processing on shutdown must be recovered to pending"
    );

    let recovered_task = reopened_db
        .fetch_next_analysis_task()
        .expect("fetch failed")
        .expect("some task");
    assert_eq!(recovered_task.fingerprint, "fp_3");

    reopened_db
        .update_analysis_status(recovered_task.id, "completed", None)
        .expect("complete task");

    let (pending, processing, completed, failed) =
        reopened_db.get_analysis_queue_counts().expect("counts");
    assert_eq!(completed, 1);
    assert_eq!(pending, 4);
    assert_eq!(processing, 0);
    assert_eq!(failed, 0);
}
