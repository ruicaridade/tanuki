import { PackagePlus } from 'lucide-react'
import { useState } from 'react'
import { Button } from '@/components/ui/button'
import { Card } from '@/components/ui/card'
import { Notice } from '@/ui/Notice'
import { SkillGroups } from '@/ui/SkillGroups'
import { useLibrary } from './api'
import { PackageDialog } from './PackageDialog'
import { PackageCard } from './PackageCard'
import { PageSkeleton } from './PageSkeleton'

export const SystemSkills = () => {
  const [installing, setInstalling] = useState(false)
  const query = useLibrary()
  const library = query.data
  if (!library) {
    return query.error ? (
      <Notice error={query.error} retry={() => void query.refetch()} />
    ) : (
      <PageSkeleton />
    )
  }
  const builtins = library.groups.filter((group) => !group.plugin)
  const plugins = library.groups.filter((group) => group.plugin)
  return (
    <div className="mx-auto grid max-w-4xl grid-cols-1 gap-6">
      <header className="flex flex-wrap items-center justify-between gap-3">
        <h1>System skills</h1>
        <Button onClick={() => setInstalling(true)}>
          <PackagePlus />
          Install package
        </Button>
      </header>
      <p className="text-muted-foreground">
        Select a skill to see when a bot uses it. Bots load the full instructions as needed.
      </p>
      {query.error && <Notice error={query.error} retry={() => void query.refetch()} />}
      {builtins.length > 0 && <SkillGroups groups={builtins} />}
      {plugins.length > 0 && (
        <section className="grid grid-cols-1 gap-3">
          <div>
            <h2>Plugin skills</h2>
            <p className="mt-1 text-sm leading-relaxed text-muted-foreground">
              Each plugin provides skills to all bots or only to bots with a connection to that service.
            </p>
          </div>
          <SkillGroups groups={plugins} />
        </section>
      )}
      <section className="grid grid-cols-1 gap-4">
        <div>
          <h2>Installed skills</h2>
          <p className="mt-1 text-sm leading-relaxed text-muted-foreground">
            Enabled skills apply to all bots on their next turn. Tanuki looks for updates every hour and
            installs one only when you choose to. An update keeps your choices and leaves new skills off.
          </p>
        </div>
        {!library.packages.length && (
          <Card className="items-center gap-2 border-dashed px-5 py-10 text-center shadow-none">
            <PackagePlus className="size-6 text-muted-foreground" aria-hidden />
            <p className="font-medium">No packages installed</p>
            <p className="max-w-sm text-sm text-muted-foreground">
              Import a Claude Code or Codex plugin from GitHub, then choose which skills to enable.
            </p>
          </Card>
        )}
        {library.packages.map((source) => (
          <PackageCard key={source.id} source={source} />
        ))}
      </section>
      {installing && <PackageDialog close={() => setInstalling(false)} />}
    </div>
  )
}
