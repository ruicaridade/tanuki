import {
  CardSkeleton,
  Notice,
  botPath,
  dateTime,
  defineExtension,
  request,
  type Bot,
} from '@tanuki/dashboard'
import { useQuery } from '@tanstack/react-query'

type Note = { id: string; text: string; created_at: string }

const Notes = ({ bot }: { bot: Bot }) => {
  const notes = useQuery({
    queryKey: ['notes', bot.name],
    queryFn: () => request<Note[]>('/plugins/notes' + botPath(bot) + '/notes'),
  })
  return (
    <section className="grid gap-3">
      <h3 className="font-semibold">What {bot.display_name} noted</h3>
      {notes.error && <Notice error={notes.error} />}
      {notes.isPending && <CardSkeleton label="notes" count={1} />}
      {notes.data?.length === 0 && <p className="text-muted-foreground">Nothing yet.</p>}
      {!!notes.data?.length && (
        <ul className="divide-y rounded-xl border bg-card">
          {notes.data.map((note) => (
            <li key={note.id} className="flex items-center gap-3 px-4 py-2">
              <span className="flex-1 wrap-anywhere">{note.text}</span>
              <span className="text-xs text-muted-foreground">{dateTime(note.created_at)}</span>
            </li>
          ))}
        </ul>
      )}
    </section>
  )
}

export default defineExtension({ botTab: { title: 'Notes', component: Notes } })
