import type { ReactNode } from 'react'

export const UserMessage = ({ children }: { children: ReactNode }) => (
  <p className="mb-5 ml-auto w-fit max-w-[88%] rounded-2xl rounded-br-md bg-secondary px-3.5 py-2 text-base leading-relaxed whitespace-pre-wrap wrap-anywhere">
    {children}
  </p>
)
