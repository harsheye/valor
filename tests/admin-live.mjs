import assert from 'node:assert/strict';
import { createHmac, randomUUID } from 'node:crypto';
import { mkdtempSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { globalEventBus as bus } from '../server/realtime/eventBus.js';
import { InboundWebhooksManager } from '../server/realtime/inboundWebhooks.js';
import { AnalyticsAndAdminManager } from '../server/realtime/playbackQuality.js';
import { AlertEngine } from '../server/realtime/alertEngine.js';
import { outboundWebhookManager } from '../server/realtime/outboundWebhooks.js';
import { readInfra } from '../server/realtime/infrastructure.js';

const dir = mkdtempSync(join(tmpdir(), 'valor-admin-'));
const root = process.cwd();
try {
  process.chdir(dir);
  const secret = randomUUID();
  const receiver = new InboundWebhooksManager({ defaultSecret: secret });
  const raw = JSON.stringify({ event_id: randomUUID(), event_type: 'uptime.probe' });
  const timestamp = String(Date.now());
  const headers = { 'x-valor-timestamp': timestamp,
    'x-valor-signature': createHmac('sha256', secret).update(timestamp + '.' + raw).digest('hex') };
  const frames = [];
  const sub = bus.addSubscriber({ id: 'test', res: { write: frame => frames.push(frame) } });
  assert.equal((await receiver.handleWebhookRequest(raw + ' ', headers)).status, 401);
  assert.equal((await receiver.handleWebhookRequest(raw, headers)).status, 200);
  assert.equal((await receiver.handleWebhookRequest(raw, headers)).body.idempotent, true);
  assert.equal(frames.length, 1);
  assert.match(frames[0], /^id: .+\ndata: .*"type":"uptime.probe"/);
  bus.removeSubscriber(sub);

  // Exercise subscription routing without delivering any network requests.
  const routed = [];
  outboundWebhookManager.queueDelivery = job => routed.push(job);
  outboundWebhookManager.endpoints.set('local',{ id:'local', enabled:true, events:['request.logged'] });
  bus.publish({type:'request.logged',data:{path:'/watch'}});
  bus.publish({type:'request.logged',data:{testOnly:true}});
  bus.publish({type:'visitor.seen',data:{}});
  assert.equal(routed.length,1);
  assert.equal(routed[0].endpointId,'local');
  outboundWebhookManager.endpoints.clear();
  const engine = new AlertEngine();
  engine.saveRule({ id: 'test', conditionType: 'error_rate', name: 'Errors', threshold: 10, operator: '>' });
  const reloaded = new AlertEngine();
  for (const statusCode of [500, 200, 200, 200, 200]) reloaded.recordMetric({ statusCode });
  reloaded.evaluateMetrics(Date.now());
  assert.ok(reloaded.getAlerts().some(a => a.ruleId === 'test'));
  reloaded.deleteRule('test');
  assert.equal(new AlertEngine().rules.has('test'), false);
  const admin = new AnalyticsAndAdminManager();
  admin.setMaintenanceMode({ enabled: true, message: 'Test' });
  admin.saveAnnouncement({ title: 'Changes' });
  admin.updateDataRetentionConfig({ rawLogsRetentionDays: 14 });
  admin.saveEmbedProviders([{ id: 'local' }]);
  admin.streamLimit=1;
  admin.saveSettings();
  const restored = new AnalyticsAndAdminManager();
  assert.equal(restored.streamLimit,1);
  const viewer={userId:'one',profileName:'Viewer'};
  const player={active:true,title:'Test'};
  restored.updateViewer('first',viewer,player,{});
  assert.equal(restored.updateViewer('second',viewer,player,{}).ended,true);
  restored.sendMessageToSession('first','Hello');
  assert.equal(restored.updateViewer('first',viewer,player,{}).message,'Hello');
  assert.equal(restored.updateViewer('first',viewer,player,{}),undefined);
  restored.terminateSession('first');
  assert.equal(restored.updateViewer('first',viewer,player,{}).ended,true);
  assert.equal(restored.getOpenSessions().length,0);
  assert.equal(restored.getMaintenanceConfig().message, 'Test');
  assert.equal(restored.getAnnouncements()[0].title, 'Changes');
  assert.equal(restored.getDataRetentionConfig().rawLogsRetentionDays, 14);
  assert.equal(restored.getEmbedProviders()[0].id, 'local');
  assert.equal((await readInfra({})).redis.status, 'disconnected');
  const { redis } = await readInfra({ redis: { status: 'ready', dbsize: async () => 0,
    info: async () => 'used_memory:1048576\r\nkeyspace_hits:0\r\nkeyspace_misses:3' } });
  assert.equal(redis.memoryUsedMb, 1);
  assert.equal(redis.hitRatioPct, 0);
  assert.equal(redis.totalKeys, 0);
  console.log('Admin live checks passed');
} catch (error) {
  console.error(error);
  process.exitCode = 1;
} finally {
  process.chdir(root);
  rmSync(dir, { recursive: true, force: true });
  // The server event bus owns long-running heartbeat and cleanup timers.
  process.exit(process.exitCode || 0);
}
