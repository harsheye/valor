//! Lightweight muted preview player used for the Home hero "trailer".
//!
//! This is a second, much smaller libmpv instance than the main
//! [`crate::service::PlayerService`]: no audio device is opened
//! (`--audio=no` + muted), subtitles are off, hardware decoding is
//! best-effort, and playback loops between an A-B window starting at the
//! caller's resume position (Netflix-billboard style). The main player
//! is never touched, so clicking Watch can hand off to it at the exact
//! saved position while this preview is simply stopped.

use libmpv2::{events::Event, Mpv};
#[allow(unused_imports)]
use libmpv2_sys as mpv_sys;
use parking_lot::Mutex;
use std::{
    ffi::c_void,
    path::{Path, PathBuf},
    ptr::NonNull,
    sync::Arc,
};

mod gl {
    use std::ffi::c_void;

    /// GL procedure lookup shared with the render-context creation below.
    /// Mirrors `service::mpv_get_gl_proc` (Windows: wglGetProcAddress,
    /// then opengl32.dll fallback).
    pub unsafe extern "C" fn get_proc(
        _context: *mut c_void,
        name: *const std::os::raw::c_char,
    ) -> *mut c_void {
        if name.is_null() {
            return std::ptr::null_mut();
        }
        #[cfg(windows)]
        {
            #[link(name = "opengl32")]
            unsafe extern "system" {
                fn wglGetProcAddress(name: *const std::os::raw::c_char) -> *mut c_void;
            }
            #[link(name = "kernel32")]
            unsafe extern "system" {
                fn GetModuleHandleA(name: *const std::os::raw::c_char) -> *mut c_void;
                fn GetProcAddress(module: *mut c_void, name: *const std::os::raw::c_char) -> *mut c_void;
            }
            let address = unsafe { wglGetProcAddress(name) };
            let addr_val = address as usize;
            if addr_val > 3 && (address as isize) != -1 {
                return address;
            }
            use std::sync::OnceLock;
            static OPENGL: OnceLock<usize> = OnceLock::new();
            let module = *OPENGL.get_or_init(|| unsafe {
                GetModuleHandleA(c"opengl32.dll".as_ptr()) as usize
            });
            if module != 0 {
                // Fall back to the opengl32 export table — this was
                // missing before (the preview returned null), so libmpv
                // never got the core GL entry points it needs and the
                // hero render context produced no frames. Mirrors the
                // main player's `mpv_get_gl_proc`.
                let address = unsafe { GetProcAddress(module as *mut c_void, name) };
                if !address.is_null() {
                    return address;
                }
            }
            return std::ptr::null_mut();
        }
        #[cfg(unix)]
        {
            // Delegate to the same dynamic lookup the main player uses is
            // not reachable from here; fall back to null (libmpv will use
            // its own loader where available).
            let _ = name;
            std::ptr::null_mut()
        }
        #[cfg(not(any(windows, unix)))]
        {
            let _ = name;
            std::ptr::null_mut()
        }
    }
}

unsafe extern "C" fn on_preview_update(_context: *mut c_void) {}

/// Shared preview bridge handed to the egui paint callback. Cheap to
/// clone; holds the core behind a mutex exactly like the main player.
#[derive(Clone)]
pub struct PreviewBridge {
    core: Arc<Mutex<PreviewCore>>,
}

struct PreviewCore {
    mpv: Option<Mpv>,
    render_context: Option<NonNull<mpv_sys::mpv_render_context>>,
    /// (path, start_secs) currently loaded, if any.
    active: Option<(PathBuf, f64)>,
    /// A-B loop window (absolute seconds). `loop_b == f64::INFINITY` is
    /// normalized by `play()` to `min(start + 30s, duration - 2s)`.
    loop_a: f64,
    loop_b: f64,
    duration_secs: f64,
    pending_seek: Option<f64>,
    /// User pause pressed on the hero: keep the file loaded (poster
    /// stays, first frame frozen once rendered) but hold mpv paused
    /// instead of treating "playing=false" as "unload everything".
    paused: bool,
    /// Mute toggle mirroring the hero speaker button. The preview
    /// normally runs with `--audio=no`, so this is a UI-state mirror;
    /// kept here so a future audio-enabled preview honours it.
    muted: bool,
}

