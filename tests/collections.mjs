import test from 'node:test';
import assert from 'node:assert/strict';
import http from 'node:http';
import { once } from 'node:events';
import { collections, parseRange } from '../server/collections/index.js';
import { directory } from '../server/collections/zip.js';
import { normalize, remote } from '../server/collections/sources.js';

import { zip } from './collection-fixture.mjs';
const input = (b) => ({ size: b.length, read: async (at, n) => b.subarray(at, at + n) });
const data = Buffer.alloc(2350000);
for (let i = 0; i < data.length; i++) data[i] = i % 251;

test('ZIP64, stored blocks across boundaries, encryption and header checks', async () => {
  const fixture = zip(
    [
      ['video.mp4', data, 8],
      ['private.mp4', data, 0, 1],
      ['README', '...'],
    ],
    true,
  );
  const items = await directory(input(fixture));
  assert.equal(items.length, 1);
  const read = await items[0].open();
  assert.deepEqual(await read(32766, 80000), data.subarray(32766, 112766));
  fixture[8] = 0;
  await assert.rejects(items[0].open(), /mismatch/);
  await assert.rejects(directory(input(fixture.subarray(0, -12))), /end record/);
});
test('stable order, sidecars, byte ranges, validators, shared page reads and close', async (t) => {
  const archive = zip([
    ['readme.txt', 'x'],
    ['S01E10.mp4', 'last'],
    ['S01E2.en.srt', 'captions'],
    ['S01E2.mp4', data],
  ]);
  let reads = 0;
  const server = http.createServer((req, res) =>
    collections(req, res, req.url, {
      remote: async () => ({
        ...input(archive),
        read: async (at, n) => {
          reads++;
          return archive.subarray(at, at + n);
        },
      }),
    }),
  );
  server.listen(0, '127.0.0.1');
  await once(server, 'listening');
  t.after(() => server.close());
  const origin = 'http://127.0.0.1:' + server.address().port;
  const post = (path, body = {}) =>
    fetch(origin + '/api/collections/' + path, {
      method: 'POST',
      headers: { 'x-valor-collection': '1' },
      body: JSON.stringify(body),
    });
  const list = await (await post('open', { urls: ['https://example.org/show.zip'] })).json();
  assert.deepEqual(
    list.entries.map((f) => f.id),
    [3, 1],
  );
  const item = await (await post('select/' + list.session + '/' + list.entries[0].slot)).json();
  assert.equal(await (await fetch(origin + item.subtitles[0].url)).text(), 'captions');
  const url = origin + item.url;
  const head = await fetch(url, { method: 'HEAD' });
  assert.equal(Number(head.headers.get('content-length')), data.length);
  const before = reads;
  await Promise.all(
    [1, 2].map(async () => {
      const r = await fetch(url, { headers: { range: 'bytes=2097150-2097159' } });
      assert.equal(r.status, 206);
      assert.equal(r.headers.get('content-range'), 'bytes 2097150-2097159/2350000');
      assert.deepEqual(Buffer.from(await r.arrayBuffer()), data.subarray(2097150, 2097160));
    }),
  );
  assert.equal(reads - before, 2);
  assert.equal((await fetch(url, { headers: { range: 'bytes=2500000-' } })).status, 416);
  assert.equal((await fetch(url, { headers: { 'if-match': '"stale"' } })).status, 412);
  await post('close/' + list.session);
  assert.equal((await fetch(url)).status, 404);
  assert.equal(parseRange('bytes=0-1,5-7', 20), null);
  assert.deepEqual(parseRange('bytes=-3', 20), [17, 19]);
});
test('HTTP requires exact 206 and validator and blocks private origins', async (t) => {
  const signal = new AbortController().signal;
  await assert.rejects(remote('http://127.0.0.1/archive.zip', signal), /public address/);
  assert.equal(normalize('https://pixeldrain.com/u/abc').pathname, '/api/file/abc');
  assert.equal(
    normalize('https://onlinezipviewer.com/?url=https%3A%2F%2Fexample.org%2Fa.zip').hostname,
    'example.org',
  );
  const archive = zip([['episode.mp4', data]]);
  let changed = false;
  const server = http.createServer((req, res) => {
    const [a, b] = parseRange(req.headers.range, archive.length);
    if (a) assert.equal(req.headers['if-match'], '"one"');
    res.writeHead(206, {
      'Content-Range': `bytes ${a}-${b}/${archive.length}`,
      ETag: changed ? '"two"' : '"one"',
    });
    res.end(archive.subarray(a, b + 1));
  });
  server.listen(0, '127.0.0.1');
  await once(server, 'listening');
  t.after(() => server.close());
  const get = http.get;
  t.mock.method(http, 'get', (_url, opts, done) =>
    get('http://127.0.0.1:' + server.address().port, { headers: opts.headers }, done),
  );
  const source = await remote('http://93.184.216.34/show.zip', signal);
  assert.equal((await directory(source)).length, 1);
  changed = true;
  await assert.rejects(source.read(10, 10), /consistent/);
});
