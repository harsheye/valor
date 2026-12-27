// Rebuild the checked-in LAN player from the existing VALOR web checkout.
// node packaging/build-watch.mjs [path/to/valor-web]
import { createRequire } from 'node:module'
import { dirname, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'
import { writeFile } from 'node:fs/promises'
import { gzipSync } from 'node:zlib'
import { createHash } from 'node:crypto'

const repo = resolve(dirname(fileURLToPath(import.meta.url)), '..')
const root = resolve(process.argv[2] || resolve(repo, '../../valor'))
const requireWeb = createRequire(resolve(root, 'package.json'))
const { build } = await import(requireWeb.resolve('vite'))
const entry = resolve(root, 'src/valor-lan-entry.tsx')
const result = await build({
  root, configFile: false, envDir: false, publicDir: false,
  envPrefix: 'VALOR_LAN_PUBLIC_',
  plugins: [{
    name: 'valor-lan-entry',
    resolveId(id) { if (id === entry) return id },
    // This build plays the authorized media URL directly. No cloud title
    // lookups or remote WASM preloading for a file on the local network.
    transform(code, id) {
      if (id.endsWith('.css')) {
        return code.replace(/@import\s+(?:url\(\s*(?:"[^"]*"|'[^']*'|[^)]*)\s*\)|"[^"]*"|'[^']*')[^;]*;/g, (rule) =>
          /https?:/i.test(rule) ? '' : rule
        )
      }
      if (!id.endsWith('/components/RemoteServerPlayer.tsx')) return
      for (const start of ['const fetchAllBookmarks = async () => {', 'const preload = () => {']) {
        if (!code.includes(start)) throw Error('Review LAN player hooks after web update')
        code = code.replace(start, start + ' if (isShareUrl(video.url)) return;')
      }
      return code
    },
    load(id) {
      if (id !== entry) return
      return `
        import React from 'react'
        import { createRoot } from 'react-dom/client'
        import { EmbedPlayerPage } from './pages/EmbedPlayerPage'
        import { sharedSource } from './utils/valorShare'
        import './index.css'
        import './styles/mobile.css'
        const path = new URLSearchParams(location.hash.slice(1)).get('url')
        if (path?.startsWith('/') && !path.startsWith('//')) {
          const url = new URL(path, location.origin)
          if (url.origin === location.origin) {
            history.replaceState(null, '', '#' + new URLSearchParams({url: url.href}))
          }
        }
        const media = sharedSource()
        if (media && new URL(media).origin === location.origin) {
          createRoot(document.getElementById('root')).render(<EmbedPlayerPage />)
        }
      `
    },
  }],
  build: {
    write: false, cssCodeSplit: false, assetsInlineLimit: Infinity,
    rolldownOptions: { input: entry, output: { codeSplitting: false } },
  },
})
const chunks = result.output.filter(item => item.type === 'chunk')
if (chunks.length !== 1) throw Error('Expected a single player script')
const script = chunks[0].code.replaceAll('</script', '<\\/script')
const hash = createHash('sha256').update(script).digest('base64')
const css = result.output.find(item => item.fileName.endsWith('.css')).source
  .replace(/@import\s+(?:url\(\s*(?:"[^"]*"|'[^']*'|[^)]*)\s*\)|"[^"]*"|'[^']*')[^;]*;/g, (rule) =>
    /https?:/i.test(rule) ? '' : rule
  )
  .replaceAll('</style', '<\\/style')
if (/@import\b/i.test(css)) throw Error('Unexpected @import in bundled LAN player CSS')
const html = `<!doctype html><html lang="en"><head><meta charset="utf-8">
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; script-src 'sha256-${hash}'; style-src 'unsafe-inline'; img-src 'self' data: blob:; font-src data:; connect-src 'self'; media-src 'self' blob:; worker-src blob:">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>VALOR</title><style>${css}</style></head><body>
<div id="root"></div><script type="module">${script}</script></body></html>`
await writeFile(resolve(repo, 'crates/valor-player/assets/watch.html.gz'), gzipSync(html, { level: 9 }))
