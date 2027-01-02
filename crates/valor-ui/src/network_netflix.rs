use super::*;

#[allow(clippy::too_many_arguments)]
pub(super) fn button_with_state(
    ui: &mut Ui,
    id: egui::Id,
    glyph: &'static str,
    idle_label: &str,
    busy_label: &str,
    done_label: &str,
    primary: bool,
    busy: bool,
    outcome: Option<bool>,
    t: &ShellTokens,
) -> bool {
    let variant = if primary {
        ButtonVariant::Primary
    } else {
        ButtonVariant::Default
    };
    let resp = net_button(
        ui,
        id,
        Some(glyph),
        idle_label,
        busy_label,
        done_label,
        variant,
        busy,
        outcome,
        t,
        crate::motion::reduced(ui.ctx()),
    );
    !busy && resp.clicked()
}

fn header(ui: &mut Ui, state: &mut ShellState, t: &ShellTokens, action: &mut ShellAction) {
    let width = ui.available_width();
    let enabled = state.settings.valor_share.enabled;
    let status_label = if enabled { "Sharing on" } else { "Sharing off" };
    let status_tone = if enabled {
        StatusTone::Success
    } else {
        StatusTone::Neutral
    };
    let syncing = state.sync_batch.values().any(Option::is_none);
    let outcome = state.sync_outcome();
    let stacked = width < 460.;
    let (row, _) = ui.allocate_exact_size(vec2(width, if stacked { 92. } else { 50. }), Sense::hover());
    let text = ui.painter().layout_no_wrap(crate::tr("Network").into(), FontId::proportional(if stacked {24.} else {28.}), t.text_primary);
    let title = Align2::LEFT_CENTER.anchor_size(row.left_top() + vec2(0.,23.), text.size());
    crate::motion::paint_text_reveal(ui, text, title.min, t.text_primary, 0.);
    paint_status_badge_at(ui.painter(),title.right_center()+vec2(12.,0.),Align2::LEFT_CENTER,status_label,status_tone,t);
    let right = if stacked { row.center().x+62. } else { row.right() };
    let y = row.top()+if stacked {70.} else {23.};
    for (i,(label,glyph,busy)) in [
        ("Open stream","cloud",false),
        ("Sync all","arrows-clockwise",syncing),
        ("Share media","folder-plus",false),
    ].into_iter().enumerate() {
        let center = pos2(right-18.-44.*(2-i) as f32,y);
        let rect = Rect::from_center_size(center,vec2(36.,36.));
        let resp = ui.interact(rect,ui.scope_id().with(("network_action",label)), if busy {Sense::hover()} else {Sense::click()});
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button,!busy,label));
        #[cfg(test)]
        ui.ctx().data_mut(|d|d.insert_temp(egui::Id::unique(("net_test",label)),center));
        let hover = resp.hovered() || resp.has_focus();
        let fill = if i==2 { if hover {t.accent_hover} else {t.accent} }
            else if hover {t.hover_fill} else {t.control_track};
        ui.painter().circle_filled(center,18.,fill);
        let icon = rect.shrink(8.);
        if busy {
            egui::Spinner::new().color(t.text_primary).paint_at(ui,icon);
        } else {
            let name = if i==1 && outcome==Some(true) {"check"} else {glyph};
            crate::icons::paint_asset(ui.painter(),icon,name,if i==1 && outcome==Some(false){t.danger_text}else{t.text_primary});
        }
        let hint = match (i,busy,outcome) {
            (1,true,_)=>"Syncing", (1,false,Some(false))=>"Retry sync",
            (1,false,Some(true))=>"Synced", _=>label,
        };
        if resp.on_hover_text(hint).on_hover_cursor(if busy {CursorIcon::Wait} else {CursorIcon::PointingHand}).clicked() && !busy {
            match i {
                0=>*action=ShellAction::OpenNetworkStreamDialog,
                1=>{state.network_syncing_all=true; *action=ShellAction::SyncAllServers;}
                _=>state.open_share_modal("movies", ""),
            }
        }
    }
}

