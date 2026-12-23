export const shared = {
  '@tanuki/dashboard': 'index',
  react: 'react',
  'react/jsx-runtime': 'jsx',
  'react-dom': 'dom',
  '@tanstack/react-query': 'query',
}

export const extensionConfig = (entry, outDir) => ({
  build: {
    outDir,
    emptyOutDir: true,
    lib: { entry, formats: ['es'], cssFileName: 'styles', fileName: () => 'index.js' },
    rolldownOptions: {
      external: Object.keys(shared),
      output: { chunkFileNames: '[name]-[hash].js', assetFileNames: '[name]-[hash][extname]' },
    },
  },
  plugins: [
    {
      name: 'tanuki-extension',
      enforce: 'post',
      generateBundle(_, bundle) {
        const files = Object.keys(bundle).filter((name) => !name.endsWith('.map'))
        this.emitFile({
          type: 'asset',
          fileName: 'manifest.json',
          source: JSON.stringify({ sdk: 1, entry: 'index.js', files }),
        })
      },
    },
  ],
})
