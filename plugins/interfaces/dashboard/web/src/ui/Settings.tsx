import type { ComponentProps, ReactNode } from 'react'
import { cn } from '@/lib/utils'

export const settingsLayout = 'mx-auto grid w-full max-w-3xl grid-cols-1 gap-9'

export const settingsCard =
  'grid min-w-0 grid-cols-1 rounded-xl border bg-card *:border-border [&>*+*]:border-t'

type SectionProps = {
  title?: ReactNode
  description?: ReactNode
  action?: ReactNode
  children: ReactNode
}

export const SettingsSection = ({ title, description, action, children }: SectionProps) => (
  <section className="grid min-w-0 grid-cols-1 gap-3">
    {(title || action) && (
      <header className="flex flex-wrap items-end justify-between gap-x-4 gap-y-2">
        <div className="min-w-0">
          {title && <h2 className="flex items-center gap-2 text-base">{title}</h2>}
          {description && (
            <div className="mt-0.5 max-w-prose leading-relaxed text-muted-foreground">{description}</div>
          )}
        </div>
        {action && <div className="flex shrink-0 items-center gap-2">{action}</div>}
      </header>
    )}
    {children}
  </section>
)

export const SettingsCard = ({ className, ...props }: ComponentProps<'div'>) => (
  <div className={cn(settingsCard, className)} {...props} />
)

type RowProps = {
  icon?: ReactNode
  title: ReactNode
  description?: ReactNode
  className?: string
  children?: ReactNode
}

export const settingsRow = 'flex min-h-15 min-w-0 items-center gap-3.5 px-4 py-3'

export const SettingsRow = ({ icon, title, description, className, children }: RowProps) => (
  <div className={cn(settingsRow, className)}>
    {icon}
    <div className="min-w-0 flex-1">
      <div className="font-medium wrap-anywhere">{title}</div>
      {description && (
        <div className="mt-0.5 text-xs leading-relaxed wrap-anywhere text-muted-foreground">
          {description}
        </div>
      )}
    </div>
    {children && <div className="flex shrink-0 items-center gap-2">{children}</div>}
  </div>
)

type EmptyProps = { icon: ReactNode; title: string; children?: ReactNode }

export const EmptyState = ({ icon, title, children }: EmptyProps) => (
  <div className="grid justify-items-center gap-1.5 rounded-xl border border-dashed px-5 py-10 text-center text-muted-foreground [&>svg]:mb-1.5 [&>svg]:size-6 [&>svg]:stroke-[1.5]">
    {icon}
    <p className="font-medium text-foreground">{title}</p>
    {children && <div className="max-w-sm leading-relaxed">{children}</div>}
  </div>
)
