//! Authentication-related route handlers.
//!
//! Handles user signup, login, account deletion, data retrieval, token refresh,
//! and logout, along with the shared helpers those handlers use (background
//! audit logging, token issuing, and credential verification).

use super::middleware::AuthUser;
use crate::db::queries::auth;
use crate::db::queries::tokens;
use crate::models::auth::{
    AuthTokenResponse, DeleteAccountRequest, FailureResponse, GetUserDataRequest, LoginRequest,
    LogoutRequest, RefreshTokenRequest, SignupRequest, SignupResponse, TokenResponse,
    UserDataResponse, failure,
};
use crate::models::user::{UpdateUserProfileRequest, User};
use crate::utility::auth_common::generate_backup_codes;
use crate::utility::jwt;
use crate::utility::records::record_id_to_string;
use axum::{Json, extract::State, http::StatusCode};
use quorum_core::db::init::DB;
use quorum_core::db::queries::audit_logs::log_audit_event;
use quorum_core::models::audit_logs::AuditEvent;
use quorum_core::utility::config::Config;
use std::sync::OnceLock;
use tokio::sync::mpsc;

/// Writes an audit event in the background so the response isn't held up by the write.
/// Failures are ignored, matching the previous `let _ = log_audit_event(...)` behaviour.
///
/// # Arguments
/// * `db` - The database connection to write the event with.
/// * `event` - The audit event to record.
fn audit(db: &DB, event: AuditEvent) {
    static WRITER: OnceLock<mpsc::UnboundedSender<(DB, AuditEvent)>> = OnceLock::new();

    let sender = WRITER.get_or_init(|| {
        let (sender, mut receiver) = mpsc::unbounded_channel();
        tokio::spawn(async move {
            while let Some((db, event)) = receiver.recv().await {
                let _ = log_audit_event(&db, event).await;
            }
        });
        sender
    });

    let _ = sender.send((db.clone(), event));
}

/// Logs a failure audit event and returns the standard failure response.
///
/// # Arguments
/// * `db` - The database connection to write the audit event with.
/// * `event` - The audit event to record before responding.
/// * `status` - The HTTP status code for the failure response.
/// * `message` - The human-readable failure message.
fn audited_failure<T: FailureResponse>(
    db: &DB,
    event: AuditEvent,
    status: StatusCode,
    message: impl Into<String>,
) -> (StatusCode, Json<T>) {
    audit(db, event);
    failure(status, message)
}

/// Generates the access/refresh token pair, stores the refresh token, and
/// builds the response body. Shared by `signup` and `login`.
///
/// # Arguments
/// * `db` - The database connection used to store the refresh token.
/// * `user_id` - The ID of the user the tokens belong to.
/// * `username` - The username embedded in both tokens.
///
/// # Returns
/// The `TokenResponse` containing the access token, refresh token, and expiry.
///
/// # Errors
/// * `"Failed to generate access token"` / `"Failed to generate refresh token"` — JWT encoding failed
/// * `"Failed to store refresh token"` — the token could not be persisted
async fn issue_tokens(
    db: &DB,
    user_id: &str,
    username: &str,
) -> Result<TokenResponse, (StatusCode, String)> {
    let access_token = jwt::generate_access_token(user_id, username).map_err(|_| {
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to generate access token".to_string(),
        )
    })?;

    let refresh_token = jwt::generate_refresh_token(user_id, username).map_err(|_| {
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to generate refresh token".to_string(),
        )
    })?;

    let config = Config::get();
    let expires_at = chrono::Utc::now().timestamp() + (config.jwt_refresh_days * 86400);

    tokens::store_refresh_token(db, user_id, &refresh_token, expires_at)
        .await
        .map_err(|e| {
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("Failed to store refresh token: {e}"),
            )
        })?;

    Ok(TokenResponse {
        access_token,
        refresh_token,
        expires_in: config.jwt_access_minutes * 60,
    })
}

/// Generates the plain and hashed backup-code lists.
///
/// Only used for signups without an email address: with no email to send the
/// codes to, the codes are returned directly in the signup response instead.
///
/// # Returns
/// A `(plain, hashed)` pair: the displayable codes and their Argon2 hashes.
fn generate_backup_code_pair() -> (Vec<String>, Vec<String>) {
    let codes = generate_backup_codes();
    let plain = codes.iter().filter_map(|code| code.plain.clone()).collect();
    let hashed = codes.iter().map(|code| code.hash.clone()).collect();
    (plain, hashed)
}

