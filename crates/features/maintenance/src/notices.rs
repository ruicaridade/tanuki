use tanuki::event::Draft;
use tanuki::prelude::*;
use tanuki_workflows::events::NotificationDelivered;

use crate::events::Incident;

pub fn attention_needed(incident: &Incident, reason: &str, outage: bool) -> Draft<NotificationDelivered> {
    let Incident { workflow_id, occurrence, .. } = incident;
    let summary = if incident.draft { "Activation paused." } else { &incident.failure };

    let notification = NotificationDelivered {
        user_id: incident.user_id,
        bot_id: incident.bot_id,
        workflow_id: *workflow_id,
        watchdog: true,
        outage,
        title: format!("Workflow needs attention · {}", incident.title),
        text: format!("{summary} {reason} Workflow {workflow_id} · {occurrence}"),
    };
    notification.keyed(format!("workflows.watchdog:{workflow_id}:{occurrence}"))
}
