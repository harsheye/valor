use egui::*;

pub enum Choice {
    Retry,
    Back,
}

pub fn explain(raw: &str) -> (&'static str, &'static str, &'static str) {
    let s = raw.to_ascii_lowercase();
    let has = |keys: &[&str]| keys.iter().any(|key| s.contains(key));
    if has(&["val-117"]) {
        ("VAL-117", "Couldn’t read the clipboard", "Copy the link as text and try again. Check clipboard access if this keeps happening.")
    } else if has(&["val-118"]) {
        ("VAL-118", "Invalid link or path", "Check the address or file path. Paste one complete link per line for a multipart ZIP.")
    } else if has(&["val-119"]) {
        ("VAL-119", "Unsupported link type", "Use an HTTP, HTTPS, RTSP or RTMP media link, a magnet or a ZIP link.")
    } else if has(&["val-122"]) {
        ("VAL-122", "The refreshed link doesn’t match",
         "Valor kept your cached data. Paste a fresh link to the same file to continue.")
    } else if has(&["val-121"]) {
        ("VAL-121", "The server couldn’t resume this download",
         "Valor stopped to avoid downloading the file again. Try another source. Retrying this link may transfer the file from the beginning.")
    } else if has(&["val-120"]) {
        ("VAL-120", "Clipboard is empty", "Copy a media link or ZIP link, then paste it again.")
    } else if has(&["val-116", "hotlink"]) {
        ("VAL-116", "External playback blocked",
         "The host restricts streaming in other apps. Open the file in your browser or use a link that allows direct playback.")
    } else if has(&["val-115", "http 429"]) {
        ("VAL-115", "Streaming limit reached",
         "The host limited requests or transfers. Wait for the limit to reset before retrying.")
    } else if has(&["val-114"]) {
        ("VAL-114", "This link opened a web page",
         "The host returned a page instead of media. Open it in your browser, sign in if needed, then paste a direct media link into Valor.")
    } else if has(&["val-113"]) {
        ("VAL-113", "Couldn’t resume this stream",
         "The server hasn’t supplied the saved section yet. Your position is saved. Retry to reconnect.")
    } else if has(&["render context", "render callback", "val-112"]) {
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
    dialog(ctx, raw, clipboard, true, false, None)
}

pub fn themed(ctx: &Context, raw: &str, netflix: bool) -> Option<Choice> {
    dialog(ctx, raw, false, true, netflix, None)
}

pub fn terminal(ctx: &Context, raw: &str, netflix: bool) -> Option<Choice> {
    dialog(ctx, raw, false, false, netflix, None)
}

pub fn browser_issue(
    ctx: &Context,
    raw: &str,
    netflix: bool,
    open: &mut dyn FnMut(),
) -> Option<Choice> {
    dialog(ctx, raw, false, false, netflix, Some(open))
}

pub fn vlc_confirm_quit(ctx: &Context, tk: crate::skins::vlc::tokens::VlcThemeTokens, width: f32) -> Option<bool> {
    let modal = Modal::new(Id::unique("vlc_confirm_quit"))
        .frame(Frame::new().fill(tk.bg_a3).corner_radius(6).inner_margin(16))
        .show(ctx, |ui| {
            ui.set_width(width);
            ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(vec2(20.,20.),Sense::hover());
                crate::skins::vlc::icons::draw_svg_icon(ui.painter(), r.center(), 20., tk.accent_main,"quit-two-tone");
                ui.label(RichText::new("Quit Valor?").size(16.).color(tk.fg_a1));
            });
            ui.add_space(8.);
            ui.label(RichText::new("Playback is still in progress. Quitting will stop playback and close Valor.").color(tk.fg_a2));
            ui.add_space(16.);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                for (quit,label) in [(true,"Quit Valor"),(false,"Keep playing")] {
                    if ui.add(vlc_button(tk,label,quit)).clicked() { return Some(quit); }
                }
                None
            }).inner
        });
    modal.inner.or_else(|| modal.should_close().then_some(false))
}

