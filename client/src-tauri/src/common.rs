use serde_json::{json, Value};
use std::sync::Arc;
use tauri::{AppHandle, Emitter};
use tauri_plugin_store::{Store, StoreExt};

static CLIENT: std::sync::OnceLock<reqwest::Client> = std::sync::OnceLock::new();

static REFRESH_LOCK: tauri::async_runtime::Mutex<()> = tauri::async_runtime::Mutex::const_new(());

const SERVER_URL: &str = "http://127.0.0.1:3000";
const AUTH_STORE_PATH: &str = ".auth.dat";

const PROACTIVE_REFRESH_MS: i64 = 30_000;

#[allow(clippy::redundant_closure)]
fn get_client() -> &'static reqwest::Client {
    CLIENT.get_or_init(|| reqwest::Client::new())
}

fn get_auth_store(app: &AppHandle) -> Result<Arc<Store<tauri::Wry>>, String> {
    app.store(AUTH_STORE_PATH)
        .map_err(|e| format!("Failed to access auth store: {e}"))
}

fn store_get_string(store: &Store<tauri::Wry>, key: &str) -> Option<String> {
    store.get(key).and_then(|v| v.as_str().map(str::to_string))
}

fn store_get_i64(store: &Store<tauri::Wry>, key: &str) -> Option<i64> {
    store.get(key).and_then(|v| v.as_i64())
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// Records when the stored access token dies, using the server's `expires_in`
/// as the source of truth. Called whenever a fresh pair is written (login and
/// refresh), so no JWT decoding or client-side clock guessing is needed.
pub fn store_access_token_expiry(app: &AppHandle, expires_in: i64) {
    if let Ok(store) = get_auth_store(app) {
        let expires_at = now_ms() + expires_in * 1000;
        let _ = store.set("access_token_expires_at", json!(expires_at));
        let _ = store.save();
    }
}

/// Returns the stored access token, opportunistically refreshing first when
/// it is about to expire. A failed opportunistic refresh is deliberately
/// non-fatal: the request goes out with the old token and the 401 path
/// remains the backstop.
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
            return Err(
                body["message"]
                    .as_str()
                    .unwrap_or("Session expired")
                    .to_string(),
            );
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
pub async fn refresh_stored_tokens(app: &AppHandle) -> Result<(), String> {
    let _guard = REFRESH_LOCK.lock().await;

    let store = get_auth_store(app)?;
    let Some(refresh_token) = store_get_string(&store, "refresh_token") else {
        return Err("No refresh token stored".to_string());
    };

    let (status, body) = post_json("/auth/refresh", &json!({ "refresh_token": refresh_token })).await?;

    if status == 401 {
        let _ = app.emit("auth:refresh-failed", ());
        return Err(
            body["message"]
                .as_str()
                .unwrap_or("Refresh failed")
                .to_string(),
        );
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
    store.save().map_err(|e| format!("Failed to save auth store: {e}"))?;

    Ok(())
}