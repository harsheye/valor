import { diskPage } from './disk.js';
import { randomBytes } from 'node:crypto';
import { once } from 'node:events';
import { extname } from 'node:path';
import { directory, MAX } from './zip.js';
import { remote, swarm } from './sources.js';

const PAGE = 2 * 1024 * 1024;
const sessions = new Map(),
  pages = new Map();
const idleMs = 300000;
const episode = (f) => {
  const m = f.name.match(/s(\d{1,3})[ ._-]*e(\d{1,4})/i);
  return m ? Number(m[1]) * 10000 + Number(m[2]) : null;
};
const sort = new Intl.Collator('en', { numeric: true, sensitivity: 'base' });
const mediaTypes = {
  mp4: 'video/mp4',
  m4v: 'video/mp4',
  mkv: 'video/x-matroska',
  webm: 'video/webm',
  mov: 'video/quicktime',
  ts: 'video/mp2t',
  ogv: 'video/ogg',
  mp3: 'audio/mpeg',
  m4a: 'audio/mp4',
  flac: 'audio/flac',
  wav: 'audio/wav',
  aac: 'audio/aac',
  opus: 'audio/ogg',
  ogg: 'audio/ogg',
};
function retire(id) {
  sessions.get(id)?.controller.abort();
  sessions.delete(id);
  for (const key of pages.keys()) if (key.startsWith(id + ':')) pages.delete(key);
}
setInterval(() => {
  for (const [id, s] of sessions) if (!s.busy && Date.now() - s.last > idleMs) retire(id);
}, 15000).unref();

