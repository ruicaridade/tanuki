import { PackagesSkeleton } from './PackagesSkeleton'
import { Skeleton } from '@/components/ui/skeleton'
import { BookOpen, LockKeyhole, PackagePlus } from 'lucide-react'
import { useState } from 'react'
import { Button } from '@/components/ui/button'
import { Card } from '@/components/ui/card'
import { Notice } from '@/ui/Notice'
import { useLibrary } from './api'
import { PackageDialog } from './PackageDialog'
import { PackageCard } from './PackageCard'

export const SystemSkills = () => {
  const [installing, setInstalling] = useState(false)
  const query = useLibrary()
  const library = query.data
  if (!library && query.error) {
    return <Notice error={query.error} retry={() => void query.refetch()} />
  }
  return (
    <div className="mx-auto grid max-w-4xl grid-cols-1 gap-6">
      <header className="flex flex-wrap items-center justify-between gap-3">
        <h1>System skills</h1>
        <Button disabled={!library} onClick={() => setInstalling(true)}>
          <PackagePlus />
          Install plugin
        </Button>
      </header>
      <p className="max-w-2xl text-sm leading-relaxed text-muted-foreground">
        Enabled skills are available to every bot in this deployment on its next turn. Bots use each
        description to decide when to load the instructions.
      </p>
      {query.error && <Notice error={query.error} retry={() => void query.refetch()} />}
      <Card className="gap-3 p-4 shadow-xs sm:p-5">
        <div className="flex items-center gap-2">
          <BookOpen className="size-4" aria-hidden />
          <h2>Included with this deployment</h2>
          <LockKeyhole className="ml-auto size-4 text-muted-foreground" aria-label="Read only" />
        </div>
        <div className="flex flex-wrap gap-2">
          {!library && <Skeleton className="h-7 w-36" />}
          {library?.shared.map((name) => (
            <span
              key={name}
              className="rounded-md bg-muted px-2.5 py-1 text-sm font-medium wrap-anywhere"
            >
              {name}
            </span>
          ))}
        </div>
      </Card>
      {!library ? (
        <PackagesSkeleton />
      ) : (
        <section className="grid grid-cols-1 gap-4">
          <div>
            <h2>GitHub plugins</h2>
            <p className="mt-1 text-sm leading-relaxed text-muted-foreground">
              Updates keep your selections. New skills start disabled. Enabled skills take priority over
              bot skills with the same name.
            </p>
          </div>
          {!library.packages.length && (
            <Card className="items-center gap-2 border-dashed px-5 py-10 text-center shadow-none">
              <PackagePlus className="size-6 text-muted-foreground" aria-hidden />
              <p className="font-medium">No plugins installed</p>
              <p className="max-w-sm text-sm text-muted-foreground">
                Install a Claude Code or Codex plugin from GitHub, then choose the skills your bots can
                use.
              </p>
            </Card>
          )}
          {library.packages.map((source) => (
            <PackageCard key={source.id} source={source} />
          ))}
        </section>
      )}
      {installing && <PackageDialog close={() => setInstalling(false)} />}
    </div>
  )
}