unsafe impl Send for PreviewCore {}

pub struct HeroPreviewService {
    core: Arc<Mutex<PreviewCore>>,
    bridge: PreviewBridge,
}

impl HeroPreviewService {
    pub fn spawn() -> Self {
        let mpv = Mpv::with_initializer(|init| {
            init.set_option("vo", "libmpv")?;
            init.set_option("terminal", false)?;
            init.set_option("keep-open", "yes")?;
            init.set_option("audio", "no")?;
            init.set_option("mute", "yes")?;
            init.set_option("sub-auto", "no")?;
            init.set_option("sid", "no")?;
            init.set_option("hwdec", "auto-safe")?;
            init.set_option("hr-seek", "yes")?;
            init.set_option("hr-seek-framedrop", "yes")?;
            init.set_option("cache", "yes")?;
            init.set_option("cache-pause", "no")?;
            init.set_option("cache-pause-initial", "no")?;
            init.set_option("demuxer-readahead-secs", 10.0_f64)?;
            init.set_option("demuxer-max-bytes", "64MiB")?;
            init.set_option("video-sync", "display-resample")?;
            init.set_option("panscan", 1.0_f64)?;
            Ok(())
        })
        .ok();

        let core = Arc::new(Mutex::new(PreviewCore {
            mpv,
            render_context: None,
            active: None,
            loop_a: 0.0,
            loop_b: 0.0,
            duration_secs: 0.0,
            pending_seek: None,
            paused: false,
            muted: true,
        }));
        let bridge = PreviewBridge {
            core: Arc::clone(&core),
        };
        Self { core, bridge }
    }

    pub fn bridge(&self) -> PreviewBridge {
        self.bridge.clone()
    }

    /// Start (or keep) the muted loop for `path` beginning at
    /// `start_secs`. No-op if the same path is already loaded within
    /// ~2s of the requested start. Looping window is
    /// `[start, start + 30s]` clamped to the media duration once known.
    pub fn play(&self, path: &Path, start_secs: f64) {
        let mut core = self.core.lock();
        let start = start_secs.max(0.0);
        if let Some((active_path, active_start)) = &core.active {
            if active_path == path && (active_start - start).abs() < 2.0 {
                // Already looping this title from (about) this point.
                let _ = core.pump();
                return;
            }
        }
        if core.mpv.is_none() {
            return;
        }
        // (Re)starting playback: clear any user pause from the hero
        // toggle so FileLoaded unpauses below.
        core.paused = false;
        // End the `mpv` borrow before mutating `core`: set up the render
        // context and bookkeeping first, then re-borrow for the commands.
        core.ensure_render_context();
        core.active = Some((path.to_path_buf(), start));
        core.loop_a = start;
        core.loop_b = start + 30.0;
        core.duration_secs = 0.0;
        core.pending_seek = Some(start);
        let Some(mpv) = core.mpv.as_mut() else {
            return;
        };
        let _ = mpv.set_property("vo", "libmpv");
        let _ = mpv.set_property("vid", "auto");
        let _ = mpv.set_property("aid", "no");
        let _ = mpv.set_property("mute", true);
        let _ = mpv.set_property("pause", true);
        let _ = mpv.command("loadfile", &[&path.to_string_lossy(), "replace"]);
        core.pump();
    }

    /// Stop and unload. Safe to call every frame while off-Home.
    pub fn stop(&self) {
        let mut core = self.core.lock();
        if core.active.is_none() {
            return;
        }
        if let Some(mpv) = core.mpv.as_mut() {
            let _ = mpv.command("stop", &[]);
        }
        core.active = None;
        core.paused = false;
        core.duration_secs = 0.0;
    }

