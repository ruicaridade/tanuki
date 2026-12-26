import type { ReactNode } from 'react'

export const PropertyGroup = ({ title, children }: { title: string; children: ReactNode }) => (
  <section className="grid grid-cols-1 gap-1 border-t py-4 first:border-t-0 first:pt-0">
    <h3 className="mb-1 text-xs font-medium text-muted-foreground">{title}</h3>
    {children}
  </section>
)

export const Property = ({ name, children }: { name: string; children: ReactNode }) => (
  <div className="grid min-h-7 grid-cols-[5.5rem_minmax(0,1fr)] items-center gap-2">
    <span className="text-xs text-muted-foreground">{name}</span>
    <div className="min-w-0">{children}</div>
  </div>
)

export const propertyControl =
  '-ml-2 h-7 w-auto max-w-full rounded-full border-transparent bg-transparent px-2 font-medium hover:border-transparent hover:bg-accent disabled:bg-transparent disabled:text-foreground'
