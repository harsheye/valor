use std::path::Path;
pub(super) type Result = std::result::Result<String, &'static str>;

pub(super) fn read() -> Result {
    let value = arboard::Clipboard::new()
        .and_then(|mut c| c.get_text())
        .map_err(|_| "VAL-106")?;
    if value.split_whitespace().count() > 1 {
        return stream_target(&value);
    }
    validate(value.trim().trim_matches('"'))
}

pub(super) fn browser_target(value: &str) -> bool {
    (value.starts_with("https://") || value.starts_with("http://"))
        && !value.contains(['\\', '"'])
        && validate(value).is_ok()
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
    pub(super) input: String,
    extra: Vec<String>,
    resume: bool,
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
    let links: Vec<_> = value.split_whitespace().collect();
    if links.len() > 1 {
        if links.len() > 16
            || !links.iter().all(|link| {
                let path = link
                    .split(['?', '#'])
                    .next()
                    .unwrap_or("")
                    .to_ascii_lowercase();
                (path.ends_with(".zip") || path.ends_with("onlinezipviewer.com/"))
                    && link.split_once("://").is_some_and(|(scheme, _)| {
                        matches!(scheme.to_ascii_lowercase().as_str(), "http" | "https")
                    })
            })
        {
            return Err("VAL-106");
        }
        return links
            .into_iter()
            .map(validate)
            .collect::<std::result::Result<Vec<_>, _>>()
            .map(|v| v.join("\n"));
    }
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
    pub(super) fn for_resume() -> Self {
        Self {
            resume: true,
            ..Default::default()
        }
    }
    pub(super) fn with_parts(input: &str) -> Self {
        let mut parts = input.split_whitespace();
        let mut extra: Vec<_> = parts.clone().skip(1).map(String::from).collect();
        extra.push(String::new());
        Self {
            input: parts.next().unwrap_or_default().into(),
            extra,
            ..Default::default()
        }
    }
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
                if self.resume {ui.label("The previous stream has closed. Paste fresh ZIP links to resume at your saved position.");}
                ui.horizontal_wrapped(|ui| {
                    let field = egui::ScrollArea::vertical()
                        .max_height(122.)
                        .max_width((width - 100.).max(150.))
                        .show(ui, |ui| {
                            ui.add(
                                TextEdit::multiline(&mut self.input)
                                    .desired_rows(3)
                                    .hint_text("Stream URL or ZIP links")
                                    .desired_width(if width > 340. {
                                        width - 120.
                                    } else {
                                        width - 30.
                                    })
                                    .margin(egui::Margin::symmetric(10, 9))
                                    .background_color(Color32::from_gray(12)),
                            )
                        })
                        .inner;
                    if !self.focused {
                        field.request_focus();
                        self.focused = true;
                    }
                    if field.changed() {
                        self.error = None;
                    }
                    let enter = field.has_focus()
                        && ui.input(|i| i.modifiers.command && i.key_pressed(Key::Enter));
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
                let mut remove = None;
                egui::ScrollArea::vertical()
                    .id_salt("more_zip_links")
                    .max_height(140.)
                    .show(ui, |ui| {
                        for (i, part) in self.extra.iter_mut().enumerate() {
                            ui.horizontal(|ui| {
                                ui.label(format!("Part {}", i + 2));
                                ui.add(
                                    TextEdit::singleline(part)
                                        .desired_width(width - 150.)
                                        .hint_text("Paste ZIP link"),
                                );
                                if ui.button("Remove").clicked() {
                                    remove = Some(i);
                                }
                            });
                        }
                    });
                if let Some(i) = remove {
                    self.extra.remove(i);
                }
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(
                            self.extra.len() < 15,
                            Button::new("+ Add part")
                                .corner_radius(12)
                                .min_size(vec2(104., 32.)),
                        )
                        .clicked()
                    {
                        self.extra.push(String::new());
                    }
                    ui.weak("Or paste multiple ZIP links, one per line.");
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
            let links = std::iter::once(&self.input)
                .chain(self.extra.iter())
                .map(|v| v.trim())
                .collect::<Vec<_>>()
                .join("\n");
            match stream_target(&links) {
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
    fn network_bar_keeps_long_zip_links_and_play_visible() {
        let ctx = egui::Context::default();
        let mut bar = StreamBar::default();
        let links = format!(
            "https://a/{}/part1.zip\nhttps://b/{}/part2.zip",
            "x".repeat(550),
            "y".repeat(550)
        );
        let mut visible = false;
        for frame in 0..5 {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(960., 600.),
                )),
                events: if frame == 2 {
                    vec![egui::Event::Paste(links.clone())]
                } else {
                    vec![]
                },
                ..Default::default()
            };
            let mut out = ctx.run_ui(input, |ui| {
                bar.show(ui.ctx());
            });
            out.textures_delta.clear();
            visible=out.shapes.iter().any(|shape|matches!(&shape.shape,egui::Shape::Text(t) if t.galley.text()=="Play" && t.pos.y<550. && t.pos.x<920.));
        }
        assert_eq!(bar.input, links);
        assert!(visible);
    }
    #[test]
    fn paired_zip_paste() {
        assert_eq!(
            pasted_link("https://a/one.zip?x=1\r\nhttps://b/two.ZIP").unwrap(),
            "https://a/one.zip?x=1\nhttps://b/two.ZIP"
        );
        assert!(stream_target("https://a/one.zip file:///two.zip").is_err());
        assert!(stream_target("https://a/one.zip https://b/two.zip https://c/three.zip").is_ok());
    }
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
        assert_eq!(
            pasted_link("  HTTPS://host/live.m3u8  ").unwrap(),
            "https://host/live.m3u8"
        );
        assert!(pasted_link("rtsp://host/live").is_ok());
        assert!(pasted_link("magnet:?xt=urn:btih:abc").is_ok());
        for value in [
            "hello",
            "file:///tmp/movie.mp4",
            "https://a\nhttps://b",
            "javascript:foo",
        ] {
            assert!(pasted_link(value).is_err());
        }
    }

    #[test]
    fn browser_only_opens_web_sources_without_embedded_credentials() {
        assert!(browser_target("https://gofile.io/d/example"));
        for url in [
            "file:///tmp/x",
            "javascript:alert(1)",
            "https://a@host/x",
            "https://a\nb",
            "https://a\\b",
        ] {
            assert!(!browser_target(url));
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