    /// Hold the loaded preview paused (hero pause button) without
    /// unloading it, so resuming is instant and the rendered poster
    /// frame stays on screen underneath.
    pub fn set_paused(&self, paused: bool) {
        let mut core = self.core.lock();
        core.paused = paused;
        if let Some(mpv) = core.mpv.as_mut() {
            let _ = mpv.set_property("pause", paused);
        }
    }

    /// Mirror the hero mute toggle. The preview runs with `--audio=no`,
    /// so this is recorded state today; applied to the `mute` property
    /// so enabling audio later keeps the user's choice.
    pub fn set_muted(&self, muted: bool) {
        let mut core = self.core.lock();
        core.muted = muted;
        if let Some(mpv) = core.mpv.as_mut() {
            let _ = mpv.set_property("mute", muted);
        }
    }

    /// Whether this exact title is currently loaded as the preview.
    pub fn is_active_for(&self, path: &Path) -> bool {
        let core = self.core.lock();
        core.active
            .as_ref()
            .is_some_and(|(p, _)| p == path)
    }

    /// Drain mpv events (FileLoaded -> seek + unpause, loop enforcement).
    /// Call once per UI frame while the hero is on screen.
    pub fn pump(&self) {
        let mut core = self.core.lock();
        core.pump();
    }
}

impl PreviewCore {
    fn pump(&mut self) {
        // `loop {}` bodies borrow `mpv` and `self` fields at the same time;
        // work on a raw handle split so the compiler can see they don't alias.
        let Some(mpv) = self.mpv.as_mut() else { return };
        let mpv_ptr: *mut Mpv = mpv;
        let mut pending_duration = false;
        loop {
            match unsafe { &mut *mpv_ptr }.wait_event(0.0) {
                Some(Ok(Event::FileLoaded)) => {
                    let start = self.pending_seek.take().unwrap_or(self.loop_a);
                    if start > 0.0 {
                        let _ = mpv.command(
                            "seek",
                            &[&start.to_string(), "absolute+exact"],
                        );
                    }
                    pending_duration = true;
                    // Respect a hero pause pressed while loading.
                    let _ = mpv.set_property("pause", self.paused);
                }
                Some(Ok(Event::EndFile(_))) => {
                    // ab-loop should prevent this, but if the window was
                    // clamped wrong, restart from A instead of stalling
                    // on the last frame.
                    let a = self.loop_a;
                    let _ = mpv.command(
                        "seek",
                        &[&a.to_string(), "absolute+exact"],
                    );
                    let _ = mpv.set_property("pause", self.paused);
                }
                Some(Ok(_)) => {}
                Some(Err(_)) | None => break,
            }
        }
        // Keep the duration estimate fresh so a late-loaded file still
        // gets its loop clamped. Query after the event loop drains so the
        // `mpv` reference is free and `self` fields can be written.
        let _ = pending_duration;
        if self.duration_secs <= 0.0 || pending_duration {
            if let Ok(dur) = mpv.get_property::<f64>("duration") {
                if dur > 0.0 {
                    self.duration_secs = dur;
                    let b = (self.loop_a + 30.0).min((dur - 2.0).max(self.loop_a + 1.0));
                    if (b - self.loop_b).abs() > 0.01 || pending_duration {
                        self.loop_b = b;
                        let _ = mpv.set_property("ab-loop-a", self.loop_a);
                        let _ = mpv.set_property("ab-loop-b", self.loop_b);
                    }
                }
            }
        }
    }

