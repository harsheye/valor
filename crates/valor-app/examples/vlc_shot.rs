use eframe::egui;
use std::path::PathBuf;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};
use valor_ui::skins::vlc::gallery::{render_gallery, GalleryState};
struct ShotApp {
    mode: String,
    gallery: GalleryState,
    frames: u32,
    requested: bool,
    done: Arc<AtomicBool>,
    scroll_y: Option<f32>,
    out_path: PathBuf,
}

impl eframe::App for ShotApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let skin = if self.mode.starts_with("paper-") { "tissuepaper" } else { "vlc" };
        valor_ui::icons::Icon::set_theme(ui.ctx(), skin);
        self.frames += 1;
        valor_ui::skins::vlc::fonts::install_vlc_fonts(ui.ctx());

        if self.done.load(Ordering::SeqCst) {
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
            return;
        }

        if let Some(sy) = self.scroll_y {
            ui.ctx()
                .data_mut(|d| d.insert_temp(egui::Id::unique("vlc_shot_scroll_y"), sy));
        }

        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(egui::Color32::from_rgb(0x05, 0x05, 0x05)))
            .show(ui, |ui| match self.mode.as_str() {
                "shortcuts"|"context"=>valor_ui::skins::vlc::gallery::render_panel_sample(ui,&self.mode),
                "quit"=>{valor_ui::playback_dialog::vlc_confirm_quit(ui.ctx(),valor_ui::skins::vlc::tokens::VlcThemeTokens::DARK,384.);}
                m if matches!(m,"customize" | "queue" | "bookmarks" | "chapters") || m.starts_with("tracks-") || m.starts_with("quick-") => valor_ui::skins::vlc::gallery::render_panel_sample(ui, &self.mode),
                "paper-player"|"mini"|"mini-hover"|"mini-ended"|"mini-queue"|"mini-queue-hover"|"mini-remote"|"player"|"player-customize"|"player-remote"|"player-fs"|"about"=>{
                    let id=egui::Id::unique("player_sample_art");
                    let tex=ui.data(|d|d.get_temp::<egui::TextureHandle>(id)).unwrap_or_else(||{
                        let art=image::load_from_memory(include_bytes!("../../valor-ui/assets/vlc/images/6b15ac5ab68a43557d24836ab39407fb95bc14ea.png")).unwrap().into_rgba8();
                        let tex=ui.ctx().load_texture("art",egui::ColorImage::from_rgba_unmultiplied([art.width() as usize,art.height() as usize],&art),Default::default());
                        ui.data_mut(|d|d.insert_temp(id,tex.clone()));
                        tex
                    });
                    if self.mode == "paper-player" {
                        let snapshot = valor_player::PlayerSnapshot {
                            token: 1,
                            path: Some("Moon.mp4".into()),
                            title: Some("Moon".into()),
                            state: valor_player::PlaybackState::Paused,
                            volume: 75.,
                            speed: 1.,
                            duration_secs: 5400.,
                            position_secs: 1230.,
                            ..Default::default()
                        };
                        let mut player = valor_ui::player_ui::PlayerUiState::default();
                        player.player_skin = skin.into();
                        let tokens = valor_ui::shell_tokens::ShellTokens::from_skin_id(skin);
                        let shape = egui::Shape::image(tex.id(),ui.max_rect(),
                            egui::Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(1.,1.)),egui::Color32::WHITE);
                        let mut send = |_| {};
                        let mut controller = valor_ui::player_controller::PlayerController::new(
                            &snapshot,&tokens,Some(shape),&mut player,None,&mut send);
                        valor_ui::skins::SkinHost::render(ui,skin,&mut controller);
                        assert_eq!(player.mounted_skin_id,skin);
                    } else if self.mode.starts_with("mini"){
                        use valor_ui::skins::vlc::{tokens,mini};
                        let tk=tokens::VlcPalette::resolve(ui.ctx(),"dark",tokens::raw::DARK_ACCENT_MAIN).tokens;
                        let card=ui.max_rect();
                        ui.painter().rect_filled(card,14,tk.bg_a3);
                        ui.painter().image(tex.id(),mini::video(card),egui::Rect::from_min_max(egui::Pos2::ZERO,egui::pos2(1.,1.)),egui::Color32::WHITE);
                        let mut snap=valor_player::PlayerSnapshot::default();
                        snap.path=Some("/S01/The Wand_S01E11.mp4".into());snap.position_secs=96.;snap.duration_secs=371.;
                        for i in 11..15{snap.queue.push(valor_player::PlayerQueueEntry{path:Default::default(),title:format!("The Wand_S01E{i}.mp4"),duration_secs:Some(1386)});}
                        let mut title="The Wand_S01E11.mp4";
                        if self.mode=="mini-ended" {
                            snap.state=valor_player::PlaybackState::Finished;
                            snap.position_secs=snap.duration_secs;
                        }
                        if self.mode=="mini-remote" {
                            title="A very long remote media title that should truncate without overlapping the other controls.mp4";
                            snap.path=Some("https://example.invalid/video.mp4".into());
                            snap.queue[0].path=snap.path.clone().unwrap();
                            snap.queue[0].title=title.into();
                        }
                        mini::controls(ui,card,&tk,&snap,title,self.mode=="mini-hover",self.mode.ends_with("hover"));
                    }else if matches!(self.mode.as_str(),"player-remote"|"player-fs"|"about"){
                        valor_ui::skins::vlc::gallery::render_player_variant_sample(ui,&self.mode,tex.id());
                    }else{valor_ui::skins::vlc::gallery::render_player_sample(ui,self.mode=="player-customize",tex.id());}
                }
                "history"|"history-confirm"|"toast"|"folders-nested"|"series-back"=>{
                    use valor_ui::{shell::ShellRenderer,shell_state::{ShellState,NavItem},shell_tokens::ShellTokens,icons::IconRegistry,texture_cache::LruTextureCache};
                    use valor_core::models::WatchSession;
                    use chrono::Utc;
                    let mut state=ShellState::new();
                    state.settings.skin_id="vlc".into();
                    state.settings.trakt_access_token="sample-connected".into();
                    state.settings_reduce_motion=true;
                    let shell_tokens = ShellTokens::from_skin_id("vlc");
                    let icon_registry = IconRegistry::new();
                    let renderer = ShellRenderer::new(&shell_tokens, &icon_registry);
                    let mut textures=LruTextureCache::new();
                    let now=Utc::now();
                    let sessions=[
                        WatchSession{id:"s1".into(),fingerprint:"fp1".into(),collection_id:None,item_title:"Night Crossing".into(),start_time:now-chrono::Duration::minutes(35),end_time:now-chrono::Duration::minutes(12),start_pos_secs:0.,end_pos_secs:1380.,completed:false,stopped_early:true},
                        WatchSession{id:"s2".into(),fingerprint:"fp2".into(),collection_id:None,item_title:"The Wand S01E11".into(),start_time:now-chrono::Duration::hours(2),end_time:now-chrono::Duration::hours(1),start_pos_secs:0.,end_pos_secs:3600.,completed:true,stopped_early:false},
                    ];
                    match self.mode.as_str() {
                        "history"|"history-confirm"=>{
                            state.selected_nav=NavItem::History;
                            state.history_ui.clear_confirm_open=self.mode=="history-confirm";
                            let _ = valor_ui::history::render_history_page(ui,&mut textures,&mut state,&sessions,&[]);
                        }
                        "toast"=>{
                            state.selected_nav=NavItem::Home;
                            state.notify("Trakt sync failed","Saved locally. Retry when connected.");
                            renderer.show_with_data(ui,&mut state,0,0,&[],&[],&[],&Default::default(),&mut textures);
                            renderer.show_notices(ui,&mut state);
                        }
                        "folders-nested"=>{
                            state.selected_nav=NavItem::Scans;
                            state.selected_folder=Some(std::path::PathBuf::from("/Media/Movies/Sci-Fi/2026"));
                            state.add_folder("/Media/Movies".into());
                            renderer.show_with_data(ui,&mut state,0,0,&[],&[],&[],&Default::default(),&mut textures);
                        }
                        "series-back"=>{
                            state.selected_nav=NavItem::Library;
                            let id=egui::Id::unique("series_back_art");
                            let tex=ui.data(|d|d.get_temp::<egui::TextureHandle>(id)).unwrap_or_else(||{
                                let art=image::load_from_memory(include_bytes!("../../valor-ui/assets/vlc/images/6b15ac5ab68a43557d24836ab39407fb95bc14ea.png")).unwrap().into_rgba8();
                                let tex=ui.ctx().load_texture("art",egui::ColorImage::from_rgba_unmultiplied([art.width() as usize,art.height() as usize],&art),Default::default());
                                ui.data_mut(|d|d.insert_temp(id,tex.clone()));
                                tex
                            });
                            valor_ui::skins::vlc::gallery::render_page_back_sample(ui, "All series", tex.id());
                        }
                        _=>{}
                    }
                }
                "gallery" => render_gallery(ui, &mut self.gallery),
                _ => {
                    use valor_ui::{shell::ShellRenderer,shell_state::{ShellState,NavItem},shell_tokens::ShellTokens,icons::IconRegistry,texture_cache::LruTextureCache};
                    let mut state=ShellState::new();state.settings.skin_id=skin.into();state.selected_nav=NavItem::Home;state.settings_reduce_motion=true;
                    match self.mode.as_str() {
                        "paper-home" => {}
                        "paper-history" => state.selected_nav=NavItem::History,
                        "paper-network" => state.selected_nav=NavItem::Servers,
                        "paper-settings" => {state.open_settings(); state.settings_section=0;}
                        "paper-downloads" => {
                            state.selected_nav = NavItem::Library;
                            state.add_folder("/Downloads".into());
                            state.selected_folder = Some("/Downloads".into());
                        }
                        "paper-series" => {
                            state.selected_nav = NavItem::Library;
                            state.library_tab_user_picked = true;
                            state.library_tab = LibraryTab::Series;
                        }
                        "paper-videos" | "paper-movies" => {
                            state.selected_nav=NavItem::Library;
                            state.library_tab_user_picked=true;
                            state.library_tab=if self.mode=="paper-videos" {LibraryTab::Videos} else {LibraryTab::Movies};
                        }
                        #[cfg(debug_assertions)]
                        "paper-music" => {
                            state.selected_nav=NavItem::Music;
                            ShellRenderer::new(&ShellTokens::from_skin_id(skin),&IconRegistry::new()).show_with_music(ui,&mut state,0,0,&[],&[],&[],&Default::default(),&mut LruTextureCache::new(),None,|ui,s|valor_app::shell_app::render_vlc_music_sample(ui,s,&[]));
                            return;
                        }
                        "sources" | "server" | "sync" | "quality" => {
                            state.selected_nav = NavItem::Servers;
                            state.network_active_section = match self.mode.as_str() { "server"=>1, "quality"=>2, "sync"=>3, _=>0 };
                        }
                        mode if mode.ends_with("-shell") && mode != "global-shell" => {
                            state.music_search=vec![("The Wand   ·   Soundtrack".into(),"track.mp3".into())];
                            state.add_folder("/Movies".into());
                        }
                        mode => {
                            state.open_settings();
                            state.settings_section = match mode {
                                "playback"|"controls"=>0, "video"|"performance"=>1, "audio"=>2,
                                "subtitles"=>3, "recording"|"network"=>4, "library"=>5,
                                "extensions"=>6, "permissions"=>8, _=>7,
                            };
                        }
                    }
                    use valor_core::models::{MediaItem,Collection};
                    use chrono::Utc;
                    use valor_ui::view_models::LibraryTab;
    fn sample_item(id: &str, title: &str, fp: &str, path: &str) -> MediaItem {
        let now = Utc::now();
        MediaItem {
            peer_metadata: None,
            id: id.into(),
            file_path: path.into(),
            title: title.into(),
            size_bytes: 2_500_000_000,
            duration: 5400.0,
            width: Some(1920),
            height: Some(1080),
            video_codec: Some("h264".into()),
            audio_codec: Some("aac".into()),
            is_hdr: false,
            fingerprint: fp.into(),
            series_id: None,
            season_number: None,
            episode_number: None,
            is_missing: false,
            created_at: now,
            updated_at: now,
        }
    }


                    let mut clip=sample_item("c","Clip","c","/Movies/clip.mp4");clip.duration=25.;
                    if self.mode=="paper-downloads" {clip.file_path="/Downloads/clip.mp4".into();}
                    let mut items=vec![clip,sample_item("m","Moon","m","/Movies/Moon.2009.mp4")];
                    if self.mode=="paper-series" {
                        let mut episode=sample_item("s","River","s","/Shows/River.S01E01.mp4");
                        episode.series_id=Some("River".into());
                        episode.season_number=Some(1);
                        episode.episode_number=Some(1);
                        items.push(episode);
                    }
                    if matches!(self.mode.as_str(),"playlists-shell"|"videos-shell"){
                        state.selected_nav=NavItem::Library;state.library_tab_user_picked=true;
                        state.library_tab=if self.mode=="playlists-shell"{LibraryTab::Playlists}else{LibraryTab::Videos};
                        state.playlists.push(Collection{id:"pl1".into(),name:"Cool Playlist".into(),collection_type:"playlist".into(),item_ids:vec!["c".into()],current_index:0,last_played_at:None,is_pinned:false});
                    }
                    #[cfg(debug_assertions)]
                    if self.mode=="music-shell"{
                        state.selected_nav=NavItem::Music;
                        let tracks=[sample_item("a","Moon","a","/Music/Moon.mp3"),sample_item("b","Winter","b","/Music/Winter.mp3")];
                        ShellRenderer::new(&ShellTokens::from_skin_id("vlc"),&IconRegistry::new()).show_with_music(ui,&mut state,0,0,&tracks,&[],&[],&Default::default(),&mut LruTextureCache::new(),None,|ui,s|valor_app::shell_app::render_vlc_music_sample(ui,s,&tracks));
                        return;
                    }
                    ShellRenderer::new(&ShellTokens::from_skin_id(skin),&IconRegistry::new()).show_with_data(ui,&mut state,items.len(),0,&items,&[],&[],&Default::default(),&mut LruTextureCache::new());
                }
            });

        if self.frames >= 4 && !self.requested {
            self.requested = true;
            let out_path = self.out_path.clone();
            let done = self.done.clone();
            let ctx = ui.ctx().clone();
            let cb = egui::ScreenshotCallback::new(move |image| {
                let w = image.width() as u32;
                let h = image.height() as u32;
                let mut raw = Vec::with_capacity((w * h * 4) as usize);
                for px in &image.pixels {
                    raw.extend_from_slice(&[px.r(), px.g(), px.b(), px.a()]);
                }
                if let Some(parent) = out_path.parent() {
                    let _ = std::fs::create_dir_all(parent);
                }
                image::save_buffer(&out_path, &raw, w, h, image::ColorType::Rgba8)
                    .expect("save screenshot PNG");
                println!("SAVED {} ({w}x{h})", out_path.display());
                done.store(true, Ordering::SeqCst);
                ctx.request_repaint();
            });
            ui.ctx()
                .send_viewport_cmd(egui::ViewportCommand::Screenshot(cb));
        }
        ui.ctx().request_repaint();
    }
}

