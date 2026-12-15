export default {
  title: 'Workflows',
  events: {
    'dashboard.step.requested': { label: 'Workflow step' },
    'dashboard.notification.delivered': { trigger: 'Notification received by me' },
  },
}
