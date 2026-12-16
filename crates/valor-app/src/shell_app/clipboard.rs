use std::path::Path;
pub(super) type Result = std::result::Result<String, &'static str>;

pub(super) fn read() -> Result {
    let value = arboard::Clipboard::new()
        .and_then(|mut c| c.get_text())
        .map_err(|_| "VAL-106")?;
    validate(value.trim().trim_matches('"'))
}

fn validate(value: &str) -> Result {
    if value.is_empty() || value.len() > 16384 || value.chars().any(char::is_control) {
        return Err("VAL-106");
    }
    if value.starts_with("magnet:?") && value.contains("xt=urn:") {
        return Ok(value.into());
    }
    if !value.contains("://") {
        return Path::new(value)
            .is_file()
            .then(|| value.to_owned())
            .ok_or("VAL-106");
    }
    let (scheme, rest) = value.split_once("://").unwrap();
    let scheme = scheme.to_ascii_lowercase();
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    if !matches!(scheme.as_str(), "https" | "http")
        || authority.is_empty()
        || authority.contains('@')
        || authority.chars().any(char::is_whitespace)
    {
        return Err("VAL-106");
    }
    // Let the playback connection identify the media, including extensionless URLs.
    Ok(format!("{scheme}://{rest}"))
}

#[derive(Default)]
pub(super) struct StreamBar {
    input: String,
    focused: bool,
    error: Option<&'static str>,
}

pub(super) enum StreamAction {
    Keep,
    Close,
    Play(String),
}

pub(super) fn pasted_link(input: &str) -> Result {
    let value = input.trim().trim_matches('"');
    if value.starts_with("magnet:?") {
        validate(value)
    } else {
        stream_target(value)
    }
}

fn stream_target(input: &str) -> Result {
    let value = input.trim();
    let (scheme, rest) = value.split_once("://").ok_or("VAL-106")?;
    let scheme = scheme.to_ascii_lowercase();
    if value.len() > 16384
        || value.chars().any(char::is_control)
        || rest
            .split(['/', '?', '#'])
            .next()
            .unwrap_or_default()
            .trim()
            .is_empty()
    {
        return Err("VAL-106");
    }
    match scheme.as_str() {
        "http" | "https" => validate(value),
        // Live endpoints may only allow a single connection. Let the player open it.
        "rtsp" | "rtmp" if !rest.chars().any(char::is_whitespace) => {
            Ok(format!("{scheme}://{rest}"))
        }
        _ => Err("VAL-106"),
    }
}

impl StreamBar {
    pub(super) fn show(&mut self, ctx: &egui::Context) -> StreamAction {
        use egui::{
            vec2, Align2, Button, Color32, Frame, Id, Key, Modal, RichText, Stroke, TextEdit,
        };
        let id = Id::unique("network_stream_bar");
        let mut close = false;
        let mut submit = false;
        let modal = Modal::new(id)
            .area(Modal::default_area(id).anchor(Align2::CENTER_TOP, vec2(0., 52.)))
            .backdrop_color(Color32::from_black_alpha(110))
            .frame(
                Frame::new()
                    .fill(Color32::from_rgb(23, 22, 29))
                    .corner_radius(16)
                    .inner_margin(16)
                    .stroke(Stroke::new(1., Color32::from_gray(60))),
            )
            .show(ctx, |ui| {
                let width = (ctx.content_rect().width() - 60.).clamp(160., 680.);
                ui.set_width(width);
                ui.spacing_mut().item_spacing = vec2(8., 10.);
                ui.visuals_mut().override_text_color = Some(Color32::WHITE);
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Network stream").size(16.).strong());
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let (rect, response) =
                            ui.allocate_exact_size(vec2(36., 36.), egui::Sense::click());
                        let center = rect.center();
                        ui.painter().circle_filled(
                            center,
                            17.,
                            Color32::from_white_alpha(if response.hovered() { 46 } else { 22 }),
                        );
                        for y in [-6., 6.] {
                            ui.painter().line_segment(
                                [center + vec2(-6., -y), center + vec2(6., y)],
                                Stroke::new(1.9, Color32::WHITE),
                            );
                        }
                        close = response
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .on_hover_text("Close (Esc)")
                            .clicked();
                    });
                });
                ui.horizontal_wrapped(|ui| {
                    let field = ui.add(
                        TextEdit::singleline(&mut self.input)
                            .hint_text("https://, rtsp:// or rtmp://")
                            .desired_width(if width > 340. {
                                width - 120.
                            } else {
                                width - 30.
                            })
                            .margin(egui::Margin::symmetric(10, 9))
                            .background_color(Color32::from_gray(12)),
                    );
                    if !self.focused {
                        field.request_focus();
                        self.focused = true;
                    }
                    if field.changed() {
                        self.error = None;
                    }
                    let enter = field.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                    let enabled = !self.input.trim().is_empty();
                    let play = ui.add_enabled(
                        enabled,
                        Button::new(RichText::new("Play").strong().color(Color32::BLACK))
                            .fill(Color32::WHITE)
                            .corner_radius(9)
                            .min_size(vec2(78., 35.)),
                    );
                    submit = enabled && (play.clicked() || enter);
                });
                if let Some(code) = self.error {
                    let (_, title, help) = valor_ui::playback_dialog::explain(code);
                    let msg = if code == "VAL-106" {
                        "Enter a direct HTTP, HTTPS, RTSP or RTMP link.".to_owned()
                    } else {
                        format!("{title} · {help}")
                    };
                    ui.colored_label(Color32::from_rgb(255, 151, 141), msg);
                }
            });
        if close || modal.should_close() {
            return StreamAction::Close;
        }
        if submit {
            match stream_target(&self.input) {
                Ok(url) => return StreamAction::Play(url),
                Err(code) => {
                    self.error = Some(code);
                    self.focused = false;
                    ctx.request_repaint();
                }
            }
        }
        StreamAction::Keep
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn stream_bar_accepts_live_links_and_rejects_non_network_input() {
        assert_eq!(
            stream_target(" RTSP://host/live ").unwrap(),
            "rtsp://host/live"
        );
        assert!(stream_target("rtmp://host/live").is_ok());
        for value in [
            "rtsp:///live",
            "rtmp://",
            "file:///movie",
            "plain text",
            "magnet:?xt=urn:",
        ] {
            assert!(stream_target(value).is_err());
        }
    }
    #[test]
    fn pasted_links_only_accept_a_single_supported_source() {
        assert_eq!(pasted_link("  HTTPS://host/live.m3u8  ").unwrap(), "https://host/live.m3u8");
        assert!(pasted_link("rtsp://host/live").is_ok());
        assert!(pasted_link("magnet:?xt=urn:btih:abc").is_ok());
        for value in ["hello", "file:///tmp/movie.mp4", "https://a\nhttps://b", "javascript:foo"] {
            assert!(pasted_link(value).is_err());
        }
    }

    #[test]
    fn rejects_invalid_clipboard() {
        for input in [
            "",
            "hello",
            "https://",
            "file:///tmp/test",
            "https://host/\nabc",
            "ftp://host/file",
        ] {
            assert!(validate(input).is_err());
        }
    }
    #[test]
    fn accepts_download_urls_without_contacting_the_server() {
        let url = "https://example.invalid/api/file/id?download";
        assert_eq!(stream_target(url).unwrap(), url);
        assert!(stream_target("https://user@host/movie").is_err());
    }
}
