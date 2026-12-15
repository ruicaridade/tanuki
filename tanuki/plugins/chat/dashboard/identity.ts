export default {
  title: 'Chat',
  events: {
    'dashboard.thread.created': { trigger: 'Chat started by me' },
    'dashboard.thread.updated': {
      trigger: 'Chat updated by me',
      hint: 'When you rename, archive or restore a chat',
    },
  },
}
