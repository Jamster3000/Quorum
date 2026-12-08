//! Centralized configuration management.
//!
//! Configuration is loaded once at startup from an AES-256-GCM encrypted file (`secrets.enc`),
//! decrypted using a passphrase the admin enters at the terminal. No `.env` files, no plaintext
//! secrets on disk.
//!
//! The loaded config is stored in a global [`ArcSwap`] singleton, meaning:
//! - All reads are atomic and lock-free via [`Config::get()`]
//! - The config can be hot-reloaded at runtime via [`Config::reload()`] without restarting the server
//! - Any reload is immediately visible to all subsequent [`Config::get()`] calls across all threads
//!
//! **All configuration fields are defined in `config_schema.rs`** using the `define_config_schema!` macro.
//! This file now handles only the runtime logic (loading, reloading, parsing) — it never duplicates field definitions.

use crate::utility::config_schema::{ConfigFields, parse_config_field};
use crate::utility::secrets::{SECRETS_BACKUP_PATH, SECRETS_PATH};
use crate::utility::secrets::{
    load_encrypted_config, prompt_passphrase, prompt_passphrase_new, run_setup,
    save_encrypted_config, secrets_exist,
};
use crate::utility::std::{press_enter_to_continue, typewriter_println};
use arc_swap::ArcSwap;
use colored::Colorize;
use std::path::Path;
use std::sync::Arc;
use std::sync::OnceLock;
use zeroize::Zeroizing;

static CONFIG: OnceLock<ArcSwap<ConfigFields>> = OnceLock::new();

pub struct Config;

impl Config {
    /// Loads configuration from `secrets.enc` and initialises the global singleton.
    ///
    /// On first run (no `secrets.enc` exists), walks the admin through the interactive setup
    /// wizard, prompts for a passphrase, encrypts the config, saves it, then loads it.
    ///
    /// On subsequent runs, prompts for the passphrase and decrypts the existing file.
    ///
    /// # Errors
    ///
    /// Returns an `Err` when the secrets file is missing or corrupted, the
    /// passphrase is wrong, or the decrypted config fails to deserialize.
    ///
    /// # Returns
    /// `Ok(())` once the global singleton has been initialized.
    pub fn load() -> Result<(), Box<dyn std::error::Error>> {
        if !Path::new(SECRETS_PATH).exists() && Path::new(SECRETS_BACKUP_PATH).exists() {
            let backup_data = std::fs::read(SECRETS_BACKUP_PATH)
                .map_err(|e| format!("Failed to read backup: {}", e))?;
            std::fs::write(SECRETS_PATH, backup_data)
                .map_err(|e| format!("Failed to restore from backup: {}", e))?;
        }

        if secrets_exist() {
            if !cfg!(debug_assertions) {
                println!();
                typewriter_println(&format!(
                    "{}",
                    "Enter passphrase to unlock the server...".cyan().bold()
                ))
                .map_err(|e| e.to_string())?;

                let passphrase = Zeroizing::new(prompt_passphrase()?);
                Self::load_with_passphrase(&passphrase)
            } else {
                Self::load_with_passphrase("correct horse battery staple")
            }
        } else {
            let config_fields = run_setup()?;

            if !cfg!(debug_assertions) {
                let passphrase = Zeroizing::new(prompt_passphrase_new()?);

                println!();
                typewriter_println(&format!(
                    "{}",
                    "Passphrase setup successfully!".cyan().bold()
                ))
                .map_err(|e| e.to_string())?;

                press_enter_to_continue(true, true);
                save_encrypted_config(&config_fields, &passphrase)?;
            } else {
                save_encrypted_config(&config_fields, "correct horse battery staple")?;
            }

            Self::load()
        }
    }

    /// Reloads configuration from `secrets.enc` without restarting the server.
    ///
    /// # Panics
    ///
    /// Panics if `Config::load()` has not been called first (config not initialized).
    ///
    /// # Errors
    ///
    /// Returns an `Err` when the prompt cannot be read, the passphrase is
    /// wrong, or the reloaded config fails to decrypt or deserialize.
    ///
    /// # Returns
    /// `Ok(())` once the reloaded values are visible to all threads.
    pub fn reload() -> Result<(), Box<dyn std::error::Error>> {
        typewriter_println(&format!(
            "{}",
            "Enter passphrase to reload config...".cyan().bold()
        ))
        .map_err(|e| e.to_string())?;

        let passphrase = prompt_passphrase()?;
        let config_fields = load_encrypted_config(&passphrase)?;

        CONFIG
            .get()
            .expect("Config not initialized. Call Config::load() first.")
            .store(Arc::new(config_fields));

        Ok(())
    }

    /// Loads config with a known passphrase (used during setup and testing).
    ///
    /// # Arguments
    /// * `passphrase` - The passphrase to decrypt `secrets.enc` with.
    ///
    /// # Errors
    ///
    /// Returns an `Err` when decryption or deserialization fails, or when the
    /// singleton was already set through a different code path.
    ///
    /// # Returns
    /// `Ok(())` once the config is stored in the global singleton.
    pub fn load_with_passphrase(passphrase: &str) -> Result<(), Box<dyn std::error::Error>> {
        let config_fields = load_encrypted_config(passphrase)
            .map_err(|e| -> Box<dyn std::error::Error> { e.into() })?;

        if let Some(existing) = CONFIG.get() {
            existing.store(Arc::new(config_fields));
            Ok(())
        } else {
            CONFIG
                .set(ArcSwap::from_pointee(config_fields))
                .map_err(|_| "Config already initialized".into())
        }
    }

