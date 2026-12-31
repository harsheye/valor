// Optional loopback test driven by vlc_remote_https. Node 22+ and Chromium.
import { spawn } from 'node:child_process';
import { readFileSync } from 'node:fs';
import { once } from 'node:events';
import assert from 'node:assert/strict';

const host = process.argv[2];
assert.match(host, /^127\.0\.0\.1:\d+$/);
const token = readFileSync(0, 'utf8').trim();
const browser = spawn(process.env.CHROMIUM, [
  '--headless', '--disable-background-networking', '--no-first-run',
  '--ignore-certificate-errors', '--remote-debugging-pipe', 'about:blank',
], { stdio: ['ignore', 'ignore', 'ignore', 'pipe', 'pipe'] });
const deadline = setTimeout(() => browser.kill('SIGKILL'), 20000);
let seq = 0, buffer = '';
const pending = new Map();
browser.stdio[4].setEncoding('utf8').on('data', chunk => {
  buffer += chunk;
  while (buffer.includes('\0')) {
    const end = buffer.indexOf('\0');
    const message = JSON.parse(buffer.slice(0, end));
    buffer = buffer.slice(end + 1);
    pending.get(message.id)?.(message);
    pending.delete(message.id);
  }
});
function call(method, params = {}, sessionId) {
  return new Promise((resolve, reject) => {
    const id = ++seq;
    pending.set(id, msg => msg.error ? reject(Error(method)) : resolve(msg.result));
    browser.stdio[3].write(JSON.stringify({method, params, id, sessionId}) + '\0');
  });
}
try {
  const {targetId} = await call('Target.createTarget', {url:'about:blank'});
  const {sessionId} = await call('Target.attachToTarget', {targetId, flatten:true});
  const run = (method, params) => call(method, params, sessionId);
  await run('Emulation.setDeviceMetricsOverride', {width:375,height:720,mobile:true,deviceScaleFactor:1});
  await run('Page.navigate', {url:'https://' + host + '/'});
  const evaluate = async expression => {
    const result = await run('Runtime.evaluate', {expression, awaitPromise:true, returnByValue:true});
    assert.ok(!result.exceptionDetails, 'Remote page script failed');
    return result.result.value;
  };
  while (!await evaluate('!!document.querySelector("#code")')) {
    await new Promise(resolve => setTimeout(resolve, 40));
  }
  assert.equal(await evaluate('document.documentElement.scrollWidth <= innerWidth'), true);
  async function click(selector, code = '') {
    await evaluate('document.querySelector("#code").value=' + JSON.stringify(code) +
      ';document.querySelector(' + JSON.stringify(selector) + ').click()');
    while (await evaluate('!!document.querySelector("button:disabled")')) {
      await new Promise(resolve => setTimeout(resolve, 40));
    }
    return evaluate('document.querySelector("#message").textContent');
  }
  assert.match(await click('form button', '0'.repeat(32)), /rejected/);
  assert.match(await click('form button', token), /Connected/);
  for (const action of ['toggle', 'previous', 'next']) {
    assert.equal(await click('[data-action=' + action + ']'), 'Command sent.');
  }
  assert.equal(await click('#disconnect'), 'Disconnected.');
  assert.equal(await evaluate('document.querySelector("#controls").hidden && !localStorage.length && !sessionStorage.length'), true);
  console.log('Chromium 375px: rejected bad token, paired, sent three commands, disconnected.');
} finally {
  const closed = once(browser, 'exit');
  browser.kill();
  await closed;
  clearTimeout(deadline);
}
