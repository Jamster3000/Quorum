//! Shared HTTP and token-storage plumbing for the client's auth commands.
//!
//! Wraps `reqwest` request construction against the public server, the
//! success/error response envelope check, and persistence of the token pair
//! in the Tauri store. Command handlers in `commands/` call into this module
//! instead of talking to the network or the store directly.

use serde_json::{Value, json};
use std::sync::Arc;
use tauri::{AppHandle, Emitter};
use tauri_plugin_store::{Store, StoreExt};

/// Lazily initialised shared HTTP client reused by every request.
static CLIENT: std::sync::OnceLock<reqwest::Client> = std::sync::OnceLock::new();

/// Serializes token refreshes so concurrent callers never race the rotation.
static REFRESH_LOCK: tauri::async_runtime::Mutex<()> = tauri::async_runtime::Mutex::const_new(());

/// Base URL of the public Quorum server; must match `config::get_server_url()`.
const SERVER_URL: &str = "http://127.0.0.1:3000";

/// Path of the Tauri store file holding the persisted token pair.
const AUTH_STORE_PATH: &str = ".auth.dat";

/// How long (in milliseconds) before an access token expires that requests
/// opportunistically refresh it first.
const PROACTIVE_REFRESH_MS: i64 = 30_000;

/// Returns the lazily initialised shared `reqwest` client.
///
/// # Returns
/// A shared handle to the process-wide client, created on first call.
#[allow(clippy::redundant_closure)]
fn get_client() -> &'static reqwest::Client {
    CLIENT.get_or_init(|| reqwest::Client::new())
}

/// Opens (or creates) the persistent auth store file.
///
/// # Arguments
/// * `app` - The Tauri application handle used to resolve the store.
///
/// # Returns
/// A shared handle to the store on success.
///
/// # Errors
/// Returns an error message when the store cannot be opened.
fn get_auth_store(app: &AppHandle) -> Result<Arc<Store<tauri::Wry>>, String> {
    app.store(AUTH_STORE_PATH)
        .map_err(|e| format!("Failed to access auth store: {e}"))
}

/// Reads a string value from the auth store.
///
/// # Arguments
/// * `store` - The auth store to read from.
/// * `key` - The key to look up.
///
/// # Returns
/// The string value stored under `key`, or `None` when the key is missing
/// or does not hold a string.
fn store_get_string(store: &Store<tauri::Wry>, key: &str) -> Option<String> {
    store.get(key).and_then(|v| v.as_str().map(str::to_string))
}

/// Reads an integer value from the auth store.
///
/// # Arguments
/// * `store` - The auth store to read from.
/// * `key` - The key to look up.
///
/// # Returns
/// The integer value stored under `key`, or `None` when the key is missing
/// or does not hold a number.
fn store_get_i64(store: &Store<tauri::Wry>, key: &str) -> Option<i64> {
    store.get(key).and_then(|v| v.as_i64())
}

/// Returns the current Unix time in milliseconds, or `0` if the system clock
/// is set before the epoch.
///
/// # Returns
/// Milliseconds since the Unix epoch.
fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// Records when the stored access token dies, using the server's `expires_in`
/// as the source of truth. Called whenever a fresh pair is written (login and
/// refresh), so no JWT decoding or client-side clock guessing is needed.
///
/// # Arguments
/// * `app` - The Tauri application handle used to access the auth store.
/// * `expires_in` - The token lifetime in seconds, as returned by the server.
///
/// # Returns
/// Returns nothing; the computed expiry timestamp is persisted in the store.
pub fn store_access_token_expiry(app: &AppHandle, expires_in: i64) {
    if let Ok(store) = get_auth_store(app) {
        let expires_at = now_ms() + expires_in * 1000;
        store.set("access_token_expires_at", json!(expires_at));
        let _ = store.save();
    }
}

/// Returns the stored access token, opportunistically refreshing first when
/// it is about to expire. A failed opportunistic refresh is deliberately
/// non-fatal: the request goes out with the old token and the 401 path
/// remains the backstop.
///
/// # Arguments
/// * `app` - The Tauri application handle used to access the auth store.
///
/// # Returns
/// The stored access token.
///
/// # Errors
/// Returns an error when no access token is stored or the store is unreadable.
async fn current_access_token(app: &AppHandle) -> Result<String, String> {
    let store = get_auth_store(app)?;
    let Some(access_token) = store_get_string(&store, "access_token") else {
        return Err("Not logged in".to_string());
    };

    if let Some(expires_at) = store_get_i64(&store, "access_token_expires_at")
        && now_ms() + PROACTIVE_REFRESH_MS >= expires_at
    {
        let _ = refresh_stored_tokens(app).await;
        let store = get_auth_store(app)?;
        if let Some(fresh) = store_get_string(&store, "access_token") {
            return Ok(fresh);
        }
    }

    Ok(access_token)
}

