//! Terminal CLI loop: parse commands, resolve them against the registry, dispatch.
//!
//! Runs on a blocking task alongside the server, merging `CORE_COMMANDS`
//! with each binary's `extra_commands`, and enforcing admin authentication
//! for privileged commands through `AdminSession`.

use crate::cli::commands_list::CORE_COMMANDS;
use crate::cli::registry::{CommandDef, dispatch};
use crate::db::init::DB;
use crate::models::admin::AdminSession;
use colored::Colorize;
use std::io::{self, Write};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::sync::watch;

/// Parses an input line into the command name and its raw arguments.
///
/// Commands use a colon between the command category and the actual command,
/// making parsing very simple and easy to do.
///
/// # Arguments
/// * `input` - A string slice that holds the command input.
///
/// # Returns
/// Returns `Some((name, raw_args))` such as `("db:table", "users, 2")`, or
/// `None` if the input is empty.
fn parse(input: &str) -> Option<(String, &str)> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return None;
    }

    let (name_part, raw) = trimmed.split_once(' ').unwrap_or((trimmed, ""));

    let name = name_part
        .split(':')
        .map(|s| s.trim().to_lowercase())
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(":");

    if name.is_empty() {
        return None;
    }

    Some((name, raw.trim()))
}

/// Spawns the CLI in a separate blocking task.
///
/// The server sits on the main thread/task, whilst the CLI runs on a separate
/// task to avoid holding the server from handling requests. Commands are
/// resolved against `registry::CORE_COMMANDS` combined with `extra_commands`,
/// which is how each server binary registers its own commands on top of the
/// shared ones.
///
/// # Arguments
/// * `extra_commands` - Commands specific to this server binary, on top of the core commands.
/// * `db` - A reference to the database connection.
/// * `server_start` - The instant when the server started, used for uptime calculations.
/// * `shutdown_tx` - A watch channel sender to signal server shutdown.
pub async fn spawn_cli(
    extra_commands: &'static [CommandDef],
    db: DB,
    server_start: Instant,
    shutdown_tx: watch::Sender<bool>,
) {
    let session = Arc::new(Mutex::new(AdminSession::new()));
    let handle = tokio::runtime::Handle::current();

    let commands: Vec<&'static CommandDef> =
        CORE_COMMANDS.iter().chain(extra_commands.iter()).collect();

    let commands: &'static [&'static CommandDef] = Box::leak(commands.into_boxed_slice());

    tokio::task::spawn_blocking(move || {
        std::thread::sleep(Duration::from_millis(600));

        loop {
            print!("{} ", ">".cyan().bold());
            io::stdout().flush().unwrap();

            let mut input = String::new();
            match io::stdin().read_line(&mut input) {
                Ok(0) => break,
                Ok(_) => {}
                Err(_) => break,
            }

            {
                let mut sess = session.lock().unwrap();
                if sess.logged_in && !sess.is_valid() {
                    println!(
                        "{}",
                        "Session expired after 20 minutes of inactivity. Please run server:login again."
                            .yellow()
                    );
                    sess.logout();
                }
            }

            let Some((name, raw)) = parse(&input) else {
                continue;
            };

            handle.block_on(dispatch(
                commands,
                &name,
                raw,
                &db,
                &session,
                server_start,
                &shutdown_tx,
            ));
        }
    });
}

/// Checks if a command requires admin privileges.
///
/// Uses the `AdminSession` built struct to determine if the current session is valid and has admin privileges.
/// If not, it prints an error message and returns false, stopping the command from executing.
///
/// The intention of this functionality is so that if someone was to have gotten unauthorised access to the actively running server
/// and try to run a command, this safeguards against them running anything dangerous or destructive without first authenticating as an admin user.
/// Which without the correct account information of the admin user, they are unable to do any serious harm.
///
/// # Arguments
/// * `session` - A reference to the admin session, wrapped in Arc<Mutex<>> for thread-safe access.
///
/// # Returns
/// * `bool` - Returns true if the session is valid and has admin privileges, false otherwise.
///
/// # Example
/// ```no_run
/// use quorum_core::cli::run::require_admin;
/// use quorum_core::models::admin::AdminSession;
/// use std::sync::{Arc, Mutex};
///
/// let session = Arc::new(Mutex::new(AdminSession::new()));
///
/// if !require_admin(&session) {
///     return;
/// }
/// ```
pub fn require_admin(session: &Arc<Mutex<AdminSession>>) -> bool {
    let sess = session.lock().unwrap();
    if !sess.is_valid() {
        println!(
            "{}",
            "This command requires authentication. Please run server:login first.".red()
        );
        return false;
    }
    if !sess.is_admin {
        println!("{}", "This command requires admin privileges.".red());
        return false;
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::utility::config::Config;

    fn parse_input(input: &str) -> Option<(String, String)> {
        parse(input).map(|(name, raw)| (name, raw.to_string()))
    }

    #[test]
    fn empty_input_is_ignored() {
        assert_eq!(parse_input(""), None);
        assert_eq!(parse_input("  "), None);
    }

    #[test]
    fn base_command_has_no_args() {
        assert_eq!(parse_input("help"), Some(("help".into(), String::new())));
    }

    #[test]
    fn command_and_args_are_split_at_the_first_space() {
        assert_eq!(
            parse_input("db:table users, 2"),
            Some(("db:table".into(), "users, 2".into()))
        );
    }

    #[test]
    fn names_are_lowercased_and_empty_segments_dropped() {
        assert_eq!(
            parse_input("server:status"),
            Some(("server:status".into(), String::new()))
        );
    }

    #[test]
    fn colon_only_input_is_ignored() {
        assert_eq!(parse_input(":"), None);
        assert_eq!(parse_input(" :: "), None);
    }

    #[test]
    fn surrounding_whitespace_is_trimmed_from_both_parts() {
        assert_eq!(
            parse_input("  user:list    alice   "),
            Some(("user:list".into(), "alice".into()))
        );
    }

    #[test]
    fn locked_commands_reject_a_fresh_session() {
        use crate::models::admin::AdminSession;
        use crate::utility::config_schema::default_config_fields;
        use std::sync::{Arc, Mutex};

        let _lock = crate::utility::test_support::config_lock();

        Config::init_with_fields(default_config_fields());
        let session = Arc::new(Mutex::new(AdminSession::new()));
        assert!(!require_admin(&session));
    }

    #[test]
    fn non_admin_session_is_rejected_until_admin_is_granted() {
        use crate::models::admin::AdminSession;
        use crate::utility::config_schema::default_config_fields;
        use std::sync::{Arc, Mutex};

        let _lock = crate::utility::test_support::config_lock();

        let mut fields = default_config_fields();
        fields.session_timeout_mins = 20;
        Config::init_with_fields(fields);

        let mut session = AdminSession::new();
        session.login("op".to_string(), false);
        let session = Arc::new(Mutex::new(session));
        assert!(!require_admin(&session));

        session.lock().unwrap().update_is_admin(true);
        assert!(require_admin(&session));
    }
}
