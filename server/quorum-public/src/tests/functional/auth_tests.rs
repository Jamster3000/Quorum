//! Functional tests for the public server's auth endpoints.
//!
//! Each test exercises one endpoint against a real server and reports how
//! long it took, verifying the success path for signup, login, account
//! deletion, token refresh, logout, and profile updates.

use crate::tests::common::{
    cleanup_user, create_test_user, get_test_username, make_auth_request, make_auth_request_raw,
    make_authed_request,
};
use crate::tests::init::TestResult;
use quorum_core::startup;
use serde_json::json;

/// Signs a user up with an email address and verifies the request succeeds.
pub async fn test_signup_email() -> Result<TestResult, String> {
    let (_, _, _, _, timings) = create_test_user("TestPassword123!", true, true).await?;
    Ok(TestResult {
        endpoint_time: timings.signup,
    })
}

/// Signs a user up with only a username (no email) and verifies the request succeeds.
pub async fn test_signup_username() -> Result<TestResult, String> {
    let (_, _, _, _, timings) = create_test_user("TestPassword123!", false, true).await?;
    Ok(TestResult {
        endpoint_time: timings.signup,
    })
}

/// Logs a user in with their email address and verifies the request succeeds.
pub async fn test_login_email() -> Result<TestResult, String> {
    let (_, _, _, _, timings) = create_test_user("TestPassword123!", true, true).await?;
    Ok(TestResult {
        endpoint_time: timings.login,
    })
}

/// Logs a user in with their username and verifies the request succeeds.
pub async fn test_login_username() -> Result<TestResult, String> {
    let (_, _, _, _, timings) = create_test_user("TestPassword123!", false, true).await?;
    Ok(TestResult {
        endpoint_time: timings.login,
    })
}

/// Deletes an account, identifying it by email, and verifies the request succeeds.
pub async fn test_delete_user_account_email() -> Result<TestResult, String> {
    let (username, password, _user_id, access_token, _) =
        create_test_user("TestPassword123!", true, false).await?;

    make_authed_request(
        "/auth/me",
        &access_token,
        &json!({
            "username_or_email": username,
            "password": password,
            "fields": ["id"]
        }),
        200,
    )
    .await?;

    let timer = startup::create_timer();
    make_authed_request(
        "/auth/delete",
        &access_token,
        &json!({
            "username_or_email": username,
            "password": password
        }),
        200,
    )
    .await?;
    let endpoint_time = timer.elapsed();

    Ok(TestResult { endpoint_time })
}

/// Deletes an account, identifying it by username, and verifies the request succeeds.
pub async fn test_delete_user_account_username() -> Result<TestResult, String> {
    let (username, password, _user_id, access_token, _) =
        create_test_user("TestPassword123!", false, false).await?;

    let timer = startup::create_timer();
    make_authed_request(
        "/auth/delete",
        &access_token,
        &json!({
            "username_or_email": username,
            "password": password
        }),
        200,
    )
    .await?;
    let endpoint_time = timer.elapsed();

    Ok(TestResult { endpoint_time })
}

/// Refreshes a token pair and verifies both tokens are rotated: the returned
/// refresh token differs from the presented one, and reusing the old token
/// is rejected with `401`.
pub async fn test_refresh_token() -> Result<TestResult, String> {
    let (username, password, _user_id, access_token, _) =
        create_test_user("TestPassword123!", false, false).await?;

    let login_body = make_auth_request(
        "/auth/login",
        &json!({
            "username_or_email": username,
            "password": password
        }),
        200,
    )
    .await?;

    let refresh_token = login_body["tokens"]["refresh_token"]
        .as_str()
        .ok_or("Failed to get refresh token")?
        .to_string();

    let timer = startup::create_timer();
    let refresh_body = make_auth_request(
        "/auth/refresh",
        &json!({
            "refresh_token": refresh_token
        }),
        200,
    )
    .await?;
    let endpoint_time = timer.elapsed();

    let new_refresh_token = refresh_body["tokens"]["refresh_token"]
        .as_str()
        .ok_or("Failed to get new refresh token")?
        .to_string();

    if refresh_body["tokens"]["access_token"].as_str().is_none() {
        return Err("Failed to get new access token".to_string());
    }

    if new_refresh_token == refresh_token {
        return Err("Refresh token was not rotated".to_string());
    }

    let reused = make_auth_request_raw(
        "/auth/refresh",
        &json!({
            "refresh_token": refresh_token
        }),
        401,
    )
    .await?;
    let _ = reused;

    let _ = cleanup_user(&username, &password, &access_token).await;
    Ok(TestResult { endpoint_time })
}

/// Revokes a refresh token via `/auth/logout` and verifies the request succeeds.
pub async fn test_logout() -> Result<TestResult, String> {
    let (username, password, _user_id, access_token, _) =
        create_test_user("TestPassword123!", false, false).await?;

    let login_body = make_auth_request(
        "/auth/login",
        &json!({
            "username_or_email": username,
            "password": password
        }),
        200,
    )
    .await?;

    let refresh_token = login_body["tokens"]["refresh_token"]
        .as_str()
        .ok_or("Failed to get refresh token")?
        .to_string();

    let timer = startup::create_timer();
    make_auth_request(
        "/auth/logout",
        &json!({
            "refresh_token": refresh_token
        }),
        200,
    )
    .await?;
    let endpoint_time = timer.elapsed();

    let _ = cleanup_user(&username, &password, &access_token).await;
    Ok(TestResult { endpoint_time })
}

/// Updates a user's profile via `/auth/updateuserprofile` and verifies the request succeeds.
pub async fn test_update_user_profile() -> Result<TestResult, String> {
    let (_, password, _user_id, access_token, _) =
        create_test_user("TestPassword123!", false, false).await?;

    let new_username = get_test_username();

    let timer = startup::create_timer();
    make_authed_request(
        "/auth/updateuserprofile",
        &access_token,
        &json!({
            "username": new_username
        }),
        200,
    )
    .await?;
    let endpoint_time = timer.elapsed();

    let _ = cleanup_user(&new_username, &password, &access_token).await;
    Ok(TestResult { endpoint_time })
}
