import type { ReactNode } from 'react'

export const UserMessage = ({ children }: { children: ReactNode }) => (
  <p className="mt-4 mb-3 ml-auto w-fit max-w-[88%] rounded-xl rounded-br-sm bg-primary/10 px-4 py-3 leading-relaxed whitespace-pre-wrap wrap-anywhere">
    {children}
  </p>
)
