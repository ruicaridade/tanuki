import { readFileSync, readdirSync, writeFileSync } from 'node:fs'
import { brotliCompressSync } from 'node:zlib'
import { defineConfig } from 'vite'
import react from '@vitejs/plugin-react'
import tailwindcss from '@tailwindcss/vite'

export default defineConfig({
  base: '/plugins/dashboard/',
  resolve: {
    alias: [
      { find: 'react-dom/client', replacement: 'preact/compat/client' },
      { find: /^react-dom$/, replacement: 'preact/compat' },
      { find: 'react/jsx-dev-runtime', replacement: 'preact/jsx-dev-runtime' },
      { find: /^react$/, replacement: 'preact/compat' },
      { find: /^react\/jsx-runtime$/, replacement: 'preact/jsx-runtime' },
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
            { name: 'preact', test: /node_modules\/preact\// },
            { name: 'query', test: /node_modules\/@tanstack\// },
          ],
        },
      },
    },
  },
  server: {
    proxy: {
      '^/(bots|users|plugins/(?!dashboard/)|plugins/dashboard/(workspace|threads|notifications|turns|events|workflows|portrait|bots))':
        'http://127.0.0.1:7434',
    },
  },
})
