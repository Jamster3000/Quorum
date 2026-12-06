//! Routes for the private Quorum server.
//!
//! Builds the private server's Axum router: the shared `health` and `echo`
//! endpoints from `quorum-core`, wrapped in permissive CORS and standard
//! security response headers. The private server exposes no data routes;
//! all operator interaction happens through the terminal CLI.

use axum::{
    Router,
    routing::{get, post},
};
use http::header::{HeaderName, HeaderValue};
use quorum_core::db::init::DB;
use quorum_core::routes::{echo::echo, health::health};
use tower::ServiceBuilder;
use tower_http::cors::{Any, CorsLayer};
use tower_http::set_header::SetResponseHeaderLayer;

/// Build the private server's Axum router.
///
/// Wraps the shared `health` and `echo` routes in permissive CORS and a
/// set of security response headers (`x-frame-options`,
/// `strict-transport-security`, `x-content-type-options`), and binds the
/// database as router state for handlers that need it.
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
        .layer(cors)
        .layer(security_headers)
        .with_state(db)
}
