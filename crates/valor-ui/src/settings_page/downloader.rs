use super::{action_button, ButtonVariant, ShellTokens, Ui};
use std::{
    io::{BufRead, BufReader, Write},
    process::{Command, Stdio},
    sync::mpsc,
    time::{Duration, Instant},
};
use valor_core::settings::{Downloader, NetworkCache};

use egui::{pos2, vec2, Align2, FontId, RichText, Sense, Stroke};
use valor_player::downloader_test::Reading;
const MODES: [Downloader; 3] = [Downloader::Adaptive, Downloader::Conservative, Downloader::YtDlp];

#[derive(Default, Clone)]
struct Run {
    link: String,
    duration: String,
    samples: [Vec<(f64, f64)>; MODES.len()],
    results: [Option<Reading>; MODES.len()],
}
#[derive(Default)]
pub(crate) struct Tester {
    run: Run,
    history: Vec<Run>,
    pending: Option<mpsc::Receiver<(usize, Reading)>>,
    cancel: Option<mpsc::Sender<()>>,
    draft: Option<(Downloader, bool)>,
    current: Option<usize>,
    paste: bool,
}
fn trial(
    link: &str,
    mode: Downloader,
    duration: f64,
    cancel: &mpsc::Receiver<()>,
    send: impl Fn(Reading) + Send,
) -> std::io::Result<String> {
    // The parent owns the scratch folder so even cancelling a stuck worker cleans up its cache.
    let dir = tempfile::tempdir()?;
    let mut cmd = Command::new(std::env::current_exe()?);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }
    let mut child = cmd
        .arg("--valor-downloader-test")
        .arg(format!("{mode:?}").to_ascii_lowercase())
        .arg(duration.to_string())
        .arg("--json")
        .env("TMPDIR", dir.path())
        .env("TEMP", dir.path())
        .env("TMP", dir.path())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    let start = Instant::now();
    let stdout = child.stdout.take().unwrap();
    std::thread::scope(|scope| {
        let reader = scope.spawn(move || {
            let mut finished = false;
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                if let Ok(value) = serde_json::from_str::<Reading>(&line) {
                    finished |= !matches!(value, Reading::Sample { .. });
                    send(value);
                }
            }
            finished
        });
        let result = (|| {
            writeln!(child.stdin.take().unwrap(), "{link}")?;
            loop {
                if let Some(status) = child.try_wait()? {
                    return Ok(if status.success() {
                        String::new()
                    } else {
                        "Test unavailable".into()
                    });
                }
                if start.elapsed() > Duration::from_secs(50) {
                    return Ok("Timed out".into());
                }
                if !matches!(
                    cancel.recv_timeout(Duration::from_millis(100)),
                    Err(mpsc::RecvTimeoutError::Timeout)
                ) {
                    return Ok("Cancelled".into());
                }
            }
        })();
        let _ = child.kill();
        let _ = child.wait();
        if !reader.join().unwrap_or(false) && matches!(&result,Ok(v) if v.is_empty()) {
            return Ok("No readings received".into());
        }
        result
    })
}
impl Tester {
    fn start(&mut self, modes: Vec<usize>, duration: f64, ctx: egui::Context) {
        let link = self.run.link.trim().to_owned();
        let (tx, rx) = mpsc::channel();
        let (stop, cancel) = mpsc::channel();
        self.cancel = Some(stop);
        self.pending = Some(rx);
        self.current = modes.first().copied();
        self.run.results = Default::default();
        self.run.samples = Default::default();
        std::thread::spawn(move || {
            for i in modes {
                if !matches!(cancel.try_recv(), Err(mpsc::TryRecvError::Empty)) {
                    break;
                }
                let send = |value| {
                    let _ = tx.send((i, value));
                    ctx.request_repaint();
                };
                send(Reading::Sample {
                    seconds: 0.,
                    mbps: 0.,
                });
                let error = trial(&link, MODES[i], duration, &cancel, send)
                    .unwrap_or_else(|_| "Could not start test".into());
                if !error.is_empty() {
                    send(Reading::Failed(error));
                }
            }
        });
    }

