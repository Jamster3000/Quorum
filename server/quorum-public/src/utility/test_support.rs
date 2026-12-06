#![cfg(test)]

use quorum_core::db::init::DB;
use std::sync::OnceLock;
use surrealdb::engine::local::SurrealKv;

static CONFIG_INIT: OnceLock<()> = OnceLock::new();

pub(crate) fn ensure_config() {
    CONFIG_INIT.get_or_init(|| {
        quorum_core::utility::config::Config::init_with_fields(
            quorum_core::utility::config_schema::default_config_fields(),
        );
    });
}

pub(crate) async fn test_db() -> (DB, tempfile::TempDir) {
    let dir = tempfile::tempdir().unwrap();
    let db = surrealdb::Surreal::new::<SurrealKv>(dir.path().join("test.db"))
        .await
        .unwrap();
    db.use_ns("test").use_db("test").await.unwrap();
    quorum_core::server::init_schema(&db, include_str!("../../initial.surql"))
        .await
        .unwrap();
    (db, dir)
}
