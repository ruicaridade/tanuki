import { base, pagesQuery, type Turn } from './api'
import { periods } from './pricing'

export const readFeed = ([, item, filter = '', range]: string[]) => {
  const page = item === 'events' || item === 'usage' ? item : 'turns'
  const days = periods.find(({ value }) => value === range)?.value ?? (page === 'usage' ? '7' : '')
  const parameters = new URLSearchParams()
  if (filter) {
    parameters.set('bot_id', filter)
  }
  if (days && page !== 'events') {
    parameters.set('days', days)
  }
  return { page, filter, days, query: parameters.size ? '?' + parameters.toString() : '' }
}
export const turnsQuery = (query: string) => pagesQuery<Turn>('turns', base + '/turns' + query, 40, true)
