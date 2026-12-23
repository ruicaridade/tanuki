export default {
  title: 'Chat',
  events: {
    'chat.thread.created': { trigger: 'Chat started by me' },
    'chat.thread_status.changed': {
      trigger: 'Chat status changed',
      hint: 'When a turn finishes, you clear its status or an idle chat settles automatically',
    },
    'chat.thread.updated': {
      trigger: 'Chat updated by me',
      hint: 'When you rename, settle or restore a chat',
    },
  },
}
