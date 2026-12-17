import { useMutation } from '@tanstack/react-query'
import { client, request, type Bot } from '@/api'
import { go, href } from '@/navigation'
import { threadKeys, threadPath, type Thread } from './threads'

type Change = { title: string } | { archived: boolean } | { acknowledge_message_id: string }

export const useThreadPatch = (userId: string) =>
  useMutation({
    mutationFn: ({ bot, thread, changes }: { bot: Bot; thread: Thread; changes: Change }) =>
      request<Thread>(threadPath(bot) + '/' + encodeURIComponent(thread.id), 'PATCH', changes),
    onSuccess: async (saved, { bot, changes }) => {
      if (
        'archived' in changes &&
        saved.archived &&
        location.hash === href('chat', bot.name, saved.id)
      ) {
        go('chat')
      }
      await Promise.all([
        client.invalidateQueries({ queryKey: threadKeys.all }),
        client.invalidateQueries({ queryKey: threadKeys.messages(userId, bot.id, saved.id) }),
      ])
    },
  })
