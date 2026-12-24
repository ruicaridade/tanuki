import { useState } from 'react'
import { useMutation, useQuery } from '@tanstack/react-query'
import { Button } from '@/components/ui/button'
import { Checkbox } from '@/components/ui/checkbox'
import { Input } from '@/components/ui/input'
import { Label } from '@/components/ui/label'
import { botPath, client, request, type Bot } from '../api'
import { ListSkeleton } from '../ui/Loading'
import { Notice } from '../ui/Notice'

type Expert = { name: string; display_name: string; description: string; chosen: boolean }

const searchable = 8

const Form = ({
  experts,
  pending,
  save,
}: {
  experts: Expert[]
  pending: boolean
  save: (bots: string[]) => void
}) => {
  const saved = experts.filter((expert) => expert.chosen).map((expert) => expert.name)
  const [chosen, setChosen] = useState(saved)
  const [search, setSearch] = useState('')
  const changed = chosen.length !== saved.length || chosen.some((name) => !saved.includes(name))
  const term = search.trim().toLowerCase()
  const shown = experts.filter((expert) =>
    (expert.display_name + ' ' + expert.name).toLowerCase().includes(term),
  )
  return (
    <form
      className="grid gap-4"
      onSubmit={(event) => {
        event.preventDefault()
        save(chosen)
      }}
    >
      {experts.length > searchable && (
        <Input
          aria-label="Filter bots"
          placeholder="Search bots"
          value={search}
          onChange={(event) => setSearch(event.target.value)}
        />
      )}
      <div className="grid max-h-80 gap-1 overflow-auto">
        {shown.map((expert) => (
          <Label key={expert.name} className="flex items-start gap-3 rounded-lg p-2 hover:bg-accent">
            <Checkbox
              checked={chosen.includes(expert.name)}
              onCheckedChange={(checked) =>
                setChosen(
                  checked === true
                    ? [...chosen, expert.name]
                    : chosen.filter((name) => name !== expert.name),
                )
              }
            />
            <span className="grid min-w-0 gap-1">
              {expert.display_name}
              <span className="font-normal leading-relaxed wrap-anywhere text-muted-foreground">
                {expert.description}
              </span>
            </span>
          </Label>
        ))}
        {!shown.length && <p className="text-sm text-muted-foreground">No matching bots.</p>}
      </div>
      <Button className="justify-self-start" disabled={pending || !changed}>
        Save bots
      </Button>
    </form>
  )
}

export const Experts = ({ bot }: { bot: Bot }) => {
  const url = botPath(bot) + '/experts'
  const queryKey = ['experts', bot.id]
  const experts = useQuery({ queryKey, queryFn: () => request<Expert[]>(url) })
  const update = useMutation({
    mutationFn: (bots: string[]) => request<Expert[]>(url, 'PUT', { bots }),
    onSuccess: (saved) => client.setQueryData(queryKey, saved),
  })
  return (
    <section className="grid gap-4 rounded-xl border bg-card p-4">
      <div>
        <h3 className="font-semibold">Bots it can hand work to</h3>
        <p className="mt-1 text-sm leading-relaxed text-muted-foreground">
          {bot.display_name} can give these bots tasks and answers you with their results. Each uses its
          own knowledge, tools and permissions, and only for people who have access to it.
        </p>
      </div>
      {(experts.error || update.error) && <Notice error={experts.error ?? update.error} />}
      {experts.isPending && <ListSkeleton label="bots" />}
      {experts.data?.length === 0 && <Notice>You don’t have access to any other bot yet.</Notice>}
      {!!experts.data?.length && (
        <Form
          key={JSON.stringify(experts.data)}
          experts={experts.data}
          pending={update.isPending}
          save={(bots) => update.mutate(bots)}
        />
      )}
    </section>
  )
}
