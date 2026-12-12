import { lazy, Suspense, type ReactNode } from 'react'
import type { Options } from 'react-markdown'
const Renderer = lazy(() => import('react-markdown'))
const renderers = {
  img: ({ alt }: { alt?: string }) => <span>{alt}</span>,
  a: ({ href, children }: { href?: string; children?: ReactNode }) =>
    href && /^https?:\/\//i.test(href) ? (
      <a href={href} target="_blank" rel="noopener noreferrer">
        {children}
      </a>
    ) : (
      <span>{children}</span>
    ),
}
export const Markdown = ({
  children,
  remarkPlugins,
}: { children: string } & Pick<Options, 'remarkPlugins'>) => (
  <Suspense
    fallback={<div className="whitespace-pre-wrap wrap-anywhere leading-relaxed">{children}</div>}
  >
    <Renderer skipHtml components={renderers} remarkPlugins={remarkPlugins}>
      {children}
    </Renderer>
  </Suspense>
)
