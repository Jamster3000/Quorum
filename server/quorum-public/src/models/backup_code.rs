//! Email backup code model: plaintext code plus its stored hash.

use serde::{Deserialize, Serialize};
use surrealdb_types::SurrealValue;

/// A single backup code: the hashed form is persisted, the plaintext is only
/// present when the code is being delivered to the user.
#[derive(Debug, Clone, Serialize, Deserialize, SurrealValue)]
pub struct EmailBackupCode {
    pub plain: Option<String>,
    pub hash: String,
}