/// Verifies user credentials (username/email and password) against the database
///
/// # Arguments
/// * `db` - A reference to the database connection
/// * `username_or_email` - The username or email provided by the user
/// * `password` - The password provided by the user
///
/// # Returns
/// * `Ok(User)` - The User struct if the credentials are valid
/// * `Err((StatusCode, String))` - A tuple containing the HTTP status code and an error message if the credentials are invalid
async fn verify_user_credentials(
    db: &DB,
    username_or_email: &str,
    password: String,
) -> Result<User, (StatusCode, String)> {
    auth::verify_user_credentials(db, username_or_email, password)
        .await
        .map_err(|_| {
            (
                StatusCode::UNAUTHORIZED,
                "Invalid username/email or password".to_string(),
            )
        })
}

/// Extracts the user ID as a string from the User struct
///
/// # Arguments
/// * `user` - The User struct from which to extract the ID
///
/// # Returns
/// * `Ok(String)` - The user ID as a string if extraction is successful
/// * `Err(String)` - An error message if the ID format is invalid
fn extract_user_id(user: &User) -> Result<String, String> {
    record_id_to_string(&user.id).map_err(|_| "Invalid user ID format".to_string())
}
/// Handles user signup requests
///
/// # Arguments
/// * `State(db)` - Shared state containing the database connection and JWT configuration
/// * `Json(payload)` - The signup request payload containing username, email, and password
///
/// # Returns
/// * `(StatusCode, Json<SignupResponse>)` - The HTTP status code and JSON response containing the authentication token, backup codes if applicable, or an error message
///
/// # Errors
/// * `StatusCode::INTERNAL_SERVER_ERROR` - If there is an error processing the password, creating the user, generating tokens, or storing the refresh token
/// * `StatusCode::CONFLICT` - If the username already exists
/// * `StatusCode::BAD_REQUEST` - If the password length is invalid or the email already exists
///
/// # Example
/// ```rust
/// let payload = SignupRequest {
///     username: "newuser".to_string(),
///     email: Some("newuser@example.com".to_string()),
///     password: "password123".to_string(),
/// };
/// ```
pub async fn signup(
    State(db): State<DB>,
    Json(payload): Json<SignupRequest>,
) -> (StatusCode, Json<SignupResponse>) {
    let (plain_backup_codes, hashed_backup_codes) = if payload.email.is_none() {
        let (plain, hashed) = generate_backup_code_pair();
        (Some(plain), Some(hashed))
    } else {
        (None, None)
    };

    let user = match auth::signup_user(
        &db,
        &payload.username,
        payload.email.as_deref(),
        payload.password,
        hashed_backup_codes,
    )
    .await
    {
        Ok(user) => user,
        Err(e) => {
            let message = e.to_string();

            let status = if message.contains("Invalid password length")
                || message.contains("idx_username")
                || message.contains("idx_email")
            {
                StatusCode::BAD_REQUEST
            } else if message.contains("idx_username") || message.contains("UNIQUE") {
                StatusCode::CONFLICT
            } else {
                StatusCode::INTERNAL_SERVER_ERROR
            };

            let response_message = format!("Failed to create user: {message}");

            return audited_failure(
                &db,
                AuditEvent {
                    log_type: "signup_failed".to_string(),
                    action: Some(message),
                    ..Default::default()
                },
                status,
                response_message,
            );
        }
    };

    let user_id = match extract_user_id(&user) {
        Ok(id) => id,
        Err(e) => return failure(StatusCode::INTERNAL_SERVER_ERROR, e),
    };

    let tokens = match issue_tokens(&db, &user_id, &user.username).await {
        Ok(tokens) => tokens,
        Err((status, message)) => return failure(status, message),
    };

    audit(&db, AuditEvent::for_user("signup_success", user_id));

    (
        StatusCode::CREATED,
        Json(SignupResponse {
            auth: AuthTokenResponse {
                success: true,
                user: Some(user.to_response()),
                tokens: Some(tokens),
                message: "User created successfully".to_string(),
            },
            backup_codes: plain_backup_codes,
        }),
    )
}

