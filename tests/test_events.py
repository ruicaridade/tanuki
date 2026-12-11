import asyncio
import os
import tempfile
from datetime import timedelta
from http import HTTPStatus
from typing import ClassVar, override
from unittest import IsolatedAsyncioTestCase, TestCase
from uuid import UUID, uuid7

import anyio
import httpx2
from dbos import DBOS
from pydantic import TypeAdapter

from tanuki.app import Tanuki
from tanuki.errors.hook import HookRegistrationError
from tanuki.errors.plugin import PluginRegistrationError
from tanuki.lib.clock import utc_now
from tanuki.lib.database import get_database_state
from tanuki.lib.dependencies import get_current_user
from tanuki.lib.hooks import DeclaredHooks, HookContext, Schedule, hook
from tanuki.lib.plugin import Plugin
from tanuki.lib.registry import PluginRegistry
from tanuki.lib.runtime import TanukiRuntime
from tanuki.lib.settings import TanukiSettings
from tanuki.lib.state import get_runtime
from tanuki.queries import bot as bots
from tanuki.queries import subscription as subscriptions
from tanuki.queries import user as users
from tanuki.schema.events.base import Conversational, Event
from tanuki.schema.events.bot import BotTurnRequested, TurnDelivery
from tanuki.schema.events.catalog import EventCatalog
from tanuki.schema.events.tanuki import HookFailed, HookRetryRequested, ScheduleFired
from tanuki.schema.subscription import SubscriptionCondition, SubscriptionFilter, SubscriptionOperator
from tests.worker import Provider, Written


class DeliveryRequested(Event):
    type: ClassVar[str] = "delivery.message.requested"
    external: bool = False


class MessageReceived(Conversational):
    type: ClassVar[str] = "delivery.message.received"
    store_unmatched: ClassVar[bool] = False
    thread: str
    mentioned: bool

    @property
    @override
    def conversation_key(self) -> str:
        return self.thread

    @property
    @override
    def actor_id(self) -> str:
        return "actor"

    @property
    @override
    def memory_actor_id(self) -> str:
        return "public"

    @property
    @override
    def author_bot_id(self) -> UUID | None:
        return None


class Delivery(Plugin):
    name: ClassVar[str] = "delivery"
    events: ClassVar[tuple[type[Event], ...]] = (DeliveryRequested, MessageReceived)
    blocked = True
    operation_id: UUID | None = None

    @hook(
        DeliveryRequested,
        name="send",
        when=lambda event: not event.external,
        partition=lambda _event: "ordered",
    )
    async def send(self, event: DeliveryRequested, context: HookContext) -> None:
        await context.events.emit(event=Written(operation_id=event.id, key=str(event.id)))
        if self.blocked:
            raise HookRegistrationError("provider offline")

    @hook(DeliveryRequested, name="publish", external_write=True, when=lambda event: event.external)
    async def publish(self, event: DeliveryRequested, context: HookContext) -> None:
        self.operation_id = context.operation_id
        raise TimeoutError("delivery interrupted")


class Contracts(TestCase):
    def test_reject_duplicate_declarations(self) -> None:
        class Duplicate(Plugin):
            name: ClassVar[str] = "duplicate"
            events: ClassVar[tuple[type[Event], ...]] = (DeliveryRequested,)
            schedules: ClassVar[tuple[Schedule, ...]] = (Schedule(name="daily", cron="0 0 0 * * *"),) * 2

        registry = PluginRegistry()
        registry.register(plugin=Delivery())
        with self.assertRaises(PluginRegistrationError):
            registry.register(plugin=Duplicate())
        with self.assertRaises(HookRegistrationError):
            DeclaredHooks().add(hooks=Duplicate())

    def test_read_legacy_events(self) -> None:
        fired = ScheduleFired(name="daily", at=utc_now())
        payload = fired.model_dump(mode="json", exclude={"at"})
        self.assertEqual(
            EventCatalog().parse(event_type=fired.type, payload={**payload, "slot": "old"}),
            fired.model_copy(update={"at": fired.occurred_at}),
        )
        request = BotTurnRequested(
            bot_id=uuid7(),
            origin_event_id=uuid7(),
            origin_plugin=None,
            conversation_key="thread",
            delivery=TurnDelivery.ORIGIN,
            subscription_id=None,
            actor_id="actor",
            memory_actor_id="private",
            instruction=None,
        )
        self.assertEqual(
            EventCatalog().parse(
                event_type=request.type, payload={**request.model_dump(mode="json"), "max_concurrency": 2}
            ),
            request,
        )


