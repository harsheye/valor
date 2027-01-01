const MEDIA_EXT = /\.(zip|m3u8|mpd|mkv|mp4|avi|mov|wmv|flv|webm|m4v|ts|m2ts|vob|mpg|mpeg|iso|3gp|3g2|ogv|mxf|m2v|asf|divx|f4v|rmvb|mts|mpe|mpv|mp3|flac|wav|aac|m4a|ogg|oga|opus|aiff?|alac|wma|mka|ac3|dts)$/i;
const MEDIA_MIMES = new Set(["application/vnd.apple.mpegurl", "application/x-mpegurl", "application/dash+xml", "application/zip", "application/x-zip", "application/x-zip-compressed"]);

function isWebUrl(url) {
  try {
    const u = new URL(url);
    return ["http:", "https:"].includes(u.protocol) && !u.username && !u.password;
  } catch {
    return false;
  }
}

function isDriveDownload(url) {
  if (!isWebUrl(url)) return false;
  const parsed = new URL(url);
  return parsed.protocol === "https:" && Boolean(parsed.searchParams.get("id")) &&
    ((parsed.hostname === "drive.usercontent.google.com" && parsed.pathname === "/download") ||
     (parsed.hostname === "drive.google.com" && parsed.pathname === "/uc" &&
      parsed.searchParams.get("export") === "download"));
}

function isMediaCandidate(item) {
  const url = item.finalUrl || item.url;
  if (!isWebUrl(item.url) || !isWebUrl(url)) return false;
  const mime = (item.mime || "").split(";")[0].trim().toLowerCase();
  if (mime.startsWith("video/") || mime.startsWith("audio/") || MEDIA_MIMES.has(mime) || MEDIA_EXT.test(item.filename || "")) {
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

function curlCommand(url, cookie) {
  const quote = value => "'" + value.replaceAll("'", "'\\''") + "'";
  const credentials = cookie ? " --cookie " + quote(cookie) : "";
  return "curl --fail --globoff" + credentials + " --output download -- " + quote(url);
}

function handoffFilename(url, supplied) {
  const clean = value => (value || "").split(/[\\/]/).pop().trim().slice(0, 255);
  const direct = clean(supplied);
  if (direct) return direct;
  const parsed = new URL(url);
  const disposition = parsed.searchParams.get("response-content-disposition") || "";
  const dispMatch = disposition.match(/filename\*=(?:utf-8''|[^']*'')([^;]+)|filename="?([^";]+)"?/i);
  let fromDisp = "";
  if (dispMatch) {
    try { fromDisp = decodeURIComponent(dispMatch[1] || dispMatch[2] || ""); }
    catch { fromDisp = dispMatch[1] || dispMatch[2] || ""; }
  }
  const fromParam = ["filename", "file", "name", "title"].map(key => parsed.searchParams.get(key)).find(Boolean) || fromDisp;
  if (clean(fromParam)) return clean(fromParam);
  let leaf = parsed.pathname.split("/").pop();
  try { leaf = decodeURIComponent(leaf); } catch {}
  if (isDriveDownload(url) && /^(?:download|uc)$/i.test(leaf || "")) return "";
  return clean(leaf);
}

function isEpisodeFilename(filename) {
  return /(?:s\d{1,2}e\d{1,3}|\d{1,2}x\d{1,3})/i.test(filename || "");
}

function titleQuery(filename) {
  return (filename || "").replace(MEDIA_EXT, "").replace(/[._]+/g, " ")
    .replace(/\s+(?:[\(\[]?(?:19|20)\d{2}\b|s\d{1,2}e\d{1,3}|\d{1,2}x\d{1,3}|\d{3,4}p\b|4k\b|web[- ]?(?:dl|rip)\b|bluray\b|hdrip\b|remux\b|x26[45]\b|hevc\b|hdr\b).*/i, "")
    .replace(/[\s\-\[\(]+$/, "").trim();
}
