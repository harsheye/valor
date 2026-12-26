use std::fs::{self, File};
use std::io::Write;
use std::path::Path;
use std::sync::{atomic::AtomicBool, Arc};
use valor_core::Database;
use valor_library::scanner::{scan_directory, MIN_MEDIA_SIZE_BYTES};

#[test]
fn cold_scan_indexes_every_fixture_and_warm_scan_reuses_it() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("media");
    create_stratified_test_corpus(&root);
    let db = Database::open(dir.path().join("library.db")).unwrap();
    let flag = || Arc::new(AtomicBool::new(false));
    let scan = || scan_directory(&root, &db, flag(), flag(), |_| {}).unwrap();
    let cold = scan();
    assert_eq!(
        (cold.files_seen, cold.files_new, cold.errors_count),
        (34, 34, 0)
    );
    let items = db.get_all_items().unwrap();
    assert_eq!(items.len(), 34);
    let episode = items
        .iter()
        .find(|i| i.file_path.contains("S01E06"))
        .unwrap();
    assert_eq!(
        (episode.season_number, episode.episode_number),
        (Some(1), Some(6))
    );
    let warm = scan();
    assert_eq!(
        (warm.files_seen, warm.files_skipped, warm.errors_count),
        (34, 34, 0)
    );
    assert_eq!((warm.files_new, warm.files_updated), (0, 0));
    assert_eq!(db.get_all_items().unwrap().len(), 34);
}

fn create_stratified_test_corpus(base: &Path) {
    let movies_dir = base.join("Movies");
    fs::create_dir_all(&movies_dir).unwrap();
    let movie_names = [
        "Cosmic.Odyssey.2010.1080p.BluRay.x264.mkv",
        "Deep.Space.Horizon.2014.2160p.UHD.HDR.mkv",
        "The.Silent.Echo.2019.1080p.WEB-DL.mkv",
        "Desert.Planet.Chronicles.2024.2160p.WEB-DL.x265.mkv",
        "Neon.Metropolis.2049.2017.1080p.mkv",
        "Spirit.Forest.2001.BluRay.1080p.mkv",
        "The.Digital.Simulation.1999.Remastered.1080p.mkv",
        "Crime.Fiction.Anthology.1994.1080p.mkv",
        "Space.Exploration.Mission.1968.mkv",
        "Victorian.Gothic.Tale.2023.1080p.mkv",
        "Atomic.Scientist.Biography.2023.2160p.mkv",
        "sample_home_video_raw.mp4",
        "clip_without_metadata.mkv",
        "recording.2021-08-14.mp4",
        "random_dump_file_99.avi",
    ];
    for m in &movie_names {
        create_dummy_file(&movies_dir.join(m));
    }

    let shows_dir = base.join("Shows");
    let show1 = shows_dir.join("Corporate_Office_Mystery").join("Season 1");
    fs::create_dir_all(&show1).unwrap();
    for ep in 1..=6 {
        create_dummy_file(&show1.join(format!("Corporate_Office_Mystery.S01E{:02}.1080p.mkv", ep)));
    }
    let show2 = shows_dir.join("Time_Loop_Town").join("Season 02");
    fs::create_dir_all(&show2).unwrap();
    for ep in 1..=4 {
        create_dummy_file(&show2.join(format!("Time_Loop_Town.2x{:02}.720p.mkv", ep)));
    }

    let anime_dir = base.join("Anime");
    fs::create_dir_all(&anime_dir).unwrap();
    let anime_names = [
        "[SubGroup] Fantasy Journey - 01 (1080p) [A1B2C3D4].mkv",
        "[SubGroup] Fantasy Journey - 02 (1080p) [B2C3D4E5].mkv",
        "[SubGroup] Spirit Hunters - 01 [1080p].mkv",
        "[SubGroup] High School Sports - 01 [1080p].mkv",
    ];
    for a in &anime_names {
        create_dummy_file(&anime_dir.join(a));
    }

    let course_dir = base.join("Courses").join("Rust_Systems_Programming");
    fs::create_dir_all(&course_dir).unwrap();
    let course_names = [
        "01 - Memory Model and Stack vs Heap.mp4",
        "02 - Ownership and Borrow Checker.mp4",
        "03 - Lifetimes in Practice.mp4",
        "04 - Fearless Concurrency.mp4",
        "05 - Unsafe Rust and FFI Internals.mp4",
    ];
    for c in &course_names {
        create_dummy_file(&course_dir.join(c));
    }
}

fn create_dummy_file(path: &Path) {
    let mut file = File::create(path).unwrap();
    file.write_all(path.file_name().unwrap().as_encoded_bytes())
        .unwrap();
    file.set_len(MIN_MEDIA_SIZE_BYTES).unwrap();
}
