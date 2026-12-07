//! Routes for the public Quorum server.

use axum::{
    Router, middleware as axum_middleware,
    routing::{get, post},
};
use quorum_core::db::init::DB;
use quorum_core::routes::{echo::echo, health::health};
use quorum_core::utility::config::Config;
use std::sync::Arc;
use std::time::Duration;
use tower_governor::{GovernorLayer, governor::GovernorConfigBuilder};

use super::auth::{
    delete_account, get_user_data, login, logout, refresh_token, signup, update_user_profile,
};
use super::middleware::require_access_token;
use http::header::{HeaderName, HeaderValue};
use tower::ServiceBuilder;
use tower_http::cors::{Any, CorsLayer};
use tower_http::set_header::SetResponseHeaderLayer;

/// Build the public server's Axum router.
///
/// Mounts the shared `health` and `echo` routes plus the auth routes from
/// [`auth_routes`], wrapped in permissive CORS, a set of security response
/// headers (`x-frame-options`, `strict-transport-security`,
/// `x-content-type-options`), and binds the database as router state for
/// handlers that need it.
///
/// # Arguments
/// * `db` - The initialized database connection the router shares with its handlers.
///
/// # Returns
/// The fully configured `Router`, ready to be served with `axum::serve`.
///
/// # Example
/// ```ignore
/// // `create_router` lives in a binary crate, so doctests cannot link
/// // against it; this example is illustrative only.
/// let app = create_router(db);
/// axum::serve(listener, app).await.unwrap();
/// ```
pub fn create_router(db: DB) -> Router {
    let cors = CorsLayer::new()
        .allow_origin(Any)
        .allow_methods(Any)
        .allow_headers(Any);

    let security_headers = ServiceBuilder::new()
        .layer(SetResponseHeaderLayer::if_not_present(
            HeaderName::from_static("x-frame-options"),
            HeaderValue::from_static("DENY"),
        ))
        .layer(SetResponseHeaderLayer::if_not_present(
            HeaderName::from_static("strict-transport-security"),
            HeaderValue::from_static("max-age=31536000; includeSubDomains; preload"),
        ))
        .layer(SetResponseHeaderLayer::if_not_present(
            HeaderName::from_static("x-content-type-options"),
            HeaderValue::from_static("nosniff"),
        ));

    Router::new()
        .route("/", get(|| async { "Quorum public server is running" }))
        .route("/health", get(health))
        .route("/echo", post(echo))
        .merge(auth_routes())
        .layer(cors)
        .layer(security_headers)
        .with_state(db)
}

/// All `/auth/*` routes behind one shared per-IP rate limiter.
///
/// The limiter wraps both public and protected routes so brute-force attempts
/// are throttled before token verification ever runs.
fn auth_routes() -> Router<DB> {
    let config = Config::get();

    let (per_second, burst_size) = if config.enable_testing {
        (config.testing_per_second, config.testing_burst_size)
    } else {
        (config.default_per_second, config.default_burst_size)
    };

    let governor_conf = Arc::new(
        GovernorConfigBuilder::default()
            .per_second(per_second)
            .burst_size(burst_size)
            .finish()
            .unwrap(),
    );

    let limiter = governor_conf.limiter().clone();
    std::thread::spawn(move || {
        loop {
            std::thread::sleep(Duration::from_secs(60));
            limiter.retain_recent();
        }
    });

    // `route_layer` only runs on matched routes, and wraps every route on the
    // protected sub-router, so these handlers cannot be reached without
    // passing the access-token check.
    let protected = Router::new()
        .route("/auth/me", post(get_user_data))
        .route("/auth/delete", post(delete_account))
        .route("/auth/updateuserprofile", post(update_user_profile))
        .route_layer(axum_middleware::from_fn(require_access_token));

    // Public routes must not require an access token: signup/login mint the
    // first pair, refresh self-authenticates with the refresh token, and
    // logout must stay reachable once the access token is already expired.
    let public = Router::new()
        .route("/auth/signup", post(signup))
        .route("/auth/login", post(login))
        .route("/auth/refresh", post(refresh_token))
        .route("/auth/logout", post(logout));

    protected
        .merge(public)
        .layer(GovernorLayer::new(governor_conf))
}

#[cfg(test)]
mod endpoint_tests {
    use super::*;
    use crate::utility::test_support::ensure_config;
    use axum::body::Body;
    use http::{Request, StatusCode};
    use tower::ServiceExt;

    async fn authed_router() -> (Router, tempfile::TempDir) {
        ensure_config();
        let (db, dir) = crate::utility::test_support::test_db().await;
        (create_router(db), dir)
    }

