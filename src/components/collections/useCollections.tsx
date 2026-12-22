import { useEffect, useMemo, useRef, useState } from 'react';
import {
  Archive,
  ArrowLeft,
  ChevronRight,
  FileAudio,
  Film,
  ListVideo,
  Search,
  SkipBack,
  SkipForward,
  X,
} from 'lucide-react';
import { parseSubtitles } from '../../utils/subtitleParser';
import { getMediaTimestamp } from '../../utils/mediaTimestampStorage';
import type { VideoItem, CustomSubtitleTrack } from '../../types/media';
import './collections.css';

type Entry = {
  name: string;
  size: number;
  kind: string;
  key: string;
  slot: number;
  id: number;
  part: number;
};
type List = { session: string; entries: Entry[]; hash?: string; direct?: boolean };
type Source = { urls?: string[]; torrent?: string; sniff?: boolean; file?: boolean };
type Stats = { peers: number; rate: number; files: number[]; bytes: number; total: number };
type Selection = { url: string; subtitles: { name: string; url: string }[] };
const size = (bytes: number) =>
  bytes >= 1073741824
    ? (bytes / 1073741824).toFixed(2) + ' GB'
    : bytes >= 1048576
      ? (bytes / 1048576).toFixed(1) + ' MB'
      : Math.ceil(bytes / 1024) + ' KB';
const leaf = (path: string) => path.split('/').pop() || path;
const title = (e: Entry) => leaf(e.name).replace(/\.[^.]+$/, '');
const identity = (e: Entry, list: List) =>
  'collection-' + (list.hash && e.part ? list.hash + '-' + (e.part - 1) + '-' : '') + e.key;
