import {
  Activity,
  Cable,
  CircleDot,
  FolderOpen,
  GitBranch,
  MessagesSquare,
  TriangleAlert,
  type LucideIcon,
} from 'lucide-react'
const icons: Record<string, LucideIcon> = {
  slack: MessagesSquare,
  github: GitBranch,
  google_drive: FolderOpen,
  linear: CircleDot,
  datadog: Activity,
  sentry: TriangleAlert,
}
export const ConnectionIcon = ({ plugin }: { plugin: string }) => {
  const Icon = icons[plugin] ?? Cable
  return (
    <span
      aria-hidden
      className="grid size-10 shrink-0 place-items-center rounded-xl bg-primary/10 text-primary"
    >
      <Icon className="size-5" />
    </span>
  )
}
