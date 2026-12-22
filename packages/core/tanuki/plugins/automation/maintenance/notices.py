from uuid import UUID

from tanuki.plugins.automation.maintenance.events import Incident
from tanuki.plugins.automation.workflows.events import NotificationDelivered


def attention_needed(
    incident: Incident, reason: str, *, outage: bool = False, failure_id: UUID | None = None
) -> NotificationDelivered:
    summary = "Activation paused." if incident.draft else incident.failure
    return NotificationDelivered(
        causation_id=failure_id,
        key=f"workflows.watchdog:{incident.workflow_id}:{incident.occurrence}",
        user_id=incident.user_id,
        watchdog=True,
        outage=outage,
        bot_id=incident.bot_id,
        workflow_id=incident.workflow_id,
        title=f"Workflow needs attention · {incident.title}",
        text=f"{summary} {reason} Workflow {incident.workflow_id} · {incident.occurrence}",
    )