const TABS: [(usize, &str); 4] = [
    (0, "Sources"),
    (1, "Your server"),
    (3, "Sync Play"),
    (2, "Quality"),
];

fn navigation(ui: &mut Ui, state: &mut ShellState, t: &ShellTokens) {
    let sections = TABS;
    if t.skin.id == "tissuepaper" {
        ui.horizontal_wrapped(|ui| {
            for (id,name) in sections {
                if crate::skins::tissuepaper::pill(ui,t,name,state.network_active_section == id).clicked() {
                    state.network_active_section = id;
                }
            }
        });
        return;
    }
    let full_w = ui.available_width().max(160.);
    let (bar, _) = ui.allocate_exact_size(vec2(full_w, 50.), Sense::hover());
    let p = ui.painter().clone();

    let track = Rect::from_center_size(bar.center(), vec2(full_w.min(448.), bar.height()));
    let slot = track.width() / sections.len() as f32;

    let icons = ["globe", "computer", "screencast", "sliders"];
    let mut active_key = None;
    let mut active_rect = None;

    for (idx, (id, name)) in sections.into_iter().enumerate() {
        let r = Rect::from_min_size(
            pos2(track.left() + idx as f32 * slot, track.top()),
            vec2(slot, track.height()),
        );
        let resp = ui
            .interact(r, ui.scope_id().with(("nf_net_tab", id)), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        if resp.clicked() {
            state.network_active_section = id;
            ui.ctx().request_repaint();
        }
        let selected = state.network_active_section == id;
        resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Tab, true, selected, name));
        if resp.hovered() && !selected {
            p.rect_filled(r, 10, t.hover_fill);
        }
        if resp.has_focus() {
            paint_focus_ring(ui, r, 10, t.accent);
        }
        let ink = if selected || resp.hovered() { t.text_primary } else { t.text_secondary };
        let font = FontId::proportional(if slot < 104. { 12. } else { 14. });
        let icon_space = if slot >= 132. { 26. } else { 0. };
        let label = crate::ui_helpers::truncate_text_exact(&p, name, font.clone(), slot - icon_space - 6.);
        if label != name {
            resp.on_hover_text(name);
        }
        let text = p.layout_no_wrap(label, font, ink);
        let start = r.center() - vec2((text.size().x + icon_space) * 0.5, 0.);
        if icon_space > 0. {
            let icon = Rect::from_center_size(start + vec2(9., 0.), vec2(18., 18.));
            crate::icons::paint_asset(&p, icon, icons[idx], ink);
        }
        p.galley(start + vec2(icon_space, -text.size().y * 0.5), text, ink);
        if selected {
            active_key = Some(idx);
            active_rect = Some(r);
        }
    }

    if let Some(glide_r) = crate::ui_helpers::arke_glide_rect(
        ui,
        egui::Id::unique("valor_network_tabs_glide"),
        active_key,
        active_rect,
        state.settings_reduce_motion,
    ) {

        let mark = Rect::from_center_size(glide_r.center_bottom() - vec2(0., 1.5), vec2(glide_r.width() * 0.72, 3.));
        p.rect_filled(mark, 2, t.accent);
    }
}

pub(super) fn discovery(
    ui: &mut Ui,
    state: &mut ShellState,
    t: &ShellTokens,
    action: &mut ShellAction,
) {
    ui.add_space(14.);
    ui.vertical_centered(|ui| {
        if button_with_state(
            ui,
            ui.scope_id().with("nf_discovery_scan"),
            "magnifying-glass",
            "Scan nearby",
            "Scanning LAN",
            "Scan done",
            false,
            state.network_scanning_lan,
            None,
            t,
        ) {
            request_lan_scan(state);
            *action = ShellAction::DiscoverValorPeers;
        }
    });
}

