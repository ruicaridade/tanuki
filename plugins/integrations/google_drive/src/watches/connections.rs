use std::collections::BTreeSet;

use serde_json::Value;
use tanuki_plugin::protocol::PluginConnection;
use tanuki_plugin::{Core, parse};
use uuid::Uuid;

use crate::errors::Result;
use crate::models::Watcher;
use crate::schema::{Assignment, GoogleDriveNotifications, Subscription};

pub async fn find_connection(core: &Core, connection_id: Uuid) -> Result<Option<PluginConnection>> {
    Ok(core.list_connections().await?.into_iter().find(|connection| connection.id == connection_id))
}

pub async fn find_assignment(core: &Core, bot_id: Uuid) -> Result<Option<Assignment>> {
    core.bot_connection(bot_id).await?.map(Assignment::read).transpose()
}

pub async fn list_pushed_connections(core: &Core, subscription: &str) -> Result<Vec<PluginConnection>> {
    let mut connections = core.list_connections().await?;
    connections.retain(|connection| notification(connection, "subscription") == Some(subscription));
    Ok(connections)
}

pub async fn list_pushed_connection_ids(core: &Core) -> Result<Vec<Uuid>> {
    let connections = core.list_connections().await?.into_iter();
    let pushed = connections.filter(|connection| notification(connection, "topic").is_some());
    Ok(pushed.map(|connection| connection.id).collect())
}

pub async fn list_polled_connection_ids(core: &Core, event_types: &[&str]) -> Result<BTreeSet<Uuid>> {
    let subscriptions = list_subscriptions(core, event_types).await?;
    let bots: BTreeSet<Uuid> = subscriptions.iter().map(|subscription| subscription.bot_id).collect();
    let mut polled = BTreeSet::new();

    for bot_id in bots {
        let connection = core.bot_connection(bot_id).await?;
        polled.extend(connection.filter(|held| notification(held, "topic").is_none()).map(|held| held.id));
    }

    Ok(polled)
}

pub async fn exists_shared_topic(
    core: &Core,
    connection_id: Uuid,
    notifications: &GoogleDriveNotifications,
) -> Result<bool> {
    let connections = core.list_connections().await?;

    Ok(connections.iter().filter(|connection| connection.id != connection_id).any(|connection| {
        notification(connection, "topic") == Some(&*notifications.topic)
            || notification(connection, "subscription") == Some(&*notifications.subscription)
    }))
}

pub async fn list_subscriptions(core: &Core, event_types: &[&str]) -> Result<Vec<Subscription>> {
    let subscriptions = core.list_subscriptions(event_types).await?;
    Ok(subscriptions.into_iter().map(parse).collect::<Result<_, _>>()?)
}

pub async fn list_watchers(core: &Core, connection_id: Uuid, event_types: &[&str]) -> Result<Vec<Watcher>> {
    let subscriptions = list_subscriptions(core, event_types).await?;
    let bots: BTreeSet<Uuid> = subscriptions.iter().map(|subscription| subscription.bot_id).collect();
    let mut watchers = Vec::new();

    for bot_id in bots {
        let held = core.bot_connection(bot_id).await?;
        let Some(held) = held.filter(|held| held.id == connection_id) else {
            continue;
        };
        let assignment = Assignment::read(held)?;
        let assigned_at = assignment.assigned_at()?;

        for subscription in subscriptions.iter().filter(|subscription| subscription.bot_id == bot_id) {
            watchers.push(Watcher {
                subscription_id: subscription.id,
                bot_id,
                event_type: subscription.event_type.clone(),
                filter: subscription.filter.clone(),
                created_at: subscription.created_at(),
                bot_settings: assignment.bot_settings.clone(),
                assigned_at,
            });
        }
    }

    watchers.sort_by_key(|watcher| (watcher.created_at, watcher.subscription_id));
    Ok(watchers)
}

fn notification<'a>(connection: &'a PluginConnection, field: &str) -> Option<&'a str> {
    connection.settings.get("notifications")?.get(field).and_then(Value::as_str)
}
