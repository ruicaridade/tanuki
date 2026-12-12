import { lazy, Suspense, type ComponentProps } from 'react'
import { Notice } from '@/ui/Notice'

const MarkdownEditor = lazy(() =>
  import('./MarkdownEditor').then((module) => ({ default: module.MarkdownEditor })),
)

export const MarkdownInput = (props: ComponentProps<typeof MarkdownEditor>) => (
  <Suspense
    fallback={
      <div className="min-h-64">
        <Notice loading />
      </div>
    }
  >
    <MarkdownEditor {...props} />
  </Suspense>
)
