use egui::*;

pub enum Choice {
    Retry,
    Back,
}

pub fn explain(raw: &str) -> (&'static str, &'static str, &'static str) {
    let s = raw.to_ascii_lowercase();
    let has = |keys: &[&str]| keys.iter().any(|key| s.contains(key));
    if has(&["render context", "render callback", "val-112"]) {
        ("VAL-112", "Video output couldn’t start",
         "Valor couldn’t initialize the graphics renderer. Return to the library and restart Valor. Changing stream quality won’t fix this error.")
    } else if has(&["401", "403", "val-102", "handshake", "unauthorized"]) {
        (
            "VAL-102",
            "Access denied",
            "Sign in to the media server or ask the sender for a fresh link.",
        )
    } else if has(&["404", "val-104", "not found", "couldn't find"]) {
        (
            "VAL-104",
            "Media unavailable",
            "Check that the file still exists or request a new link.",
        )
    } else if has(&[
        "raw(-17)",
        "raw(-18)",
        "val-105",
        "unknown format",
        "isn't supported",
        "unsupported",
    ]) {
        ("VAL-105","Unrecognized media","Use a direct video, audio or playlist link. A web page or sign-in screen cannot be played.")
    } else if has(&["val-106", "raw(-16)", "stream was empty"]) {
        (
            "VAL-106",
            "No media found",
            "Copy a direct media link or a path to an existing media file, then try again.",
        )
    } else if has(&["val-107", "timed out", "timeout"]) {
        (
            "VAL-107",
            "Connection timed out",
            "Check your connection and try again when the server is responding.",
        )
    } else if has(&["raw(-14)", "audio output"]) {
        (
            "VAL-108",
            "Audio output unavailable",
            "Connect an audio device or change your system output, then retry.",
        )
    } else if has(&["raw(-15)", "video output"]) {
        (
            "VAL-109",
            "Video output unavailable",
            "Try disabling hardware acceleration in playback settings.",
        )
    } else if has(&["val-110"]) {
        (
            "VAL-110",
            "Media check unavailable",
            "Restore FFprobe in the Valor tools folder and try again.",
        )
    } else if has(&[
        "val-101",
        "server is reachable",
        "network error",
        "unreachable",
        "connection refused",
        "offline",
        "resolve hostname",
    ]) {
        (
            "VAL-101",
            "Server unavailable",
            "Check the server address and your network connection, then retry.",
        )
    } else if has(&["raw(-13)", "loading_failed", "val-103", "failed to load"]) {
        (
            "VAL-103",
            "Couldn’t load media",
            "The server may still be preparing the stream. Wait a moment and retry.",
        )
    } else if has(&["raw(-2)", "not enough memory"]) {
        (
            "VAL-111",
            "Not enough memory",
            "Close some applications and try again.",
        )
    } else {
        (
            "VAL-100",
            "Playback interrupted",
            "Check the file or stream and try again. If this continues, try another quality.",
        )
    }
}

pub fn show(ctx: &Context, raw: &str, clipboard: bool) -> Option<Choice> {
    dialog(ctx, raw, clipboard, true, false)
}

pub fn themed(ctx: &Context, raw: &str, netflix: bool) -> Option<Choice> {
    dialog(ctx, raw, false, true, netflix)
}

pub fn terminal(ctx: &Context, raw: &str, netflix: bool) -> Option<Choice> {
    dialog(ctx, raw, false, false, netflix)
}

fn dialog(ctx: &Context, raw: &str, clipboard: bool, retry: bool, netflix: bool) -> Option<Choice> {
    let (code, title, help) = explain(raw);
    let mut choice = None;
    let accent = if netflix {
        Color32::from_rgb(229, 9, 20)
    } else {
        Color32::from_rgb(250, 154, 82)
    };
    let modal = Modal::new(Id::unique("valor_playback_issue"))
        .frame(
            Frame::new()
                .fill(if netflix {
                    Color32::from_rgb(25, 22, 25)
                } else {
                    Color32::from_rgb(24, 24, 30)
                })
                .corner_radius(18)
                .stroke(Stroke::new(1., Color32::from_gray(62)))
                .inner_margin(22),
        )
        .show(ctx, |ui| {
            ui.set_width((ctx.content_rect().width() - 72.).clamp(160., 410.));
            ui.spacing_mut().item_spacing = vec2(10., 10.);
            if netflix {
                ui.horizontal(|ui| {
                    Frame::new()
                        .fill(Color32::from_rgb(77, 19, 27))
                        .corner_radius(7)
                        .inner_margin(7)
                        .show(ui, |ui| {
                            ui.label(
                                RichText::new(code)
                                    .monospace()
                                    .color(Color32::from_rgb(255, 158, 163)),
                            );
                        });
                    ui.label(
                        RichText::new("Playback error")
                            .size(13.)
                            .color(Color32::LIGHT_GRAY),
                    );
                });
            } else {
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new(code).monospace().strong().color(accent));
                    ui.label(
                        RichText::new(if clipboard { "Clipboard" } else { "Playback" })
                            .color(Color32::LIGHT_GRAY),
                    );
                });
            }
            ui.label(
                RichText::new(title)
                    .strong()
                    .size(if netflix { 25. } else { 21. })
                    .color(Color32::WHITE),
            );
            ui.label(RichText::new(help).size(14.).color(Color32::from_gray(205)));
            ui.add_space(6.);
            ui.horizontal_wrapped(|ui| {
                if retry
                    && ui
                        .add(
                            Button::new(
                                RichText::new(if clipboard { "Paste again" } else { "Retry" })
                                    .strong()
                                    .color(if netflix {
                                        Color32::WHITE
                                    } else {
                                        Color32::BLACK
                                    }),
                            )
                            .fill(accent)
                            .corner_radius(8)
                            .min_size(vec2(108., 34.)),
                        )
                        .clicked()
                {
                    choice = Some(Choice::Retry);
                }
                if ui
                    .add(if netflix {
                        Button::new(RichText::new("Back").strong().color(Color32::WHITE))
                            .fill(if retry {
                                Color32::from_gray(54)
                            } else {
                                accent
                            })
                            .stroke(Stroke::NONE)
                            .min_size(vec2(106., 36.))
                            .corner_radius(10)
                    } else {
                        Button::new(if clipboard { "Dismiss" } else { "Back" })
                            .min_size(vec2(84., 34.))
                            .corner_radius(8)
                    })
                    .clicked()
                {
                    choice = Some(Choice::Back);
                }
            });
        });
    if modal.should_close() && choice.is_none() {
        choice = Some(Choice::Back);
    }
    choice
}

#[test]
fn mpv_codes_have_actionable_messages() {
    assert_eq!(
        explain("Could not initialize video render context (mpv error -18)").0,
        "VAL-112"
    );
    assert_eq!(explain("Raw(-17)").0, "VAL-105");
    assert_eq!(explain("HTTP 403").0, "VAL-102");
    assert_eq!(explain("Raw(-15)").0, "VAL-109");
    assert!(!explain("Raw(-99)").2.contains("Raw"));
}
