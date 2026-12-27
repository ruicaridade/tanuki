import { PackagePlus } from 'lucide-react'
import { useState } from 'react'
import { Button } from '@/components/ui/button'
import { Notice } from '@/ui/Notice'
import { PageActions } from '@/ui/PageHeader'
import { EmptyState, SettingsSection, settingsLayout } from '@/ui/Settings'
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
        {library.packages.map((source) => (
          <PackageCard key={source.id} source={source} />
        ))}
      </SettingsSection>
      {installing && <PackageDialog close={() => setInstalling(false)} />}
    </div>
  )
}
