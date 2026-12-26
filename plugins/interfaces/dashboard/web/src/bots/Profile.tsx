import type { Isolation } from '../../sdk/models'
import { Account } from './Account'
import { Workers } from './Workers'
import { accessLevels } from './accessLevels'
import { AvatarEditor } from './AvatarEditor'
import { profileLayout, railLayout } from './BotSkeleton'
import { SoulSkeleton } from './EditorSkeleton'
import { cn } from '@/lib/utils'
import { Badge } from '@/components/ui/badge'
import { Label } from '@/components/ui/label'
import { SelectItem } from '@/components/ui/select'
import { SelectField } from '@/ui/SelectField'
import { Property, PropertyGroup, propertyControl } from '@/ui/Properties'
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
import { characterStyle } from '../ui/Character'
import { Notice } from '../ui/Notice'

const SoulEditor = lazy(() => import('./SoulEditor').then((module) => ({ default: module.SoulEditor })))
const Dialog = lazy(() => import('../ui/Dialog').then((m) => ({ default: m.Dialog })))
const soulLimit = 20_000
const inlineField =
  '-mx-2.5 w-[calc(100%+1.25rem)] border-transparent bg-transparent hover:border-transparent hover:bg-muted/60 focus-visible:border-transparent focus-visible:bg-muted/60 disabled:bg-transparent disabled:text-foreground disabled:opacity-100'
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
  const editing = !locked && !loading
  return (
    <form
      className="@container relative grid min-h-full grid-cols-1 grid-rows-[1fr_auto]"
      onSubmit={(event) => {
        event.preventDefault()
        if (!disabled && !soulError) {
          save.mutate('save')
        }
      }}
    >
      <div
        aria-hidden
        className="character-cover absolute inset-x-0 top-0 h-22"
        style={characterStyle(draft?.avatar ?? bot?.avatar)}
      />
      <div className={profileLayout}>
        <div className="min-w-0">
          <fieldset disabled={disabled} className="grid min-w-0 grid-cols-1">
            <AvatarEditor
              bot={bot}
              avatar={draft?.avatar}
              onChange={locked ? undefined : (avatar) => update({ avatar })}
            />
            <Input
              name="display_name"
              aria-label="Display name"
              required
              maxLength={35}
              value={name}
              placeholder="Bot name"
              className={cn(inlineField, 'mt-4 h-10 font-display text-3xl font-bold md:text-3xl')}
              onChange={(event) => update({ display_name: event.target.value })}
            />
            <Textarea
              name="description"
              aria-label="Description"
              required
              rows={1}
              maxLength={500}
              placeholder="What can people ask this bot to do?"
              value={draft?.description ?? bot?.description ?? ''}
              className={cn(
                inlineField,
                'field-sizing-content min-h-8 resize-none py-1 text-muted-foreground md:text-base',
              )}
              onChange={(event) => update({ description: event.target.value })}
            />
          </fieldset>
          <section className="mt-7 grid min-w-0 gap-3 border-t pt-6">
            <div>
              <h2>Soul</h2>
              <p className="text-muted-foreground">Set the bot’s role, tone and boundaries.</p>
            </div>
            {locked ? (
              <Textarea
                name="soul"
                aria-label="Instructions"
                rows={14}
                readOnly
                value={instructions}
                aria-busy={loading}
                className="resize-none aria-busy:bg-muted aria-busy:motion-safe:animate-pulse"
              />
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
          </section>
          {bot && runtime && <Account key={runtime} bot={bot} runtime={runtime} />}
          {workspace.user.admin && runtime && <Workers runtime={runtime} />}
        </div>
        <aside aria-label="Properties" className={railLayout}>
          <fieldset disabled={disabled} className="min-w-0">
            <PropertyGroup title="Properties">
              <Property name="Handle">
                {bot ? (
                  <span className="block truncate font-medium">@{bot.name}</span>
                ) : (
                  <Input
                    name="name"
                    aria-label="Handle"
                    required
                    maxLength={32}
                    placeholder="morning_scout"
                    value={slug}
                    className="h-7"
                    onChange={(event) => update({ name: event.target.value })}
                  />
                )}
              </Property>
              {bot && (
                <Property name="Your access">
                  <span className="font-medium">
                    {bot.builtin ? 'Built in' : accessLevels[bot.level]}
                  </span>
                </Property>
              )}
              <Property name="Model">
                <SelectField
                  aria-label="Model"
                  className={propertyControl}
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
              </Property>
              <Property name="Thinking">
                <SelectField
                  aria-label="Thinking"
                  className={propertyControl}
                  disabled={disabled}
                  name="thinking"
                  value={draft?.thinking ?? bot?.config.thinking ?? 'fast'}
                  onValueChange={(value) => update({ thinking: value })}
                >
                  <SelectItem value="fast">Fast</SelectItem>
                  <SelectItem value="deep">Deep</SelectItem>
                </SelectField>
              </Property>
            </PropertyGroup>
            {!bot?.builtin && (
              <PropertyGroup title="Teams">
                <Label className="flex items-center justify-between gap-3">
                  Can join and lead teams
                  <Switch
                    checked={draft?.can_join_teams ?? bot?.can_join_teams ?? true}
                    onCheckedChange={(checked) => update({ can_join_teams: checked })}
                  />
                </Label>
                <p className="text-xs leading-relaxed text-muted-foreground">
                  Bots on a team can get work from its leader. Anyone who can use this bot can add it to
                  a team they manage. Take it off its teams before you turn this off.
                </p>
              </PropertyGroup>
            )}
            {(runtime ||
              !!draft?.isolation ||
              Object.values(isolation).some((value) => value && value !== 'any')) && (
              <PropertyGroup title="Execution">
                <Property name="Computer">
                  <SelectField
                    aria-label="Computer"
                    className={propertyControl}
                    disabled={disabled}
                    value={isolation.computer ?? 'any'}
                    onValueChange={(value) =>
                      update({ isolation: { ...isolation, computer: value as Isolation['computer'] } })
                    }
                  >
                    <SelectItem value="any">Strongest there is</SelectItem>
                    <SelectItem value="sandbox">Sandbox or virtual machine</SelectItem>
                    <SelectItem value="vm">Virtual machine only</SelectItem>
                  </SelectField>
                </Property>
                <Property name="Time limit">
                  <Input
                    type="number"
                    aria-label="Time limit in seconds"
                    min={1}
                    placeholder="Default, in seconds"
                    className="h-7"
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
                </Property>
                <Label className="flex min-h-7 items-center justify-between gap-3">
                  Block network for commands
                  <Switch
                    checked={isolation.network === 'offline'}
                    onCheckedChange={(checked) =>
                      update({ isolation: { ...isolation, network: checked ? 'offline' : 'any' } })
                    }
                  />
                </Label>
                <p className="text-xs leading-relaxed text-muted-foreground">
                  What the bot&apos;s computer must offer. A bot whose needs can&apos;t be met is refused
                  and never runs in something weaker. Deployment limits always apply.
                </p>
              </PropertyGroup>
            )}
            {workspace.tools.length > 0 && (
              <PropertyGroup title="Optional tools">
                {workspace.tools.map((tool) => (
                  <Label key={tool} className="flex min-h-7 cursor-pointer items-center gap-2.5">
                    <Checkbox
                      name="tools"
                      value={tool}
                      checked={tools.includes(tool)}
                      onCheckedChange={(checked) =>
                        update({
                          tools:
                            checked === true ? [...tools, tool] : tools.filter((item) => item !== tool),
                        })
                      }
                    />
                    {label(tool)}
                  </Label>
                ))}
              </PropertyGroup>
            )}
            {bot && bot.connections.length > 0 && (
              <PropertyGroup title="Connections">
                <div className="flex flex-wrap gap-1.5">
                  {bot.connections.map((connection) => (
                    <Badge key={connection} variant="secondary">
                      {label(connection)}
                    </Badge>
                  ))}
                </div>
              </PropertyGroup>
            )}
          </fieldset>
          {editing && bot?.level === Level.Owner && (
            <div className="border-t pt-3">
              <Button
                type="button"
                variant="ghost"
                size="sm"
                className="-ml-2 text-destructive hover:text-destructive"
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
        </aside>
      </div>
      {!locked && (draft || !bot || save.isPending || save.error || save.isSuccess) && (
        <footer className="sticky bottom-3 z-10 mx-auto mb-3 grid w-[min(44rem,calc(100%-1.5rem))] gap-2 rounded-xl border border-input bg-popover p-2 pl-4 shadow-elevated">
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
              <span className="flex items-center gap-2 py-1.5 text-sm text-success" role="status">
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
