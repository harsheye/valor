use std::collections::HashMap;
use std::sync::{atomic::AtomicBool, Arc};
use valor_core::db::Database;
use valor_library::scanner::scan_directory;
use valor_ui::view_models::{build_other_media_card_view_models, build_series_card_view_models};

#[test]
fn all_files_survive_rescan_and_appear_in_videos() {
    let root = tempfile::tempdir().unwrap();
    let db = Database::open(root.path().join("library.db")).unwrap();
    let floor = valor_library::scanner::MIN_MEDIA_SIZE_BYTES;
    let video = |name: &str, byte: u8, len| {
        use std::io::Write;
        let mut file = std::fs::File::create(root.path().join(name)).unwrap();
        file.write_all(&[byte; 2048]).unwrap();
        file.set_len(len).unwrap();
    };
    for n in 1..=21 {
        let name = if n <= 7 {
            format!("Show.S01E{n:02}.mkv")
        } else {
            format!("Clip {n}.mp4")
        };
        // Clips 20 and 21 have identical contents but distinct paths.
        video(&name, n.min(20), floor);
    }
    video("sample.mp4", 1, floor - 1);
    for pass in 0..3 {
        if pass == 2 {
            video("Clip 14.mp4", 42, floor + 1);
        }
        let flag = || Arc::new(AtomicBool::new(false));
        let scan = scan_directory(root.path(), &db, flag(), flag(), |_| {}).unwrap();
        assert_eq!(scan.files_seen, 22);
        db.purge_excluded_items().unwrap();
        let items = db.get_all_items().unwrap();
        assert_eq!(items.len(), 21);
        let items = valor_ui::shell_state::ShellState::default().dedupe_visible_items(&items);
        let cards = build_other_media_card_view_models(&items, &HashMap::new(), &HashMap::new());
        assert_eq!(cards.len(), 14);
        let series = build_series_card_view_models(&items, &HashMap::new(), &HashMap::new());
        assert_eq!(series.len(), 1);
        assert_eq!(series[0].episode_count, 7);
        assert!(items
            .iter()
            .all(|item| !item.file_path.ends_with("sample.mp4")));
    }
}
