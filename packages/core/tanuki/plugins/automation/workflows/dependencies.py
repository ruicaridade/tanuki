from typing import Annotated

from fastapi import Depends

from tanuki.lib.dependencies import (
    AccessDep,
    BotRegistryDep,
    IdentityDep,
    NoticeDep,
    SubscriptionDep,
)
from tanuki.lib.state import Database, EventSinkDep, PluginContextDep
from tanuki.plugins.automation.workflows.code import SandboxExecutor
from tanuki.plugins.automation.workflows.errors import WorkflowsUnavailableError
from tanuki.plugins.automation.workflows.library import WorkflowLibrary
from tanuki.plugins.automation.workflows.publisher import WorkflowPublisher
from tanuki.plugins.automation.workflows.revisions import WorkflowRevisions
from tanuki.plugins.automation.workflows.runs import WorkflowRuns
from tanuki.plugins.automation.workflows.safeguard import WorkflowSafeguard
from tanuki.plugins.automation.workflows.service import WorkflowService
from tanuki.plugins.automation.workflows.source import WorkflowSource
from tanuki.plugins.automation.workflows.state import WorkflowStates
from tanuki.plugins.automation.workflows.validation import WorkflowValidator


async def get_workflow_code(tanuki: PluginContextDep) -> SandboxExecutor:
    source = tanuki.plugin_registry.plugins.get(WorkflowSource.name)
    if not isinstance(source, WorkflowSource):
        raise WorkflowsUnavailableError()

    return SandboxExecutor(runners=source.runners, sandbox=tanuki.plugin_registry.sandbox)


WorkflowCodeDep = Annotated[SandboxExecutor, Depends(get_workflow_code)]


async def get_workflow_revisions(db: Database, events: EventSinkDep) -> WorkflowRevisions:
    return WorkflowRevisions(db=db, sink=events)


WorkflowRevisionsDep = Annotated[WorkflowRevisions, Depends(get_workflow_revisions)]


async def get_workflow_runs(db: Database, events: EventSinkDep) -> WorkflowRuns:
    return WorkflowRuns(db=db, sink=events)


WorkflowRunsDep = Annotated[WorkflowRuns, Depends(get_workflow_runs)]


async def get_workflow_states(db: Database, events: EventSinkDep) -> WorkflowStates:
    return WorkflowStates(db=db, sink=events)


async def get_workflow_safeguard(
    db: Database, tanuki: PluginContextDep, events: EventSinkDep
) -> WorkflowSafeguard:
    return WorkflowSafeguard(db=db, plugins=tanuki.plugin_registry, sink=events)


WorkflowSafeguardDep = Annotated[WorkflowSafeguard, Depends(get_workflow_safeguard)]


async def get_workflow_library(
    *,
    db: Database,
    tanuki: PluginContextDep,
    bots: BotRegistryDep,
    access: AccessDep,
    identities: IdentityDep,
    safeguard: WorkflowSafeguardDep,
) -> WorkflowLibrary:
    return WorkflowLibrary(
        db=db,
        plugins=tanuki.plugin_registry,
        bots=bots,
        access=access,
        identities=identities,
        safeguard=safeguard,
    )


WorkflowLibraryDep = Annotated[WorkflowLibrary, Depends(get_workflow_library)]


async def get_workflow_validator(
    *,
    db: Database,
    events: EventSinkDep,
    tanuki: PluginContextDep,
    code: WorkflowCodeDep,
    access: AccessDep,
    identities: IdentityDep,
    library: WorkflowLibraryDep,
) -> WorkflowValidator:
    return WorkflowValidator(
        db=db,
        sink=events,
        plugins=tanuki.plugin_registry,
        code=code,
        access=access,
        identities=identities,
        library=library,
    )


WorkflowValidatorDep = Annotated[WorkflowValidator, Depends(get_workflow_validator)]


async def get_workflow_publisher(
    *,
    db: Database,
    events: EventSinkDep,
    subscriptions: SubscriptionDep,
    library: WorkflowLibraryDep,
    validator: WorkflowValidatorDep,
    revisions: WorkflowRevisionsDep,
    safeguard: WorkflowSafeguardDep,
    notices: NoticeDep,
) -> WorkflowPublisher:
    return WorkflowPublisher(
        db=db,
        sink=events,
        subscriptions=subscriptions,
        library=library,
        validator=validator,
        revisions=revisions,
        safeguard=safeguard,
        notices=notices,
    )


WorkflowPublisherDep = Annotated[WorkflowPublisher, Depends(get_workflow_publisher)]


async def get_workflows(
    *,
    db: Database,
    events: EventSinkDep,
    validator: WorkflowValidatorDep,
    publisher: WorkflowPublisherDep,
    revisions: WorkflowRevisionsDep,
    safeguard: WorkflowSafeguardDep,
) -> WorkflowService:
    return WorkflowService(
        db=db,
        sink=events,
        validator=validator,
        publisher=publisher,
        revisions=revisions,
        safeguard=safeguard,
    )


WorkflowDep = Annotated[WorkflowService, Depends(get_workflows)]
