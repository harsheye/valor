importScripts("media.js");
const HOST_NAME = "io.valor.handoff";
const HEADER_TTL_MS = 5 * 60 * 1000;
const ALLOWLIST = new Set(["cookie", "referer", "origin", "user-agent"]);

const captured = new Map();
let latestDownload = null;
let lastStatus = { state: "idle", text: "Waiting for a ZIP or video download" };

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
    chrome.runtime.sendNativeMessage(
      HOST_NAME,
      { type: "open_remote", url, headers },
      (response) => {
        if (chrome.runtime.lastError) {
          const msg = chrome.runtime.lastError.message || "Native host unavailable";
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

chrome.webRequest.onBeforeSendHeaders.addListener(
  (details) => {
    if (details.type !== "media" && !isMediaCandidate({url: details.url})) return;
    pruneCaptured();
    captured.set(JSON.stringify([details.tabId, details.url]), {
      at: Date.now(),
      headers: normalizeHeaders(details.requestHeaders)
    });
  },
  { urls: ["http://*/*", "https://*/*"] },
  ["requestHeaders", "extraHeaders"]
);

// Chrome has resolved Content-Disposition and the suggested filename at this point.
chrome.downloads.onDeterminingFilename.addListener((item, suggest) => {
  suggest();
  if (isMediaCandidate(item)) {
    latestDownload = item;
    setStatus("idle", "Browser download detected");
  }
});

chrome.runtime.onMessage.addListener((message, sender, respond) => {
  if (message?.type === "choose") {
    if (!isWebUrl(sender.url) || !isWebUrl(message.url)) {
      respond({ ok: false, error: "Unsupported link" });
      return false;
    }
    const item = { url: message.url, referrer: sender.url, tabId: sender.tab?.id };
    let action;
    if (message.choice === "play") action = sendToValor(item);
    else if (message.choice === "download") {
      action = chrome.downloads.download({ url: item.url }).then(() => ({ ok: true }));
    } else return false;
    action.then(respond, error => respond({ ok: false, error: error.message }));
    return true;
  }
  if (message?.type === "get_status") {
    respond({ status: lastStatus, hasLatest: Boolean(latestDownload) });
  }
  if (message?.type === "send_latest" && latestDownload) {
    sendToValor(latestDownload).then(respond);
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
    chrome.tabs.sendMessage(tab.id, { type: "show_choice", url }, {frameId: info.frameId ?? 0})
      .catch(error => setStatus("error", error.message));
  }
});
