use serde::{Deserialize, Serialize};
use surrealdb_types::{Datetime, RecordId, SurrealValue};

use crate::utility::records::record_id_to_string;

#[derive(Debug, Clone, Serialize, Deserialize, SurrealValue)]
pub struct User {
    pub id: RecordId,
    pub username: String,
    pub email: Option<String>,
    pub password_hash: Option<String>,
    pub created_at: Datetime,
    pub last_login: Option<Datetime>,
    pub is_banned: bool,
    pub is_deleted: bool,
    pub email_backup_codes: Option<Vec<String>>,
}

#[derive(Debug, Serialize)]
pub struct UserResponse {
    pub id: String,
    pub username: String,
    pub email: Option<String>,
    pub created_at: Datetime,
}

#[derive(Debug, Deserialize)]
pub struct UpdateUserProfileRequest {
    pub email: Option<String>,
    pub username: String,
}

impl User {
    pub fn to_response(self) -> UserResponse {
        UserResponse {
            id: record_id_to_string(&self.id).unwrap_or_else(|_| format!("{:?}", self.id.key)),
            username: self.username,
            email: self.email,
            created_at: self.created_at,
        }
    }
}
