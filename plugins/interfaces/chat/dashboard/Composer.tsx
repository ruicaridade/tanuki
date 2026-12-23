import { useEffect, useRef, useState } from 'react'
import {
  ArrowUp,
  ArrowUpRight,
  Brain,
  ChevronDown,
  Maximize2,
  Minimize2,
  Square,
  Zap,
} from 'lucide-react'
import { editable, modelName, type Bot, type Workspace } from '@/api'
import { Button } from '@/components/ui/button'
import { Popover, PopoverContent, PopoverTrigger } from '@/components/ui/popover'
import { Textarea } from '@/components/ui/textarea'
import { cn } from '@/lib/utils'
import { href } from '@/navigation'

type Props = {
  bot: Bot
  workspace: Workspace
  draft: string
  onDraft: (text: string) => void
  onSend: () => void
  onStop: () => void
  stopping: boolean
  loading: boolean
  sending: boolean
  waiting: boolean
  needsInput: boolean
}

const focusOnTyping = (event: KeyboardEvent, editor: HTMLTextAreaElement) => {
  if (
    event.defaultPrevented ||
    event.isComposing ||
    event.metaKey ||
    ((event.ctrlKey || event.altKey) && !event.getModifierState('AltGraph')) ||
    Array.from(event.key).length !== 1 ||
    editor.disabled ||
    editor.readOnly ||
    document.querySelector(
      'dialog[open], [role="dialog"], [role="alertdialog"], [role="menu"], [role="listbox"]',
    )
  ) {
    return
  }
  const target = event.target
  if (
    target instanceof HTMLElement &&
    (target.isContentEditable ||
      target.closest('input, textarea, select, [role="textbox"], [role="combobox"]') ||
      (event.key === ' ' && target.closest('button, summary, [role="button"], [role="switch"]')))
  ) {
    return
  }
  editor.focus({ preventScroll: true })
}

export const Composer = ({
  bot,
  workspace,
  draft,
  onDraft,
  onSend,
  onStop,
  stopping,
  loading,
  sending,
  waiting,
  needsInput,
}: Props) => {
  const editor = useRef<HTMLTextAreaElement>(null)
  const [expanded, setExpanded] = useState(false)
  const disabled = loading || sending || waiting || !draft.trim()
  const deep = bot.config.thinking === 'deep'
  const Thinking = deep ? Brain : Zap
  const model = modelName(workspace, bot)
  const thinking = deep ? 'Deep' : 'Fast'
  const resize = expanded ? 'Collapse composer' : 'Expand composer'
  useEffect(() => {
    const field = editor.current
    if (!field) {
      return
    }
    const handleKeyDown = (event: KeyboardEvent) => focusOnTyping(event, field)
    window.addEventListener('keydown', handleKeyDown)
    return () => window.removeEventListener('keydown', handleKeyDown)
  }, [])
  useEffect(() => {
    if (
      !loading &&
      !sending &&
      matchMedia('(pointer: fine)').matches &&
      document.activeElement === document.body
    ) {
      editor.current?.focus({ preventScroll: true })
    }
  }, [loading, sending])

  return (
    <form
      className="mx-auto grid max-w-3xl gap-2 rounded-3xl border bg-card p-2.5 shadow-lg shadow-foreground/5 transition-colors focus-within:border-ring/50 dark:bg-muted"
      onSubmit={(event) => {
        event.preventDefault()
        if (!disabled) {
          onSend()
          setExpanded(false)
        }
      }}
    >
      <Textarea
        className={cn(
          'field-sizing-content max-h-[30dvh] min-h-14 resize-none border-0 px-2.5 py-1.5 leading-relaxed shadow-none focus-visible:ring-0 md:text-base dark:bg-transparent',
          expanded && 'h-[50dvh] max-h-none',
        )}
        ref={editor}
        rows={2}
        aria-label="Message"
        placeholder={(needsInput ? 'Reply to ' : 'Message ') + bot.display_name + '…'}
        maxLength={50000}
        value={draft}
        readOnly={sending}
        disabled={loading}
        onChange={(event) => onDraft(event.target.value)}
        onKeyDown={(event) => {
          if (event.key === 'Enter' && !event.shiftKey && !event.nativeEvent.isComposing) {
            event.preventDefault()
            event.currentTarget.form?.requestSubmit()
          }
        }}
      />
      <div className="flex min-w-0 items-center gap-1 text-muted-foreground">
        <Button
          type="button"
          variant="ghost"
          size="icon-sm"
          aria-label={resize}
          title={resize}
          onClick={() => {
            setExpanded(!expanded)
            editor.current?.focus({ preventScroll: true })
          }}
        >
          {expanded ? <Minimize2 /> : <Maximize2 />}
        </Button>
        <span className="hidden text-xs @xl:inline pointer-coarse:invisible">
          Shift + Enter for a new line
        </span>
        <Popover>
          <PopoverTrigger asChild>
            <Button
              type="button"
              variant="ghost"
              size="sm"
              className="ml-auto min-w-0 shrink gap-1.5 rounded-full text-xs @md:text-sm"
              aria-label={model + ', ' + thinking + ' thinking'}
            >
              <span className="truncate">{model}</span>
              <Thinking className="size-3.5" />
              <span className="hidden @sm:inline">{thinking}</span>
              <ChevronDown className="size-3.5" />
            </Button>
          </PopoverTrigger>
          <PopoverContent
            side="top"
            align="end"
            collisionPadding={12}
            aria-label="Bot settings"
            className="grid gap-3 rounded-2xl text-sm"
          >
            <strong className="truncate">{bot.display_name}</strong>
            <dl className="grid grid-cols-[auto_1fr] gap-x-4 gap-y-2">
              <dt className="text-muted-foreground">Model</dt>
              <dd className="text-right wrap-anywhere">{model}</dd>
              <dt className="text-muted-foreground">Thinking</dt>
              <dd className="text-right">{thinking}</dd>
            </dl>
            <Button variant="secondary" size="sm" asChild>
              <a href={href('bots', bot.name)}>
                {editable(bot) && !bot.builtin ? 'Edit bot settings' : 'View bot profile'}
                <ArrowUpRight />
              </a>
            </Button>
          </PopoverContent>
        </Popover>
        {waiting ? (
          <Button
            key="stop"
            type="button"
            className="rounded-full"
            size="icon"
            aria-label={'Stop ' + bot.display_name}
            title={'Stop ' + bot.display_name}
            disabled={stopping}
            onClick={onStop}
          >
            <Square className="size-3.5 fill-current" />
          </Button>
        ) : (
          <Button
            key="send"
            className="rounded-full disabled:bg-secondary disabled:text-muted-foreground"
            size="icon"
            aria-label="Send message"
            title="Send message (Enter)"
            disabled={disabled}
          >
            <ArrowUp className="size-5" />
          </Button>
        )}
      </div>
    </form>
  )
}
