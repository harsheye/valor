//! mpv exposes only a diagonal sub-shadow-offset. For plain text, render
//! the timed cue through its libass overlay with independent x/y offsets.
use super::{Mpv, VideoPreferences};

const ID: &str = "7281";

pub(super) fn clear(mpv: &Mpv) {
    if let Err(error) = mpv.command("osd-overlay", &[ID, "none", ""]) {
        tracing::warn!(%error, "Cannot clear directional subtitle overlay");
    }
}

fn event(p: &VideoPreferences, text: &str, position: f64, size: f64) -> String {
    let s = p.style;
    let angle = f64::from(s.shadow_angle % 360).to_radians();
    let distance = f64::from(s.distance.min(2) + 1) * std::f64::consts::SQRT_2;
    let (x, y) = (angle.cos() * distance, angle.sin() * distance);
    let bgr = |[r,g,b]: [u8;3]| format!("{b:02X}{g:02X}{r:02X}");
    let rgb = u32::from_str_radix(p.color.trim_start_matches('#'), 16).unwrap_or(0xffffff).to_be_bytes();
    let color = bgr([rgb[1],rgb[2],rgb[3]]);
    let alpha = 255 - (u16::from(s.opacity.min(100)) * 255 + 50) / 100;
    let outline = [0., 1.65, 3.5][usize::from(s.outline.min(2))];
    let font = if p.font.len() <= 128 && p.font.chars().all(|c| c.is_alphanumeric() || " -_.".contains(c)) {
        p.font.as_str()
    } else { "sans-serif" };
    let size = size.clamp(1., 200.) * f64::from(p.scale.clamp(75,150)) / 100.;
    let align = if position < 30. { 8 } else if position < 70. { 5 } else { 2 };
    let top = (position * 7.2).clamp(22., 698.);
    // Prevent cue text from injecting ASS override blocks or extra events.
    let escaped = text.lines().map(|line| line.replace('\\', "\\\u{200b}").replace('{', "\\{"))
        .collect::<Vec<_>>().join("\\N");
    format!(r"{{\an{align}\pos(640,{top:.1})\fn{font}\fs{size:.1}\b{}\1c&H{color}&\1a&H{alpha:02X}&\3c&H{}&\4c&H{}&\4a&H00&\bord{outline}\xshad{x:.2}\yshad{y:.2}}}{escaped}",
        u8::from(s.bold), bgr(s.outline_rgb), bgr(s.shadow_rgb))
}

fn current(mpv: &Mpv, p: &VideoPreferences) -> Option<String> {
    if p.vlc.is_none() || !p.style.shadow || p.style.shadow_angle == 45 ||
        !p.style.strip_ass || p.backdrop != "transparent" ||
        !mpv.get_property::<bool>("sub-visibility").unwrap_or(false) { return None; }
    let text = mpv.get_property::<String>("sub-text").ok()?;
    if text.is_empty() || text.len() > 16384 { return None; }
    Some(event(p, &text, mpv.get_property("sub-pos").unwrap_or(100.),
        mpv.get_property("sub-font-size").unwrap_or(55.)))
}

fn present(mpv: &Mpv, data: &str) -> libmpv2::Result<()> {
    mpv.command("osd-overlay", &[ID, "ass-events", data, "1280", "720", "0"])?;
    for property in ["sub-color", "sub-outline-color", "sub-back-color"] {
        mpv.set_property(property, "#00000000")?;
    }
    Ok(())
}

pub(super) fn update(mpv: &Mpv, p: &VideoPreferences, previous: &mut Option<String>) {
    let next = current(mpv, p);
    if next == *previous { return; }
    if let Some(data) = &next {
        if let Err(error) = present(mpv, data) {
            tracing::warn!(%error, "Directional subtitle overlay failed, restoring native style");
            clear(mpv);
            p.apply_subtitle_style(mpv);
        }
    } else {
        clear(mpv);
        p.apply_subtitle_style(mpv);
    }
    *previous = next;
}

#[test]
fn vlc_directional_shadow_overlay() {
    let mut settings = valor_core::settings::Settings::default();
    settings.skin_id = "vlc".into();
    settings.subtitle_backdrop = "transparent".into();
    settings.vlc_sub_style.shadow = true;
    settings.vlc_sub_style.shadow_angle = 270;
    let mut p = VideoPreferences::from(&settings);
    let data = event(&p, "one\n{\\pos(0,0)}", 100., 55.);
    assert!(data.contains(r"\yshad-1.41"));
    assert!(!data.contains(r"{\pos(0,0)}"));
    assert!(!data.contains('\n'));
    p.style.shadow_angle = 180;
    assert!(event(&p, "two", 50., 55.).contains(r"\xshad-1.41"));
    let mpv = super::PlayerService::create_mpv().unwrap();
    p.apply_subtitle_style(&mpv);
    let original = mpv.get_property::<String>("sub-color").unwrap();
    present(&mpv, &data).unwrap();
    assert_ne!(mpv.get_property::<String>("sub-color").unwrap(), original);
    let mut previous = Some(data);
    update(&mpv, &p, &mut previous);
    assert!(previous.is_none());
    assert_eq!(mpv.get_property::<String>("sub-color").unwrap(), original);
}