/// Handles user login requests
///
/// # Arguments
/// * `State(db)` - Shared state containing the database connection and JWT configuration
/// * `Json(payload)` - The login request payload containing username/email and password
///
/// # Returns
/// * `(StatusCode, Json<AuthTokenResponse>)` - The HTTP status code and JSON response containing the authentication token or error message
///
/// # Errors
/// * `StatusCode::UNAUTHORIZED` - If the username/email or password is incorrect
/// * `StatusCode::INTERNAL_SERVER_ERROR` - If there is an error verifying credentials, generating tokens, or storing the refresh token
///
/// # Example
/// ```rust
/// let payload = LoginRequest {
///     username_or_email: "user@example.com".to_string(),
///     password: "password123".to_string(),
/// };
/// ```
pub async fn login(
    State(db): State<DB>,
    Json(payload): Json<LoginRequest>,
) -> (StatusCode, Json<AuthTokenResponse>) {
    let user =
        match verify_user_credentials(&db, &payload.username_or_email, payload.password).await {
            Ok(user) => user,
            Err((status, message)) => return failure(status, message),
        };

    let user_id = match extract_user_id(&user) {
        Ok(id) => id,
        Err(e) => {
            return audited_failure(
                &db,
                AuditEvent {
                    log_type: "login_failed".to_string(),
                    action: Some(e.clone()),
                    ..Default::default()
                },
                StatusCode::INTERNAL_SERVER_ERROR,
                e,
            );
        }
    };

    let tokens = match issue_tokens(&db, &user_id, &user.username).await {
        Ok(tokens) => tokens,
        Err((status, message)) => return failure(status, message),
    };

    audit(&db, AuditEvent::for_user("login_success", user_id));

    (
        StatusCode::OK,
        Json(AuthTokenResponse {
            success: true,
            user: Some(user.to_response()),
            tokens: Some(tokens),
            message: "Login successful".to_string(),
        }),
    )
}

/// Handles user account deletion requests
///
/// # Arguments
/// * `State(db)` - Shared state containing the database connection
/// * `auth` - Claims extracted from the Bearer access token by the auth middleware
/// * `Json(payload)` - The account deletion request payload containing username/email and password
///
/// # Returns
/// * `(StatusCode, Json<AuthTokenResponse>)` - The HTTP status code and JSON response indicating success or failure of the account deletion
///
/// # Errors
/// * `StatusCode::UNAUTHORIZED` - If the username/email or password is incorrect
/// * `StatusCode::INTERNAL_SERVER_ERROR` - If deleting the user record fails
///
/// # Example
/// ```rust
/// let payload = DeleteAccountRequest {
///     username_or_email: "john_doe".to_string(),
///     password: "secret_password".to_string(),
/// };
/// ```
pub async fn delete_account(
    State(db): State<DB>,
    auth: AuthUser,
    Json(payload): Json<DeleteAccountRequest>,
) -> (StatusCode, Json<AuthTokenResponse>) {
    let user_id = auth.0.sub;

    let _user = match auth::verify_user_credentials(
        &db,
        &payload.username_or_email,
        payload.password,
    )
    .await
    {
        Ok(user) => user,
        Err((status, message)) => {
            return audited_failure(
                &db,
                AuditEvent {
                    log_type: "delete_account_failed".to_string(),
                    action: Some(message.clone()),
                    target_type_table: Some("users".to_string()),
                    target_type_table_id: Some(user_id.clone()),
                    ..Default::default()
                },
                status,
                message,
            );
        }
    };

    if auth::delete_user_by_id(&db, &user_id).await.is_err() {
        return failure(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to delete account",
        );
    }

    audit(
        &db,
        AuditEvent {
            log_type: "delete_account_success".to_string(),
            ..Default::default()
        },
    );

    (
        StatusCode::OK,
        Json(AuthTokenResponse {
            success: true,
            user: None,
            tokens: None,
            message: "Account deleted successfully".to_string(),
        }),
    )
}

