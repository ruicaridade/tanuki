from typing import Annotated

from fastapi import Depends

from tanuki.lib.dependencies import AccessDep, BotRegistryDep, SubscriptionDep
from tanuki.lib.state import Database, EventSinkDep, PluginContextDep
from tanuki.plugin.resources import resource
from tanuki.plugins.automation.maintenance.audits import Audits
from tanuki.plugins.automation.maintenance.deadlines import Deadlines
from tanuki.plugins.automation.maintenance.outages import Outages
from tanuki.plugins.automation.maintenance.policy import MaintenancePolicy
from tanuki.plugins.automation.maintenance.repairs import Repairs
from tanuki.plugins.automation.maintenance.reports import Reports
from tanuki.plugins.automation.maintenance.reviews import Reviews
from tanuki.plugins.automation.maintenance.verifier import Verifier
from tanuki.plugins.automation.maintenance.watchdog import Watchdog
from tanuki.plugins.automation.workflows.dependencies import (
    WorkflowLibraryDep,
    WorkflowPublisherDep,
    WorkflowRevisionsDep,
    WorkflowRunsDep,
)

PolicyDep = Annotated[MaintenancePolicy, Depends(resource(kind=MaintenancePolicy))]


async def get_reviews(
    db: Database,
    events: EventSinkDep,
    access: AccessDep,
    subscriptions: SubscriptionDep,
    revisions: WorkflowRevisionsDep,
) -> Reviews:
    return Reviews(db=db, sink=events, access=access, subscriptions=subscriptions, revisions=revisions)


ReviewsDep = Annotated[Reviews, Depends(get_reviews)]


async def get_deadlines(db: Database, events: EventSinkDep, revisions: WorkflowRevisionsDep) -> Deadlines:
    return Deadlines(db=db, sink=events, revisions=revisions)


DeadlinesDep = Annotated[Deadlines, Depends(get_deadlines)]


async def get_watchdog(
    *,
    db: Database,
    events: EventSinkDep,
    policy: PolicyDep,
    reviews: ReviewsDep,
    revisions: WorkflowRevisionsDep,
    runs: WorkflowRunsDep,
) -> Watchdog:
    return Watchdog(db=db, sink=events, policy=policy, reviews=reviews, revisions=revisions, runs=runs)


WatchdogDep = Annotated[Watchdog, Depends(get_watchdog)]


async def get_outages(
    db: Database,
    events: EventSinkDep,
    reviews: ReviewsDep,
    revisions: WorkflowRevisionsDep,
    runs: WorkflowRunsDep,
) -> Outages:
    return Outages(db=db, sink=events, reviews=reviews, revisions=revisions, runs=runs)


OutagesDep = Annotated[Outages, Depends(get_outages)]


async def get_verifier(
    *,
    db: Database,
    events: EventSinkDep,
    tanuki: PluginContextDep,
    policy: PolicyDep,
    reviews: ReviewsDep,
    library: WorkflowLibraryDep,
    publisher: WorkflowPublisherDep,
    revisions: WorkflowRevisionsDep,
) -> Verifier:
    return Verifier(
        db=db,
        sink=events,
        registry=tanuki.plugin_registry,
        policy=policy,
        reviews=reviews,
        library=library,
        publisher=publisher,
        revisions=revisions,
    )


VerifierDep = Annotated[Verifier, Depends(get_verifier)]


async def get_repairs(
    *,
    db: Database,
    events: EventSinkDep,
    access: AccessDep,
    policy: PolicyDep,
    reviews: ReviewsDep,
    verifier: VerifierDep,
    outages: OutagesDep,
    publisher: WorkflowPublisherDep,
    revisions: WorkflowRevisionsDep,
) -> Repairs:
    return Repairs(
        db=db,
        sink=events,
        access=access,
        policy=policy,
        reviews=reviews,
        verifier=verifier,
        outages=outages,
        publisher=publisher,
        revisions=revisions,
    )


RepairsDep = Annotated[Repairs, Depends(get_repairs)]


async def get_audits(
    db: Database, events: EventSinkDep, policy: PolicyDep, reviews: ReviewsDep, runs: WorkflowRunsDep
) -> Audits:
    return Audits(db=db, sink=events, policy=policy, reviews=reviews, runs=runs)


AuditsDep = Annotated[Audits, Depends(get_audits)]


async def get_reports(
    *,
    db: Database,
    events: EventSinkDep,
    bots: BotRegistryDep,
    access: AccessDep,
    reviews: ReviewsDep,
    outages: OutagesDep,
    library: WorkflowLibraryDep,
    revisions: WorkflowRevisionsDep,
) -> Reports:
    return Reports(
        db=db,
        store=events.store,
        bots=bots,
        access=access,
        reviews=reviews,
        outages=outages,
        library=library,
        revisions=revisions,
    )


ReportsDep = Annotated[Reports, Depends(get_reports)]
