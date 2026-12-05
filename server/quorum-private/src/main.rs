//! This is the main entry point for the Quorum Private server.
//!
//! Use `cargo run -p quorum-private` to build/run the private version,
//! which combines the `quorum-core` shared code.

mod cli;
mod routes;

use cli::commands_list::PRIVATE_COMMANDS;
use quorum_core::server::{ServerOptions, run_server};
use routes::route::create_router;

/// Private server binary entry point.
///
/// wires the private server's schema, router, and CLI commands into the
/// shared `run_server` lifecycle and blocks until the server shuts down.
#[tokio::main]
async fn main() {
    run_server(ServerOptions {
        schema: include_str!("../initial.surql"),
        router: create_router,
        extra_commands: PRIVATE_COMMANDS,
        run_tests: None,
        block_ctrl_c: false,
    })
    .await;
}
