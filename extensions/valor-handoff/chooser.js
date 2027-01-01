(() => {
  let active = false;

  function intercept(event) {
    if (!event.isTrusted || event.button > 1) return;
    const link = event.composedPath().find(node =>
      node instanceof Element && node.matches("a[href], [data-download-url], [data-direct-link]")
    );
    if (!link) return;
    const raw = link.dataset.downloadUrl || link.dataset.directLink || link.getAttribute("href");
    if (!raw) return;
    let url;
    try { url = new URL(raw, document.baseURI); } catch { return; }
    if (!isWebUrl(url.href)) return;
    const item = { url: url.href, mime: link.type, filename: link.download || link.textContent.trim() };
    const goFile = url.hostname === "gofile.io" || url.hostname.endsWith(".gofile.io");
    const markedDownload = link.hasAttribute("download") || link.dataset.downloadUrl ||
      link.dataset.directLink || (goFile && url.pathname.startsWith("/download/"));
    const name = link.download || url.pathname.split("/").pop();
    const unknownFormat = !/\.[a-z0-9]{1,8}$/i.test(name);
    if (!isMediaCandidate(item) && !(markedDownload && unknownFormat)) return;
    event.preventDefault();
    event.stopImmediatePropagation();
    showChoice(url, link.download);
  }

  chrome.runtime.onMessage.addListener(message => {
    if (message?.type === "show_choice" && isWebUrl(message.url)) showChoice(new URL(message.url));
  });

  function showChoice(url, filename) {
    if (active) return;
    active = true;

    const host = document.createElement("div");
    const root = host.attachShadow({ mode: "closed" });
    root.innerHTML = `<style>
      dialog { color-scheme: light dark; font: 15px system-ui; padding: 22px; max-width: min(28rem,80vw); border: 1px solid GrayText; border-radius: 12px }
      dialog::backdrop { background: rgb(0 0 0 / 55%) }
      h2 { font-size: 18px; margin: 0 0 10px } p { overflow-wrap: anywhere }
      footer { display: flex; gap: 8px; flex-wrap: wrap } button { padding: 7px 10px; cursor: pointer }
      </style><dialog aria-labelledby="heading"><h2 id="heading">Open this file</h2>
      <p></p><footer><button value="play">Play in Valor</button><button value="download">Download in browser</button>
      <button value="cancel">Cancel</button></footer><span role="status"></span></dialog>`;
    const dialog = root.querySelector("dialog");
    root.querySelector("p").textContent = filename || url.pathname.split("/").pop() || url.hostname;
    const buttons = [...root.querySelectorAll("button")];
    dialog.addEventListener("close", () => { active = false; host.remove(); });
    dialog.addEventListener("cancel", e => { if (buttons[0].disabled) e.preventDefault(); });
    for (const button of buttons) {
      button.onclick = async () => {
        if (button.value === "cancel") { dialog.close(); return; }
        buttons.forEach(b => { b.disabled = true; });
        try {
          const result = await chrome.runtime.sendMessage({ type: "choose", choice: button.value, url: url.href });
          if (!result?.ok) throw new Error(result?.error || "Action failed");
          dialog.close();
        } catch (error) {
          root.querySelector('[role="status"]').textContent = error.message;
          buttons.forEach(b => { b.disabled = false; });
        }
      };
    }
    document.documentElement.append(host);
    dialog.showModal();
  }
  window.addEventListener("click", intercept, true);
  window.addEventListener("auxclick", intercept, true);
})();
