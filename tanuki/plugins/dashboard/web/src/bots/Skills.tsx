import { SkillsSkeleton } from './SkillsSkeleton'
import { EditorSkeleton } from './EditorSkeleton'
import { lazy, Suspense, useRef, useState } from 'react'
import { useMutation, useQuery } from '@tanstack/react-query'
import { Check, FileText, Pencil, Plus, Upload } from 'lucide-react'
import { Button } from '@/components/ui/button'
import { Card } from '@/components/ui/card'
import { Input } from '@/components/ui/input'
import { botPath, client, editable, keys, request, type Bot } from '../api'
import { SkillGroups, SkillGroupsSkeleton, sourceName, type SkillGroup } from '../ui/SkillGroups'
import { Notice } from '../ui/Notice'
import { readSkillFile } from './skillFile'
import type { SkillDraft, SkillTarget } from './SkillEditor'

const SkillEditor = lazy(() =>
  import('./SkillEditor').then((module) => ({ default: module.SkillEditor })),
)

export type Skill = { name: string; description: string; files: { path: string }[] }

export const Skills = ({ bot }: { bot: Bot }) => {
  const input = useRef<HTMLInputElement>(null)
  const canEdit = editable(bot) && !bot.builtin
  const url = botPath(bot) + '/skills'
  const queryKey = keys.skills(bot.id)
  const draftKey = keys.skillDraft(bot.id)
  const [target, setTarget] = useState<SkillTarget | SkillDraft | undefined>(() =>
    client.getQueryData<SkillDraft>(draftKey),
  )
  const [saved, setSaved] = useState<string>()
  const { data, error, refetch } = useQuery({
    queryKey,
    queryFn: () => request<Skill[]>(url),
  })
  const inherited = useQuery({
    queryKey: ['inheritedSkills', bot.id],
    queryFn: () => request<SkillGroup[]>(botPath(bot) + '/inherited-skills'),
    staleTime: 0,
  })
  const sources = new Map(
    inherited.data?.flatMap((group) =>
      group.skills.map((skill) => [skill.name, sourceName(group)] as const),
    ),
  )
  const preview = useMutation({ mutationFn: readSkillFile, gcTime: 0 })
  const upload = useMutation({
    mutationFn: ({ name, manifest }: Awaited<ReturnType<typeof readSkillFile>>) =>
      request<Skill>(url + '/' + encodeURIComponent(name), 'PUT', manifest),
    onSuccess: async () => {
      preview.reset()
      await client.invalidateQueries({ queryKey })
    },
    gcTime: 0,
  })
  const open = (name: string, path = 'SKILL.md') => {
    setSaved(undefined)
    upload.reset()
    setTarget({ name, path })
  }
  if (canEdit && target) {
    return (
      <Suspense fallback={<EditorSkeleton label="skill" />}>
        <SkillEditor
          bot={bot}
          target={target}
          draft={'original' in target ? target : undefined}
          onChange={(value) => {
            if (value) {
              client.setQueryData(draftKey, value)
            } else {
              client.removeQueries({ queryKey: draftKey })
            }
          }}
          onClose={(skill) => {
            client.removeQueries({ queryKey: draftKey })
            setSaved(skill?.name)
            setTarget(undefined)
          }}
        />
      </Suspense>
    )
  }
  if (error && !data) {
    return <Notice error={error} retry={() => void refetch()} />
  }
  const pending = preview.data
  const busy = !data || preview.isPending || upload.isPending || !!pending
  const confirmation = saved ?? upload.data?.name
  const updating = data?.some((skill) => skill.name === pending?.name)
  return (
    <section className="grid grid-cols-1 gap-4 pb-6">
      <header className="grid gap-2">
        <div className="flex flex-wrap items-center justify-between gap-2">
          <h3 className="font-semibold">Custom skills</h3>
          {canEdit && (
            <div className="flex flex-wrap gap-2">
              <Input
                ref={input}
                type="file"
                hidden
                accept=".md,.markdown,text/markdown"
                aria-label="Markdown skill file"
                onChange={(event) => {
                  const file = event.currentTarget.files?.[0]
                  event.currentTarget.value = ''
                  if (file) {
                    setSaved(undefined)
                    upload.reset()
                    preview.mutate(file)
                  }
                }}
              />
              <Button
                variant="outline"
                onClick={() => input.current?.click()}
                disabled={!data || preview.isPending || upload.isPending}
              >
                <Upload />
                {preview.isPending ? 'Reading…' : pending ? 'Choose another file' : 'Upload skill'}
              </Button>
              <Button disabled={busy} onClick={() => open('')}>
                <Plus />
                New skill
              </Button>
            </div>
          )}
        </div>
        <p className="text-muted-foreground wrap-anywhere">
          {bot.display_name} uses each description to decide when to load the instructions. These skills
          apply across this bot’s conversations.
        </p>
      </header>
      {canEdit && pending && (
        <Card className="gap-3 border-primary/50 p-4 wrap-anywhere">
          <div className="flex items-center gap-2 font-semibold">
            <FileText className="size-4 shrink-0 text-primary" />
            {pending.name}
          </div>
          <p>{pending.description}</p>
          <details>
            <summary className="text-sm text-muted-foreground">Review instructions</summary>
            <pre className="mt-2 max-h-56 overflow-y-auto rounded-md bg-muted p-3 text-xs whitespace-pre-wrap">
              {pending.instructions}
            </pre>
          </details>
          {pending.disabled && (
            <p className="text-destructive">
              This file disables model invocation. The bot won’t load it automatically.
            </p>
          )}
          {updating && (
            <p className="text-sm font-medium">
              This replaces the existing instructions for {pending.name}. Reference files will stay in
              place.
            </p>
          )}
          <div className="flex flex-wrap justify-end gap-2">
            <Button
              variant="ghost"
              disabled={upload.isPending}
              onClick={() => {
                preview.reset()
                upload.reset()
              }}
            >
              Cancel
            </Button>
            <Button disabled={upload.isPending} onClick={() => upload.mutate(pending)}>
              {upload.isPending ? 'Saving…' : updating ? 'Update skill' : 'Add skill'}
            </Button>
          </div>
        </Card>
      )}
      {(preview.error || upload.error) && <Notice error={preview.error ?? upload.error} />}
      {confirmation && (
        <p role="status" className="flex items-center gap-2 text-success wrap-anywhere">
          <Check className="size-4 shrink-0" /> Saved {confirmation}. Changes apply from the next turn.
        </p>
      )}
      {!data && <SkillsSkeleton canEdit={canEdit} />}
      {data?.map((skill) => (
        <Card className="gap-2 p-4 wrap-anywhere" key={skill.name}>
          <div className="flex items-center justify-between gap-3">
            <h4 className="font-semibold">{skill.name}</h4>
            {canEdit && (
              <Button
                variant="outline"
                size="sm"
                aria-label={'Edit ' + skill.name}
                disabled={busy}
                onClick={() => open(skill.name)}
              >
                <Pencil />
                Edit
              </Button>
            )}
          </div>
          {sources.has(skill.name) && (
            <p className="text-sm font-medium">
              Inactive · {sources.get(skill.name)} supplies a skill with this name.
            </p>
          )}
          <p className="text-muted-foreground">{skill.description}</p>
          <details className="mt-1 text-xs text-muted-foreground">
            <summary>{skill.files.length === 1 ? '1 file' : skill.files.length + ' files'}</summary>
            {skill.files.map((file) => (
              <div className="mt-1" key={file.path}>
                {canEdit &&
                !/\.(pdf|docx?|xlsx?|pptx?|png|jpe?g|gif|webp|zip|gz|mp[34]|wav|woff2?)$/i.test(
                  file.path,
                ) ? (
                  <Button
                    size="xs"
                    variant="link"
                    className="h-auto max-w-full justify-start whitespace-normal px-0 text-left font-mono"
                    disabled={busy}
                    onClick={() => open(skill.name, file.path)}
                  >
                    <FileText className="size-3" />
                    <span className="min-w-0 wrap-anywhere">{file.path}</span>
                  </Button>
                ) : (
                  <span className="font-mono">{file.path}</span>
                )}
              </div>
            ))}
          </details>
        </Card>
      ))}
      {data && !data.length && !pending && (
        <Card className="items-center gap-2 border-dashed px-5 py-8 text-center shadow-none">
          <FileText aria-hidden className="size-6 text-muted-foreground" />
          <p className="font-medium">No custom skills yet</p>
          {canEdit && (
            <p className="max-w-sm text-muted-foreground">
              Write a new skill here, upload a Markdown file or teach this bot a skill in Chat.
            </p>
          )}
        </Card>
      )}
      <section className="mt-3 grid grid-cols-1 gap-3">
        <div>
          <h3 className="font-semibold">Inherited skills</h3>
          <p className="mt-1 text-sm text-muted-foreground">
            {bot.display_name} gets these skills automatically. Select one to see when it applies.
          </p>
        </div>
        {inherited.error && <Notice error={inherited.error} retry={() => void inherited.refetch()} />}
        {inherited.isPending && <SkillGroupsSkeleton count={2} />}
        {inherited.data && <SkillGroups groups={inherited.data} />}
      </section>
    </section>
  )
}
