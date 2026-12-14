import { useState } from 'react'
import {
  BlockNoteEditor,
  BlockNoteSchema,
  createHeadingBlockSpec,
  defaultBlockSpecs,
  defaultStyleSpecs,
} from '@blocknote/core'
import {
  BasicTextStyleButton,
  BlockNoteViewEditor,
  BlockTypeSelect,
  CreateLinkButton,
  FormattingToolbar,
} from '@blocknote/react'
import { BlockNoteView } from '@blocknote/shadcn'
import '@blocknote/shadcn/style.css'
import remarkBreaks from 'remark-breaks'
import remarkGfm from 'remark-gfm'
import remarkParse from 'remark-parse'
import { unified } from 'unified'
import { cn } from '@/lib/utils'
import { Label } from '@/components/ui/label'
import { Textarea } from '@/components/ui/textarea'

const { paragraph, bulletListItem, numberedListItem, checkListItem, codeBlock, divider, quote, table } =
  defaultBlockSpecs
const { bold, italic, strike, code } = defaultStyleSpecs
const schema = BlockNoteSchema.create({
  blockSpecs: {
    paragraph,
    heading: createHeadingBlockSpec({ levels: [1, 2, 3, 4, 5, 6], allowToggleHeadings: false }),
    bulletListItem,
    numberedListItem,
    checkListItem,
    codeBlock,
    divider,
    quote,
    table,
  },
  styleSpecs: { bold, italic, strike, code },
})

const parser = unified().use(remarkParse).use(remarkGfm).use(remarkBreaks)
const structure = (markdown: string) =>
  JSON.stringify(parser.runSync(parser.parse(markdown)), (key, value) =>
    key === 'position' || key === 'spread' ? undefined : value,
  )

const createEditor = (source: string, label: string) => {
  try {
    const editor = BlockNoteEditor.create({
      schema,
      domAttributes: { editor: { role: 'textbox', 'aria-label': label, 'aria-multiline': 'true' } },
    })
    if (source.trim()) {
      const blocks = editor.tryParseMarkdownToBlocks(source)
      editor.transact((transaction) => {
        transaction.setMeta('addToHistory', false)
        editor.replaceBlocks(editor.document, blocks)
      })
    }
    const initial = editor.blocksToMarkdownLossy()
    if (structure(initial) !== structure(source)) {
      return null
    }
    return { editor, initial, source }
  } catch {
    return null
  }
}

type Props = {
  label: string
  value: string
  disabled: boolean
  onChange: (markdown: string) => void
}

export const MarkdownEditor = ({ label, value, disabled, onChange }: Props) => {
  const [session] = useState(() => createEditor(value, label))
  if (!session) {
    return (
      <Label>
        {label}
        <span className="text-xs font-normal text-muted-foreground">
          This file uses formatting the rich editor can’t preserve. You can edit its Markdown here.
        </span>
        <Textarea
          rows={14}
          className="min-h-64 resize-y font-mono text-sm leading-6"
          value={value}
          onChange={(event) => onChange(event.target.value)}
        />
      </Label>
    )
  }
  const { editor, initial, source } = session
  return (
    <div className="grid min-w-0 grid-cols-1 gap-2">
      <div className="flex flex-wrap items-center justify-between gap-1">
        <span className="text-sm font-medium">{label}</span>
        <span className="text-xs text-muted-foreground">Type / to insert a block</span>
      </div>
      <BlockNoteView
        editor={editor}
        editable={!disabled}
        renderEditor={false}
        formattingToolbar={false}
        emojiPicker={false}
        className={cn(
          'min-h-80 rounded-lg border border-input bg-background shadow-xs focus-within:border-ring focus-within:ring-2 focus-within:ring-ring/30',
          '[--bn-colors-editor-background:var(--background)]! [--bn-colors-editor-text:var(--foreground)]!',
          '[&_.bn-editor]:min-h-64 [&_.bn-editor]:py-4 [&_.bn-editor]:pr-4! [&_.bn-editor]:font-sans! [&_.bn-editor]:text-base! md:[&_.bn-editor]:text-sm!',
          '[&_h1]:text-2xl! [&_h2]:text-xl! [&_h3]:text-lg! [&_a]:text-primary!',
          '[&_.bn-toolbar]:sticky [&_.bn-toolbar]:top-0 [&_.bn-toolbar]:z-10 [&_.bn-toolbar]:flex-wrap [&_.bn-toolbar]:rounded-b-none [&_.bn-toolbar]:border-0 [&_.bn-toolbar]:border-b [&_.bn-toolbar]:shadow-none',
        )}
        onChange={() => {
          const markdown = editor.blocksToMarkdownLossy()
          onChange(markdown === initial ? source : markdown)
        }}
      >
        <FormattingToolbar>
          <BlockTypeSelect />
          <BasicTextStyleButton basicTextStyle="bold" />
          <BasicTextStyleButton basicTextStyle="italic" />
          <BasicTextStyleButton basicTextStyle="strike" />
          <BasicTextStyleButton basicTextStyle="code" />
          <CreateLinkButton />
        </FormattingToolbar>
        <BlockNoteViewEditor />
      </BlockNoteView>
    </div>
  )
}
