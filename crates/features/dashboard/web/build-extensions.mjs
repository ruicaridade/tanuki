import { build } from 'vite'
import { globSync } from 'node:fs'
import { dirname, resolve } from 'node:path'
import { extensionConfig } from './sdk/vite.mjs'

for (const entry of globSync([
  '../../*/dashboard/extension.tsx',
  '../../../../plugins/*/*/dashboard/extension.tsx',
])) {
  await build({
    ...extensionConfig(resolve(entry), resolve(dirname(entry), '../dist')),
    configFile: false,
    resolve: { dedupe: ['lucide-react'] },
  })
}
