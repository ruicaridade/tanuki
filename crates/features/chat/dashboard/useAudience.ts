import { useState } from 'react'
import type { Audience } from './threads'

export const useAudience = (userId: string, room?: string) => {
  const key = ['tanuki-private', userId, room].join('/')
  const [chosen, setChosen] = useState<Record<string, Audience>>({})
  const saved = () => (localStorage.getItem(key) ? 'private' : 'shared')
  const audience: Audience = chosen[key] ?? saved()
  const setPrivate = (on: boolean) => {
    if (on) {
      localStorage.setItem(key, 'on')
    } else {
      localStorage.removeItem(key)
    }
    setChosen((current) => ({ ...current, [key]: on ? 'private' : 'shared' }))
  }
  return [audience, setPrivate] as const
}
