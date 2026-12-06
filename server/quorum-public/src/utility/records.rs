//! RecordId helpers shared by the query and model layers.
//!
//! Converts SurrealDB record IDs into the plain string form used by API
//! responses and log messages.

use surrealdb_types::RecordId;

/// Convert a `RecordId` into its string form.
///
/// String and number keys are rendered directly; any other key type is
/// rejected.
///
/// # Arguments
/// * `id` - The record ID to convert.
///
/// # Errors
///
/// Returns an `Err` when the record key is neither a string nor a number.
///
/// # Returns
/// The ID as a plain string, e.g. `"user:alice"` renders as `"alice"`.
pub fn record_id_to_string(id: &RecordId) -> Result<String, String> {
    match &id.key {
        surrealdb_types::RecordIdKey::String(s) => Ok(s.to_string()),
        surrealdb_types::RecordIdKey::Number(n) => Ok(n.to_string()),
        _ => Err("Invalid ID format".to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn string_key_becomes_the_plain_string() {
        let id = RecordId::new("user", "alice");
        assert_eq!(record_id_to_string(&id).unwrap(), "alice");
    }

    #[test]
    fn number_key_becomes_a_string() {
        let id = RecordId::new("user", 42i64);
        assert_eq!(record_id_to_string(&id).unwrap(), "42");
    }

    #[test]
    fn other_key_types_are_rejected() {
        let id = RecordId::new("user", surrealdb_types::Array::new());
        assert!(record_id_to_string(&id).is_err());
    }
}
