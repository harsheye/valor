use super::*;
use egui::{Modifiers,vec2};
use crate::shell::ShellAction;
type Bindings=std::collections::BTreeMap<String,String>;

macro_rules! registry {
    ($($id:ident,$group:literal,$label:literal,$default:literal;)*) => {
        #[derive(Copy,Clone,PartialEq,Debug)]
        enum Action { $($id,)* }
        const ROWS:&[(Action,&str,&str,&str)]=&[$((Action::$id,$group,$label,$default),)*];
    }
}
registry! {
    Full,"Basic","Toggle fullscreen","F";
    FullAlt,"Basic","Toggle fullscreen (alternative)","F11";
    Exit,"Basic","Back or exit fullscreen","Escape";
    Chrome,"Basic","Show or hide controls","Cmd+Backslash";
    Settings,"Basic","Preferences","Cmd+P";
    Quit,"Basic","Quit Valor","Cmd+Q";
    File,"Media","Open file","Cmd+O";
    Folder,"Media","Open folder","Cmd+F";
    Disc,"Media","Open disc","Cmd+D";
    Network,"Media","Open network stream","Cmd+N";
    Capture,"Media","Open capture device","Cmd+C";
    Convert,"Media","Convert or save","Cmd+R";
    Paste,"Media","Open location from clipboard","Cmd+V";
    Play,"Playback","Play or pause","Space";
    Stop,"Playback","Stop","S";
    Prev,"Playback","Previous item","P";
    Next,"Playback","Next item","N";
    Record,"Playback","Record","R";
    Back,"Playback","Seek backward","Left";
    Forward,"Playback","Seek forward","Right";
    TinyBack,"Playback","Very short skip backward","Shift+Left";
    TinyForward,"Playback","Very short skip forward","Shift+Right";
    MediumBack,"Playback","Medium skip backward","Cmd+Left";
    MediumForward,"Playback","Medium skip forward","Cmd+Right";
    LongBack,"Playback","Long skip backward","Cmd+Shift+Left";
    LongForward,"Playback","Long skip forward","Cmd+Shift+Right";
    Slower,"Playback","Decrease speed","OpenBracket";
    Faster,"Playback","Increase speed","CloseBracket";
    Crop,"Video","Cycle crop","C";
    Aspect,"Video","Cycle aspect ratio","A";
    Zoom,"Video","Cycle zoom","Z";
    Effects,"Video","Effects and filters","E";
    Video,"Video","Video options","V";
    Pip,"Video","Miniplayer","Shift+I";
    Up,"Audio & Subtitles","Volume up","Up";
    Down,"Audio & Subtitles","Volume down","Down";
    Mute,"Audio & Subtitles","Mute","M";
    Subs,"Audio & Subtitles","Cycle subtitles","B";
    Info,"Panels","Media information","I";
    Queue,"Panels","Show or hide queue","L";
}

fn chord(key:Key,m:Modifiers)->String {
    format!("{}{}{}{}",if m.command||m.ctrl {"Cmd+"} else {""},if m.alt {"Alt+"} else {""},if m.shift {"Shift+"} else {""},key.name())
}
fn display(s:&str)->String {
    s.replace("Cmd+",if cfg!(target_os="macos") {"⌘"} else {"Ctrl+"})
        .replace("Backslash","\\").replace("OpenBracket","[").replace("CloseBracket","]")
        .replace("Left","←").replace("Right","→").replace("Up","↑").replace("Down","↓")
}
fn binding<'a>(b:&'a Bindings,label:&str,default:&'a str)->&'a str {
    if matches!(default,"Escape"|"Cmd+V"){return default;}
    b.get(label).map(String::as_str).unwrap_or(default)
}

