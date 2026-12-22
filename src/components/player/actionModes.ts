import { useEffect, useRef, type PointerEvent, type MouseEvent } from 'react';

export const menuActions = {
  viewing: 'Viewing options', bookmarks: 'Bookmarks & scenes', audio: 'Audio & subtitles',
  speed: 'Playback speed', quality: 'Video quality', chapters: 'Chapters',
  settings: 'Player settings',
};
export const commands = {
  play:'Play / pause', rewind:'Rewind', forward:'Forward', mute:'Mute / unmute',
  ambianceLighting:'Ambient lighting',
  playlist:'Playlist', back:'Exit player', fullscreen:'Fullscreen', pip:'Picture in picture', cast:'Cast',
  rating:'Rating', skip:'Skip segment', mark:'Finish bookmark',
  hideUIOverlays:'Overlay visibility', hideVideoName:'Title visibility', showPlayButton:'Play button visibility',
  showTimeDisplay:'Time visibility', showPlayBar:'Seek bar visibility', showVolumeControl:'Volume visibility',
  showFullscreen:'Fullscreen button visibility', disableAnimations:'Animations',
  pauseOnFocusChange:'Pause on focus change', allowUiSkipping:'Skip buttons',
  blockSeekingCompletely:'Seek lock', autoSkipIntroOutro:'Auto-skip', lockModeActive:'Lock controls',
};
type Menu = keyof typeof menuActions | 'volume';
type Command = keyof typeof commands;
type Mode = 'hover' | 'click';
export type ActionModes = {default?:Mode; overrides?:Partial<Record<Menu|Command,Mode>>};
type Menus = Partial<Record<Menu,[boolean,(open:boolean)=>void]>>;

export function usePlayerActions(prefs:ActionModes | undefined, menus:Menus) {
  const pending = useRef<number | undefined>(undefined);
  const leaving = useRef<number | undefined>(undefined);
  const transient = useRef<Menu | null>(null);
  const hover = (key:Command|Menu) =>
    key === 'volume' || (prefs?.overrides?.[key] ?? prefs?.default ?? (key in menuActions ? 'hover':'click')) === 'hover';
  const cancel = () => window.clearTimeout(pending.current);
  const stopClosing = () => window.clearTimeout(leaving.current);
  const open = (key:Menu|null) => {
    stopClosing();
    transient.current=null;
    for(const [id,entry] of Object.entries(menus)) {
      if(entry[0] !== (id===key)) entry[1](id===key);
    }
  };
  const active = (Object.keys(menus) as Menu[]).find(k=>menus[k]?.[0]);
  const closeActive = active && menus[active]?.[1];
  useEffect(()=>{
    if(!closeActive) return;
    const outside=(e:globalThis.PointerEvent)=>{
      if(!(e.target as HTMLElement)?.closest('[data-player-menu], .ui-settings-drawer-card, .bookmark-mobile-backdrop, .asp-sheet')) closeActive(false);
    };
    const escape=(e:KeyboardEvent)=>{
      if(e.key==='Escape'){
        e.stopPropagation();
        closeActive(false);
      }
    };
    document.addEventListener('pointerdown',outside,true);
    window.addEventListener('keydown',escape,true);
    return ()=>{
      document.removeEventListener('pointerdown',outside,true);
      window.removeEventListener('keydown',escape,true);
    };
  },[closeActive]);
  useEffect(()=>()=>{cancel();stopClosing()},[]);
  function menu(key:Menu) {
    return {
      'data-player-menu':key,
      onPointerEnter(e:PointerEvent<HTMLElement>){
        if(e.pointerType!=='mouse'||!hover(key)||e.buttons) return;
        stopClosing();
        if(!menus[key]?.[0]){
          open(key);
          transient.current=key;
        }
      },
      onPointerLeave(e:PointerEvent<HTMLElement>){
        if(e.pointerType!=='mouse'||transient.current!==key || e.buttons) return;
        stopClosing();
        leaving.current=window.setTimeout(()=>{
          if(transient.current===key) menus[key]?.[1](false);
        },230);
      },
    };
  }
  function trigger(key:Menu){
    return {
      'aria-expanded':!!menus[key]?.[0],
      onClick(e:MouseEvent<HTMLButtonElement>){
        e.stopPropagation();
        // A click on an auto-opened menu pins it for keyboard and slider use.
        open(menus[key]?.[0] && transient.current!==key ? null : key);
      },
    };
  }
  function command(key:Command) {
    return {
      'data-player-command':key,
      onPointerEnter(e:PointerEvent<HTMLButtonElement>){
        if(e.pointerType!=='mouse'||e.buttons||!hover(key)) return;
        cancel();
        const button=e.currentTarget;
        pending.current=window.setTimeout(()=>{
          if(button.isConnected && button.matches(':hover') && !document.hidden) button.click();
        },550);
      },
      onPointerDownCapture:cancel,
      onPointerLeave:cancel,
      onPointerCancel:cancel,
      onKeyDownCapture:cancel,
    };
  }
  return {menu,trigger,command,hover,active};
}
