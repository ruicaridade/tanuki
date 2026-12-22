use uuid::Uuid;

use crate::event::event;

#[event("connection.created", trigger_fields(plugin))]
pub struct ConnectionCreated {
    pub connection_id: Uuid,
    pub plugin: String,
    pub name: String,
    pub created_by: Option<Uuid>,
}

#[event("connection.updated", trigger_fields(plugin, credential_changed))]
pub struct ConnectionUpdated {
    pub connection_id: Uuid,
    pub plugin: String,
    pub name: String,
    pub credential_changed: bool,
    pub updated_by: Option<Uuid>,
}

#[event("connection.deleted", trigger_fields(plugin))]
pub struct ConnectionDeleted {
    pub connection_id: Uuid,
    pub plugin: String,
    pub name: String,
    pub deleted_by: Option<Uuid>,
}
