import { fileURLToPath } from 'node:url'
import { readFileSync, readdirSync, writeFileSync } from 'node:fs'
import { brotliCompressSync } from 'node:zlib'
import { defineConfig } from 'vite'
import react from '@vitejs/plugin-react'
import tailwindcss from '@tailwindcss/vite'

export default defineConfig({
  base: '/plugins/dashboard/',
  resolve: {
    dedupe: Object.keys(
      JSON.parse(readFileSync(new URL('./package.json', import.meta.url), 'utf8')).dependencies,
    ),
    alias: [
      { find: '@plugins', replacement: fileURLToPath(new URL('../../', import.meta.url)) },
      { find: '@', replacement: fileURLToPath(new URL('./src', import.meta.url)) },
    ],
  },
  plugins: [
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
    rolldownOptions: {
      output: {
        codeSplitting: {
          groups: [
            { name: 'react', test: /node_modules\/(?:react|react-dom|scheduler)\// },
            { name: 'query', test: /node_modules\/@tanstack\// },
          ],
        },
      },
    },
  },
  server: {
    fs: {
      allow: [
        fileURLToPath(new URL('.', import.meta.url)),
        ...readdirSync(new URL('../../', import.meta.url), { withFileTypes: true })
          .filter((entry) => entry.isDirectory())
          .map((entry) =>
            fileURLToPath(new URL('../../' + entry.name + '/dashboard/', import.meta.url)),
          ),
      ],
    },
    proxy: {
      '^/(bots|users|plugins/(?!dashboard/)|plugins/dashboard/(?!assets/|@|src/|node_modules/|$))':
        'http://127.0.0.1:7434',
    },
  },
})
