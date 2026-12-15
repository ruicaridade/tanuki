export default {
  title: 'Workflows',
  events: {
    'dashboard.step.requested': { label: 'Workflow step' },
    'workflows.step.skipped': { label: 'Workflow step skipped' },
    'dashboard.notification.delivered': { trigger: 'Notification received by me' },
  },
}
