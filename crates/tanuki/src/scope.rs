use std::any::{Any, TypeId, type_name};
use std::collections::HashMap;
use std::fmt;
use std::hash::{Hash, Hasher};
use std::ops::Deref;
use std::sync::{Arc, Mutex, PoisonError, RwLock};

use futures::future::BoxFuture;
use sqlx::PgPool;

use crate::db::Db;
use crate::error::{Failure, Result};
use crate::event::{EventLog, EventSink, Occurrence};

pub use tanuki_macros::{Service, provider};

pub type Stored = Arc<dyn Any + Send + Sync>;

#[derive(Debug, thiserror::Error, Failure)]
pub enum ScopeError {
    #[error("nothing provides {0}")]
    #[failure(permanent)]
    Missing(Key),
    #[error("{0} depends on itself")]
    #[failure(permanent)]
    Cycle(Key),
    #[error("{0} is provided twice")]
    #[failure(permanent)]
    Duplicate(Key),
}

#[derive(Clone, Copy, Debug)]
pub struct Key {
    id: TypeId,
    name: &'static str,
}

impl Key {
    pub fn of<T: ?Sized + 'static>() -> Self {
        Self {
            id: TypeId::of::<T>(),
            name: type_name::<T>(),
        }
    }
}

impl PartialEq for Key {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
    }
}

impl Eq for Key {}

impl Hash for Key {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.id.hash(state);
    }
}

impl fmt::Display for Key {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.name)
    }
}

pub struct Provider {
    pub output: fn() -> Key,
    pub needs: fn() -> Vec<Key>,
    pub build: fn(Scope) -> BoxFuture<'static, Result<Stored>>,
}

inventory::collect!(Provider);

pub struct Dep<T: ?Sized>(Arc<T>);

impl<T: ?Sized> Dep<T> {
    pub fn new(value: Arc<T>) -> Self {
        Self(value)
    }

    pub fn into_inner(self) -> Arc<T> {
        self.0
    }
}

impl<T: ?Sized> Clone for Dep<T> {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}

impl<T: ?Sized> Deref for Dep<T> {
    type Target = T;

    fn deref(&self) -> &T {
        &self.0
    }
}

pub trait FromScope: Sized + Send {
    fn needs() -> Vec<Key> {
        Vec::new()
    }

    fn from_scope(scope: &Scope) -> impl Future<Output = Result<Self>> + Send;
}

impl<T: ?Sized + Send + Sync + 'static> FromScope for Dep<T> {
    fn needs() -> Vec<Key> {
        vec![Key::of::<T>()]
    }

    async fn from_scope(scope: &Scope) -> Result<Self> {
        scope.get().await
    }
}

impl FromScope for Scope {
    async fn from_scope(scope: &Scope) -> Result<Self> {
        Ok(scope.clone())
    }
}

impl FromScope for Db {
    async fn from_scope(scope: &Scope) -> Result<Self> {
        Ok(scope.db().clone())
    }
}

impl FromScope for EventSink {
    async fn from_scope(scope: &Scope) -> Result<Self> {
        Ok(scope.events().clone())
    }
}

macro_rules! tuples {
    ($($name:ident)*) => {
        impl<$($name: FromScope),*> FromScope for ($($name,)*) {
            fn needs() -> Vec<Key> {
                [$($name::needs()),*].concat()
            }

            async fn from_scope(scope: &Scope) -> Result<Self> {
                Ok(($($name::from_scope(scope).await?,)*))
            }
        }
    };
}

impl FromScope for () {
    async fn from_scope(_: &Scope) -> Result<Self> {
        Ok(())
    }
}

tuples!(A);
tuples!(A B);
tuples!(A B C);
tuples!(A B C D);
tuples!(A B C D E);
tuples!(A B C D E F);
tuples!(A B C D E F G);
tuples!(A B C D E F G H);
tuples!(A B C D E F G H I);
tuples!(A B C D E F G H I J);
tuples!(A B C D E F G H I J K);
tuples!(A B C D E F G H I J K L);

pub struct Container {
    pool: PgPool,
    log: Arc<dyn EventLog>,
    supplied: RwLock<HashMap<Key, Stored>>,
    providers: HashMap<Key, &'static Provider>,
}

