//! Audit event model: what happened, to what, and by whom.
//!
//! `AuditEvent` values are built by handlers and persisted through the
//! `audit_logs` query helpers so administrative actions leave a trail.

/// A single administrative action recorded in the audit log.
#[derive(Default)]
pub struct AuditEvent {
    pub log_type: String,
    pub action: Option<String>,
    pub target_type_table: Option<String>,
    pub target_type_table_id: Option<String>,
    pub new_value: Option<String>,
    pub old_value: Option<String>,
    pub user_id: Option<String>,
}

impl AuditEvent {
    /// Build an audit event that targets a user.
    ///
    /// # Arguments
    /// * `log_type` - Category of the event, e.g. `"auth"`.
    /// * `user_id` - Database ID of the user the event is about.
    ///
    /// # Returns
    /// An `AuditEvent` with `target_type_table` set to `"users"` and the
    /// remaining fields left at their defaults.
    ///
    /// # Example
    /// ```
    /// use quorum_core::models::audit_logs::AuditEvent;
    ///
    /// let event = AuditEvent::for_user("auth", "user:alice".to_string());
    /// assert_eq!(event.target_type_table.as_deref(), Some("users"));
    /// ```
    pub fn for_user(log_type: impl Into<String>, user_id: String) -> Self {
        Self {
            log_type: log_type.into(),
            target_type_table: Some("users".to_string()),
            user_id: Some(user_id),
            ..Default::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn for_user_sets_log_type_and_target() {
        let event = AuditEvent::for_user("auth", "alice".to_string());

        assert_eq!(event.log_type, "auth");
        assert_eq!(event.user_id, Some("alice".to_string()));
        assert_eq!(event.action, None);
        assert_eq!(event.target_type_table, Some("users".to_string()));
        assert_eq!(event.new_value, None);
        assert_eq!(event.old_value, None);
    }
}
