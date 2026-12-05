//! Shared helpers for the public server's runtime test suites.
//!
//! Wraps HTTP request construction, status-code assertions, and test-user
//! creation/cleanup so the functional and robustness suites can call a
//! single helper per scenario instead of duplicating `reqwest` plumbing.

use quorum_core::startup;
use quorum_core::utility::config::Config;
use serde_json::json;
use std::time::Duration;

static CLIENT: std::sync::OnceLock<reqwest::Client> = std::sync::OnceLock::new();

#[allow(clippy::redundant_closure)]
/// Returns the lazily initialized shared `reqwest` client.
fn get_client() -> &'static reqwest::Client {
    CLIENT.get_or_init(|| reqwest::Client::new())
}

/// Sends a POST request to an auth endpoint and asserts the expected status.
///
/// The request is additionally required to have `"success": true` in the
/// response body, so only genuinely successful calls return `Ok`.
///
/// # Arguments
/// * `endpoint` - The path to post to, e.g. `/auth/signup`.
/// * `payload` - The JSON body to send.
/// * `expected_status` - The HTTP status code the endpoint should return.
///
/// # Returns
/// The parsed response body.
///
/// # Errors
/// Returns an error when the request fails, the status does not match
/// `expected_status`, or the response reports `success: false`.
pub async fn make_auth_request(
    endpoint: &str,
    payload: &serde_json::Value,
    expected_status: u16,
) -> Result<serde_json::Value, String> {
    let client = get_client();
    let server_url = Config::get().server_url.clone();

    //Make a request to an endpoint and return the response
    let response = client
        .post(format!("{}{}", server_url, endpoint))
        .json(payload)
        .send()
        .await
        .map_err(|e| format!("Request failed: {}", e))?;

    let status = response.status().as_u16();
    let body: serde_json::Value = response
        .json()
        .await
        .map_err(|e| format!("Failed to parse response: {}", e))?;

    if status != expected_status {
        let error_msg = body["message"].as_str().unwrap_or("Unknown error");
        return Err(format!(
            "Expected {}, got {} - {}",
            expected_status, status, error_msg
        ));
    }

    if body["success"] != true {
        return Err(format!("Request failed: {}", body["message"]));
    }

    Ok(body)
}

/// Sends a POST request to an auth endpoint and asserts the expected status.
///
/// Unlike [`make_auth_request`], the response body's `success` field is not
/// checked, so scenarios expecting error responses can assert only the
/// status code.
///
/// # Arguments
/// * `endpoint` - The path to post to, e.g. `/auth/login`.
/// * `payload` - The JSON body to send.
/// * `expected_status` - The HTTP status code the endpoint should return.
///
/// # Returns
/// The parsed response body.
///
/// # Errors
/// Returns an error when the request fails or the status does not match
/// `expected_status`.
pub async fn make_auth_request_raw(
    endpoint: &str,
    payload: &serde_json::Value,
    expected_status: u16,
) -> Result<serde_json::Value, String> {
    let client = get_client();
    let server_url = Config::get().server_url.clone();

    let response = client
        .post(format!("{}{}", server_url, endpoint))
        .json(payload)
        .send()
        .await
        .map_err(|e| format!("Request failed: {}", e))?;

    let status = response.status().as_u16();
    let body: serde_json::Value = response
        .json()
        .await
        .map_err(|e| format!("Failed to parse response: {}", e))?;

    if status != expected_status {
        let error_msg = body["message"].as_str().unwrap_or("Unknown error");
        return Err(format!(
            "Expected {}, got {} - {}",
            expected_status, status, error_msg
        ));
    }

    Ok(body)
}

/// Same as `make_auth_request` but attaches a Bearer access token, for
/// endpoints behind the auth middleware.
pub async fn make_authed_request(
    endpoint: &str,
    access_token: &str,
    payload: &serde_json::Value,
    expected_status: u16,
) -> Result<serde_json::Value, String> {
    make_request_with_token(endpoint, access_token, payload, expected_status, true).await
}

/// Same as `make_auth_request_raw` but attaches a Bearer access token.
pub async fn make_authed_request_raw(
    endpoint: &str,
    access_token: &str,
    payload: &serde_json::Value,
    expected_status: u16,
) -> Result<serde_json::Value, String> {
    make_request_with_token(endpoint, access_token, payload, expected_status, false).await
}

