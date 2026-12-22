const le = (n, bytes = 4) => {
  const b = Buffer.alloc(bytes);
  if (bytes === 8) b.writeBigUInt64LE(BigInt(n));
  else b.writeUIntLE(n, 0, bytes);
  return b;
};
const word = (n) => le(n, 2),
  wide = (n) => le(n, 8),
  join = (...parts) => Buffer.concat(parts);
export function zip(files, zip64 = false) {
  let data = Buffer.alloc(0),
    table = Buffer.alloc(0);
  for (const [filename, raw, method = 0, flags = 0] of files) {
    const name = Buffer.from(filename);
    const bytes = Buffer.from(raw);
    let packed = bytes;
    if (method === 8) {
      const blocks = [];
      for (let i = 0; i < bytes.length; i += 32768) {
        const b = bytes.subarray(i, i + 32768);
        blocks.push(
          Buffer.from([Number(i + b.length === bytes.length)]),
          word(b.length),
          word(65535 ^ b.length),
          b,
        );
      }
      packed = join(...blocks);
    }
    const extra = zip64
      ? join(word(1), word(24), wide(bytes.length), wide(packed.length), wide(data.length))
      : Buffer.alloc(0);
    const value = (n) => le(zip64 ? 0xffffffff : n);
    const common = join(
      word(20),
      word(flags),
      word(method),
      le(0),
      le(0),
      value(packed.length),
      value(bytes.length),
      word(name.length),
      word(extra.length),
    );
    table = join(table, le(0x02014b50), word(20), common, Buffer.alloc(10), value(data.length), name, extra);
    data = join(data, le(0x04034b50), common, name, extra, packed);
  }
  const n = files.length;
  const records = zip64
    ? join(
        le(0x06064b50),
        wide(44),
        le(0),
        wide(0),
        wide(n),
        wide(n),
        wide(table.length),
        wide(data.length),
        le(0x07064b50),
        le(0),
        wide(data.length + table.length),
        le(1),
      )
    : Buffer.alloc(0);
  return join(
    data,
    table,
    records,
    le(0x06054b50),
    le(0),
    word(n),
    word(n),
    le(table.length),
    le(zip64 ? 0xffffffff : data.length),
    word(3),
    Buffer.from('abc'),
    Buffer.alloc(8),
  );
}
