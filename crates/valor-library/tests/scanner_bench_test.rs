use std::fs::{self, File};
use std::io::Write;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Instant;
use tempfile::tempdir;
use valor_core::db::Database;
use valor_library::scanner::scan_directory;

#[cfg(windows)]
fn mark_file_sparse(file: &File) {
    use std::os::windows::io::AsRawHandle;
    #[link(name = "kernel32")]
    extern "system" {
        fn DeviceIoControl(
            hDevice: isize,
            dwIoControlCode: u32,
            lpInBuffer: *mut std::ffi::c_void,
            nInBufferSize: u32,
            lpOutBuffer: *mut std::ffi::c_void,
            nOutBufferSize: u32,
            lpBytesReturned: *mut u32,
            lpOverlapped: *mut std::ffi::c_void,
        ) -> i32;
    }
    const FSCTL_SET_SPARSE: u32 = 0x000900C4;
    let handle = file.as_raw_handle() as isize;
    let mut bytes_returned = 0u32;
    unsafe {
        DeviceIoControl(
            handle,
            FSCTL_SET_SPARSE,
            std::ptr::null_mut(),
            0,
            std::ptr::null_mut(),
            0,
            &mut bytes_returned,
            std::ptr::null_mut(),
        );
    }
}

#[cfg(not(windows))]
fn mark_file_sparse(_file: &File) {}

