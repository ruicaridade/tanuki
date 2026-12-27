import { createElement, use, type ComponentType } from 'react'

export const lazyPage = <Props extends object>(load: () => Promise<ComponentType<Props>>) => {
  let page: Promise<ComponentType<Props>> | undefined
  let loaded: ComponentType<Props> | undefined
  let failed = false
  const preload = () => {
    if (!page || failed) {
      failed = false
      page = load()
      page.then(
        (component) => {
          loaded = component
        },
        () => {
          failed = true
        },
      )
    }
    return page
  }
  const LazyPage = (props: Props) => createElement(loaded ?? use(page ?? preload()), props)
  return { component: LazyPage, preload }
}
