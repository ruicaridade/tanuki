import { lazy, Suspense, type ComponentProps } from 'react'
import { EditorSkeleton } from './EditorSkeleton'

const MarkdownEditor = lazy(() =>
  import('./MarkdownEditor').then((module) => ({ default: module.MarkdownEditor })),
)

export const MarkdownInput = (props: ComponentProps<typeof MarkdownEditor>) => (
  <Suspense fallback={<EditorSkeleton label={props.label} />}>
    <MarkdownEditor {...props} />
  </Suspense>
)
