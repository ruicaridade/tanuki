import { CardSkeleton, Notice, botPath, dateTime, defineExtension, request } from '@tanuki/dashboard'
import { useQuery } from '@tanstack/react-query'
import { createElement as element } from 'react'

const Notes = ({ bot }) => {
  const notes = useQuery({
    queryKey: ['notes', bot.name],
    queryFn: () => request('/plugins/notes' + botPath(bot) + '/notes'),
  })

  if (notes.error) return element(Notice, { error: notes.error })
  if (notes.isPending) return element(CardSkeleton, { label: 'notes', count: 1 })
  if (!notes.data.length) return element('p', { className: 'text-muted-foreground' }, 'Nothing yet.')

  return element(
    'ul',
    { className: 'divide-y rounded-xl border bg-card' },
    notes.data.map((note) =>
      element(
        'li',
        { key: note.id, className: 'flex items-center gap-3 px-4 py-2' },
        element('span', { className: 'flex-1' }, note.text),
        element('span', { className: 'text-xs text-muted-foreground' }, dateTime(note.created_at)),
      ),
    ),
  )
}

export default defineExtension({ botTab: { title: 'Notes', component: Notes } })