pub fn vlc_theme(ctx: &Context) -> Option<crate::skins::vlc::tokens::VlcThemeTokens> {
    ctx.data(|d| d.get_temp(Id::unique("vlc_dialog_theme"))).flatten()
}

pub fn vlc_button(tk: crate::skins::vlc::tokens::VlcThemeTokens, label: &str, primary: bool) -> Button<'static> {
    Button::new(RichText::new(label.to_owned()).size(14.).color(if primary {tk.bg_b2} else {tk.fg_2}))
        .fill(if primary {tk.accent_main} else {tk.bg_a1}).stroke(Stroke::NONE)
        .corner_radius(5).min_size(vec2(96.,34.))
}

fn dialog(ctx: &Context, raw: &str, clipboard: bool, retry: bool, netflix: bool, mut browser: Option<&mut dyn FnMut()>) -> Option<Choice> {
    dialog_with_recovery(ctx, raw, clipboard, retry, netflix, browser.take(), false)
}

pub(crate) fn avi_recovery(ctx: &Context, raw: &str) -> Option<Choice> {
    dialog_with_recovery(ctx, raw, false, true, false, None, true)
}

fn dialog_with_recovery(ctx: &Context, raw: &str, clipboard: bool, retry: bool, netflix: bool, mut browser: Option<&mut dyn FnMut()>, avi: bool) -> Option<Choice> {
    let (code, title, help) = explain(raw);
    let help = if avi { "Retry without the saved AVI index? Valor will leave the original file unchanged." } else { help };
    let mut choice = None;
    if netflix {
        return cinema_error(ctx, code, title, help, retry, browser);
    }
    if let Some(tk) = vlc_theme(ctx) {
        use crate::skins::vlc::{fonts, icons::draw_svg_icon};
        let modal = Modal::new(Id::unique("valor_playback_issue"))
            .frame(Frame::new().fill(tk.bg_a3).stroke(Stroke::new(1.,tk.divider_bright))
                .corner_radius(8).inner_margin(20))
            .show(ctx, |ui| {
                ui.set_width((ctx.content_rect().width()-72.).clamp(164.,400.));
                ui.spacing_mut().item_spacing = vec2(8., 12.);
                ui.horizontal(|ui| {
                    let (icon, _) = ui.allocate_exact_size(Vec2::splat(24.), Sense::hover());
                    draw_svg_icon(ui.painter(), icon.center(), 22., tk.accent_main, "info");
                    ui.add_sized([ui.available_width() - 36., 28.], Label::new(
                        RichText::new(title).font(fonts::inter_medium(16.)).color(tk.fg_1))
                        .wrap().halign(Align::Min));
                    let (rect, hit) = ui.allocate_exact_size(Vec2::splat(28.), Sense::click());
                    draw_svg_icon(ui.painter(), rect.center(), 18.,
                        if hit.hovered() || hit.has_focus() { tk.accent_main } else { tk.fg_a2 }, "close");
                    if hit.on_hover_text(crate::tr("Close")).clicked() { choice = Some(Choice::Back); }
                });
                ui.label(RichText::new(help).font(fonts::inter_regular(14.)).color(tk.fg_a1));
                ui.separator();
                ui.with_layout(Layout::right_to_left(Align::Center).with_main_wrap(true), |ui| {
                    let terminal = !retry && browser.is_none();
                    if let Some(open) = browser.as_mut() {
                        if ui.add(vlc_button(tk,"Open in browser",true)).clicked() {open();}
                    }
                    if retry && ui.add(vlc_button(tk,if clipboard {"Paste again"}else{"Retry"},true)).clicked() {choice=Some(Choice::Retry);}
                    if ui.add(vlc_button(tk,if clipboard {"Dismiss"}else{"Go back"},terminal)).clicked() {choice=Some(Choice::Back);}
                    ui.label(RichText::new(code).font(fonts::inter_regular(12.)).color(tk.fg_a3));
                });
            });
        return choice.or_else(||modal.should_close().then_some(Choice::Back));
    }
    let accent = Color32::from_rgb(250, 154, 82);
    let modal = Modal::new(Id::unique("valor_playback_issue"))
        .frame(
            Frame::new()
                .fill(Color32::from_rgb(24, 24, 30))
                .corner_radius(18)
                .stroke(Stroke::new(1., Color32::from_gray(62)))
                .inner_margin(22),
        )
        .show(ctx, |ui| {
            ui.set_width((ctx.content_rect().width() - 72.).clamp(160., 410.));
            ui.spacing_mut().item_spacing = vec2(10., 10.);
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(code).monospace().strong().color(accent));
                ui.label(
                    RichText::new(if clipboard { "Clipboard" } else { crate::tr("Playback") })
                        .color(Color32::LIGHT_GRAY),
                );
            });
            ui.label(
                RichText::new(title)
                    .strong()
                    .size(21.)
                    .color(Color32::WHITE),
            );
            ui.label(RichText::new(help).size(14.).color(Color32::from_gray(205)));
            ui.add_space(6.);
            ui.horizontal_wrapped(|ui| {
                if let Some(open) = browser.as_mut() {
                    if ui.add(Button::new(RichText::new("Open in browser").strong().color(Color32::BLACK))
                        .fill(accent).corner_radius(8).min_size(vec2(148., 34.))).clicked() {
                        open();
                    }
                }
                if retry
                    && ui
                        .add(
                            Button::new(
                                RichText::new(if clipboard { "Paste again" } else { "Retry" })
                                    .strong()
                                    .color(Color32::BLACK),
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
                    .add(
                        Button::new(if clipboard { "Dismiss" } else { crate::tr("Back") })
                            .min_size(vec2(84., 34.))
                            .corner_radius(8),
                    )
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

pub enum LeaveChoice {
    Stay,
    Leave,
}

pub fn confirm_sequential_leave(ctx: &Context, netflix: bool, quitting: bool) -> Option<LeaveChoice> {
    sequential_leave(ctx, netflix, false, quitting)
}

pub fn sequential_leave(ctx: &Context, netflix: bool, vlc: bool, quitting: bool) -> Option<LeaveChoice> {
    let title = "This link doesn’t support resume";
    let body = if quitting {
        "This URL streams sequentially and can’t pause or resume from the server. If you close Valor and reopen after the cache expires, it will download from the start again."
    } else {
        "This URL streams sequentially and can’t pause or resume from the server. If you leave and reopen after the cache expires, it will download from the start again."
    };
    let leave_label = if quitting { "Close anyway" } else { "Leave anyway" };
    let mut choice = None;
    if vlc {
        let pal = crate::skins::vlc::palette_from_ctx(ctx);
        let response = Modal::new(Id::unique("valor_sequential_leave_warn"))
            .frame(Frame::new().fill(pal.panel).stroke(Stroke::new(1., pal.border)).corner_radius(8).inner_margin(16))
            .show(ctx, |ui| {
                ui.set_width((ctx.content_rect().width() - 64.).clamp(160., 360.));
                ui.label(RichText::new(title).size(16.).strong().color(pal.text_primary));
                ui.add_space(8.);
                ui.label(RichText::new(body).size(13.).color(pal.text_secondary));
                ui.add_space(12.);
                ui.horizontal(|ui| {
                    if ui.add(Button::new(RichText::new("Stay").color(pal.on_accent)).fill(pal.accent))
                        .on_hover_cursor(CursorIcon::PointingHand).clicked() { choice = Some(LeaveChoice::Stay); }
                    if ui.button(leave_label).on_hover_cursor(CursorIcon::PointingHand).clicked() { choice = Some(LeaveChoice::Leave); }
                });
            });
        return choice.or_else(|| response.should_close().then_some(LeaveChoice::Stay));
    }
    let backdrop = if netflix { Color32::from_black_alpha(232) } else { Color32::from_black_alpha(180) };
    let frame = if netflix {
        Frame::NONE
    } else {
        Frame::new()
            .fill(Color32::from_rgb(24, 24, 30))
            .corner_radius(18)
            .stroke(Stroke::new(1., Color32::from_gray(62)))
            .inner_margin(24)
    };
    let modal = Modal::new(Id::unique("valor_sequential_leave_warn"))
        .backdrop_color(backdrop)
        .frame(frame)
        .show(ctx, |ui| {
            let width = (ctx.content_rect().width() - 48.).clamp(200., 460.);
            ui.set_width(width);
            ui.vertical_centered(|ui| {
                ui.spacing_mut().item_spacing = vec2(12., 12.);
                let (r, _) = ui.allocate_exact_size(Vec2::splat(46.), Sense::hover());
                let c = r.center();
                let accent = if netflix {
                    Color32::from_rgb(229, 9, 20)
                } else {
                    Color32::from_rgb(250, 154, 82)
                };
                ui.painter().circle_stroke(c, 20., Stroke::new(2.5, accent));
                ui.painter()
                    .line_segment([c - vec2(0., 9.), c + vec2(0., 2.)], Stroke::new(3., accent));
                ui.painter().circle_filled(c + vec2(0., 9.), 2., accent);
                ui.label(
                    RichText::new(title)
                        .size(26.)
                        .strong()
                        .color(Color32::WHITE),
                );
                ui.label(RichText::new(body).size(15.).color(Color32::from_gray(202)));
                ui.add_space(6.);
                let stay = Button::new(
                    RichText::new("Stay")
                        .strong()
                        .size(15.)
                        .color(Color32::BLACK),
                )
                .stroke(Stroke::NONE)
                .fill(Color32::WHITE)
                .corner_radius(20)
                .min_size(vec2(160., 40.));
                if ui
                    .add(stay)
                    .on_hover_cursor(CursorIcon::PointingHand)
                    .clicked()
                {
                    choice = Some(LeaveChoice::Stay);
                }
                let leave = Button::new(
                    RichText::new(leave_label)
                        .size(14.)
                        .color(Color32::from_gray(225)),
                )
                .frame(false)
                .min_size(vec2(130., 30.));
                if ui
                    .add(leave)
                    .on_hover_cursor(CursorIcon::PointingHand)
                    .clicked()
                {
                    choice = Some(LeaveChoice::Leave);
                }
            });
        });
    if modal.should_close() && choice.is_none() {
        choice = Some(LeaveChoice::Stay);
    }
    choice
}

fn cinema_error(ctx: &Context, code: &str, title: &str, help: &str, retry: bool, mut browser: Option<&mut dyn FnMut()>) -> Option<Choice> {
    let mut choice = None;
    let modal = Modal::new(Id::unique("cinema_playback_error"))
        .backdrop_color(Color32::from_black_alpha(238))
        .frame(Frame::NONE)
        .show(ctx, |ui| {
            let width = (ctx.content_rect().width() - 48.).clamp(180., 460.);
            ui.set_width(width);
            ui.vertical_centered(|ui| {
                ui.spacing_mut().item_spacing = vec2(10., 10.);
                let (r, _) = ui.allocate_exact_size(Vec2::splat(46.), Sense::hover());
                let c = r.center();
                let red = Color32::from_rgb(255, 48, 60);
                ui.painter().circle_stroke(c, 20., Stroke::new(2.5, red));
                ui.painter()
                    .line_segment([c - vec2(0., 9.), c + vec2(0., 2.)], Stroke::new(3., red));
                ui.painter().circle_filled(c + vec2(0., 9.), 2., red);
                ui.label(
                    RichText::new(title)
                        .size(26.)
                        .strong()
                        .color(Color32::WHITE),
                );
                let help = if code == "VAL-107" {
                    "The server didn’t respond in time. Check your connection and try again."
                } else {
                    help
                };
                ui.label(RichText::new(help).size(15.).color(Color32::from_gray(202)));
                ui.add_space(8.);
                let primary = Button::new(
                    RichText::new(if browser.is_some() { "Open in browser" } else if retry { "Try again" } else { "Go back" })
                        .strong()
                        .color(Color32::BLACK),
                )
                .stroke(Stroke::NONE)
                .fill(Color32::WHITE)
                .corner_radius(20)
                .min_size(vec2(148., 40.));
                if ui
                    .add(primary)
                    .on_hover_cursor(CursorIcon::PointingHand)
                    .clicked()
                {
                    if let Some(open) = browser.as_mut() {
                        open();
                    } else {
                        choice = Some(if retry { Choice::Retry } else { Choice::Back });
                    }
                }
                if (retry || browser.is_some())
                    && ui
                        .add(
                            Button::new(RichText::new("Go back").color(Color32::WHITE))
                                .frame(false)
                                .min_size(vec2(110., 30.)),
                        )
                        .clicked()
                {
                    choice = Some(Choice::Back);
                }
                ui.add_space(4.);
                ui.label(
                    RichText::new(format!("Error code {code}"))
                        .size(12.)
                        .color(Color32::from_gray(156)),
                );
            });
        });
    if modal.should_close() && choice.is_none() {
        choice = Some(Choice::Back);
    }
    choice
}

#[test]
fn sequential_leave_warning_shows_stay_and_leave_labels() {
    for quitting in [false, true] {
        let ctx = Context::default();
        let expected = if quitting { "Close anyway" } else { "Leave anyway" };
        for frame in 0..3 {
            let mut out = ctx.run_ui(RawInput::default(), |ui| {
                assert!(confirm_sequential_leave(ui.ctx(), true, quitting).is_none());
            });
            out.textures_delta.clear();
            let shown = |label: &str| {
                out.shapes
                    .iter()
                    .any(|s| matches!(&s.shape, Shape::Text(t) if t.galley.text() == label))
            };
            if shown("This link doesn’t support resume") {
                assert!(shown("Stay") && shown(expected));
                break;
            }
            if frame == 2 {
                panic!("missing sequential leave warning");
            }
        }
    }
}

#[test]
fn cinema_timeout_only_offers_retry_when_supported() {
    for retry in [true, false] {
        let ctx = Context::default();
        for frame in 0..3 {
            let mut out = ctx.run_ui(RawInput::default(), |ui| {
                dialog(ui.ctx(), "VAL-107", false, retry, true, None);
            });
            out.textures_delta.clear();
            let shown = |label: &str| {
                out.shapes
                    .iter()
                    .any(|s| matches!(&s.shape,Shape::Text(t) if t.galley.text()==label))
            };
            if shown("Connection timed out") {
                assert!(shown("Go back") && shown("Error code VAL-107"));
                assert_eq!(shown("Try again"), retry);
                break;
            }
            if frame == 2 {
                panic!("missing timeout message");
            }
        }
    }
}

#[test]
fn mpv_codes_have_actionable_messages() {
    assert_eq!(
        explain("Could not initialize video render context (mpv error -18)").0,
        "VAL-112"
    );
    assert_eq!(explain("Raw(-17)").0, "VAL-105");
    assert_eq!(explain("HTTP 403").0, "VAL-102");
    assert_eq!(explain("HTTP 429").0, "VAL-115");
    assert_eq!(explain("Raw(-15)").0, "VAL-109");
    assert!(!explain("Raw(-99)").2.contains("Raw"));
}

#[test]
fn browser_action_for_page_and_access_errors_in_both_layouts() {
    for cinema in [true, false] {
        for code in ["VAL-114", "VAL-102", "VAL-116"] {
            let ctx = Context::default();
            let mut labels = Vec::new();
            for _ in 0..3 {
                let mut out = ctx.run_ui(RawInput::default(), |ui| {
                    browser_issue(ui.ctx(), code, cinema, &mut || {
                        panic!("unexpected automatic launch")
                    });
                });
                out.textures_delta.clear();
                for shape in out.shapes {
                    if let Shape::Text(t) = shape.shape {
                        labels.push(t.galley.text().to_string());
                    }
                }
            }
            assert!(labels.iter().any(|s| s == "Open in browser"));
            assert!(labels.iter().any(|s| s == explain(code).1));
            assert!(labels
                .iter()
                .any(|s| s == if cinema { "Go back" } else { "Back" }));
        }
    }
}
