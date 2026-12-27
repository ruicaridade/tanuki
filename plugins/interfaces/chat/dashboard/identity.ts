export default {
  title: 'Chat',
  events: {
    'chat.thread.created': { trigger: 'First message to a bot' },
    'chat.thread_status.changed': {
      trigger: 'Chat status changed',
      hint: 'When a bot finishes, fails or needs a reply',
    },
    'chat.thread.updated': {
      trigger: 'Message sent to a bot by me',
      hint: 'When you send a message or start fresh',
    },
  },
}
