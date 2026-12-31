#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use eframe::egui;
use tracing::info;
use tracing_subscriber::{filter::LevelFilter, prelude::*};
#[cfg(windows)]
mod frameless;
#[cfg(unix)]
mod process_priority;
use valor_app::{ipc, shell_app::ValorShellApp};

fn shared_launch(settings: &valor_core::settings::Settings, files: bool, args: &[String]) -> bool {
    ipc::should_forward_to_existing(args) && !args.iter().any(|s| s == "--new-window")
        && (settings.skin_id != "vlc" || (settings.vlc_open.single_window && (!files || settings.vlc_open.apply_from_fm)))
}

#[test]
fn vlc_window_launch_policy() {
    let mut settings = valor_core::settings::Settings::default();
    settings.skin_id = "vlc".into();
    assert!(shared_launch(&settings, true, &[]));
    settings.vlc_open.apply_from_fm = false;
    assert!(shared_launch(&settings, false, &[]));
    assert!(!shared_launch(&settings, true, &[]));
    settings.vlc_open.single_window = false;
    assert!(!shared_launch(&settings, false, &[]));
    settings.skin_id = "netflix".into();
    assert!(shared_launch(&settings, true, &[]));
    assert!(!shared_launch(&settings, false, &["--bench".into()]));
    assert!(!shared_launch(&settings, true, &["--new-window".into()]));
}

fn main() -> eframe::Result<()> {
    // Set before spawning any threads. Never inherit a plugin search path.
    #[cfg(target_os = "macos")]
    unsafe { std::env::set_var("VLC_PLUGIN_PATH", "/Applications/VLC.app/Contents/MacOS/plugins"); }
    let args: Vec<String> = std::env::args().skip(1).collect();

    if args.first().is_some_and(|arg| arg == "--valor-downloader-test") {
        use valor_core::settings::Downloader;
        let policy = match args.get(1).map(String::as_str) {
            Some("ytdlp") => Downloader::YtDlp,
            Some("adaptive") => Downloader::Adaptive,
            Some("conservative") => Downloader::Conservative,
            _ => return Ok(()),
        };
        let duration = args.get(2).and_then(|v| v.parse::<f64>().ok())
            .filter(|v| v.is_finite() && *v > 0.).unwrap_or_default();
        let mut link = String::new();
        if let Ok(dir) = tempfile::tempdir() {
            if std::io::stdin().read_line(&mut link).is_ok() {
                let stream = args.iter().any(|v| v == "--json");
                let emit = |reading: valor_player::downloader_test::Reading| {
                    if stream {
                        use std::io::Write;
                        if let Ok(line) = serde_json::to_string(&reading) {
                            println!("{line}");
                            let _ = std::io::stdout().flush();
                        }
                    }
                };
                match valor_player::downloader_test::run(link.trim().into(), policy, dir.path().to_owned(), duration, emit) {
                    Ok(result) if !stream => println!("{result}"),
                    Ok(_) => {}
                    Err(message) if stream => emit(valor_player::downloader_test::Reading::Failed(message.into())),
                    Err(message) => println!("Failed · {message}"),
                }
            }
        }
        return Ok(());
    }

    if args == ["--valor-playback-cache-cleanup"] {
        valor_player::disk_cache::cleanup_worker();
        return Ok(());
    }

    let mut win_w = 1280.0;
    let mut win_h = 720.0;
    let mut custom_scale: Option<f32> = None;

    let mut i = 0;
    while i < args.len() {
        if args[i] == "--width" && i + 1 < args.len() {
            if let Ok(w) = args[i + 1].parse::<f32>() {
                win_w = w;
            }
            i += 1;
        } else if args[i] == "--height" && i + 1 < args.len() {
            if let Ok(h) = args[i + 1].parse::<f32>() {
                win_h = h;
            }
            i += 1;
        } else if args[i] == "--scale" && i + 1 < args.len() {
            if let Ok(s) = args[i + 1].parse::<f32>() {
                custom_scale = Some(s);
            }
            i += 1;
        }
        i += 1;
    }

    let launch_paths = ipc::extract_launch_paths(&args);

    let settings = valor_core::settings::Settings::load().unwrap_or_else(|_| {
        eprintln!("Unable to read launch preferences. Using single-window defaults.");
        Default::default()
    });
    let shared = shared_launch(&settings, !launch_paths.is_empty(), &args);
    let _single_instance_guard = if !shared { None } else { match ipc::SingleInstanceGuard::try_acquire() {
        Ok(Some(guard)) => Some(guard),
        Ok(None) => {
            let _ = ipc::try_forward_to_existing_instance(&args);
            return Ok(());
        }
        Err(err) => {
            eprintln!("Single-instance mutex unavailable ({err}); continuing without it.");
            None
        }
    }};

    if shared && matches!(ipc::try_forward_to_existing_instance(&args), Ok(true)) {
        println!("Forwarded arguments to existing Valor instance and exiting.");
        std::process::exit(0);
    }

    if let Err(err) = ipc::register_windows_file_associations(false) {
        eprintln!("Failed to register Windows file associations: {err}");
    }

    let ipc_rx = ipc::start_instance_ipc(shared);
    valor_player::disk_cache::recover_on_startup();

    let subscriber = tracing_subscriber::registry()
        .with(tracing_subscriber::fmt::layer().with_filter(LevelFilter::INFO))
        .with(valor_app::shell_app::diagnostics::SafeEvents.with_filter(LevelFilter::DEBUG));
    let _ = tracing::subscriber::set_global_default(subscriber);
    #[cfg(unix)]
    process_priority::apply(&settings);
    drop(settings);

    info!("Starting Valor desktop library");

    let app_icon = eframe::icon_data::from_png_bytes(include_bytes!("../../../assets/valor.png"))
        .unwrap_or_default();

    let native_options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Valor")
            .with_drag_and_drop(true)
            .with_icon(std::sync::Arc::new(app_icon))
            .with_inner_size([win_w, win_h])
            .with_min_inner_size([960.0, 600.0])
            // Keep the native macOS window mask and resize handles around custom chrome.
            .with_decorations(cfg!(target_os = "macos"))
            .with_fullsize_content_view(true)
            .with_title_shown(false)
            .with_titlebar_buttons_shown(cfg!(target_os = "macos"))
            .with_titlebar_shown(false)
            .with_transparent(false),
        renderer: eframe::Renderer::Glow,
        ..Default::default()
    };

    eframe::run_native(
        "Valor",
        native_options,
        Box::new(move |cc| {
            #[cfg(windows)]
            frameless::install(cc);

            if let Some(scale) = custom_scale {
                cc.egui_ctx.set_pixels_per_point(scale);
            }

            let mut fonts = egui::FontDefinitions::default();
            fonts.font_data.insert(
                "Inter".to_owned(),
                std::sync::Arc::new(egui::FontData::from_static(include_bytes!(
                    "../../../assets/fonts/Inter.ttf"
                ))),
            );
            fonts
                .families
                .entry(egui::FontFamily::Proportional)
                .or_default()
                .insert(0, "Inter".to_owned());
            cc.egui_ctx.set_fonts(fonts);

            let mut app = ValorShellApp::new_with_launch(launch_paths, cc.egui_ctx.clone());
            app.attach_ipc_receiver(ipc_rx, cc.egui_ctx.clone());
            // Keep the single-instance mutex alive for the process
            // lifetime. It is deliberately leaked here (never dropped)
            // so the guard cannot be released while the primary runs.
            #[cfg(windows)]
            std::mem::forget(_single_instance_guard);
            Ok(Box::new(app))
        }),
    )
}
