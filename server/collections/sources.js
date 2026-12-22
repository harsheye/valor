import http from 'node:http';
import https from 'node:https';
import { lookup } from 'node:dns/promises';
import { setTimeout as delay } from 'node:timers/promises';
import { spawn } from 'node:child_process';
import { createInterface } from 'node:readline';
import { mkdtemp, rm, readdir, lstat } from 'node:fs/promises';
import { existsSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import ipaddr from 'ipaddr.js';
import { MAX, kind } from './zip.js';

export function normalize(input) {
  let u = new URL(input);
  if (/^(www\.)?onlinezipviewer\.com$/.test(u.hostname)) u = new URL(u.searchParams.get('url'));
  const share = u.pathname.match(/^\/u\/([\w-]+)\/?$/);
  if (share && /^(www\.)?pixeldrain\.com$/.test(u.hostname))
    u = new URL('https://pixeldrain.com/api/file/' + share[1] + '?download');
  if (!['http:', 'https:'].includes(u.protocol) || u.username || u.password)
    throw Error('Use a direct HTTP or HTTPS link');
  return u;
}

async function request(url, headers, signal, depth = 0) {
  const u = normalize(url);
  const address = (await lookup(u.hostname.replace(/^\[|\]$/g, ''), { family: 4 })).address;
  if (ipaddr.parse(address).range() !== 'unicast') throw Error('Archive host must have a public address');
  const response = await new Promise((resolve, reject) => {
    const client = u.protocol === 'https:' ? https : http;
    client
      .get(
        u,
        {
          headers: { ...headers, 'accept-encoding': 'identity' },
          family: 4,
          agent: false,
          lookup: (_host, _opts, cb) => cb(null, address, 4),
          signal: AbortSignal.any([signal, AbortSignal.timeout(25000)]),
        },
        resolve,
      )
      .on('error', reject);
  });
  if (response.statusCode >= 300 && response.statusCode < 400 && response.headers.location) {
    response.destroy();
    if (depth >= 4) throw Error('Too many redirects');
    return request(new URL(response.headers.location, u), headers, signal, depth + 1);
  }
  return response;
}
async function collect(response, max) {
  const chunks = [];
  let count = 0;
  for await (const chunk of response) {
    count += chunk.length;
    if (count > max) throw Error('Response exceeds size limit');
    chunks.push(chunk);
  }
  return Buffer.concat(chunks);
}
export async function remote(url, signal) {
  const source = { size: 0 };
  let tag;
  async function read(at, len) {
    if (len <= 0 || len > MAX || at < 0 || (source.size && at + len > source.size))
      throw Error('Invalid archive offset');
    const end = at + len - 1;
    const r = await request(
      url,
      { Range: 'bytes=' + at + '-' + end, ...(tag ? { 'If-Match': tag } : {}) },
      signal,
    );
    const h = r.headers;
    const size = Number(h['content-range']?.split('/')[1]);
    if (
      r.statusCode !== 206 ||
      !Number.isSafeInteger(size) ||
      size <= end ||
      h['content-range'] !== 'bytes ' + at + '-' + end + '/' + size ||
      (source.size && size !== source.size) ||
      (tag && h.etag && tag !== h.etag) ||
      (h['content-encoding'] && h['content-encoding'] !== 'identity')
    ) {
      r.destroy();
      throw Object.assign(
        Error('Archive host must support consistent HTTP byte ranges (206). Check the direct download link.'),
        { fatal: true },
      );
    }
    source.size = size;
    if (/^".*"$/.test(h.etag)) tag = h.etag;
    const b = await collect(r, len);
    if (b.length !== len) throw Error('Short archive read');
    return b;
  }
  source.magic = await read(0, 4);
  if (tag) source.validator = [url, source.size, tag];
  source.read = async (at, len) => {
    for (const ms of [0, 250, 750, 1500, 2500]) {
      if (ms) await delay(ms, null, { signal });
      try {
        return await read(at, len);
      } catch (e) {
        if (e.fatal || signal.aborted || ms === 2500) throw e;
      }
    }
  };
  return source;
}

// Count allocated blocks, since a seek may leave holes in a large sparse file.
async function allocated(dir) {
  let total = 0;
  for (const entry of await readdir(dir, { withFileTypes: true })) {
    const p = join(dir, entry.name);
    if (entry.isDirectory()) total += await allocated(p);
    else if (entry.isFile()) total += (await lstat(p)).blocks * 512;
  }
  return total;
}

export async function swarm(input, signal) {
  let source = input;
  if (/^https?:/i.test(input)) {
    const response = await request(input, {}, signal);
    if (response.statusCode !== 200) {
      response.destroy();
      throw Error('Could not download torrent metadata');
    }
    source = (await collect(response, MAX)).toString('base64');
  }
  if (/^magnet:\?/i.test(source)) {
    const params = new URL(source).searchParams;
    if (!params.getAll('xt').some((t) => /^urn:btih:(?:[0-9a-f]{40}|[a-z2-7]{32})$/i.test(t)))
      throw Error('A BitTorrent v1 info hash is required.');
    source = 'magnet:?' + params.toString();
  } else if (!/^[a-zA-Z0-9+/]+=*$/.test(source) || Buffer.byteLength(source, 'base64') > MAX) {
    throw Error('Invalid torrent metadata');
  }
  const binary = ['release', 'debug']
    .map((mode) =>
      join(
        import.meta.dirname,
        '../swarm/target',
        mode,
        'valor-web-swarm' + (process.platform === 'win32' ? '.exe' : ''),
      ),
    )
    .find((p) => existsSync(p));
  if (!binary) throw Error('Torrent helper missing. Run npm run build:swarm on the Valor host.');
  signal.throwIfAborted();
  const cwd = await mkdtemp(join(tmpdir(), 'valor-swarm-'));
  const child = spawn(binary, [], {
    cwd,
    stdio: ['pipe', 'pipe', 'ignore'],
    env: { HOME: cwd, PATH: process.env.PATH, VALOR_TORRENT_DHT: process.env.VALOR_TORRENT_DHT },
  });
  const pending = new Map();
  let seq = 0;
  let exceeded = false,
    checking = false;
  const stop = () => child.kill();
  const quota = Number(process.env.VALOR_TORRENT_CACHE_MB ?? 10240) * 1024 ** 2;
  const monitor = setInterval(async () => {
    if (!quota || checking) return;
    checking = true;
    try {
      if ((await allocated(cwd)) > quota) {
        exceeded = true;
        stop();
      }
    } catch {
      /* A partial file can disappear between enumeration and stat. */
    } finally {
      checking = false;
    }
  }, 5000);
  monitor.unref();
  signal.addEventListener('abort', stop, { once: true });
  child.stdin.on('error', stop);
  child.on('error', stop);
  child.once('close', () => {
    clearInterval(monitor);
    signal.removeEventListener('abort', stop);
    for (const fn of pending.values()) fn(null);
    rm(cwd, { recursive: true, force: true }).catch(() => {});
  });
  createInterface({ input: child.stdout }).on('line', (line) => {
    try {
      const msg = JSON.parse(line);
      pending.get(msg.seq)?.(msg.result);
    } catch {
      stop();
    }
  });
  function call(data) {
    return new Promise((resolve, reject) => {
      if (exceeded) return reject(Error('Torrent disk quota exceeded. Close the collection.'));
      if (signal.aborted || child.exitCode !== null || child.killed || pending.size >= 12)
        return reject(Error('Peer session unavailable'));
      const id = seq++;
      const timer = setTimeout(
        () => {
          pending.get(id)?.(null);
          stop();
        },
        id ? 95000 : 185000,
      );
      pending.set(id, (value) => {
        clearTimeout(timer);
        pending.delete(id);
        if (value == null) reject(Error('Torrent unavailable. Check metadata and peer availability.'));
        else resolve(value);
      });
      child.stdin.write((id ? JSON.stringify({ ...data, seq: id }) : source) + '\n');
    });
  }
  if (signal.aborted) stop();
  const { hash, entries } = await call();
  for (const f of entries) {
    f.kind = kind(f.name);
    f.key = hash + '-' + f.id;
    f.open = async () => async (start, len) => Buffer.from(await call({ id: f.id, start, len }), 'base64');
  }
  return { hash, entries, stats: () => call({ op: 'stats' }), focus: (ids) => call({ op: 'focus', ids }) };
}