    async fn post_json(
        app: Router,
        uri: &str,
        bearer: Option<&str>,
        body: serde_json::Value,
    ) -> (StatusCode, serde_json::Value) {
        let mut builder = Request::builder()
            .method("POST")
            .uri(uri)
            .header("content-type", "application/json")
            .extension(axum::extract::ConnectInfo(
                "127.0.0.1:50000".parse::<std::net::SocketAddr>().unwrap(),
            ));
        if let Some(bearer) = bearer {
            builder = builder.header("authorization", format!("Bearer {bearer}"));
        }

        let response = app
            .oneshot(builder.body(Body::from(body.to_string())).unwrap())
            .await
            .unwrap();
        let status = response.status();
        let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        let json = serde_json::from_slice(&bytes).unwrap_or(serde_json::Value::Null);
        (status, json)
    }

    async fn signup(
        app: Router,
        username: &str,
        password: &str,
    ) -> (StatusCode, serde_json::Value) {
        post_json(
            app,
            "/auth/signup",
            None,
            serde_json::json!({"username": username, "password": password}),
        )
        .await
    }

    async fn signup_and_get_token(app: Router, username: &str) -> (Router, String) {
        let (_, body) = signup(app.clone(), username, "TestPassword123!").await;
        let token = body["tokens"]["access_token"]
            .as_str()
            .expect("signup should return an access token")
            .to_string();
        (app, token)
    }

    #[tokio::test]
    async fn signup_returns_201_with_tokens() {
        let (app, _dir) = authed_router().await;

        let (status, body) = signup(app, "routertest", "TestPassword123!").await;
        assert_eq!(status, StatusCode::CREATED);
        assert_eq!(body["success"], true);
        assert!(body["tokens"]["access_token"].as_str().is_some());
        assert!(body["tokens"]["refresh_token"].as_str().is_some());
    }

    #[tokio::test]
    async fn signup_duplicate_username_returns_400() {
        let (app, _dir) = authed_router().await;

        let (first, _) = signup(app.clone(), "routertest", "TestPassword123!").await;
        assert_eq!(first, StatusCode::CREATED);

        let (second, _) = signup(app, "routertest", "DifferentPass123!").await;
        assert_eq!(second, StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn signup_short_username_returns_500_current_behaviour() {
        let (app, _dir) = authed_router().await;

        let (status, _) = signup(app, "a", "TestPassword123!").await;
        assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
    }

    #[tokio::test]
    async fn signup_invalid_email_returns_500_current_behaviour() {
        let (app, _dir) = authed_router().await;

        let (status, _) = post_json(
            app,
            "/auth/signup",
            None,
            serde_json::json!({
                "username": "routertest",
                "email": "not-an-email",
                "password": "TestPassword123!"
            }),
        )
        .await;
        assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
    }

    #[tokio::test]
    async fn refresh_garbage_token_returns_401() {
        let (app, _dir) = authed_router().await;

        let (status, _) = post_json(
            app,
            "/auth/refresh",
            None,
            serde_json::json!({"refresh_token": "not-a-jwt"}),
        )
        .await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
    }

    #[tokio::test]
    async fn logout_garbage_token_returns_401() {
        let (app, _dir) = authed_router().await;

        let (status, _) = post_json(
            app,
            "/auth/logout",
            None,
            serde_json::json!({"refresh_token": "not-a-jwt"}),
        )
        .await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
    }

    #[tokio::test]
    async fn delete_with_wrong_password_returns_401() {
        let (app, _dir) = authed_router().await;
        let (app, token) = signup_and_get_token(app, "routertest").await;

        let (status, _) = post_json(
            app,
            "/auth/delete",
            Some(&token),
            serde_json::json!({
                "username_or_email": "routertest",
                "password": "WrongPassword123!"
            }),
        )
        .await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
    }

    #[tokio::test]
    async fn update_profile_empty_username_returns_400() {
        let (app, _dir) = authed_router().await;
        let (app, token) = signup_and_get_token(app, "routertest").await;

        let (status, _) = post_json(
            app,
            "/auth/updateuserprofile",
            Some(&token),
            serde_json::json!({"username": ""}),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn full_auth_lifecycle_roundtrips() {
        let (app, _dir) = authed_router().await;
        let (app, access_token) = signup_and_get_token(app.clone(), "routertest").await;

        let (status, me) = post_json(
            app.clone(),
            "/auth/me",
            Some(&access_token),
            serde_json::json!({
                "username_or_email": "routertest",
                "password": "TestPassword123!",
                "fields": ["username"]
            }),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(me["data"]["username"], "routertest");

        let (status, _) = post_json(
            app,
            "/auth/updateuserprofile",
            Some(&access_token),
            serde_json::json!({"username": "renamed"}),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
    }
}
