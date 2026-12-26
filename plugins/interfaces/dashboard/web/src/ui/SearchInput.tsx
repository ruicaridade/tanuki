import type { ComponentProps } from 'react'
import { Search } from 'lucide-react'
import { Input } from '@/components/ui/input'
import { cn } from '@/lib/utils'
export const SearchInput = ({ className, ...props }: ComponentProps<typeof Input>) => (
  <div className={cn('relative min-w-0 flex-1', className)}>
    <Search
      aria-hidden
      className="pointer-events-none absolute top-1/2 left-2.5 size-3.5 -translate-y-1/2 text-muted-foreground"
    />
    <Input type="search" data-page-search className="rounded-full pl-8" {...props} />
  </div>
)
