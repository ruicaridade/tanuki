import { useId, useState } from 'react'
import { Maximize2, Minimize2 } from 'lucide-react'
import { Button } from '@/components/ui/button'
import { Label } from '@/components/ui/label'
import { Textarea } from '@/components/ui/textarea'
import { cn } from '@/lib/utils'
import { MarkdownInput } from './MarkdownInput'
import { MarkdownPreview } from './MarkdownPreview'
import { MarkdownTabs } from './MarkdownTabs'

type Props = {
  value: string
  length: number
  limit: number
  saving: boolean
  onChange: (soul: string) => void
}

export const SoulEditor = ({ value, length, limit, saving, onChange }: Props) => {
  const id = useId()
  const [expanded, setExpanded] = useState(false)
  const [mode, setMode] = useState('write')
  const preview = mode === 'preview'
  return (
    <div className="grid min-w-0 grid-cols-1 gap-2">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <MarkdownTabs label="Soul editor" mode={mode} onChange={setMode} />
        <Button
          type="button"
          size="icon-xs"
          variant="ghost"
          aria-expanded={expanded}
          aria-controls={id}
          aria-label={expanded ? 'Collapse instructions' : 'Expand instructions'}
          onClick={() => setExpanded(!expanded)}
        >
          {expanded ? <Minimize2 /> : <Maximize2 />}
        </Button>
      </div>
      <div
        id={id}
        className={cn(
          'min-w-0',
          expanded
            ? '[&_.bn-editor]:min-h-[50dvh]'
            : '[&_.bn-container]:max-h-80 [&_.bn-container]:overflow-auto',
        )}
      >
        {preview && (
          <div className={cn('rounded-lg border p-4', !expanded && 'max-h-80 overflow-auto')}>
            <MarkdownPreview>{value}</MarkdownPreview>
          </div>
        )}
        {mode === 'source' ? (
          <Label>
            Markdown source
            <Textarea
              name="soul"
              rows={expanded ? 20 : 10}
              className="resize-y font-mono text-sm leading-relaxed"
              spellCheck={false}
              value={value}
              onChange={(event) => onChange(event.target.value)}
            />
          </Label>
        ) : (
          <div hidden={preview}>
            <MarkdownInput label="Instructions" value={value} disabled={saving} onChange={onChange} />
          </div>
        )}
      </div>
      <small
        className={cn(
          'justify-self-end tabular-nums text-muted-foreground',
          length > limit && 'text-destructive',
        )}
      >
        {length.toLocaleString()} / {limit.toLocaleString()}
      </small>
    </div>
  )
}
