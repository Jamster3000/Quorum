#![cfg(test)]

use crate::db::init::DB;
use surrealdb::engine::local::SurrealKv;

pub(crate) async fn test_db() -> (DB, tempfile::TempDir) {
    let dir = tempfile::tempdir().unwrap();
    let db = surrealdb::Surreal::new::<SurrealKv>(dir.path().join("test.db"))
        .await
        .unwrap();
    db.use_ns("test").use_db("test").await.unwrap();
    crate::server::init_schema(&db, include_str!("../../../quorum-public/initial.surql"))
        .await
        .unwrap();
    (db, dir)
}
