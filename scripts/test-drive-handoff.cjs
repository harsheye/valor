const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const vm = require("node:vm");
const test = require("node:test");

test("Drive chooser and toolbar use the latest exact URL and preserve captured request metadata", async () => {
  const stored = { latestDownloadId: 12 };
  const calls = [];
  let receive, capture;
  const event = { addListener() {} };
  const chrome = {
    runtime: {
      onMessage: { addListener(fn) { receive = fn; } }, onInstalled: event,
      sendNativeMessage(host, payload, done) { calls.push(payload); done({ok: true}); }
    },
    storage: { session: {
      async get() { return stored; },
      async set(data) { Object.assign(stored, data); },
      async remove(key) { delete stored[key]; }
    }},
    downloads: { onDeterminingFilename: event, async search() { return [{url:"https://example.org/old.mp4"}]; } },
    webRequest: { onBeforeSendHeaders: { addListener(fn) { capture = fn; } } },
    contextMenus: { onClicked: event },
    action: { setBadgeBackgroundColor(){}, setBadgeText(){} }
  };
  chrome.cookies = { async getAll() { return []; } };
  const context = vm.createContext({chrome, URL, console, setTimeout, clearTimeout, importScripts: load});
  function load(file) {
    vm.runInContext(fs.readFileSync(path.join(__dirname, "../extensions/valor-handoff", file), "utf8"), context);
  }
  load("background.js");
  const tab = {url:"https://drive.usercontent.google.com/download?id=sample", tab:{id:1}};
  const send = msg => new Promise(resolve => receive(msg, tab, resolve));
  for (let i=1; i<=3; i++) {
    const url = tab.url + "&uuid=" + i + "&at=example%3A" + i;
    capture({type:"other", method:"GET", tabId:1, url, requestHeaders:[{name:"Referer",value:tab.url}]});
    assert.ok((await send({type:"choose", choice:"play",url,filename:"sample.mkv"})).ok);
    assert.equal(calls.length, i);
    assert.equal(calls.at(-1).url,url);
    assert.equal(calls.at(-1).headers.referer, tab.url);
    assert.equal(stored.latestChoice.item.headers, undefined);
  }
  await send({type:"send_latest"});
  assert.equal(calls[3].url,calls[2].url);
  assert.equal(stored.latestChoice.item.referrer, undefined);
  stored.latestChoice.at = 0;
  assert.equal((await send({type:"send_latest"})).ok,false);
  assert.equal(calls.length,4);
  assert.equal((await send({type:"get_status"})).hasLatest,false);
});