#[test]
fn test_scanner_20000_files_benchmark_and_incremental_speed() {
    let temp_root = tempdir().expect("Failed to create tempdir");
    let root_path = temp_root.path();

    println!("============================================================");
    println!("GENERATING 20,000 FILES TEST TREE...");
    let gen_start = Instant::now();

    // Matroska Segment Info with a 60-second duration. Avoid launching
    // an external probe for every synthetic file in the scan benchmark.
    let mut header = vec![0x15, 0x49, 0xa9, 0x66, 0x87, 0x44, 0x89, 0x84];
    header.extend_from_slice(&60_000f32.to_be_bytes());
    let mut sparse_multi_gb_count = 0;

    for d in 0..100 {
        let sub_dir = root_path.join(format!("Season_{:03}", d));
        fs::create_dir(&sub_dir).expect("Failed to create sub dir");
        for f in 0..200 {
            let file_path = sub_dir.join(format!("Show.S{:02}E{:03}.1080p.mkv", d, f));
            let mut file = File::create(&file_path).expect("Failed to create file");

            let is_sparse_multi_gb = (d * 200 + f) % 5 == 0;
            let file_size: u64 = if is_sparse_multi_gb {
                sparse_multi_gb_count += 1;
                1_073_741_824 + (((d * 200 + f) as u64 * 350_000_000) % 7_000_000_000)
            } else {
                100_000_000 + (((d * 200 + f) as u64 * 50_000_000) % 800_000_000)
            };

            file.write_all(&header)
                .expect("Failed to write header");
            let id_bytes = (d as u32).to_le_bytes();
            file.write_all(&id_bytes).expect("Failed to write id");
            let f_bytes = (f as u32).to_le_bytes();
            file.write_all(&f_bytes).expect("Failed to write f");

            mark_file_sparse(&file);

            file.set_len(file_size).expect("Failed to set file length");
        }
    }

    println!(
        "Generated 20,000 media files (including {} realistic 1-8 GB sparse files) in {:.2}s",
        sparse_multi_gb_count,
        gen_start.elapsed().as_secs_f64()
    );
    assert_eq!(
        sparse_multi_gb_count, 4_000,
        "Exactly 20% (4,000 files) must be 1-8 GB"
    );
    println!("============================================================");

    let db_path = root_path.join("scanner_bench.db");
    let db = Database::open(&db_path).expect("Failed to open SQLite database");

    let cancel_flag = Arc::new(AtomicBool::new(false));
    let pause_flag = Arc::new(AtomicBool::new(false));

    println!("RUNNING COLD SCAN (20,000 files)...");
    let cold_start = Instant::now();

    let cold_progress = scan_directory(
        root_path,
        &db,
        cancel_flag.clone(),
        pause_flag.clone(),
        |_p| {},
    )
    .expect("Cold scan failed");

    let cold_duration = cold_start.elapsed().as_secs_f64();
    let cold_throughput = (cold_progress.files_seen as f64) / cold_duration;

    println!("COLD SCAN RESULTS:");
    println!("  • Files Seen: {}", cold_progress.files_seen);
    println!("  • Files Ingested: {}", cold_progress.files_new);
    println!("  • Errors: {}", cold_progress.errors_count);
    println!("  • Total Time: {:.3} s", cold_duration);
    println!("  • Throughput: {:.1} files / second", cold_throughput);
    println!("============================================================");

    assert_eq!(cold_progress.files_seen, 20_000);
    assert_eq!(cold_progress.files_new, 20_000);
    assert_eq!(cold_progress.errors_count, 0);

    println!("RUNNING INCREMENTAL WARM SCAN (20,000 unchanged files)...");
    let warm_start = Instant::now();

    let warm_progress = scan_directory(
        root_path,
        &db,
        cancel_flag,
        pause_flag.clone(),
        |_p| {},
    )
    .expect("Warm scan failed");

    let warm_duration = warm_start.elapsed().as_secs_f64();
    let warm_throughput = (warm_progress.files_seen as f64) / warm_duration;

    println!("INCREMENTAL WARM SCAN RESULTS:");
    println!("  • Files Seen: {}", warm_progress.files_seen);
    println!(
        "  • Files Skipped (Unchanged): {}",
        warm_progress.files_skipped
    );
    println!("  • Files Ingested: {}", warm_progress.files_new);
    println!("  • Errors: {}", warm_progress.errors_count);
    println!("  • Total Time: {:.3} s", warm_duration);
    println!("  • Throughput: {:.1} files / second", warm_throughput);
    println!("============================================================");

    assert_eq!(warm_progress.files_seen, 20_000);
    assert_eq!(warm_progress.files_skipped, 20_000);
    assert_eq!(warm_progress.files_new, 0);
    assert_eq!(warm_progress.errors_count, 0);

    println!("TESTING CANCELLATION...");
    let cancel_flag_test = Arc::new(AtomicBool::new(false));
    let cancel_flag_clone = cancel_flag_test.clone();

    let cancel_handle = std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(50));
        cancel_flag_clone.store(true, Ordering::Relaxed);
    });

    let cancel_progress = scan_directory(
        root_path,
        &db,
        cancel_flag_test,
        pause_flag,
        |_p| {},
    )
    .expect("Scan with cancel failed");

    cancel_handle.join().unwrap();
    println!(
        "Cancellation verified: Stopped after seeing {} of 20,000 files",
        cancel_progress.files_seen
    );
    assert!(cancel_progress.files_seen < 20_000);

    println!("TESTING PAUSE AND RESUME...");
    let pause_flag_test = Arc::new(AtomicBool::new(false));
    let pause_flag_clone = pause_flag_test.clone();
    let cancel_dummy = Arc::new(AtomicBool::new(false));

    let pause_handle = std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(30));
        pause_flag_clone.store(true, Ordering::Relaxed);
        std::thread::sleep(std::time::Duration::from_millis(100));
        pause_flag_clone.store(false, Ordering::Relaxed);
    });

    let pause_progress = scan_directory(root_path, &db, cancel_dummy, pause_flag_test, |_p| {})
        .expect("Scan with pause failed");

    pause_handle.join().unwrap();
    println!(
        "Pause/Resume verified: Completed scanning all {} files",
        pause_progress.files_seen
    );
    assert_eq!(pause_progress.files_seen, 20_000);

    let (pending, processing, completed, failed) = db.get_analysis_queue_counts().expect("counts");
    assert_eq!((pending, processing, completed, failed), (20_000, 0, 0, 0));
}