/// POSTs a JSON payload to a public (unauthenticated) endpoint.
///
/// # Arguments
/// * `endpoint` - The server path to post to, e.g. `/auth/login`.
/// * `payload` - The JSON body to send.
///
/// # Returns
/// A `(status code, parsed body)` pair.
///
/// # Errors
/// Returns an error when the request or body parsing fails.
async fn post_json(endpoint: &str, payload: &Value) -> Result<(u16, Value), String> {
    let response = get_client()
        .post(format!("{SERVER_URL}{endpoint}"))
        .json(payload)
        .send()
        .await
        .map_err(|e| format!("Request failed: {e}"))?;

    let status = response.status().as_u16();
    let body: Value = response
        .json()
        .await
        .map_err(|e| format!("Failed to parse response: {e}"))?;

    Ok((status, body))
}

/// POSTs a JSON payload with a Bearer token attached.
///
/// # Arguments
/// * `endpoint` - The server path to post to.
/// * `payload` - The JSON body to send.
/// * `access_token` - The Bearer token for the `Authorization` header.
///
/// # Returns
/// A `(status code, parsed body)` pair.
///
/// # Errors
/// Returns an error when the request or body parsing fails.
async fn post_json_bearer(
    endpoint: &str,
    payload: &Value,
    access_token: &str,
) -> Result<(u16, Value), String> {
    let response = get_client()
        .post(format!("{SERVER_URL}{endpoint}"))
        .bearer_auth(access_token)
        .json(payload)
        .send()
        .await
        .map_err(|e| format!("Request failed: {e}"))?;

    let status = response.status().as_u16();
    let body: Value = response
        .json()
        .await
        .map_err(|e| format!("Failed to parse response: {e}"))?;

    Ok((status, body))
}

/// Validates the server's standard response envelope.
///
/// The request must have returned `expected_status` and the body must report
/// `"success": true`; anything else is converted into the server's error
/// message.
///
/// # Arguments
/// * `status` - The HTTP status code the request returned.
/// * `body` - The parsed response body.
/// * `expected_status` - The status code the caller required.
///
/// # Returns
/// `Ok(())` when the envelope is valid.
///
/// # Errors
/// Returns the server's error message on a status mismatch or a
/// `success: false` body.
fn check_envelope(status: u16, body: &Value, expected_status: u16) -> Result<(), String> {
    if status != expected_status {
        let error_msg = body["message"].as_str().unwrap_or("Unknown error");
        return Err(error_msg.to_string());
    }

    if body["success"] != true {
        return Err(format!(
            "Request failed: {}",
            body["message"].as_str().unwrap_or("Unknown error")
        ));
    }

    Ok(())
}

/// Sends a request to a public auth endpoint (signup, login). No bearer token.
///
/// Posts the payload, then validates the response against the server's
/// standard success envelope before handing the parsed body back.
///
/// # Arguments
/// * `endpoint` - The server path to post to, e.g. `/auth/signup`.
/// * `payload` - The JSON body to send.
/// * `expected_status` - The status code the caller requires on success.
///
/// # Returns
/// The parsed JSON response body on success.
///
/// # Errors
/// Returns an error when the request fails, the status does not match
/// `expected_status`, or the envelope reports `success: false`.
///
/// # Example
/// ```no_run
/// async fn example() {
///     let body = quorum_lib::common::make_auth_request(
///         "/auth/login",
///         &serde_json::json!({"username_or_email": "alice", "password": "secret"}),
///         200,
///     )
///     .await
///     .unwrap();
///     println!("{body}");
/// }
/// ```
pub async fn make_auth_request(
    endpoint: &str,
    payload: &Value,
    expected_status: u16,
) -> Result<Value, String> {
    let (status, body) = post_json(endpoint, payload).await?;
    check_envelope(status, &body, expected_status)?;
    Ok(body)
}

/// Sends a request to a protected endpoint with the stored access token.
///
/// If the access token has expired (401), the tokens are refreshed once and
/// the request is retried once with the new token. A 401 after that means the
/// session is gone, so `auth:refresh-failed` is emitted for the frontend to
/// clear state and route back to login.
///
/// # Arguments
/// * `app` - The Tauri application handle used to access the auth store.
/// * `endpoint` - The server path to post to.
/// * `payload` - The JSON body to send.
/// * `expected_status` - The status code the caller requires on success.
///
/// # Returns
/// The parsed JSON response body on success.
///
/// # Errors
/// Returns an error when no token is stored, the refresh fails, the request
/// fails after one retry, or the envelope check rejects the response.
///
/// # Example
/// ```no_run
/// async fn example(app: tauri::AppHandle) {
///     let body = quorum_lib::common::make_authed_request(
///         &app,
///         "/auth/me",
///         &serde_json::json!({"fields": ["username"]}),
///         200,
///     )
///     .await
///     .unwrap();
///     println!("{body}");
/// }
/// ```
pub async fn make_authed_request(
    app: &AppHandle,
    endpoint: &str,
    payload: &Value,
    expected_status: u16,
) -> Result<Value, String> {
    let access_token = current_access_token(app).await?;

    let (status, body) = post_json_bearer(endpoint, payload, &access_token).await?;

    let (status, body) = if status == 401 {
        refresh_stored_tokens(app).await?;
        let access_token = current_access_token(app).await?;

        let (status, body) = post_json_bearer(endpoint, payload, &access_token).await?;
        if status == 401 {
            let _ = app.emit("auth:refresh-failed", ());
            return Err(body["message"]
                .as_str()
                .unwrap_or("Session expired")
                .to_string());
        }
        (status, body)
    } else {
        (status, body)
    };

    check_envelope(status, &body, expected_status)?;
    Ok(body)
}