/// Handles user data retrieval requests
///
/// # Arguments
/// * `State(db)` - Shared state containing the database connection
/// * `auth` - Claims extracted from the Bearer access token by the auth middleware
/// * `Json(payload)` - The user data retrieval request payload containing username/email, password, and requested fields
///
/// # Returns
/// * `(StatusCode, Json<UserDataResponse>)` - The HTTP status code and JSON response containing the requested user data or an error message
///
/// # Errors
/// * `StatusCode::UNAUTHORIZED` - If the username/email or password is incorrect
///
/// # Example
/// ```rust
/// let payload = GetUserDataRequest {
///     username_or_email: "john_doe".to_string(),
///     password: "secret_password".to_string(),
///     fields: vec!["id".to_string(), "username".to_string()],
/// };
/// ```
pub async fn get_user_data(
    State(db): State<DB>,
    auth: AuthUser,
    Json(payload): Json<GetUserDataRequest>,
) -> (StatusCode, Json<UserDataResponse>) {
    let user_id = auth.0.sub;

    let user =
        match verify_user_credentials(&db, &payload.username_or_email, payload.password).await {
            Ok(user) => user,
            Err((status, message)) => {
                return audited_failure(
                    &db,
                    AuditEvent {
                        log_type: "get_user_data_failed".to_string(),
                        action: Some(message.clone()),
                        target_type_table: Some("users".to_string()),
                        target_type_table_id: Some(payload.username_or_email.clone()),
                        user_id: Some(user_id.clone()),
                        ..Default::default()
                    },
                    status,
                    message,
                );
            }
        };

    let mut user_data = serde_json::Map::new();

    for field in &payload.fields {
        match field.as_str() {
            "id" => {
                // Bare ID, falling back to Debug only for unexpected key types
                let id = extract_user_id(&user).unwrap_or_else(|_| format!("{:?}", user.id.key));
                user_data.insert("id".to_string(), serde_json::Value::String(id));
            }
            "username" => {
                user_data.insert(
                    "username".to_string(),
                    serde_json::Value::String(user.username.clone()),
                );
            }
            "email" => {
                if let Some(email) = &user.email {
                    user_data.insert(
                        "email".to_string(),
                        serde_json::Value::String(email.clone()),
                    );
                }
            }
            "created_at" => {
                user_data.insert(
                    "created_at".to_string(),
                    serde_json::Value::String(user.created_at.to_string()),
                );
            }
            _ => {}
        }
    }

    audit(&db, AuditEvent::for_user("get_user_data_success", user_id));

    (
        StatusCode::OK,
        Json(UserDataResponse {
            success: true,
            data: Some(user_data),
            message: "User data retrieved successfully".to_string(),
        }),
    )
}

/// Handles token refresh requests
///
/// Verifies the refresh token's signature, checks its status in the database in
/// one query, checks the account is active, then atomically rotates both tokens
/// in a single transaction: the new refresh token is stored and the presented
/// one is revoked together. Presenting a revoked token again revokes every
/// session for the user (reuse detection).
///
/// # Arguments
/// * `State(db)` - Shared state containing the database connection
/// * `Json(payload)` - The refresh request payload containing the refresh token
///
/// # Returns
/// * `(StatusCode, Json<AuthTokenResponse>)` - The HTTP status code and JSON response containing the new token pair or an error message
///
/// # Errors
/// * `StatusCode::UNAUTHORIZED` - If the refresh token is invalid, expired, or revoked, or the account is banned or deleted
/// * `StatusCode::INTERNAL_SERVER_ERROR` - If generating or rotating the tokens fails
pub async fn refresh_token(
    State(db): State<DB>,
    Json(payload): Json<RefreshTokenRequest>,
) -> (StatusCode, Json<AuthTokenResponse>) {
    // Verify token
    let claims = match jwt::verify_token(&payload.refresh_token) {
        Ok(claims) => {
            if claims.token_type != "refresh" {
                return failure(StatusCode::UNAUTHORIZED, "Invalid token type");
            }
            claims
        }
        Err(_) => {
            return audited_failure(
                &db,
                AuditEvent {
                    log_type: "refresh_token_failed".to_string(),
                    action: Some("Invalid or expired refresh token".to_string()),
                    ..Default::default()
                },
                StatusCode::UNAUTHORIZED,
                "Invalid or expired refresh token",
            );
        }
    };

    let user_id = claims.sub.clone();
    let token_hash = tokens::hash_token(&payload.refresh_token);

    // One query distinguishes all cases: no row or expired -> plain rejection,
    // revoked -> reuse detection, active -> proceed.
    match tokens::check_refresh_token(&db, &user_id, &token_hash).await {
        Ok(tokens::RefreshTokenStatus::Revoked) => {
            let _ = tokens::delete_all_user_tokens(&db, &user_id).await;

            return audited_failure(
                &db,
                AuditEvent {
                    log_type: "refresh_token_reuse_detected".to_string(),
                    action: Some("Revoked refresh token was presented again".to_string()),
                    target_type_table: Some("users".to_string()),
                    target_type_table_id: Some(user_id.clone()),
                    user_id: Some(user_id),
                    ..Default::default()
                },
                StatusCode::UNAUTHORIZED,
                "Invalid or expired refresh token",
            );
        }
        Ok(tokens::RefreshTokenStatus::Invalid) | Err(_) => {
            return audited_failure(
                &db,
                AuditEvent {
                    log_type: "refresh_token_failed".to_string(),
                    action: Some("Refresh token not found or revoked".to_string()),
                    target_type_table: Some("users".to_string()),
                    target_type_table_id: Some(user_id.clone()),
                    user_id: Some(user_id),
                    ..Default::default()
                },
                StatusCode::UNAUTHORIZED,
                "Invalid or expired refresh token",
            );
        }
        Ok(tokens::RefreshTokenStatus::Active) => {}
    }

    if !auth::is_user_active(&db, &user_id).await.unwrap_or(false) {
        let _ = tokens::delete_all_user_tokens(&db, &user_id).await;

        return audited_failure(
            &db,
            AuditEvent {
                log_type: "refresh_token_failed".to_string(),
                action: Some("Account is banned or deleted".to_string()),
                target_type_table: Some("users".to_string()),
                target_type_table_id: Some(user_id.clone()),
                user_id: Some(user_id),
                ..Default::default()
            },
            StatusCode::UNAUTHORIZED,
            "Invalid or expired refresh token",
        );
    }

    // Rotate: mint a fresh refresh token whose 7-day window starts now, then
    // store it and revoke the presented one in a single transaction. Either
    // both succeed or neither does, so the old token stays single-use.
    let new_refresh_token = match jwt::generate_refresh_token(&claims.sub, &claims.username) {
        Ok(token) => token,
        Err(_) => {
            return failure(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to generate refresh token",
            );
        }
    };

    let config = Config::get();
    let expires_at = chrono::Utc::now().timestamp() + (config.jwt_refresh_days * 86400);
    let new_token_hash = tokens::hash_token(&new_refresh_token);

    if tokens::rotate_refresh_token(&db, &user_id, &token_hash, &new_token_hash, expires_at)
        .await
        .is_err()
    {
        return failure(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to rotate refresh token",
        );
    }

    let access_token = match jwt::generate_access_token(&claims.sub, &claims.username) {
        Ok(token) => token,
        Err(_) => {
            return failure(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to generate access token",
            );
        }
    };

    audit(&db, AuditEvent::for_user("refresh_token_success", user_id));

    (
        StatusCode::OK,
        Json(AuthTokenResponse {
            success: true,
            user: None,
            tokens: Some(TokenResponse {
                access_token,
                refresh_token: new_refresh_token,
                expires_in: config.jwt_access_minutes * 60,
            }),
            message: "Token refreshed successfully".to_string(),
        }),
    )
}

