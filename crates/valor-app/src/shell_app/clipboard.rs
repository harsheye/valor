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
    if value.to_ascii_lowercase().starts_with("magnet:?") && value.to_ascii_lowercase().contains("xt=urn:") {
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
    if value.to_ascii_lowercase().starts_with("magnet:?") {
        validate(value)
    } else if value.to_ascii_lowercase().ends_with(".torrent")
        && !value.contains("://")
        && Path::new(value).is_file()
    {
        Ok(value.to_owned())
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
            vec2, Align, Align2, Button, Color32, CornerRadius, Frame, Id, Key, Layout, Margin,
            Modal, RichText, Stroke, TextEdit,
        };
        let id = Id::unique("network_stream_bar");
        let mut close = false;
        let mut submit = false;
        let accent = Color32::from_rgb(229, 9, 20);
        let panel_bg = Color32::from_rgb(20, 20, 20);
        let surface = Color32::from_rgb(12, 12, 12);
        let border = Color32::from_rgb(48, 48, 48);
        let muted = Color32::from_rgb(168, 168, 168);
        let modal = Modal::new(id)
            .area(Modal::default_area(id).anchor(Align2::CENTER_TOP, vec2(0., 56.)))
            .backdrop_color(Color32::from_black_alpha(170))
            .frame(
                Frame::new()
                    .fill(panel_bg)
                    .corner_radius(CornerRadius::same(4))
                    .inner_margin(Margin::same(24))
                    .stroke(Stroke::new(1., border)),
            )
            .show(ctx, |ui| {
                let width = (ctx.content_rect().width() - 72.).clamp(280., 660.);
                ui.set_width(width);
                ui.spacing_mut().item_spacing = vec2(8., 10.);
                ui.visuals_mut().override_text_color = Some(Color32::WHITE);

                // Header
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 4.;
                        ui.label(
                            RichText::new("NETWORK STREAM")
                                .size(11.)
                                .strong()
                                .color(accent),
                        );
                        ui.label(RichText::new("Open stream, torrent, or ZIP archive").size(22.).strong().color(Color32::WHITE));
                    });
                    ui.with_layout(Layout::right_to_left(Align::TOP), |ui| {
                        let (rect, response) =
                            ui.allocate_exact_size(vec2(32., 32.), egui::Sense::click());
                        let center = rect.center();
                        if response.hovered() {
                            ui.painter().rect_filled(rect, 4.0, Color32::from_rgb(44, 44, 44));
                        }
                        for y in [-5.5, 5.5] {
                            ui.painter().line_segment(
                                [center + vec2(-5.5, -y), center + vec2(5.5, y)],
                                Stroke::new(1.8, if response.hovered() { Color32::WHITE } else { muted }),
                            );
                        }
                        close = response
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .on_hover_text("Close (Esc)")
                            .clicked();
                    });
                });

                ui.label(
                    RichText::new(if self.resume {
                        "The previous stream has closed. Paste fresh ZIP links to resume at your saved position."
                    } else {
                        "Paste a direct video, HLS/DASH, RTSP/RTMP, magnet, .torrent, or multi-part ZIP URL."
                    })
                    .size(13.)
                    .color(muted),
                );
                ui.add_space(6.);

                // Primary link box: compact single-line summary card with strict
                // non-overlapping left/right columns when a long valid URL is loaded.
                let first_line = self.input.lines().map(str::trim).find(|l| !l.is_empty());
                let raw_edit_id = Id::unique("network_stream_raw_edit");
                let mut raw_edit = ctx.data(|d| d.get_temp::<bool>(raw_edit_id)).unwrap_or(false);
                let show_card = !raw_edit
                    && first_line.is_some_and(|l| l.len() > 80 && valor_ui::media_stats::inspect_url(l).is_remote);
                let mut field_focused = false;
                let mut field_enter = false;
                if show_card {
                    let meta = valor_ui::media_stats::inspect_url(first_line.unwrap());
                    let count = self.input.lines().filter(|l| !l.trim().is_empty()).count();
                    let display_name = if !meta.filename.is_empty() {
                        meta.filename.clone()
                    } else {
                        meta.host.clone()
                    };
                    Frame::new()
                        .fill(surface)
                        .corner_radius(CornerRadius::same(4))
                        .stroke(Stroke::new(1., border))
                        .inner_margin(Margin::symmetric(14, 12))
                        .show(ui, |ui| {
                            let inner_w = (width - 28.).max(160.);
                            let right_w = 122.;
                            let left_w = (inner_w - right_w - 14.).max(80.);
                            let row_h = 46.;
                            let (card_rect, _) = ui.allocate_exact_size(vec2(inner_w, row_h), egui::Sense::hover());
                            let left_rect = egui::Rect::from_min_size(card_rect.min, vec2(left_w, row_h));
                            let right_rect = egui::Rect::from_min_size(
                                egui::pos2(card_rect.right() - right_w, card_rect.top()),
                                vec2(right_w, row_h),
                            );
                            // Left column (clipped strictly so long filenames can never overlap buttons)
                            let mut left_ui = ui.new_child(egui::UiBuilder::new().max_rect(left_rect));
                            left_ui.set_clip_rect(left_rect);
                            left_ui.spacing_mut().item_spacing.y = 6.;
                            let title_font = egui::FontId::proportional(14.0);
                            let short_name = valor_ui::ui_helpers::truncate_text_exact(
                                left_ui.painter(),
                                &display_name,
                                title_font.clone(),
                                left_w,
                            );
                            left_ui.label(RichText::new(short_name).font(title_font).strong().color(Color32::WHITE));
                            let mut parts = vec![meta.link_kind.clone(), meta.host.clone()];
                            if meta.is_tokenized {
                                parts.push("Tokenized".into());
                            }
                            if let Some((lbl, _)) = meta.expiry_label(chrono::Utc::now().timestamp()) {
                                parts.push(lbl);
                            }
                            if count > 1 {
                                parts.push(format!("{count} links"));
                            }
                            let meta_font = egui::FontId::proportional(12.0);
                            let short_meta = valor_ui::ui_helpers::truncate_text_exact(
                                left_ui.painter(),
                                &parts.join("  ·  "),
                                meta_font.clone(),
                                left_w,
                            );
                            left_ui.label(
                                RichText::new(short_meta)
                                    .font(meta_font)
                                    .color(if meta.is_tokenized { Color32::from_rgb(235, 190, 110) } else { muted }),
                            );
                            // Right column: aligned Edit / Clear buttons
                            let mut right_ui = ui.new_child(
                                egui::UiBuilder::new()
                                    .max_rect(right_rect)
                                    .layout(Layout::right_to_left(Align::Center)),
                            );
                            right_ui.spacing_mut().item_spacing.x = 6.;
                            if right_ui
                                .add(
                                    Button::new(RichText::new("Clear").size(12.5).color(Color32::from_rgb(220, 220, 220)))
                                        .fill(Color32::from_rgb(40, 40, 40))
                                        .stroke(Stroke::NONE)
                                        .corner_radius(CornerRadius::same(4))
                                        .min_size(vec2(58., 32.)),
                                )
                                .on_hover_cursor(egui::CursorIcon::PointingHand)
                                .clicked()
                            {
                                self.input.clear();
                                self.error = None;
                                raw_edit = false;
                            }
                            if right_ui
                                .add(
                                    Button::new(RichText::new("Edit").size(12.5).color(Color32::WHITE))
                                        .fill(Color32::from_rgb(56, 56, 56))
                                        .stroke(Stroke::NONE)
                                        .corner_radius(CornerRadius::same(4))
                                        .min_size(vec2(54., 32.)),
                                )
                                .on_hover_cursor(egui::CursorIcon::PointingHand)
                                .clicked()
                            {
                                raw_edit = true;
                            }
                        });
                } else {
                    let field_frame = Frame::new()
                        .fill(surface)
                        .corner_radius(CornerRadius::same(4))
                        .stroke(Stroke::new(1., border))
                        .inner_margin(Margin::symmetric(12, 10));
                    let field = field_frame
                        .show(ui, |ui| {
                            egui::ScrollArea::vertical()
                                .id_salt("primary_stream_url_scroll")
                                .max_height(84.)
                                .show(ui, |ui| {
                                    ui.add(
                                        TextEdit::multiline(&mut self.input)
                                            .desired_rows(2)
                                            .desired_width(f32::INFINITY)
                                            .frame(Frame::NONE)
                                            .font(egui::FontId::monospace(12.0))
                                            .hint_text("https://... (or paste multiple ZIP links, one per line)"),
                                    )
                                })
                                .inner
                        })
                        .inner;
                    if !self.focused {
                        field.request_focus();
                        self.focused = true;
                    }
                    if field.changed() {
                        self.error = None;
                    }
                    field_focused = field.has_focus();
                    field_enter = field_focused
                        && ui.input(|i| i.modifiers.command && i.key_pressed(Key::Enter));
                    if raw_edit && ui.add(Button::new("Done").fill(Color32::from_rgb(48, 48, 48)).corner_radius(4)).clicked() {
                        raw_edit = false;
                    }
                }
                ctx.data_mut(|d| d.insert_temp(raw_edit_id, raw_edit));

                // Multi-part ZIP rows
                let mut remove = None;
                if !self.extra.is_empty() {
                    ui.add_space(2.);
                    egui::ScrollArea::vertical()
                        .id_salt("more_zip_links")
                        .max_height(132.)
                        .show(ui, |ui| {
                            ui.spacing_mut().item_spacing.y = 8.;
                            for (i, part) in self.extra.iter_mut().enumerate() {
                                ui.horizontal(|ui| {
                                    ui.add_sized(
                                        vec2(48., 32.),
                                        egui::Label::new(
                                            RichText::new(format!("Part {}", i + 2))
                                                .size(12.)
                                                .color(Color32::from_gray(175)),
                                        ),
                                    );
                                    let part_w = (ui.available_width() - 40.).max(100.);
                                    Frame::new()
                                        .fill(surface)
                                        .corner_radius(CornerRadius::same(9))
                                        .stroke(Stroke::new(1., border))
                                        .inner_margin(Margin::symmetric(10, 6))
                                        .show(ui, |ui| {
                                            ui.set_width((part_w - 20.).max(60.));
                                            ui.add(
                                                TextEdit::singleline(part)
                                                    .desired_width(f32::INFINITY)
                                                    .frame(Frame::NONE)
                                                    .font(egui::FontId::monospace(11.5))
                                                    .hint_text("Paste additional ZIP part URL"),
                                            );
                                        });
                                    let rm = ui
                                        .add(
                                            Button::new(
                                                RichText::new("×").size(16.).color(Color32::from_gray(185)),
                                            )
                                            .fill(Color32::from_white_alpha(14))
                                            .corner_radius(CornerRadius::same(8))
                                            .min_size(vec2(30., 30.)),
                                        )
                                        .on_hover_text("Remove part")
                                        .on_hover_cursor(egui::CursorIcon::PointingHand);
                                    if rm.clicked() {
                                        remove = Some(i);
                                    }
                                });
                            }
                        });
                }
                if let Some(i) = remove {
                    self.extra.remove(i);
                }

                if let Some(code) = self.error {
                    let (_, title, help) = valor_ui::playback_dialog::explain(code);
                    let msg = if code == "VAL-106" {
                        "Enter a valid HTTP, HTTPS, RTSP, or RTMP stream link.".to_owned()
                    } else {
                        format!("{title} · {help}")
                    };
                    Frame::new()
                        .fill(Color32::from_rgba_unmultiplied(244, 67, 54, 28))
                        .stroke(Stroke::new(1., Color32::from_rgba_unmultiplied(244, 67, 54, 90)))
                        .corner_radius(CornerRadius::same(9))
                        .inner_margin(Margin::symmetric(10, 7))
                        .show(ui, |ui| {
                            ui.colored_label(Color32::from_rgb(255, 165, 156), msg);
                        });
                }

                ui.add_space(6.);
                let _ = field_focused;
                let enter = field_enter;
                let enabled = !self.input.trim().is_empty();

                // Bottom footer bar: Add part on left, Cancel + Netflix-red Play on right
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(
                            self.extra.len() < 15,
                            Button::new(RichText::new("+ Add part").size(13.).color(Color32::WHITE))
                                .fill(Color32::from_rgb(40, 40, 40))
                                .stroke(Stroke::NONE)
                                .corner_radius(CornerRadius::same(4))
                                .min_size(vec2(104., 38.)),
                        )
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .clicked()
                    {
                        self.extra.push(String::new());
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let play = ui
                            .add_enabled(
                                enabled,
                                Button::new(RichText::new("Play").size(14.).strong().color(Color32::WHITE))
                                    .fill(accent)
                                    .stroke(Stroke::NONE)
                                    .corner_radius(CornerRadius::same(4))
                                    .min_size(vec2(96., 38.)),
                            )
                            .on_hover_cursor(egui::CursorIcon::PointingHand);
                        let cancel = ui
                            .add(
                                Button::new(RichText::new("Cancel").size(13.5).color(Color32::from_rgb(220, 220, 220)))
                                    .fill(Color32::from_rgb(40, 40, 40))
                                    .stroke(Stroke::NONE)
                                    .corner_radius(CornerRadius::same(4))
                                    .min_size(vec2(84., 38.)),
                            )
                            .on_hover_cursor(egui::CursorIcon::PointingHand);
                        submit = enabled && (play.clicked() || enter);
                        if cancel.clicked() {
                            close = true;
                        }
                    });
                });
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
            match pasted_link(&links) {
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
