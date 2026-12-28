use std::any::{Any, TypeId};
use std::marker::PhantomData;
use std::sync::Arc;

use async_trait::async_trait;
use futures::future::BoxFuture;
use uuid::Uuid;

use crate::checkpoints::Journal;
use crate::db::Db;
use crate::error::{Failure, Result};
use crate::event::{EventSink, Kind, Occurrence, On};
use crate::scope::{FromScope, Key, Scope, ScopeError};

pub use tanuki_macros::hooks;

type Test = Arc<dyn Fn(&Occurrence) -> bool + Send + Sync>;
type KeyOf<T> = Arc<dyn Fn(&Occurrence) -> Option<T> + Send + Sync>;
type Run = Arc<dyn Fn(Occurrence, Scope) -> BoxFuture<'static, Result> + Send + Sync>;

#[derive(Debug, thiserror::Error, Failure)]
pub enum HookError {
    #[error("{0}")]
    #[failure(permanent, name = "HookRegistrationError")]
    Registration(String),
    #[error("only a checkpointed hook can save its progress")]
    #[failure(permanent, name = "HookDefinitionError")]
    NotCheckpointed,
    #[error("no event {0}")]
    #[failure(permanent, name = "MissingEventError")]
    MissingEvent(Uuid),
    #[error("{0}")]
    #[failure(permanent, name = "UncertainOperationError")]
    Uncertain(String),
    #[error("{0}")]
    #[failure(permanent, name = "ReplayConflictError")]
    ReplayConflict(String),
    #[error("the event {0} that started this turn can't be replied to")]
    #[failure(name = "ReplyOriginError")]
    ReplyOrigin(Uuid),
}

#[derive(Debug, thiserror::Error, Failure)]
#[error("waiting for {topic}")]
#[failure(name = "HookWaitingError")]
pub struct HookWaiting {
    pub topic: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Schedule {
    pub name: String,
    pub cron: String,
    pub timezone: Option<String>,
}

impl Schedule {
    pub fn new(name: impl Into<String>, cron: impl Into<String>) -> Self {
        Self { name: name.into(), cron: cron.into(), timezone: None }
    }

    pub fn in_timezone(mut self, timezone: impl Into<String>) -> Self {
        self.timezone = Some(timezone.into());
        self
    }
}

#[derive(Clone)]
pub struct HookContext {
    pub event: Occurrence,
    pub events: EventSink,
    pub attempt: u32,
    pub final_attempt: bool,
    pub operation_id: Option<Uuid>,
    pub journal: Option<Arc<Journal>>,
}

impl HookContext {
    pub fn db(&self) -> &Db {
        self.events.db()
    }

    pub fn checkpoints(&self) -> Result<&Arc<Journal>> {
        self.journal.as_ref().ok_or_else(|| HookError::NotCheckpointed.into())
    }
}

impl FromScope for HookContext {
    async fn from_scope(scope: &Scope) -> Result<Self> {
        match scope.peek::<Self>() {
            Some(context) => Ok((*context).clone()),
            None => Err(ScopeError::Missing(Key::of::<Self>()).into()),
        }
    }
}

pub trait Owner: Any + Send + Sync {
    fn name(&self) -> &str;

    fn previous_names(&self) -> &[&str] {
        &[]
    }
}

pub struct DeclaredBy {
    pub owner: fn() -> TypeId,
    pub hooks: fn(Arc<dyn Any + Send + Sync>) -> Vec<Hook>,
}

inventory::collect!(DeclaredBy);

pub fn declared_by(owner: Arc<dyn Any + Send + Sync>) -> Vec<Hook> {
    let id = (*owner).type_id();

    inventory::iter::<DeclaredBy>()
        .filter(|declared| (declared.owner)() == id)
        .flat_map(|declared| (declared.hooks)(owner.clone()))
        .collect()
}

pub fn target_of(owner: &dyn Owner, hook: &str, prefix: &str) -> Option<Uuid> {
    let (name, local) = hook.split_once('.')?;
    let owned = name == owner.name() || owner.previous_names().contains(&name);

    owned.then(|| local.strip_prefix(prefix)?.parse().ok()).flatten()
}

#[async_trait]
pub trait HookSource: Send + Sync {
    async fn matching(&self, db: &Db, event: &Occurrence) -> Result<Vec<Hook>>;

    fn resolve(&self, name: &str) -> Option<Hook>;
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum HookedEvent {
    Type(TypeId),
    Named(String),
}

impl HookedEvent {
    fn is(&self, kind: &Kind) -> bool {
        match self {
            Self::Type(wanted) => kind.facets.iter().any(|facet| (facet.id)() == *wanted),
            Self::Named(name) => kind.name == name,
        }
    }
}

#[derive(Clone)]
pub struct Hook {
    pub name: String,
    pub event: Option<HookedEvent>,
    pub needs: Vec<Key>,
    pub queue: Option<&'static str>,
    pub external_write: bool,
    pub checkpointed: bool,
    pub silent_failure: bool,
    pub subscription_id: Option<Uuid>,
    tests: Vec<Test>,
    partition: Option<KeyOf<String>>,
    priority: Option<KeyOf<u32>>,
    run: Run,
}

impl Hook {
    fn named(name: String) -> Self {
        Self {
            name,
            event: None,
            needs: Vec::new(),
            queue: None,
            external_write: false,
            checkpointed: false,
            silent_failure: false,
            subscription_id: None,
            tests: Vec::new(),
            partition: None,
            priority: None,
            run: Arc::new(|_, _| Box::pin(async { Ok(()) })),
        }
    }