pub(super) fn render(
    ui: &mut Ui,
    state: &mut ShellState,
    tokens: &ShellTokens,
    textures: &mut LruTextureCache,
    action: &mut ShellAction,
    reset_scroll: bool,
) {
    let mut t = tokens.clone();
    if state.settings.skin_id.eq_ignore_ascii_case("netflix") {
        t = crate::music_eq::palette(tokens, true);
        t.card_fill = Color32::TRANSPARENT;
        t.card_border = Color32::from_rgba_unmultiplied(159, 205, 221, 36);
        t.divider = Color32::from_white_alpha(18);
        t.field_fill = Color32::from_rgb(9, 15, 18);
        t.field_border = Color32::from_rgba_unmultiplied(159, 205, 221, 54);
        t.control_track = Color32::from_white_alpha(17);
        t.hover_fill = Color32::from_rgb(32, 47, 56);
        t.text_secondary = Color32::from_rgb(182, 199, 207);
        t.text_muted = Color32::from_rgb(153, 174, 185);
        t.text_tertiary = t.text_muted;
        t.accent_hover = Color32::from_rgb(249, 31, 42);
    }
    let margin = (ui.available_width() * 0.03).clamp(12., 32.);
    let mut bounds = ui.max_rect().shrink2(vec2(margin, 14.));
    bounds = Rect::from_center_size(
        bounds.center(),
        vec2(bounds.width().min(1220.), bounds.height()),
    );
    let mut page = ui.new_child(egui::UiBuilder::new().max_rect(bounds));
    page.shrink_clip_rect(bounds);
    let ui = &mut page;
    ui.spacing_mut().item_spacing.y = 0.;
    header(ui, state, &t, action);
    if t.skin.id == "tissuepaper" {
        ui.add_space(8.);
        navigation(ui,state,&t);
        ui.add_space(12.);
    } else if bounds.width() >= 870. {
        let rect = Rect::from_center_size(pos2(bounds.center().x+20.,bounds.top()+25.),vec2(420.,50.));
        let mut tabs = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(Layout::top_down(Align::Min)));
        navigation(&mut tabs, state, &t);
    } else {
        navigation(ui, state, &t);
    }
    ui.painter().hline(bounds.x_range(), ui.cursor().top(), Stroke::new(1., t.divider));
    ui.add_space(18.);
    let active = state.network_active_section;
    let slide = crate::netflix_library::tab_slide_transition(
        ui,
        egui::Id::unique("valor_network_tab_slide"),
        TABS.iter()
            .position(|&(id, _)| id == active)
            .unwrap_or_default() as i32,
        state.settings_reduce_motion,
    );
    let body_rect = ui.available_rect_before_wrap();
    let render_net_layer = |ui: &mut Ui,
                            state: &mut ShellState,
                            textures: &mut LruTextureCache,
                            layer_action: &mut ShellAction,
                            sec: usize,
                            dx: f32,
                            opacity: f32| {
        let mut layer_ui = ui.new_child(
            egui::UiBuilder::new()
                .id_salt(("nf_net_layer", sec))
                .max_rect(body_rect.translate(vec2(dx, 0.0))),
        );
        layer_ui.set_clip_rect(body_rect);
        if sec != active {
            layer_ui.disable();
        }
        if opacity < 0.999 {
            layer_ui.set_opacity(opacity);
        }
        let scroll_id = (
            "network_content",
            sec,
            sec == 0 && state.network_browsing_server_id.is_some(),
        );
        if reset_scroll && sec == active {
            let id = layer_ui.make_persistent_id(scroll_id).with("arke_set_y");
            ui.ctx().data_mut(|data| data.insert_temp(id, 0_f32));
        }
        crate::ui_helpers::slim_vscroll(&mut layer_ui, scroll_id, |ui| {
            ui.spacing_mut().item_spacing.y = 0.;
            ui.set_width((ui.available_width() - 16.).max(240.));
            section(ui, state, &t, textures, layer_action, sec);
            ui.add_space(20.);
        });
    };
    if let Some(out) = slide.outgoing {
        let mut dummy = ShellAction::None;
        render_net_layer(
            ui,
            state,
            textures,
            &mut dummy,
            TABS[out.tab as usize].0,
            out.dx,
            out.opacity,
        );
    }
    let inc = slide.incoming;
    render_net_layer(
        ui,
        state,
        textures,
        action,
        TABS[inc.tab as usize].0,
        inc.dx,
        inc.opacity,
    );
}
