use std::{
    path::Path,
    process::{Command, Stdio},
    time::{Duration, Instant},
};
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
    let url = format!("{scheme}://{rest}");
    let mut cmd = Command::new(valor_cast::find_binary("ffprobe").ok_or("VAL-110")?);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }
    // Only inspect stream metadata. Do not let a playlist open local files.
    let mut child = cmd
        .args([
            "-v",
            "error",
            "-protocol_whitelist",
            "http,https,tcp,tls,crypto",
            "-rw_timeout",
            "4000000",
            "-analyzeduration",
            "1500000",
            "-probesize",
            "1048576",
            "-show_entries",
            "stream=codec_type:format=format_name",
            "-of",
            "json",
            "-i",
            &url,
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|_| "VAL-110")?;
    let end = Instant::now() + Duration::from_secs(8);
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if Instant::now() < end => std::thread::sleep(Duration::from_millis(40)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return Err("VAL-107");
            }
        }
    }
    let output = child.wait_with_output().map_err(|_| "VAL-110")?;
    if !output.status.success() {
        let line = String::from_utf8_lossy(&output.stderr).to_ascii_lowercase();
        return Err(
            if line.contains("403 forbidden") || line.contains("401 unauthorized") {
                "VAL-102"
            } else if line.contains("404 not found") {
                "VAL-104"
            } else if line.contains("timed out") {
                "VAL-107"
            } else if line.contains("connection refused") || line.contains("resolve hostname") {
                "VAL-101"
            } else {
                "VAL-105"
            },
        );
    }
    let data: serde_json::Value = serde_json::from_slice(&output.stdout).map_err(|_| "VAL-105")?;
    let format = data["format"]["format_name"].as_str().unwrap_or_default();
    let media = data["streams"].as_array().is_some_and(|streams| {
        streams
            .iter()
            .any(|s| matches!(s["codec_type"].as_str(), Some("audio" | "video")))
    });
    if !media
        || format.is_empty()
        || format.ends_with("_pipe")
        || matches!(format, "image2" | "gif" | "tty")
    {
        return Err("VAL-105");
    }
    Ok(url)
}

#[derive(Default)]
pub(super) struct StreamBar {
    input: String,
    focused: bool,
    check: Option<std::sync::mpsc::Receiver<Result>>,
    error: Option<&'static str>,
}

pub(super) enum StreamAction {
    Keep,
    Close,
    Play(String),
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
        use std::sync::mpsc::{channel, TryRecvError};
        let id = Id::unique("network_stream_bar");
        let mut close = false;
        let mut submit = false;
        let pending = self.check.is_some();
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
                        let (rect, response) = ui.allocate_exact_size(vec2(36., 36.), egui::Sense::click());
                        let center = rect.center();
                        ui.painter().circle_filled(center, 17., Color32::from_white_alpha(
                            if response.hovered() { 46 } else { 22 }
                        ));
                        for y in [-6., 6.] {
                            ui.painter().line_segment(
                                [center + vec2(-6., -y), center + vec2(6., y)],
                                Stroke::new(1.9, Color32::WHITE),
                            );
                        }
                        close = response.on_hover_cursor(egui::CursorIcon::PointingHand)
                            .on_hover_text("Close (Esc)").clicked();
                    });
                });
                ui.horizontal_wrapped(|ui| {
                    let field = ui.add_enabled(
                        !pending,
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
                    if pending {
                        ui.spinner();
                        ui.label("Checking");
                    } else {
                        let enabled = !self.input.trim().is_empty();
                        let play = ui.add_enabled(
                            enabled,
                            Button::new(RichText::new("Play").strong().color(Color32::BLACK))
                                .fill(Color32::WHITE)
                                .corner_radius(9)
                                .min_size(vec2(78., 35.)),
                        );
                        submit = enabled && (play.clicked() || enter);
                    }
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
            let (tx, rx) = channel();
            let input = self.input.clone();
            self.check = Some(rx);
            self.error = None;
            std::thread::spawn(move || {
                let _ = tx.send(stream_target(&input));
            });
        }
        if let Some(rx) = &self.check {
            match rx.try_recv() {
                Ok(Ok(url)) => return StreamAction::Play(url),
                Err(TryRecvError::Empty) => ctx.request_repaint_after(Duration::from_millis(80)),
                result => {
                    self.error = Some(result.unwrap_or(Err("VAL-110")).unwrap_err());
                    self.check = None;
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
    fn checks_content_before_playback() {
        use std::io::{Read, Write};
        if valor_cast::find_binary("ffprobe").is_none() {
            return;
        }
        for valid in [false, true] {
            let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            let url = format!("http://{}/video.mp4", server.local_addr().unwrap());
            let task = std::thread::spawn(move || {
                let (mut socket, _) = server.accept().unwrap();
                let _ = socket.read(&mut [0; 4096]);
                let bytes = if valid {
                    let mut wav=b"RIFF\x24\x20\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\x40\x1f\0\0\x40\x1f\0\0\x01\0\x08\0data\0\x20\0\0".to_vec();
                    wav.resize(8236, 128);
                    wav
                } else {
                    b"<html>Sign in</html>".to_vec()
                };
                write!(
                    socket,
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    bytes.len()
                )
                .unwrap();
                socket.write_all(&bytes).unwrap();
            });
            assert_eq!(validate(&url).is_ok(), valid);
            task.join().unwrap();
        }
    }
}
