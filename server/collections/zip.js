import { createHash } from 'node:crypto';
export const MAX = 8 * 1024 ** 2;
const BLOCK = 32768;
const word = (b, i) => b.readUInt16LE(i);
const int = (b, i) => b.readUInt32LE(i);
const wide = (b, i) => Number(b.readBigUInt64LE(i));
function check(ok, reason = 'Invalid or incomplete ZIP directory') {
  if (!ok) throw Error(reason);
}
export const fingerprint = (name, size) =>
  createHash('sha256')
    .update(JSON.stringify([name, size]))
    .digest('hex');
export const kind = (name) =>
  /\.(mp4|m4v|mkv|webm|mov|ogv|avi|ts|mpeg|mpg)$/i.test(name)
    ? 'video'
    : /\.(m4a|aac|mp3|ogg|opus|flac|wav)$/i.test(name)
      ? 'audio'
      : /\.(vtt|srt|ass|ssa)$/i.test(name)
        ? 'subtitle'
        : /\.zip$/i.test(name)
          ? 'zip'
          : 'other';

export async function directory(source) {
  const start = Math.max(0, source.size - 69729);
  const tail = await source.read(start, source.size - start);
  async function get(at, n) {
    check(Number.isSafeInteger(at) && at >= 0 && n <= MAX && at + n <= source.size);
    return at >= start ? tail.subarray(at - start, at - start + n) : source.read(at, n);
  }
  let end = tail.length - 22;
  for (; end >= 0; end--) {
    if (int(tail, end) !== 0x06054b50) continue;
    const after = end + 22 + word(tail, end + 20);
    if (after <= tail.length && tail.length - after <= 4096 && !tail.subarray(after).some(Boolean)) break;
  }
  check(end >= 0, 'ZIP end record missing. Check the link or use a complete archive.');
  const split = 'Split ZIPs are unsupported. Supply independent archives.';
  check(!int(tail, end + 4) && word(tail, end + 8) === word(tail, end + 10), split);
  let count = word(tail, end + 10),
    length = int(tail, end + 12),
    offset = int(tail, end + 16),
    limit = start + end;
  if (count === 65535 || length === 0xffffffff || offset === 0xffffffff) {
    const locator = await get(limit - 20, 20);
    check(int(locator, 0) === 0x07064b50 && !int(locator, 4) && int(locator, 16) === 1, split);
    const pos = wide(locator, 8),
      record = await get(pos, 56);
    check(int(record, 0) === 0x06064b50 && wide(record, 4) >= 44 && pos + 12 + wide(record, 4) <= limit - 20);
    check(!int(record, 16) && !int(record, 20) && wide(record, 24) === wide(record, 32), split);
    count = wide(record, 32);
    length = wide(record, 40);
    offset = wide(record, 48);
    limit = pos;
  }
  check(count <= 20000 && length <= MAX, 'ZIP index exceeds 20,000 entries or 8 MiB');
  check(offset + length <= limit);
  const table = await get(offset, length),
    entries = [];
  let cursor = 0;
  for (let id = 0; id < count; id++) {
    const row = table.subarray(cursor);
    check(row.length >= 46 && int(row, 0) === 0x02014b50);
    const flags = word(row, 8),
      method = word(row, 10),
      n = word(row, 28),
      x = word(row, 30);
    const bytes = 46 + n + x + word(row, 32);
    check(bytes <= row.length && word(row, 34) === 0);
    cursor += bytes;
    const raw = row.subarray(46, 46 + n),
      name = raw.toString().replaceAll('\\', '/');
    if (kind(name) === 'other' || kind(name) === 'zip' || /(^|\/)(__MACOSX|\._[^/]*)($|\/)/.test(name))
      continue;
    let fields = [int(row, 24), int(row, 20), int(row, 42)];
    if (fields.includes(0xffffffff)) {
      let extra = row.subarray(46 + n, 46 + n + x);
      while (extra.length >= 4 && word(extra, 0) !== 1) extra = extra.subarray(4 + word(extra, 2));
      check(extra.length >= 4 && word(extra, 0) === 1);
      let p = 4;
      fields = fields.map((v) => {
        if (v !== 0xffffffff) return v;
        p += 8;
        check(p <= extra.length && p <= 4 + word(extra, 2));
        return wide(extra, p - 8);
      });
    }
    const [size, packed, local] = fields;
    check(fields.every(Number.isSafeInteger) && local + 30 + packed <= offset);
    if (
      !size ||
      flags & 0x2041 ||
      !((method === 0 && size === packed) || (method === 8 && packed === size + 5 * Math.ceil(size / BLOCK)))
    )
      continue;
    async function open() {
      const h = await source.read(local, 30);
      check(
        int(h, 0) === 0x04034b50 && word(h, 6) === flags && word(h, 8) === method && word(h, 26) === n,
        'ZIP header mismatch',
      );
      const payload = local + 30 + n + word(h, 28);
      check(payload + packed <= offset && (await source.read(local + 30, n)).equals(raw));
      async function read(at, len) {
        check(at >= 0 && len > 0 && at + len <= size);
        if (!method) return source.read(payload + at, len);
        const first = Math.floor(at / BLOCK),
          last = Math.floor((at + len - 1) / BLOCK);
        const from = first * (BLOCK + 5);
        const data = await source.read(payload + from, Math.min(packed, (last + 1) * (BLOCK + 5)) - from);
        const parts = [];
        for (let i = first, p = 0; i <= last; i++) {
          const base = i * BLOCK,
            k = Math.min(BLOCK, size - base);
          check(
            data[p] === Number(base + k === size) &&
              word(data, p + 1) === k &&
              word(data, p + 3) === (65535 ^ k),
            'Only stored DEFLATE blocks are seekable',
          );
          parts.push(data.subarray(p + 5 + Math.max(0, at - base), p + 5 + Math.min(k, at + len - base)));
          p += 5 + k;
        }
        return Buffer.concat(parts);
      }
      if (method) for (const pos of new Set([0, Math.floor(size / 2), size - 1])) await read(pos, 1);
      return read;
    }
    const cacheId = source.validator && [source.validator, local, method, packed, size];
    entries.push({ name, size, id, kind: kind(name), key: fingerprint(name, size), open, cacheId });
  }
  return entries;
}