    fn poll(&mut self) {
        let Some(rx) = &self.pending else { return };
        loop {
            match rx.try_recv() {
                Ok((i, Reading::Sample { seconds, mbps })) => {
                    self.current = Some(i);
                    self.run.samples[i].push((seconds, mbps));
                }
                Ok((i, value)) => self.run.results[i] = Some(value),
                Err(mpsc::TryRecvError::Empty) => break,
                Err(_) => {
                    self.pending = None;
                    self.current = None;
                    self.cancel = None;
                    self.history.insert(0, self.run.clone());
                    self.history.truncate(12);
                    break;
                }
            }
        }
    }

    pub(super) fn show(
        &mut self,
        ui: &mut Ui,
        t: &ShellTokens,
        cache: &mut NetworkCache,
        items: &[crate::shell_state::ServerMediaItem],
    ) {
        self.poll();
        let busy = self.pending.is_some();
        let is_vlc = crate::icons::Icon::is_vlc(ui.ctx());
        let ctrl_h = 36.;
        let ctrl_r: u8 = if is_vlc { 4 } else { 10 };
        ui.spacing_mut().item_spacing.y = 12.;

        // Header + global History selector
        ui.horizontal(|ui| {
            ui.label(
                RichText::new("Downloader tester")
                    .size(22.)
                    .strong()
                    .color(t.text_primary),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.add_enabled_ui(!busy, |ui| {
                    let mut hist_labels: Vec<String> = self
                        .history
                        .iter()
                        .enumerate()
                        .map(|(i, run)| {
                            let host = crate::media_stats::inspect_url(&run.link).host;
                            let speeds = run
                                .results
                                .iter()
                                .filter_map(|v| match v {
                                    Some(Reading::Complete { mbps, .. }) => Some(format!("{mbps:.1}")),
                                    _ => None,
                                })
                                .collect::<Vec<_>>()
                                .join(" / ");
                            format!("#{}  {host}  ({speeds} MB/s)", self.history.len() - i)
                        })
                        .collect();
                    if !hist_labels.is_empty() {
                        hist_labels.push("Clear history".into());
                    }
                    let hist_refs: Vec<&str> = hist_labels.iter().map(String::as_str).collect();
                    let title = if self.history.is_empty() {
                        "History (0)".to_string()
                    } else {
                        format!("History ({})", self.history.len())
                    };
                    if let Some(pick) = crate::cnx_kit::cnx_select(
                        ui,
                        egui::Id::unique("download_history_cnx"),
                        150.,
                        ctrl_h,
                        &title,
                        &hist_refs,
                        self.history.is_empty(),
                    ) {
                        if pick < self.history.len() {
                            self.run = self.history[pick].clone();
                        } else {
                            self.history.clear();
                        }
                    }
                });
            });
        });

        let old = self.run.link.clone();
        if self.paste {
            if let Some(s) = ui.input_mut(|i| {
                let at = i
                    .events
                    .iter()
                    .position(|v| matches!(v, egui::Event::Paste(_)))?;
                match i.events.remove(at) {
                    egui::Event::Paste(s) => Some(s),
                    _ => None,
                }
            }) {
                self.run.link = s.trim().to_owned();
                self.paste = false;
            }
        }

