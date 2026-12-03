//! Authentication-related route handlers
//! Handles user signup, login, account deletion, data retrieval, token refresh, and logout.

use super::middleware::AuthUser;
use crate::db::queries::auth;
use crate::db::queries::tokens;
use crate::models::user::User;
use crate::models::user::record_id_to_string;
use crate::models::user::{
    AuthTokenResponse, DeleteAccountRequest, GetUserDataRequest, LoginRequest, SignupRequest,
    TokenResponse, UpdateUserProfileRequest, UserDataResponse,
};
use crate::utility::auth_common::generate_backup_codes;
use crate::utility::jwt;
use axum::{Json, extract::State, http::StatusCode};
use quorum_core::db::init::DB;
use quorum_core::db::queries::audit_logs::log_audit_event;
use quorum_core::models::audit_logs::AuditEvent;
use quorum_core::utility::config::Config;
use serde::{Deserialize, Serialize};
use std::sync::OnceLock;
use tokio::sync::mpsc;

//TODO: split this file into some untils or other files. It's quite large and not all of it needs to be within one file I don't think
#[derive(Debug, Deserialize)]
pub struct RefreshTokenRequest {
    pub refresh_token: String,
}

/// Body for `/auth/logout`.
///
/// Logout revokes the presented refresh token, so it self-authenticates and
/// stays usable even when the access token is already expired.
#[derive(Debug, Deserialize)]
pub struct LogoutRequest {
    pub refresh_token: String,
}

#[derive(Debug, Serialize)]
pub struct SignupResponse {
    #[serde(flatten)]
    pub auth: AuthTokenResponse,

    pub backup_codes: Option<Vec<String>>,
}

/// Implemented by every JSON response body that can carry a failure message.
///
/// Lets the shared failure helpers (`failure` / `audited_failure`) build the
/// right envelope for each endpoint without the endpoints hand-rolling it.
trait FailureResponse {
    fn failure(message: String) -> Self;
}

impl FailureResponse for AuthTokenResponse {
    fn failure(message: String) -> Self {
        Self {
            success: false,
            user: None,
            tokens: None,
            message,
        }
    }
}

impl FailureResponse for SignupResponse {
    fn failure(message: String) -> Self {
        Self {
            auth: AuthTokenResponse::failure(message),
            backup_codes: None,
        }
    }
}

impl FailureResponse for UserDataResponse {
    fn failure(message: String) -> Self {
        Self {
            success: false,
            data: None,
            message,
        }
    }
}

/// Builds the standard failure response for the calling endpoint.
///
/// The concrete response type is inferred from the handler's return type.
fn failure<T: FailureResponse>(
    status: StatusCode,
    message: impl Into<String>,
) -> (StatusCode, Json<T>) {
    (status, Json(T::failure(message.into())))
}

/// Writes an audit event in the background so the response isn't held up by the write.
/// Failures are ignored, matching the previous `let _ = log_audit_event(...)` behaviour.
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
/// Returns `(plain, hashed)`.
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
    password: &str,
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
/// # Error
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
    let backup_codes = if payload.email.is_none() {
        Some(generate_backup_code_pair())
    } else {
        None
    };

    let hash_backup_codes = backup_codes.as_ref().map(|(_, hashed)| hashed.clone());
    let plain_backup_codes = backup_codes.map(|(plain, _)| plain);

    let user = match auth::signup_user(
        &db,
        &payload.username,
        payload.email.as_deref(),
        &payload.password,
        hash_backup_codes,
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

            return audited_failure(
                &db,
                AuditEvent {
                    log_type: "signup_failed".to_string(),
                    action: Some(message.clone()),
                    ..Default::default()
                },
                status,
                format!("Failed to create user: {message}"),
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

    audit(
        &db,
        AuditEvent {
            log_type: "signup_success".to_string(),
            target_type_table: Some("users".to_string()),
            target_type_table_id: Some(user_id.clone()),
            user_id: Some(user_id),
            ..Default::default()
        },
    );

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
/// # Error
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
        match verify_user_credentials(&db, &payload.username_or_email, &payload.password).await {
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

    audit(
        &db,
        AuditEvent {
            log_type: "login_success".to_string(),
            target_type_table: Some("users".to_string()),
            target_type_table_id: Some(user_id.clone()),
            user_id: Some(user_id),
            ..Default::default()
        },
    );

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
/// # Example
/// ```rust
/// let payload = DeleteAccountRequest {
///     username_or_email: "john_doe",
///     password: "secret_password",
/// };
/// ```
pub async fn delete_account(
    State(db): State<DB>,
    auth: AuthUser,
    Json(payload): Json<DeleteAccountRequest>,
) -> (StatusCode, Json<AuthTokenResponse>) {
    let user_id = auth.0.sub;

    let _user =
        match auth::verify_user_credentials(&db, &payload.username_or_email, &payload.password)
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
/// # Example
/// ```rust
/// let payload = GetUserDataRequest {
///     username_or_email: "john_doe",
///     password: "secret_password",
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
        match verify_user_credentials(&db, &payload.username_or_email, &payload.password).await {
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

    audit(
        &db,
        AuditEvent {
            log_type: "get_user_data_success".to_string(),
            target_type_table: Some("users".to_string()),
            target_type_table_id: Some(user_id.clone()),
            user_id: Some(user_id),
            ..Default::default()
        },
    );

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

    audit(
        &db,
        AuditEvent {
            log_type: "refresh_token_success".to_string(),
            target_type_table: Some("users".to_string()),
            target_type_table_id: Some(user_id.clone()),
            user_id: Some(user_id),
            ..Default::default()
        },
    );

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
/// # Error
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
/// # Example
/// ```rust
/// let payload = UpdateUserProfileRequest {
///     username: Some("new_username".to_string()),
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

    let user = match auth::update_user_profile(&db, &user_id, &payload).await {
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
        AuditEvent {
            log_type: "update_user_profile_success".to_string(),
            target_type_table: Some("users".to_string()),
            target_type_table_id: Some(user_id.clone()),
            user_id: Some(user_id),
            ..Default::default()
        },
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
