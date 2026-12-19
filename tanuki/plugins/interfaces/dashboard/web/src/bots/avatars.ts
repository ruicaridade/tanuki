import { queryOptions } from '@tanstack/react-query'
import { base, label, request, type Avatar } from '../api'

export type Layer = { name: keyof Avatar; options: Record<string, string> }

export const avatarLayers = queryOptions({
  queryKey: ['avatar-layers'],
  queryFn: () => request<Layer[]>(base + '/portrait'),
  staleTime: Infinity,
})

export const firstAvatar: Avatar = {
  animal: 'tanuki',
  color: 'mint',
  eyes: 'open',
  mouth: 'cat',
  glasses: null,
  hat: 'leaf',
  extra: null,
}

export const groups = [
  { title: 'Animal', layers: ['animal'] },
  { title: 'Face', layers: ['eyes', 'mouth'] },
  { title: 'Hats', layers: ['hat'] },
  { title: 'Extras', layers: ['glasses', 'extra'] },
  { title: 'Color', layers: ['color'] },
] as const

export const partName = (part: string | null) => {
  if (!part) {
    return 'None'
  }
  switch (part) {
    case 'tophat':
      return 'Top hat'
    case 'bowtie':
      return 'Bow tie'
    case 'blep':
      return 'Tongue'
    case 'oh':
      return 'Surprised'
    default:
      return label(part)
  }
}

export const optional = (name: keyof Avatar) =>
  name === 'glasses' || name === 'mouth' || name === 'extra' || name === 'hat'

export const shuffleAvatar = (layers: Layer[]) => {
  const avatar = { ...firstAvatar }
  for (const { name, options } of layers) {
    const choices = Object.keys(options)
    const choice = choices[Math.floor(Math.random() * choices.length)]
    if (choice) {
      avatar[name] = choice
    }
  }
  if (Math.random() < 0.75) {
    avatar.glasses = null
  }
  if (Math.random() < 0.35) {
    avatar.hat = null
  }
  if (Math.random() < 0.45) {
    avatar.extra = null
  }
  return avatar
}