class EventTests(IsolatedAsyncioTestCase):
    async def test_event_lifecycle(self) -> None:
        email = f"{uuid7()}@example.org"
        settings = TanukiSettings(
            database_url=os.environ["TANUKI_CHECK_DATABASE_URL"],
            admin_emails=(email,),
            version=uuid7().hex,
            default_model_id="test:local",
        )
        tanuki = Tanuki(settings=settings)
        delivery = Delivery()
        tanuki.register(plugin=delivery)
        with tempfile.TemporaryDirectory() as directory:
            tanuki.register(plugin=Provider(folder=anyio.Path(directory), phase="normal"))
            app = tanuki.api()
            async with asyncio.timeout(45), app.router.lifespan_context(app) as state:
                runtime = delivery.runtime
                app.dependency_overrides[get_database_state] = lambda: state
                app.dependency_overrides[get_runtime] = lambda: runtime
                async with runtime.session_factory() as db:
                    await users.create_user(db=db, email=email)
                    admin = await users.get_user_by_email(db=db, email=email)
                    await db.commit()
                async with httpx2.AsyncClient(
                    transport=httpx2.ASGITransport(app=app), base_url="http://test"
                ) as client:
                    self.assertEqual((await client.get("/hook-failures")).status_code, 401)
                    app.dependency_overrides[get_current_user] = lambda: admin
                    await self._recover(runtime=runtime, delivery=delivery, client=client)
                    await self._rapid_follow_up(runtime=runtime)

    async def _recover(self, runtime: TanukiRuntime, delivery: Delivery, client: httpx2.AsyncClient) -> None:
        store = runtime.event_store
        old = utc_now() - timedelta(days=60)
        root = Written(operation_id=uuid7(), occurred_at=old)
        event = DeliveryRequested(correlation_id=root.id, occurred_at=old)
        external = DeliveryRequested(external=True)
        workflow = f"{event.id}:delivery.send"
        cutoff = old + timedelta(days=1)
        async with runtime.session_factory() as db:
            await store.append(db=db, events=[root, event], delay=timedelta(days=1))
            pending = await store.take_archivable(db=db, before=cutoff, limit=100)
            self.assertTrue({root.id, event.id}.isdisjoint(item.id for item in pending))
            await db.rollback()
            self.assertIsNone(await store.get_event(db=db, event_id=event.id))
            self.assertEqual(await DBOS.list_workflows_async(workflow_ids=[workflow]), [])
            await store.append(db=db, events=[root, event, event, external])
            await db.commit()
            await DBOS.get_result_async(workflow_id=workflow)
            await DBOS.get_result_async(workflow_id=f"{external.id}:delivery.publish")
            self.assertIsNone(await store.find_event(db=db, key=str(event.id)))
            blocked = await store.take_archivable(db=db, before=cutoff, limit=100)
            self.assertTrue({root.id, event.id}.isdisjoint(item.id for item in blocked))
            await db.rollback()

            listing = await client.get("/hook-failures", params={"limit": 2})
            self.assertEqual(listing.status_code, 200)
            failures = {
                failure.event_id: failure
                for failure in TypeAdapter(list[HookFailed]).validate_json(listing.content)
            }
            uncertain = failures[external.id]
            self.assertIsNotNone(uncertain.operation_id)
            self.assertEqual(uncertain.operation_id, delivery.operation_id)
            path = f"/hook-failures/{uncertain.id}"
            self.assertEqual((await client.post(f"{path}/retry")).status_code, 409)
            self.assertEqual((await client.post(f"{path}/resolve")).status_code, 200)
            self.assertEqual((await client.post(f"{path}/resolve")).status_code, 404)

            delivery.blocked = False
            retry = f"/hook-failures/{failures[event.id].id}/retry"
            responses = await asyncio.gather(client.post(retry), client.post(retry))
            self.assertCountEqual([response.status_code for response in responses], [202, 404])
            accepted = next(response for response in responses if response.status_code == HTTPStatus.ACCEPTED)
            request = HookRetryRequested.model_validate_json(accepted.content)
            await DBOS.get_result_async(workflow_id=f"{request.id}:delivery.send")
            self.assertIsInstance(await store.find_event(db=db, key=str(event.id)), Written)
            released = await store.take_archivable(db=db, before=cutoff, limit=100)
            self.assertTrue({root.id, event.id}.issubset(item.id for item in released))
            await store.forget(db=db, event_ids=[root.id, event.id])
            await db.commit()
            await store.append(db=db, events=[event])
            self.assertIsNone(await store.get_event(db=db, event_id=event.id))

    async def _rapid_follow_up(self, runtime: TanukiRuntime) -> None:
        async with runtime.session_factory() as db:
            store = runtime.event_store
            started = await store.find_event(db=db, key=f"tanuki.started:{runtime.version}")
            if started is None:
                self.fail("startup event missing")
            await DBOS.get_result_async(workflow_id=f"{started.id}:bots.sync_builtins")
            bot = await bots.get_bot(db=db, name="geppetto")
            mention = SubscriptionCondition(
                field="mentioned", operator=SubscriptionOperator.EQUALS, value=True
            )
            for event_filter in (
                SubscriptionFilter(conditions=[mention]),
                SubscriptionFilter(in_conversation=True),
            ):
                await subscriptions.create_subscription(
                    db=db,
                    bot_id=bot.id,
                    event_type=MessageReceived.type,
                    event_filter=event_filter,
                    instruction=None,
                    delivery=TurnDelivery.ORIGIN,
                    created_by="test",
                    created_by_user_id=None,
                    expires_at=None,
                )
            first = MessageReceived(thread=uuid7().hex, mentioned=True)
            reply = MessageReceived(thread=first.thread, mentioned=False)
            unrelated = MessageReceived(thread=uuid7().hex, mentioned=False)
            await store.append(db=db, events=[first, reply, unrelated])
            self.assertEqual(await store.get_event(db=db, event_id=reply.id), reply)
            self.assertIsNone(await store.get_event(db=db, event_id=unrelated.id))
