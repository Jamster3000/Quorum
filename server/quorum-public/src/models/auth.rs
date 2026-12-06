//! Auth API request and response bodies.
//!
//! Defines the JSON envelopes for signup, login, logout, token refresh,
//! account deletion, and user-data retrieval, plus the shared
//! `FailureResponse` trait used to build consistent failure bodies.

use crate::models::user::UserResponse;
use axum::Json;
use http::StatusCode;
use serde::{Deserialize, Serialize};

/// Request body for `signup`.
#[derive(Debug, Deserialize)]
pub struct SignupRequest {
    pub username: String,
    pub email: Option<String>,
    pub password: String,
}

/// Success response for `signup`: auth tokens plus any generated backup codes.
#[derive(Debug, Serialize)]
pub struct SignupResponse {
    #[serde(flatten)]
    pub auth: AuthTokenResponse,

    pub backup_codes: Option<Vec<String>>,
}

/// Request body for `login`.
#[derive(Debug, Deserialize)]
pub struct LoginRequest {
    pub username_or_email: String,
    pub password: String,
}

/// Request body for `logout`.
#[derive(Debug, Deserialize)]
pub struct LogoutRequest {
    pub refresh_token: String,
}

/// Request body for `delete_account`.
#[derive(Debug, Deserialize)]
pub struct DeleteAccountRequest {
    pub username_or_email: String,
    pub password: String,
}

/// Request body for `get_user_data`.
#[derive(Debug, Deserialize)]
pub struct GetUserDataRequest {
    pub username_or_email: String,
    pub password: String,
    pub fields: Vec<String>,
}

/// Response body for `get_user_data`.
#[derive(Debug, Serialize)]
pub struct UserDataResponse {
    pub success: bool,
    pub data: Option<serde_json::Map<String, serde_json::Value>>,
    pub message: String,
}

/// A freshly issued access/refresh token pair.
#[derive(Debug, Serialize)]
pub struct TokenResponse {
    pub access_token: String,
    pub refresh_token: String,
    pub expires_in: i64,
}

/// Standard auth envelope: success flag, optional user, optional tokens.
#[derive(Debug, Serialize)]
pub struct AuthTokenResponse {
    pub success: bool,
    pub user: Option<UserResponse>,
    pub tokens: Option<TokenResponse>,
    pub message: String,
}

/// Request body for `refresh_token`.
#[derive(Debug, Deserialize)]
pub struct RefreshTokenRequest {
    pub refresh_token: String,
}

/// Implemented by every JSON response body that can carry a failure message.
///
/// Lets the shared failure helpers (`failure` / `audited_failure`) build the
/// right envelope for each endpoint without the endpoints hand-rolling it.
pub(crate) trait FailureResponse {
    /// Build an instance of the response body carrying only the failure message.
    fn failure(message: String) -> Self;
}

impl FailureResponse for AuthTokenResponse {
    /// Failure body with `success: false` and no user or tokens.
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
    /// Failure body with no backup codes.
    fn failure(message: String) -> Self {
        Self {
            auth: AuthTokenResponse::failure(message),
            backup_codes: None,
        }
    }
}

impl FailureResponse for UserDataResponse {
    /// Failure body with `success: false` and no data payload.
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
pub fn failure<T: FailureResponse>(
    status: StatusCode,
    message: impl Into<String>,
) -> (StatusCode, Json<T>) {
    (status, Json(T::failure(message.into())))
}
