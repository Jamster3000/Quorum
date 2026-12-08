//! Integration test: `secrets.enc` backup recovery

use quorum_core::utility::config::Config;
use quorum_core::utility::config_schema::default_config_fields;
use quorum_core::utility::secrets::{SECRETS_PATH, save_encrypted_config, secrets_exist};
use std::path::PathBuf;

const DEBUG_PASSPHRASE: &str = "correct horse battery staple";

struct CwdGuard(PathBuf);

impl Drop for CwdGuard {
    fn drop(&mut self) {
        std::env::set_current_dir(&self.0).unwrap();
    }
}

#[cfg(debug_assertions)]
#[test]
fn delete_primary_is_restored_from_backup_on_load() {
    let dir = tempfile::tempdir().unwrap();
    let _guard = CwdGuard(std::env::current_dir().unwrap());
    std::env::set_current_dir(dir.path()).unwrap();

    let mut fields = default_config_fields();
    fields.server_port = 41234;
    save_encrypted_config(&fields, DEBUG_PASSPHRASE).unwrap();

    std::fs::remove_file(SECRETS_PATH).unwrap();
    assert!(!secrets_exist(), "primary should be gone");

    Config::load().expect("load should restore from the backup");

    assert!(secrets_exist(), "primary should be restored");
    assert_eq!(Config::get().server_port, 41234);
}
