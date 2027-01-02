importScripts("media.js");
const HOST_NAME = "io.valor.handoff";
const HEADER_TTL_MS = 5 * 60 * 1000;
const ALLOWLIST = new Set(["cookie", "referer", "origin", "user-agent"]);

const captured = new Map();
async function getLatestDownload() {
  const { latestDownloadId, latestChoice } = await chrome.storage.session.get(["latestDownloadId", "latestChoice"]);
  if (latestChoice) {
    if (Date.now() - latestChoice.at < HEADER_TTL_MS) return latestChoice.item;
    await chrome.storage.session.remove("latestChoice");
    return null;
  }
  if (!Number.isInteger(latestDownloadId)) return null;
  const [item] = await chrome.downloads.search({ id: latestDownloadId });
  return item;
}
let lastStatus = { state: "idle", text: "Waiting for a ZIP, audio or video download" };

function pruneCaptured() {
  const now = Date.now();
  for (const [key, entry] of captured.entries()) {
    if (now - entry.at > HEADER_TTL_MS) {
      captured.delete(key);
    }
  }
}

function normalizeHeaders(rawList) {
  const headers = {};
  for (const item of rawList || []) {
    const name = (item.name || "").toLowerCase();
    if (!ALLOWLIST.has(name) || !item.value) continue;
    if (name === "user-agent") {
      headers.user_agent = item.value;
    } else {
      headers[name] = item.value;
    }
  }
  return headers;
}

async function resolveCookieHeader(url, existing) {
  if (existing) return existing;
  try {
    const list = await chrome.cookies.getAll({ url });
    if (!list || list.length === 0) return undefined;
    return list.map((c) => `${c.name}=${c.value}`).join("; ");
  } catch {
    return undefined;
  }
}

function setStatus(state, text) {
  lastStatus = { state, text, at: Date.now() };
  const color = state === "ok" ? "#2e7d32" : state === "error" ? "#c62828" : "#546e7a";
  const badge = state === "ok" ? "OK" : state === "error" ? "!" : "";
  chrome.action.setBadgeBackgroundColor({ color });
  chrome.action.setBadgeText({ text: badge });
}

// Explicit choices can precede Chrome creating a download. Keep only the
// selected link and metadata in session storage, never captured headers.
async function choosePlayback(item) {
  const { url, filename, title, tmdbId, mediaType } = item;
  await chrome.storage.session.set({
    latestDownloadId: null,
    latestChoice: { at: Date.now(), item: { url, filename, title, tmdbId, mediaType } }
  });
  return sendToValor(item);
}

async function sendToValor(downloadItem) {
  const url = downloadItem.finalUrl || downloadItem.url;
  if (!isWebUrl(url) || !isWebUrl(downloadItem.url)) {
    setStatus("error", "Unsupported download origin");
    return { ok: false, error: "Unsupported download origin" };
  }
  pruneCaptured();
  const key = JSON.stringify([downloadItem.tabId, url]);
  const entry = captured.get(key);
  const headers = { ...(entry ? entry.headers : {}) };
  if (!headers.referer && isWebUrl(downloadItem.referrer)) {
    const source = new URL(downloadItem.referrer);
    if (source.origin === new URL(url).origin) headers.referer = source.href;
    else if (source.protocol === "https:" && new URL(url).protocol === "https:") headers.referer = source.origin + "/";
  }
  const cookie = await resolveCookieHeader(url, headers.cookie);
  if (cookie) {
    headers.cookie = cookie;
  }

  return new Promise((resolve) => {
    let expired = false;
    const timer = setTimeout(() => {
      expired = true;
      setStatus("error", "Valor did not respond");
      resolve({ ok: false, error: "Valor did not respond" });
    }, 5000);
    chrome.runtime.sendNativeMessage(
      HOST_NAME,
      { type: "open_remote", url, headers, filename: handoffFilename(url, downloadItem.filename), title: downloadItem.title, tmdb_id: downloadItem.tmdbId, media_type: downloadItem.mediaType },
      (response) => {
        clearTimeout(timer);
        const error = chrome.runtime.lastError;
        if (expired) return;
        if (error) {
          const msg = error.message || "Native host unavailable";
          setStatus("error", msg);
          resolve({ ok: false, error: msg });
          return;
        }
        if (response && response.ok) {
          captured.delete(key);
          setStatus("ok", "Sent stream to Valor");
          resolve({ ok: true });
        } else {
          const msg = (response && response.error) || "Valor rejected handoff";
          setStatus("error", msg);
          resolve({ ok: false, error: msg });
        }
      }
    );
  });
}

const sources = new Map();

chrome.webRequest.onBeforeSendHeaders.addListener(
  (details) => {
    if (details.tabId >= 0 && ["main_frame", "sub_frame", "other"].includes(details.type)) {
      const now = Date.now();
      for (const [url, source] of sources) {
        if (now - source.at > 60000) sources.delete(url);
      }
      if (sources.size >= 128) sources.delete(sources.keys().next().value);
      sources.set(details.url, { tabId: details.tabId, at: now, method: details.method, initiator: details.initiator });
    }
    if (details.type !== "media" && !isDriveDownload(details.url) && !isMediaCandidate({url: details.url})) return;
    pruneCaptured();
    captured.set(JSON.stringify([details.tabId, details.url]), {
      at: Date.now(),
      headers: normalizeHeaders(details.requestHeaders)
    });
  },
  { urls: ["http://*/*", "https://*/*"] },
  ["requestHeaders", "extraHeaders"]
);

