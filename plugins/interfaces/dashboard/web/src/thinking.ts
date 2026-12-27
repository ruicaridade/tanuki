export const usual = '_default'
const names: Record<string, string> = { xhigh: 'Extra high' }
export const levelName = (level: string) =>
  names[level] ?? level.replaceAll(/[_-]/g, ' ').replace(/^./, (letter) => letter.toUpperCase())
export const usualName = (level: string | null | undefined) =>
  level ? 'Default (' + levelName(level).toLowerCase() + ')' : 'Default'
