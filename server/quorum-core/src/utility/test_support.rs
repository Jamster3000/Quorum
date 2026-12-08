#![cfg(test)]

use crate::db::init::DB;
use surrealdb::engine::local::SurrealKv;

/// function for rust unit tests to open a connetion/create a database and apply the proper database schema to it.
///
/// # Returns
/// Database instance connection and the TempDir of it
///
/// # Example
/// ```
/// use crate::utility::test_support::test_db;
///
/// let (db, _dir) = test_db().await;
/// assert!(!db, None);
/// assert!(!_dir, None);
/// ```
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

/// Serialises tests that change the process working directory, which is
/// global state shared by every test in the binary.
pub(crate) fn cwd_lock() -> &'static std::sync::Mutex<()> {
    static LOCK: std::sync::OnceLock<std::sync::Mutex<()>> = std::sync::OnceLock::new();
    LOCK.get_or_init(|| std::sync::Mutex::new(()))
}

/// Serialises tests that initialise or mutate the global `config`
/// Which is process-wide state.
/// This came around due to tests trying to get config multiple times simultaneously.
pub(crate) fn config_lock() -> &'static std::sync::Mutex<()> {
    static LOCK: std::sync::OnceLock<std::sync::Mutex<()>> = std::sync::OnceLock::new();
    LOCK.get_or_init(|| std::sync::Mutex::new(()))
}
