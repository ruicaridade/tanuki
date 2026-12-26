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
        <SettingsSection
          title="System skills"
          description="Select a skill to see when a bot uses it. Bots load the full instructions as needed."
        >
          <SkillGroups groups={builtins} />
        </SettingsSection>
      )}
      {plugins.length > 0 && (
        <SettingsSection
          title="Plugin skills"
          description="Each plugin provides skills to all bots or only to bots with a connection to that service."
        >
          <SkillGroups groups={plugins} />
        </SettingsSection>
      )}
      <SettingsSection
        title="Installed skills"
        description="Enabled skills apply to all bots on their next turn. Tanuki looks for updates every hour and installs one only when you choose to. An update keeps your choices and leaves new skills off."
      >
        {!library.packages.length && (
          <EmptyState icon={<PackagePlus aria-hidden />} title="No packages installed">
            Import a Claude Code or Codex plugin from GitHub, then choose which skills to enable.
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
