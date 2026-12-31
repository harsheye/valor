use valor_core::settings::Settings;

pub(super) fn apply(settings: &Settings) {
    let nice = settings.vlc_window.process_nice;
    if settings.skin_id != "vlc" || !(1..=19).contains(&nice) {
        return;
    }
    // A zero PID selects this process. Never raise an inherited low priority.
    let target = i32::from(nice);
    if unsafe { libc::getpriority(libc::PRIO_PROCESS, 0) } >= target {
        return;
    }
    if unsafe { libc::setpriority(libc::PRIO_PROCESS, 0, target) } != 0 {
        tracing::warn!(nice, error = %std::io::Error::last_os_error(), "Could not lower process priority");
    } else {
        tracing::info!(nice, "Lowered process priority");
    }
}

#[test]
fn vlc_process_priority_startup() {
    // Run alone so a successful change cannot affect other tests.
    const CHILD: &str = "VALOR_PRIORITY_TEST_CHILD";
    if std::env::var_os(CHILD).is_none() {
        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "process_priority::vlc_process_priority_startup"])
            .env(CHILD, "1")
            .status()
            .unwrap();
        assert!(status.success());
        return;
    }
    let current = || unsafe { libc::getpriority(libc::PRIO_PROCESS, 0) };
    let initial = current();
    let mut s = Settings::default();
    for (skin, nice) in [("netflix", 19), ("vlc", 0), ("vlc", 255)] {
        s.skin_id = skin.into();
        s.vlc_window.process_nice = nice;
        apply(&s);
        assert_eq!(current(), initial);
    }
    s.vlc_window.process_nice = 19;
    apply(&s);
    assert_eq!(current(), 19);
    s.vlc_window.process_nice = 1;
    apply(&s);
    assert_eq!(current(), 19);
}
