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
    pub fn for_user(log_type: impl Into<String>, user_id: String) -> Self {
        Self {
            log_type: log_type.into(),
            target_type_table: Some("users".to_string()),
            user_id: Some(user_id),
            ..Default::default()
        }
    }
}
