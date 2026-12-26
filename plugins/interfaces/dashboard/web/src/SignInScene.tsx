import type { ReactNode } from 'react'
import mark from './mark.svg'

export const SignInScene = ({ children }: { children: ReactNode }) => (
  <main className="dusk grid min-h-dvh place-items-center overflow-hidden p-5">
    <div className="relative w-full max-w-sm">
      <img
        src={mark}
        width={112}
        height={112}
        alt=""
        className="absolute -top-23 left-1/2 -translate-x-1/2"
      />
      <div className="relative grid gap-5 rounded-2xl border bg-card p-7 shadow-elevated">
        {children}
      </div>
    </div>
  </main>
)
