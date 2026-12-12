import { lazy, Suspense, useEffect, useMemo, useRef, useState } from 'react'
import remarkBreaks from 'remark-breaks'
import remarkGfm from 'remark-gfm'
import { useMutation, useQuery } from '@tanstack/react-query'
import { ArrowLeft, Check, CodeXml, Eye, Pencil } from 'lucide-react'
import { Button } from '@/components/ui/button'
import { Card } from '@/components/ui/card'
import { Input } from '@/components/ui/input'
import { Label } from '@/components/ui/label'
import { Tabs, TabsList, TabsTrigger } from '@/components/ui/tabs'
import { Textarea } from '@/components/ui/textarea'
import { Dialog } from '@/ui/Dialog'
import { Markdown } from '@/ui/Markdown'
import { Notice } from '@/ui/Notice'
import { ApiError, base, botPath, client, keys, request, type Bot } from '../api'
import { manifestPath, maxBytes, manifestHeader, parseHeader, validateManifest } from './skillDocument'
import type { Skill } from './Skills'

const MarkdownEditor = lazy(() =>
  import('./MarkdownEditor').then((module) => ({ default: module.MarkdownEditor })),
)

type FileDetail = { text: string; version: string }
export type SkillTarget = { name: string; path: string }
export type SkillDraft = SkillTarget & { original: FileDetail; text: string }
type Props = {
  bot: Bot
  target: SkillTarget
  draft?: SkillDraft
  onClose: (saved?: Skill) => void
  onChange: (draft?: SkillDraft) => void
}
const empty: FileDetail = { text: '---\nname: ""\ndescription: ""\n---\n', version: 'new' }
const filePath = (bot: Bot, name: string, path: string) =>
  base + botPath(bot) + '/skills/' + encodeURIComponent(name) + '/file?path=' + encodeURIComponent(path)

export const SkillEditor = (props: Props) => {
  const { bot, target, draft, onClose } = props
  const { data, error, refetch } = useQuery({
    queryKey: [...keys.skills(bot.id), target.name, target.path],
    queryFn: () => request<FileDetail>(filePath(bot, target.name, target.path)),
    enabled: Boolean(target.name) && !draft,
    gcTime: 0,
    staleTime: Infinity,
  })
  const original = draft?.original ?? (target.name ? data : empty)
  if (!original) {
    return (
      <div>
        <Button variant="ghost" onClick={() => onClose()}>
          <ArrowLeft /> All skills
        </Button>
        <Notice loading error={error} retry={() => void refetch()} />
      </div>
    )
  }
  return <Editor {...props} original={original} />
}

