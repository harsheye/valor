// No external peers or trackers. Exercise the native helper and its metadata protocol.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { swarm } from '../server/collections/sources.js';

test('private torrent preserves real file IDs, hash, selection and stats', async () => {
  process.env.VALOR_TORRENT_DHT = '0';
  const content = Buffer.from('abcdef');
  const piece = createHash('sha1').update(content).digest();
  const info = Buffer.concat([
    Buffer.from(
      'd5:filesld6:lengthi1e4:pathl8:note.txteed6:lengthi2e4:pathl5:B.mp4eed6:lengthi3e4:pathl5:A.mp4eee4:name4:Test12:piece lengthi16384e6:pieces20:',
    ),
    piece,
    Buffer.from('7:privatei1ee'),
  ]);
  const torrent = Buffer.concat([Buffer.from('d4:info'), info, Buffer.from('e')]);
  const controller = new AbortController();
  try {
    const result = await swarm(torrent.toString('base64'), controller.signal);
    assert.equal(result.hash, createHash('sha1').update(info).digest('hex'));
    assert.deepEqual(
      result.entries.map((f) => [f.id, f.name]),
      [
        [0, 'note.txt'],
        [1, 'B.mp4'],
        [2, 'A.mp4'],
      ],
    );
    await result.focus([2]);
    const stats = await result.stats();
    assert.equal(stats.files.length, 3);
    assert.equal(stats.peers, 0);
  } finally {
    controller.abort();
  }
});