const prefix = '/api/collections/';
async function post<T>(path: string, data: unknown = {}, signal?: AbortSignal): Promise<T> {
  const r = await fetch(prefix + path, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json', 'X-Valor-Collection': '1' },
    body: JSON.stringify(data),
    signal,
  });
  const result = await r.json().catch(() => ({ error: 'The collection service is unavailable.' }));
  if (!r.ok || result.error) throw Error(result.error || 'Collection could not be opened');
  return result;
}
const release = (id?: string) => {
  if (id)
    void fetch(prefix + 'close/' + id, {
      method: 'POST',
      headers: { 'X-Valor-Collection': '1' },
      body: '{}',
      keepalive: true,
    }).catch(() => {});
};
export function classify(raw: string): Source | undefined {
  const urls = raw
    .trim()
    .split(/\r?\n/)
    .map((v) => v.trim())
    .filter(Boolean);
  if (/^magnet:\?/i.test(raw)) return { torrent: raw };
  if (!urls.length || !urls.every((v) => /^https?:\/\//i.test(v))) return;
  if (urls.length > 1) return { urls };
  try {
    const u = new URL(raw);
    if (/\.torrent$/i.test(u.pathname)) return { torrent: raw };
    if (/\.zip$/i.test(u.pathname) || /^(www\.)?onlinezipviewer\.com$/.test(u.hostname)) return { urls };
    if (
      /\.(mp4|m4v|mkv|webm|avi|mov|ts|m3u8?|mpd|mp3|aac|flac|ogg|wav|opus|m4a)$/i.test(u.pathname) ||
      /(^|\.)gofile\.io$/.test(u.hostname)
    )
      return;
    return { urls, sniff: true };
  } catch {
    return;
  }
}
function readSource(key: string) {
  try {
    return JSON.parse(sessionStorage.getItem(key) || localStorage.getItem(key) || 'null') as Source | null;
  } catch {
    return null;
  }
}
export function useCollections(play: (v: VideoItem) => void, profile = 'local') {
  const [view, show] = useState<'input' | 'wait' | 'peer' | 'list' | 'error' | null>(null);
  const [list, setList] = useState<List>();
  const [parent, setParent] = useState<List>();
  const [source, setSource] = useState<Source>({});
  const [active, setActive] = useState<Entry>();
  const [playingList, setPlayingList] = useState<List>();
  const [playingParent, setPlayingParent] = useState<List>();
  const [folder, setFolder] = useState('');
  const [stats, setStats] = useState<Stats>();
  const [message, setMessage] = useState('');
  const [query, search] = useState('');
  const [links, setLinks] = useState('');
  const [remember, save] = useState(false);
  const [warning, warn] = useState('');
  const [count, setCount] = useState(100);
  const task = useRef<AbortController | null>(null);
  const dialog = useRef<HTMLDialogElement>(null);
  const resume = useRef<VideoItem | null>(null);
  const current = useRef<string | undefined>(undefined);
  function storageKey(id: string) {
    let owner = profile;
    try {
      if (profile !== 'embed') owner = localStorage.getItem('valor_active_user_id') || profile;
    } catch {
      /* session only */
    }
    return 'valor.collections.' + owner + '.' + id;
  }
  const queue = useMemo(() => playingList?.entries.filter((t) => t.kind !== 'zip') || [], [playingList]);
  const folders = useMemo(
    () =>
      Array.from(
        new Set(list?.entries.map((f) => f.name.slice(0, f.name.lastIndexOf('/') + 1)).filter(Boolean)),
      ),
    [list],
  );
  const index = queue.findIndex((t) => t.slot === active?.slot);
  useEffect(() => {
    const exit = (event: PageTransitionEvent) => {
      if (!event.persisted) release(current.current);
    };
    window.addEventListener('pagehide', exit);
    return () => {
      window.removeEventListener('pagehide', exit);
      task.current?.abort();
      release(current.current);
    };
  }, []);
  useEffect(() => {
    if (view && !dialog.current?.open) dialog.current?.showModal();
    if (!view) dialog.current?.close();
    setCount(100);
  }, [view, query, folder]);
  useEffect(() => {
    if (!list) return;
    let stopped = false,
      timer: number;
    async function poll() {
      try {
        const data = await post<Stats>('stats/' + list!.session);
        if (!stopped && list?.hash) setStats(data);
      } catch {
        return;
      }
      if (!stopped) timer = window.setTimeout(poll, list?.hash ? (view ? 650 : 2500) : 60000);
    }
    void poll();
    return () => {
      stopped = true;
      clearTimeout(timer);
    };
  }, [list, view]);
  function close() {
    task.current?.abort();
    if (active && playingList?.hash && (view === 'wait' || playingList !== list)) {
      void post('select/' + playingList.session + '/' + active.slot).catch(() => {});
    }
    if (active && playingList && playingList !== list) {
      setList(playingList);
      setParent(playingParent);
    }
    show(null);
    if (!active) reset();
  }
  function reset() {
    task.current?.abort();
    resume.current = null;
    release(current.current);
    current.current = undefined;
    setList(undefined);
    setParent(undefined);
    setActive(undefined);
    setPlayingList(undefined);
    setPlayingParent(undefined);
    setStats(undefined);
    show(null);
    setFolder('');
    setLinks('');
    setSource({});
    warn('');
    save(false);
  }
  function fail(error: unknown) {
    setMessage(error instanceof Error ? error.message : 'Unable to read collection');
    show('error');
  }
  async function run(input: Source, existing?: List, pick?: Entry, direct?: () => void, keep = remember) {
    task.current?.abort();
    const controller = new AbortController();
    task.current = controller;
    const signal = controller.signal;
    show('wait');
    search('');
    setFolder('');
    setMessage('');
    setSource(input);
    try {
      let result = existing || (await post<List>('open', input, signal));
      if (signal.aborted) {
        if (!existing) release(result.session);
        return;
      }
      if (result.direct) {
        if (direct) {
          show(null);
          direct();
          return;
        }
        throw Error('The saved link no longer returns a ZIP. Supply a new link.');
      }
      current.current = result.session;
      setList(result);
      let outer = existing ? parent : undefined;
      const saved = resume.current;
      if (!pick && saved) {
        const matches = result.entries.filter((t) => identity(t, result) === saved.id);
        if (matches.length === 1) pick = matches[0];
        else if (result.hash)
          pick = result.entries.find(
            (t) => t.kind === 'zip' && saved.id.startsWith('collection-' + result.hash + '-' + t.id + '-'),
          );
      }
      if (!pick && !saved && result.hash && result.entries.length === 1) pick = result.entries[0];
      if (!pick) {
        if (saved) setMessage('Choose a file to resume. The original entry could not be matched uniquely.');
        show('list');
        return;
      }
      const select = (entry: Entry) => 'select/' + result.session + '/' + entry.slot;
      if (pick.kind === 'zip') {
        const nested = await post<List>(select(pick), {}, signal);
        if (signal.aborted) return;
        outer = result;
        setParent(result);
        setList(nested);
        result = nested;
        const matches = result.entries.filter((t) => identity(t, result) === saved?.id);
        if (matches.length !== 1) {
          show('list');
          return;
        }
        pick = matches[0];
      }
      const { url, subtitles } = await post<Selection>(select(pick), {}, signal);
      if (signal.aborted) return;
      const id = identity(pick, result);
      const position = getMediaTimestamp({ id, url, title: title(pick) });
      const tracks: CustomSubtitleTrack[] = [];
      const subtitleTimeout = AbortSignal.timeout(6000);
      for (const sub of subtitles) {
        if (subtitleTimeout.aborted) break;
        try {
          const response = await fetch(sub.url, { signal: AbortSignal.any([signal, subtitleTimeout]) });
          if (!response.ok) continue;
          const cues = parseSubtitles(await response.text(), sub.name);
          if (cues.length)
            tracks.push({ id: id + '-' + sub.name, name: leaf(sub.name), cues, url: '', isExtracted: false });
        } catch {
          if (signal.aborted) return;
        }
      }
      if (signal.aborted) return;
      try {
        sessionStorage.setItem(storageKey(id), JSON.stringify(input));
        if (keep) localStorage.setItem(storageKey(id), JSON.stringify(input));
      } catch {
        warn('Source could not be saved. Keep your original link or torrent file.');
      }
      resume.current = null;
      setPlayingList(result);
      setPlayingParent(outer);
      setActive(pick);
      show(null);
      play({
        id,
        url,
        title: title(pick),
        fileName: leaf(pick.name),
        type: 'url',
        sourceType: 'remote',
        isRemote: true,
        currentTime: position,
        resumeTime: position,
        audioTracks: [],
        subtitleTracks: tracks,
        lastPlayedDate: new Date().toISOString(),
      });
    } catch (error) {
      if (!signal.aborted) fail(error);
    }
  }
  function open(input: Source, direct?: () => void, saved?: VideoItem) {
    const keep = remember && view === 'input';
    reset();
    save(keep);
    resume.current = saved || null;
    setSource(input);
    if (input.torrent) show('peer');
    else void run(input, undefined, undefined, direct, keep);
  }
  function restore(video: VideoItem) {
    const saved = readSource(storageKey(video.id));
    if (saved) open(saved, undefined, video);
    else {
      reset();
      resume.current = video;
      setLinks('');
      show('input');
    }
  }
  function enter() {
    const input = classify(links.trim()) || { urls: links.trim().split(/\r?\n/) };
    delete input.sniff;
    open(input, undefined, resume.current || undefined);
  }
  function file(f: File) {
    task.current?.abort();
    const controller = new AbortController();
    task.current = controller;
    if (f.size > 8388608) {
      fail(Error('Torrent metadata exceeds 8 MiB'));
      return;
    }
    const reader = new FileReader();
    controller.signal.addEventListener('abort', () => reader.abort(), { once: true });
    reader.onload = () =>
      open(
        { torrent: String(reader.result).split(',')[1], file: true },
        undefined,
        resume.current || undefined,
      );
    reader.onerror = () => fail(Error('Could not read torrent file'));
    reader.readAsDataURL(f);
  }
  const filtered = useMemo(() => {
    const term = query.toLowerCase();
    return (
      list?.entries.filter(
        (e) => (!folder || e.name.startsWith(folder)) && e.name.toLowerCase().includes(term),
      ) || []
    );
  }, [list, query, folder]);
  const choose = (entry: Entry) => void run(source, list, entry);
  const advance = (delta: number) => void run(source, playingList, queue[index + delta]);
  const next = index >= 0 && queue[index + 1] ? () => advance(1) : undefined;
  const progress = stats && (
    <small>
      {stats.peers} peers · {size(stats.rate)}/s ·{' '}
      {Math.floor((100 * stats.bytes) / Math.max(1, stats.total))}% transferred
    </small>
  );
  const controls = active && (
    <div className="collection-controls" onClick={(e) => e.stopPropagation()}>
      {warning && (
        <button title={warning} aria-label={warning} onClick={() => window.alert(warning)}>
          !
        </button>
      )}
      <button title="Previous file" disabled={index < 1} onClick={() => advance(-1)}>
        <SkipBack size={16} />
      </button>
      <button
        title="Collection files"
        onClick={() => {
          search('');
          show('list');
        }}
      >
        <ListVideo size={18} />
        {index + 1} / {queue.length}
      </button>
      <button title="Next file" disabled={!next} onClick={next}>
        <SkipForward size={16} />
      </button>
      {progress}
    </div>
  );
  const modal = (
    <dialog
      aria-labelledby="collection-title"
      className="collection-dialog"
      ref={dialog}
      onCancel={(e) => {
        e.preventDefault();
        close();
      }}
      onClick={(e) => {
        e.stopPropagation();
        if (e.target === e.currentTarget) close();
      }}
    >
      <section>
        <header>
          <Archive size={20} />
          <h2 id="collection-title">
            {view === 'list' ? (parent || !list?.hash ? 'ZIP media' : 'Torrent files') : 'Open collection'}
          </h2>
          <button aria-label="Close collection" onClick={close}>
            <X size={18} />
          </button>
        </header>
        {view === 'input' && (
          <>
            <p>
              {resume.current
                ? 'Reopen this item with its original link or torrent file.'
                : 'Paste up to 16 independent ZIP links, one per line, or one torrent link or magnet.'}
            </p>
            <textarea
              aria-label="Collection links"
              value={links}
              onChange={(e) => setLinks(e.target.value)}
              placeholder="https://example.org/season.zip"
              rows={4}
            />
            <footer>
              <label className="collection-upload">
                Choose .torrent
                <input
                  type="file"
                  accept=".torrent"
                  onChange={(e) => {
                    const f = e.target.files?.[0];
                    if (f) file(f);
                  }}
                />
              </label>
              <button className="primary" disabled={!links.trim()} onClick={enter}>
                Inspect files
              </button>
            </footer>
          </>
        )}
        {view === 'peer' && (
          <>
            <p>
              Torrent playback connects this computer to peers. Peers can see your IP address and receive
              uploaded pieces. Files use temporary disk space until the session closes.
            </p>
            <footer>
              <button onClick={close}>Cancel</button>
              <button className="primary" onClick={() => void run(source)}>
                Connect to peers
              </button>
            </footer>
          </>
        )}
        {view === 'wait' && (
          <p role="status">
            <span className="collection-spin" />
            {source.torrent ? 'Waiting for peers and file metadata…' : 'Reading archive ranges…'}
          </p>
        )}
        {view === 'error' && (
          <>
            <p role="alert">{message}</p>
            <footer>
              <button
                onClick={() => {
                  if (list) show('list');
                  else show('input');
                }}
              >
                {list ? 'Back to files' : 'Change source'}
              </button>
              {!list && <button onClick={() => void run(source)}>Retry</button>}
            </footer>
          </>
        )}
        {view === 'list' && list && (
          <>
            {resume.current && message && <small role="status">{message}</small>}
            <div className="collection-info">
              {parent && (
                <button
                  onClick={() => {
                    setList(parent);
                    setParent(undefined);
                    search('');
                    setFolder('');
                  }}
                >
                  <ArrowLeft size={15} />
                  Torrent
                </button>
              )}
              <span>
                {filtered.length} of {list.entries.length} files
              </span>
              {progress}
            </div>
            {folders.length > 1 && (
              <select
                className="collection-folder"
                aria-label="Filter by folder"
                value={folder}
                onChange={(e) => setFolder(e.target.value)}
              >
                <option value="">All folders</option>
                {folders.map((path) => (
                  <option key={path} value={path}>
                    {path.slice(0, -1)}
                  </option>
                ))}
              </select>
            )}
            <label className="collection-search">
              <Search size={16} />
              <input
                type="search"
                aria-label="Search files"
                placeholder="Search episodes or folders"
                value={query}
                onChange={(e) => search(e.target.value)}
              />
            </label>
            <div className="collection-rows">
              {filtered.slice(0, count).map((f) => {
                const Icon = f.kind === 'zip' ? Archive : f.kind === 'audio' ? FileAudio : Film;
                const folder = f.name.slice(0, -leaf(f.name).length);
                return (
                  <button key={f.slot} aria-current={active?.slot === f.slot} onClick={() => choose(f)}>
                    <Icon size={18} />
                    <span>
                      {leaf(f.name)}
                      <small>
                        {(source.urls?.length || 0) > 1 ? 'Part ' + (f.part + 1) + ' · ' : ''}
                        {folder || f.kind}
                      </small>
                    </span>
                    <small>
                      {stats && !parent ? Math.floor((100 * (stats.files[f.id] || 0)) / f.size) + '% · ' : ''}
                      {size(f.size)}
                    </small>
                    <ChevronRight size={15} />
                  </button>
                );
              })}
              {!filtered.length && <p>No matching files</p>}
              {filtered.length > count && <button onClick={() => setCount(count + 100)}>Show more</button>}
            </div>
          </>
        )}
        {(view === 'list' || view === 'input' || view === 'peer') && (
          <label className="collection-remember">
            <input type="checkbox" checked={remember} onChange={(e) => save(e.target.checked)} />
            Remember links or torrent metadata on this device, including tokens
          </label>
        )}
      </section>
    </dialog>
  );
  return {
    modal,
    controls,
    next,
    open,
    file,
    reset,
    restore,
    browse: () => {
      reset();
      resume.current = null;
      setSource({});
      setLinks('');
      show('input');
    },
  };
}