pub(super) fn dispatch(c:&mut PlayerController<'_>,s:&mut VlcState,key:Key,m:Modifiers,repeat:bool,options:bool,fullscreen:bool,opened:&mut bool) {
    use Action::*;
    let input=chord(key,m);
    let Some(&(action,_,_,_))=ROWS.iter().find(|(_,_,label,d)|binding(&c.ui_state().vlc_preferences.shortcuts,label,d)==input) else{return};
    if repeat && !matches!(action,Back|Forward|TinyBack|TinyForward|MediumBack|MediumForward|LongBack|LongForward|Up|Down|Slower|Faster){return;}
    let feedback = c.ui_state().vlc_preferences.sub_style.osd_shortcuts;
    let mut notify = |text: String| {
        s.shortcut_osd = feedback.then(|| (text, Instant::now()));
    };
    match action {
        Full|FullAlt=>c.toggle_fullscreen(),
        Exit=>if s.hide_chrome{s.hide_chrome=false}
            else if s.sidebar_open && !fullscreen{s.sidebar_open=false}
            else if s.quick_panel_open{s.quick_panel_open=false}
            else if options{s.color_grading_open=false;c.ui_state_mut().panel=None;c.ui_state_mut().subtitles_popup_open=false}
            else if s.playlist_open{s.playlist_open=false}
            else if fullscreen{c.toggle_fullscreen()}else{c.exit()},
        Chrome=>s.toggle_chrome(c),
        Settings=>s.dialog=Some(menus::Dialog::Preferences),
        Quit=>c.action_mut().vlc_action=Some(ShellAction::QuitApplication),
        File=>c.action_mut().vlc_action=Some(ShellAction::OpenFilePicker),
        Folder=>c.action_mut().vlc_action=Some(ShellAction::OpenFolderPicker),
        Disc=>c.action_mut().vlc_action=Some(ShellAction::OpenDiscDialog),
        Network=>{s.network_enqueue=false;s.dialog=Some(menus::Dialog::Network)},
        Capture=>c.action_mut().vlc_action=Some(ShellAction::OpenCaptureDeviceDialog),
        Convert=>c.action_mut().vlc_action=Some(ShellAction::ConvertSaveDialog),
        Paste=>{}, // Routed by the shell's clipboard event handler.
        Play=>c.toggle(), Stop=>c.exit(), Prev=>c.prev(), Next=>c.next(),
        Record=>c.action_mut().vlc_record=true,
        Back|Forward=>trigger_skip(c,s,c.ui_state().skip_secs.max(1.)*if action==Back{-1.}else{1.}),
        TinyBack|TinyForward|MediumBack|MediumForward|LongBack|LongForward=>{
            let jumps = c.ui_state().vlc_preferences.input.jumps;
            let index = match action { TinyBack|TinyForward => 0, MediumBack|MediumForward => 1, _ => 2 };
            let sign = if matches!(action, TinyBack|MediumBack|LongBack) { -1. } else { 1. };
            trigger_skip(c, s, sign * f64::from(jumps[index]));
        }
        Slower|Faster=>{
            let speed=(c.speed+if action==Slower{-0.25}else{0.25}).clamp(0.25,4.);
            c.set_speed(speed);notify(format!("Speed {speed:.2}x"));
        }
        Crop|Aspect=>{
            let st=c.ui_state();
            let framing = st.vlc_preferences.framing.clone();
            let ratios = framing.list(action == Crop);
            let current=if action==Crop{&st.view_crop}else{&st.view_aspect};
            let ratio=ratios[(ratios.iter().position(|r|r==current).unwrap_or(0)+1)%ratios.len()];
            if action==Crop{
                c.ui_state_mut().view_crop=ratio.into();
                c.raw_command(valor_player::PlayerCommand::SetCrop{token:c.snapshot().token,crop:ratio.into()});
                menus::view(c);
            }else{c.ui_state_mut().view_aspect=ratio.into();menus::view(c);}
            notify(format!("{action:?} · {ratio}"));
        }
        Zoom=>{
            let current=2_f64.powf(c.ui_state().view_zoom);
            let z=[0.5_f64,1.,1.25,1.5,2.].into_iter().find(|z|*z>current+0.001).unwrap_or(0.5);
            c.ui_state_mut().view_zoom=z.log2();menus::view(c);notify(format!("Zoom · {z}×"));
        }
        Video|Effects=>{
            s.quick_panel_tab=1;s.quick_panel_open=action==Video||!s.quick_panel_open;
            if s.quick_panel_open{s.playlist_open=false;*opened=true;if action==Effects{s.quick_options.essential.expanded=true;}}
        }
        Pip=>c.action_mut().toggle_pip=true,
        Up|Down=>{
            let step = f64::from(c.ui_state().vlc_preferences.input.volume_step);
            let v=(c.volume+if action==Up{step}else{-step}).clamp(0.,f64::from(c.ui_state().vlc_preferences.volume_limit));
            c.set_volume(v);notify(format!("Volume {v:.0}%"));
        }
        Mute=>c.set_muted(!c.muted), Subs=>cycle_subtitles(c),
        Info=>s.dialog=Some(menus::Dialog::Info),
        Queue=>{s.right_panel_tab=0;s.playlist_open=!s.playlist_open;if s.playlist_open{s.quick_panel_open=false;}}
    }
}

