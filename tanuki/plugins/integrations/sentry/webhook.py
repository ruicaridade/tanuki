import hmac
import re
from datetime import UTC

from pydantic import ValidationError
from sqlalchemy.ext.asyncio import AsyncSession

from tanuki.plugins.integrations.sentry.api import SentryDelivery, SentryEnvelope
from tanuki.plugins.integrations.sentry.errors import InvalidWebhookError
from tanuki.plugins.integrations.sentry.events import SentryIssueRegressed
from tanuki.plugins.integrations.sentry.queries import list_assignments
from tanuki.plugins.integrations.sentry.schema import SentryBotSettings, SentryWebhook
from tanuki.schema.connection import BotConnectionVersion
from tanuki.schema.events.base import Event


def _verify(webhook: SentryWebhook, body: bytes, signature: str) -> SentryEnvelope:
    expected = hmac.digest(webhook.client_secret.get_secret_value().encode(), body, "sha256").hex()
    if not signature.isascii() or not hmac.compare_digest(expected, signature):
        raise InvalidWebhookError()
    try:
        envelope = SentryEnvelope.model_validate_json(body)
        if envelope.installation.uuid != webhook.installation_id:
            raise InvalidWebhookError()
        return envelope
    except ValidationError as error:
        raise InvalidWebhookError() from error


async def regressions(
    *, db: AsyncSession, webhook: SentryWebhook, body: bytes, signature: str, resource: str
) -> list[Event]:
    envelope = _verify(webhook=webhook, body=body, signature=signature)
    try:
        rule = webhook.regression_rule
        if (resource, envelope.action) != (
            ("event_alert", "triggered") if rule is not None else ("issue", "unresolved")
        ):
            return []
        data = SentryDelivery.model_validate_json(body).data
    except ValidationError as error:
        raise InvalidWebhookError() from error

    if rule is None:
        issue = data.issue
        if issue is None:
            raise InvalidWebhookError()
        if issue.status != "unresolved" or issue.substatus != "regressed":
            return []
        project = issue.project.slug
        issue_id = issue.id
        transition = issue.last_seen.astimezone(UTC).isoformat()
        environment = issue.environment
    else:
        if data.triggered_rule != rule:
            return []
        event = data.event
        if event is None:
            raise InvalidWebhookError()
        matched = re.fullmatch(
            rf"/api/0/projects/{re.escape(webhook.organization)}/([a-z0-9][a-z0-9_-]{{0,99}})/events/{event.event_id}/?",
            event.url.path or "",
        )
        if not matched:
            raise InvalidWebhookError()
        project = matched.group(1)
        issue_id = event.issue_id
        transition = event.event_id
        environment = event.environment or dict(event.tags).get("environment")

    events: list[Event] = []
    for assignment in await list_assignments(db=db, organization=webhook.organization):
        settings = SentryBotSettings.model_validate(assignment.settings)
        if settings.projects and project not in settings.projects:
            continue
        events.append(
            SentryIssueRegressed(
                key=f"{SentryIssueRegressed.type}:{assignment.bot_id}:{webhook.installation_id}:{issue_id}:{transition}",
                bot_id=assignment.bot_id,
                binding=BotConnectionVersion.model_validate(assignment, from_attributes=True),
                organization=webhook.organization,
                project=project,
                issue_id=issue_id,
                transition_id=transition,
                environment=environment,
                message=f"Sentry issue {issue_id} regressed in {project}.",
            )
        )
    return events
