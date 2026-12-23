import remarkBreaks from 'remark-breaks'
import remarkGfm from 'remark-gfm'
import { Markdown } from '@/ui/Markdown'

export const MarkdownPreview = ({ children }: { children: string }) => (
  <div className="prose prose-sm max-w-none overflow-x-auto dark:prose-invert wrap-anywhere prose-pre:bg-muted prose-pre:text-foreground">
    {children.trim() ? (
      <Markdown remarkPlugins={[remarkGfm, remarkBreaks]}>{children}</Markdown>
    ) : (
      <p>Nothing to preview yet.</p>
    )}
  </div>
)