const Editor = ({
  bot,
  target,
  draft,
  original,
  onChange,
  onClose,
}: Props & { original: FileDetail }) => {
  const manifest = target.path === manifestPath
  const markdown = /\.(md|markdown)$/i.test(target.path)
  const [text, setText] = useState(draft?.text ?? original.text)
  const [mode, setMode] = useState('write')
  const [discard, setDiscard] = useState(false)
  const dirty = text !== original.text
  const form = useRef<HTMLFormElement>(null)
  useEffect(() => {
    form.current?.scrollIntoView({ block: 'start' })
  }, [])
  const prefix = manifest ? manifestHeader(text) : ''
  const document = useMemo(() => {
    if (!manifest) {
      return
    }
    try {
      return parseHeader(prefix)
    } catch (error) {
      return error instanceof Error ? error : new Error('Check the YAML header.')
    }
  }, [prefix, manifest])
  const skill = document instanceof Error ? undefined : document
  const save = useMutation({
    gcTime: 0,
    mutationFn: async () => {
      const name = manifest ? validateManifest(text, target.name).name : target.name
      if (new Blob([text]).size > maxBytes) {
        throw new Error('Skill files must be 5 MB or smaller.')
      }
      return request<Skill>(filePath(bot, name, target.path), 'PUT', { text, version: original.version })
    },
    onSuccess: async (saved) => {
      client.setQueryData<Skill[]>(keys.skills(bot.id), (previous) =>
        [...(previous ?? []).filter((item) => item.name !== saved.name), saved].sort((left, right) =>
          left.name.localeCompare(right.name),
        ),
      )
      onClose(saved)
      await client.invalidateQueries({ queryKey: keys.skills(bot.id), exact: true })
    },
  })
  const change = (value: string) => {
    if (save.error) {
      save.reset()
    }
    setText(value)
    onChange(value === original.text ? undefined : { ...target, original, text: value })
  }
  const cancel = () => (dirty ? setDiscard(true) : onClose())
  useEffect(() => {
    if (!dirty) {
      return
    }
    const warn = (event: BeforeUnloadEvent) => event.preventDefault()
    window.addEventListener('beforeunload', warn)
    return () => window.removeEventListener('beforeunload', warn)
  }, [dirty])
  const raw = mode === 'source' || !markdown || document instanceof Error
  const body = text.slice(prefix.length)
  const editHeader = (field: 'description' | 'name' | 'when_to_use', value: string) => {
    if (!skill) {
      return
    }
    try {
      change(skill.update(field, value) + body)
    } catch {
      setMode('source')
    }
  }
  return (
    <form
      ref={form}
      className="grid min-w-0 scroll-mt-20 grid-cols-1 gap-4 pb-5 [&_textarea]:font-normal [&_input]:font-normal"
      onSubmit={(event) => {
        event.preventDefault()
        if (dirty && !save.isPending) {
          save.mutate()
        }
      }}
      onKeyDown={(event) => {
        if ((event.metaKey || event.ctrlKey) && event.key === 's') {
          event.preventDefault()
          event.currentTarget.requestSubmit()
        }
      }}
    >
      <header className="flex flex-wrap items-center justify-between gap-3">
        <div className="flex min-w-0 items-center gap-2">
          <Button
            type="button"
            size="icon-sm"
            variant="ghost"
            aria-label="Back to skills"
            onClick={cancel}
            disabled={save.isPending}
          >
            <ArrowLeft />
          </Button>
          <h3 className="truncate font-semibold">
            {target.name || 'New skill'}
            {!manifest && ' / ' + target.path}
          </h3>
        </div>
        {markdown && (
          <Tabs value={mode} onValueChange={setMode}>
            <TabsList aria-label="Skill editor">
              <TabsTrigger value="write">
                <Pencil /> Write
              </TabsTrigger>
              <TabsTrigger value="preview">
                <Eye /> Preview
              </TabsTrigger>
              <TabsTrigger value="source">
                <CodeXml /> Source
              </TabsTrigger>
            </TabsList>
          </Tabs>
        )}
      </header>
      {skill?.disabled && (
        <p className="text-sm text-muted-foreground">
          Automatic invocation is disabled in the YAML header.
        </p>
      )}
      {mode === 'preview' && !raw && (
        <Card className="min-h-72 gap-4 p-5">
          {skill && (
            <header className="grid gap-1 border-b pb-4 wrap-anywhere">
              <h4 className="font-semibold">{skill.name || 'Untitled skill'}</h4>
              <p className="text-sm text-muted-foreground">
                {[skill.description, skill.when].filter(Boolean).join(' ')}
              </p>
            </header>
          )}
          <div className="prose prose-sm max-w-none overflow-x-auto dark:prose-invert wrap-anywhere prose-pre:bg-muted prose-pre:text-foreground">
            {body.trim() ? (
              <Markdown remarkPlugins={[remarkGfm, remarkBreaks]}>{body}</Markdown>
            ) : (
              <p>Nothing to preview yet.</p>
            )}
          </div>
        </Card>
      )}
      <fieldset
        className="grid min-w-0 grid-cols-1 gap-4"
        hidden={mode === 'preview' && !raw}
        disabled={save.isPending}
      >
        <legend className="sr-only">Skill details</legend>
        {document instanceof Error && <Notice error={document} />}
        {!raw && skill && (
          <>
            {!target.name && (
              <Label>
                Skill name
                <Input
                  placeholder="weekly-brief"
                  autoComplete="off"
                  value={skill.name}
                  maxLength={64}
                  onChange={(event) => editHeader('name', event.target.value)}
                />
                <span className="text-xs font-normal text-muted-foreground">
                  Use lowercase letters, numbers and hyphens.
                </span>
              </Label>
            )}
            <Label>
              Description
              <Textarea
                rows={2}
                value={skill.description}
                placeholder="Use when someone asks for…"
                onChange={(event) => editHeader('description', event.target.value)}
              />
              <span className="text-xs font-normal text-muted-foreground">
                {bot.display_name} uses this to decide when to load the skill.
              </span>
            </Label>
            {skill.when !== undefined && (
              <Label>
                When to use
                <Textarea
                  rows={2}
                  value={skill.when}
                  onChange={(event) => editHeader('when_to_use', event.target.value)}
                />
              </Label>
            )}
          </>
        )}
        {raw ? (
          <Label>
            {target.path}
            <Textarea
              rows={14}
              className="min-h-64 scroll-mb-24 resize-y font-mono text-sm leading-6"
              value={text}
              spellCheck={false}
              onChange={(event) => change(event.target.value)}
            />
          </Label>
        ) : (
          <Suspense
            fallback={
              <div className="min-h-64">
                <Notice loading />
              </div>
            }
          >
            <MarkdownEditor
              label={manifest ? 'Instructions' : target.path}
              value={body}
              disabled={save.isPending}
              onChange={(value) => change(prefix + value)}
            />
          </Suspense>
        )}
      </fieldset>
      {save.error instanceof ApiError && save.error.status === 409 && !target.name ? (
        <p role="alert" className="text-destructive">
          That skill already exists. Choose a different name or edit the existing skill.
        </p>
      ) : (
        save.error && <Notice error={save.error} />
      )}
      <footer className="sticky bottom-0 z-10 flex flex-wrap items-center justify-end gap-2 border-t bg-background py-3">
        <span className="mr-auto text-xs text-muted-foreground" role="status">
          {dirty ? 'Unsaved changes' : target.name ? 'Changes apply from the next turn.' : ''}
        </span>
        <Button type="button" variant="ghost" disabled={save.isPending} onClick={cancel}>
          Cancel
        </Button>
        <Button type="submit" disabled={!dirty || save.isPending}>
          <Check />
          {save.isPending ? 'Saving…' : target.name ? 'Save changes' : 'Create skill'}
        </Button>
      </footer>
      {discard && (
        <Dialog title="Discard unsaved changes?" onClose={() => setDiscard(false)}>
          <p className="text-sm text-muted-foreground">
            Your edits to {target.name || 'this new skill'} will be lost.
          </p>
          <div className="mt-5 flex flex-wrap justify-end gap-2">
            <Button type="button" variant="outline" onClick={() => setDiscard(false)}>
              Keep editing
            </Button>
            <Button type="button" variant="destructive" onClick={() => onClose()}>
              Discard changes
            </Button>
          </div>
        </Dialog>
      )}
    </form>
  )
}
