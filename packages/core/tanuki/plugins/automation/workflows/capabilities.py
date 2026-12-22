from tanuki.plugin.registry import PluginRegistry
from tanuki.plugin.replies import ReplyChannel
from tanuki.plugin.workflow import WorkflowAction
from tanuki.plugins.automation.workflows import triggers as signals
from tanuki.plugins.automation.workflows.events import WorkflowReviewRequested
from tanuki.plugins.automation.workflows.schema import (
    TriggerOption,
    WorkflowActionOption,
    WorkflowCapabilities,
)
from tanuki.plugins.automation.workflows.source import WorkflowSource


def capabilities(*, registry: PluginRegistry, admin: bool) -> WorkflowCapabilities:
    source = registry.plugins.get(WorkflowSource.name)
    if not isinstance(source, WorkflowSource):
        return WorkflowCapabilities()

    triggers = [
        TriggerOption(
            event_type=item.event_type,
            plugin=item.plugin,
            fields=item.fields,
            reply=isinstance(observer, ReplyChannel),
            reply_result=isinstance(observer, ReplyChannel) and observer.reply_receipt is not None,
            external_delivery=observer.supports_external_delivery,
            requires_connection=item.plugin in registry.integrations,
        )
        for item in registry.subscribable_types()
        if (observer := registry.observer(event_type=item.event_type)) is not None
    ]
    triggers.extend(
        signal
        for kind in registry.events.types.values()
        if (signal := signals.option(registry=registry, kind=kind, admin=admin)) is not None
    )
    policy = registry.sandbox.workflow_code if admin and registry.sandbox and source.runners else None
    return WorkflowCapabilities(
        runners=tuple(runner.option for runner in source.runners.values()) if policy else (),
        triggers=triggers,
        workflow_code=policy,
        maintenance=WorkflowReviewRequested in registry.handled,
        actions={
            name: WorkflowActionOption(
                label=plugin.action_label,
                title_label=plugin.title_label,
                requires_connection=name in registry.integrations,
                returns_result=plugin.delivery_receipt is not None,
            )
            for name, plugin in registry.plugins.items()
            if isinstance(plugin, WorkflowAction)
        },
        destinations={
            name: plugin.target_hint
            for name, plugin in registry.plugins.items()
            if isinstance(plugin, WorkflowAction)
        },
    )
