import type { Bot, Workspace } from '@/api'
import { Portrait } from '@/ui/Portrait'
import { Activity } from './Activity'
import { MessageRow } from './MessageRow'
import { TaskList } from './TaskList'
import type { Message } from './threads'

const describe = (message: Message, awaitingApproval: boolean) => {
  if (message.stopped) {
    return 'Stopped.'
  }
  if (!message.outcome) {
    return awaitingApproval
      ? 'Waiting for approval…'
      : message.activity || message.replies.length
        ? 'Working…'
        : 'Thinking…'
  }
  if (message.outcome.endsWith('failed')) {
    return message.failure || 'The run failed. Try sending your message again.'
  }
  return message.outcome.endsWith('skipped') ? 'This turn was skipped.' : 'No reply.'
}

type Props = {
  bot: Bot
  workspace: Workspace
  message: Message
  awaitingApproval: boolean
}

export const BotState = ({ bot, workspace, message, awaitingApproval }: Props) => (
  <MessageRow name={bot.display_name} portrait={<Portrait bot={bot} size={28} />}>
    <TaskList tasks={message.tasks} workspace={workspace} />
    {message.activity && <Activity entries={message.activity} stopped={message.outcome !== null} />}
    <p className="text-muted-foreground">{describe(message, awaitingApproval)}</p>
  </MessageRow>
)
