import { PackagePlus } from 'lucide-react'
import { lazy, Suspense, useState } from 'react'
import { useQuery } from '@tanstack/react-query'
import { Button } from '@/components/ui/button'
import { CardSkeleton } from '@/ui/Loading'
import { Notice } from '@/ui/Notice'
import { PageActions } from '@/ui/PageHeader'
import { EmptyState, SettingsSection } from '@/ui/Settings'
import { settingsLayout } from '@/ui/settingsLayout'
import { SkillGroups } from '@/ui/SkillGroups'
import { libraryQuery } from './api'
import { PageSkeleton } from './PageSkeleton'

const PackageCard = lazy(() => import('./PackageCard').then((m) => ({ default: m.PackageCard })))
const PackageDialog = lazy(() => import('./PackageDialog').then((m) => ({ default: m.PackageDialog })))

export const SystemSkills = () => {
  const [installing, setInstalling] = useState(false)
  const query = useQuery(libraryQuery)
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
    <div className={settingsLayout}>
      <PageActions>
        <Button size="sm" onClick={() => setInstalling(true)}>
          <PackagePlus />
          Install package
        </Button>
      </PageActions>
      {query.error && <Notice error={query.error} retry={() => void query.refetch()} />}
      {builtins.length > 0 && (
        <SettingsSection title="System skills" description="Built into Tanuki.">
          <SkillGroups groups={builtins} />
        </SettingsSection>
      )}
      {plugins.length > 0 && (
        <SettingsSection title="Plugin skills" description="Provided by plugins.">
          <SkillGroups groups={plugins} />
        </SettingsSection>
      )}
      <SettingsSection
        title="Installed skills"
        description="Shared by all bots. Updates install only when you choose."
      >
        {!library.packages.length && (
          <EmptyState icon={<PackagePlus aria-hidden />} title="No packages installed">
            Import a Claude Code or Codex plugin from GitHub.
          </EmptyState>
        )}
        {library.packages.length > 0 && (
          <Suspense fallback={<CardSkeleton label="skill packages" />}>
            {library.packages.map((source) => (
              <PackageCard key={source.id} source={source} />
            ))}
          </Suspense>
        )}
      </SettingsSection>
      <Suspense>{installing && <PackageDialog close={() => setInstalling(false)} />}</Suspense>
    </div>
  )
}