impl Container {
    pub fn new(pool: PgPool, log: Arc<dyn EventLog>) -> Result<Self> {
        let mut providers = HashMap::new();

        for provider in inventory::iter::<Provider> {
            let output = (provider.output)();

            if providers.insert(output, provider).is_some() {
                return Err(ScopeError::Duplicate(output).into());
            }
        }

        Ok(Self {
            pool,
            log,
            supplied: RwLock::default(),
            providers,
        })
    }

    pub fn pool(&self) -> &PgPool {
        &self.pool
    }

    pub fn log(&self) -> &Arc<dyn EventLog> {
        &self.log
    }

    pub fn supply<T: ?Sized + Send + Sync + 'static>(&self, value: Arc<T>) {
        self.supply_as(Key::of::<T>(), Arc::new(value));
    }

    pub fn supply_as(&self, key: Key, value: Stored) {
        self.supplied
            .write()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(key, value);
    }

    pub fn find<T: ?Sized + Send + Sync + 'static>(&self) -> Option<Dep<T>> {
        self.stored(Key::of::<T>()).as_ref().and_then(unwrap)
    }

    pub fn check(&self, needs: &[Key]) -> Result {
        needs
            .iter()
            .try_for_each(|need| self.check_path(*need, &mut Vec::new()))
    }

    fn check_path(&self, need: Key, path: &mut Vec<Key>) -> Result {
        if self.stored(need).is_some() {
            return Ok(());
        }

        if path.contains(&need) {
            return Err(ScopeError::Cycle(need).into());
        }

        let provider = self.providers.get(&need).ok_or(ScopeError::Missing(need))?;

        path.push(need);
        (provider.needs)()
            .into_iter()
            .try_for_each(|next| self.check_path(next, path))?;
        path.pop();

        Ok(())
    }

    fn stored(&self, key: Key) -> Option<Stored> {
        self.supplied
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .get(&key)
            .cloned()
    }
}

fn unwrap<T: ?Sized + Send + Sync + 'static>(stored: &Stored) -> Option<Dep<T>> {
    stored.downcast_ref::<Arc<T>>().cloned().map(Dep)
}

#[derive(Clone)]
pub struct Scope(Arc<Opened>);

struct Opened {
    container: Arc<Container>,
    events: EventSink,
    values: Mutex<HashMap<Key, Stored>>,
}

impl Scope {
    pub fn open(container: Arc<Container>, cause: Option<Occurrence>) -> Self {
        let db = Db::new(container.pool.clone());
        Self::with(container, db, cause)
    }

    pub fn with(container: Arc<Container>, db: Db, cause: Option<Occurrence>) -> Self {
        let events = EventSink::new(db, container.log.clone(), cause);
        Self(Arc::new(Opened {
            container,
            events,
            values: Mutex::default(),
        }))
    }

    pub fn fresh(&self) -> Self {
        Self::with(
            self.0.container.clone(),
            self.db().clone(),
            self.events().cause().cloned(),
        )
    }

    pub fn supply<T: ?Sized + Send + Sync + 'static>(self, value: Arc<T>) -> Self {
        self.remember(Key::of::<T>(), Arc::new(value));
        self
    }

    pub fn container(&self) -> &Arc<Container> {
        &self.0.container
    }

    pub fn db(&self) -> &Db {
        self.0.events.db()
    }

    pub fn events(&self) -> &EventSink {
        &self.0.events
    }

    pub async fn get<T: ?Sized + Send + Sync + 'static>(&self) -> Result<Dep<T>> {
        let key = Key::of::<T>();
        let known = self.known(key).or_else(|| self.0.container.stored(key));

        let stored = match known {
            Some(stored) => stored,
            None => {
                let provider = self
                    .0
                    .container
                    .providers
                    .get(&key)
                    .ok_or(ScopeError::Missing(key))?;
                let built = (provider.build)(self.clone()).await?;
                self.remember(key, built.clone());
                built
            }
        };

        unwrap(&stored).ok_or_else(|| ScopeError::Missing(key).into())
    }

    pub fn peek<T: ?Sized + Send + Sync + 'static>(&self) -> Option<Dep<T>> {
        self.known(Key::of::<T>()).as_ref().and_then(unwrap)
    }

    pub async fn build<T: FromScope>(&self) -> Result<T> {
        T::from_scope(self).await
    }

    fn known(&self, key: Key) -> Option<Stored> {
        self.0
            .values
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(&key)
            .cloned()
    }

    fn remember(&self, key: Key, value: Stored) {
        self.0
            .values
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(key, value);
    }
}
