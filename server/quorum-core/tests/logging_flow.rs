//! Integration test: Log writers and readers

use quorum_core::db::init::{self, DB};
use quorum_core::db::queries::audit_logs::log_audit_event;
use quorum_core::db::queries::logs::{get_audit_logs, get_server_logs};
use quorum_core::db::queries::server_logs::log_startup;
use quorum_core::models::audit_logs::AuditEvent;
use quorum_core::server::init_schema;
use quorum_core::utility::config::Config;
use quorum_core::utility::config_schema::default_config_fields;

const PUBLIC_SCHEMA: &str = include_str!("../../quorum-public/initial.surql");

async fn test_db() -> (DB, tempfile::TempDir) {
    let dir = tempfile::tempdir().unwrap();

    let mut fields = default_config_fields();
    fields.surreal_data_path = dir.path().join("data/db").to_string_lossy().into_owned();
    Config::init_with_fields(fields);

    let db = init::init().await.unwrap();
    init_schema(&db, PUBLIC_SCHEMA).await.unwrap();
    (db, dir)
}

#[tokio::test]
async fn log_writer_and_reader() {
    let (db, _dir) = test_db().await;

    log_startup(&db, 1234).await.unwrap();
    log_audit_event(
        &db,
        AuditEvent::for_user("signup_success", "smokeuser".to_string()),
    )
    .await
    .unwrap();

    let server_logs = get_server_logs(&db, None).await.unwrap();
    assert_eq!(server_logs.len(), 1);
    assert_eq!(server_logs[0].event_type, "startup");
    assert_eq!(server_logs[0].duration_ms, Some(1234.0));

    let audit_logs = get_audit_logs(&db, None).await.unwrap();
    assert_eq!(audit_logs.len(), 1);
    assert_eq!(audit_logs[0].log_type, "signup_success");
    assert_eq!(audit_logs[0].user_id.as_deref(), Some("users:smokeuser"));
}
