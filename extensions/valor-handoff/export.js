(async () => {
  const token = location.hash.slice(1);
  const item = (await chrome.storage.session.get(token))[token];
  await chrome.storage.session.remove(token);
  if (!item || !isWebUrl(item.url)) return;
  document.querySelector("strong").textContent = new URL(item.url).origin;
  const button = document.querySelector("button");
  const status = document.querySelector("[role=status]");
  button.textContent = item.choice === "curlCookies" ? "Copy cURL with cookies" : "Copy link and Cookie header";
  button.disabled = false;
  button.onclick = async () => {
    try {
      const cookies = await chrome.cookies.getAll({ url: item.url });
      const header = cookies.map(c => c.name + "=" + c.value).join("; ");
      const value = item.choice === "curlCookies" ? curlCommand(item.url, header)
        : item.url + (header ? "\nCookie: " + header : "");
      await navigator.clipboard.writeText(value);
      status.textContent = header ? "Copied to clipboard." : "Copied. No cookies matched this URL.";
    } catch (error) { status.textContent = error.message; }
  };
})();
