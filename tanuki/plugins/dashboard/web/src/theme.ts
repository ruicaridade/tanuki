export const palettes = ['Iris', 'Ember', 'Cobalt', 'Graphite'] as const
export const modes = ['Light', 'Dark', 'System'] as const

const system = matchMedia('(prefers-color-scheme: dark)')
const read = <T extends string>(key: string, options: readonly T[], fallback: T) =>
  options.find((option) => option.toLowerCase() === localStorage.getItem(key)) ?? fallback
export const getAppearance = () => ({
  mode: read('tanuki-theme', modes, 'System'),
  palette: read('tanuki-palette', palettes, 'Ember'),
})

const apply = () => {
  const { mode, palette } = getAppearance()
  const root = document.documentElement
  root.classList.toggle('dark', mode === 'Dark' || (mode === 'System' && system.matches))
  root.dataset.palette = palette.toLowerCase()
  document
    .querySelector('meta[name="theme-color"]')
    ?.setAttribute('content', getComputedStyle(root).getPropertyValue('--background').trim())
}
export const setAppearance = (key: 'tanuki-theme' | 'tanuki-palette', value: string) => {
  localStorage.setItem(key, value.toLowerCase())
  apply()
}

apply()
system.addEventListener('change', apply)
window.addEventListener('storage', apply)
