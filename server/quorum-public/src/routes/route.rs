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
mod router_tests {
    use super::*;
    use axum::body::Body;
    use http::{Request, StatusCode};
    use surrealdb::engine::local::SurrealKv;
    use tower::ServiceExt;

    static CONFIG_INIT: std::sync::OnceLock<()> = std::sync::OnceLock::new();

    fn ensure_config() {
        CONFIG_INIT.get_or_init(|| {
            let dir = tempfile::tempdir().unwrap();
            let original_cwd = std::env::current_dir().unwrap();
            std::env::set_current_dir(dir.path()).unwrap();

            let fields = quorum_core::utility::config_schema::default_config_fields();
            quorum_core::utility::secrets::save_encrypted_config(&fields, "test-passphrase")
                .unwrap();

            Config::load_with_passphrase("test-passphrase").unwrap();

            std::env::set_current_dir(original_cwd).unwrap();
        });
    }

    async fn test_router() -> (Router, tempfile::TempDir) {
        ensure_config();
        let dir = tempfile::tempdir().unwrap();

        let db = surrealdb::Surreal::new::<SurrealKv>(dir.path().join("test.db"))
            .await
            .unwrap();

        db.use_ns("test").use_db("test").await.unwrap();

        (create_router(db), dir)
    }

    #[tokio::test]
    async fn echo_route_returns_posted_message() {
        let (app, _db_dir) = test_router().await;

        let request = Request::builder()
            .method("POST")
            .uri("/echo")
            .header("content-type", "application/json")
            .body(Body::from(r#"{"message":"hello router"}"#))
            .unwrap();

        let response = app.oneshot(request).await.unwrap();
        assert_eq!(response.status(), StatusCode::OK);

        let body = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();

        let json: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(json["echoed"], "hello router");
    }

    #[tokio::test]
    async fn protected_route_rejects_missing_token() {
        let (app, _db_dir) = test_router().await;

        let request = Request::builder()
            .method("POST")
            .uri("/auth/me")
            .header("content-type", "application/json")
            .extension(axum::extract::ConnectInfo(
                "127.0.0.1:50000".parse::<std::net::SocketAddr>().unwrap(),
            ))
            .body(Body::from("{}"))
            .unwrap();

        let response = app.oneshot(request).await.unwrap();
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    }

    #[tokio::test]
    async fn unknown_route_returns_404() {
        let (app, _db_dir) = test_router().await;

        let request = Request::builder()
            .uri("/nope")
            .extension(axum::extract::ConnectInfo(
                "127.0.0.1:50000".parse::<std::net::SocketAddr>().unwrap(),
            ))
            .body(Body::empty())
            .unwrap();

        let response = app.oneshot(request).await.unwrap();
        assert_eq!(response.status(), StatusCode::NOT_FOUND);
    }
}
