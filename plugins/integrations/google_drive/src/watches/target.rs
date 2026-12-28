use serde_json::Value;

use crate::google::files::File;
use crate::schema::{GoogleId, SubscriptionFilter, SubscriptionOperator};

const MISFIT: &str = "use folder_id for a folder's direct children and file_id for an individual file";

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Target {
    pub id: GoogleId,
    pub folder: bool,
}

impl Target {
    pub fn of(filter: &SubscriptionFilter) -> Option<Self> {
        let mut scopes = filter.conditions.iter().filter(|condition| {
            let equals = matches!(condition.operator, SubscriptionOperator::Equals);
            equals && matches!(condition.field.as_str(), "file_id" | "folder_id")
        });
        let (Some(scope), None, false) = (scopes.next(), scopes.next(), filter.in_conversation) else {
            return None;
        };
        let Some(Value::String(id)) = &scope.value else {
            return None;
        };

        Some(Self { id: id.clone().try_into().ok()?, folder: scope.field == "folder_id" })
    }

    pub fn misfit(&self, file: &File) -> Option<&'static str> {
        (self.folder != file.is_folder()).then_some(MISFIT)
    }

    pub fn covers(&self, file: &File) -> bool {
        if self.folder { file.parents.iter().any(|parent| **parent == *self.id) } else { file.id == *self.id }
    }
}