/// Handles user logout requests
///
/// This endpoint allows clients to log out by revoking the provided refresh token. It removes the refresh token from the database,
/// effectively invalidating it and preventing any further use for obtaining new access tokens.
///
/// # Arguments
/// * `State(db)` - Shared state containing the database connection
/// * `Json(payload)` - The logout request payload containing the refresh token to be revoked
///
/// # Returns
/// * `(StatusCode, Json<AuthTokenResponse>)` - The HTTP status code and JSON response indicating success or failure of the logout operation
///
/// # Errors
/// * `StatusCode::INTERNAL_SERVER_ERROR` - If there is an error revoking the refresh token
///
/// # Example
/// ```rust
/// let payload = LogoutRequest {
///     refresh_token: "valid_refresh_token".to_string(),
/// };
/// ```
pub async fn logout(
    State(db): State<DB>,
    Json(payload): Json<LogoutRequest>,
) -> (StatusCode, Json<AuthTokenResponse>) {
    let user_id = match jwt::verify_token(&payload.refresh_token) {
        Ok(claims) if claims.token_type == "refresh" => claims.sub,
        _ => {
            return audited_failure(
                &db,
                AuditEvent {
                    log_type: "logout_failed".to_string(),
                    action: Some("Invalid or expired refresh token".to_string()),
                    ..Default::default()
                },
                StatusCode::UNAUTHORIZED,
                "Invalid or expired refresh token",
            );
        }
    };

    if tokens::revoke_refresh_token(&db, &payload.refresh_token)
        .await
        .is_err()
    {
        return audited_failure(
            &db,
            AuditEvent {
                log_type: "logout_failed".to_string(),
                action: Some("Failed to revoke refresh token".to_string()),
                user_id: Some(user_id.clone()),
                ..Default::default()
            },
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to logout",
        );
    }

    audit(
        &db,
        AuditEvent {
            log_type: "logout_success".to_string(),
            user_id: Some(user_id),
            ..Default::default()
        },
    );

    (
        StatusCode::OK,
        Json(AuthTokenResponse {
            success: true,
            user: None,
            tokens: None,
            message: "Logged out successfully".to_string(),
        }),
    )
}

