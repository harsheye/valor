const autoToggle = document.getElementById("autoIntercept");
const sendButton = document.getElementById("sendLatest");
const statusEl = document.getElementById("status");

function renderStatus(status, latestHost) {
  statusEl.className = "status";
  if (status && status.state === "ok") statusEl.classList.add("ok");
  if (status && status.state === "error") statusEl.classList.add("error");
  const text = (status && status.text) || "Ready";
  statusEl.textContent = latestHost ? `${text} (${latestHost})` : text;
}

function refresh() {
  chrome.runtime.sendMessage({ type: "get_status" }, (res) => {
    if (!res) return;
    autoToggle.checked = Boolean(res.autoIntercept);
    sendButton.disabled = !res.hasLatest;
    renderStatus(res.status, res.latestHost);
  });
}

autoToggle.addEventListener("change", () => {
  chrome.runtime.sendMessage(
    { type: "set_auto", enabled: autoToggle.checked },
    () => refresh()
  );
});

sendButton.addEventListener("click", () => {
  sendButton.disabled = true;
  chrome.runtime.sendMessage({ type: "send_latest" }, (res) => {
    if (res && res.ok) {
      renderStatus({ state: "ok", text: "Sent stream to Valor" }, "");
    } else {
      renderStatus(
        { state: "error", text: (res && res.error) || "Handoff failed" },
        ""
      );
    }
    refresh();
  });
});

refresh();
