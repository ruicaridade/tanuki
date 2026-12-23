export default {
  title: 'Workflows',
  events: {
    'workflows.step.requested': { label: 'Workflow step' },
    'workflows.step.skipped': { label: 'Workflow step skipped' },
    'workflows.notification.delivered': { trigger: 'Notification received by me' },
  },
}
