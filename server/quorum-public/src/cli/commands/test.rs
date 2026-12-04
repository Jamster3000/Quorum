use crate::tests::init::run_all_tests;
use quorum_core::cli::registry::CmdCtx;

/// Runs all tests in the `tests` module.
///
/// # Arguments
/// * `_ctx` - The command context, unused by this command.
///
/// # Example
/// ```rust,ignore
/// run().await;
/// ```
pub async fn run(_ctx: CmdCtx) {
    run_all_tests().await;
}
