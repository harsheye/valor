const HOST_NAME = "io.valor.handoff";
const HEADER_TTL_MS = 5 * 60 * 1000;
const VIDEO_EXT = /\.(mkv|mp4|mov|avi|webm|m4v|ts|m2ts|flv|wmv)(\?|$)/i;
const ALLOWLIST = new Set(["cookie", "referer", "origin", "user-agent"]);

const captured = new Map();
let latestDownload = null;
let lastStatus = { state: "idle", text: "Waiting for a video download" };

function pruneCaptured() {
  const now = Date.now();
  for (const [key, entry] of captured.entries()) {
    if (now - entry.at > HEADER_TTL_MS) {
      captured.delete(key);
    }
  }
}

function isGoFile(url) {
  try {
    const u = new URL(url);
    return u.protocol === "https:" && !u.port && !u.username && !u.password &&
      (u.hostname === "gofile.io" || u.hostname.endsWith(".gofile.io"));
  } catch {
    return false;
  }
}

function isMediaCandidate(url, mime, filename) {
  if (!isGoFile(url)) return false;
  if (mime && mime.toLowerCase().startsWith("video/")) return true;
  if (filename && VIDEO_EXT.test(filename)) return true;
  try {
    const parsed = new URL(url);
    return VIDEO_EXT.test(parsed.pathname);
  } catch {
    return false;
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

async function getSettings() {
  const stored = await chrome.storage.local.get({ autoIntercept: true });
  return { autoIntercept: Boolean(stored.autoIntercept) };
}

function setStatus(state, text) {
  lastStatus = { state, text, at: Date.now() };
  const color = state === "ok" ? "#2e7d32" : state === "error" ? "#c62828" : "#546e7a";
  const badge = state === "ok" ? "OK" : state === "error" ? "!" : "";
  chrome.action.setBadgeBackgroundColor({ color });
  chrome.action.setBadgeText({ text: badge });
}

async function sendToValor(downloadItem, cancelBrowserDownload) {
  const url = downloadItem.finalUrl || downloadItem.url;
  if (!isGoFile(url) || !isGoFile(downloadItem.url)) {
    setStatus("error", "Unsupported download origin");
    return { ok: false, error: "Unsupported download origin" };
  }
  pruneCaptured();
  const entry = captured.get(url);
  const headers = { ...(entry ? entry.headers : {}) };
  if (!headers.referer && downloadItem.referrer) {
    headers.referer = downloadItem.referrer;
  }
  const cookie = await resolveCookieHeader(url, headers.cookie);
  if (cookie) {
    headers.cookie = cookie;
  }

  return new Promise((resolve) => {
    chrome.runtime.sendNativeMessage(
      HOST_NAME,
      { type: "open_remote", url, headers },
      async (response) => {
        if (chrome.runtime.lastError) {
          const msg = chrome.runtime.lastError.message || "Native host unavailable";
          setStatus("error", msg);
          resolve({ ok: false, error: msg });
          return;
        }
        if (response && response.ok) {
          if (cancelBrowserDownload && typeof downloadItem.id === "number") {
            try {
              await chrome.downloads.cancel(downloadItem.id);
              await chrome.downloads.erase({ id: downloadItem.id });
            } catch {}
          }
          captured.delete(url);
          captured.delete(downloadItem.url);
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
    if (!details || !details.url) return;
    pruneCaptured();
    captured.set(details.url, {
      at: Date.now(),
      headers: normalizeHeaders(details.requestHeaders)
    });
  },
  { urls: ["https://gofile.io/*", "https://*.gofile.io/*"] },
  ["requestHeaders", "extraHeaders"]
);

chrome.downloads.onCreated.addListener(async (item) => {
  const url = item.finalUrl || item.url;
  if (!isGoFile(item.url) || !isMediaCandidate(url, item.mime, item.filename)) return;
  const download = {
    id: item.id,
    url: item.url,
    finalUrl: item.finalUrl,
    filename: item.filename,
    mime: item.mime,
    referrer: item.referrer
  };
  latestDownload = download;
  const { autoIntercept } = await getSettings();
  if (!autoIntercept) {
    setStatus("idle", "Video download detected (auto off)");
    return;
  }
  await sendToValor(download, true);
});

chrome.runtime.onMessage.addListener((message, _sender, sendResponse) => {
  if (!message || typeof message !== "object") return false;
  if (message.type === "get_status") {
    getSettings().then((settings) => {
      sendResponse({
        autoIntercept: settings.autoIntercept,
        status: lastStatus,
        hasLatest: Boolean(latestDownload),
        latestHost: (() => {
          if (!latestDownload) return "";
          try {
            return new URL(latestDownload.finalUrl || latestDownload.url).host;
          } catch {
            return "";
          }
        })()
      });
    });
    return true;
  }
  if (message.type === "set_auto") {
    chrome.storage.local.set({ autoIntercept: Boolean(message.enabled) }).then(() => {
      sendResponse({ ok: true });
    });
    return true;
  }
  if (message.type === "send_latest") {
    if (!latestDownload) {
      sendResponse({ ok: false, error: "No recent video download" });
      return false;
    }
    sendToValor(latestDownload, false).then(sendResponse);
    return true;
  }
  return false;
});
