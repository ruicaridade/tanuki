pub mod access;
pub mod bot;
pub mod bot_skill;
pub mod connection;
pub mod control;
pub mod identity;
pub mod subscription;
pub mod subscription_matcher;

use tanuki::context::Context;
use tanuki::event::EventSink;
use tanuki::scope::Scope;

fn open_scope(context: &Context, events: &EventSink) -> Scope {
    Scope::with(context.container.clone(), events.db().clone(), events.cause().cloned())
}

fn quoted<T: AsRef<str>>(names: &[T]) -> String {
    let names: Vec<_> = names.iter().map(|name| format!("'{}'", name.as_ref())).collect();
    format!("[{}]", names.join(", "))
}
