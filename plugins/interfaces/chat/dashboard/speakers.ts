import type { Entry } from './readTimeline'

const tones = [
  'text-violet-700 dark:text-violet-300',
  'text-emerald-700 dark:text-emerald-300',
  'text-sky-700 dark:text-sky-300',
  'text-amber-800 dark:text-amber-300',
  'text-fuchsia-700 dark:text-fuchsia-300',
  'text-teal-700 dark:text-teal-300',
  'text-indigo-700 dark:text-indigo-300',
  'text-lime-800 dark:text-lime-300',
]

export const toneOf = (name: string) =>
  tones[
    Array.from(name).reduce((hash, letter) => (hash * 31 + letter.charCodeAt(0)) % 9973, 7) %
      tones.length
  ]

export const dayOf = (iso: string) =>
  new Date(iso).toLocaleDateString(undefined, { weekday: 'long', month: 'long', day: 'numeric' })

const speakerOf = (entry: Entry) => (entry.kind === 'person' ? entry.message.user_id : 'bot')

export const isContinued = (entry?: Entry, next?: Entry) =>
  !!entry &&
  !!next &&
  !next.fresh &&
  speakerOf(entry) === speakerOf(next) &&
  dayOf(entry.at) === dayOf(next.at)
