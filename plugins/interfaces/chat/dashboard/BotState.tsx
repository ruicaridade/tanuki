import type { Bot, Workspace } from '@/api'
import { Portrait } from '@/ui/Portrait'
import { Activity } from './Activity'
import { Bubble, type Position } from './Bubble'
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

type Props = Position & {
  bot: Bot
  workspace: Workspace
  message: Message
  awaitingApproval: boolean
}

export const BotState = ({ bot, workspace, message, awaitingApproval, first, last }: Props) => (
  <Bubble
    name={bot.display_name}
    first={first}
    last={last}
    portrait={<Portrait bot={bot} size={28} />}
    attached={<TaskList tasks={message.tasks} workspace={workspace} />}
  >
    {message.activity && <Activity entries={message.activity} stopped={message.outcome !== null} />}
    <p className="text-muted-foreground">{describe(message, awaitingApproval)}</p>
  </Bubble>
)
