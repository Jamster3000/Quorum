//! Access-token authentication middleware and extractor.
//!
//! `require_access_token` is applied as a layer to protected routes. It reads
//! the `Authorization: Bearer <access_token>` header, verifies the JWT, and
//! inserts the decoded claims into the request extensions. Missing, malformed,
//! or expired tokens are rejected with `401` before the handler runs.
//!
//! Handlers behind the layer pull the authenticated identity out with
//! [`AuthUser`], which resolves those claims from the request extensions.
//!

use crate::utility::jwt::{self, Claims};
use axum::{
    Json,
    extract::{FromRequestParts, Request, State},
    http::{StatusCode, header::AUTHORIZATION, request::Parts},
    middleware::Next,
    response::{IntoResponse, Response},
};
use quorum_core::db::init::DB;
use serde_json::json;

/// Layer function that enforces a valid access token on every request.
///
/// Apply with `axum::middleware::from_fn(require_access_token)` on a router
/// whose routes all require authentication. A valid token short-circuits
/// nothing: the claims are attached and the request continues. Anything else
/// gets a `401` with the standard failure envelope and never reaches a
/// handler.
pub async fn require_access_token(State(db): State<DB>, request: Request, next: Next) -> Response {
    let claims = request
        .headers()
        .get(AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.strip_prefix("Bearer "))
        .and_then(|token| jwt::verify_token(token).ok());

    let claims = match claims {
        Some(claims) => {
            let user_id = claims.sub.trim_start_matches("users:").to_string();

            let rows: Vec<serde_json::Value> = match db
                .query(format!(
                    "SELECT is_banned, is_deleted FROM users:{}",
                    user_id
                ))
                .await
            {
                Ok(mut response) => match response.take(0) {
                    Ok(rows) => rows,
                    Err(_) => return auth_error(),
                },
                Err(_) => return auth_error(),
            };

            if rows.len() == 1
                && !rows[0]["is_banned"].as_bool().unwrap_or(true)
                && !rows[0]["is_deleted"].as_bool().unwrap_or(true)
            {
                claims
            } else {
                return auth_error();
            }
        }
        None => return auth_error(),
    };

    let mut request = request;
    request.extensions_mut().insert(claims);
    next.run(request).await
}

/// Builds the standard `401` response for authentication failures.
///
/// The JSON shape matches the `success`/`message` envelope used by the auth
/// handlers so clients can treat every failure response the same way.
pub fn auth_error() -> Response {
    (
        StatusCode::UNAUTHORIZED,
        Json(json!({
            "success": false,
            "message": "Missing, invalid, or expired access token"
        })),
    )
        .into_response()
}

/// Extractor that provides the authenticated user's claims to a handler.
///
/// Only resolves on requests that passed through [`require_access_token`]; the
/// middleware is what inserts the claims into the request extensions.
///
/// ```rust,ignore
/// pub async fn me(auth: AuthUser) -> impl IntoResponse {
///     let user_id = auth.0.sub;
///     // ...
/// }
/// ```
#[derive(Clone, Debug)]
pub struct AuthUser(pub Claims);

impl<S> FromRequestParts<S> for AuthUser
where
    S: Send + Sync,
{
    type Rejection = Response;

    async fn from_request_parts(parts: &mut Parts, _state: &S) -> Result<Self, Self::Rejection> {
        parts
            .extensions
            .get::<Claims>()
            .cloned()
            .map(AuthUser)
            .ok_or_else(auth_error)
    }
}
