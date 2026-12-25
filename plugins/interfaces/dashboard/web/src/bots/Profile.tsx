import type { Isolation } from '../../sdk/models'
import { Account } from './Account'
import { Workers } from './Workers'
import { profileSection } from './BotSkeleton'
import { SoulSkeleton } from './EditorSkeleton'
import { cn } from '@/lib/utils'
import { Badge } from '@/components/ui/badge'
import { Label } from '@/components/ui/label'
import { SelectItem } from '@/components/ui/select'
import { SelectField } from '@/ui/SelectField'
import { Textarea } from '@/components/ui/textarea'
import { Input } from '@/components/ui/input'
import { Checkbox } from '@/components/ui/checkbox'
import { Switch } from '@/components/ui/switch'
import { useMutation, useQuery } from '@tanstack/react-query'
import { lazy, Suspense, useState } from 'react'
import { Check, Trash2 } from 'lucide-react'
import { z } from 'zod/mini'
import {
  botPath,
  client,
  editable,
  keys,
  label,
  Level,
  request,
  type Avatar,
  type Bot,
  type Workspace,
} from '../api'
import { go } from '../navigation'
import { Button } from '@/components/ui/button'
import { Notice } from '../ui/Notice'

const SoulEditor = lazy(() => import('./SoulEditor').then((module) => ({ default: module.SoulEditor })))
const Dialog = lazy(() => import('../ui/Dialog').then((m) => ({ default: m.Dialog })))
const soulLimit = 20_000
type SavedProfile = { name: string; soul: string; updated_at: string }
const handle = z.string().check(z.regex(/^[a-z][a-z0-9_]{0,31}$/))
export type ProfileDraft = {
  display_name?: string
  name?: string
  avatar?: Avatar
  description?: string
  soul?: string
  model_id?: string
  thinking?: string
  isolation?: Isolation
  tools?: string[]
  can_join_teams?: boolean
}
type Props = {
  workspace: Workspace
  bot?: Bot
  draft?: ProfileDraft
  onChange: (draft?: ProfileDraft) => void
}
export const Profile = ({ workspace, bot, draft, onChange }: Props) => {
  const [deleting, setDeleting] = useState(false)
  const [discardCount, setDiscardCount] = useState(0)
  const profile = useQuery({
    queryKey: keys.profile(bot?.name ?? ''),
    queryFn: () => (bot ? request<SavedProfile>(botPath(bot)) : null),
    enabled: !!bot,
  })
  const instructions = draft?.soul ?? profile.data?.soul ?? ''
  const soulLength = Array.from(instructions.trim()).length
  const soulError = !soulLength
    ? 'Add instructions for the bot.'
    : soulLength > soulLimit
      ? 'Shorten the instructions to 20,000 characters or fewer.'
      : undefined
  const locked = bot && (!editable(bot) || bot.builtin)
  const name = draft?.display_name ?? bot?.display_name ?? ''
  const slug =
    bot?.name ??
    draft?.name ??
    name
      .trim()
      .toLowerCase()
      .replace(/[^a-z0-9]+/g, '_')
      .slice(0, 32)
  const tools = draft?.tools ?? bot?.tools ?? []
  const modelId = draft?.model_id ?? bot?.model_id ?? workspace.default_model
  const runtime = workspace.models.find((model) => model.id === modelId)?.worker_runtime
  const isolation = draft?.isolation ?? bot?.config.isolation ?? {}
  const update = (changes: ProfileDraft) => onChange({ ...draft, ...changes })
  const save = useMutation({
    mutationFn: async (operation: 'save' | 'delete') => {
      if (operation === 'delete' && bot) {
        await request(botPath(bot), 'DELETE')
        return null
      }
      if (!bot && !handle.safeParse(slug).success) {
        throw new Error(
          'Start the handle with a letter and use lowercase letters, digits or underscores.',
        )
      }
      const { thinking, isolation, ...fields } = draft ?? {}
      return request<SavedProfile>(bot ? botPath(bot) : '/bots', bot ? 'PATCH' : 'POST', {
        ...fields,
        name: bot ? undefined : slug,
        config:
          thinking || isolation
            ? {
                ...bot?.config,
                thinking: thinking ?? bot?.config.thinking,
                isolation: isolation ?? bot?.config.isolation,
              }
            : undefined,
        model_id: bot ? fields.model_id : (fields.model_id ?? workspace.default_model),
      })
    },
    onSuccess: async (saved) => {
      if (saved) {
        client.setQueryData(keys.profile(saved.name), saved)
      }
      const route = location.hash
      await client.invalidateQueries({ queryKey: keys.workspace })
      onChange()
      if (route === location.hash) {
        if (!saved) {
          go('bots')
        } else if (!bot) {
          go('bots', saved.name)
        }
      }
    },
  })
  if (profile.error) {
    return <Notice error={profile.error} retry={() => void profile.refetch()} />
  }
  const loading = !!bot && !profile.data
  const disabled = locked || loading || save.isPending
  return (
    <form
      className="grid gap-5 pb-6 has-[footer]:pb-0"
      onSubmit={(event) => {
        event.preventDefault()
        if (!disabled && !soulError) {
          save.mutate('save')
        }
      }}
    >
      <fieldset
        className="grid gap-6 min-w-0 [&_input]:font-normal [&_textarea]:font-normal"
        disabled={disabled}
      >
        <section className={profileSection}>
          <div>
            <h3 className="font-semibold">Identity</h3>
            <p className="mt-1 text-sm leading-relaxed text-muted-foreground">
              How people find and recognize this bot.
            </p>
          </div>
          <div className="grid min-w-0 gap-4">
            <div className="grid grid-cols-1 gap-4 @lg:grid-cols-2">
              <Label>
                Display name
                <Input
                  name="display_name"
                  required
                  maxLength={35}
                  value={name}
                  placeholder="Morning Scout"
                  onChange={(event) => update({ display_name: event.target.value })}
                />
              </Label>
              <Label>
                Handle
                <Input
                  disabled={!!bot}
                  name="name"
                  required
                  maxLength={32}
                  placeholder="morning_scout"
                  value={slug}
                  onChange={(event) => update({ name: event.target.value })}
                />
              </Label>
            </div>
            <Label>
              Description
              <Textarea
                name="description"
                required
                rows={2}
                maxLength={500}
                placeholder="What can people ask this bot to do?"
                value={draft?.description ?? bot?.description ?? ''}
                onChange={(event) => update({ description: event.target.value })}
              />
            </Label>
          </div>
        </section>
        <section className={cn(profileSection, 'border-t pt-6')}>
          <div>
            <h3 className="font-semibold">Soul</h3>
            <p className="mt-1 text-sm leading-relaxed text-muted-foreground">
              Set the bot’s role, tone and boundaries.
            </p>
          </div>
          <div className="grid min-w-0 gap-4">
            {locked ? (
              <Label>
                Instructions
                <Textarea
                  name="soul"
                  rows={8}
                  readOnly
                  value={instructions}
                  aria-busy={loading}
                  className="aria-busy:motion-safe:animate-pulse aria-busy:bg-muted"
                />
              </Label>
            ) : loading ? (
              <SoulSkeleton />
            ) : (
              <Suspense fallback={<SoulSkeleton />}>
                <SoulEditor
                  key={`${profile.data?.updated_at}-${discardCount}`}
                  value={instructions}
                  length={soulLength}
                  limit={soulLimit}
                  saving={save.isPending}
                  onChange={(soul) => update({ soul })}
                />
              </Suspense>
            )}
            <div className="grid grid-cols-1 gap-4 @lg:grid-cols-2">
              <Label>
                Model
                <SelectField
                  disabled={disabled}
                  name="model_id"
                  value={modelId}
                  required
                  onValueChange={(value) => update({ model_id: value })}
                >
                  {workspace.models.map((model) => (
                    <SelectItem key={model.id} value={model.id}>
                      {model.name}
                    </SelectItem>
                  ))}
                  {bot && !workspace.models.some((model) => model.id === bot.model_id) && (
                    <SelectItem value={bot.model_id}>{bot.model_id}</SelectItem>
                  )}
                </SelectField>
              </Label>
              <Label>
                Thinking
                <SelectField
                  disabled={disabled}
                  name="thinking"
                  value={draft?.thinking ?? bot?.config.thinking ?? 'fast'}
                  onValueChange={(value) => update({ thinking: value })}
                >
                  <SelectItem value="fast">Fast</SelectItem>
                  <SelectItem value="deep">Deep</SelectItem>
                </SelectField>
              </Label>
            </div>
          </div>
        </section>
        {!bot?.builtin && (
          <section className={cn(profileSection, 'border-t pt-6')}>
            <div>
              <h3 className="font-semibold">Teams</h3>
              <p className="mt-1 text-sm leading-relaxed text-muted-foreground">
                Bots on a team can get work from its leader.
              </p>
            </div>
            <Label className="flex items-start gap-3">
              <Switch
                checked={draft?.can_join_teams ?? bot?.can_join_teams ?? true}
                onCheckedChange={(checked) => update({ can_join_teams: checked })}
              />
              <span className="grid gap-1">
                Can join and lead teams
                <span className="font-normal leading-relaxed text-muted-foreground">
                  Anyone who can use this bot can add it to a team they manage. Take it off its teams
                  before you turn this off.
                </span>
              </span>
            </Label>
          </section>
        )}
        {(runtime ||
          !!draft?.isolation ||
          Object.values(isolation).some((value) => value && value !== 'any')) && (
          <section className={cn(profileSection, 'border-t pt-6')}>
            <div>
              <h3 className="font-semibold">Execution</h3>
              <p className="mt-1 text-sm leading-relaxed text-muted-foreground">
                What the bot&apos;s computer must offer. A bot whose needs can&apos;t be met is refused
                and never runs in something weaker. Deployment limits always apply.
              </p>
            </div>
            <div className="grid gap-3">
              <Label>
                Computer
                <SelectField
                  aria-label="Computer"
                  value={isolation.computer ?? 'any'}
                  onValueChange={(value) =>
                    update({ isolation: { ...isolation, computer: value as Isolation['computer'] } })
                  }
                >
                  <SelectItem value="any">Strongest the cluster offers</SelectItem>
                  <SelectItem value="sandbox">Sandbox or virtual machine</SelectItem>
                  <SelectItem value="vm">Virtual machine only</SelectItem>
                </SelectField>
              </Label>
              <Label className="flex gap-2 items-center">
                <Checkbox
                  checked={isolation.network === 'offline'}
                  onCheckedChange={(checked) =>
                    update({
                      isolation: { ...isolation, network: checked === true ? 'offline' : 'any' },
                    })
                  }
                />
                Block network access for commands
              </Label>
              <Label>
                Time limit in seconds
                <Input
                  type="number"
                  min={1}
                  placeholder="Deployment default"
                  value={isolation.timeout_seconds ?? ''}
                  onChange={(event) =>
                    update({
                      isolation: {
                        ...isolation,
                        timeout_seconds: event.target.value ? Number(event.target.value) : null,
                      },
                    })
                  }
                />
              </Label>
            </div>
          </section>
        )}
        {(workspace.tools.length > 0 || !!bot?.connections.length) && (
          <section className={cn(profileSection, 'border-t pt-6')}>
            <div>
              <h3 className="font-semibold">Capabilities</h3>
              <p className="mt-1 text-sm leading-relaxed text-muted-foreground">
                Tools and services this bot can use.
              </p>
            </div>
            <div className="grid gap-4">
              {workspace.tools.length > 0 && (
                <fieldset>
                  <legend className="mb-2 font-medium">Optional tools</legend>
                  <div className="flex gap-3 flex-wrap">
                    {workspace.tools.map((tool) => (
                      <Label key={tool} className="flex cursor-pointer items-center gap-2">
                        <Checkbox
                          name="tools"
                          value={tool}
                          checked={tools.includes(tool)}
                          onCheckedChange={(checked) =>
                            update({
                              tools:
                                checked === true
                                  ? [...tools, tool]
                                  : tools.filter((item) => item !== tool),
                            })
                          }
                        />
                        {label(tool)}
                      </Label>
                    ))}
                  </div>
                </fieldset>
              )}
              {bot && bot.connections.length > 0 && (
                <div>
                  <h3 className="mb-2">Connections</h3>
                  <div className="flex flex-wrap gap-2">
                    {bot.connections.map((connection) => (
                      <Badge key={connection} variant="secondary">
                        {label(connection)}
                      </Badge>
                    ))}
                  </div>
                </div>
              )}
            </div>
          </section>
        )}
      </fieldset>
      {bot && runtime && <Account key={runtime} bot={bot} runtime={runtime} />}
      {workspace.user.admin && runtime && <Workers runtime={runtime} />}
      {!locked && bot?.level === Level.Owner && (
        <div className="flex items-center justify-between gap-4 border-t pt-5">
          <Button
            type="button"
            variant="ghost"
            size="sm"
            className="text-destructive hover:text-destructive"
            disabled={disabled}
            onClick={() => setDeleting(true)}
          >
            <Trash2 />
            Delete bot
          </Button>
          {deleting && (
            <Suspense fallback={null}>
              <Dialog title={'Delete ' + bot.display_name + '?'} onClose={() => setDeleting(false)}>
                <p className="text-muted-foreground">
                  This permanently removes the bot and its saved settings. You can’t undo this.
                </p>
                <div className="mt-6 flex justify-end gap-2">
                  <Button type="button" variant="outline" onClick={() => setDeleting(false)}>
                    Cancel
                  </Button>
                  <Button
                    type="button"
                    variant="destructive"
                    onClick={() => {
                      setDeleting(false)
                      save.mutate('delete')
                    }}
                  >
                    Delete bot
                  </Button>
                </div>
              </Dialog>
            </Suspense>
          )}
        </div>
      )}
      {!locked && (draft || !bot || save.isPending || save.error || save.isSuccess) && (
        <footer className="sticky bottom-0 z-10 grid gap-2 border-t bg-background py-3">
          {soulError && draft?.soul !== undefined && (
            <p role="alert" className="text-sm text-destructive">
              {soulError}
            </p>
          )}
          {save.error && <Notice error={save.error} />}
          <div className="flex items-center gap-2">
            {draft && (
              <span className="hidden text-sm text-muted-foreground @lg:block">Unsaved changes</span>
            )}
            {save.isSuccess && !draft && (
              <span className="ml-auto flex items-center gap-2 py-2 text-sm text-success" role="status">
                <Check size={16} />
                Changes saved
              </span>
            )}
            {(!bot || draft) && (
              <div className="ml-auto flex gap-2">
                {draft && (
                  <Button
                    type="button"
                    variant="ghost"
                    disabled={disabled}
                    onClick={() => {
                      save.reset()
                      setDiscardCount((count) => count + 1)
                      onChange()
                    }}
                  >
                    Discard
                  </Button>
                )}
                <Button disabled={disabled || !!soulError || (!!bot && !draft)}>
                  <Check />
                  {save.isPending ? 'Saving…' : bot ? 'Save changes' : 'Create bot'}
                </Button>
              </div>
            )}
          </div>
        </footer>
      )}
    </form>
  )
}
