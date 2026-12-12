import { useState } from 'react'
import { accessLevels } from './accessLevels'
import { Badge } from '@/components/ui/badge'
import { Label } from '@/components/ui/label'
import { SelectItem } from '@/components/ui/select'
import { SelectField } from '@/ui/SelectField'
import { Input } from '@/components/ui/input'
import { useQuery, useMutation } from '@tanstack/react-query'
import { X } from 'lucide-react'
import { botPath, request, client, type Bot, Level, label } from '../api'
import { Button } from '@/components/ui/button'
import { Notice } from '../ui/Notice'

type Grant = { email: string; level: Level }
export const Access = ({ bot }: { bot: Bot }) => {
  const [level, setLevel] = useState<string>(Level.Use)
  const url = botPath(bot) + '/grants'
  const grants = useQuery({ queryKey: ['grants', bot.id], queryFn: () => request<Grant[]>(url) })
  const update = useMutation({
    mutationFn: (input: string | FormData) =>
      typeof input === 'string'
        ? request(url + '/' + encodeURIComponent(input), 'DELETE')
        : request(url, 'PUT', Object.fromEntries(input)),
    onSuccess: () => client.invalidateQueries(),
  })
  return (
    <div className="grid gap-4">
      <div>
        <h3 className="font-semibold">Manage access</h3>
        <p className="mt-1 leading-relaxed text-muted-foreground">
          Editors can change this bot and its workflows. Owners can also delete it and manage access.
        </p>
      </div>
      <form
        className="flex flex-wrap items-end gap-3 rounded-xl border bg-sidebar p-4"
        onSubmit={(e) => {
          e.preventDefault()
          const form = e.currentTarget
          update.mutate(new FormData(form), {
            onSuccess: () => {
              form.reset()
              setLevel(Level.Use)
            },
          })
        }}
      >
        <Label className="min-w-40 flex-1 max-@lg:basis-full">
          Email
          <Input type="email" className="bg-card" placeholder="name@example.com" name="email" required />
        </Label>
        <Label>
          Access
          <SelectField className="min-w-28 bg-card" name="level" value={level} onValueChange={setLevel}>
            {Object.entries(accessLevels).map(([value, title]) => (
              <SelectItem key={value} value={value}>
                {title}
              </SelectItem>
            ))}
          </SelectField>
        </Label>
        <Button disabled={update.isPending}>Set access</Button>
      </form>
      {(grants.error || update.error) && <Notice error={grants.error ?? update.error} />}
      {grants.data?.map((row) => (
        <div key={row.email} className="flex gap-3 items-center border-t pt-3">
          <span className="truncate font-medium">{row.email}</span>
          <Badge variant="secondary" className="ml-auto">
            {label(row.level)}
          </Badge>
          <Button
            size="icon-sm"
            variant="ghost"
            aria-label={'Revoke access for ' + row.email}
            disabled={update.isPending}
            onClick={() => {
              if (confirm('Revoke access for ' + row.email + '?')) {
                update.mutate(row.email)
              }
            }}
          >
            <X />
          </Button>
        </div>
      ))}
    </div>
  )
}