/// Handles user profile update requests
///
/// This endpoint allows clients to update their user profile information,
/// such as username and email. It verifies the provided data, updates the user profile in the database, and logs the operation.
///
/// # Arguments
/// * `State(db)` - Shared state containing the database connection
/// * `auth` - Claims extracted from the Bearer access token by the auth middleware
/// * `Json(payload)` - The profile update request payload containing the new profile information
///
/// # Returns
/// * `(StatusCode, Json<AuthTokenResponse>)` - The HTTP status code and JSON response indicating success or failure of the profile update operation
///
/// # Errors
/// * `StatusCode::BAD_REQUEST` - If the new username is empty
/// * `StatusCode::INTERNAL_SERVER_ERROR` - If updating the user record fails
///
/// # Example
/// ```rust
/// let payload = UpdateUserProfileRequest {
///     username: "new_username".to_string(),
///     email: Some("new_email@example.com".to_string()),
/// };
/// ```
pub async fn update_user_profile(
    State(db): State<DB>,
    auth: AuthUser,
    Json(payload): Json<UpdateUserProfileRequest>,
) -> (StatusCode, Json<AuthTokenResponse>) {
    let user_id = auth.0.sub;

    if payload.username.trim().is_empty() {
        return failure(StatusCode::BAD_REQUEST, "Username cannot be empty");
    }

    let user = match auth::update_user_profile(&db, &user_id, payload.email, payload.username).await
    {
        Ok(user) => user,
        Err((status, message)) => {
            return audited_failure(
                &db,
                AuditEvent {
                    log_type: "update_user_profile_failed".to_string(),
                    action: Some(message.clone()),
                    target_type_table: Some("users".to_string()),
                    target_type_table_id: Some(user_id.clone()),
                    user_id: Some(user_id),
                    ..Default::default()
                },
                status,
                message,
            );
        }
    };

    audit(
        &db,
        AuditEvent::for_user("update_user_profile_success", user_id),
    );

    (
        StatusCode::OK,
        Json(AuthTokenResponse {
            success: true,
            user: Some(user.to_response()),
            tokens: None,
            message: "Profile updated successfully".to_string(),
        }),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::utility::test_support::{ensure_config, test_db};

    #[test]
    fn backup_code_pair_has_ten_usable_codes() {
        let (plain, hashed) = generate_backup_code_pair();

        assert_eq!(plain.len(), 10);
        assert_eq!(hashed.len(), 10);
        for (code, hash) in plain.iter().zip(hashed.iter()) {
            assert!(!code.is_empty());
            assert_eq!(hash.len(), 64);
            assert_ne!(code, hash);
        }
    }

    #[test]
    fn backup_codes_are_never_reused_across_calls() {
        let (plain_a, _) = generate_backup_code_pair();
        let (plain_b, _) = generate_backup_code_pair();

        for code in &plain_a {
            assert!(!plain_b.contains(code));
        }
    }

    #[tokio::test]
    async fn issue_tokens_mints_and_stores_a_usable_pair() {
        ensure_config();
        let (db, _dir) = test_db().await;

        let tokens = issue_tokens(&db, "user123", "alice").await.unwrap();

        let claims = jwt::verify_token(&tokens.access_token).unwrap();
        assert_eq!(claims.sub, "user123");
        assert_eq!(claims.token_type, "access");

        let status =
            tokens::check_refresh_token(&db, "user123", &tokens::hash_token(&tokens.refresh_token))
                .await
                .unwrap();
        assert_eq!(status, tokens::RefreshTokenStatus::Active);

        let config = Config::get();
        assert_eq!(tokens.expires_in, config.jwt_access_minutes * 60);
    }

    #[tokio::test]
    async fn extract_user_id_returns_the_record_key() {
        let (db, _dir) = test_db().await;
        let user = crate::db::queries::auth::signup_user(
            &db,
            "alice",
            None,
            "TestPassword123!".to_string(),
            None,
        )
        .await
        .unwrap();

        let id = extract_user_id(&user).unwrap();
        let stored = crate::db::queries::auth::list_users(&db, None)
            .await
            .unwrap()[0]
            .id
            .trim_start_matches("users:")
            .to_string();
        assert_eq!(id, stored);
    }
}
