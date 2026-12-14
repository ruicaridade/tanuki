import type { ComponentType } from 'react'
import type { Bot, Workspace } from '../api'
import type { Draft } from '../workflows/workflow'
import { MemoryPanel } from './MemoryPanel'
import { DriveTarget } from './DriveTarget'
import { Schedule } from './Schedule'

export type TriggerProps = { bot?: Bot; draft: Draft; update: (changes: Partial<Draft>) => void }
type Extension = {
  tab?: { title: string; component: ComponentType<{ bot: Bot }>; visible?: (bot: Bot) => boolean }
  trigger?: ComponentType<TriggerProps>
}
const extensions: Record<string, Extension> = {
  memory: { tab: { title: 'Memory', component: MemoryPanel } },
  schedules: {
    trigger: ({ draft, update }) => <Schedule cron={draft.cron} zone={draft.zone} update={update} />,
  },
  google_drive: { trigger: DriveTarget },
}
export const botTabs = (workspace: Workspace, bot: Bot) =>
  workspace.plugins.flatMap((name) => {
    const tab = extensions[name]?.tab
    return tab && (!tab.visible || tab.visible(bot)) ? [tab] : []
  })
export const triggerEditor = (plugin: string) => extensions[plugin]?.trigger
