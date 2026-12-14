import { useState } from 'react'
import { Cable } from 'lucide-react'
import { Button } from '@/components/ui/button'
import { Dialog } from '@/ui/Dialog'
import { label, type Bot, type Workspace } from '../api'
import { ConnectBot } from './Assignments'
import { SlackSetup } from './Slack'
export const WorkflowSetup = ({
  workspace,
  bot,
  plugin,
}: {
  workspace: Workspace
  bot: Bot
  plugin: string
}) => {
  const [open, setOpen] = useState(false)
  const close = () => setOpen(false)
  return (
    <>
      <Button type="button" variant="outline" size="sm" onClick={() => setOpen(true)}>
        <Cable />
        {plugin === 'slack'
          ? 'Manage Slack app'
          : (bot.connections.includes(plugin) ? 'Manage ' : 'Connect ') + label(plugin)}
      </Button>
      {open &&
        (plugin === 'slack' ? (
          <Dialog title={'Slack for ' + bot.display_name} onClose={close}>
            <SlackSetup bot={bot} />
          </Dialog>
        ) : (
          <ConnectBot workspace={workspace} bot={bot} plugin={plugin} onClose={close} />
        ))}
    </>
  )
}