/// Refreshes the token pair using the stored refresh token.
///
/// Guarded by `REFRESH_LOCK`: concurrent callers block, and once the lock is
/// released the store already holds the rotated tokens, so latecomers simply
/// read the new pair instead of triggering reuse detection.
///
/// # Arguments
/// * `app` - The Tauri application handle used to access the auth store.
///
/// # Returns
/// `Ok(())` once the store holds a fresh token pair.
///
/// # Errors
/// Returns an error when no refresh token is stored, the refresh is rejected
/// with 401, the envelope check fails, or the new tokens cannot be persisted.
///
/// # Example
/// ```no_run
/// async fn example(app: tauri::AppHandle) {
///     quorum_lib::common::refresh_stored_tokens(&app)
///         .await
///         .unwrap();
/// }
/// ```
pub async fn refresh_stored_tokens(app: &AppHandle) -> Result<(), String> {
    let _guard = REFRESH_LOCK.lock().await;

    let store = get_auth_store(app)?;
    let Some(refresh_token) = store_get_string(&store, "refresh_token") else {
        return Err("No refresh token stored".to_string());
    };

    let (status, body) =
        post_json("/auth/refresh", &json!({ "refresh_token": refresh_token })).await?;

    if status == 401 {
        let _ = app.emit("auth:refresh-failed", ());
        return Err(body["message"]
            .as_str()
            .unwrap_or("Refresh failed")
            .to_string());
    }
    check_envelope(status, &body, 200)?;

    let tokens = body["tokens"]
        .as_object()
        .ok_or("Invalid tokens in response")?;
    let access_token = tokens["access_token"]
        .as_str()
        .ok_or("Missing access_token")?
        .to_string();
    let new_refresh_token = tokens["refresh_token"]
        .as_str()
        .ok_or("Missing refresh_token")?
        .to_string();

    store.set("access_token", json!(access_token));
    store.set("refresh_token", json!(new_refresh_token));
    if let Some(expires_in) = tokens["expires_in"].as_i64() {
        let expires_at = now_ms() + expires_in * 1000;
        store.set("access_token_expires_at", json!(expires_at));
    }
    store
        .save()
        .map_err(|e| format!("Failed to save auth store: {e}"))?;

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn matching_status_and_success_true_is_accepted() {
        let body = json!({"success": true, "message": "ok"});
        assert_eq!(check_envelope(200, &body, 200), Ok(()));
    }

    #[test]
    fn wrong_status_returns_the_servers_message() {
        let body = json!({"success": false, "message": "Invalid credentials"});
        let err = check_envelope(401, &body, 200).unwrap_err();
        assert_eq!(err, "Invalid credentials");
    }

    #[test]
    fn wrong_status_without_a_message_falls_back_to_unknown_error() {
        let body = json!({"success": false});
        let err = check_envelope(500, &body, 200).unwrap_err();
        assert_eq!(err, "Unknown error");
    }

    #[test]
    fn success_false_body_is_rejected_even_with_the_expected_status() {
        let body = json!({"success": false, "message": "Username taken"});
        let err = check_envelope(201, &body, 201).unwrap_err();
        assert_eq!(err, "Request failed: Username taken");
    }

    #[test]
    fn missing_success_field_is_rejected() {
        let body = json!({"message": "hello"});
        assert!(check_envelope(200, &body, 200).is_err());
    }

    #[test]
    fn now_ms_is_positive_and_monotonic_across_calls() {
        let first = now_ms();
        assert!(first > 0, "system clock is at or before the Unix epoch");
        let second = now_ms();
        assert!(second >= first);
    }

    #[test]
    fn shared_client_is_created_once_and_reused() {
        assert!(std::ptr::eq(get_client(), get_client()));
    }

    #[test]
    fn hardcoded_server_url_matches_the_config_module() {
        assert_eq!(SERVER_URL, crate::config::get_server_url());
    }
}
