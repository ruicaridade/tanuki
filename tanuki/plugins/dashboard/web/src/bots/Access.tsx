import { Badge } from '@/components/ui/badge'
import { Label } from '@/components/ui/label'
import { NativeSelect } from '@/components/ui/native-select'
import { Input } from '@/components/ui/input'
import { useQuery, useMutation } from '@tanstack/react-query'
import { X } from 'lucide-react'
import { botPath, request, client, type Bot, type Level, label } from '../api'
import { Button } from '@/components/ui/button'
import { Notice } from '../ui/Notice'

type Grant = { email: string; level: Level }
export const Access = ({ bot }: { bot: Bot }) => {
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
      <p className="text-muted-foreground">
        Editors can change this bot and its workflows. Owners can also delete it and manage access.
      </p>
      <form
        className="flex flex-wrap items-end gap-2"
        onSubmit={(e) => {
          e.preventDefault()
          update.mutate(new FormData(e.currentTarget))
          e.currentTarget.reset()
        }}
      >
        <Label className="flex-1 min-w-40">
          Email
          <Input type="email" name="email" required />
        </Label>
        <Label>
          Access
          <NativeSelect name="level">
            <option value="use">Can use</option>
            <option value="edit">Editor</option>
            <option value="owner">Owner</option>
          </NativeSelect>
        </Label>
        <Button disabled={update.isPending}>Set access</Button>
      </form>
      {(grants.error || update.error) && <Notice error={grants.error ?? update.error} />}
      {grants.data?.map((row) => (
        <div key={row.email} className="flex gap-3 items-center border-t pt-3">
          <span className="truncate">{row.email}</span>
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
