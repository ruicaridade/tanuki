import { useEffect, useRef, useState } from 'react'
import { ArrowUp, Maximize2, Minimize2, Square } from 'lucide-react'
import type { Bot } from '@/api'
import { Button } from '@/components/ui/button'
import { Textarea } from '@/components/ui/textarea'
import { cn } from '@/lib/utils'

type Props = {
  bot: Bot
  placeholder: string
  draft: string
  onDraft: (text: string) => void
  onSend: () => void
  onStop: () => void
  stopping: boolean
  loading: boolean
  sending: boolean
  working: boolean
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
  placeholder,
  draft,
  onDraft,
  onSend,
  onStop,
  stopping,
  loading,
  sending,
  working,
}: Props) => {
  const editor = useRef<HTMLTextAreaElement>(null)
  const [expanded, setExpanded] = useState(false)
  const disabled = loading || sending || !draft.trim()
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
      className="mx-auto grid max-w-[44rem] gap-1 rounded-2xl border border-input bg-card p-2 shadow-panel transition-colors focus-within:border-muted-foreground/50"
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
          'field-sizing-content max-h-[30dvh] min-h-14 resize-none border-0 bg-transparent px-2 py-1.5 disabled:bg-transparent md:text-base',
          expanded && 'h-[50dvh] max-h-none',
        )}
        ref={editor}
        data-captures-typing
        rows={2}
        aria-label="Message"
        placeholder={placeholder}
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
        <div className="ml-auto flex items-center gap-1">
          {working && (
            <Button
              type="button"
              variant="secondary"
              size="icon-sm"
              aria-label={'Stop ' + bot.display_name}
              title={'Stop ' + bot.display_name}
              disabled={stopping}
              onClick={onStop}
            >
              <Square className="size-3.5 fill-current" />
            </Button>
          )}
          <Button
            className="disabled:bg-secondary disabled:text-muted-foreground"
            size="icon-sm"
            aria-label="Send message"
            title="Send message (Enter)"
            disabled={disabled}
          >
            <ArrowUp className="size-4" />
          </Button>
        </div>
      </div>
    </form>
  )
}