        // Global input bar + global clipboard paste icon + global Source selector + primary Compare button
        let mut compare = false;
        let id = ui.make_persistent_id("test_url");
        let saved_w = 132.;
        let compare_w = 122.;
        let gap = 8.;
        let avail = ui.available_width();
        let single_row = avail >= 520.;
        let bar_w = if single_row {
            (avail - saved_w - compare_w - gap * 2.).max(160.)
        } else {
            avail.max(160.)
        };
        let draw_url_bar = |ui: &mut Ui, w: f32, this: &mut Self| {
            let (bar_r, _) = ui.allocate_exact_size(vec2(w, ctrl_h), Sense::hover());
            let focused = ui.memory(|m| m.has_focus(id));
            ui.painter().rect(
                bar_r,
                ctrl_r,
                t.field_fill,
                Stroke::new(1., if focused { t.accent } else { t.field_border }),
                egui::StrokeKind::Inside,
            );

            // Paste icon button inside right edge of the global input bar
            let paste_r = egui::Rect::from_center_size(
                pos2(bar_r.right() - 19., bar_r.center().y),
                vec2(26., 26.),
            );
            let paste_resp = ui
                .interact(paste_r, ui.scope_id().with("dl_paste_icon"), Sense::click())
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text("Paste URL");
            if paste_resp.hovered() {
                ui.painter().rect_filled(paste_r, if is_vlc { 4 } else { 7 }, t.hover_fill);
            }
            crate::icons::paint_asset(
                ui.painter(),
                egui::Rect::from_center_size(paste_r.center(), vec2(15., 15.)),
                "clipboard",
                if paste_resp.hovered() { t.text_primary } else { t.text_secondary },
            );
            if paste_resp.clicked() {
                ui.memory_mut(|m| m.request_focus(id));
                this.paste = true;
                ui.ctx()
                    .send_viewport_cmd(egui::ViewportCommand::RequestPaste);
            }

            let field_r = egui::Rect::from_min_max(
                bar_r.min + vec2(11., 4.),
                pos2(paste_r.left() - 6., bar_r.bottom() - 4.),
            );
            let url = crate::media_stats::inspect_url(&this.run.link);
            if !url.host.is_empty() && !this.run.link.is_empty() && !focused {
                let title = items
                    .iter()
                    .find(|m| m.stream_url == this.run.link)
                    .map(|m| m.title.as_str());
                let display = title
                    .map_or_else(|| url.host.clone(), |v| format!("{}  ·  {v}", url.host));
                let resp = ui
                    .interact(field_r, id.with("chip"), Sense::click())
                    .on_hover_cursor(egui::CursorIcon::Text)
                    .on_hover_text("Click to edit URL");
                let g = crate::ui_kit::layout_single_line_ellipsis(
                    ui.ctx(),
                    &display,
                    FontId::proportional(13.),
                    t.text_primary,
                    field_r.width().max(1.),
                );
                ui.painter().galley(
                    pos2(field_r.left(), field_r.center().y - g.size().y * 0.5),
                    g,
                    t.text_primary,
                );
                if resp.clicked() {
                    ui.memory_mut(|m| m.request_focus(id));
                }
            } else {
                let edit = ui.put(
                    egui::Rect::from_center_size(
                        pos2(field_r.center().x, field_r.center().y),
                        vec2(field_r.width(), 20.),
                    ),
                    egui::TextEdit::singleline(&mut this.run.link)
                        .id(id)
                        .frame(egui::Frame::NONE)
                        .hint_text("Paste a media URL")
                        .password(true),
                );
                if edit.lost_focus() {
                    this.paste = false;
                }
            }
        };
        let draw_actions = |ui: &mut Ui, this: &mut Self, compare: &mut bool| {
            ui.add_enabled_ui(!busy, |ui| {
                let direct_items: Vec<_> = items
                    .iter()
                    .filter(|m| m.server_kind == "network-direct")
                    .collect();
                let source_labels: Vec<String> = direct_items
                    .iter()
                    .map(|m| {
                        let host = crate::media_stats::inspect_url(&m.stream_url).host;
                        format!("{} · {host}", m.title)
                    })
                    .collect();
                let source_refs: Vec<&str> = source_labels.iter().map(String::as_str).collect();
                if let Some(pick) = crate::cnx_kit::cnx_select(
                    ui,
                    egui::Id::unique("source_links_cnx"),
                    saved_w,
                    ctrl_h,
                    "Saved links",
                    &source_refs,
                    source_refs.is_empty(),
                ) {
                    if let Some(item) = direct_items.get(pick) {
                        this.run.link = item.stream_url.clone();
                    }
                }
            });
            if busy {
                if ui
                    .add_sized(
                        vec2(compare_w, ctrl_h),
                        egui::Button::new(RichText::new("Cancel").size(13.).color(t.text_primary))
                            .fill(t.field_fill)
                            .stroke(Stroke::new(1., t.field_border))
                            .corner_radius(ctrl_r),
                    )
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .clicked()
                {
                    this.cancel = None;
                    this.pending = None;
                    this.current = None;
                }
            } else if is_vlc {
                let btn = ui
                    .add_sized(
                        vec2(compare_w, ctrl_h),
                        egui::Button::new(RichText::new("Compare all").size(13.).strong().color(egui::Color32::WHITE))
                            .fill(t.accent)
                            .stroke(Stroke::NONE)
                            .corner_radius(ctrl_r),
                    )
                    .on_hover_cursor(egui::CursorIcon::PointingHand);
                if btn.clicked() {
                    *compare = true;
                }
            } else if action_button(ui, "Compare all", ButtonVariant::Primary, t).clicked() {
                *compare = true;
            }
        };
        if single_row {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                ui.add_enabled_ui(!busy, |ui| draw_url_bar(ui, bar_w, self));
                draw_actions(ui, self, &mut compare);
            });
        } else {
            ui.add_enabled_ui(!busy, |ui| draw_url_bar(ui, bar_w, self));
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                draw_actions(ui, self, &mut compare);
            });
        }
        if old != self.run.link {
            self.run = Run {
                link: self.run.link.trim().to_owned(),
                ..Default::default()
            };
        }
        let link = self.run.link.trim();
        let known = items
            .iter()
            .find(|m| m.stream_url == link && m.duration_secs > 0.)
            .map(|m| m.duration_secs);
        let valid = (link.starts_with("https://") || link.starts_with("http://"))
            && !link.contains(char::is_whitespace);
        let mut single = None;
        ui.horizontal_wrapped(|ui| {
            if busy {
                ui.spinner();
                if let Some(i) = self.current {
                    ui.label(format!("Testing {}…", MODES[i].label()));
                }
            } else {
                if valid {
                    ui.label(
                        RichText::new(crate::media_stats::inspect_url(link).host)
                            .color(t.text_secondary),
                    );
                }
                ui.label(RichText::new("Runtime (min)").size(13.).color(t.text_secondary));
                let rt_id = ui.make_persistent_id("dl_runtime_min");
                let (rt_r, _) = ui.allocate_exact_size(vec2(104., ctrl_h), Sense::hover());
                let rt_focus = ui.memory(|m| m.has_focus(rt_id));
                ui.painter().rect(
                    rt_r,
                    ctrl_r,
                    t.field_fill,
                    Stroke::new(1., if rt_focus { t.accent } else { t.field_border }),
                    egui::StrokeKind::Inside,
                );
                if ui
                    .put(
                        egui::Rect::from_center_size(
                            rt_r.center(),
                            vec2((rt_r.width() - 20.).max(1.), 20.),
                        ),
                        egui::TextEdit::singleline(&mut self.run.duration)
                            .id(rt_id)
                            .frame(egui::Frame::NONE)
                            .hint_text(
                                known.map_or("Optional".into(), |s| format!("{:.1}", s / 60.)),
                            ),
                    )
                    .changed()
                {
                    self.run.results = Default::default();
                    self.run.samples = Default::default();
                }
                let mode_labels: Vec<&str> = MODES.iter().map(|m| m.label()).collect();
                if let Some(pick) = crate::cnx_kit::cnx_select(
                    ui,
                    egui::Id::unique("dl_test_one_cnx"),
                    132.,
                    ctrl_h,
                    "Test one",
                    &mode_labels,
                    false,
                ) {
                    single = Some(pick);
                }
            }
        });
        let duration = if self.run.duration.is_empty() {
            Some(known.unwrap_or_default())
        } else {
            self.run
                .duration
                .parse::<f64>()
                .ok()
                .map(|m| m * 60.)
                .filter(|s| s.is_finite() && *s > 0.)
        };
        if !valid && (!link.is_empty() || compare || single.is_some()) {
            ui.colored_label(t.warning, "Paste one HTTP or HTTPS link.");
        } else if duration.is_none() {
            ui.colored_label(t.warning, "Enter a positive runtime or leave it blank.");
        } else if valid && (compare || single.is_some()) {
            self.start(
                single.map_or_else(|| (0..MODES.len()).collect(), |i| vec![i]),
                duration.unwrap_or_default(),
                ui.ctx().clone(),
            );
        }
        if busy {
            ui.ctx().request_repaint_after(Duration::from_millis(200));
        }
        chart(ui, t, &self.run);
        let saved = (cache.downloader, cache.lock_downloader);
        let mut draft = self.draft.unwrap_or(saved);
        table(ui, t, &self.run, &mut draft.0);
        for (i, result) in self.run.results.iter().enumerate() {
            if let Some(Reading::Failed(msg)) = result {
                ui.colored_label(t.warning, format!("{} · {msg}", MODES[i].label()));
            }
        }
        if self
            .run
            .results
            .iter()
            .any(|v| matches!(v, Some(Reading::Complete { small: true, .. })))
        {
            ui.weak("Small files share scheduling between the two built-in modes.");
        }
        ui.horizontal_wrapped(|ui| {
            super::toggle(
                ui,
                egui::Id::unique("lock_downloader"),
                &mut draft.1,
                "Use only the selected downloader",
                t,
            );
            ui.label("Use only the selected downloader");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let save_btn = if is_vlc {
                    let tk = crate::skins::vlc::palette(ui).tokens;
                    egui::Button::new(RichText::new("Save default").strong().color(tk.fg_1))
                        .fill(tk.bg_b2)
                        .stroke(Stroke::new(1., tk.divider_bright))
                        .min_size(vec2(128., ctrl_h))
                        .corner_radius(ctrl_r)
                } else {
                    egui::Button::new(RichText::new("Save default").strong().color(t.window_bg))
                        .fill(t.text_primary)
                        .min_size(vec2(128., ctrl_h))
                        .corner_radius(7)
                };
                if ui.add(save_btn).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                    (cache.downloader, cache.lock_downloader) = draft;
                }
            });
        });
        self.draft = (draft != (cache.downloader, cache.lock_downloader)).then_some(draft);
        ui.weak(
            "Each run reads up to 64 MiB plus prefetch. ZIP tests use the largest playable entry.",
        );
    }
}

