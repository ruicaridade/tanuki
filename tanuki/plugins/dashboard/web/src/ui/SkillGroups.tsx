import { BookOpen, ChevronDown, LockKeyhole, Package, Puzzle } from 'lucide-react'
import { label } from '@/api'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { Card } from '@/components/ui/card'
import {
  Popover,
  PopoverContent,
  PopoverDescription,
  PopoverHeader,
  PopoverTitle,
  PopoverTrigger,
} from '@/components/ui/popover'
import { Skeleton } from '@/components/ui/skeleton'
import { identities } from '@/extensions/identities'
import { Loading } from './Loading'

export type SkillGroup = {
  plugin: string | null
  title: string | null
  scope: 'all' | 'connected'
  skills: { name: string; description: string }[]
}

export const sourceName = (group: SkillGroup) =>
  group.title ?? (group.plugin ? label(group.plugin) : 'Built-in skills')

export const SkillGroups = ({ groups }: { groups: SkillGroup[] }) => (
  <Card className="divide-y gap-0 py-0 shadow-xs">
    {groups.map((group) => {
      const Icon = group.title
        ? Package
        : group.plugin
          ? (identities[group.plugin]?.icon ?? Puzzle)
          : BookOpen
      return (
        <div key={group.skills[0]?.name} className="grid min-w-0 gap-3 p-4 sm:p-5">
          <div className="flex items-center gap-2">
            <Icon className="size-4 shrink-0 text-muted-foreground" aria-hidden />
            <div className="flex min-w-0 flex-wrap items-center gap-2">
              <h3 className="font-semibold wrap-anywhere">{sourceName(group)}</h3>
              <Badge variant="secondary">
                {group.scope === 'connected' ? 'Connected bots only' : 'All bots'}
              </Badge>
            </div>
            <LockKeyhole
              className="ml-auto size-4 shrink-0 text-muted-foreground"
              aria-label="Read only"
            />
          </div>
          <div className="flex flex-wrap gap-2">
            {group.skills.map((skill) => (
              <Popover key={skill.name}>
                <PopoverTrigger asChild>
                  <Button
                    variant="outline"
                    size="sm"
                    className="h-auto max-w-full py-1.5 whitespace-normal shadow-none"
                  >
                    <span className="wrap-anywhere">{skill.name}</span>
                    <ChevronDown className="size-3 text-muted-foreground" />
                  </Button>
                </PopoverTrigger>
                <PopoverContent
                  aria-label={skill.name}
                  align="start"
                  collisionPadding={12}
                  className="max-h-[var(--radix-popover-content-available-height)] w-80 max-w-[calc(100vw-1.5rem)] overflow-y-auto wrap-anywhere"
                >
                  <PopoverHeader>
                    <PopoverTitle>{skill.name}</PopoverTitle>
                    <PopoverDescription className="leading-relaxed">
                      {skill.description}
                    </PopoverDescription>
                  </PopoverHeader>
                </PopoverContent>
              </Popover>
            ))}
          </div>
        </div>
      )
    })}
  </Card>
)

export const SkillGroupsSkeleton = ({ count }: { count: number }) => (
  <Loading label="skill sources" count={count} className="divide-y rounded-xl border bg-card shadow-xs">
    <div className="grid gap-3 p-4 sm:p-5">
      <div className="flex h-5 items-center gap-2">
        <Skeleton className="size-4" />
        <Skeleton className="h-4 w-28" />
        <Skeleton className="h-5 w-16 rounded-full" />
        <Skeleton className="ml-auto size-4" />
      </div>
      <div className="flex gap-2">
        <Skeleton className="h-8 w-32" />
        <Skeleton className="h-8 w-24" />
      </div>
    </div>
  </Loading>
)
