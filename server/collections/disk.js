// Only cache byte ranges with a strong validator. URLs (including tokens) never
// become path components. The on-disk cache is opt-in and bounded by mtime.
import { createHash, randomUUID } from 'node:crypto';
import { mkdir, readFile, readdir, rename, stat, unlink, writeFile } from 'node:fs/promises';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';

const dir = fileURLToPath(new URL('../../.valor_data/zip-pages/', import.meta.url));
const limit = Number(process.env.VALOR_ZIP_CACHE_MB || 0) * 1024 ** 2;
let writes = Promise.resolve();
async function evict() {
  const names = (await readdir(dir)).filter((n) => /^[a-f0-9]{64}$/.test(n));
  const files = await Promise.all(
    names.map(async (name) => {
      const path = join(dir, name);
      return { path, ...(await stat(path)) };
    }),
  );
  let bytes = 0;
  for (const item of files.sort((a, b) => b.mtimeMs - a.mtimeMs)) {
    bytes += item.size;
    if (bytes > limit) await unlink(item.path);
  }
}
export async function diskPage(entry, at, len, load) {
  if (!entry.cacheId || !(limit >= len)) return load();
  const name = createHash('sha256')
    .update(JSON.stringify([entry.cacheId, at, len]))
    .digest('hex');
  const path = join(dir, name);
  try {
    const data = await readFile(path);
    if (data.length === len) return data;
  } catch {
    /* cache miss */
  }
  const data = await load();
  if (data.length === len) {
    writes = writes
      .then(async () => {
        await mkdir(dir, { recursive: true, mode: 0o700 });
        const tmp = join(dir, randomUUID());
        try {
          await writeFile(tmp, data, { mode: 0o600 });
          await rename(tmp, path);
          await evict();
        } finally {
          await unlink(tmp).catch(() => {});
        }
      })
      .catch(() => {});
    await writes;
  }
  return data;
}
