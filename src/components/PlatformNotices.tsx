import { useEffect, useState, type ReactNode } from 'react';

type Notice = {
  id: string;
  title: string;
  message: string;
  audience: 'guests' | 'logged_in' | 'all';
  dismissible: 'daily' | 'once' | 'never';
};
type Status = { action?: {ended?:boolean;message:string}; audienceType:'guests'|'logged_in'; maintenance: { enabled: boolean; estimatedEndTime?: string; message: string }; announcements: Notice[] };

export function PlatformNotices({ children }: { children: ReactNode }) {
  const [status, setStatus] = useState<Status>();
  const [viewerNote, setViewerNote] = useState('');
  const [dismissed, setDismissed] = useState('');
  useEffect(() => {
    const controller = new AbortController();
    const id = Array.from(crypto.getRandomValues(new Uint8Array(16)), n=>n.toString(16).padStart(2,'0')).join('');
    let pending = false;
    let ended = false;
    let started = 0, startup = 0, waiting = 0, stalled = 0;
    const refresh = async () => {
      if (pending || ended) return;
      const v = Array.from(document.querySelectorAll<HTMLVideoElement>('video[data-media-title]')).find(v=>!v.paused && !v.ended && v.currentSrc);
      const frame = document.querySelector('iframe[data-valor-player]');
      if (document.hidden && !v && !frame) return;
      const now = performance.now();
      const elapsed = Math.max(1,now-started);
      const bytes = (v as (HTMLVideoElement & {webkitVideoDecodedByteCount?:number}) | undefined)?.webkitVideoDecodedByteCount;
      pending = true;
      try {
        const res = await fetch('/api/system/notices', { signal: controller.signal, method:'POST',
          headers:{'Content-Type':'application/json'}, body:JSON.stringify({
            id, profileId:localStorage.getItem('valor_active_user_id') || 'local',
            active:Boolean(v || frame),title:(v || frame)?.getAttribute('data-media-title') || 'Untitled video',
            duration:v?.duration,position:v?.currentTime,error:!!v?.error,startup,
            buffering:Math.min(100, Math.round(1000*(stalled+(waiting?now-waiting:0))/elapsed)/10),
            bitrate:bytes ? Math.round(8*bytes/elapsed) : 0
          }) });
        if (res.ok) {
          const next:Status = await res.json();
          ended = !!next.action?.ended;
          if (next.action) setViewerNote(next.action.message);
          setStatus(next);
        }
      } catch { /* Keep the player usable offline. */ }
      finally {pending=false;}
    };
    const media = (e:Event) => {
      if (!(e.target instanceof HTMLVideoElement) || !e.target.hasAttribute('data-media-title')) return;
      const now=performance.now();
      if(e.type==='loadstart') { started=now; startup=waiting=stalled=0; return; }
      if(e.type==='waiting') { if(!waiting) waiting=now; return; }
      if(e.type==='playing') {
        if(started && !startup) startup=Math.round(now-started);
        if(waiting) stalled+=now-waiting;
      }
      waiting=0;
      void refresh();
    };
    const events=['loadstart','waiting','playing','pause','ended'];
    events.forEach(type=>document.addEventListener(type,media,true));
    void refresh();
    const timer = setInterval(refresh, 10000);
    document.addEventListener('visibilitychange',refresh);
    return () => {
      clearInterval(timer);
      controller.abort();
      events.forEach(type=>document.removeEventListener(type,media,true));
      document.removeEventListener('visibilitychange',refresh);
    };
  }, []);

  if (status?.action?.ended) return <main style={{padding:48}}><h1>Playback ended</h1><p>{viewerNote}</p>
    <button onClick={()=>window.location.reload()}>Reopen Valor</button></main>;

  if (status?.maintenance.enabled) return (
    <main style={{ display: 'grid', placeItems: 'center', minHeight: '100dvh', background: '#111328', color: '#fff' }}>
      <section style={{ maxWidth: 520, padding: 32 }}>
        <strong style={{ color: '#b59fff' }}>VALOR</strong>
        <h1>Scheduled maintenance</h1>
        <p>{status.maintenance.message}</p>
        {status.maintenance.estimatedEndTime && <p>Expected back {new Date(status.maintenance.estimatedEndTime).toLocaleString()}</p>}
        <small>This page will reopen automatically when service resumes.</small>
      </section>
    </main>
  );

  let profile = 'local';
  try { profile = localStorage.getItem('valor_active_user_id') || profile; } catch {}
  const audience = status?.audienceType;
  const key = (n: Notice) => ['valor.notice', profile, n.id].join('.');
  const visible = (n: Notice) => {
    if (n.dismissible === 'never') return true;
    let saved: string | null = null;
    try { saved = localStorage.getItem(key(n)); } catch {}
    if (!saved) return dismissed !== key(n);
    return n.dismissible === 'daily' && Date.now() - Number(saved) >= 86400000;
  };
  const notice = status?.announcements.find(n => (n.audience === 'all' || n.audience === audience) && visible(n));
  return <>
    {children}
    {viewerNote && <aside role="status" style={{position:'fixed',zIndex:99999,bottom:24,right:20,padding:20,background:'#332865',color:'white',borderRadius:12}}>
      {viewerNote} <button onClick={()=>setViewerNote('')}>Dismiss</button></aside>}
    {notice && <aside role="status" style={{ position: 'fixed', top: 16, right: 16, zIndex: 9999,
      background: '#282448', color: 'white', borderLeft: '4px solid #a489ff', padding: 18,
      borderRadius: 12, maxWidth: 'min(380px,85vw)', overflowWrap: 'anywhere', boxShadow: '0 8px 45px #0004' }}>
      {notice.dismissible !== 'never' && <button aria-label="Dismiss announcement" style={{ float: 'right' }}
        onClick={() => { try { localStorage.setItem(key(notice), String(Date.now())); } catch {} setDismissed(key(notice)); }}>×</button>}
      <strong>{notice.title}</strong><div>{notice.message}</div>
    </aside>}
  </>;
}
