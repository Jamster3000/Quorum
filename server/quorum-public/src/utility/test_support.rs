#![cfg(test)]

use std::sync::OnceLock;

static CONFIG_INIT: OnceLock<()> = OnceLock::new();

pub(crate) fn ensure_config() {
    CONFIG_INIT.get_or_init(|| {
        quorum_core::utility::config::Config::init_with_fields(
            quorum_core::utility::config_schema::default_config_fields(),
        );
    });
}
