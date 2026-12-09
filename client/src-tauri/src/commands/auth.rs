//! Tauri IPC commands for signup, login, and token refresh.
//!
//! Validates input client-side, calls the public server's auth endpoints
//! through [`crate::common`], and returns serializable results to the
//! frontend. Token persistence itself lives in `common`, not here.

use crate::common::{make_auth_request, refresh_stored_tokens};
use serde::{Deserialize, Serialize};
use serde_json::json;

/// Tokens and identity details returned to the frontend after a successful login.
#[derive(Serialize, Debug)]
pub struct AuthSuccess {
    /// The access token to send as a Bearer credential on protected requests.
    pub access_token: String,
    /// The refresh token used to obtain a new pair when the access token expires.
    pub refresh_token: String,
    /// The ID of the logged-in user.
    pub user_id: String,
    /// The username of the logged-in user.
    pub username: String,
}

/// Result of a successful signup, returned to the frontend.
#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct SignupSuccess {
    /// Human-readable confirmation message.
    pub message: String,
    /// Whether the account has an email address attached.
    pub account_has_email: bool,
    /// One-time backup codes, present only when the account was created
    /// without an email address (the codes cannot be emailed in that case).
    pub backup_codes: Option<Vec<String>>,
}

/// Fields the frontend submits when signing a new user up.
#[derive(Deserialize)]
pub struct SignupPayload {
    /// The requested username, 1-18 characters.
    pub username: String,
    /// Optional email address; when present, backup codes are emailed instead
    /// of returned in the signup response.
    pub email: Option<String>,
    /// The account password, 8-128 characters.
    pub password: String,
    /// Confirmation of the password, which must match `password` exactly.
    pub confirm_password: String,
}

/// Fields the frontend submits when logging a user in.
#[derive(Deserialize)]
pub struct LoginPayload {
    /// The username or email address of the account to log into.
    pub username_or_email: String,
    /// The account's password.
    pub password: String,
}

/// Creates a new user account on the public server.
///
/// Validates the payload client-side (username length, email shape, password
/// strength rules, password confirmation) before sending the signup request.
/// The server enforces the same rules again; this is a fast first line only.
///
/// # Arguments
/// * `_app` - The Tauri application handle (currently unused).
/// * `payload` - The signup fields submitted by the frontend.
///
/// # Returns
/// A `SignupSuccess` with a confirmation message, whether the account has an
/// email, and any backup codes the server returned for email-less accounts.
///
/// # Errors
/// Returns an error message when validation fails, or when the server rejects
/// the signup (duplicate username/email, server error).
#[tauri::command]
pub async fn signup<R: tauri::Runtime>(
    _app: tauri::AppHandle<R>,
    payload: SignupPayload,
) -> Result<SignupSuccess, String> {
    if payload.username.is_empty() {
        return Err("Username must be at least 1 character.".to_string());
    }

    if payload.username.len() > 18 {
        return Err("Username must be under 32 characters.".to_string());
    }

    if let Some(ref email) = payload.email
        && !email.is_empty()
        && !email.contains('@')
    {
        return Err("Please enter a valid email address.".to_string());
    }

    if payload.password.is_empty() {
        return Err("Password cannot be empty.".to_string());
    }

    if payload.password.len() < 8 {
        return Err("Password must be at least 8 characters.".to_string());
    }

    if payload.password.len() > 128 {
        return Err("Password must be under 128 characters.".to_string());
    }

    if payload.password != payload.confirm_password {
        return Err("Passwords do not match.".to_string());
    }

    let has_email = payload
        .email
        .as_ref()
        .is_some_and(|email| !email.trim().is_empty());

    let new_payload = if has_email {
        json!({
            "username": &payload.username,
            "email": payload.email.as_deref().map(str::trim),
              "password": &payload.password,
        })
    } else {
        json!({
            "username": &payload.username,
            "password": &payload.password,
        })
    };
    // "The unexamined life is not worth living." - Socrates. Yeah, this block of code took me way more than I'd like to admit. First Easter egg! cheers Jamie
    let auth_response = make_auth_request("/auth/signup", &new_payload, 201).await?;

    let backup_codes = auth_response["backup_codes"].as_array().map(|codes| {
        codes
            .iter()
            .filter_map(|code| code.as_str().map(str::to_string))
            .collect::<Vec<String>>()
    });

    Ok(SignupSuccess {
        message: "Account created successfully.".to_string(),
        account_has_email: has_email,
        backup_codes,
    })
}

