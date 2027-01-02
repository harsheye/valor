use super::*;
use crate::shell_state::LibrarySubView;
use crate::view_models::LibraryTab;

const PAGES: [(&str, NavItem, Option<LibraryTab>); 7] = [
    ("Home", NavItem::Home, None),
    ("Movies", NavItem::Library, Some(LibraryTab::Movies)),
    ("Series", NavItem::Library, Some(LibraryTab::Series)),
    ("Music", NavItem::Music, None),
    ("Videos", NavItem::Library, Some(LibraryTab::Videos)),
    ("Playlists", NavItem::Library, Some(LibraryTab::Playlists)),
    ("History", NavItem::History, None),
];

fn active(state: &ShellState, nav: NavItem, tab: Option<LibraryTab>) -> bool {
    state.selected_nav == nav && state.selected_folder.is_none()
        && tab.is_none_or(|t| state.library_tab == t && state.library_subview == LibrarySubView::Category)
}

fn tab_button(ui: &mut Ui, rect: Rect, title: &str, selected: bool, t: &ShellTokens) -> bool {
    let response = ui.interact(rect, ui.scope_id().with(("tissuepaper_nav", title)), Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    let color = if selected || response.hovered() || response.has_focus() { t.text_primary } else { t.text_secondary };
    if response.hovered() || response.has_focus() {
        ui.painter().rect_filled(rect, radii::CONTROLS, t.hover_fill);
    }
    if title == "Search" {
        crate::icons::paint_asset(ui.painter(), Rect::from_center_size(rect.center(), vec2(18.,18.)), "search", color);
    } else {
        let label = ui.painter().text(rect.center(), Align2::CENTER_CENTER, crate::tr(title),
            FontId::proportional(typography::NAV_ITEM), color);
        if selected {
            ui.painter().hline(label.x_range(), label.bottom()+6., Stroke::new(2.,t.accent));
        }
    }
    response.clicked()
}

pub(super) fn header(ui: &mut Ui, bar: Rect, state: &mut ShellState, t: &ShellTokens, action: &mut ShellAction) {
    let drag = ui.interact(bar.shrink(6.), ui.scope_id().with("tissuepaper_drag"), Sense::click_and_drag());
    if drag.drag_started_by(egui::PointerButton::Primary) {
        ui.ctx().send_viewport_cmd(egui::ViewportCommand::StartDrag);
    }
    if drag.double_clicked() { *action = ShellAction::ToggleMaximizeWindow; }
    let y = bar.center().y;
    let mut x = bar.left() + if cfg!(target_os="macos") { 80. } else { spacing::PAD_16 };
    let more = Rect::from_center_size(Pos2::new(x+16.,y),vec2(32.,32.));
    if tab_button(ui,more,"•••",false,t) {
        state.file_menu_pos = more.left_bottom();
        state.recent_submenu_open = false;
        state.toggle_popup(ActivePopupMenu::File);
    }
    x += 40.;
    let width = ui.painter().layout_no_wrap(crate::tr("Settings").into(),FontId::proportional(typography::NAV_ITEM),t.text_primary).size().x + spacing::PAD_24;
    let settings = Rect::from_center_size(Pos2::new(bar.right()-20.-width*0.5,y),vec2(width,36.));
    let search = Rect::from_center_size(settings.left_center()-vec2(24.,0.),vec2(36.,36.));
    if tab_button(ui,settings,"Settings",state.in_settings() || state.selected_nav == NavItem::Servers || state.library_subview == LibrarySubView::Folders,t) {
        state.toggle_settings();
    }
    if tab_button(ui,search,"Search",false,t) {
        state.request_search_focus = true;
        state.search_dropdown_dismissed = false;
        state.toggle_popup(ActivePopupMenu::SmallSearch);
    }
    let widths = PAGES.map(|(name,_,_)| ui.painter().layout_no_wrap(crate::tr(name).into(),FontId::proportional(typography::NAV_ITEM),t.text_primary).size().x + spacing::PAD_24);
    let mut choice = None;
    if x + widths.iter().sum::<f32>() > search.left() {
        let title = PAGES.iter().find(|(_,n,tab)|active(state,*n,*tab)).map_or("Browse",|p|p.0);
        let rect = Rect::from_center_size(Pos2::new(x+48.,y),vec2(96.,36.));
        ui.scope_builder(egui::UiBuilder::new().max_rect(rect),|ui| {
            ui.menu_button(crate::tr(title),|ui| {
                for (name,n,tab) in PAGES {
                    if ui.selectable_label(active(state,n,tab),crate::tr(name)).clicked() {
                        choice = Some((n,tab));
                        ui.close();
                    }
                }
            });
        });
    } else {
        for ((name,n,tab),width) in PAGES.into_iter().zip(widths) {
            let r = Rect::from_center_size(Pos2::new(x+width*0.5,y),vec2(width,36.));
            if tab_button(ui,r,name,active(state,n,tab),t) { choice = Some((n,tab)); }
            x += width;
        }
    }
    if let Some((nav,tab)) = choice {
        vlc::select_page(ui.ctx(),state,nav,tab);
        *action = ShellAction::SelectNav(nav);
    }
}

pub(super) fn sidebar(ui: &mut Ui, body: Rect, state: &mut ShellState, t: &ShellTokens, icons: &IconRegistry) -> Rect {
    let compact = body.width() < 740.;
    let width = if compact { 52. } else { (body.width()*0.20).clamp(176.,240.) };
    let rail = Rect::from_min_size(body.min,vec2(width,body.height()));
    let mut side = ui.new_child(egui::UiBuilder::new().max_rect(rail.shrink2(vec2(8.,16.))));
    egui::ScrollArea::vertical().id_salt("tissuepaper_settings").show(&mut side,|ui| {
        let categories = crate::settings_page::SETTINGS_CATEGORIES;
        for (i,(name,icon)) in [("Network","globe"),("Folders","folder")].into_iter()
            .chain(categories.iter().map(|c|(c.title,c.icon))).enumerate() {
            let selected = match i {
                0 => state.selected_nav == NavItem::Servers,
                1 => state.selected_nav == NavItem::Library,
                _ => state.in_settings() && state.settings_section == i-2,
            };
            let (r,response) = ui.allocate_exact_size(vec2(ui.available_width(),36.),Sense::click());
            if selected || response.hovered() || response.has_focus() {
                ui.painter().rect_filled(r, radii::CONTROLS, if selected {t.card_fill} else {t.hover_fill});
            }
            icons.paint_icon(ui,icon,Rect::from_center_size(r.left_center()+vec2(18.,0.),vec2(16.,16.)),
                if selected {t.accent} else {t.text_secondary});
            if !compact {
                ui.painter().text(r.left_center()+vec2(36.,0.),Align2::LEFT_CENTER,crate::tr(name),FontId::proportional(typography::BODY),if selected {t.text_primary} else {t.text_secondary});
            }
            if response.on_hover_cursor(CursorIcon::PointingHand).on_hover_text(crate::tr(name)).clicked() {
                match i {
                    0 => vlc::select_page(ui.ctx(),state,NavItem::Servers,None),
                    1 => {
                        vlc::select_page(ui.ctx(),state,NavItem::Library,None);
                        state.library_subview = LibrarySubView::Folders;
                        ui.ctx().data_mut(|d|d.insert_temp(egui::Id::unique("valor_this_pc_main_view"),true));
                    }
                    _ => {
                        state.open_settings();
                        state.settings_section = i-2;
                        state.settings_search.clear();
                    }
                }
            }
        }
    });
    ui.painter().vline(rail.right(),rail.y_range(),Stroke::new(1.,t.divider));
    Rect::from_min_max(rail.right_top(),body.max)
}

#[test]
fn tissuepaper_navigation_and_player_registration() {
    let ctx = egui::Context::default();
    let t = ShellTokens::from_skin_id("tissuepaper");
    assert_eq!(t.window_bg, Color32::BLACK);
    assert_eq!(t.accent, Color32::from_rgb(128,229,206));
    assert!(t.skin.shell_layout.show_hero_banner);
    assert_eq!(crate::skins::get_skin("tissuepaper").unwrap().id(),"tissuepaper");
    assert_eq!(crate::skins::get_skin("vlc").unwrap().id(),"vlc");
    let mut state = ShellState::new();
    state.settings.skin_id = "tissuepaper".into();
    state.settings_reduce_motion = true;
    let icons = IconRegistry::new();
    let renderer = ShellRenderer::new(&t,&icons);
    let mut cache = crate::texture_cache::LruTextureCache::new();
    let mut frame = |events| {
        let mut frame = ctx.run_ui(egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO,vec2(1100.,800.))),
            events,..Default::default()
        },|ui| {
            renderer.show_with_data(ui,&mut state,0,0,&[],&[],&[],&Default::default(),&mut cache);
        });
        frame.textures_delta.clear();
        frame
    };
    for label in ["Movies","Series","Videos","Playlists","History","Settings","Network","Playback","Home"] {
        frame(vec![]);
        let pos = frame(vec![]).shapes.into_iter().filter_map(|s| match s.shape {
            egui::Shape::Text(t) if t.galley.text()==label => Some(t.pos+t.galley.size()*0.5),
            _ => None
        }).min_by(|a,b|a.y.total_cmp(&b.y)).unwrap_or_else(||panic!("Missing {label}"));
        for pressed in [true,false] {
            frame(vec![egui::Event::PointerMoved(pos),egui::Event::PointerButton {
                pos,button:egui::PointerButton::Primary,pressed,modifiers:Default::default()
            }]);
        }
    }
    assert_eq!(state.selected_nav, NavItem::Home);
}
