//! Main entry point for the server cli Commands.
//!
//! Commands shared by every Quorum server are defined in `quorum_core`'s
//! command registry; the table below registers the commands that only the
//! private (self-hosted) server has.

use quorum_core::cli::commands::db::db_delete;
use quorum_core::cli::commands::server::login;
use quorum_core::cli::registry::CommandDef;

/// CLI commands exclusive to the private (self-hosted) server.
///
/// Commands shared by every Quorum server are defined in `quorum_core`'s
/// command registry; this table registers the private-only additions and is
/// passed to `run_server` as `extra_commands`. Each entry is formatted as
/// follows:
/// * `name` - name of the command
/// * `summary` - short summary of what the command is
/// * `description` - the full length of the description
/// * `usage` - how to use the command
/// * `requires_auth` - true if it requires the user to be authenticated
/// * `requires_admin` - true if it requires the user to be the administrator
/// * `params` - parameters the command takes, with the meaning of each
/// * `handler` - the function to run when the command is entered
pub static PRIVATE_COMMANDS: &[CommandDef] = &[
    quorum_core::cmd!(
        "config:config",
        "Views or updates the server configuration.",
        "With no arguments or `show`, prints the full configuration. With `keys`, lists every configuration key with its description and default. With a key, prints that key's current value and details. With a key and a value, updates that setting and persists it to secrets.enc.",
        "config [show | keys | <key> [<value>]]",
        false,
        true,
        &[
            ("show", "Prints the full configuration"),
            (
                "keys",
                "Lists all configuration keys with descriptions and defaults"
            ),
            ("key", "The config key to view or update, e.g. server_host"),
            (
                "value",
                "The new value for the key; omit it to just view the key"
            ),
        ],
        quorum_core::cli::commands::config::config
    ),
    quorum_core::cmd!(
        "server:login",
        "Authenticates an operator session in the terminal.",
        "Prompts for the server passphrase and verifies it against secrets.enc. On success, grants access to write/destructive commands for the next 20 minutes of inactivity.",
        "server:login",
        false,
        false,
        &[],
        login
    ),
    quorum_core::cmd!(
        "db:delete",
        "Deletes ALL database data after confirmation.",
        "Prompts for confirmation, then requires the server passphrase to verify authority. Deletes the entire database directory and recreates it empty, then shuts the server down for a manual restart.",
        "db:delete",
        true,
        true,
        &[],
        db_delete
    ),
];

#[cfg(test)]
mod tests {
    use super::*;
    use quorum_core::cli::commands_list::CORE_COMMANDS;

    #[test]
    fn every_private_command_has_complete_metadata() {
        for cmd in PRIVATE_COMMANDS {
            assert!(!cmd.name.is_empty(), "command with empty name");
            assert!(!cmd.summary.is_empty(), "{}: empty summary", cmd.name);
            assert!(
                !cmd.description.is_empty(),
                "{}: empty description",
                cmd.name
            );
            assert!(!cmd.usage.is_empty(), "{}: empty usage", cmd.name);
        }
    }

    #[test]
    fn private_command_names_are_unique_and_do_not_shadow_core_commands() {
        let private_count = PRIVATE_COMMANDS.len();
        let mut names: Vec<&str> = PRIVATE_COMMANDS.iter().map(|c| c.name).collect();
        names.extend(CORE_COMMANDS.iter().map(|c| c.name));
        names.sort_unstable();
        names.dedup();
        assert_eq!(
            names.len(),
            private_count + CORE_COMMANDS.len(),
            "duplicate command names across the two tables: {names:?}"
        );
    }
}
