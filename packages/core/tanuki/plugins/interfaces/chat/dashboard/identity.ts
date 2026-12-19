export default {
  title: 'Chat',
  events: {
    'dashboard.thread.created': { trigger: 'Chat started by me' },
    'dashboard.thread_status.changed': {
      trigger: 'Chat status changed',
      hint: 'When a turn finishes, you clear its status or an idle chat settles automatically',
    },
    'dashboard.thread.updated': {
      trigger: 'Chat updated by me',
      hint: 'When you rename, settle or restore a chat',
    },
  },
}
