(async () => {
  const base = 'https://api.github.com/repos/harsheye/valor';
  async function get(url) {
    const res = await fetch(url);
    if (!res.ok) throw Error();
    return res.json();
  }
  try {
    const repo = await get(base);
    for (const element of document.querySelectorAll('[data-metric]')) {
      element.textContent = repo[element.dataset.metric].toLocaleString();
    }
    const commit = await get(base + '/commits/rust');
    const link = document.querySelector('[data-commit]');
    link.textContent = 'Rust · ' + commit.sha.slice(0,7) + ' · ' + commit.commit.message.split('\n')[0];
    link.href = commit.html_url;
  } catch { /* Keep the published snapshot when GitHub is unavailable. */ }
})();
