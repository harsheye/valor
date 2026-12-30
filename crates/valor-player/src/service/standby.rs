//! One paused libmpv instance for the imminent queue successor. Its events
//! stay queued for the normal player pump, including FileLoaded.
use super::*;
use crate::remote_zip::{Preparation, Stream};

pub(super) struct Standby {
    plan: Preparation,
    initializing: Receiver<Mpv>,
    monitor: Option<Mpv>,
    restarted: bool,
    mpv: Option<Mpv>,
    context: Option<NonNull<mpv_sys::mpv_render_context>>,
}

impl Drop for Standby {
    fn drop(&mut self) {
        if let Some(context) = self.context.take() {
            unsafe { mpv_sys::mpv_render_context_free(context.as_ptr()) };
        }
        if let Some(mpv) = self.mpv.take() {
            // Closing a network demuxer can block on an outstanding read.
            std::thread::spawn(move || drop(mpv));
        }
    }
}

impl Standby {
    fn new(plan: Preparation) -> Self {
        let (tx, initializing) = unbounded();
        std::thread::spawn(move || {
            if let Ok(mpv) = PlayerService::create_mpv() {
                let _ = tx.send(mpv);
            }
        });
        Self {
            plan,
            initializing,
            monitor: None,
            restarted: false,
            mpv: None,
            context: None,
        }
    }

    pub(super) fn reserved(&self, ahead: i32) -> i32 {
        if self.mpv.is_some() {
            packet_reserve(ahead)
        } else {
            0
        }
    }

    fn ready(&mut self) -> bool {
        if let Some(monitor) = self.monitor.as_mut() {
            while let Some(event) = monitor.wait_event(0.) {
                match event {
                    Ok(Event::PlaybackRestart) => self.restarted = true,
                    Ok(Event::EndFile(_)) | Err(_) => self.restarted = false,
                    _ => {}
                }
            }
        }
        if !self.restarted {
            return false;
        }
        self.mpv.as_ref().is_some_and(|m| {
            m.get_property::<bool>("pause").ok() == Some(true)
                && m.get_property::<bool>("seeking").ok() == Some(false)
                && m.get_property::<bool>("paused-for-cache").ok() == Some(false)
                // A decoded still alone cannot sustain an intro landing.
                && (self.plan.start <= 0. || m.get_property::<f64>("demuxer-cache-duration")
                    .is_ok_and(|ahead| ahead.is_finite() && ahead >= 0.75))
                && m.get_property::<f64>("time-pos")
                    .is_ok_and(|pts| pts.is_finite() && (pts - self.plan.start).abs() < 0.25)
        })
    }
}

fn packet_reserve(ahead: i32) -> i32 {
    (ahead / 4).clamp(1, 8).min(ahead.saturating_sub(1))
}

impl PlayerService {
    pub fn prepare_zip_next(&self, stream: &Stream, url: &str, token: u64) {
        let Some(mut core) = self.core.try_lock() else {
            return;
        };
        if core.token != token || core.active_path.as_ref().and_then(|p| p.to_str()) != Some(url) {
            return;
        }
        // A busy listener is transient. Only cancel on a confirmed change.
        let Ok(plan) = stream.preparation(url) else {
            return;
        };
        if core.standby.as_ref().is_some_and(|s| {
            plan.as_ref()
                .is_none_or(|p| s.plan.generation != p.generation || s.plan.start != p.start)
        }) {
            core.retire_standby();
            if let (Some(mpv), Some((config, seconds))) = (&core.mpv, core.remote.zip_buffer) {
                configure_zip_buffer(mpv, config, seconds);
            }
        }
        if let Some(plan) = plan {
            core.standby.get_or_insert_with(|| Standby::new(plan));
        }
        #[cfg(test)]
        core.drive_standby();
    }
}

