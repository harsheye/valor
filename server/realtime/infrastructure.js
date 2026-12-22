import { performance } from 'node:perf_hooks';

export async function readInfra(store) {
  const redis = { status: 'disconnected' };
  const postgres = { status: 'disconnected' };
  await Promise.all([
    (async () => {
      const client = store?.redis;
      if (client?.status !== 'ready') return;
      const start = performance.now();
      const [info, totalKeys] = await Promise.all([client.info(), client.dbsize()]);
      const stats = Object.fromEntries(info.split(/\r?\n/).map(line => line.split(':')));
      const hits = Number(stats.keyspace_hits);
      const reads = hits + Number(stats.keyspace_misses);
      Object.assign(redis, {
        status: 'healthy', totalKeys,
        latencyMs: +(performance.now() - start).toFixed(2),
        memoryUsedMb: +(stats.used_memory / 1048576).toFixed(2),
        memoryPeakMb: +(stats.used_memory_peak / 1048576).toFixed(2),
        hitRatioPct: reads ? +(100 * hits / reads).toFixed(1) : null,
        clients: Number(stats.connected_clients)
      });
    })().catch(() => { redis.status = 'unavailable'; }),
    (async () => {
      if (!store?.isPgConnected) return;
      const start = performance.now();
      await store.pgPool.query('SELECT 1');
      Object.assign(postgres, { status: 'healthy', connections: store.pgPool.totalCount,
        latencyMs: +(performance.now() - start).toFixed(2) });
    })().catch(() => { postgres.status = 'unavailable'; })
  ]);
  return { redis, postgres, system: { uptimeSeconds: Math.floor(process.uptime()),
    memoryUsageMb: Math.round(process.memoryUsage().rss / 1048576), nodeVersion: process.version } };
}
