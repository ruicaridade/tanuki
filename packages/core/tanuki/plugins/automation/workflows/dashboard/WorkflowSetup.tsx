import { useState } from 'react'
import { Cable } from 'lucide-react'
import { Button } from '@/components/ui/button'
import { Dialog } from '@/ui/Dialog'
import { label, type Bot, type Workspace } from '@/api'
import { ConnectBot } from '@/connections/Assignments'
import { extensionFor } from '@/extensions/registry'
export const WorkflowSetup = ({
  workspace,
  bot,
  plugin,
}: {
  workspace: Workspace
  bot: Bot
  plugin: string
}) => {
  const Setup = extensionFor(workspace, plugin)?.connection?.setup
  const [open, setOpen] = useState(false)
  const close = () => setOpen(false)
  return (
    <>
      <Button type="button" variant="outline" size="sm" onClick={() => setOpen(true)}>
        <Cable />
        {Setup
          ? 'Manage ' + label(plugin) + ' app'
          : (bot.connections.includes(plugin) ? 'Manage ' : 'Connect ') + label(plugin)}
      </Button>
      {open &&
        (Setup ? (
          <Dialog title={label(plugin) + ' for ' + bot.display_name} onClose={close}>
            <Setup bot={bot} />
          </Dialog>
        ) : (
          <ConnectBot workspace={workspace} bot={bot} plugin={plugin} onClose={close} />
        ))}
    </>
  )
}
