// Run against a development preview. Only the archive byte source is substituted.
import http from 'node:http';
import { execFileSync } from 'node:child_process';
import { existsSync } from 'node:fs';
import { once } from 'node:events';
import assert from 'node:assert/strict';
import { chromium } from 'playwright-core';
import { collections } from '../server/collections/index.js';
import { zip } from './collection-fixture.mjs';

const base = 'https://127.0.0.1:' + (process.env.PORT || 5443);
const sample = execFileSync(
  process.env.FFMPEG_PATH || 'ffmpeg',
  [
    '-loglevel',
    'error',
    '-f',
    'lavfi',
    '-i',
    'testsrc2=size=360x240:rate=24',
    '-t',
    '40',
    '-c:v',
    'libx264',
    '-preset',
    'ultrafast',
    '-movflags',
    'frag_keyframe+empty_moov',
    '-f',
    'mp4',
    'pipe:1',
  ],
  { maxBuffer: 16 * 1024 * 1024 },
);
const archive = zip([
  ['readme.txt', 'Skip me'],
  ['Season 1/Show S01E10.mp4', sample],
  ['Season 1/Show S01E02.mp4', sample],
  ['Season 1/Show S01E02.en.srt', '1\n00:00:00,001 --> 00:00:30,000\nFixture caption\n'],
]);
const fixture = http.createServer((req, res) =>
  collections(req, res, req.url, {
    remote: async () => ({
      size: archive.length,
      magic: archive.subarray(0, 4),
      read: async (at, n) => archive.subarray(at, at + n),
    }),
  }),
);
const brave = '/Applications/Brave Browser.app/Contents/MacOS/Brave Browser';
const browser = await chromium.launch({
  executablePath: process.env.BROWSER_PATH || (existsSync(brave) ? brave : undefined),
  args: ['--autoplay-policy=no-user-gesture-required'],
});
try {
  fixture.listen(0, '127.0.0.1');
  await once(fixture, 'listening');
  const p = await browser.newPage({ ignoreHTTPSErrors: true, viewport: { width: 1360, height: 860 } });
  p.setDefaultTimeout(12000);
  const errors = [];
  p.on('pageerror', (e) => errors.push(e.message));
  await p.route('**/*', async (r) => {
    const u = new URL(r.request().url());
    if (u.origin !== base) return r.abort();
    if (!u.pathname.startsWith('/api/collections/')) return r.continue();
    const response = await r.fetch({ url: 'http://127.0.0.1:' + fixture.address().port + u.pathname });
    await r.fulfill({ response });
  });
  await p.goto(base, { waitUntil: 'domcontentloaded' });
  const input = p.getByPlaceholder('Stream URL, ZIP, torrent or magnet…');
  await input.waitFor();
  if (await p.getByTitle('Skip onboarding').isVisible()) await p.getByTitle('Skip onboarding').click();
  await input.fill('https://example.org/show.zip');
  await input.press('Enter');
  const rows = p.locator('.collection-rows button');
  await rows.first().waitFor();
  assert.equal(await rows.count(), 2);
  assert.match(await rows.first().innerText(), /E02/);
  await rows.first().click();
  const video = p.locator('video.main-video-element');
  const playing = () =>
    p.waitForFunction(() => document.querySelector('.main-video-element')?.currentTime > 0.25);
  await playing();
  await p.getByText('Fixture caption', { exact: true }).first().waitFor();
  await video.evaluate((v) => {
    v.currentTime = 12;
  });
  await p.waitForFunction(() => document.querySelector('.main-video-element')?.currentTime > 13);
  await p.reload({ waitUntil: 'domcontentloaded' });
  await p.waitForFunction(() => document.querySelector('.main-video-element')?.currentTime > 11);
  await p.mouse.move(118, 42);
  await p.getByTitle('Next file', { exact: true }).click();
  await p.waitForFunction(() => document.querySelector('.collection-controls')?.innerText.includes('2 / 2'));
  await playing();
  await p.mouse.move(186, 42);
  await p.getByTitle('Collection files').click();
  assert.equal(await rows.last().getAttribute('aria-current'), 'true');
  await p.keyboard.press('Escape');
  assert(await video.isVisible());
  await p.goto(base + '/embed?url=' + encodeURIComponent('https://example.org/show.zip'));
  await rows.last().click();
  await playing();
  assert.deepEqual(errors, []);
  console.log('ZIP picker, captions, seek, reload, next, Escape and embed passed');
} finally {
  await browser.close();
  fixture.close();
}
