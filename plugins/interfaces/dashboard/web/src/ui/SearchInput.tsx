import type { ComponentProps } from 'react'
import { Search } from 'lucide-react'
import { Input } from '@/components/ui/input'
import { cn } from '@/lib/utils'
export const SearchInput = ({ className, ...props }: ComponentProps<typeof Input>) => (
  <div className={cn('relative min-w-0 flex-1', className)}>
    <Search
      aria-hidden
      className="pointer-events-none absolute top-1/2 left-3 size-4 -translate-y-1/2 text-muted-foreground"
    />
    <Input type="search" className="bg-card pl-9" {...props} />
  </div>
)