fn chart(ui: &mut Ui, t: &ShellTokens, run: &Run) {
    let (outer, _) = ui.allocate_exact_size(vec2(ui.available_width(), 228.), Sense::hover());
    let p = ui.painter_at(outer);
    p.rect(
        outer,
        if crate::icons::Icon::is_vlc(ui.ctx()) { 4 } else { 12 },
        t.card_fill,
        Stroke::new(1., t.card_border),
        egui::StrokeKind::Inside,
    );

    // Top legend bar inside the chart card
    let mut lx = outer.left() + 18.;
    let ly = outer.top() + 18.;
    for (label, color) in [
        ("Buffer-based", t.accent),
        ("Throughput-based", t.text_primary),
        ("yt-dlp", t.warning),
    ] {
        p.circle_filled(pos2(lx + 4., ly), 4., color);
        let g = p.layout_no_wrap(label.into(), FontId::proportional(12.), t.text_secondary);
        let gw = g.size().x;
        p.galley(pos2(lx + 14., ly - g.size().y * 0.5), g, t.text_secondary);
        lx += gw + 32.;
    }

    let r = egui::Rect::from_min_max(outer.min + vec2(66., 38.), outer.max - vec2(18., 30.));
    if r.width() < 40. {
        return;
    }
    let demand = run.results.iter().find_map(|v| match v {
        Some(Reading::Complete { playback, .. }) => *playback,
        _ => None,
    });
    let peak = run
        .samples
        .iter()
        .flatten()
        .map(|v| v.1)
        .fold(demand.unwrap_or(0.), f64::max);
    let top = if peak > 0. {
        (peak * 1.15 / 4.).ceil() * 4.
    } else {
        12.
    };
    let longest = run
        .samples
        .iter()
        .filter_map(|s| s.last())
        .map(|s| s.0)
        .fold(0., f64::max);
    let step = if longest == 0. {
        5.
    } else {
        (longest / 4.).ceil().max(1.)
    };
    let point = |x: f64, y: f64| {
        pos2(
            r.left() + r.width() * (x / (step * 4.)).clamp(0., 1.) as f32,
            r.bottom() - r.height() * (y / top) as f32,
        )
    };

    for i in 0..=4 {
        let value = top * i as f64 / 4.;
        let y = point(0., value).y;
        let x = point(i as f64 * step, 0.).x;
        p.hline(
            r.x_range(),
            y,
            Stroke::new(1., if i == 0 { t.divider_strong } else { t.divider.gamma_multiply(0.55) }),
        );
        p.text(
            pos2(r.left() - 10., y),
            Align2::RIGHT_CENTER,
            format!("{value:.0} MB/s"),
            FontId::proportional(11.),
            t.text_tertiary,
        );
        p.text(
            pos2(x, r.bottom() + 9.),
            Align2::CENTER_TOP,
            format!("{}s", i as f64 * step),
            FontId::proportional(11.),
            t.text_tertiary,
        );
    }

    if let Some(rate) = demand {
        let y = point(0., rate).y;
        p.extend(egui::Shape::dashed_line(
            &[pos2(r.left(), y), pos2(r.right(), y)],
            Stroke::new(1.2, t.text_secondary.gamma_multiply(0.8)),
            5.,
            5.,
        ));
        p.text(
            pos2(r.right() - 6., y - 5.),
            Align2::RIGHT_BOTTOM,
            format!("Playback {rate:.1} MB/s"),
            FontId::proportional(11.5),
            t.text_secondary,
        );
    }

    let empty = run.samples.iter().all(Vec::is_empty);
    if empty {
        // Subtle preview wave + clean empty pill
        let mut wave_pts = Vec::with_capacity(48);
        for i in 0..48 {
            let u = i as f32 / 47.;
            let x = egui::lerp(r.left()..=r.right(), u);
            let y = r.center().y + (u * std::f32::consts::TAU * 1.4).sin() * (r.height() * 0.14);
            wave_pts.push(pos2(x, y));
        }
        p.extend(egui::Shape::dashed_line(
            &wave_pts,
            Stroke::new(1.5, t.accent.gamma_multiply(0.25)),
            6.,
            6.,
        ));
        let msg = "Paste a media URL and run a speed test";
        let g = p.layout_no_wrap(msg.into(), FontId::proportional(13.), t.text_secondary);
        let pill = egui::Rect::from_center_size(r.center(), g.size() + vec2(28., 16.));
        p.rect(
            pill,
            16,
            t.field_fill.gamma_multiply(0.92),
            Stroke::new(1., t.divider),
            egui::StrokeKind::Inside,
        );
        p.galley(pill.center() - g.size() * 0.5, g, t.text_secondary);
    } else {
        for (line, color) in run.samples.iter().zip([t.accent, t.text_primary, t.warning]) {
            if line.len() > 1 {
                let pts: Vec<_> = line.iter().map(|&(x, y)| point(x, y)).collect();
                let mut mesh = egui::Mesh::default();
                let top_col = color.gamma_multiply(0.22);
                let bot_col = egui::Color32::TRANSPARENT;
                for win in pts.windows(2) {
                    let i0 = mesh.vertices.len() as u32;
                    mesh.colored_vertex(win[0], top_col);
                    mesh.colored_vertex(win[1], top_col);
                    mesh.colored_vertex(pos2(win[1].x, r.bottom()), bot_col);
                    mesh.colored_vertex(pos2(win[0].x, r.bottom()), bot_col);
                    mesh.add_triangle(i0, i0 + 1, i0 + 2);
                    mesh.add_triangle(i0, i0 + 2, i0 + 3);
                }
                p.add(mesh);
                p.add(egui::Shape::line(pts.clone(), Stroke::new(2.5, color)));
                if let Some(&last) = pts.last() {
                    p.circle_filled(last, 4.5, color);
                }
            }
        }
    }
}

