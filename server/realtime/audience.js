import { isIP } from 'node:net';

export const defaults = { header: 'socket', proxies: [], location: true, keepHost: true };

export function validateProxy(input) {
  if (!['socket','x-forwarded-for','x-real-ip','cf-connecting-ip'].includes(input?.header)
    || !Array.isArray(input.proxies) || input.proxies.length > 64
    || input.proxies.some(ip => typeof ip !== 'string' || !isIP(ip))
    || (input.header !== 'socket' && !input.proxies.length)
    || typeof input.location !== 'boolean' || typeof input.keepHost !== 'boolean') {
    throw new Error('Choose an address source and supply the IP of each trusted proxy.');
  }
  return { header: input.header, proxies: [...new Set(input.proxies.map(normalize))],
    location: input.location, keepHost: input.keepHost };
}

function normalize(ip = '') {
  return ip === '::1' ? '127.0.0.1' : ip.replace(/^::ffff:/i, '');
}

export function clientAddress(req, config = defaults) {
  const peer = normalize(req.socket?.remoteAddress || '127.0.0.1');
  if (config.header === 'socket' || !config.proxies.includes(peer)) return peer;
  const chain = String(req.headers[config.header] || '').split(',').map(s => normalize(s.trim()));
  if (chain.some(ip => !isIP(ip))) return peer;
  if (config.header !== 'x-forwarded-for') return chain.length === 1 ? chain[0] : peer;
  return chain.reverse().find(ip => !config.proxies.includes(ip)) || peer;
}

export function attribution(req, url, config = defaults) {
  const h = req.headers;
  const dest = h['sec-fetch-dest'];
  const page = req.method === 'GET' && !/^\/(api|auth|admin|users\/admin|assets)(\/|$)/.test(url.pathname)
    && (['iframe','document','frame'].includes(dest) || (!dest && h.accept?.includes('text/html')));
  let ref;
  try { ref = new URL(h['x-embed-referrer'] || h.referer || h.referrer); } catch {}
  const internal = ref && ref.host === h.host;
  const embedded = ['iframe','frame'].includes(dest) || /^\/(api\/)?embed(\/|$)/.test(url.pathname)
    || ['1','true','yes'].includes(url.searchParams.get('embed')) || !!h['x-embed-referrer']
    || (!page && internal && /^\/embed(\/|$)/.test(ref.pathname));
  const host = config.keepHost && ref && !internal && /^https?:$/.test(ref.protocol) ? ref.hostname : '';
  return { page: Boolean(page), isEmbed: Boolean(embedded), referer: host ? ref.origin : '', host };
}

export function initializeAudience(db) {
  db.exec(`CREATE TABLE IF NOT EXISTS admin_media_access (
    device_id TEXT NOT NULL, ip TEXT, user_id TEXT, profile_name TEXT, title TEXT, accessed_at INTEGER NOT NULL);
    CREATE INDEX IF NOT EXISTS media_device_time ON admin_media_access(device_id, accessed_at DESC);`);
  db.exec(`CREATE TABLE IF NOT EXISTS admin_page_views (
    hour INTEGER, source TEXT, host TEXT, device TEXT, browser TEXT, os TEXT, country TEXT, city TEXT,
    views INTEGER NOT NULL, PRIMARY KEY(hour,source,host,device,browser,os,country,city))`);
}

export function pageView(db, event, geo, time) {
  if (!event.page || event.statusCode >= 400 || (event.statusCode >= 300 && event.statusCode !== 304)) return;
  db.prepare(`INSERT INTO admin_page_views VALUES (?,?,?,?,?,?,?,?,1)
    ON CONFLICT DO UPDATE SET views=views+1`).run(Math.floor(time/3600000),
    event.isEmbed ? 'Embed' : 'Website', event.host || '', event.device, event.browser, event.os,
    geo.country || 'Unknown',geo.city || 'Unknown');
}

export async function audience(store, hours = 24) {
  const first = Math.floor(Date.now()/3600000) - hours + 1;
  const db = store.sqliteDb;
  const groups = {};
  for (const key of ['source','host','device','browser','os','country','city']) {
    groups[key] = db.prepare(`SELECT ${key} AS name, sum(views) AS count FROM admin_page_views
      WHERE hour >= ? AND ${key} <> '' GROUP BY ${key} ORDER BY count DESC LIMIT 10`).all(first);
  }
  const buckets = db.prepare('SELECT hour,source,sum(views) AS views FROM admin_page_views WHERE hour>=? GROUP BY hour,source').all(first);
  const ticks = Array.from({length:hours}, (_,i) => ({time:(first+i)*3600000, Website:0, Embed:0, requests:0}));
  for (const row of buckets) if (ticks[row.hour-first]) ticks[row.hour-first][row.source] = row.views;
  const sql = 'SELECT count(*) AS total, count(distinct session_id) AS sessions, sum(bytes_transferred) AS bytes, sum(case when status_code >=400 then 1 else 0 end) AS errors FROM analytics_traffic_logs WHERE created_at >= ';
  const since = new Date(first*3600000).toISOString();
  const metrics = store.isPgConnected
    ? (await store.pgPool.query(sql+'$1',[since])).rows[0]
    : db.prepare(sql+'datetime(?)').get(since);
  const traffic = store.isPgConnected
    ? (await store.pgPool.query('SELECT floor(extract(epoch FROM created_at)/3600) AS hour, count(*) AS n FROM analytics_traffic_logs WHERE created_at >= $1 GROUP BY 1',[since])).rows
    : db.prepare('SELECT unixepoch(created_at)/3600 AS hour, count(*) AS n FROM analytics_traffic_logs WHERE created_at >= datetime(?) GROUP BY 1').all(since);
  for (const row of traffic) if (ticks[row.hour-first]) ticks[row.hour-first].requests = Number(row.n);
  return { groups, ticks, metrics, since };
}

// No automatic deletion until the operator explicitly saves an enabled policy.
export async function pruneAnalytics(store, policy, now = Date.now()) {
  if (!policy.autoPruneEnabled || !policy.confirmed) return;
  const {rawLogsRetentionDays:raw,aggregatesRetentionDays:agg} = policy;
  if (![raw,agg].every(n => Number.isInteger(n) && n >= 1 && n <= 3650)) throw Error('Invalid retention');
  const before = new Date(now - raw*86400000).toISOString();
  const db = store.sqliteDb;
  if (store.isPgConnected) await store.pgPool.query('DELETE FROM analytics_traffic_logs WHERE created_at < $1',[before]);
  db.prepare('DELETE FROM analytics_traffic_logs WHERE created_at < datetime(?)').run(before);
  db.prepare('DELETE FROM admin_media_access WHERE accessed_at < ?').run(Date.parse(before));
  db.prepare('DELETE FROM admin_page_views WHERE hour < ?').run(Math.floor(now/3600000)-24*agg);
}
