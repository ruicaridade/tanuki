import { Badge } from '@/components/ui/badge'
import { Label } from '@/components/ui/label'
import { SelectItem } from '@/components/ui/select'
import { SelectField } from '@/ui/SelectField'
import { Textarea } from '@/components/ui/textarea'
import { Input } from '@/components/ui/input'
import { Checkbox } from '@/components/ui/checkbox'
import { useMutation, useQuery } from '@tanstack/react-query'
import { lazy, Suspense, useState } from 'react'
import { Check, Trash2, Maximize2, Minimize2 } from 'lucide-react'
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

const Dialog = lazy(() => import('../ui/Dialog').then((m) => ({ default: m.Dialog })))
const handle = z.string().check(z.regex(/^[a-z][a-z0-9_]{0,31}$/))
export type ProfileDraft = {
  display_name?: string
  name?: string
  avatar?: Avatar
  description?: string
  soul?: string
  model_id?: string
  thinking?: string
  tools?: string[]
}
type Props = {
  workspace: Workspace
  bot?: Bot
  draft?: ProfileDraft
  onChange: (draft?: ProfileDraft) => void
}
export const Profile = ({ workspace, bot, draft, onChange }: Props) => {
  const [deleting, setDeleting] = useState(false)
  const [expanded, setExpanded] = useState(false)
  const profile = useQuery({
    queryKey: keys.profile(bot?.name ?? ''),
    queryFn: () => (bot ? request<{ soul: string }>(botPath(bot)) : null),
    enabled: !!bot,
  })
  const instructions = draft?.soul ?? profile.data?.soul ?? ''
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
      const { thinking, ...fields } = draft ?? {}
      return request<{ name: string; soul: string }>(
        bot ? botPath(bot) : '/bots',
        bot ? 'PATCH' : 'POST',
        {
          ...fields,
          name: bot ? undefined : slug,
          config: thinking ? { ...bot?.config, thinking } : undefined,
          model_id: bot ? fields.model_id : (fields.model_id ?? workspace.default_model),
        },
      )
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
  if (bot && !profile.data) {
    return <Notice loading />
  }
  return (
    <form
      className="grid gap-5 pb-6 has-[footer]:pb-0"
      onSubmit={(event) => {
        event.preventDefault()
        if (!locked && !save.isPending) {
          save.mutate('save')
        }
      }}
    >
      <fieldset
        className="grid gap-6 min-w-0 [&_input]:font-normal [&_textarea]:font-normal"
        disabled={locked || save.isPending}
      >
        <section className="grid min-w-0 grid-cols-1 gap-4 @2xl:grid-cols-[minmax(11rem,1fr)_minmax(0,2.4fr)] @2xl:gap-8">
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
        <section className="grid min-w-0 grid-cols-1 gap-4 @2xl:grid-cols-[minmax(11rem,1fr)_minmax(0,2.4fr)] @2xl:gap-8 border-t pt-6">
          <div>
            <h3 className="font-semibold">Behavior</h3>
            <p className="mt-1 text-sm leading-relaxed text-muted-foreground">
              Set the bot’s role, tone and boundaries.
            </p>
          </div>
          <div className="grid min-w-0 gap-4">
            <div className="grid gap-2">
              <div className="flex items-center justify-between gap-2">
                <Label htmlFor="instructions">Instructions</Label>
                <div className="flex items-center gap-2">
                  <small className="tabular-nums">{instructions.length.toLocaleString()} / 20,000</small>
                  {!locked && (
                    <Button
                      type="button"
                      size="icon-xs"
                      variant="ghost"
                      aria-expanded={expanded}
                      aria-controls="instructions"
                      aria-label={expanded ? 'Collapse instructions' : 'Expand instructions'}
                      onClick={() => setExpanded(!expanded)}
                    >
                      {expanded ? <Minimize2 /> : <Maximize2 />}
                    </Button>
                  )}
                </div>
              </div>
              <Textarea
                id="instructions"
                className="leading-relaxed"
                name="soul"
                required
                rows={expanded ? 18 : 5}
                maxLength={20000}
                placeholder="You are a research assistant. Write short summaries with a link to each source."
                value={instructions}
                onChange={(event) => update({ soul: event.target.value })}
              />
            </div>
            <div className="grid grid-cols-1 gap-4 @lg:grid-cols-2">
              <Label>
                Model
                <SelectField
                  disabled={locked || save.isPending}
                  name="model_id"
                  value={draft?.model_id ?? bot?.model_id ?? workspace.default_model}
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
                  disabled={locked || save.isPending}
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
        {(workspace.tools.length > 0 || !!bot?.connections.length) && (
          <section className="grid min-w-0 grid-cols-1 gap-4 @2xl:grid-cols-[minmax(11rem,1fr)_minmax(0,2.4fr)] @2xl:gap-8 border-t pt-6">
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
      {!locked && bot?.level === Level.Owner && (
        <div className="flex items-center justify-between gap-4 border-t pt-5">
          <Button
            type="button"
            variant="ghost"
            size="sm"
            className="text-destructive hover:text-destructive"
            disabled={save.isPending}
            onClick={() => setDeleting(true)}
          >
            <Trash2 />
            Delete bot
          </Button>
          {deleting && (
            <Suspense fallback={null}>
              <Dialog title={'Delete ' + bot.display_name + '?'} onClose={() => setDeleting(false)}>
                <p className="text-muted-foreground">
                  This permanently removes the bot and its workflows. You can’t undo this.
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
                    disabled={save.isPending}
                    onClick={() => {
                      save.reset()
                      onChange()
                    }}
                  >
                    Discard
                  </Button>
                )}
                <Button disabled={save.isPending || (!!bot && !draft)}>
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
