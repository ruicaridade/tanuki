import type { ReactNode } from 'react'

export const UserMessage = ({ children }: { children: ReactNode }) => (
  <p className="mb-5 ml-auto w-fit max-w-[88%] rounded-2xl rounded-br-md bg-accent text-[0.9375rem] px-4 py-3 leading-relaxed whitespace-pre-wrap wrap-anywhere">
    {children}
  </p>
)
