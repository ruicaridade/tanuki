import { fileURLToPath } from 'node:url'
import { readFileSync, readdirSync, writeFileSync } from 'node:fs'
import { brotliCompressSync } from 'node:zlib'
import { defineConfig } from 'vite'
import react from '@vitejs/plugin-react'
import tailwindcss from '@tailwindcss/vite'

import { shared } from './sdk/vite.mjs'

const sdkEntries = Object.fromEntries(
  Object.values(shared).map((name) => ['sdk-' + name, 'src/sdk/' + name + '.ts']),
)

const plugins = new URL('../../../', import.meta.url)
const pageFolders = readdirSync(plugins, { withFileTypes: true })
  .filter((category) => category.isDirectory())
  .flatMap((category) =>
    readdirSync(new URL(category.name, plugins)).map((name) =>
      fileURLToPath(new URL(category.name + '/' + name + '/dashboard/', plugins)),
    ),
  )

export default defineConfig({
  base: '/plugins/dashboard/',
  resolve: {
    dedupe: Object.keys(
      JSON.parse(readFileSync(new URL('./package.json', import.meta.url), 'utf8')).dependencies,
    ),
    alias: [
      { find: '@plugins', replacement: fileURLToPath(plugins) },
      { find: '@', replacement: fileURLToPath(new URL('./src', import.meta.url)) },
    ],
  },
  plugins: [
    {
      name: 'dashboard-imports',
      transformIndexHtml(html, { bundle }) {
        const imports = Object.fromEntries(
          Object.entries(shared).map(([specifier, name]) => {
            const entry = Object.values(bundle ?? {}).find(
              (file) => file.type === 'chunk' && file.isEntry && file.name === 'sdk-' + name,
            )
            if (bundle && !entry) {
              throw new Error('Missing SDK module ' + name)
            }
            return [specifier, '/plugins/dashboard/' + (entry?.fileName ?? 'src/sdk/' + name + '.ts')]
          }),
        )
        const app = Object.values(bundle ?? {}).find(
          (file) => file.type === 'chunk' && file.name === 'App',
        )
        const links = (app?.type === 'chunk' ? [app.fileName, ...app.imports] : [])
          .map((file) => '/plugins/dashboard/' + file)
          .filter((path) => !html.includes(path))
          .map((path) => '<link rel="modulepreload" crossorigin href="' + path + '">')
        const map = JSON.stringify({ imports })
        return html
          .replace(
            '<head>',
            '<head><script type="importmap" nonce="TANUKI_IMPORT_NONCE">' + map + '</script>',
          )
          .replace('</head>', links.join('') + '</head>')
      },
    },
    react(),
    tailwindcss(),
    {
      name: 'compress-static-assets',
      apply: 'build',
      writeBundle() {
        const folder = new URL('../dist/assets/', import.meta.url)
        for (const name of readdirSync(folder)) {
          if (!/\.(js|css|svg)$/.test(name)) {
            continue
          }
          const content = readFileSync(new URL(name, folder))
          if (content.length > 1024) {
            writeFileSync(new URL(name + '.br', folder), brotliCompressSync(content))
          }
        }
      },
    },
  ],
  build: {
    outDir: '../dist',
    emptyOutDir: true,
    license: true,
    modulePreload: { polyfill: false },
    rolldownOptions: {
      input: { main: 'index.html', ...sdkEntries },
      preserveEntrySignatures: 'strict',
      output: {
        chunkFileNames: ({ name }) => 'assets/' + name.split('~')[0] + '-[hash].js',
        codeSplitting: {
          groups: [
            { name: 'react', test: /node_modules\/(?:react|react-dom)\/(?!.*client)/ },
            { name: 'react-dom', test: /node_modules\/(?:react-dom|scheduler)\// },
            { name: 'query', test: /node_modules\/@tanstack\// },
            { name: 'main', tags: ['$initial'] },
            { name: 'shared', minShareCount: 2, entriesAware: true, entriesAwareMergeThreshold: 0 },
          ],
        },
      },
    },
  },
  server: {
    fs: {
      allow: [fileURLToPath(new URL('.', import.meta.url)), ...pageFolders],
    },
    proxy: {
      '^/(bots|users|teams|team-threads|plugins/(?!dashboard/)|plugins/dashboard/(?!assets/|@|src/|sdk/|node_modules/|$))':
        'http://127.0.0.1:7434',
    },
  },
})
