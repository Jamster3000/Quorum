//! Shared get-or-create helpers for name-keyed lookup tables.
//!
//! `log_type`, `audit_action_type` and `server_log_event_types` all follow the
//! same pattern: one row per name, referenced by `RecordId` from log entries.

use crate::db::init::DB;
use std::error::Error;
use surrealdb_types::{RecordId, SurrealValue};

#[derive(Debug, SurrealValue)]
struct TypeRecord {
    id: RecordId,
}

/// Returns the `RecordId` of the row with this name in the lookup table,
/// creating it if it doesn't exist.
///
/// # Arguments
/// * `db` - A reference to the database connection.
/// * `table` - The lookup table to query (e.g. `"log_type"`, `"server_log_event_types"`).
/// * `name` - The name to look up or create.
///
/// # Returns
/// A `RecordId` representing the row for the given name.
pub(crate) async fn get_or_create_type(
    db: &DB,
    table: &'static str,
    name: &str,
) -> Result<RecordId, Box<dyn Error + Send + Sync>> {
    let select = format!("SELECT id FROM {table} WHERE name = $name LIMIT 1");
    let mut response = db.query(&select).bind(("name", name)).await?.check()?;

    if let Some(record) = response.take::<Option<TypeRecord>>(0)? {
        return Ok(record.id);
    }

    let create = format!("CREATE {table} SET name = $name RETURN id");
    let mut create_response = db.query(&create).bind(("name", name)).await?.check()?;

    create_response
        .take::<Option<TypeRecord>>(0)?
        .ok_or_else(|| "Failed to create type record".into())
        .map(|record| record.id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::utility::test_support::test_db;

    #[tokio::test]
    async fn same_name_returns_the_same_record_id() {
        let (db, _dir) = test_db().await;

        let first = get_or_create_type(&db, "log_type", "auth").await.unwrap();
        let second = get_or_create_type(&db, "log_type", "auth").await.unwrap();
        assert_eq!(first, second);
    }

    #[tokio::test]
    async fn different_names_get_different_records() {
        let (db, _dir) = test_db().await;

        let a = get_or_create_type(&db, "log_type", "auth").await.unwrap();
        let b = get_or_create_type(&db, "log_type", "server").await.unwrap();
        assert_ne!(a, b);
    }
}