    fn ensure_render_context(&mut self) {
        if self.render_context.is_some() || self.mpv.is_none() {
            return;
        }
        let mpv = self.mpv.as_ref().expect("checked above");
        let api_type = mpv_sys::MPV_RENDER_API_TYPE_OPENGL.as_ptr() as *mut c_void;
        let mut init_params = mpv_sys::mpv_opengl_init_params {
            get_proc_address: Some(gl::get_proc),
            get_proc_address_ctx: std::ptr::null_mut(),
        };
        let mut advanced_control: std::os::raw::c_int = 1;
        let mut params = [
            mpv_sys::mpv_render_param {
                type_: mpv_sys::mpv_render_param_type_MPV_RENDER_PARAM_API_TYPE,
                data: api_type,
            },
            mpv_sys::mpv_render_param {
                type_: mpv_sys::mpv_render_param_type_MPV_RENDER_PARAM_OPENGL_INIT_PARAMS,
                data: (&mut init_params as *mut mpv_sys::mpv_opengl_init_params).cast(),
            },
            mpv_sys::mpv_render_param {
                type_: mpv_sys::mpv_render_param_type_MPV_RENDER_PARAM_ADVANCED_CONTROL,
                data: (&mut advanced_control as *mut std::os::raw::c_int).cast(),
            },
            mpv_sys::mpv_render_param {
                type_: 0,
                data: std::ptr::null_mut(),
            },
        ];
        let mut context = std::ptr::null_mut();
        let result = unsafe {
            mpv_sys::mpv_render_context_create(
                &mut context,
                mpv.ctx.as_ptr(),
                params.as_mut_ptr(),
            )
        };
        if result < 0 {
            return;
        }
        unsafe {
            mpv_sys::mpv_render_context_set_update_callback(
                context,
                Some(on_preview_update),
                std::ptr::null_mut(),
            );
        }
        let _ = mpv.set_property("vo", "libmpv");
        let _ = mpv.set_property("vid", "auto");
        self.render_context = NonNull::new(context);
    }

    fn render_frame(&mut self, fbo: i32, width: i32, height: i32) -> Result<(), String> {
        if self.mpv.is_none() || width <= 0 || height <= 0 {
            return Ok(());
        }
        self.ensure_render_context();
        let Some(context) = self.render_context.as_ref() else {
            return Ok(());
        };
        let ctx = context.as_ptr();
        unsafe {
            mpv_sys::mpv_render_context_update(ctx);
        }
        let mut target = mpv_sys::mpv_opengl_fbo {
            fbo,
            w: width,
            h: height,
            internal_format: 0,
        };
        let mut flip_y = 1;
        let mut params = [
            mpv_sys::mpv_render_param {
                type_: mpv_sys::mpv_render_param_type_MPV_RENDER_PARAM_OPENGL_FBO,
                data: (&mut target as *mut mpv_sys::mpv_opengl_fbo).cast(),
            },
            mpv_sys::mpv_render_param {
                type_: mpv_sys::mpv_render_param_type_MPV_RENDER_PARAM_FLIP_Y,
                data: (&mut flip_y as *mut i32).cast(),
            },
            mpv_sys::mpv_render_param {
                type_: 0,
                data: std::ptr::null_mut(),
            },
        ];
        let result =
            unsafe { mpv_sys::mpv_render_context_render(ctx, params.as_mut_ptr()) };
        if result < 0 {
            return Err(format!("preview frame render failed ({result})"));
        }
        unsafe {
            mpv_sys::mpv_render_context_report_swap(ctx);
        }
        Ok(())
    }
}

impl PreviewBridge {
    pub fn render_frame(&self, fbo: i32, width: i32, height: i32) -> Result<(), String> {
        self.core.lock().render_frame(fbo, width, height)
    }
}

impl Drop for PreviewCore {
    fn drop(&mut self) {
        if let Some(context) = self.render_context.take() {
            unsafe { mpv_sys::mpv_render_context_free(context.as_ptr()) };
        }
        if let Some(mpv) = self.mpv.take() {
            let _ = mpv.command("quit", &[]);
        }
    }
}
