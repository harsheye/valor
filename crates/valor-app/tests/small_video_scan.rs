use std::collections::HashMap;
use std::sync::{atomic::AtomicBool, Arc};
use valor_core::db::Database;
use valor_library::scanner::scan_directory;
use valor_ui::view_models::build_other_media_card_view_models;

#[test]
fn all_files_survive_rescan_and_appear_in_videos() {
    let root = tempfile::tempdir().unwrap();
    let db = Database::open(&root.path().join("library.db")).unwrap();
    for n in 1..=21 {
        let name = if n <= 7 { format!("Show.S01E{n:02}.mkv") } else { format!("Clip {n}.mp4") };
        // Two separate paths deliberately contain identical video data.
        std::fs::write(root.path().join(name), vec![n.min(20); 2048]).unwrap();
    }
    for pass in 0..3 {
        if pass == 2 {
            std::fs::write(root.path().join("Clip 14.mp4"), vec![42; 4096]).unwrap();
        }
        let flag = || Arc::new(AtomicBool::new(false));
        let scan = scan_directory(root.path(), &db, flag(), flag(), |_| {}).unwrap();
        assert_eq!(scan.files_seen, 21);
        db.purge_excluded_items().unwrap();
        let items = db.get_all_items().unwrap();
        assert_eq!(items.len(), 21);
        let items = valor_ui::shell_state::ShellState::default().dedupe_visible_items(&items);
        let cards = build_other_media_card_view_models(&items, &HashMap::new(), &HashMap::new());
        assert_eq!(cards.len(), 21);
    }
}
