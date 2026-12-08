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
    extract::{FromRequestParts, Request},
    http::{StatusCode, header::AUTHORIZATION, request::Parts},
    middleware::Next,
    response::{IntoResponse, Response},
};
use serde_json::json;

/// Layer function that enforces a valid access token on every request.
///
/// Apply with `axum::middleware::from_fn(require_access_token)` on a router
/// whose routes all require authentication. A valid token short-circuits
/// nothing: the claims are attached and the request continues. Anything else
/// gets a `401` with the standard failure envelope and never reaches a
/// handler.
pub async fn require_access_token(request: Request, next: Next) -> Response {
    let claims = request
        .headers()
        .get(AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.strip_prefix("Bearer "))
        .and_then(|token| jwt::verify_token(token).ok())
        .and_then(|claims| (claims.token_type == "access").then_some(claims));

    match claims {
        Some(claims) => {
            let mut request = request;
            request.extensions_mut().insert(claims);
            next.run(request).await
        }
        None => auth_error(),
    }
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
/// ```ignore
/// // Illustrative handler signature; doctest cannot link against this
/// // binary crate's items.
/// pub async fn me(auth: AuthUser) -> impl IntoResponse {
///     let user_id = auth.0.sub;
///     // ...
/// }
/// ```
#[derive(Clone, Debug)]
pub struct AuthUser(pub Claims);

/// Resolves [`AuthUser`] from the request extensions inserted by
/// [`require_access_token`].
///
/// # Returns
/// The `AuthUser` extractor on success, or the standard `401` response from
/// [`auth_error`] when the middleware did not attach any claims.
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::utility::jwt;
    use crate::utility::test_support::ensure_config;
    use axum::Router;
    use axum::body::Body;
    use axum::routing::get;
    use tower::ServiceExt;

    async fn protected(auth: AuthUser) -> String {
        auth.0.sub
    }

    fn test_app() -> Router {
        Router::new()
            .route("/protected", get(protected))
            .layer(axum::middleware::from_fn(require_access_token))
    }

    async fn send(app: Router, token: Option<&str>) -> StatusCode {
        let mut builder = Request::builder().uri("/protected");
        if let Some(token) = token {
            builder = builder.header(AUTHORIZATION, format!("Bearer {token}"));
        }
        let response = app
            .oneshot(builder.body(Body::empty()).unwrap())
            .await
            .unwrap();
        response.status()
    }

    #[tokio::test]
    async fn missing_token_is_rejected() {
        ensure_config();
        assert_eq!(send(test_app(), None).await, StatusCode::UNAUTHORIZED);
    }

    #[tokio::test]
    async fn malformed_token_is_rejected() {
        ensure_config();
        assert_eq!(
            send(test_app(), Some("not-a-jwt")).await,
            StatusCode::UNAUTHORIZED
        );
    }

    #[tokio::test]
    async fn valid_access_token_passes_and_carries_the_claims() {
        ensure_config();
        let token = jwt::generate_access_token("user123", "alice").unwrap();

        let response = test_app()
            .oneshot(
                Request::builder()
                    .uri("/protected")
                    .header(AUTHORIZATION, format!("Bearer {token}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();

        assert_eq!(response.status(), StatusCode::OK);
        let body = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        assert_eq!(&body[..], b"user123");
    }

    #[tokio::test]
    async fn refresh_token_is_rejected_by_the_access_gate() {
        ensure_config();
        let token = jwt::generate_refresh_token("user123", "alice").unwrap();
        assert_eq!(
            send(test_app(), Some(&token)).await,
            StatusCode::UNAUTHORIZED
        );
    }
}