function page(s, f, n) {
  const key = s.id + ':' + f.slot + ':' + n;
  let result = pages.get(key);
  if (result) pages.delete(key);
  else {
    const at = n * PAGE,
      len = Math.min(PAGE, f.size - at);
    result = diskPage(f, at, len, () => f.read(at, len))
      .then((data) => {
        if (data.length !== len) throw Error('Incomplete page');
        return data;
      })
      .catch((err) => {
        if (pages.get(key) === result) pages.delete(key);
        throw err;
      });
  }
  pages.set(key, result);
  if (pages.size > 96) pages.delete(pages.keys().next().value);
  return result;
}
export function parseRange(value, size) {
  if (!value) return [0, size - 1];
  const m = /^bytes=(\d*)-(\d*)$/.exec(value);
  if (!m || (!m[1] && !m[2])) return null;
  const start = m[1] ? Number(m[1]) : Math.max(0, size - Number(m[2]));
  const end = m[1] && m[2] ? Math.min(Number(m[2]), size - 1) : size - 1;
  return start <= end && start < size ? [start, end] : null;
}
async function serve(req, res, s, f) {
  if (!f?.read || f.kind === 'zip' || !['GET', 'HEAD'].includes(req.method)) return res.writeHead(404).end();
  const tag = '"' + s.id + '-' + f.slot + '"';
  res.setHeader('Accept-Ranges', 'bytes');
  res.setHeader('ETag', tag);
  if (req.headers['if-match'] && !['*', tag].includes(req.headers['if-match']))
    return res.writeHead(412).end();
  const range = parseRange(req.headers.range, f.size);
  if (!range) return res.writeHead(416, { 'Content-Range': 'bytes */' + f.size }).end();
  const [start, end] = range;
  if (req.method !== 'HEAD') await page(s, f, Math.floor(start / PAGE));
  if (res.destroyed) return;
  res.setHeader(
    'Content-Type',
    f.kind === 'subtitle'
      ? 'text/plain; charset=utf-8'
      : mediaTypes[extname(f.name).slice(1).toLowerCase()] || 'application/octet-stream',
  );
  res.setHeader('Content-Length', end - start + 1);
  if (req.headers.range) res.setHeader('Content-Range', `bytes ${start}-${end}/${f.size}`);
  res.writeHead(req.headers.range ? 206 : 200);
  if (req.method === 'HEAD') return res.end();
  for (let at = start; at <= end && !res.destroyed;) {
    const n = Math.floor(at / PAGE);
    const data = await page(s, f, n);
    const chunk = data.subarray(at % PAGE, Math.min(PAGE, end + 1 - n * PAGE));
    if (res.destroyed) return;
    const draining = !res.write(chunk);
    at += chunk.length;
    if (!s.controller.signal.aborted) {
      const ahead = n - Math.floor(start / PAGE) >= 2 ? 3 : 1;
      for (let j = 1; j <= ahead && (n + j) * PAGE <= end; j++) page(s, f, n + j).catch(() => {});
    }
    if (draining) {
      const abort = new AbortController();
      const cancel = () => abort.abort();
      res.once('close', cancel);
      try {
        await once(res, 'drain', { signal: AbortSignal.any([abort.signal, AbortSignal.timeout(30000)]) });
      } finally {
        res.off('close', cancel);
      }
    }
  }
  res.end();
}
function describe(s) {
  const hasVideos = s.files.some((f) => f.kind === 'video');
  const entries = s.files.filter((f) => f.kind === 'zip' || f.kind === (hasVideos ? 'video' : 'audio'));
  if (!entries.length)
    throw Error('No seekable media found. Use stored ZIP files without encryption or general compression.');
  entries.sort((a, b) => {
    const x = episode(a),
      y = episode(b);
    if (x !== null && y !== null && x !== y) return x - y;
    if (x === null && y !== null) return 1;
    if (y === null && x !== null) return -1;
    return sort.compare(a.name, b.name);
  });
  return {
    session: s.id,
    hash: s.peer?.hash,
    entries: entries.map(({ name, id, size, key, slot, kind, part }) => ({
      name,
      id,
      size,
      key,
      slot,
      kind,
      part,
    })),
  };
}
function register(s, entries, part) {
  if (s.files.length + entries.length > 20000) throw Error('Too many entries');
  for (const f of entries)
    if (f.kind !== 'other' && f.size) s.files.push({ ...f, part, slot: s.files.length });
}
function sidecars(s, f) {
  const stem = f.name.replace(/\.[^.]+$/, '').toLowerCase();
  const code = episode(f);
  return s.files
    .filter((t) => {
      const name = t.name.toLowerCase();
      return (
        t.kind === 'subtitle' &&
        t.part === f.part &&
        t.size <= MAX &&
        (name.startsWith(stem + '.') || (code !== null && code === episode(t)))
      );
    })
    .slice(0, 12);
}
async function body(req) {
  let len = 0;
  const chunks = [];
  for await (const b of req) {
    len += b.length;
    if (len > 12 * 1024 * 1024) throw Error('Input too large');
    chunks.push(b);
  }
  return JSON.parse(Buffer.concat(chunks).toString());
}
export async function collections(req, res, pathname, options = {}) {
  res.removeHeader('Access-Control-Allow-Origin');
  res.setHeader('Cache-Control', 'private, no-store');
  res.setHeader('Cross-Origin-Resource-Policy', 'same-origin');
  const send = (data) => {
    res.setHeader('Content-Type', 'application/json');
    res.end(JSON.stringify(data));
  };
  const [op, id, slot] = pathname.slice('/api/collections/'.length).split('/');
  let s = sessions.get(id),
    created = false;
  if (s) {
    s.last = Date.now();
    s.busy++;
  }
  try {
    if (op === 'media') return s ? await serve(req, res, s, s.files[Number(slot)]) : res.writeHead(404).end();
    if (
      req.method !== 'POST' ||
      req.headers['x-valor-collection'] !== '1' ||
      !['same-origin', undefined].includes(req.headers['sec-fetch-site'])
    )
      return res.writeHead(403).end();
    const data = await body(req);
    if (op === 'open' && !id) {
      if (!data || typeof data !== 'object') throw Error('Invalid source');
      if (data.torrent && typeof data.torrent !== 'string') throw Error('Invalid torrent');
      if (
        data.urls &&
        (!Array.isArray(data.urls) || data.urls.some((u) => typeof u !== 'string' || u.length > 16384))
      )
        throw Error('Invalid archive link');
      if (sessions.size >= 12) throw Error('Too many active collections. Close a collection and retry.');
      const token = randomBytes(24).toString('hex');
      s = { id: token, controller: new AbortController(), files: [], last: Date.now(), busy: 1 };
      sessions.set(token, s);
      created = true;
      const abort = () => {
        if (!res.writableEnded) retire(token);
      };
      res.once('close', abort);
      const signal = s.controller.signal;
      if (data.torrent) {
        if ([...sessions.values()].filter((session) => session.swarm).length >= 3)
          throw Error('Close a torrent before starting another one.');
        s.swarm = true;
        if (!options.local || !/^https?:\/\/(localhost|127\.0\.0\.1)(:\d+)?$/.test(req.headers.origin || ''))
          throw Error('Peer playback requires a local Valor session.');
        s.peer = await swarm(data.torrent, signal);
        register(s, s.peer.entries, 0);
      } else {
        if (!Array.isArray(data.urls) || !data.urls.length || data.urls.length > 16)
          throw Error('Supply 1–16 ZIP links');
        for (const [part, url] of data.urls.entries()) {
          let source;
          try {
            source = await (options.remote || remote)(url, signal);
          } catch (err) {
            if (data.sniff && !signal.aborted) {
              retire(token);
              return send({ direct: true });
            }
            throw err;
          }
          if (data.sniff && source.magic.readUInt32LE() !== 0x04034b50) {
            retire(token);
            return send({ direct: true });
          }
          register(s, await directory(source), part);
        }
      }
      return send(describe(s));
    }
    if (!s) return res.writeHead(410).end(JSON.stringify({ error: 'Session expired. Reopen the source.' }));
    if (op === 'close') {
      retire(id);
      return send({});
    }
    if (op === 'stats') return send(s.peer ? await s.peer.stats() : {});
    const f = s.files[Number(slot)];
    if (op !== 'select' || !f || f.kind === 'subtitle') throw Error('Invalid selection');
    const subs = sidecars(s, f);
    if (s.peer) await s.peer.focus(f.part === 0 ? [f.id, ...subs.map((t) => t.id)] : [f.part - 1]);
    f.read ??= await f.open();
    if (f.kind === 'zip') {
      if (!s.files.some((t) => t.part === f.id + 1)) register(s, await directory(f), f.id + 1);
      return send(describe({ ...s, files: s.files.filter((t) => t.part === f.id + 1) }));
    }
    const route = (t) => '/api/collections/media/' + id + '/' + t.slot;
    const subtitles = [];
    for (const sub of subs) {
      try {
        sub.read ??= await sub.open();
        subtitles.push({ name: sub.name, url: route(sub) });
      } catch {
        /* optional sidecar */
      }
    }
    return send({ url: route(f), subtitles });
  } catch (e) {
    if (created && s) retire(s.id);
    if (res.headersSent || res.destroyed) return res.destroy();
    res.statusCode = 400;
    send({ error: e.code ? 'Could not reach the archive host. Check the link and try again.' : e.message });
  } finally {
    if (s) {
      s.last = Date.now();
      s.busy--;
    }
  }
}
