use serde::{Deserialize, Serialize};
use surrealdb_types::SurrealValue;

#[derive(Debug, Clone, Serialize, Deserialize, SurrealValue)]
pub struct EmailBackupCode {
    pub plain: Option<String>,
    pub hash: String,
}
