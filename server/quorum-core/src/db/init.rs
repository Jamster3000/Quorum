//! This module is used to initiate the database.
//!
//! If the `/data` folder is missing it will create that folder first.
//! If the SurrealDB database does not exist, it will create it as a new fresh database

use crate::utility::config::Config;
use std::error::Error;
use std::path::Path;
use surrealdb::Surreal;
use surrealdb::engine::local::SurrealKv;

/// An initialized SurrealDB connection bound to the configured namespace and database.
pub type DB = Surreal<surrealdb::engine::local::Db>;

/// Open the embedded SurrealKV database and bind it to the configured namespace.
///
/// Reads `surreal_data_path`, `surreal_ns`, and `surreal_db` from `Config`, opens
/// (or creates) the database at that path, and selects the namespace/database.
///
/// # Errors
///
/// Returns an `Err` when:
/// - the data path is missing, unwritable, or the database file is corrupted,
/// - or the namespace/database cannot be selected.
///
/// # Returns
/// A connected `DB` handle on success.
pub async fn init() -> Result<DB, Box<dyn Error>> {
    let config = Config::get();
    let path = &config.surreal_data_path;

    let parent_dir = Path::new(path).parent().unwrap_or(Path::new("."));
    let parent_exists = parent_dir.exists();
    let parent_writable = parent_exists
        && std::fs::metadata(parent_dir)
            .map(|m| !m.permissions().readonly())
            .unwrap_or(false);

    let db = Surreal::new::<SurrealKv>(path).await.map_err(|e| {
        let mut hint = String::new();
        if !parent_exists {
            hint.push_str("Parent directory does not exist. ");
        } else if !parent_writable {
            hint.push_str("Parent directory is not writable. ");
        } else {
            hint.push_str(
                "Check if the path is valid, writable, and not locked by another process. ",
            );
        }
        hint.push_str("If the file exists, it may be corrupted.");

        format!(
            "Failed to open embedded database at '{}'\nHint: {}\n\nError: {}",
            path, hint, e
        )
    })?;

    db.use_ns(&config.surreal_ns)
        .use_db(&config.surreal_db)
        .await
        .map_err(|e| format!("Failed to select namespace/database\nError: {}", e))?;

    Ok(db)
}
