import type { ComponentProps } from 'react'
import { cn } from '@/lib/utils'

export const Skeleton = ({ className, ...props }: ComponentProps<'div'>) => (
  <div
    data-slot="skeleton"
    aria-hidden
    className={cn('rounded-md bg-foreground/10 motion-safe:animate-pulse', className)}
    {...props}
  />
)