#[derive(Clone,Default)]
pub(crate) struct Editor {
    pub bindings:Bindings,
    query:String,
    field:usize,
    editing:Option<&'static str>,
    error:String,
}

#[test]
fn vlc_input_dispatch() {
    let snap = valor_player::PlayerSnapshot { token: 51, duration_secs: 600., ..Default::default() };
    let tokens = crate::shell_tokens::ShellTokens::from_skin_id("vlc");
    let mut st = crate::player_ui::PlayerUiState::default();
    st.vlc_preferences.input.jumps = [7, 35, 98];
    let mut commands = Vec::new();
    let mut send = |cmd| commands.push(cmd);
    let mut c = PlayerController::new(&snap, &tokens, None, &mut st, None, &mut send);
    for modifiers in [Modifiers::SHIFT, Modifiers::COMMAND, Modifiers::COMMAND | Modifiers::SHIFT] {
        dispatch(&mut c, &mut VlcState::default(), Key::ArrowRight, modifiers, false, false, false, &mut false);
    }
    let targets: Vec<_> = commands.into_iter().filter_map(|cmd| match cmd {
        valor_player::PlayerCommand::Skip { token: 51, seconds, .. } => Some(seconds),
        _ => None,
    }).collect();
    assert_eq!(targets, [7., 35., 98.]);
}

