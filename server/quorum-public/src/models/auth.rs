use crate::models::user::UserResponse;
use axum::Json;
use http::StatusCode;
use serde::{Deserialize, Serialize};

#[derive(Debug, Deserialize)]
pub struct SignupRequest {
    pub username: String,
    pub email: Option<String>,
    pub password: String,
}

#[derive(Debug, Serialize)]
pub struct SignupResponse {
    #[serde(flatten)]
    pub auth: AuthTokenResponse,

    pub backup_codes: Option<Vec<String>>,
}

#[derive(Debug, Deserialize)]
pub struct LoginRequest {
    pub username_or_email: String,
    pub password: String,
}

#[derive(Debug, Deserialize)]
pub struct LogoutRequest {
    pub refresh_token: String,
}

#[derive(Debug, Deserialize)]
pub struct DeleteAccountRequest {
    pub username_or_email: String,
    pub password: String,
}

#[derive(Debug, Deserialize)]
pub struct GetUserDataRequest {
    pub username_or_email: String,
    pub password: String,
    pub fields: Vec<String>,
}

#[derive(Debug, Serialize)]
pub struct UserDataResponse {
    pub success: bool,
    pub data: Option<serde_json::Map<String, serde_json::Value>>,
    pub message: String,
}

#[derive(Debug, Serialize)]
pub struct TokenResponse {
    pub access_token: String,
    pub refresh_token: String,
    pub expires_in: i64,
}

#[derive(Debug, Serialize)]
pub struct AuthTokenResponse {
    pub success: bool,
    pub user: Option<UserResponse>,
    pub tokens: Option<TokenResponse>,
    pub message: String,
}

#[derive(Debug, Deserialize)]
pub struct RefreshTokenRequest {
    pub refresh_token: String,
}

/// Implemented by every JSON response body that can carry a failure message.
///
/// Lets the shared failure helpers (`failure` / `audited_failure`) build the
/// right envelope for each endpoint without the endpoints hand-rolling it.
pub(crate) trait FailureResponse {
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
pub fn failure<T: FailureResponse>(
    status: StatusCode,
    message: impl Into<String>,
) -> (StatusCode, Json<T>) {
    (status, Json(T::failure(message.into())))
}
