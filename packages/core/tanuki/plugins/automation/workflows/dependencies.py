from typing import Annotated

from fastapi import Depends

from tanuki.lib.dependencies import (
    AccessDep,
    BotRegistryDep,
    IdentityDep,
    SubscriptionDep,
)
from tanuki.lib.state import Database, EventSinkDep, PluginContextDep
from tanuki.plugins.automation.workflows.code import SandboxExecutor
from tanuki.plugins.automation.workflows.errors import WorkflowsUnavailableError
from tanuki.plugins.automation.workflows.service import WorkflowService
from tanuki.plugins.automation.workflows.source import WorkflowSource


async def get_workflow_code(tanuki: PluginContextDep) -> SandboxExecutor:
    source = tanuki.plugin_registry.plugins.get(WorkflowSource.name)
    if not isinstance(source, WorkflowSource):
        raise WorkflowsUnavailableError()

    return SandboxExecutor(runners=source.runners, sandbox=tanuki.plugin_registry.sandbox)


WorkflowCodeDep = Annotated[SandboxExecutor, Depends(get_workflow_code)]


async def get_workflows(
    *,
    code: WorkflowCodeDep,
    db: Database,
    tanuki: PluginContextDep,
    events: EventSinkDep,
    bots: BotRegistryDep,
    access: AccessDep,
    identities: IdentityDep,
    subscriptions: SubscriptionDep,
) -> WorkflowService:
    return WorkflowService(
        code=code,
        db=db,
        plugins=tanuki.plugin_registry,
        sink=events,
        bots=bots,
        access=access,
        identities=identities,
        subscriptions=subscriptions,
    )


WorkflowDep = Annotated[WorkflowService, Depends(get_workflows)]
