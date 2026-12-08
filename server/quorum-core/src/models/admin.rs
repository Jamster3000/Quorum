//! Admin session model: CLI authentication state and inactivity timeout.
//!
//! Tracks whether an operator is logged in, who they are, whether they hold
//! admin rights, and when they were last active. `is_valid` enforces the
//! session timeout configured in `Config`.

use crate::utility::config::Config;
use std::time::{Duration, Instant};

/// State of an operator session in the server CLI.
pub struct AdminSession {
    pub logged_in: bool,
    pub last_active: Instant,
    pub username: Option<String>,
    pub is_admin: bool,
}

impl Default for AdminSession {
    fn default() -> Self {
        Self {
            logged_in: false,
            is_admin: false,
            last_active: Instant::now(),
            username: None,
        }
    }
}

/// Represents the state of an admin session in the CLI.
impl AdminSession {
    /// Create a logged-out session.
    ///
    /// # Returns
    /// A new `AdminSession` with `logged_in` false and no username.
    ///
    /// # Example
    /// ```
    /// use quorum_core::models::admin::AdminSession;
    ///
    /// let session = AdminSession::new();
    /// assert!(!session.logged_in);
    /// ```
    pub fn new() -> Self {
        Self::default()
    }

    /// Check whether the session is active and within the timeout window.
    ///
    /// A session is valid when the operator is logged in and the time since
    /// the last activity is below `session_timeout_mins` from `Config`.
    ///
    /// # Panics
    ///
    /// Panics if `Config::get()` has not been initialized (misconfiguration).
    ///
    /// # Returns
    /// `true` when the session may run authenticated commands, `false` otherwise.
    pub fn is_valid(&self) -> bool {
        let config = Config::get();
        let session_timeout_mins = config.session_timeout_mins;
        self.logged_in
            && self.last_active.elapsed() < Duration::from_secs(session_timeout_mins * 60)
    }

    /// Set whether the current session holds admin rights.
    ///
    /// # Arguments
    /// * `is_admin` - The new admin flag for this session.
    pub fn update_is_admin(&mut self, is_admin: bool) {
        self.is_admin = is_admin;
    }

    /// Mark the session as logged in and reset its activity timer.
    ///
    /// # Arguments
    /// * `username` - Name of the operator who authenticated.
    /// * `is_admin` - Whether this session holds admin rights.
    ///
    /// # Example
    /// ```
    /// use quorum_core::models::admin::AdminSession;
    ///
    /// let mut session = AdminSession::new();
    /// session.login("alice".to_string(), true);
    /// assert!(session.logged_in);
    /// ```
    pub fn login(&mut self, username: String, is_admin: bool) {
        self.logged_in = true;
        self.username = Some(username);
        self.is_admin = is_admin;
        self.last_active = Instant::now();
    }

    /// Mark the session as logged out and forget the username.
    ///
    /// # Example
    /// ```
    /// use quorum_core::models::admin::AdminSession;
    ///
    /// let mut session = AdminSession::new();
    /// session.login("alice".to_string(), true);
    /// session.logout();
    /// assert!(!session.logged_in);
    /// ```
    pub fn logout(&mut self) {
        self.logged_in = false;
        self.username = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::utility::config::Config;
    use crate::utility::config_schema::default_config_fields;

    #[test]
    fn fresh_login_is_valid() {
        let _lock = crate::utility::test_support::config_lock();

        let mut fields = default_config_fields();
        fields.session_timeout_mins = 20;
        Config::init_with_fields(fields);

        let mut session = AdminSession::new();
        session.login("alice".to_string(), true);
        assert!(session.is_valid());
    }

    #[test]
    fn logged_out_session_is_valid() {
        let _lock = crate::utility::test_support::config_lock();

        Config::init_with_fields(default_config_fields());
        assert!(!AdminSession::new().is_valid());
    }

    #[test]
    fn zero_timeout_means_immediately_expired() {
        let _lock = crate::utility::test_support::config_lock();

        let mut fields = default_config_fields();
        fields.session_timeout_mins = 0;
        Config::init_with_fields(fields);

        let mut session = AdminSession::new();
        session.login("alice".to_string(), true);
        assert!(!session.is_valid());
    }
}
