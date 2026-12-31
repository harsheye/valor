//! Scrollable player settings in controls.txt. Track selection lives in the short panels.
use super::*;
use components::{effects::*, DropdownItem};
use egui::vec2;
use tokens::VlcThemeTokens as Theme;
use valor_player::PlayerCommand as Cmd;

#[derive(Clone, Default)]
pub(super) struct Options {
    pub(super) essential: VideoEssentialState,
    pub(super) crop: VideoCropState,
    geometry: bool,
    colors: VideoColorsState,
    eq: AudioEqualizerState,
    compressor: AudioCompressorState,
    spatial: AudioSpatializerState,
    widener: AudioStereoWidenerState,
    preset: usize,
    two_pass: bool,
    pitch: Option<f64>,
    speed: Option<f64>,
    duration: f64,
    hdr: Option<usize>,
}

fn row(ui: &mut Ui, t: &Theme, name: &str, h: f32) -> Rect {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::hover());
    ui.painter().text(
        r.left_center() + vec2(4., 0.),
        Align2::LEFT_CENTER,
        name,
        fonts::inter_regular(14.),
        t.fg_a3,
    );
    r
}
fn right(ui: &mut Ui, r: Rect, name: &str, w: f32, h: f32) -> Ui {
    ui.new_child(
        egui::UiBuilder::new()
            .id_salt(name)
            .max_rect(Rect::from_min_size(
                r.right_center() - vec2(w, h / 2.),
                vec2(w, h),
            )),
    )
}
fn divider(ui: &Ui, t: &Theme) {
    let start = ui.next_widget_position();
    ui.painter().hline(
        start.x - 20. ..=start.x + ui.available_width() + 20.,
        start.y,
        Stroke::new(1., t.divider_dim),
    );
}
fn heading(ui: &mut Ui, t: &Theme, name: &str) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 39.), Sense::hover());
    if name != "Defaults" {
        ui.painter().hline(
            r.left() - 20. ..=r.right() + 20.,
            r.top(),
            Stroke::new(1., t.divider_dim),
        );
    }
    ui.painter().text(
        r.left_center() + vec2(4., 10.),
        Align2::LEFT_CENTER,
        name,
        fonts::inter_medium(16.),
        t.fg_a1,
    );
}
fn field(ui: &mut Ui, t: &Theme, name: &str, h: f32, initial: &str) -> Option<String> {
    let r = row(ui, t, name, h);
    let key = ui.scope_id().with(("edit", name));
    let mut text = ui
        .data(|d| d.get_temp::<String>(key))
        .unwrap_or_else(|| initial.into());
    let resp = components::text_input(
        &mut right(ui, r, name, 140., 36.),
        t,
        140.,
        36.,
        &mut text,
        "",
        true,
    );
    if name.ends_with("Color") {
        if let Ok(rgb) = u32::from_str_radix(text.trim_start_matches('#'), 16) {
            ui.painter().rect_filled(
                Rect::from_center_size(r.right_center() - vec2(18., 0.), vec2(22., 22.)),
                2,
                Color32::from_rgb((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8),
            );
        }
    }
    // has_focus reads the same egui context locked by data_mut.
    let focused = resp.has_focus();
    ui.data_mut(|d| {
        if focused { d.insert_temp(key, text.clone()); }
        else { d.remove::<String>(key); }
    });
    resp.changed().then_some(text)
}
fn toggle(ui: &mut Ui, t: &Theme, name: &str, h: f32, on: &mut bool) -> bool {
    let r = row(ui, t, name, h);
    components::toggle(&mut right(ui, r, name, 68., 32.), t, on).clicked()
}
fn choice(
    ui: &mut Ui,
    t: &Theme,
    name: &str,
    items: &[DropdownItem<'_>],
    index: usize,
) -> Option<usize> {
    let r = row(ui, t, name, 48.);
    let mut selected = index;
    let changed = components::dropdown(
        &mut right(ui, r, name, 220., 48.),
        t,
        ui.scope_id().with(name),
        220.,
        items,
        &mut selected,
        false,
        false,
    );
    ui.add_space(20.);
    changed.then_some(selected)
}
fn video(ui: &mut Ui, t: &Theme, c: &mut PlayerController<'_>, o: &mut Options) {
    let w = ui.available_width();
    heading(ui, t, "Defaults");
    ui.add_space(26.);
    row(ui, t, "Flip", 17.);
    ui.add_space(20.);
    let mut flip = if c.ui_state().view_hflip {
        1
    } else if c.ui_state().view_vflip {
        2
    } else {
        0
    };
    if components::values_segmented(ui, t, w, &["1", "2", "3"], &mut flip) {
        c.ui_state_mut().view_hflip = flip == 1;
        c.ui_state_mut().view_vflip = flip == 2;
        menus::view(c);
    }
    ui.add_space(21.);
    if let Some(deg) = field(
        ui,
        t,
        "Rotate",
        48.,
        &format!("{} deg", c.ui_state().view_rotate),
    )
    .and_then(|s| s.trim_end_matches(" deg").parse().ok())
    {
        c.ui_state_mut().view_rotate = deg;
        menus::view(c);
    }
    ui.add_space(20.);
    framing(ui, t, c, o);
}
fn framing(ui: &mut Ui, t: &Theme, c: &mut PlayerController<'_>, o: &mut Options) {
    let token = c.snapshot().token;
    let zoom = [1.0_f64, 1.25, 1.5, 2.].map(f64::log2);
    if let Some(i) = choice(
        ui,
        t,
        "Zoom",
        &["1:1 Original", "1.25× Zoom", "1.5× Zoom", "2× Zoom"].map(DropdownItem::text),
        zoom.iter()
            .position(|&z| z == c.ui_state().view_zoom)
            .unwrap_or(0),
    ) {
        c.ui_state_mut().view_zoom = zoom[i];
        menus::view(c);
    }
    if let Some(i) = choice(
        ui,
        t,
        "HDR",
        components::HDR_OPTIONS,
        o.hdr.unwrap_or(usize::from(!c.ui_state().hdr_tm_enabled)),
    ) {
        o.hdr = Some(i);
        if i < 2 {
            c.ui_state_mut().hdr_tm_enabled = i == 0;
            c.raw_command(Cmd::SetHdrToneMapping {
                token,
                enabled: i == 0,
                strength: c.ui_state().hdr_tm_strength,
            });
        }
    }
    choice(
        ui,
        t,
        "Resolution",
        &[DropdownItem::text("Best Available")],
        0,
    );
    let ratios = ["auto", "16:9", "4:3", "21:9", "1:1"];
    for name in ["Aspect Ratio", "Crop"] {
        let aspect = name == "Aspect Ratio";
        let current = if aspect {
            &c.ui_state().view_aspect
        } else {
            &c.ui_state().view_crop
        };
        if let Some(i) = choice(
            ui,
            t,
            name,
            &["Default", "16:9", "4:3", "21:9", "1:1"].map(DropdownItem::text),
            ratios.iter().position(|r| r == current).unwrap_or(0),
        ) {
            if aspect {
                c.ui_state_mut().view_aspect = ratios[i].into();
                menus::view(c);
            } else {
                c.ui_state_mut().view_crop = ratios[i].into();
                c.raw_command(Cmd::SetCrop {
                    token,
                    crop: ratios[i].into(),
                });
            }
        }
    }
    choice(ui, t, "Render", &[DropdownItem::text("Local")], 0);
    video_filters(ui, t, c, o);
}
fn video_filters(ui: &mut Ui, t: &Theme, c: &mut PlayerController<'_>, o: &mut Options) {
    let token = c.snapshot().token;
    let w = ui.available_width();
    heading(ui, t, "Filters");
    for (i, name) in [
        "Essential",
        "Crop",
        "Colors",
        "Geometry",
    ]
    .iter()
    .enumerate()
    {
        if i > 0 {
            divider(ui, t);
        }
        ui.add_space(10.);
        row(ui, t, name, 37.);
        ui.add_space(10.);
        let id = ui.scope_id().with(name);
        let mut fx = c.ui_state().video_effects.clone();
        let changed = match i {
            0 => {
                let a = &mut o.essential;
                let st = c.ui_state();
                a.hue = st.picture_hue.into();
                a.brightness = st.picture_lighting.into();
                a.contrast = st.picture_contrast.into();
                a.saturation = st.picture_vibrance.into();
                a.gamma = st.picture_shadows.into();
                a.sharpen_sigma = st.picture_sharpness as f64 / 50.;
                a.banding_radius = fx.deband_range.into();
                a.film_grain = fx.film_grain.into();
                if video_essential_section(ui, t, id, w, a) {
                    let st = c.ui_state_mut();
                    st.picture_enabled = true;
                    st.picture_hue = a.hue as i32;
                    st.picture_lighting = a.brightness as i32;
                    st.picture_contrast = a.contrast as i32;
                    st.picture_vibrance = a.saturation as i32;
                    st.picture_shadows = a.gamma as i32;
                    st.picture_sharpness = (a.sharpen_sigma * 50.) as i32;
                    fx.deband_range = a.banding_radius as f32;
                    fx.film_grain = a.film_grain as f32;
                    c.raw_command(c.ui_state().picture_controls_command(c.snapshot(), true));
                    true
                } else {
                    false
                }
            }
            1 => {
                let a = &mut o.crop;
                (a.top, a.bottom, a.left, a.right) =
                    (fx.crop_top, fx.crop_bottom, fx.crop_left, fx.crop_right);
                if video_crop_section(ui, t, id, w, a) {
                    fx.crop_top = a.top;
                    fx.crop_bottom = a.bottom;
                    fx.crop_left = a.left;
                    fx.crop_right = a.right;
                    true
                } else {
                    false
                }
            }
            2 => {
                let a = &mut o.colors;
                a.negate_colors = fx.negate_colors;
                a.posterize = fx.posterize;
                a.gradient_cartoon = fx.cartoon;
                a.sepia_intensity = fx.sepia_intensity.into();
                a.color_extraction = fx.color_extract;
                if video_colors_section(ui, t, id, w, a) {
                    fx.negate_colors = a.negate_colors;
                    fx.posterize = a.posterize;
                    fx.cartoon = a.gradient_cartoon;
                    fx.sepia_intensity = a.sepia_intensity as f32;
                    fx.color_extract = a.color_extraction;
                    true
                } else {
                    false
                }
            }
            _ => {
                expandable_section(ui, t, id, w, &mut o.geometry, |ui| {
                    let rotation = c.ui_state().view_rotate.rem_euclid(360) as usize / 90;
                    if let Some(idx) = choice(ui,t,"Rotate",&["0°","90°","180°","270°"].map(DropdownItem::text),rotation) {
                        c.ui_state_mut().view_rotate = idx as i64 * 90;
                        menus::view(c);
                    }
                    let mut zoom = 2_f64.powf(c.ui_state().view_zoom);
                    row(ui,t,&format!("Zoom  {zoom:.2}×"),37.);
                    if components::slider(ui,t,id.with("zoom"),w,&mut zoom,0.5..=2., 6) {
                        c.ui_state_mut().view_zoom = zoom.log2();
                        menus::view(c);
                    }
                });
                false
            }
        };
        let dragging = ui.ctx().input(|i| i.pointer.primary_down());
        let send_id = id.with("vlc_quick_vfx_last_send");
        let pending_id = id.with("vlc_quick_vfx_pending");
        if changed {
            c.ui_state_mut().video_effects = fx.clone();
            ui.ctx().data_mut(|d| d.insert_temp(pending_id, true));
        }
        if ui.ctx().data(|d| d.get_temp::<bool>(pending_id)).unwrap_or(false) {
            let now = ui.ctx().input(|i| i.time);
            let last = ui.ctx().data(|d| d.get_temp::<f64>(send_id)).unwrap_or(-1.0);
            if !dragging || now - last >= 0.12 {
                ui.ctx().data_mut(|d| {
                    d.insert_temp(send_id, now);
                    d.insert_temp(pending_id, false);
                });
                c.raw_command(Cmd::SetVideoEffects { token, effects: fx });
            } else {
                ui.ctx().request_repaint_after(std::time::Duration::from_millis(120));
            }
        }
        ui.add_space(20.);
    }
}
fn defaults(ui: &mut Ui, t: &Theme, c: &mut PlayerController<'_>, audio: bool) {
    heading(ui, t, "Defaults");
    ui.add_space(10.);
    let kind = if audio { "audio" } else { "sub" };
    let tracks: Vec<_> = c
        .snapshot()
        .tracks
        .iter()
        .filter(|x| x.kind == kind)
        .cloned()
        .collect();
    for language in [false, true] {
        let label = match (audio, language) {
            (true, false) => "Audio Track",
            (true, true) => "Audio Language",
            (false, false) => "Subtitle Track",
            _ => "Subtitle Language",
        };
        let initial = tracks
            .iter()
            .find(|x| x.selected)
            .map(|x| {
                if language {
                    x.language.clone().or(x.title.clone()).unwrap_or_default()
                } else {
                    x.id.to_string()
                }
            })
            .unwrap_or_default();
        if let Some(value) = field(ui, t, label, 48., &initial) {
            if let Some(x) = tracks.iter().find(|x| {
                if language {
                    x.language
                        .as_ref()
                        .or(x.title.as_ref())
                        .is_some_and(|v| v.eq_ignore_ascii_case(&value))
                } else {
                    x.id.to_string() == value
                }
            }) {
                if audio {
                    c.set_audio(x.id)
                } else {
                    c.set_subtitle(Some(x.id))
                }
            }
        }
        ui.add_space(if language { 10. } else { 5. });
    }
}
fn sync(ui: &mut Ui, t: &Theme, c: &mut PlayerController<'_>, audio: bool) {
    heading(ui, t, "Synchronization");
    ui.add_space(10.);
    let name = if audio {
        "Audio Track Delay"
    } else {
        "Subtitle Track Delay"
    };
    let mut secs = if audio {
        c.ui_state().audio_delay_secs
    } else {
        c.ui_state().sub_delay_secs
    };
    let edit = field(ui, t, name, 56., &format!("{secs:.3} s"))
        .and_then(|s| s.trim_end_matches(" s").parse::<f64>().ok())
        .filter(|s| s.is_finite());
    ui.add_space(5.);
    let labels = ["-10 s", "0 s", "+10 s"];
    let moved = components::slider_with_ticks_and_labels(
        ui,
        t,
        ui.scope_id().with(name),
        ui.available_width(),
        &mut secs,
        -10. ..=10.,
        10,
        &labels,
    );
    if moved || edit.is_some() {
        secs = edit.unwrap_or(secs).clamp(-10., 10.);
        let key = ui.scope_id().with(("edit", name));
        if moved {
            ui.data_mut(|d| d.remove::<String>(key));
        }
        let token = c.snapshot().token;
        if audio {
            c.ui_state_mut().audio_delay_secs = secs;
            c.raw_command(Cmd::SetAudioDelay { token, secs });
        } else {
            c.ui_state_mut().sub_delay_secs = secs;
            c.raw_command(Cmd::SetSubDelay { token, secs });
        }
    }
    ui.add_space(if audio { 27. } else { 7. });
}
fn audio(ui: &mut Ui, t: &Theme, c: &mut PlayerController<'_>, o: &mut Options) {
    let w = ui.available_width();
    let id = ui.scope_id();
    let token = c.snapshot().token;
    defaults(ui, t, c, true);
    let r = row(ui, t, "Stereo Mode", 52.);
    let test = components::button(
        &mut right(ui, r, "test", 68., 32.),
        t,
        68.,
        None,
        "Test",
        false,
    )
    .clicked();
    ui.add_space(10.);
    let modes = ["auto", "stereo", "mono"];
    let mut mode = modes
        .iter()
        .position(|x| *x == c.ui_state().audio_downmix)
        .unwrap_or(0);
    if components::dropdown(
        ui,
        t,
        id.with("stereo"),
        w,
        &["Auto", "Stereo", "Mono"].map(DropdownItem::text),
        &mut mode,
        false,
        false,
    ) || test
    {
        c.ui_state_mut().audio_downmix = modes[mode].into();
        c.raw_command(Cmd::SetAudioDownmix {
            token,
            mode: modes[mode].into(),
        });
    }
    ui.add_space(20.);
    sync(ui, t, c, true);
    audio_filters(ui, t, c, o);
}
fn audio_filters(ui: &mut Ui, t: &Theme, c: &mut PlayerController<'_>, o: &mut Options) {
    let w = ui.available_width();
    let id = ui.scope_id();
    let token = c.snapshot().token;
    heading(ui, t, "Filters");
    ui.add_space(10.);
    o.preset = components::EQ_PRESETS.iter().position(|item|
        item.label.replace("base", "bass") == c.ui_state().eq_preset
    ).unwrap_or(0);
    row(ui, t, "Equalizer", 37.);
    ui.add_space(10.);
    if components::dropdown(
        ui,
        t,
        id.with("presets"),
        w,
        components::EQ_PRESETS,
        &mut o.preset,
        false,
        true,
    ) {
        let name = components::EQ_PRESETS[o.preset]
            .label
            .replace("base", "bass");
        if let Some((_, bands)) = panels::EQ_PRESETS.iter().find(|(n, _)| *n == name) {
            c.ui_state_mut().eq_preset = name;
            c.ui_state_mut().eq_bands = *bands;
            c.raw_command(Cmd::SetEqualizer {
                token,
                bands_db: *bands,
            });
        }
    }
    ui.add_space(10.);
    let mut fx = c.ui_state().audio_effects.clone();
    o.eq.bands = c.ui_state().eq_bands.map(f64::from);
    o.eq.preamp = fx.preamp_db.into();
    let mut changed = audio_equalizer_section(ui, t, id.with("eq"), w, &mut o.eq);
    if changed {
        fx.preamp_db = o.eq.preamp as f32;
        let bands_db = o.eq.bands.map(|v| v as f32);
        c.ui_state_mut().eq_bands = bands_db;
        c.ui_state_mut().eq_preset = "Custom".into();
        c.raw_command(Cmd::SetEqualizer { token, bands_db });
    }
    ui.add_space(10.);
    toggle(ui, t, "2 Pass", 48., &mut o.two_pass);
    ui.add_space(20.);
    for (i, (label, on)) in [
        ("Compressor", &mut fx.compressor_enabled),
        ("Spatializer", &mut fx.spatializer_enabled),
        ("Stereo Widener", &mut fx.widener_enabled),
    ]
    .into_iter()
    .enumerate()
    {
        divider(ui, t);
        ui.add_space(10.);
        changed |= toggle(ui, t, label, 37., on);
        ui.add_space(10.);
        match i {
            0 => {
                let a = &mut o.compressor;
                a.attack = fx.compressor_attack_ms.into();
                a.release = fx.compressor_release_ms.into();
                a.threshold = fx.compressor_threshold_db.into();
                a.ratio = fx.compressor_ratio.into();
                a.knee_radius = fx.compressor_knee_db.into();
                a.makeup_gain = fx.compressor_makeup_db.into();
                if audio_compressor_section(ui, t, id.with(label), w, a) {
                    fx.compressor_attack_ms = a.attack as f32;
                    fx.compressor_release_ms = a.release as f32;
                    fx.compressor_threshold_db = a.threshold as f32;
                    fx.compressor_ratio = a.ratio as f32;
                    fx.compressor_knee_db = a.knee_radius as f32;
                    fx.compressor_makeup_db = a.makeup_gain as f32;
                    changed = true;
                }
            }
            1 => {
                let a = &mut o.spatial;
                a.size = fx.spatializer_size.into();
                a.width = fx.spatializer_width.into();
                a.wet = fx.spatializer_wet.into();
                a.dry = fx.spatializer_dry.into();
                a.damp = fx.spatializer_damp.into();
                if audio_spatializer_section(ui, t, id.with(label), w, a) {
                    fx.spatializer_size = a.size as f32;
                    fx.spatializer_width = a.width as f32;
                    fx.spatializer_wet = a.wet as f32;
                    fx.spatializer_dry = a.dry as f32;
                    fx.spatializer_damp = a.damp as f32;
                    changed = true;
                }
            }
            _ => {
                let a = &mut o.widener;
                a.delay_time = fx.widener_delay_ms.into();
                a.feedback_gain = fx.widener_feedback.into();
                a.crossfeed = fx.widener_crossfeed.into();
                a.dry_mix = fx.widener_drymix.into();
                if audio_stereo_widener_section(ui, t, id.with(label), w, a) {
                    fx.widener_delay_ms = a.delay_time as f32;
                    fx.widener_feedback = a.feedback_gain as f32;
                    fx.widener_crossfeed = a.crossfeed as f32;
                    fx.widener_drymix = a.dry_mix as f32;
                    changed = true;
                }
            }
        }
        ui.add_space(20.);
    }
    let dragging = ui.ctx().input(|i| i.pointer.primary_down());
    let send_id = id.with("vlc_quick_afx_last_send");
    let pending_id = id.with("vlc_quick_afx_pending");
    if changed {
        c.ui_state_mut().audio_effects = fx.clone();
        ui.ctx().data_mut(|d| d.insert_temp(pending_id, true));
    }
    if ui.ctx().data(|d| d.get_temp::<bool>(pending_id)).unwrap_or(false) {
        let now = ui.ctx().input(|i| i.time);
        let last = ui.ctx().data(|d| d.get_temp::<f64>(send_id)).unwrap_or(-1.0);
        if !dragging || now - last >= 0.12 {
            ui.ctx().data_mut(|d| {
                d.insert_temp(send_id, now);
                d.insert_temp(pending_id, false);
            });
            c.raw_command(Cmd::SetAudioEffects { token, effects: fx });
        } else {
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(120));
        }
    }
    let pitch = o.pitch.get_or_insert(4.);
    let r = row(ui, t, "Adjust Pitch", 37.);
    ui.painter().text(
        r.right_center() - vec2(4., 0.),
        Align2::RIGHT_CENTER,
        format!("{pitch:.1} semitones"),
        fonts::inter_regular(14.),
        t.fg_a3,
    );
    components::slider(ui, t, id.with("pitch"), w, pitch, -12. ..=12., 24);
}
fn subtitles(ui: &mut Ui, t: &Theme, c: &mut PlayerController<'_>, o: &mut Options) {
    defaults(ui, t, c, false);
    sync(ui, t, c, false);
    let w = ui.available_width();
    let id = ui.scope_id();
    for (name, value, unit) in [
        ("Subtitle Speed", o.speed.get_or_insert(1.), " fps"),
        ("Subtitle Duration Factor", &mut o.duration, ""),
    ] {
        if let Some(v) = field(ui, t, name, 56., &format!("{value:.3}{unit}"))
            .and_then(|v| v.trim_end_matches(unit).parse::<f64>().ok())
            .filter(|v| v.is_finite())
        {
            *value = v;
        }
        ui.add_space(5.);
        if components::slider(ui, t, id.with(name), w, value, 0. ..=4., 10) {
            ui.data_mut(|d| d.remove::<String>(id.with(("edit", name))));
        }
        ui.add_space(5.);
    }
    ui.add_space(15.);
    let mut prefs = c.ui_state().vlc_preferences.clone();
    appearance(ui, t, &mut prefs);
    save_preferences(c, prefs);
}

fn select(ui: &mut Ui, t: &Theme, name: &str, current: &mut String, values: &[&str]) {
    let items: Vec<_> = values.iter().copied().map(DropdownItem::text).collect();
    let idx = values.iter().position(|v| v.eq_ignore_ascii_case(current)).unwrap_or(0);
    if let Some(i) = choice(ui, t, name, &items, idx) {
        *current = values[i].into();
    }
}

fn appearance(ui: &mut Ui, t: &Theme, p: &mut data::Preferences) {
    heading(ui, t, "Appearance");
    select(ui, t, "Font", &mut p.sub_font, &["Inter", "Outfit", "Mono", "Segoe UI"]);
    let mut scale = f64::from(p.sub_scale);
    row(ui, t, &format!("Font size  {}%", p.sub_scale), 37.);
    if components::slider(ui, t, ui.scope_id().with("scale"), ui.available_width(), &mut scale, 75. ..=150., 15) {
        p.sub_scale = scale.round() as u8;
    }
    if let Some(color) = field(ui, t, "Text Color", 48., &p.sub_color) {
        if color.len() == 7 && color.starts_with('#') && color[1..].bytes().all(|b| b.is_ascii_hexdigit()) {
            p.sub_color = color;
        }
    }
    select(ui, t, "Backdrop", &mut p.sub_backdrop, &["semi", "transparent", "opaque"]);
}

fn save_preferences(c: &mut PlayerController<'_>, prefs: data::Preferences) {
    if prefs != c.ui_state().vlc_preferences {
        c.ui_state_mut().vlc_preferences = prefs.clone();
        c.action_mut().vlc_settings = Some(prefs);
    }
}

pub(super) fn advanced(ui: &mut Ui, t: &Theme, c: &mut PlayerController<'_>, tab: u8, o: &mut Options) {
    ui.spacing_mut().item_spacing.y = 0.;
    let mut p = c.ui_state().vlc_preferences.clone();
    match tab {
        0 => {
            heading(ui, t, "Startup");
            toggle(ui, t, "Save playback progress", 48., &mut p.progress);
            toggle(ui, t, "Autoplay", 48., &mut p.autoplay);
            heading(ui, t, "Order and skipping");
            toggle(ui, t, "Skip intro", 48., &mut p.intro);
            toggle(ui, t, "Skip outro", 48., &mut p.outro);
            let mut shuffle = c.snapshot().shuffle;
            if toggle(ui, t, "Shuffle", 48., &mut shuffle) { menus::shuffle(c); }
            if components::button(ui, t, ui.available_width(), None, &format!("Repeat · {:?}", c.snapshot().repeat), false).clicked() { menus::repeat(c); }
            heading(ui, t, "Seeking");
            toggle(ui, t, "Timeline previews", 48., &mut p.preview);
        }
        1 => {
            heading(ui, t, "Picture");
            select(ui, t, "Tone mapping", &mut p.tone_mapping, &["auto", "clip", "hable", "mobius", "bt.2446a"]);
            if components::button(ui, t, ui.available_width(), None, "Take snapshot", false).clicked() {
                c.action_mut().vlc_snapshot = true;
            }
            heading(ui, t, "Framing");
            framing(ui, t, c, o);
            video_filters(ui, t, c, o);
        }
        2 | 3 => {
            let audio = tab == 2;
            heading(ui, t, "Tracks and languages");
            let lang = if audio { &mut p.language } else { &mut p.sub_language };
            if let Some(value) = field(ui, t, "Preferred language", 48., lang) {
                if value.len() <= 32 && value.chars().all(|ch| ch.is_alphanumeric() || "-_ ,".contains(ch)) {
                    *lang = value;
                }
            }
            if audio {
                row(ui, t, &format!("Volume  {:.0}%", c.volume), 37.);
                let mut volume = c.volume;
                let limit = f64::from(c.ui_state().vlc_preferences.volume_limit);
                if components::slider(ui, t, ui.scope_id().with("volume"), ui.available_width(), &mut volume, 0. ..=limit, 10) {
                    c.set_volume(volume.round());
                }
                self::audio(ui, t, c, o);
            } else {
                toggle(ui, t, "Auto-download subtitles", 48., &mut p.subtitles);
                if components::button(ui, t, ui.available_width(), None, "Add subtitle file", false).clicked() {
                    c.action_mut().choose_subtitle = true;
                }
                defaults(ui, t, c, false);
                sync(ui, t, c, false);
                appearance(ui, t, &mut p);
            }
        }
        _ => return,
    }
    save_preferences(c, p);
}

pub(super) fn show(ui: &mut Ui, t: &Theme, c: &mut PlayerController<'_>, tab: u8, o: &mut Options) {
    ui.spacing_mut().item_spacing.y = 0.;
    match tab {
        1 => video(ui, t, c, o),
        2 => audio(ui, t, c, o),
        _ => subtitles(ui, t, c, o),
    }
}
