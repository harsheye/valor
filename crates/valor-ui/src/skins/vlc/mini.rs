use super::{fonts::inter_regular, icons::draw_svg_icon, tokens::VlcThemeTokens};
use egui::*;
use valor_player::PlayerSnapshot;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AddOption {
    File,
    Library,
    Remote,
    SavePlaylist,
}

#[derive(Default)]
pub struct Actions {
    pub close: bool,
    pub open: bool,
    pub toggle: bool,
    pub prev: bool,
    pub next: bool,
    pub lists: bool,
    pub jump: Option<usize>,
    pub seek: Option<f64>,
    pub clear: bool,
    pub add: bool,
    pub add_option: Option<AddOption>,
    pub sort: bool,
    pub reorder: Option<(usize, usize)>,
}
pub fn video(card: Rect) -> Rect {
    let w = card.width() - 16.;
    Rect::from_min_size(
        card.left_bottom() + vec2(8., -120. - (w * 9. / 16.).round()),
        vec2(w, (w * 9. / 16.).round()),
    )
}
pub fn controls(
    ui: &mut Ui,
    card: Rect,
    tk: &VlcThemeTokens,
    s: &PlayerSnapshot,
    title: &str,
    playing: bool,
    hot: bool,
) -> Actions {
    let mut a = Actions::default();
    let v = video(card);
    let q = v.top() - card.top() - 8.;
    let p = ui.painter().clone();
    let button = |name: &str, c: Pos2, size: f32, color: Color32| {
        let r = Rect::from_center_size(c, Vec2::splat(size.max(30.)));
        let h = ui
            .interact(r, ui.scope_id().with(name), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        draw_svg_icon(
            &p,
            c,
            size,
            if h.hovered() { tk.accent_main } else { color },
            name,
        );
        h.clicked()
    };
    p.rect_stroke(v, 6, Stroke::new(2., tk.bg_b2), StrokeKind::Inside);
    let ended = s.state == valor_player::PlaybackState::Finished;
    if hot || ended {
        p.rect_filled(v, 6, Color32::from_black_alpha(153));
        let dx = (v.width() / 5.).min(75.);
        let size = 42.86f32.min(dx);
        a.close = button("close", v.min + vec2(28., 28.), 24., Color32::WHITE);
        a.open = button("open", v.right_top() + vec2(-29., 28.), 24., Color32::WHITE);
        a.toggle = button(
            if playing {
                "pause"
            } else if ended {
                "replay"
            } else {
                "play"
            },
            v.center(),
            size,
            Color32::WHITE,
        );
        a.prev = button("previous", v.center() - vec2(dx, 0.), size, Color32::WHITE);
        a.next = button("next", v.center() + vec2(dx, 0.), size, Color32::WHITE);
    }
    let bar = Rect::from_min_size(v.left_bottom() + vec2(0., 4.), vec2(v.width(), 16.));
    p.rect_filled(bar, 6, tk.bg_b2);
    let inner = bar.shrink(2.);
    if s.duration_secs > 0. {
        let h = ui.interact(bar, ui.scope_id().with("seek"), Sense::click_and_drag());
        let x =
            inner.left() + inner.width() * (s.position_secs / s.duration_secs).clamp(0., 1.) as f32;
        if x > inner.left() {
            p.rect_filled(
                Rect::from_min_max(inner.min, pos2(x, inner.bottom())),
                4,
                tk.bg_accent_bright,
            );
        }
        if hot || h.dragged() {
            p.rect_filled(
                Rect::from_center_size(
                    pos2(
                        x.clamp(inner.left() + 4., inner.right() - 4.),
                        inner.center().y,
                    ),
                    vec2(8., 12.),
                ),
                4,
                tk.accent_main,
            );
        }
        if let Some(pt) = h
            .interact_pointer_pos()
            .filter(|_| h.clicked() || h.dragged())
        {
            a.seek = Some(
                ((pt.x - inner.left()) / inner.width()).clamp(0., 1.) as f64 * s.duration_secs,
            );
        }
    }
    let label = |at: Pos2, text: &str, w: f32| {
        let f = inter_regular(16.);
        p.text(
            at,
            Align2::LEFT_CENTER,
            crate::ui_helpers::truncate_text_exact(&p, text, f.clone(), w),
            f,
            tk.fg_a1,
        );
    };
    let remote = s.path.as_deref().is_some_and(valor_player::is_network_source);
    let folder = s
        .path
        .as_ref()
        .filter(|_| !remote)
        .and_then(|f| f.parent()?.file_name()?.to_str())
        .unwrap_or("");
    let artist = title.split_once(" - ").map_or(folder, |(artist, _)| artist);
    let has_meta = !folder.is_empty() || !artist.is_empty();
    let lists_icon = if q > 0. { "lists-active" } else { "lists" };
    if has_meta {
        let mut origin = card.left_bottom() + vec2(16., -68.);
        if remote {
            draw_svg_icon(&p, origin + vec2(9., 0.), 18., tk.accent_main, "streaming");
            origin.x += 24.;
        }
        label(origin, title, (card.right() - origin.x - 16.).max(1.));
        let mut at = card.left_bottom() + vec2(16., -28.);
        let space = (card.width() - 84.) / 2.;
        for (name, text) in [("folder", folder), ("artist", artist)] {
            if text.is_empty() {
                continue;
            }
            draw_svg_icon(&p, at + vec2(12., 0.), 24., tk.fg_a1, name);
            label(at + vec2(32., 0.), text, (space - 40.).max(1.));
            at.x += (52.
                + p.layout_no_wrap(text.into(), inter_regular(16.), tk.fg_a1)
                    .size()
                    .x)
                .min(space);
        }
        a.lists = button(lists_icon, card.max - vec2(31., 28.), 24., tk.fg_a1);
    } else {
        // Single compact row: streaming icon + ellipsized title + queue icon aligned on one line.
        let row_y = card.bottom() - 48.;
        let lists_pos = pos2(card.right() - 31., row_y);
        let mut origin = pos2(card.left() + 16., row_y);
        if remote {
            draw_svg_icon(&p, origin + vec2(9., 0.), 18., tk.accent_main, "streaming");
            origin.x += 24.;
        }
        let max_title_w = (lists_pos.x - 24. - origin.x).max(1.);
        label(origin, title, max_title_w);
        a.lists = button(lists_icon, lists_pos, 24., tk.fg_a1);
    }
    if q > 0. {
        let head = Rect::from_min_size(card.min, vec2(card.width(), 58.));
        p.rect_filled(
            head,
            CornerRadius {
                nw: 14,
                ne: 14,
                sw: 0,
                se: 0,
            },
            tk.bg_a5,
        );
        p.text(
            head.center(),
            Align2::CENTER_CENTER,
            "Queue",
            inter_regular(16.),
            tk.fg_a1,
        );
        let y = head.bottom() + 25.;
        let secs: u64 = s.queue.iter().filter_map(|e| e.duration_secs).sum();
        p.text(
            pos2(card.left() + 16., y),
            Align2::LEFT_CENTER,
            format!(
                "{} items - {}:{:02}:{:02}",
                s.queue.len(),
                secs / 3600,
                secs / 60 % 60,
                secs % 60
            ),
            inter_regular(14.),
            tk.fg_a2,
        );
        a.sort = button("sort", pos2(card.right() - 108., y), 24., tk.fg_a1);
        a.clear = button("remove", pos2(card.right() - 68., y), 24., tk.fg_a1);
        let add_r = Rect::from_center_size(pos2(card.right() - 28., y), Vec2::splat(30.));
        let add_resp = ui
            .interact(add_r, ui.scope_id().with("add"), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        draw_svg_icon(
            &p,
            add_r.center(),
            24.,
            if add_resp.hovered() { tk.accent_main } else { tk.fg_a1 },
            "add",
        );
        a.add = add_resp.clicked();
        let appearance = if tk.fg_1.r() < 128 { "light" } else { "dark" };
        let pal = super::tokens::VlcPalette::resolve(ui.ctx(), appearance, tk.accent_main);
        Popup::menu(&add_resp)
            .frame(super::bar::menu_frame(&pal))
            .show(|ui| {
                super::bar::menu_style(ui);
                ui.set_width(204.);
                if super::bar::icon_menu_item(
                    ui,
                    "Add File…",
                    super::icons::VlcIcon::File,
                    pal.icon_default,
                    "",
                ) {
                    a.add_option = Some(AddOption::File);
                }
                if super::bar::icon_menu_item(
                    ui,
                    "Add from Library",
                    super::icons::VlcIcon::Folder,
                    pal.icon_default,
                    "",
                ) {
                    a.add_option = Some(AddOption::Library);
                }
                if super::bar::icon_menu_item(
                    ui,
                    "Add from Remote Media…",
                    super::icons::VlcIcon::Network,
                    pal.icon_default,
                    "",
                ) {
                    a.add_option = Some(AddOption::Remote);
                }
                if !s.queue.is_empty()
                    && super::bar::icon_menu_item(
                        ui,
                        "Save as Playlist…",
                        super::icons::VlcIcon::Playlist,
                        pal.accent,
                        "",
                    )
                {
                    a.add_option = Some(AddOption::SavePlaylist);
                }
            });
        let list = Rect::from_min_max(
            pos2(card.left() + 16., y + 25.),
            v.right_top() - vec2(8., 12.),
        );
        let mut child = ui.new_child(UiBuilder::new().max_rect(list));
        ScrollArea::vertical().show(&mut child, |ui| {
            ui.spacing_mut().item_spacing.y = 12.;
            let first = ui.cursor().top();
            for (i, e) in s.queue.iter().enumerate() {
                let (r, h) =
                    ui.allocate_exact_size(vec2(ui.available_width(), 32.), Sense::click());
                let col = if i == s.queue_index {
                    tk.accent_main
                } else {
                    tk.fg_a1
                };
                let handle = ui.interact(Rect::from_min_size(r.min, vec2(30.,32.)),
                    ui.scope_id().with(("move",s.token,i)), Sense::drag()).on_hover_cursor(CursorIcon::Grab);
                let p = ui.painter();
                if handle.dragged() || handle.drag_stopped() {
                    if let Some(pos) = ui.input(|i| i.pointer.latest_pos()) {
                        let to = (((pos.y-first-16.)/44.).round() as usize).min(s.queue.len()-1);
                        let y = first + to as f32 * 44. + if to > i {32.} else {0.};
                        p.hline(r.x_range(), y, Stroke::new(2.,tk.accent_main));
                        if handle.drag_stopped() && to != i && list.contains(pos) {
                            a.reorder = Some((i,to));
                        }
                    }
                }
                if h.hovered() {
                    p.rect_filled(r, 4, tk.bg_a1);
                }
                draw_svg_icon(p, r.left_center() + vec2(12., 0.), 24., col, "move");
                let f = inter_regular(14.);
                let title = if e.title.is_empty() {
                    e.path.file_name().unwrap_or_default().to_string_lossy()
                } else {
                    e.title.as_str().into()
                };
                let dx = if valor_player::is_network_source(&e.path) {
                    draw_svg_icon(p,r.left_center()+vec2(43.,0.),18.,tk.accent_main,"streaming");
                    58.
                } else {34.};
                p.text(
                    r.left_center() + vec2(dx, 0.),
                    Align2::LEFT_CENTER,
                    crate::ui_helpers::truncate_text_exact(p, &title, f.clone(), r.width() - dx - 60.),
                    f.clone(),
                    col,
                );
                if let Some(d) = e.duration_secs {
                    p.text(
                        r.right_center(),
                        Align2::RIGHT_CENTER,
                        format!("{}:{:02}", d / 60, d % 60),
                        f,
                        col,
                    );
                }
                if h.clicked() {
                    a.jump = Some(i);
                }
            }
        });
    }
    a
}

#[test]
fn mini_pointer_actions_and_reorder() {
    let ctx=Context::default();
    super::fonts::install_vlc_fonts(&ctx);
    let mut s=PlayerSnapshot{duration_secs:100.,..Default::default()};
    for i in 0..3 {
        s.queue.push(valor_player::PlayerQueueEntry{title:format!("Item {i}"),path:format!("item{i}.mp4").into(),duration_secs:Some(100)});
    }
    let frame=|pos:Pos2,pressed:Option<bool>| {
        let card=Rect::from_min_size(Pos2::ZERO,vec2(391.,690.));
        let mut input=RawInput{screen_rect:Some(card),..Default::default()};
        input.events.push(Event::PointerMoved(pos));
        if let Some(pressed)=pressed {
            input.events.push(Event::PointerButton{pos,button:PointerButton::Primary,pressed,modifiers:Modifiers::NONE});
        }
        let mut result=Actions::default();
        let mut output=ctx.run_ui(input,|ui| {
            result=controls(ui,card,&VlcThemeTokens::DARK,&s,"Item 0",true,true);
        });
        output.textures_delta.clear();
        result
    };
    frame(Pos2::ZERO,None);
    let click=|x,y| {
        let pos=pos2(x,y);
        frame(pos,None);
        frame(pos,Some(true));
        frame(pos,Some(false))
    };
    assert!(click(36.,387.).close);
    assert!(click(354.,387.).open);
    assert!(click(196.,464.).toggle);
    assert!(click(121.,464.).prev);
    assert!(click(271.,464.).next);
    assert!(click(360.,662.).lists);
    assert!(click(283.,83.).sort);
    assert!(click(323.,83.).clear);
    assert!(click(363.,83.).add);
    assert_eq!(click(105.,168.).jump,Some(1));
    assert!((click(196.,582.).seek.unwrap()-50.).abs()<1.);
    frame(pos2(27.,124.),None);
    frame(pos2(27.,124.),Some(true));
    frame(pos2(27.,212.),None);
    assert_eq!(frame(pos2(27.,212.),Some(false)).reorder,Some((0,2)));
}
