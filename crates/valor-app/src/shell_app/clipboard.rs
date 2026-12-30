use valor_ui::dialog_style as style;
use valor_player::remote_zip::split_links;
use super::stream_ui;
use std::path::Path;
pub(super) type Result = std::result::Result<String, &'static str>;

pub(super) fn read() -> Result {
    read_source(arboard::Clipboard::new().and_then(|mut c| c.get_text()))
}

fn read_source(text: std::result::Result<String, arboard::Error>) -> Result {
    let value = text.map_err(|_| "VAL-117")?;
    source(&value)
}

pub(super) fn source(value: &str) -> Result {
    tracing::info!("remote paste");
    let text = value.trim().trim_matches('"');
    if text.is_empty() { return Err("VAL-120"); }
    if !text.contains("://") && Path::new(text).is_file() {
        return Ok(text.to_owned());
    }
    pasted_link(text)
}

pub(super) fn browser_target(value: &str) -> bool {
    (value.starts_with("https://") || value.starts_with("http://"))
        && !value.contains(['\\', '"'])
        && validate(value).is_ok()
}

/// Normalize a single pasted link: reject control chars and whitespace in the authority,
/// and percent-encode literal spaces only inside the query string of an HTTP(S) URL.
fn normalize_single_http(value: &str) -> Result {
    if value.is_empty() || value.len() > 16384 || value.chars().any(char::is_control) {
        return Err("VAL-118");
    }
    let (scheme, rest) = value.split_once("://").ok_or("VAL-118")?;
    let scheme = scheme.to_ascii_lowercase();
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    if !matches!(scheme.as_str(), "https" | "http") { return Err("VAL-119"); }
    if authority.is_empty() || value.contains(['\\', '"']) || url::Url::parse(value).is_err()
        || authority.contains('@')
        || authority.chars().any(char::is_whitespace)
    {
        return Err("VAL-118");
    }
    // Reject stray whitespace outside the query string so plain text pasted after a URL fails.
    if rest.chars().any(char::is_whitespace) {
        let has_query_space = rest
            .split_once('?')
            .is_some_and(|(before_q, _)| !before_q.chars().any(char::is_whitespace));
        if !has_query_space {
            return Err("VAL-118");
        }
        return Ok(format!("{scheme}://{}", rest.replace(' ', "%20")));
    }
    Ok(format!("{scheme}://{rest}"))
}

fn validate(value: &str) -> Result {
    if value.is_empty() || value.len() > 16384 || value.chars().any(char::is_control) {
        return Err("VAL-118");
    }
    if value.to_ascii_lowercase().starts_with("magnet:?") && value.to_ascii_lowercase().contains("xt=urn:") {
        return Ok(value.into());
    }
    if !value.contains("://") {
        return Path::new(value)
            .is_file()
            .then(|| value.to_owned())
            .ok_or("VAL-118");
    }
    // Let the playback connection identify the media, including extensionless URLs
    // and signed query strings containing spaces.
    normalize_single_http(value)
}

#[derive(Default)]
pub(super) struct StreamBar {
    pub(super) input: String,
    extra: Vec<String>,
    resume: bool,
    focused: bool,
    raw_edit: bool,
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
    if value.is_empty() { return Err("VAL-120"); }
    // Preserve single URLs whose query string contains unencoded spaces (e.g. R2 signed links).
    let links = split_links(value);
    if links.len() > 1 {
        // Validate the transport here. Only the proxy knows whether opaque
        // download URLs actually contain archives.
        if links.len() > 16 {
            return Err("VAL-118");
        }
        return links.iter()
            .map(|link| normalize_single_http(link))
            .collect::<std::result::Result<Vec<_>, _>>()
            .map(|v| v.join("\n"));
    }
    // Validate the single normalized link (with any query-string spaces encoded as `%20`).
    let single = links.into_iter().next().ok_or("VAL-118")?;
    let (scheme, rest) = single.split_once("://").ok_or("VAL-118")?;
    let scheme = scheme.to_ascii_lowercase();
    if single.len() > 16384
        || single.chars().any(char::is_control)
        || rest
            .split(['/', '?', '#'])
            .next()
            .unwrap_or_default()
            .trim()
            .is_empty()
    {
        return Err("VAL-118");
    }
    match scheme.as_str() {
        "http" | "https" => validate(&single),
        // Live endpoints may only allow a single connection. Let the player open it.
        "rtsp" | "rtmp" if !rest.chars().any(char::is_whitespace) => {
            Ok(format!("{scheme}://{rest}"))
        }
        _ => Err("VAL-119"),
    }
}

