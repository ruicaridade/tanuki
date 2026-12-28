import { queryOptions } from '@tanstack/react-query'
import { findModel, request, type Avatar, type Workspace } from '../api'
import type { ProfileDraft } from './Profile'

type TemplateListItem = { name: string; display_name: string; description: string; avatar: Avatar }
type TemplateDetail = {
  name: string
  profile: {
    display_name: string
    description: string
    avatar: Avatar
    thinking: string | null
    builtin_tools: string[]
    tools: string[]
    permissions: Record<string, string>
  }
  soul: string
  skills: { name: string; description: string }[]
}
export type Template = { name: string; skills: string[]; allowed: string[] }

export const templatePath = (name: string) => '/bot-templates/' + encodeURIComponent(name)

export const templatesQuery = queryOptions({
  queryKey: ['bot-templates'],
  queryFn: () => request<TemplateListItem[]>('/bot-templates'),
  staleTime: Infinity,
})

export const templateQuery = (name: string) =>
  queryOptions({
    queryKey: ['bot-templates', name],
    queryFn: () => request<TemplateDetail>(templatePath(name)),
    staleTime: Infinity,
  })

export const draftFrom = (
  { name, profile, soul, skills }: TemplateDetail,
  workspace: Workspace,
): ProfileDraft => {
  const { permissions, thinking, tools, ...shown } = profile
  const levels = findModel(workspace, null)?.thinking ?? []
  return {
    ...shown,
    soul,
    tools: tools.filter((tool) => workspace.tools.includes(tool)),
    ...(thinking && levels.includes(thinking) && { thinking }),
    template: {
      name,
      skills: skills.map((skill) => skill.name),
      allowed: Object.keys(permissions).filter((tool) => permissions[tool] === 'allow'),
    },
  }
}
