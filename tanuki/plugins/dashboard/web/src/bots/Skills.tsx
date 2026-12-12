import { useRef } from 'react'
import { useMutation, useQuery } from '@tanstack/react-query'
import { Check, FileText, Upload } from 'lucide-react'
import { Button } from '@/components/ui/button'
import { Card } from '@/components/ui/card'
import { Input } from '@/components/ui/input'
import { botPath, client, editable, keys, request, type Bot } from '../api'
import { Notice } from '../ui/Notice'
import { readSkillFile } from './skillFile'

type Skill = { name: string; description: string; files: { path: string }[] }

export const Skills = ({ bot }: { bot: Bot }) => {
  const input = useRef<HTMLInputElement>(null)
  const canUpload = editable(bot) && !bot.builtin
  const url = botPath(bot) + '/skills'
  const queryKey = keys.skills(bot.id)
  const { data, error, refetch } = useQuery({
    queryKey,
    queryFn: () => request<Skill[]>(url),
  })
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
  if (!data) {
    return <Notice error={error} loading retry={() => void refetch()} />
  }
  const pending = preview.data
  const updating = data.some((skill) => skill.name === pending?.name)
  return (
    <section className="grid grid-cols-1 gap-4 pb-6">
      <header className="grid gap-2">
        <div className="flex flex-wrap items-center justify-between gap-2">
          <h3 className="font-semibold">Custom skills</h3>
          {canUpload && (
            <>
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
                    upload.reset()
                    preview.mutate(file)
                  }
                }}
              />
              <Button
                onClick={() => input.current?.click()}
                disabled={preview.isPending || upload.isPending}
              >
                <Upload />
                {preview.isPending ? 'Reading…' : pending ? 'Choose another file' : 'Upload skill'}
              </Button>
            </>
          )}
        </div>
        <p className="text-muted-foreground wrap-anywhere">
          {bot.display_name} uses each description to decide when to load the instructions. These skills
          apply across this bot’s conversations.
        </p>
      </header>
      {canUpload && pending && (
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
      {upload.data && (
        <p role="status" className="flex items-center gap-2 text-success wrap-anywhere">
          <Check className="size-4 shrink-0" /> Saved {upload.data.name}. Changes apply from the next
          turn.
        </p>
      )}
      {data.map((skill) => (
        <Card className="gap-2 p-4 wrap-anywhere" key={skill.name}>
          <h4 className="font-semibold">{skill.name}</h4>
          <p className="text-muted-foreground">{skill.description}</p>
          <details className="mt-1 text-xs text-muted-foreground">
            <summary>{skill.files.length === 1 ? '1 file' : skill.files.length + ' files'}</summary>
            {skill.files.map((file) => (
              <p className="mt-1 font-mono" key={file.path}>
                {file.path}
              </p>
            ))}
          </details>
        </Card>
      ))}
      {!data.length && !pending && (
        <Card className="items-center gap-2 border-dashed px-5 py-8 text-center shadow-none">
          <FileText aria-hidden className="size-6 text-muted-foreground" />
          <p className="font-medium">No custom skills yet</p>
          {canUpload && (
            <p className="max-w-sm text-muted-foreground">
              Upload a Markdown file with a name and description in its YAML header, followed by the
              instructions. You can also teach this bot a skill in Chat.
            </p>
          )}
        </Card>
      )}
    </section>
  )
}
