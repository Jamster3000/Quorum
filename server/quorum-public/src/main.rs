//! This is the main entry point for the Quorum Public server.
//!
//! Use `cargo run -p quorum-public` to build/run the public version,
//! which combines the `quorum-core` shared code.

mod cli;
mod db;
mod models;
mod routes;
mod tests;
mod utility;

use crate::tests::init::run_all_tests;
use cli::commands_list::PUBLIC_COMMANDS;
use quorum_core::server::{ServerOptions, run_server};
use routes::route::create_router;
use std::future::Future;
use std::pin::Pin;

/// Public server binary entry point.
///
/// wires the public server's schema, router, and CLI commands into the
/// shared `run_server` lifecycle and blocks until the server shuts down.
#[tokio::main]
async fn main() {
    run_server(ServerOptions {
        schema: include_str!("../initial.surql"),
        router: create_router,
        extra_commands: PUBLIC_COMMANDS,
        run_tests: Some(|| Box::pin(run_all_tests()) as Pin<Box<dyn Future<Output = ()> + Send>>),
        block_ctrl_c: cfg!(not(debug_assertions)),
    })
    .await;
}

#[cfg(test)]
mod schema_tests {
    use quorum_core::server::init_schema;
    use surrealdb::engine::local::SurrealKv;

    #[tokio::test]
    async fn embedded_schema_applies_cleanly() {
        let dir = tempfile::tempdir().unwrap();

        let db = surrealdb::Surreal::new::<SurrealKv>(dir.path().join("test.db"))
            .await
            .unwrap();
        db.use_ns("test").use_db("test").await.unwrap();

        init_schema(&db, include_str!("../initial.surql"))
            .await
            .unwrap();
    }
}