async function offerDownload(item) {
  const url = item.finalUrl || item.url;
  const source = sources.get(url) || sources.get(item.url);
  sources.delete(url);
  sources.delete(item.url);
  let tabId = source && Date.now() - source.at < 60000 ? source.tabId : undefined;
  if (source && source.method !== "GET") return;
  const referrer = isWebUrl(item.referrer) ? item.referrer : source?.initiator;
  if (isWebUrl(referrer)) {
    const origin = new URL(referrer).origin;
    const tabs = (await chrome.tabs.query({})).filter(tab =>
      !tab.incognito && isWebUrl(tab.url) && new URL(tab.url).origin === origin);
    if (!tabs.some(tab => tab.id === tabId)) {
      const exact = tabs.filter(tab => tab.url === referrer);
      tabId = exact.length === 1 ? exact[0].id : tabs.length === 1 ? tabs[0].id : undefined;
    }
  }
  if (tabId === undefined) throw new Error("Missing source tab");
  const accepted = await chrome.tabs.sendMessage(tabId, {
    type: "show_choice", url, filename: handoffFilename(url, item.filename)
  }, { frameId: 0 });
  if (!accepted?.shown) throw new Error("Chooser unavailable");
  await chrome.downloads.cancel(item.id);
  console.debug("Valor intercepted browser download", item.id, tabId);
}

chrome.downloads.onDeterminingFilename.addListener((item, suggest) => {
  if (item.byExtensionId || item.incognito || item.paused || item.state !== "in_progress" ||
      (item.danger && item.danger !== "safe") || !isMediaCandidate(item)) {
    suggest();
    return;
  }
  chrome.storage.session.set({ latestDownloadId: item.id, latestChoice: null }).catch(() =>
    console.warn("Valor could not remember download", item.id));
  offerDownload(item).catch(error => {
    console.warn("Valor could not show chooser", item.id, error.name);
    setStatus("error", "Could not show Valor Handoff. Check browser downloads.");
  }).finally(suggest);
  return true;
});

chrome.runtime.onMessage.addListener((message, sender, respond) => {
  if (message?.type === "search_title" && isWebUrl(sender.url)) {
    chrome.runtime.sendNativeMessage(HOST_NAME, { type: "search_title",
      query: String(message.query).slice(0, 255), episode: Boolean(message.episode) }, result => {
      respond(result || { error: chrome.runtime.lastError?.message || "Search unavailable" });
    });
    return true;
  }
  if (message?.type === "choose") {
    if (!isWebUrl(sender.url) || !isWebUrl(message.url)) {
      respond({ ok: false, error: "Unsupported link" });
      return false;
    }
    const item = { url: message.url, filename: message.filename, title: message.title, tmdbId: message.tmdbId, mediaType: message.mediaType, referrer: sender.url, tabId: sender.tab?.id };
    let action;
    if (message.choice === "play") action = choosePlayback(item);
    else if (["cookies", "curlCookies"].includes(message.choice)) {
      const token = crypto.randomUUID();
      action = chrome.storage.session.set({ [token]: { url: item.url, choice: message.choice } })
        .then(() => chrome.windows.create({ url: chrome.runtime.getURL("export.html#" + token),
          type: "popup", width: 460, height: 390 }))
        .then(() => ({ ok: true }));
    } else if (message.choice === "download") {
      action = chrome.downloads.download({ url: item.url }).then(() => ({ ok: true }));
    } else return false;
    action.then(respond, error => respond({ ok: false, error: error.message }));
    return true;
  }
  if (message?.type === "get_status") {
    getLatestDownload().then(item => respond({ status: lastStatus, hasLatest: Boolean(item), latestHost: item ? new URL(item.finalUrl || item.url).hostname : "" }));
    return true;
  }
  if (message?.type === "send_latest") {
    getLatestDownload().then(item => item ? sendToValor(item) : { ok: false, error: "Download unavailable" })
      .then(respond, error => respond({ ok: false, error: error.message }));
    return true;
  }
  return false;
});

chrome.runtime.onInstalled.addListener(() => {
  chrome.contextMenus.create({ id: "valor-choice", title: "Open with Valor Handoff…",
    contexts: ["link", "video"], documentUrlPatterns: ["http://*/*", "https://*/*"] });
});
chrome.contextMenus.onClicked.addListener((info, tab) => {
  const url = info.linkUrl || info.srcUrl;
  if (info.menuItemId === "valor-choice" && tab?.id && isWebUrl(url)) {
    const linkText = (info.linkText || "").trim();
    const filename = MEDIA_EXT.test(linkText) ? linkText : undefined;
    chrome.tabs.sendMessage(tab.id, { type: "show_choice", url, filename }, {frameId: info.frameId ?? 0})
      .catch(error => setStatus("error", error.message));
  }
});
