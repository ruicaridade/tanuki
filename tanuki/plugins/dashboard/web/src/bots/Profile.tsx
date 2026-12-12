import { useState } from 'react'
import { useMutation, useQuery } from '@tanstack/react-query'
import { Shuffle, Trash2 } from 'lucide-react'
import { z } from 'zod/mini'
import {
  base,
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
import { Button } from '../ui/Button'
import { Notice } from '../ui/Notice'

const choose = (items: string) => {
  const options = items.split(' ')
  return options[Math.floor(Math.random() * options.length)] ?? options[0] ?? ''
}
const randomAvatar = (): Avatar => ({
  shape: choose('round squircle pill bean drop ghost onigiri cloud star'),
  color: choose('tangerine lemon lime mint sky grape rose cocoa slate'),
  eyes: choose('open wide sparkle happy closed wink lidded dots'),
  mouth: choose('smile grin oh smirk flat cat blep fang'),
  hat: choose('party beanie tophat crown cap beret wizard chef sprout antenna'),
  ears: null,
  glasses: null,
  extra: null,
})
const handle = z.string().check(z.regex(/^[a-z][a-z0-9_]{0,31}$/))
type Props = { workspace: Workspace; bot?: Bot }
export const Profile = ({ workspace, bot }: Props) => {
  const profile = useQuery({
    queryKey: keys.profile(bot?.name ?? ''),
    queryFn: () => (bot ? request<{ soul: string }>(botPath(bot)) : null),
    enabled: !!bot,
  })
  const locked = bot && (!editable(bot) || bot.builtin)
  const [name, setName] = useState(bot?.display_name ?? '')
  const [slug, setSlug] = useState(bot?.name)
  const [avatar, setAvatar] = useState(bot?.avatar ?? randomAvatar)
  const portrait = useQuery({
    queryKey: ['portrait', avatar],
    queryFn: () => request<string>(base + '/portrait', 'POST', avatar),
    enabled: avatar !== bot?.avatar,
  })
  const save = useMutation({
    mutationFn: async (data: FormData | null) => {
      if (!data && bot) {
        return request(botPath(bot), 'DELETE')
      }
      if (!data) {
        return
      }
      const { thinking, ...fields } = Object.fromEntries(data)
      if (!bot && !handle.safeParse(fields.name).success) {
        throw new Error(
          'Use a handle starting with a letter, followed by lowercase letters, digits or underscores.',
        )
      }
      const body = {
        ...fields,
        tools: [
          ...data.getAll('tools'),
          ...(bot?.tools.filter((t) => !workspace.tools.includes(t)) ?? []),
        ],
        avatar,
        config: { ...bot?.config, thinking },
      }
      return request(bot ? botPath(bot) : '/bots', bot ? 'PATCH' : 'POST', body)
    },
    onSuccess: async (_, data) => {
      go('bots')
      if (bot && !data) {
        client.removeQueries({ queryKey: keys.profile(bot.name) })
      }
      await client.invalidateQueries({ predicate: (q) => !!data || q.queryKey[0] !== 'profile' })
    },
  })
  if (profile.error) {
    return <Notice error={profile.error} />
  }
  if (bot && !profile.data) {
    return <Notice loading />
  }
  const image = avatar === bot?.avatar ? bot.portrait : portrait.data
  return (
    <form
      className="grid gap-5"
      onSubmit={(e) => {
        e.preventDefault()
        if (!locked) {
          save.mutate(new FormData(e.currentTarget))
        }
      }}
    >
      <fieldset className="grid gap-4 min-w-0" disabled={locked || save.isPending}>
        <div className="flex gap-4 items-center">
          <div className="size-16 shrink-0 bg-secondary rounded-2xl overflow-hidden">
            {image && (
              <img width="64" height="64" src={'data:image/svg+xml;base64,' + image} alt="Bot avatar" />
            )}
          </div>
          {!locked && (
            <Button type="button" variant="outline" size="sm" onClick={() => setAvatar(randomAvatar())}>
              <Shuffle />
              Shuffle avatar
            </Button>
          )}
          {locked && <span className="tag">{bot?.builtin ? 'Built-in bot' : 'View only'}</span>}
        </div>
        {portrait.error && <Notice error={portrait.error} />}
        <div className="grid gap-4 sm:grid-cols-2">
          <label>
            Display name
            <input
              name="display_name"
              required
              maxLength={35}
              value={name}
              placeholder="Morning Scout"
              onChange={(e) => setName(e.target.value)}
            />
          </label>
          <label>
            Handle
            <input
              disabled={!!bot}
              name="name"
              required
              maxLength={32}
              placeholder="morning_scout"
              value={
                slug ??
                name
                  .trim()
                  .toLowerCase()
                  .replace(/[^a-z0-9]+/g, '_')
                  .slice(0, 32)
              }
              onChange={(e) => setSlug(e.target.value)}
            />
          </label>
        </div>
        <label>
          Description
          <textarea
            name="description"
            required
            rows={2}
            maxLength={500}
            placeholder="What can people ask this bot to do?"
            defaultValue={bot?.description}
          />
        </label>
        <label>
          Instructions
          <textarea
            name="soul"
            required
            rows={5}
            maxLength={20000}
            placeholder="You are a research assistant. Write short summaries with a link to each source."
            defaultValue={profile.data?.soul}
          />
        </label>
        <div className="grid gap-4 sm:grid-cols-2">
          <label>
            Model
            <select name="model_id" defaultValue={bot?.model_id ?? workspace.default_model} required>
              {workspace.models.map((model) => (
                <option key={model.id} value={model.id}>
                  {model.name}
                </option>
              ))}
              {bot && !workspace.models.some((m) => m.id === bot.model_id) && (
                <option>{bot.model_id}</option>
              )}
            </select>
          </label>
          <label>
            Thinking
            <select name="thinking" defaultValue={bot?.config.thinking}>
              <option value="fast">Fast</option>
              <option value="deep">Deep</option>
            </select>
          </label>
        </div>
        {workspace.tools.length > 0 && (
          <fieldset>
            <legend className="mb-2">Optional tools</legend>
            <div className="flex gap-3 flex-wrap">
              {workspace.tools.map((tool) => (
                <label key={tool} className="check">
                  <input
                    name="tools"
                    value={tool}
                    type="checkbox"
                    defaultChecked={bot?.tools.includes(tool)}
                  />
                  {label(tool)}
                </label>
              ))}
            </div>
          </fieldset>
        )}
        {bot && bot.connections.length > 0 && (
          <p className="text-muted-foreground">Connected to {bot.connections.map(label).join(', ')}</p>
        )}
      </fieldset>
      {save.error && <Notice error={save.error} />}
      {!locked && (
        <div className="flex justify-between border-t pt-4">
          {bot?.level === Level.Owner && (
            <Button
              type="button"
              variant="ghost"
              className="text-danger"
              disabled={save.isPending}
              onClick={() => {
                if (confirm('Permanently delete ' + bot.display_name + ' and its workflows?')) {
                  save.mutate(null)
                }
              }}
            >
              <Trash2 />
              Delete
            </Button>
          )}
          <Button className="ml-auto" disabled={save.isPending || portrait.isFetching}>
            {save.isPending ? 'Saving…' : bot ? 'Save changes' : 'Create bot'}
          </Button>
        </div>
      )}
    </form>
  )
}