fn main() -> eframe::Result {
    let args: Vec<String> = std::env::args().collect();
    let mode = args.get(1).cloned().unwrap_or_else(|| "global".into());
    let out_path = args
        .get(2)
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("vlc-settings-shot.png"));
    let scroll_y = args.get(3).and_then(|s| s.parse::<f32>().ok());

    let (w, h) = match mode.as_str() {
        "music-shell" | "global-shell" | "home-shell" | "videos-shell" | "playlists-shell" => (1048., 905.),
        "mini"|"mini-hover"|"mini-ended" => (391., 339.),
        "mini-queue"|"mini-queue-hover"|"mini-remote" => (391., 690.),
        "player" | "player-customize" | "player-remote" | "player-fs" => (1920., 1080.),
        "about" => (960., 640.),
        "history" | "history-confirm" | "toast" | "folders-nested" | "series-back" => (1280., 760.),
        "customize" => (1048., 655.),
        "context" => (320.,680.),
        "quit" => (520.,260.),
        "shortcuts" => (900.,700.),
        m if m.starts_with("tracks-") => (400., 524.),
        m if m.starts_with("quick-") => (400., 946.),
        "queue" | "bookmarks" | "chapters" => (400., 946.),
        "gallery" => (1400.0, 1000.0),
        _ => (1280., 800.),
    };

    let native_options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([w, h])
            .with_decorations(false)
            .with_resizable(false)
            .with_transparent(false)
            .with_title("VLC Design Shot"),
        ..Default::default()
    };


    eframe::run_native(
        "vlc_shot",
        native_options,
        Box::new(move |_cc| {
            Ok(Box::new(ShotApp {
                mode,
                gallery: GalleryState::default(),
                frames: 0,
                requested: false,
                done: Arc::new(AtomicBool::new(false)),
                scroll_y,
                out_path,
            }))
        }),
    )
}