impl PlayerCore {
    // Open and Stop may run on workers. Only the render thread can release
    // the GL context, which must outlive the decoder's render callback.
    pub(super) fn retire_standby(&mut self) {
        if let Some(standby) = self.standby.take() {
            self.retired.push(standby);
        }
    }

    pub(super) fn drive_standby(&mut self) {
        self.retired.clear();
        let core = self;
        let Some(standby) = core.standby.as_ref() else {
            return;
        };
        if let Some(context) = standby.context {
            // Acknowledge the paused frame without drawing over the current
            // episode. libmpv retains it for the first render after the swap.
            unsafe {
                if mpv_sys::mpv_render_context_update(context.as_ptr()) != 0 {
                    let mut skip = 1_i32;
                    let mut params = [
                        mpv_sys::mpv_render_param {
                            type_: mpv_sys::mpv_render_param_type_MPV_RENDER_PARAM_SKIP_RENDERING,
                            data: std::ptr::from_mut(&mut skip).cast(),
                        },
                        mpv_sys::mpv_render_param {
                            type_: 0,
                            data: std::ptr::null_mut(),
                        },
                    ];
                    mpv_sys::mpv_render_context_render(context.as_ptr(), params.as_mut_ptr());
                }
            }
            return;
        }
        if standby.mpv.is_some() {
            return;
        }
        let Ok(mpv) = standby.initializing.try_recv() else {
            return;
        };
        let source = format!(
            "{}?prepare={}",
            standby.plan.path.display(),
            standby.plan.generation
        );
        let start = standby.plan.start;
        let config = *core.network_cache.read();
        let (_, ahead, _) = crate::remote_zip::ram_budget(config);
        if packet_reserve(ahead) == 0 {
            return;
        }
        let context = if cfg!(test) {
            None
        } else {
            let Ok(ctx) = PlayerCore::create_context(&mpv, core.repaint.as_deref()) else {
                return;
            };
            Some(ctx)
        };
        let monitor = mpv.create_client(None).ok();
        let _ = mpv.observe_property("time-pos", Format::Double, 1);
        let _ = mpv.observe_property("duration", Format::Double, 2);
        if let Some(prefs) = &core.video_preferences {
            prefs.apply(&mpv);
        }
        apply_track_preferences_to_mpv(
            &mpv,
            &core.preferred_audio_lang,
            &core.preferred_sub_lang,
            core.subtitles_enabled,
            &core.preferred_audio_device,
        );
        let _ = mpv.set_property("sub-auto", "no");
        if core.user_subs_off
            || !core.subtitles_enabled
            || core.preferred_sub_lang.eq_ignore_ascii_case("off")
        {
            let _ = mpv.set_property("sid", "no");
        } else if let Some(sid) = core.user_sub_track_id {
            let _ = mpv.set_property("sid", sid);
        }
        if let Some(aid) = core.user_audio_track_id {
            let _ = mpv.set_property("aid", aid);
        }
        // Divide the existing ZIP packet allocation while both demuxers live.
        let reserve = packet_reserve(ahead);
        if let Some(active) = core.mpv.as_ref() {
            let _ =
                active.set_property("demuxer-max-bytes", i64::from(ahead - reserve) * 1_048_576);
        }
        let _ = mpv.set_property("demuxer-max-bytes", i64::from(reserve) * 1_048_576);
        let _ = mpv.set_property("demuxer-donate-buffer", "no");
        let _ = mpv.set_property("demuxer-max-back-bytes", 0_i64);
        let _ = mpv.set_property("cache-secs", 2_f64);
        let _ = mpv.set_property("demuxer-readahead-secs", 2_f64);
        // libmpv uses the container index and decodes from the preceding
        // keyframe to this timestamp. No byte estimate is passed to it.
        if mpv.set_property("pause", true).is_ok()
            && mpv.set_property("hr-seek", "yes").is_ok()
            && mpv
                .set_property("start", start.to_string().as_str())
                .is_ok()
        {
            let _ = mpv.command("loadfile", &[&source, "replace"]);
        }
        let standby = core.standby.as_mut().unwrap();
        standby.monitor = monitor;
        standby.context = context;
        standby.mpv = Some(mpv);
    }
}