    /// Returns a snapshot of the current configuration.
    ///
    /// # Panics
    ///
    /// Panics if `Config::load()` has not been called first (config not initialized).
    ///
    /// # Returns
    /// An atomic snapshot guard of the live `ConfigFields`.
    pub fn get() -> arc_swap::Guard<Arc<ConfigFields>> {
        CONFIG
            .get()
            .expect("Config not initialized. Call Config::load() first.")
            .load()
    }

    /// Updates a single config field by key.
    ///
    /// # Arguments
    /// * `config_key` - The name of the field to update (e.g., "server_port", "jwt_secret")
    /// * `config_value` - The new value as a string (will be parsed to the field's type)
    ///
    /// # Errors
    /// Returns an error if:
    /// - The key is unknown
    /// - The value cannot be parsed to the field's type
    /// - Config is not initialised
    pub fn update(config_key: &str, config_value: &str) -> Result<(), Box<dyn std::error::Error>> {
        let existing = CONFIG
            .get()
            .ok_or("Config not initialized. Call Config::load() first.")?;

        let current = existing.load();
        let mut new_fields = (**current).clone();

        // Try to parse the field
        match parse_config_field(&mut new_fields, config_key, config_value) {
            Ok(true) => {
                // Field was recognised and parsed successfully
                if cfg!(debug_assertions) {
                    save_encrypted_config(&new_fields, "correct horse battery staple")?;
                } else {
                    typewriter_println(&format!(
                        "{}",
                        "Enter passphrase to save config...".cyan().bold()
                    ))
                    .map_err(|e| e.to_string())?;

                    let passphrase = Zeroizing::new(prompt_passphrase()?);

                    // Verify the passphrase decrypts the current file before
                    // re-encrypting, so a typo can't lock the operator out.
                    load_encrypted_config(&passphrase)?;

                    save_encrypted_config(&new_fields, &passphrase)?;
                }
                existing.store(Arc::new(new_fields));
                Ok(())
            }
            Ok(false) => {
                // Field name not recognised
                Err(format!(
                    "Unknown config key: {}. Valid keys: {}",
                    config_key,
                    field_names().join(", ")
                )
                .into())
            }
            Err(e) => {
                // Parse failed
                Err(e.into())
            }
        }
    }

    /// Used in testing to setup config signleton.
    ///
    /// This skips the whole file handling, encryption, etc.
    /// STRICTLY intended for testing usage only.
    ///
    /// # Arguments
    /// * `fields` - All the available fields for config
    ///
    /// # Example
    /// ```
    /// use std::sync::OnceLock;
    ///
    /// static CONFIG_INIT: OnceLock<()> = OnceLock::new();
    ///
    /// pub(crate) fn ensure_config() {
    ///     CONFIG_INIT.get_or_init(|| {
    ///         quorum_core::utility::config::Config::init_with_fields(
    ///             quorum_core::utility::config_schema::default_config_fields(),
    ///         );
    ///     });
    /// }
    /// ```
    pub fn init_with_fields(fields: ConfigFields) {
        if let Some(existing) = CONFIG.get() {
            existing.store(Arc::new(fields));
            return;
        } else {
            if CONFIG.set(ArcSwap::from_pointee(fields.clone())).is_err() {
                CONFIG.get().unwrap().store(Arc::new(fields));
            }
        }
    }
}

pub use crate::utility::config_schema::{
    CONFIG_SCHEMA, ConfigFieldMeta, config_sections, default_config_fields, field_names,
};

#[cfg(test)]
mod tests {
    use super::*;
    use crate::utility::config_schema::default_config_fields;
    use crate::utility::test_support::{config_lock, cwd_lock};

    struct CwdGuard(std::path::PathBuf);

    impl Drop for CwdGuard {
        fn drop(&mut self) {
            std::env::set_current_dir(&self.0).unwrap();
        }
    }

    #[test]
    fn update_rejects_unknown_keys() {
        let _config = config_lock().lock().unwrap();
        let _lock = cwd_lock().lock().unwrap();

        let dir = tempfile::tempdir().unwrap();
        let _guard = CwdGuard(std::env::current_dir().unwrap());
        std::env::set_current_dir(dir.path()).unwrap();

        Config::init_with_fields(default_config_fields());

        let err = Config::update("not_a_real_key", "1").unwrap_err();
        assert!(err.to_string().contains("Unknown config key"));
    }

    #[test]
    fn update_applies_and_persists_a_known_key() {
        let _config = config_lock().lock().unwrap();
        let _lock = cwd_lock().lock().unwrap();

        let dir = tempfile::tempdir().unwrap();
        let _guard = CwdGuard(std::env::current_dir().unwrap());
        std::env::set_current_dir(dir.path()).unwrap();

        Config::init_with_fields(default_config_fields());

        Config::update("session_timeout_mins", "45").unwrap();
        assert_eq!(Config::get().session_timeout_mins, 45);
    }

    #[test]
    fn update_rejects_values_that_fail_validation() {
        let _config = config_lock().lock().unwrap();
        let _lock = cwd_lock().lock().unwrap();

        let dir = tempfile::tempdir().unwrap();
        let _guard = CwdGuard(std::env::current_dir().unwrap());
        std::env::set_current_dir(dir.path()).unwrap();

        Config::init_with_fields(default_config_fields());

        assert!(Config::update("server_port", "not-a-number").is_err());
    }
}
