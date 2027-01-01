const MEDIA_EXT = /\.(zip|m3u8|mpd|mkv|mp4|avi|mov|wmv|flv|webm|m4v|ts|m2ts|vob|mpg|mpeg|iso|3gp|3g2|ogv|mxf|m2v|asf|divx|f4v|rmvb|mts|mpe|mpv)$/i;
const MEDIA_MIMES = new Set(["application/vnd.apple.mpegurl", "application/x-mpegurl", "application/dash+xml", "application/zip", "application/x-zip", "application/x-zip-compressed"]);

function isWebUrl(url) {
  try {
    const u = new URL(url);
    return ["http:", "https:"].includes(u.protocol) && !u.username && !u.password;
  } catch {
    return false;
  }
}

function isMediaCandidate(item) {
  const url = item.finalUrl || item.url;
  if (!isWebUrl(item.url) || !isWebUrl(url)) return false;
  const mime = (item.mime || "").split(";")[0].trim().toLowerCase();
  if (mime.startsWith("video/") || MEDIA_MIMES.has(mime) || MEDIA_EXT.test(item.filename || "")) {
    return true;
  }
  return [url, item.url].some((value) => {
    const parsed = new URL(value);
    const name = parsed.pathname.split("/").pop();
    if (MEDIA_EXT.test(name)) return true;
    try {
      if (MEDIA_EXT.test(decodeURIComponent(name))) return true;
    } catch {}
    return ["filename", "file", "name"].some((key) => MEDIA_EXT.test(parsed.searchParams.get(key) || ""));
  });
}
