//! Integration test: Bootstrap db init chain works as one flow

use quorum_core::db::init::{self, DB};
use quorum_core::server::init_schema;
use quorum_core::utility::config::Config;
use quorum_core::utility::config_schema::default_config_fields;

const PUBLIC_SCHEMA: &str = include_str!("../../quorum-public/initial.surql");

#[tokio::test]
async fn config_database_and_schema_bootstrap_together() {
    let dir = tempfile::tempdir().unwrap();

    let mut fields = default_config_fields();
    fields.surreal_data_path = dir.path().join("data/db").to_string_lossy().into_owned();
    Config::init_with_fields(fields);

    let db = init::init().await.expect("database should open");
    init_schema(&db, PUBLIC_SCHEMA)
        .await
        .expect("schema should apply");
    init_schema(&db, PUBLIC_SCHEMA)
        .await
        .expect("schema should be idempotent (IF NOT EXISTS)");

    let tables = existing_tables(&db).await;
    for table in [
        "users",
        "refresh_tokens",
        "audit_logs",
        "log_type",
        "audit_action_type",
        "server_logs",
        "server_log_event_types",
    ] {
        assert!(
            tables.contains(&table.to_string()),
            "missing table: {table}"
        );
    }
}

async fn existing_tables(db: &DB) -> Vec<String> {
    let mut response = db.query("INFO FOR DB").await.unwrap();
    let infos: Vec<serde_json::Value> = response.take(0).unwrap();
    infos[0]["tables"]
        .as_object()
        .expect("INFO FOR DB should list tables")
        .keys()
        .cloned()
        .collect()
}
