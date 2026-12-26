import { useEffect, useRef } from 'react'

type Titled = { key: string; title: string }

export const pageLetters = (pages: Titled[]) => {
  const letters = new Map<string, string>()
  for (const { key, title } of pages) {
    const letter = Array.from(title.toUpperCase()).find(
      (character) => /[A-Z]/.test(character) && ![...letters.values()].includes(character),
    )
    if (letter) {
      letters.set(key, letter)
    }
  }
  return letters
}

const occupied = (target: EventTarget | null) =>
  (target instanceof HTMLElement &&
    (target.isContentEditable ||
      !!target.closest('input, textarea, select, [role="textbox"], [role="combobox"]'))) ||
  !!document.querySelector('[role="dialog"], [role="menu"], [role="listbox"], [data-captures-typing]')

export const useShortcuts = (letters: Map<string, string>, open: (page: string) => void) => {
  const started = useRef(0)
  useEffect(() => {
    const handle = (event: KeyboardEvent) => {
      if (
        event.metaKey ||
        event.ctrlKey ||
        event.altKey ||
        event.isComposing ||
        occupied(event.target)
      ) {
        return
      }

      if (event.key === '/') {
        const search = document.querySelector<HTMLInputElement>('[data-page-search]')
        if (search) {
          event.preventDefault()
          search.focus()
        }
        return
      }

      const pressed = event.key.toUpperCase()
      const page = [...letters].find(([, letter]) => letter === pressed)?.[0]
      if (page && Date.now() - started.current < 1200) {
        started.current = 0
        event.preventDefault()
        open(page)
        return
      }
      started.current = pressed === 'G' ? Date.now() : 0
    }
    window.addEventListener('keydown', handle)
    return () => window.removeEventListener('keydown', handle)
  }, [letters, open])
}