fn table(ui: &mut Ui, t: &ShellTokens, run: &Run, default: &mut Downloader) {
    egui::ScrollArea::horizontal()
        .id_salt("downloader_results")
        .show(ui, |ui| {
            let w = ui.available_width().max(590.);
            let (r, _) = ui.allocate_exact_size(vec2(w, 40. + 46. * MODES.len() as f32), Sense::hover());
            let p = ui.painter_at(r);
            p.rect_filled(r, 8, t.card_fill);
            p.rect_filled(
                egui::Rect::from_min_size(r.min, vec2(w, 40.)),
                egui::CornerRadius {
                    nw: 8,
                    ne: 8,
                    ..Default::default()
                },
                t.hover_fill,
            );
            p.rect_stroke(
                r,
                8,
                Stroke::new(1., t.card_border),
                egui::StrokeKind::Inside,
            );
            let x =
                |i: usize| r.left() + [14., w * 0.36, w * 0.515, w * 0.68, w * 0.82, w * 0.94][i];
            for (i, h) in [
                "Downloader",
                "Avg speed",
                "First data",
                "Connections",
                "Retries",
                "Default",
            ]
            .iter()
            .enumerate()
            {
                p.text(
                    pos2(x(i), r.top() + 20.),
                    if i == 0 {
                        Align2::LEFT_CENTER
                    } else {
                        Align2::CENTER_CENTER
                    },
                    h,
                    FontId::proportional(13.),
                    t.text_primary,
                );
            }
            for (i, m) in MODES.iter().enumerate() {
                let y = r.top() + 40. + 46. * i as f32;
                p.hline(r.x_range(), y, Stroke::new(1., t.divider_strong));
                let row = egui::Rect::from_min_size(pos2(r.left(), y), vec2(w, 46.));
                let response = ui
                    .interact(
                        row,
                        ui.scope_id().with(("default_downloader", i)),
                        Sense::click(),
                    )
                    .on_hover_cursor(egui::CursorIcon::PointingHand);
                if response.hovered() {
                    p.rect_filled(row.shrink(2.), 5, t.hover_fill);
                }
                if response.clicked() {
                    *default = *m;
                }
                let cy = row.center().y;
                p.hline(
                    x(0)..=x(0) + 20.,
                    cy,
                    Stroke::new(3., [t.accent, t.text_primary, t.warning][i]),
                );
                p.text(
                    pos2(x(0) + 28., cy),
                    Align2::LEFT_CENTER,
                    m.label(),
                    FontId::proportional(13.),
                    t.text_primary,
                );
                let mut cells: [String; 4] = std::array::from_fn(|_| "—".into());
                if let Some(Reading::Complete {
                    mbps,
                    first,
                    peak,
                    retries,
                    ..
                }) = &run.results[i]
                {
                    cells[0] = format!("{mbps:.2} MB/s");
                    cells[1] = format!("{first:.2} s");
                    if let Some(n) = peak {
                        cells[2] = n.to_string();
                    }
                    if let Some(n) = retries {
                        cells[3] = n.to_string();
                    }
                }
                for (j, v) in cells.iter().enumerate() {
                    p.text(
                        pos2(x(j + 1), cy),
                        Align2::CENTER_CENTER,
                        v,
                        FontId::proportional(13.),
                        t.text_primary,
                    );
                }
                let c = pos2(x(5), cy);
                p.circle_stroke(c, 9., Stroke::new(1.5, t.text_primary));
                if *default == *m {
                    p.circle_filled(c, 8., t.accent);
                    p.circle_filled(c, 3.5, t.text_primary);
                }
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn live_samples_results_and_default_selection() {
        let mut tester = Tester::default();
        let (tx, rx) = mpsc::channel();
        tester.pending = Some(rx);
        tx.send((
            0,
            Reading::Sample {
                seconds: 1.,
                mbps: 3.25,
            },
        ))
        .unwrap();
        tester.poll();
        assert_eq!(tester.run.samples[0], vec![(1., 3.25)]);
        tx.send((
            0,
            Reading::Complete {
                mbps: 3.25,
                first: 0.93,
                peak: Some(3),
                retries: Some(1),
                playback: Some(4.),
                small: false,
            },
        ))
        .unwrap();
        drop(tx);
        tester.poll();
        assert_eq!(tester.history.len(), 1);
        let mut cache = NetworkCache::default();
        let ctx = egui::Context::default();
        crate::cnx_theme::install_cnx_fonts(&ctx);
        let t = ShellTokens::from_skin_id("netflix");
        let mut frame = |events| {
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        vec2(1000., 800.),
                    )),
                    events,
                    ..Default::default()
                },
                |ui| {
                    tester.show(ui, &t, &mut cache, &[]);
                },
            );
            out.textures_delta.clear();
            out.shapes
                .iter()
                .filter_map(|s| match &s.shape {
                    egui::Shape::Text(t) => {
                        Some((t.galley.text().to_owned(), t.pos + t.galley.size() * 0.5))
                    }
                    _ => None,
                })
                .collect::<Vec<_>>()
        };
        let labels = frame(vec![]);
        for text in ["yt-dlp", "Compare all", "3.25 MB/s", "0.93 s", "Playback 4.0 MB/s"] {
            assert!(labels.iter().any(|(s, _)| s == text), "{labels:?}");
        }
        for label in ["Throughput-based", "Save default"] {
            let labels = frame(vec![]);
            // The chart legend repeats the mode name above the interactive row.
            let pos = labels.iter().rev().find(|(s, _)| s == label).unwrap().1;
            for pressed in [true, false] {
                frame(vec![
                    egui::Event::PointerMoved(pos),
                    egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: Default::default(),
                    },
                ]);
            }
        }
        assert_eq!(cache.downloader, Downloader::Conservative);
    }
}