    pub fn on<T: ?Sized + Send + Sync + 'static>(owner: &str, name: &str) -> HookBuilder<T> {
        let hook = Self {
            event: Some(HookedEvent::Type(TypeId::of::<T>())),
            ..Self::named(format!("{owner}.{name}"))
        };
        HookBuilder { hook, event: PhantomData }
    }

    pub fn on_event<F>(
        owner: &str,
        name: &str,
        event_type: impl Into<String>,
        run: impl Fn(Occurrence, Scope) -> F + Send + Sync + 'static,
    ) -> Self
    where
        F: Future<Output = Result> + Send + 'static,
    {
        Self {
            event: Some(HookedEvent::Named(event_type.into())),
            run: Arc::new(move |event, scope| Box::pin(run(event, scope))),
            ..Self::named(format!("{owner}.{name}"))
        }
    }

    pub fn only_when(mut self, test: impl Fn(&Occurrence) -> bool + Send + Sync + 'static) -> Self {
        self.tests.push(Arc::new(test));
        self
    }

    pub fn partitioned_by(mut self, key: impl Fn(&Occurrence) -> String + Send + Sync + 'static) -> Self {
        self.partition = Some(Arc::new(move |event| Some(key(event))));
        self
    }

    pub fn for_subscription<F>(
        name: impl Into<String>,
        subscription_id: Uuid,
        run: impl Fn(Occurrence, Scope) -> F + Send + Sync + 'static,
    ) -> Self
    where
        F: Future<Output = Result> + Send + 'static,
    {
        Self {
            subscription_id: Some(subscription_id),
            run: Arc::new(move |event, scope| Box::pin(run(event, scope))),
            ..Self::named(name.into())
        }
    }

    pub fn matches(&self, event: &Occurrence) -> bool {
        self.event.as_ref().is_some_and(|wanted| wanted.is(event.kind()))
            && self.tests.iter().all(|test| test(event))
    }

    pub fn partition(&self, event: &Occurrence) -> Option<String> {
        self.partition.as_ref().and_then(|partition| partition(event))
    }

    pub fn priority(&self, event: &Occurrence) -> Option<u32> {
        self.priority.as_ref().and_then(|priority| priority(event))
    }

    pub fn is_prioritized(&self) -> bool {
        self.priority.is_some()
    }

    pub fn is_partitioned(&self) -> bool {
        self.partition.is_some()
    }

    pub fn run(&self, event: Occurrence, scope: Scope) -> BoxFuture<'static, Result> {
        (self.run)(event, scope)
    }

    pub fn renamed(mut self, name: &str) -> Self {
        name.clone_into(&mut self.name);
        self
    }
}

pub struct HookBuilder<T: ?Sized> {
    hook: Hook,
    event: PhantomData<fn(&T)>,
}

impl<T: ?Sized + Send + Sync + 'static> HookBuilder<T> {
    pub fn when(mut self, test: impl Fn(&On<T>) -> bool + Send + Sync + 'static) -> Self {
        self.hook.tests.push(Arc::new(move |event| event.on::<T>().is_some_and(|event| test(&event))));
        self
    }

    pub fn partition(mut self, key: impl Fn(&On<T>) -> String + Send + Sync + 'static) -> Self {
        self.hook.partition = Some(Arc::new(move |event| event.on::<T>().map(|event| key(&event))));
        self
    }

    pub fn priority(mut self, rank: impl Fn(&On<T>) -> Option<u32> + Send + Sync + 'static) -> Self {
        self.hook.priority = Some(Arc::new(move |event| event.on::<T>().and_then(|event| rank(&event))));
        self
    }

    pub fn queue(mut self, queue: &'static str) -> Self {
        self.hook.queue = Some(queue);
        self
    }

    pub fn external_write(mut self) -> Self {
        self.hook.external_write = true;
        self
    }

    pub fn checkpointed(mut self) -> Self {
        self.hook.checkpointed = true;
        self
    }

    pub fn silent_failure(mut self) -> Self {
        self.hook.silent_failure = true;
        self
    }

    pub fn needs(mut self, needs: Vec<Key>) -> Self {
        self.hook.needs = needs;
        self
    }

    pub fn run<F>(mut self, run: impl Fn(On<T>, Scope) -> F + Send + Sync + 'static) -> Hook
    where
        F: Future<Output = Result> + Send + 'static,
    {
        self.hook.run = Arc::new(move |event, scope| match event.on::<T>() {
            Some(event) => Box::pin(run(event, scope)),
            None => Box::pin(async move {
                Err(HookError::Registration(format!("{} isn't the event this hook takes", event.name()))
                    .into())
            }),
        });
        self.hook
    }
}
