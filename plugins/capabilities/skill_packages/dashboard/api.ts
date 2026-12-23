import type { SkillGroup } from '@/ui/SkillGroups'
import { useQuery } from '@tanstack/react-query'
import { base, client, request } from '@/api'

export type PackageSkill = {
  name: string
  description: string
  enabled: boolean
}

export type SkillPackage = {
  id: string
  repository: string
  directory: string
  releases_only: boolean
  authenticated: boolean
  name: string | null
  version: string | null
  revision: string | null
  available_revision: string | null
  available_version: string | null
  checked_at: string | null
  refreshing: boolean
  error: string | null
  skipped: number
  skills: PackageSkill[]
}

type Library = { groups: SkillGroup[]; packages: SkillPackage[] }
export const packages = base + '/skill_packages/packages'
const queryKey = ['systemSkills']
export const reload = () =>
  Promise.all([
    client.invalidateQueries({ queryKey }),
    client.invalidateQueries({ queryKey: ['inheritedSkills'] }),
  ])
export const useLibrary = () =>
  useQuery({
    queryKey,
    queryFn: () => request<Library>(packages),
    refetchInterval: ({ state }) => (state.data?.packages.some((p) => p.refreshing) ? 2000 : 60000),
  })
