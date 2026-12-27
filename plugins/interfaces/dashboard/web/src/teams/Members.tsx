import { useState } from 'react'
import { X } from 'lucide-react'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import { SelectItem } from '@/components/ui/select'
import { editable, type Workspace } from '../api'
import { Portrait } from '../ui/Portrait'
import { SelectField } from '../ui/SelectField'
import { joinable, type Team, type TeamDraft } from './teams'

type Props = {
  workspace: Workspace
  team?: Team
  draft: TeamDraft
  disabled: boolean
  onChange: (changes: Partial<TeamDraft>) => void
}
export const Members = ({ workspace, team, draft, disabled, onChange }: Props) => {
  const [added, setAdded] = useState(0)
  const locked = team && !team.editable
  const findBot = (name: string) => workspace.bots.find((bot) => bot.name === name)
  const choices = workspace.bots.filter(
    (bot) => joinable(bot) && !draft.members.some((member) => member.bot === bot.name),
  )
  const add = (name: string) => {
    const bot = findBot(name)
    setAdded(added + 1)
    onChange({
      members: [...draft.members, { bot: name, role: '' }],
      leader: draft.leader || (bot && editable(bot) ? name : ''),
    })
  }
  return (
    <div className="grid min-w-0 grid-cols-1 gap-3">
      <ul className="divide-y rounded-xl border bg-card empty:hidden">
        {draft.members.map((member) => {
          const bot = findBot(member.bot)
          const saved = team?.members.find(({ bot: name }) => name === member.bot)
          const title = bot?.display_name ?? saved?.display_name ?? member.bot
          const leads = member.bot === draft.leader
          const removable = !leads && (!saved || saved.removable)
          return (
            <li key={member.bot} className="grid grid-cols-1 gap-2.5 p-3 pl-4">
              <div className="flex items-center gap-3">
                {bot && <Portrait bot={bot} size={28} />}
                <div className="min-w-0 flex-1">
                  <strong className="block truncate font-medium">{title}</strong>
                  <small className="block truncate">{bot?.description ?? saved?.description}</small>
                </div>
                {leads && <Badge variant="secondary">Leader</Badge>}
                {!leads && !locked && bot && editable(bot) && (
                  <Button
                    type="button"
                    size="sm"
                    variant="ghost"
                    disabled={disabled}
                    onClick={() => onChange({ leader: member.bot })}
                  >
                    Make leader
                  </Button>
                )}
                {removable && (
                  <Button
                    type="button"
                    size="icon-sm"
                    variant="ghost"
                    disabled={disabled}
                    aria-label={'Take ' + title + ' off the team'}
                    title="Take off the team"
                    onClick={() =>
                      onChange({ members: draft.members.filter(({ bot: name }) => name !== member.bot) })
                    }
                  >
                    <X />
                  </Button>
                )}
              </div>
              <Input
                aria-label={'What ' + title + ' does on this team'}
                placeholder="What it does on this team"
                required
                maxLength={300}
                disabled={disabled || locked}
                value={member.role}
                onChange={(event) =>
                  onChange({
                    members: draft.members.map((other) =>
                      other.bot === member.bot ? { ...other, role: event.target.value } : other,
                    ),
                  })
                }
              />
            </li>
          )
        })}
      </ul>
      {!!team?.hidden_members && (
        <p className="text-sm text-muted-foreground">
          {team.hidden_members === 1
            ? '1 more member that you don’t have access to.'
            : team.hidden_members + ' more members that you don’t have access to.'}
        </p>
      )}
      {!locked && (
        <SelectField
          key={added}
          aria-label="Add a bot"
          placeholder="Add a bot…"
          disabled={disabled}
          onValueChange={add}
        >
          {!choices.length && (
            <SelectItem value="none" disabled>
              No bots to add
            </SelectItem>
          )}
          {choices.map((bot) => (
            <SelectItem key={bot.id} value={bot.name}>
              {bot.display_name}
            </SelectItem>
          ))}
        </SelectField>
      )}
    </div>
  )
}