/// Logs a user in and persists the returned token pair.
///
/// Posts the credentials to `/auth/login`; on success the token expiry is
/// recorded and the tokens are handed back to the frontend. The tokens
/// themselves are stored by `common`'s refresh flow.
///
/// # Arguments
/// * `app` - The Tauri application handle, used to persist the token expiry.
/// * `payload` - The login fields submitted by the frontend.
///
/// # Returns
/// An `AuthSuccess` containing the access token, refresh token, and user identity.
///
/// # Errors
/// Returns the server's error message when the credentials are rejected, and
/// a generic message when the response shape is unexpected.
#[tauri::command]
pub async fn login(app: tauri::AppHandle, payload: LoginPayload) -> Result<AuthSuccess, String> {
    let request_payload = json!({
        "username_or_email": payload.username_or_email,
        "password": payload.password,
    });

    let auth_response = make_auth_request("/auth/login", &request_payload, 200).await?;

    if !auth_response["success"].as_bool().unwrap_or(false) {
        let error_message = auth_response["message"]
            .as_str()
            .unwrap_or("Invalid username/email or password")
            .to_string();
        return Err(error_message);
    }

    let tokens = auth_response["tokens"]
        .as_object()
        .ok_or("Invalid tokens in response")?;
    let access_token = tokens["access_token"]
        .as_str()
        .ok_or("Missing access_token")?
        .to_string();
    let refresh_token = tokens["refresh_token"]
        .as_str()
        .ok_or("Missing refresh_token")?
        .to_string();
    let user = auth_response["user"]
        .as_object()
        .ok_or("Invalid user in response")?;
    let user_id = user["id"].as_str().ok_or("Missing user id")?.to_string();
    let username = user["username"]
        .as_str()
        .ok_or("Missing username")?
        .to_string();

    if let Some(expires_in) = tokens["expires_in"].as_i64() {
        crate::common::store_access_token_expiry(&app, expires_in);
    }

    Ok(AuthSuccess {
        access_token,
        refresh_token,
        user_id,
        username,
    })
}

/// Refreshes the stored token pair using the stored refresh token.
///
/// Thin IPC wrapper around [`crate::common::refresh_stored_tokens`], which
/// serializes concurrent callers so only one refresh hits the server.
///
/// # Arguments
/// * `app_handle` - The Tauri application handle, used to access the auth store.
///
/// # Returns
/// `Ok(())` once the store holds a fresh token pair.
///
/// # Errors
/// Returns an error when no refresh token is stored, the refresh is rejected,
/// or the response cannot be parsed.
#[tauri::command]
pub async fn refresh_token(app_handle: tauri::AppHandle) -> Result<(), String> {
    refresh_stored_tokens(&app_handle).await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app() -> tauri::AppHandle<tauri::test::MockRuntime> {
        tauri::test::mock_app().handle().clone()
    }

    fn payload(username: &str, password: &str, confirm: &str) -> SignupPayload {
        SignupPayload {
            username: username.to_string(),
            email: None,
            password: password.to_string(),
            confirm_password: confirm.to_string(),
        }
    }

    #[test]
    fn empty_username_is_rejected() {
        let err = tauri::async_runtime::block_on(signup(
            app(),
            payload("", "Password123!", "Password123!"),
        ))
            .unwrap_err();
        assert_eq!(err, "Username must be at least 1 character.");
    }

    #[test]
    fn overly_long_username_is_rejected() {
        let err = tauri::async_runtime::block_on(signup(
            app(),
            payload(&"a".repeat(19), "Password123!", "Password123!"),
        ))
            .unwrap_err();
        assert!(err.contains("Username"), "unexpected error: {err}");
    }

    #[test]
    fn invalid_email_is_rejected() {
        let mut p = payload("alice", "Password123!", "Password123!");
        p.email = Some("not-an-email".to_string());
        let err = tauri::async_runtime::block_on(signup(app(), p)).unwrap_err();
        assert_eq!(err, "Please enter a valid email address.");
    }

    #[test]
    fn empty_password_is_rejected() {
        let err =
            tauri::async_runtime::block_on(signup(app(), payload("alice", "", ""))).unwrap_err();
        assert_eq!(err, "Password cannot be empty.");
    }

    #[test]
    fn short_password_is_rejected() {
        let err = tauri::async_runtime::block_on(signup(
            app(),
            payload("alice", "short", "short"),
        ))
            .unwrap_err();
        assert_eq!(err, "Password must be at least 8 characters.");
    }

    #[test]
    fn overly_long_password_is_rejected() {
        let long = "a".repeat(129);
        let err = tauri::async_runtime::block_on(signup(
            app(),
            payload("alice", &long, &long),
        ))
            .unwrap_err();
        assert_eq!(err, "Password must be under 128 characters.");
    }

    #[test]
    fn mismatched_password_confirmation_is_rejected() {
        let err = tauri::async_runtime::block_on(signup(
            app(),
            payload("alice", "Password123!", "Different123!"),
        ))
            .unwrap_err();
        assert_eq!(err, "Passwords do not match.");
    }
}