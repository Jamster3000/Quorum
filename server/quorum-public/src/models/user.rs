//! User model: the database record, its API response shape, and profile updates.

use serde::{Deserialize, Serialize};
use surrealdb_types::{Datetime, RecordId, SurrealValue};

use crate::utility::records::record_id_to_string;

/// A user record as stored in the `users` table.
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

/// The public shape of a user as returned by the API — no password hash or flags.
#[derive(Debug, Serialize)]
pub struct UserResponse {
    pub id: String,
    pub username: String,
    pub email: Option<String>,
    pub created_at: Datetime,
}

/// Request body for `update_user_profile`.
#[derive(Debug, Deserialize)]
pub struct UpdateUserProfileRequest {
    pub email: Option<String>,
    pub username: String,
}

impl User {
    /// Convert the database record into its public API shape.
    ///
    /// # Panics
    ///
    /// Does not panic: an unconvertible record ID falls back to its debug
    /// rendering instead.
    ///
    /// # Returns
    /// A `UserResponse` with the ID rendered as a plain string.
    pub fn into_response(self) -> UserResponse {
        UserResponse {
            id: record_id_to_string(&self.id).unwrap_or_else(|_| format!("{:?}", self.id.key)),
            username: self.username,
            email: self.email,
            created_at: self.created_at,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Utc;

    #[test]
    fn response_shape_carries_only_public_fields() {
        let user = User {
            id: RecordId::new("user", "alice"),
            username: "alice".into(),
            email: Some("alice@example.com".into()),
            password_hash: Some("$argon2id$v=19$m=65536,t=3,p=2$fake".into()),
            created_at: Utc::now().into(),
            last_login: None,
            is_banned: false,
            is_deleted: false,
            email_backup_codes: None,
        };

        let response = user.into_response();

        assert_eq!(response.id, "alice");
        assert_eq!(response.username, "alice");
        assert_eq!(response.email, Some("alice@example.com".into()));
    }
}