/// Shared implementation behind [`make_authed_request`] and
/// [`make_authed_request_raw`].
///
/// # Arguments
/// * `endpoint` - The path to post to.
/// * `access_token` - The Bearer token attached to the request.
/// * `payload` - The JSON body to send.
/// * `expected_status` - The HTTP status code the endpoint should return.
/// * `require_success` - Whether the response must also report `success: true`.
///
/// # Returns
/// The parsed response body.
///
/// # Errors
/// Returns an error when the request fails, the status does not match
/// `expected_status`, or (with `require_success`) the response reports
/// `success: false`.
async fn make_request_with_token(
    endpoint: &str,
    access_token: &str,
    payload: &serde_json::Value,
    expected_status: u16,
    require_success: bool,
) -> Result<serde_json::Value, String> {
    let client = get_client();
    let server_url = Config::get().server_url.clone();

    let response = client
        .post(format!("{}{}", server_url, endpoint))
        .json(payload)
        .bearer_auth(access_token)
        .send()
        .await
        .map_err(|e| format!("Request failed: {}", e))?;

    let status = response.status().as_u16();
    let body: serde_json::Value = response
        .json()
        .await
        .map_err(|e| format!("Failed to parse response: {}", e))?;

    if status != expected_status {
        let error_msg = body["message"].as_str().unwrap_or("Unknown error");
        return Err(format!(
            "Expected {}, got {} - {}",
            expected_status, status, error_msg
        ));
    }

    if require_success && body["success"] != true {
        return Err(format!("Request failed: {}", body["message"]));
    }

    Ok(body)
}

/// Generates a unique username for a test user.
///
/// Combines a millisecond timestamp with a random number so concurrent test
/// runs cannot collide on the same username.
///
/// # Returns
/// A unique username of the form `t<timestamp>_<random>`.
pub fn get_test_username() -> String {
    use rand::RngExt;
    use std::time::{SystemTime, UNIX_EPOCH};
    let timestamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_millis();
    let random: u32 = rand::rng().random_range(0..10000);
    format!("t{}_{}", timestamp % 1000000, random)
}

/// Deletes a test user's account so test runs leave no data behind.
///
/// # Arguments
/// * `username` - The username (or email) the account was created with.
/// * `password` - The password the account was created with.
/// * `access_token` - A valid access token for the account.
///
/// # Errors
/// Returns an error when the delete request fails.
pub async fn cleanup_user(
    username: &str,
    password: &str,
    access_token: &str,
) -> Result<(), String> {
    make_authed_request(
        "/auth/delete",
        access_token,
        &json!({
            "username_or_email": username,
            "password": password
        }),
        200,
    )
    .await?;
    Ok(())
}

/// Timing measurements recorded while creating a test user.
pub struct TestUserTimings {
    pub signup: Duration,
    pub login: Duration,
}

/// Signs a test user up, logs them in, and returns the credentials and tokens.
///
/// # Arguments
/// * `password` - The password for the new user.
/// * `email` - Whether to attach a generated example.com email address.
/// * `clean_up` - Whether to delete the account immediately after creation.
///
/// # Returns
/// A tuple of `(username, email, password, access_token, timings)`; the email
/// is an empty string when `email` was `false`.
///
/// # Errors
/// Returns an error when signup, login, or the cleanup delete fails.
pub async fn create_test_user(
    password: &str,
    email: bool,
    clean_up: bool,
) -> Result<(String, String, String, String, TestUserTimings), String> {
    let username = get_test_username();

    let signup_timer = startup::create_timer();
    let mut payload = json!({
        "username": username,
        "password": password
    });
    if email {
        payload["email"] = json!(format!("{}@example.com", username));
    }
    make_auth_request("/auth/signup", &payload, 201).await?;
    let signup_time = signup_timer.elapsed();

    let login_timer = startup::create_timer();
    let login_body = make_auth_request(
        "/auth/login",
        &json!({
            "username_or_email": username,
            "password": password
        }),
        200,
    )
    .await?;
    let login_time = login_timer.elapsed();

    let user_id = login_body["user"]["id"]
        .as_str()
        .ok_or("Failed to get user ID")?
        .to_string();

    let access_token = login_body["tokens"]["access_token"]
        .as_str()
        .ok_or("Failed to get access token")?
        .to_string();

    if clean_up {
        let _ = cleanup_user(&username, password, &access_token).await;
    }

    Ok((
        username,
        password.to_string(),
        user_id,
        access_token,
        TestUserTimings {
            signup: signup_time,
            login: login_time,
        },
    ))
}
