import { Blocks, Clock, Cloud, Brain, MessagesSquare, Globe, Box, SquareTerminal } from 'lucide-react'
import { type Workspace, label } from './api'
import { href } from './navigation'
const icons: Record<string, typeof Blocks> = {
  schedules: Clock,
  memory: Brain,
  slack: MessagesSquare,
  google_drive: Cloud,
  browser: Globe,
  bedrock: Box,
  code_interpreter: SquareTerminal,
}
export const Plugins = ({ workspace }: { workspace: Workspace }) => (
  <>
    <h1>Plugins</h1>
    <p className="subtitle">Enabled on this workspace, with the connections your bots can use.</p>
    <div className="bot-grid">
      {workspace.plugins.map((name) => {
        const Icon = icons[name] ?? Blocks
        const bots = workspace.bots.filter(
          (bot) =>
            bot.connections.includes(name) ||
            bot.tools.includes(name) ||
            bot.model_id.startsWith(name + ':'),
        )
        const triggers = workspace.triggers.filter((t) => t.plugin === name)
        return (
          <article className="box p-5 grid gap-4 content-start" key={name}>
            <div className="flex gap-3 items-center">
              <Icon size={20} className="text-primary" />
              <h2>{label(name)}</h2>
              <span className="tag ml-auto">Enabled</span>
            </div>
            {triggers.length > 0 && (
              <p className="text-muted-foreground text-sm">
                {triggers.length} workflow {triggers.length === 1 ? 'trigger' : 'triggers'}
              </p>
            )}
            <div className="flex gap-2 flex-wrap">
              {bots.map((bot) => (
                <a className="tag hover:text-primary" key={bot.id} href={href('bots', bot.name)}>
                  {bot.display_name}
                </a>
              ))}
            </div>
          </article>
        )
      })}
    </div>
  </>
)