impl PlayerCore {
    pub(super) fn activate(&mut self, mut standby: Standby, path: &PathBuf, token: u64) -> bool {
        if standby.plan.path != *path || !standby.ready() || !standby.plan.promote() {
            self.retired.push(standby);
            return false;
        }
        let mpv = standby.mpv.as_ref().unwrap();
        if let Some(old) = self.mpv.as_ref() {
            for property in [
                "volume",
                "speed",
                "audio-delay",
                "sub-delay",
                "sub-pos",
                "sub-scale",
                "panscan",
                "video-zoom",
            ] {
                if let Ok(value) = old.get_property::<f64>(property) {
                    let _ = mpv.set_property(property, value);
                }
            }
            for property in [
                "sub-color",
                "sub-font",
                "sub-border-style",
                "sub-back-color",
                "sub-ass-override",
            ] {
                if let Ok(value) = old.get_property::<String>(property) {
                    let _ = mpv.set_property(property, value.as_str());
                }
            }
            for property in ["mute", "sub-bold", "keepaspect"] {
                if let Ok(value) = old.get_property::<bool>(property) {
                    let _ = mpv.set_property(property, value);
                }
            }
            // Carry the user's selected audio & subtitle tracks across episode transitions.
            if let Some(aid) = self
                .user_audio_track_id
                .or_else(|| old.get_property::<i64>("aid").ok())
            {
                let _ = mpv.set_property("aid", aid);
                self.user_audio_track_id = Some(aid);
            }
            if self.user_subs_off || !self.subtitles_enabled {
                let _ = mpv.set_property("sid", "no");
            } else if let Some(sid) = self
                .user_sub_track_id
                .or_else(|| old.get_property::<i64>("sid").ok())
            {
                let _ = mpv.set_property("sid", sid);
                self.user_sub_track_id = Some(sid);
            }
            let _ = old.set_property("pause", true);
        }
        // Restore normal streaming buffer limits and clear one-shot seek props before unpausing.
        let _ = mpv.set_property("start", "none");
        let _ = mpv.set_property("hr-seek", "no");
        configure_stream_buffer(mpv, *self.network_cache.read(), &mut self.remote, path);
        self.active_path = Some(path.clone());
        self.refresh_frame = true;
        self.skip = None;
        self.seek_guard.lock().take();
        let title = clean_remote_media_title(&display_name_from_url(&path.to_string_lossy()));
        let _ = mpv.set_property("pause", false);
        // Swap the active decoder and render context BEFORE publishing Playing so the
        // UI never renders a stale context or freezes on the previous episode/logo frame.
        std::mem::swap(&mut self.mpv, &mut standby.mpv);
        std::mem::swap(&mut self.render_context, &mut standby.context);
        publish_item(
            self.mpv.as_ref().unwrap(),
            &self.snapshot,
            &self.event_tx,
            PlaybackItem { token, path: path.clone(), title, resume_secs: standby.plan.start },
            &self.preferred_audio_device,
            PlaybackState::Playing,
        );
        // Wake the UI thread immediately so the first frame of the promoted episode paints.
        if let Some(repaint) = &self.repaint {
            let _ = repaint.try_send(());
        }
        self.retired.push(standby);
        true
    }
}

#[cfg(test)]
impl PlayerService {
    pub(crate) fn prepared_decoder(&self) -> Option<usize> {
        let mut core = self.core.lock();
        let s = core.standby.as_mut()?;
        s.ready()
            .then(|| s.mpv.as_ref().unwrap().ctx.as_ptr() as usize)
    }
    pub(crate) fn active_decoder(&self) -> usize {
        self.core.lock().mpv.as_ref().unwrap().ctx.as_ptr() as usize
    }
}