#[test]
fn vlc_registry_keys_are_unique_and_reachable() {
    let mut seen=std::collections::HashSet::new();
    for &(_,_,label,d) in ROWS {
        assert!(seen.insert(d),"duplicate key for {label}");
        let key=Key::from_name(d.rsplit('+').next().unwrap()).unwrap();
        let m=Modifiers {command:d.starts_with("Cmd+"),shift:d.contains("Shift+"),..Default::default()};
        assert_eq!(chord(key,m),d,"{label}");
    }
}
#[test]
fn vlc_video_shortcuts_dispatch_and_remap() {
    let snap=valor_player::PlayerSnapshot{token:42,..Default::default()};
    let tokens=crate::shell_tokens::ShellTokens::from_skin_id("vlc");
    let mut st=crate::player_ui::PlayerUiState::default();
    let mut commands=Vec::new();
    let mut send=|cmd|commands.push(cmd);
    let mut c=PlayerController::new(&snap,&tokens,None,&mut st,None,&mut send);
    let mut state=VlcState::default();
    for key in [Key::C,Key::A,Key::Z] {
        dispatch(&mut c,&mut state,key,Modifiers::NONE,false,false,false,&mut false);
    }
    assert_eq!(c.ui_state().view_crop,"16:9");
    assert_eq!(c.ui_state().view_aspect,"16:9");
    assert_eq!(c.ui_state().view_zoom,1.25_f64.log2());
    assert!(state.shortcut_osd.as_ref().unwrap().0.contains("Zoom"));
    c.ui_state_mut().vlc_preferences.sub_style.osd_shortcuts = false;
    c.ui_state_mut().vlc_preferences.shortcuts.insert("Cycle crop".into(),"K".into());
    dispatch(&mut c,&mut state,Key::C,Modifiers::NONE,false,false,false,&mut false);
    assert_eq!(c.ui_state().view_crop,"16:9");
    dispatch(&mut c,&mut state,Key::K,Modifiers::NONE,false,false,false,&mut false);
    assert!(state.shortcut_osd.is_none());
    assert_eq!(c.ui_state().view_crop,"4:3");
    assert!(c.finish().viewing_settings_dirty);
    assert!(matches!(commands.as_slice(), [
        ..,
        valor_player::PlayerCommand::SetCrop { token: 42, crop },
        valor_player::PlayerCommand::SetViewingOptions { token: 42, aspect, .. },
    ] if crop == "4:3" && aspect == "16:9"));
}
impl Editor {
    pub fn new(b:&Bindings)->Self{Self{bindings:b.clone(),..Default::default()}}
    pub fn show(&mut self,ui:&mut Ui,pal:&VlcPalette)->Option<bool>{
        let tk=&pal.tokens;
        ui.label(egui::RichText::new("Keyboard Shortcuts").font(fonts::inter_medium(16.)));
        if let Some(label)=self.editing {
            if let Some(ch)=ui.input(|i|i.events.iter().find_map(|ev|match ev {
                egui::Event::Key{pressed:true,repeat:false,key,modifiers,..}=>Some(chord(*key,*modifiers)),_=>None
            })){
                if let Some((_,_,other,_))=ROWS.iter().find(|(_,_,l,d)|*l!=label && binding(&self.bindings,l,d)==ch){
                    self.error=format!("{} is assigned to {other}",display(&ch));
                }else{
                    self.bindings.insert(label.into(),ch);
                    self.error.clear();
                }
                self.editing=None;
            }
        }
        ui.horizontal(|ui|{
            ui.add(egui::TextEdit::singleline(&mut self.query).hint_text("Search Keyboard Shortcuts…").desired_width((ui.available_width()-180.).max(80.)));
            components::dropdown(ui,tk,ui.scope_id().with("fields"),156.,&["All Fields","Action","Hotkey","Global Hotkey"].map(components::DropdownItem::text),&mut self.field,false,false);
        });
        let q=self.query.trim().to_lowercase();
        let w=ui.available_width()-16.;
        ui.horizontal(|ui|{
            for (label,f) in [("Action",0.48),("Hotkey",0.25),("Global Hotkey",0.23)]{
                ui.add_sized(vec2(w*f,32.),egui::Label::new(label));
            }
        });
        egui::ScrollArea::vertical().max_height((ui.ctx().viewport_rect().height()-270.).clamp(80.,420.)).show(ui,|ui|{
            let mut group="";
            for &(_,g,label,d) in ROWS {
                let key=display(binding(&self.bindings,label,d));
                let fields=[label.to_lowercase(),key.to_lowercase(),"—".into()];
                if !fields.iter().enumerate().any(|(i,t)|(self.field==0||self.field==i+1)&&t.contains(&q)){continue;}
                if group!=g{group=g;ui.separator();ui.label(egui::RichText::new(g).font(fonts::inter_medium(16.)));}
                let (r,_)=ui.allocate_exact_size(vec2(w,32.),Sense::hover());
                let p=ui.painter();
                p.text(r.left_center(),Align2::LEFT_CENTER,label,fonts::inter_regular(14.),tk.fg_a1);
                let edit=Rect::from_center_size(r.left_center()+vec2(w*0.61,0.),vec2(w*0.24,30.));
                let h=ui.interact(edit,ui.scope_id().with(label),Sense::click());
                p.rect_filled(edit,4,if h.hovered()||h.has_focus(){tk.bg_a3}else{tk.bg_b2});
                let text=if self.editing==Some(label){"Press key…"}else{&key};
                p.text(edit.left_center()+vec2(8.,0.),Align2::LEFT_CENTER,text,fonts::dm_mono_regular(14.),tk.fg_a1);
                if !matches!(d,"Cmd+V"|"Escape"){
                    icons::draw_svg_icon(p,edit.right_center()-vec2(14.,0.),16.,tk.fg_a2,"edit");
                    if h.on_hover_cursor(CursorIcon::PointingHand).clicked(){self.editing=Some(label);self.error.clear();}
                }
                p.text(r.left_center()+vec2(w*0.86,0.),Align2::CENTER_CENTER,"—",fonts::inter_regular(14.),tk.fg_a3);
            }
        });
        if !self.error.is_empty(){ui.colored_label(tk.accent_main,&self.error);}
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center),|ui|{
            if panels::accent_button(ui,pal,"Save",self.editing.is_none()&&self.error.is_empty()){return Some(true);}
            if components::button(ui,tk,96.,None,"Cancel",false).clicked(){return Some(false);}
            None
        }).inner
    }
}
