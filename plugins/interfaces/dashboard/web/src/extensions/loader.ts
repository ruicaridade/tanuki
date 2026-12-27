import type { DashboardExtension, Extension, Workspace } from '@tanuki/dashboard'

const loaded = new Map<string, DashboardExtension>()
const sdk = import.meta.glob('../sdk/*.ts')

export const safely = <T>(name: string, read: () => T, fallback: T): T => {
  try {
    return read()
  } catch (error) {
    console.error('Dashboard extension failed', name, error)
    return fallback
  }
}

const valid = (item: Extension) => {
  const prefix = '/plugins/dashboard/extensions/' + item.name + '/'
  const digest = item.entry.slice(prefix.length).split('/')[0]
  const folder = prefix + digest + '/'
  return (
    item.sdk === 1 &&
    /^[\w-]+$/.test(item.name) &&
    digest &&
    /^[a-f0-9]{64}$/.test(digest) &&
    item.entry.startsWith(folder) &&
    /^[\w-][\w.-]*\.js$/.test(item.entry.slice(folder.length)) &&
    item.styles.every(
      (style) => style.startsWith(folder) && /^[\w-][\w.-]*\.css$/.test(style.slice(folder.length)),
    )
  )
}

const load = async (item: Extension) => {
  if (loaded.has(item.entry)) {
    return
  }
  let timeout: number | undefined
  try {
    if (!valid(item)) {
      throw new Error('Invalid or incompatible dashboard bundle')
    }
    const module = await Promise.race([
      import(item.entry) as Promise<{ default: DashboardExtension }>,
      new Promise<never>((_, reject) => {
        timeout = window.setTimeout(() => reject(new Error('Extension timed out')), 5000)
      }),
    ])
    const extension = module.default
    if (
      !extension ||
      typeof extension !== 'object' ||
      (extension.pages &&
        (!Array.isArray(extension.pages) ||
          extension.pages.some(
            (page) =>
              !page.component ||
              !page.icon ||
              typeof page.key !== 'string' ||
              !/^[\w-]+$/.test(page.key) ||
              typeof page.title !== 'string',
          ))) ||
      (extension.channel && (!extension.channel.component || !extension.channel.icon))
    ) {
      throw new Error('Invalid dashboard extension')
    }
    loaded.set(item.entry, extension)
  } catch (error) {
    console.error('Could not load dashboard extension', item.name, error)
  } finally {
    clearTimeout(timeout)
  }
}

export const loadExtensions = async (workspace: Workspace) => {
  const wanted = (workspace.extensions ?? []).filter((item) => workspace.plugins.includes(item.name))
  if (wanted.length) {
    Object.values(sdk).forEach((module) => void module())
  }
  await Promise.all(wanted.map(load))
}

export const installed = (workspace: Workspace) =>
  (workspace.extensions ?? []).flatMap((item) => {
    const extension = loaded.get(item.entry)
    return extension ? [{ name: item.name, builtin: false, extension, styles: item.styles }] : []
  })
