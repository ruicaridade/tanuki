import { Button, CardSkeleton, Notice, botPath, dateTime, request, type Bot } from '@tanuki/dashboard'
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { X } from 'lucide-react'
import type { Fact } from './api'

export const Facts = ({ bot }: { bot: Bot }) => {
  const client = useQueryClient()
  const path = '/plugins/memory' + botPath(bot) + '/facts'
  const queryKey = ['memory-facts', bot.name]
  const facts = useQuery({ queryKey, queryFn: () => request<Fact[]>(path) })
  const forget = useMutation({
    mutationFn: (id: string) => request<void>(path + '/' + id, 'DELETE'),
    onSettled: () => client.invalidateQueries({ queryKey }),
  })
  return (
    <section className="grid gap-3">
      <div>
        <h3 className="font-semibold">What {bot.display_name} knows about you</h3>
        <p className="mt-1 text-muted-foreground">
          Only you see this list. In public conversations, {bot.display_name} uses only what it learned
          in public.
        </p>
      </div>
      {facts.error && <Notice error={facts.error} />}
      {forget.error && <Notice error={forget.error} />}
      {facts.isPending && <CardSkeleton label="facts" count={1} />}
      {facts.data?.length === 0 && (
        <p className="text-muted-foreground">
          Nothing yet. Tell {bot.display_name} how you like to work.
        </p>
      )}
      {!!facts.data?.length && (
        <ul className="divide-y rounded-xl border bg-card">
          {facts.data.map((fact) => (
            <li key={fact.id} className="flex items-center gap-3 py-2 pr-2 pl-4">
              <span className="flex-1 wrap-anywhere">{fact.text}</span>
              <span className="text-xs text-muted-foreground">{dateTime(fact.learned_at)}</span>
              <Button
                size="icon"
                variant="ghost"
                aria-label={'Forget: ' + fact.text}
                title="Forget"
                disabled={forget.isPending}
                onClick={() => forget.mutate(fact.id)}
              >
                <X />
              </Button>
            </li>
          ))}
        </ul>
      )}
    </section>
  )
}
