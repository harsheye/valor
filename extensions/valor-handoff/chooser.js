(() => {
  let active = false;
  const waiting = [];

  function intercept(event) {
    if (!event.isTrusted || event.button > 1 || !chrome.runtime?.id || chrome.extension.inIncognitoContext) return;
    const link = event.composedPath().find(node =>
      node instanceof Element && node.matches("a[href], [data-download-url], [data-direct-link]")
    );
    if (!link) return;
    const raw = link.dataset.downloadUrl || link.dataset.directLink || link.getAttribute("href");
    if (!raw) return;
    let url;
    try { url = new URL(raw, document.baseURI); } catch { return; }
    if (!isWebUrl(url.href)) return;
    const text = link.textContent.trim();
    const filename = link.download || (MEDIA_EXT.test(text) ? text : undefined);
    if (!isDriveDownload(url.href) && !isMediaCandidate({ url: url.href, filename, mime: link.type })) return;
    event.preventDefault();
    event.stopImmediatePropagation();
    showChoice(url, filename);
  }

  chrome.runtime.onMessage.addListener((message, sender, respond) => {
    if (message?.type === "show_choice" && isWebUrl(message.url)) {
      respond({ shown: showChoice(new URL(message.url), message.filename) });
    }
  });

  function showChoice(url, filename) {
    if (active) {
      if (waiting.length >= 16) return false;
      waiting.push([url, filename]);
      return true;
    }
    const driveFallback = !filename && isDriveDownload(url.href)
      ? document.querySelector(".uc-name-size a, a[href^='/open?id=']")?.textContent.trim()
      : "";
    const host = document.createElement("div");
    const root = host.attachShadow({ mode: "closed" });
    root.innerHTML = `<style>
      dialog { box-sizing:border-box; width:min(430px,92vw); max-height:90vh; overflow:auto; padding:24px;
        background:linear-gradient(145deg,#202839,#11151e 60%); color:#f4f6fc; color-scheme:dark;
        font:14px/1.5 system-ui; border:1px solid #414d63; border-radius:20px; box-shadow:0 24px 80px #0008 }
      dialog::backdrop { background:#10142194; backdrop-filter:blur(3px) }
      header,footer { display:flex; align-items:center; gap:8px } header { color:#aed1ff; font-weight:650 }
      header button { margin-left:auto; padding:3px 10px } h2 { font-size:19px; margin:16px 0 2px; overflow-wrap:anywhere }
      p { color:#adb6c8; margin:0 0 18px; overflow-wrap:anywhere }
      button,summary { font:inherit; cursor:pointer } button { border:1px solid #414c60; background:#273041;
        border-radius:9px; padding:9px 13px; color:#f5f7fd } button:hover { filter:brightness(1.16) }
      footer { flex-wrap:wrap; margin-top:14px } footer button:first-child { background:#a8cbff; color:#10223b; border-color:#a8cbff; font-weight:700 }
      details { border-top:1px solid #384153; margin-top:18px; padding-top:12px } summary { color:#cfdbef }
      section,label { display:grid; gap:6px; margin-top:10px } section button { text-align:left }
      input,select { width:100%; box-sizing:border-box; padding:7px; font:inherit; color:inherit; background:#202839; border:1px solid #414c60; border-radius:6px }
      [role=status]:not(:empty) { display:block; margin-top:10px; color:#bddbff }
      </style><dialog aria-labelledby="heading"><header>Valor Handoff<button value="cancel" aria-label="Close">×</button></header>
      <h2 id="heading"></h2><p></p><label>Media filename<input id="filename" maxlength="255" placeholder="e.g. Show.S01E03.1080p.mkv"></label>
      <details><summary>Match on TMDB</summary><section><label>Title<input id="query" maxlength="255"></label><button value="search">Search TMDB</button>
      <select aria-label="TMDB match"><option value="">Use filename</option></select></section></details>
      <footer><button value="play">▶ Play in Valor</button><button value="download">Download in browser</button></footer>
      <details><summary>Copy and export</summary><section><button value="link">Copy download link</button>
      <button value="filename">Copy filename</button><button value="curl">Copy as cURL</button>
      <button value="cookies">Copy link with cookies…</button><button value="curlCookies">Copy as cURL with cookies…</button>
      </section></details><span role="status" aria-live="polite"></span></dialog>`;
    const dialog = root.querySelector("dialog");
    const name = handoffFilename(url.href, filename || driveFallback);
    const field = root.querySelector("#filename");
    const query = root.querySelector("#query");
    const matches = root.querySelector("select");
    const status = root.querySelector('[role="status"]');
    const reset = () => matches.replaceChildren(new Option("Use filename", ""));
    field.value = name;
    query.value = titleQuery(name);
    field.oninput = () => { query.value = titleQuery(field.value); reset(); };
    query.oninput = reset;
    matches.onchange = () => {
      status.textContent = matches.value ? "Matched: " + matches.selectedOptions[0].textContent : "";
    };
    root.querySelector("h2").textContent = name || "Open media";
    root.querySelector("p").textContent = url.hostname;
    const search = root.querySelector('[value="search"]');
    query.onkeydown = event => {
      if (event.key === "Enter") {
        event.preventDefault();
        search.click();
      }
    };
    search.onclick = async () => {
      const term = query.value.trim();
      if (!term) return;
      search.disabled = true;
      reset();
      try {
        const result = await chrome.runtime.sendMessage({ type: "search_title", query: term,
          episode: isEpisodeFilename(field.value) });
        if (query.value.trim() !== term) return;
        if (!result?.hits) throw new Error(result?.error || "Search failed");
        for (const hit of result.hits) {
          const kind = hit.media_type === "tv" ? "TV" : hit.media_type === "movie" ? "Movie" : "";
          const option = new Option([hit.title, hit.year, kind].filter(Boolean).join(" · "), hit.id);
          option.dataset.title = hit.title;
          if (hit.media_type) option.dataset.mediaType = hit.media_type;
          matches.add(option);
        }
        status.textContent = result.hits.length ? "Choose a TMDB match" : "No matches";
      } catch (error) { status.textContent = failureMessage(error); }
      finally { search.disabled = false; }
    };
    const buttons = [...root.querySelectorAll("button")].filter(button => button !== search);
    dialog.addEventListener("close", () => {
      active = false;
      host.remove();
      if (waiting.length) showChoice(...waiting.shift());
    });
    dialog.addEventListener("cancel", e => { if (buttons[0].disabled) e.preventDefault(); });
    for (const button of buttons) {
      button.onclick = async () => {
        if (button.value === "cancel") { dialog.close(); return; }
        buttons.forEach(b => { b.disabled = true; });
        try {
          const choice = button.value;
          if (["link", "filename", "curl"].includes(choice)) {
            const value = choice === "link" ? url.href : choice === "filename" ? (field.value.trim() || name) : curlCommand(url.href);
            const copy = event => {
              event.stopImmediatePropagation();
              event.clipboardData.setData("text/plain", value);
              event.preventDefault();
            };
            window.addEventListener("copy", copy, true);
            let copied;
            try { copied = document.execCommand("copy"); }
            finally { window.removeEventListener("copy", copy, true); }
            if (!copied) throw new Error("Browser blocked clipboard access");
            status.textContent = "Copied to clipboard";
            buttons.forEach(b => { b.disabled = false; });
            return;
          }
          const picked = matches.selectedOptions[0];
          const result = await chrome.runtime.sendMessage({
            type: "choose",
            choice: button.value,
            url: url.href,
            filename: field.value.trim() || undefined,
            tmdbId: Number(matches.value) || undefined,
            title: picked?.dataset.title,
            mediaType: picked?.dataset.mediaType || undefined
          });
          if (!result?.ok) throw new Error(result?.error || "Action failed");
          dialog.close();
        } catch (error) {
          status.textContent = failureMessage(error);
          buttons.forEach(b => { b.disabled = false; });
        }
      };
    }
    document.documentElement.append(host);
    dialog.showModal();
    active = true;
    return true;
  }
  function failureMessage(error) {
    return !chrome.runtime?.id || /context invalidated/i.test(error.message)
      ? "Valor Handoff was reloaded. Refresh this tab and try again." : error.message;
  }

  window.addEventListener("submit", event => {
    const form = event.target;
    if (!event.isTrusted || !chrome.runtime?.id || chrome.extension.inIncognitoContext ||
        !(form instanceof HTMLFormElement) || form.method !== "get") return;
    const url = new URL(form.action, document.baseURI);
    if (url.hostname !== "drive.usercontent.google.com" || url.pathname !== "/download") return;
    url.search = new URLSearchParams(new FormData(form, event.submitter)).toString();
    if (!isDriveDownload(url.href)) return;
    event.preventDefault();
    event.stopImmediatePropagation();
    showChoice(url);
  }, true);
  window.addEventListener("click", intercept, true);
  window.addEventListener("auxclick", intercept, true);
})();
