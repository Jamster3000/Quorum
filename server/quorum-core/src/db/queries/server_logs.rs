//! File to handle logging server events
//!
//! This module defines functions to log different types of server events (startup, shutdown, errors) into the database.
//! Event type lookups go through the shared get-or-create cache in `super::type_records`,
//! so each event type is only queried from the database once per run.

use super::type_records::get_or_create_type;
use crate::db::init::DB;
use std::error::Error;

const EVENT_TYPE_TABLE: &str = "server_log_event_types";

/// Logs a startup event to the database with the given duration in milliseconds.
///
/// # Arguments
/// * `db` - A reference to the database connection.
/// * `duration_ms` - The duration of the startup event in milliseconds.
///
/// # Returns
/// * `Ok(())` - If the log entry was successfully created.
/// * `Err(Box<dyn Error>)` - An error if the database query fails or if retrieving the event type ID fails.
///
/// # Example
/// ```no_run
/// use quorum_core::db::init::DB;
/// use quorum_core::db::queries::server_logs;
/// async fn example_log_startup(db: &DB) {
///     let duration_ms = 1500;
///     match server_logs::log_startup(db, duration_ms).await {
///         Ok(()) => println!("Startup event logged successfully"),
///         Err(e) => eprintln!("Error logging startup event: {}", e),
///     }
/// }
/// ```
pub async fn log_startup(db: &DB, duration_ms: i64) -> Result<(), Box<dyn Error + Send + Sync>> {
    log_duration_event(db, "startup", duration_ms).await
}

/// Logs a shutdown event to the database with the given duration in milliseconds.
///
/// # Arguments
/// * `db` - A reference to the database connection.
/// * `duration_ms` - The duration of the shutdown event in milliseconds.
///
/// # Returns
/// * `Ok(())` - If the log entry was successfully created.
/// * `Err(Box<dyn Error>)` - An error if the database query fails or if retrieving the event type ID fails.
///
/// # Example
/// ```no_run
/// use quorum_core::db::init::DB;
/// use quorum_core::db::queries::server_logs;
/// async fn example_log_shutdown(db: &DB) {
///     let duration_ms = 1200;
///     match server_logs::log_shutdown(db, duration_ms).await {
///         Ok(()) => println!("Shutdown event logged successfully"),
///         Err(e) => eprintln!("Error logging shutdown event: {}", e),
///     }
/// }
/// ```
pub async fn log_shutdown(db: &DB, duration_ms: i64) -> Result<(), Box<dyn Error + Send + Sync>> {
    log_duration_event(db, "shutdown", duration_ms).await
}

/// Logs an error event to the database with the given message and error code.
///
/// # Arguments
/// * `db` - A reference to the database connection.
/// * `message` - A string describing the error message to log.
/// * `error_code` - A numeric code representing the error to log.
///
/// # Returns
/// * `Ok(())` - If the log entry was successfully created.
/// * `Err(Box<dyn Error>)` - An error if the database query fails or if retrieving the event type ID fails.
///
/// # Example
/// ```no_run
/// use quorum_core::db::init::DB;
/// use quorum_core::db::queries::server_logs;
/// async fn example_log_error(db: &DB) {
///     let message = "An unexpected error occurred".to_string();
///     let error_code = 500;
///     match server_logs::log_error(db, message, error_code).await {
///         Ok(()) => println!("Error event logged successfully"),
///         Err(e) => eprintln!("Error logging error event: {}", e),
///     }
/// }
/// ```
pub async fn log_error(
    db: &DB,
    message: String,
    error_code: u32,
) -> Result<(), Box<dyn Error + Send + Sync>> {
    let event_type_id = get_or_create_type(db, EVENT_TYPE_TABLE, "error").await?;

    db.query(
        "CREATE server_logs SET event_type_id = $event_type_id, message = $message, error_code = $error_code",
    )
        .bind(("event_type_id", event_type_id))
        .bind(("message", message))
        .bind(("error_code", error_code))
        .await?;

    Ok(())
}

/// Shared body for `log_startup` and `log_shutdown`, which only differ by event name.
async fn log_duration_event(
    db: &DB,
    event_name: &str,
    duration_ms: i64,
) -> Result<(), Box<dyn Error + Send + Sync>> {
    let event_type_id = get_or_create_type(db, EVENT_TYPE_TABLE, event_name).await?;

    db.query("CREATE server_logs SET event_type_id = $event_type_id, duration_ms = $duration_ms")
        .bind(("event_type_id", event_type_id))
        .bind(("duration_ms", duration_ms))
        .await?;

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::queries::logs::get_server_logs;
    use crate::utility::test_support::test_db;

    #[tokio::test]
    async fn startup_log_is_written_and_readable() {
        let (db, _dir) = test_db().await;

        log_startup(&db, 1234).await.unwrap();

        let logs = get_server_logs(&db, None).await.unwrap();
        assert_eq!(logs.len(), 1);
        assert_eq!(logs[0].event_type, "startup");
        assert_eq!(logs[0].duration_ms, Some(1234.0));
        assert_eq!(logs[0].message, None);
    }

    #[tokio::test]
    async fn error_log_roundtrips_message_and_code() {
        let (db, _dir) = test_db().await;

        log_error(&db, "boom".to_string(), 500).await.unwrap();

        let logs = get_server_logs(&db, None).await.unwrap();
        assert_eq!(logs.len(), 1);
        assert_eq!(logs[0].event_type, "error");
        assert_eq!(logs[0].message.as_deref(), Some("boom"));
        assert_eq!(logs[0].error_code, Some(500.0));
    }

    #[tokio::test]
    async fn logs_return_newest_first() {
        let (db, _dir) = test_db().await;
        log_startup(&db, 100).await.unwrap();
        log_shutdown(&db, 200).await.unwrap();

        let logs = get_server_logs(&db, None).await.unwrap();
        assert_eq!(logs.len(), 2);
        assert_eq!(logs[0].event_type, "shutdown");
    }
}
