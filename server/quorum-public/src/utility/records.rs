use surrealdb_types::RecordId;

pub fn record_id_to_string(id: &RecordId) -> Result<String, String> {
    match &id.key {
        surrealdb_types::RecordIdKey::String(s) => Ok(s.to_string()),
        surrealdb_types::RecordIdKey::Number(n) => Ok(n.to_string()),
        _ => Err("Invalid ID format".to_string()),
    }
}