impl StreamBar {
    pub(super) fn for_resume() -> Self {
        Self {
            resume: true,
            ..Default::default()
        }
    }
    pub(super) fn with_parts(input: &str, resume: bool, add_part: bool) -> Self {
        // Use query-aware splitting so editing a signed URL with spaces keeps it intact.
        let mut parts = split_links(input).into_iter();
        let first = parts.next().unwrap_or_default();
        let mut extra: Vec<_> = parts.collect();
        if add_part { extra.push(String::new()); }
        Self {
            input: first,
            extra,
            resume,
            raw_edit: !add_part,
            ..Default::default()
        }
    }
    #[cfg(test)]
    fn show(&mut self, ctx: &egui::Context) -> StreamAction {
        self.show_themed(ctx, &valor_ui::shell_tokens::ShellTokens::from_skin_id("netflix"))
    }

    pub(super) fn show_themed(&mut self, ctx: &egui::Context, t: &valor_ui::shell_tokens::ShellTokens) -> StreamAction {
        use egui::{
            vec2, Button, Color32, CornerRadius, Frame, Id, Key, Margin,
            RichText, Stroke, TextEdit,
        };
        let id = Id::unique("network_stream_bar");
        let mut close = false;
        let mut submit = false;
        let netflix = t.skin.id == "netflix";
        let surface = if netflix {style::FIELD} else {t.field_fill};
        let border = if netflix {style::EDGE} else {t.field_border};
        let accent = if netflix {style::PRIMARY} else {t.accent};
        let link = if netflix {style::LINK} else {t.accent};
        let ink = if netflix {Color32::WHITE} else {t.text_primary};
        let muted = if netflix {style::MUTED} else {t.text_secondary};
        let panel = if netflix { style::panel() } else {
            Frame::new().fill(t.card_fill).stroke(Stroke::new(1.,t.divider_strong))
                .inner_margin(20).corner_radius(12)
        };
        let dialog=stream_ui::dialog(id).frame(panel)
            .backdrop_color(Color32::from_black_alpha(if netflix {212} else {115}));
        let modal = dialog.show(ctx, |ui| {
                let width = stream_ui::width(ctx, if netflix {430.} else {460.});
                let roomy = ctx.content_rect().height() >= 640. && self.extra.is_empty();
                ui.set_width(width);
                ui.spacing_mut().item_spacing = vec2(8., if ctx.content_rect().height()<480. {4.} else {8.});
                ui.visuals_mut().override_text_color = Some(ink);
                let title = if self.resume {"Resume playback"} else {"Open a stream"};
                let hint = if self.resume {"Paste the original ZIP to resume or a new link to open it."} else {"Paste a video, playlist, torrent or ZIP link."};
                if netflix {
                    close=stream_ui::stream_header(ui,title);
                    ui.vertical_centered(|ui| {ui.label(RichText::new(hint).size(14.).color(muted));});
                } else {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(title).strong().size(21.));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            close = ui.add(Button::new("×").frame(false).min_size(vec2(28.,28.))).clicked();
                        });
                    });
                    ui.label(RichText::new(hint).size(14.).color(muted));
                }
                ui.add_space(if roomy && netflix {22.}else{6.});

                // macOS delivers Ctrl+V as a key event. Feed it through the
                // same paste handling as Cmd+V without duplicating native pastes.
                let ctrl_paste = ui.input_mut(|i| {
                    i.consume_key(egui::Modifiers::CTRL, Key::V)
                        && !i.events.iter().any(|e| matches!(e, egui::Event::Paste(_)))
                });
                if ctrl_paste {
                    match read() {
                        Ok(text) => ui.input_mut(|i| i.events.push(egui::Event::Paste(text))),
                        Err(code) => self.error = Some(code),
                    }
                }
                // Primary link slot: clean single-line card (no ugly 5-line raw dump, no floating Done button)
                // A single-line TextEdit strips line breaks before validation. Route
                // multi-part pastes through the same fields as the ZIP editor.
                if (!self.focused && self.extra.is_empty()) || ui.memory(|m| m.has_focus(id.with("url")) || m.focused().is_none()) {
                    let pasted = ui.input_mut(|i| {
                        let index = i.events.iter().position(|event|
                            matches!(event, egui::Event::Paste(text) if text.lines().count() > 1 || self.resume || (self.extra.is_empty() && !self.raw_edit)))?;
                        Some(i.events.remove(index))
                    });
                    if let Some(egui::Event::Paste(text)) = pasted {
                        match pasted_link(&text) {
                            Ok(links) => {
                                *self = Self::with_parts(&links, self.resume, false);
                                self.raw_edit = false;
                            }
                            Err(code) => self.error = Some(code),
                        }
                    }
                }
                let first_line = self.input.lines().map(str::trim).find(|l| !l.is_empty());
                let mut raw_edit = self.raw_edit;
                let show_card = self.extra.is_empty() && width >= 280. && !raw_edit
                    && first_line.is_some_and(|l| valor_ui::media_stats::inspect_url(l).is_remote);

                let mut field_enter = false;
                if show_card {
                    let meta = valor_ui::media_stats::inspect_url(first_line.unwrap());
                    let display = if !meta.filename.is_empty() && !meta.host.is_empty() {
                        format!("{}/…{}", meta.host, valor_ui::ui_helpers::truncate_text_exact(
                            ui.painter(), &meta.filename, egui::FontId::proportional(12.5), 140.,
                        ))
                    } else if !meta.host.is_empty() {
                        meta.host
                    } else {
                        first_line.unwrap().to_owned()
                    };
                    let (cr, cresp) = ui.allocate_exact_size(vec2(width, 46.), egui::Sense::click());
                    let p = ui.painter();
                    p.rect_filled(cr, CornerRadius::same(if netflix {23} else {8}), surface);
                    p.rect_stroke(
                        cr,
                        CornerRadius::same(if netflix {23} else {8}),
                        Stroke::new(1., if cresp.hovered() { Color32::from_white_alpha(52) } else { border }),
                        egui::StrokeKind::Inside,
                    );
                    let pill_r = egui::Rect::from_center_size(cr.left_center()+vec2(26.,0.),vec2(18.,18.));
                    link_icon(p,pill_r.center(),link);
                    let clear_r = egui::Rect::from_center_size(egui::pos2(cr.right() - 20., cr.center().y), vec2(26., 26.));
                    let paste_r = egui::Rect::from_center_size(egui::pos2(clear_r.left() - 22., cr.center().y), vec2(32., 26.));
                    let text_max = (paste_r.left() - pill_r.right() - 49.).max(60.);
                    if pasted_link(self.input.trim()).is_ok(){check_icon(p,paste_r.left_center()-vec2(17.,0.));}
                    let short_txt = valor_ui::ui_helpers::truncate_text_exact(
                        p, &display, egui::FontId::proportional(12.5), text_max,
                    );
                    p.text(
                        egui::pos2(pill_r.right() + 10., cr.center().y),
                        egui::Align2::LEFT_CENTER,
                        short_txt,
                        egui::FontId::proportional(12.5),
                        ink,
                    );
                    let paste_resp = ui
                        .interact(paste_r, id.with("card_paste"), egui::Sense::click())
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .on_hover_text("Replace from clipboard");
                    p.rect_filled(
                        paste_r,
                        CornerRadius::same(6),
                        Color32::from_white_alpha(if paste_resp.hovered() { 32 } else { 14 }),
                    );
                    p.text(paste_r.center(), egui::Align2::CENTER_CENTER, "Paste", egui::FontId::proportional(10.5), ink);
                    if paste_resp.clicked() {
                        match read().and_then(|clip|pasted_link(&clip)) {
                            Ok(clip)=>*self=Self::with_parts(&clip,self.resume,false),
                            Err(code)=>self.error=Some(code),
                        }
                    }
                    let clear_resp = ui
                        .interact(clear_r, id.with("card_clear"), egui::Sense::click())
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .on_hover_text("Clear link");
                    p.circle_filled(
                        clear_r.center(),
                        11.,
                        Color32::from_white_alpha(if clear_resp.hovered() { 34 } else { 14 }),
                    );
                    let cxs = Stroke::new(1.3, Color32::from_gray(215));
                    p.line_segment([clear_r.center() + vec2(-3.2, -3.2), clear_r.center() + vec2(3.2, 3.2)], cxs);
                    p.line_segment([clear_r.center() + vec2(3.2, -3.2), clear_r.center() + vec2(-3.2, 3.2)], cxs);
                    if clear_resp.clicked() {
                        self.input.clear();
                        self.focused = false;
                        self.error = None;
                        raw_edit = false;
                    } else if cresp.on_hover_cursor(egui::CursorIcon::Text).on_hover_text("Click to edit URL").clicked() {
                        raw_edit = true;
                        self.focused = false;
                    }
                } else if self.extra.is_empty() {
                    let active = !self.focused || ui.memory(|m| m.has_focus(id.with("url")));
                    let field_frame = Frame::new()
                        .fill(surface)
                        .corner_radius(CornerRadius::same(if netflix {23} else {8}))
                        .stroke(Stroke::new(1., if active || self.error.is_some() { accent } else { border }))
                        .inner_margin(Margin { left: 46, right: 44, top: 14, bottom: 14 });
                    let field = field_frame
                        .show(ui, |ui| {
                            ui.add(
                                TextEdit::singleline(&mut self.input)
                                    .id(id.with("url"))
                                    .desired_width(f32::INFINITY)
                                    .frame(Frame::NONE)
                                    .font(egui::FontId::proportional(13.0))
                                    .hint_text("https://…"),
                            )
                        })
                        .inner;
                    link_icon(ui.painter(),field.rect.left_center()-vec2(22.,0.),link);
                    if pasted_link(self.input.trim()).is_ok(){
                        check_icon(ui.painter(),field.rect.right_center()+vec2(20.,0.));
                    }
                    if !self.focused {
                        field.request_focus();
                        self.focused = true;
                    }
                    if field.changed() {
                        self.error = None;
                    }
                    field_enter = field.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                    if raw_edit && !self.input.trim().is_empty() && field.lost_focus() && !field_enter {
                        raw_edit = false;
                    }
                }
                self.raw_edit = raw_edit;

                // A second URL can be an alternate source or another archive part.
                let zip_parts = valor_player::remote_zip::url_hints_zip(self.input.trim());
                let row_label = if zip_parts { "Part" } else { "Link" };
                let mut remove = None;
                if !self.extra.is_empty() {
                    ui.add_space(2.);
                    egui::ScrollArea::vertical()
                        .id_salt("more_zip_links")
                        .max_height((ctx.content_rect().height()-396.).clamp(76.,172.))
                        .show(ui, |ui| {
                            ui.spacing_mut().item_spacing.y = 6.;
                            for (i, part) in std::iter::once(&mut self.input).chain(self.extra.iter_mut()).enumerate() {
                                ui.horizontal(|ui| {
                                    ui.add_sized(
                                        vec2(48., 34.),
                                        egui::Label::new(
                                            RichText::new(format!("{row_label} {}", i + 1))
                                                .size(11.5)
                                                .color(Color32::from_gray(175)),
                                        ),
                                    );
                                    let part_w = (ui.available_width() - 36.).max(100.);
                                    Frame::new()
                                        .fill(surface)
                                        .corner_radius(CornerRadius::same(9))
                                        .stroke(Stroke::new(1., border))
                                        .inner_margin(Margin::symmetric(10, 7))
                                        .show(ui, |ui| {
                                            ui.set_width((part_w - 20.).max(60.));
                                            let field = ui.add(TextEdit::singleline(part)
                                                .id(if i == 0 { id.with("url") } else { id.with(("part",i)) })
                                                .desired_width(f32::INFINITY)
                                                .frame(Frame::NONE)
                                                .font(egui::FontId::proportional(12.0))
                                                .hint_text(if zip_parts { "Paste ZIP part URL" } else { "Paste media link" }));
                                            if i == 0 && !self.focused {
                                                field.request_focus();
                                                self.focused = true;
                                            }
                                            if field.changed() { self.error = None; }
                                            field_enter |= field.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                                        });
                                    let rm = ui
                                        .add(
                                            Button::new(
                                                RichText::new("×").size(15.).color(Color32::from_gray(195)),
                                            )
                                            .fill(Color32::from_white_alpha(14))
                                            .corner_radius(CornerRadius::same(8))
                                            .min_size(vec2(28., 28.)),
                                        )
                                        .on_hover_text("Remove link")
                                        .on_hover_cursor(egui::CursorIcon::PointingHand);
                                    if rm.clicked() {
                                        remove = Some(i);
                                    }
                                });
                            }
                        });
                }
                if let Some(i) = remove {
                    if i == 0 {
                        self.input = self.extra.remove(0);
                    } else {
                        self.extra.remove(i-1);
                    }
                    self.error = None;
                }

                if let Some(code) = self.error {
                    let (_, title, help) = valor_ui::playback_dialog::explain(code);
                    let msg = if code=="VAL-118" {
                        "Check the link and try again. Paste one complete link per line.".to_owned()
                    } else {format!("{title}. {help}")};
                    Frame::new()
                        .fill(Color32::from_rgb(59,50,36))
                        .stroke(Stroke::NONE)
                        .corner_radius(CornerRadius::same(9))
                        .inner_margin(Margin::symmetric(10, 7))
                        .show(ui, |ui| {
                            ui.set_width(width-20.);
                            ui.colored_label(Color32::from_rgb(248,212,146), msg);
                        });
                }

                ui.add_space(6.);
                let enabled = self.error.is_none() && !self.input.trim().is_empty() && self.extra.iter().all(|part| !part.trim().is_empty());
                let valid = enabled && pasted_link(self.input.trim()).is_ok();
                if self.extra.len()<15 && ui.add(Button::new(RichText::new(if zip_parts { "+ Add part" } else { "+ Add link" }).size(14.).color(link)).frame(false)).clicked(){
                    self.extra.push(String::new());
                    self.error=None;
                }
                if roomy && netflix {ui.add_space(10.);}
                if netflix && width>=300. && ctx.content_rect().height()>480. && (self.error.is_none() || ctx.content_rect().height()>575.) {
                    let url=self.input.trim().to_ascii_lowercase();
                    let path=url.split(['?', '#']).next().unwrap_or_default();
                    let kind=if zip_parts {Some(3)}
                        else if url.starts_with("magnet:")||path.ends_with(".torrent"){Some(2)}
                        else if [".m3u",".m3u8",".pls"].iter().any(|suffix|path.ends_with(suffix)){Some(1)}
                        else if [".mp4",".mkv",".mov",".avi",".webm",".m4v",".ts"].iter().any(|suffix|path.ends_with(suffix)){Some(0)}
                        else{None};
                    let (bar,_)=ui.allocate_exact_size(vec2(width,48.),egui::Sense::hover());
                    ui.painter().rect_filled(bar,12,surface);
                    for (i,label) in ["Video","Playlist","Torrent","ZIP"].iter().enumerate(){
                        let r=egui::Rect::from_min_size(bar.min+vec2(i as f32*width/4.,0.),vec2(width/4.,48.)).shrink(3.);
                        let active=valid&&kind==Some(i);
                        if active{ui.painter().rect(r,9,style::SELECTED,Stroke::new(1.,Color32::from_rgb(224,115,138)),egui::StrokeKind::Inside);}
                        let ink=if active{ink}else{muted};
                        ui.painter().text(r.center(),egui::Align2::CENTER_CENTER,*label,egui::FontId::proportional(14.),ink);
                    }
                }
                if roomy {ui.add_space(if netflix {18.} else {6.});}
                let layout = if netflix {egui::Layout::top_down(egui::Align::Center)} else {egui::Layout::right_to_left(egui::Align::Center)};
                ui.with_layout(layout, |ui| {
                    let label = if self.resume {"Resume"} else {"Play"};
                    let cta = if netflix {stream_ui::primary(label,width.min(240.),if roomy{52.}else{40.})}
                        else {Button::new(RichText::new(label).strong().color(t.text_on_accent))
                            .fill(accent).corner_radius(8).min_size(vec2(106.,38.))};
                    let play=ui.add_enabled(enabled,cta);
                    if !netflix && ui.add(Button::new("Cancel").frame(false).min_size(vec2(76.,38.))).clicked() {
                        close = true;
                    }
                    submit=enabled&&(play.clicked()||field_enter||(show_card&&ui.input(|i|i.key_pressed(Key::Enter))));
                });
                if ctx.current_pass_index()==0 && ui.min_rect().center().distance(ctx.content_rect().center())>1. {
                    ctx.request_discard("Center resized stream form");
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

use egui::{vec2, Color32, Stroke};
fn check_icon(p:&egui::Painter,c:egui::Pos2){
    let pen=Stroke::new(1.6,Color32::from_rgb(115,211,144));
    p.circle_stroke(c,8.,pen);
    p.add(egui::Shape::line(vec![c+vec2(-4.,0.),c+vec2(-1.,3.),c+vec2(4.,-3.)],pen));
}
fn link_icon(p:&egui::Painter,c:egui::Pos2,color:egui::Color32){
    let pen=Stroke::new(1.6,color);
    for k in [-1.,1.] {
        p.add(egui::Shape::line([(1.,3.),(-1.,3.),(-3.,1.),(-3.,-2.),(1.,-6.),(4.,-7.),(7.,-4.),(6.,-1.),(4.,1.)].map(|(x,y)|c+vec2(x*k,y*k)).to_vec(),pen));
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn clipboard_errors_distinguish_missing_text_empty_invalid_and_unsupported_input() {
        assert_eq!(read_source(Err(arboard::Error::ContentNotAvailable)), Err("VAL-117"));
        assert_eq!(source("  "), Err("VAL-120"));
        assert_eq!(source("https:///"), Err("VAL-118"));
        assert_eq!(source("not a link"), Err("VAL-118"));
        assert_eq!(source("ftp://example.org/movie.mkv"), Err("VAL-119"));
    }

    #[test]
    fn resume_paste_replaces_old_archive_parts_with_one_movie() {
        let ctx = egui::Context::default();
        let mut bar = StreamBar::with_parts("https://a/1.zip\nhttps://b/2.zip", true, false);
        let movie = "https://a/Ghost.Soldier.2026.mkv";
        for frame in 0..4 {
            let mut out = ctx.run_ui(egui::RawInput {
                events: if frame == 2 { vec![egui::Event::Paste(movie.into())] } else { vec![] },
                ..Default::default()
            }, |ui| { bar.show(ui.ctx()); });
            out.textures_delta.clear();
        }
        assert_eq!(bar.input, movie);
        assert!(bar.extra.is_empty());
    }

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
        assert_eq!(bar.extra.len(), 1);
        assert_eq!(format!("{}\n{}", bar.input, bar.extra[0]), links);
        assert!(visible);
    }
    #[test]
    fn invalid_paste_keeps_recovery_inside_the_window() {
        for (skin, multipart) in [("netflix",false), ("netflix",true), ("cnx",false), ("cnx",true)] {
            let tokens = valor_ui::shell_tokens::ShellTokens::from_skin_id(skin);
            let ctx=egui::Context::default();
            let mut bar=StreamBar::default();
            if multipart { bar.extra.push(String::new()); }
            bar.error=Some("VAL-118");
            let screen=egui::Rect::from_min_size(egui::Pos2::ZERO,vec2(360.,400.));
            for frame in 0..4 {
                let mut out=ctx.run_ui(egui::RawInput{screen_rect:Some(screen),..Default::default()},|ui|{bar.show_themed(ui.ctx(), &tokens);});
                out.textures_delta.clear();
                if frame==3 {
                    for label in ["Open a stream","Check the link","+ Add link","Play"] {
                        assert!(out.shapes.iter().any(|s|matches!(&s.shape,egui::Shape::Text(t)
                            if t.galley.text().starts_with(label) && screen.contains(t.pos))),"{label} multipart={multipart}");
                    }
                }
            }
        }
    }

    #[test]
    fn paired_zip_paste() {
        let opaque = "https://a/download/123\nhttps://b/download/456";
        assert_eq!(pasted_link(opaque).unwrap(), opaque);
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
            "https://a\nfile:///tmp/movie.mp4",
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

    #[test]
    fn accepts_signed_r2_zip_url_with_unencoded_space_in_query() {
        // Reproduce the exact Cloudflare R2 URL shape with a literal space in
        // `response-content-disposition=attachment%3B filename%3D%22...zip%22`.
        let r2 = "https://example.r2.cloudflarestorage.com/hub/3d65a1bc?X-Amz-Algorithm=AWS4-HMAC-SHA256&response-content-disposition=attachment%3B filename%3D%22Show.S01P03.zip%22&X-Amz-Signature=abc123";
        let normalized = pasted_link(r2).expect("signed R2 ZIP URL should be accepted");
        assert!(normalized.contains("attachment%3B%20filename%3D"));
        assert!(!normalized.contains(' '));
        assert!(valor_player::remote_zip::url_hints_zip(&normalized));
        // Random trailing text without a query string must still be rejected.
        assert!(pasted_link("https://example.com hello world").is_err());
    }
}
