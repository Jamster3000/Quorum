//! Hardcoded server URL configuration for the desktop client.

use std::sync::OnceLock;

/// The base URL of the public Quorum server the client talks to.
static SERVER_URL: OnceLock<String> = OnceLock::new();

/// Initialises the SERVER_URL with a hardcoded value.
///
/// Must be called once at startup before any other configuration access.
///
/// # Panics
///
/// Panics if called more than once, since a `OnceLock` can only be set a
/// single time.
///
/// # Returns
/// Nothing; the URL is stored in the process-wide `SERVER_URL`.
pub fn init() {
    let url = "http://127.0.0.1:3000".to_string();

    SERVER_URL.set(url).expect("Failed to set SERVER_URL");
}

/// Gets the url of the public SERVER_URL
///
/// Currently, hardcoded -> Will need updating at later date.
///
/// # Returns
/// A static string slice representing the server URL.
///
/// # Example
/// ```
/// assert_eq!(
///     quorum_lib::config::get_server_url(),
///     "http://127.0.0.1:3000"
/// );
/// ```
pub fn get_server_url() -> &'static str {
    "http://127.0.0.1:3000"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn server_url_points_at_the_local_public_server() {
        assert_eq!(get_server_url(), "http://127.0.0.1:3000");
    }
}
