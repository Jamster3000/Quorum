//! Functions for managing refresh tokens in the database.
//! This includes storing, validating, revoking, and deleting refresh tokens.

use quorum_core::db::init::DB;
use sha2::{Digest, Sha256};
use std::error::Error;

#[derive(Debug, PartialEq, Eq)]
/// Outcome of presenting a refresh token for validation.
pub enum RefreshTokenStatus {
    Active,  // Found, not revoked, not expired
    Revoked, // Found but revoked
    Invalid, // No row, or expired
}

/// Single-lookup check for the presented refresh token, replacing the old
/// `is_refresh_token_revoked` + `validate_refresh_token` pair.
/// Revoked beats expired: a revoked token presented again triggers reuse
/// detection even past its expiry.
pub async fn check_refresh_token(
    db: &DB,
    user_id: &str,
    token_hash: &str,
) -> Result<RefreshTokenStatus, Box<dyn Error + Send + Sync>> {
    let query = "SELECT VALUE [is_revoked, expires_at > time::now()]\
        FROM refresh_tokens
        WHERE user_id = <record> $user_id
        AND token_hash = $token_hash
        LIMIT 1";

    let mut response = db
        .query(query)
        .bind(("user_id", format!("users:{user_id}")))
        .bind(("token_hash", token_hash))
        .await?;

    let rows: Vec<serde_json::Value> = response.take(0)?;

    let Some(row) = rows.first().and_then(|v| v.as_array()) else {
        return Ok(RefreshTokenStatus::Invalid);
    };

    let is_revoked = row.first().and_then(|v| v.as_bool()).unwrap_or(false);
    let not_expired = row.get(1).and_then(|v| v.as_bool()).unwrap_or(false);

    if is_revoked {
        return Ok(RefreshTokenStatus::Revoked);
    }
    if !not_expired {
        return Ok(RefreshTokenStatus::Invalid);
    }
    Ok(RefreshTokenStatus::Active)
}

/// Stores a new refresh token for a user in the database.
/// The token is hashed before storage for security purposes.
///
/// # Arguments
/// * `db` - A reference to the database connection.
/// * `user_id` - The ID of the user the token belongs to.
/// * `refresh_token` - The refresh token to be stored.
/// * `expires_at` - The expiration time of the refresh token (Unix timestamp).
///
/// # Returns
/// * `Ok(())` if the token was successfully stored.
/// * `Err` if there was an error during the database operation.
///
/// # Example
/// ```no_run
/// use quorum_core::db::init::DB;
/// use quorum_public::db::queries::tokens::store_refresh_token;
///
/// # async fn example(db: &DB) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
/// store_refresh_token(db, "user123", "some_refresh_token", 1700000000).await?;
/// # Ok(())
/// # }
/// ```
pub async fn store_refresh_token(
    db: &DB,
    user_id: &str,
    refresh_token: &str,
    expires_at: i64,
) -> Result<(), Box<dyn Error + Send + Sync>> {
    let token_hash = hash_token(refresh_token);

    let query = "CREATE refresh_tokens
         SET user_id = <record> $user_id,
         token_hash = $token_hash,
         expires_at = time::from_unix($expires_at),
         is_revoked = false";

    db.query(query)
        .bind(("user_id", format!("users:{}", user_id)))
        .bind(("token_hash", token_hash))
        .bind(("expires_at", expires_at))
        .await?;

    Ok(())
}

/// Revokes a refresh token by setting its `is_revoked` flag to true in the database.
///
/// # Arguments
/// * `db` - A reference to the database connection.
/// * `refresh_token` - The refresh token to be revoked.
///
/// # Returns
/// * `Ok(())` if the token was successfully revoked.
/// * `Err` if there was an error during the database operation.
///
/// # Example
/// ```no_run
/// use quorum_core::db::init::DB;
/// use quorum_public::db::queries::tokens::revoke_refresh_token;
///
/// # async fn example(db: &DB) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
/// revoke_refresh_token(db, "some_refresh_token").await?;
/// # Ok(())
/// # }
/// ```
pub async fn revoke_refresh_token(
    db: &DB,
    refresh_token: &str,
) -> Result<(), Box<dyn Error + Send + Sync>> {
    let token_hash = hash_token(refresh_token);
    let query = "UPDATE refresh_tokens SET is_revoked = true WHERE token_hash = $token_hash";

    db.query(query).bind(("token_hash", token_hash)).await?;

    Ok(())
}

/// Deletes all refresh tokens associated with a user from the database.
///
/// # Arguments
/// * `db` - A reference to the database connection.
/// * `user_id` - The ID of the user whose tokens should be deleted.
///
/// # Returns
/// * `Ok(())` if the tokens were successfully deleted.
/// * `Err` if there was an error during the database operation.
///
/// # Example
/// ```no_run
/// use quorum_core::db::init::DB;
/// use quorum_public::db::queries::tokens::delete_all_user_tokens;
///
/// # async fn example(db: &DB) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
/// delete_all_user_tokens(db, "user123").await?;
/// # Ok(())
/// # }
/// ```
pub async fn delete_all_user_tokens(
    db: &DB,
    user_id: &str,
) -> Result<(), Box<dyn Error + Send + Sync>> {
    let id = user_id
        .trim()
        .strip_prefix("users:")
        .unwrap_or(user_id.trim());
    let query = "DELETE FROM refresh_tokens WHERE user_id = <record> $user_id";

    db.query(query)
        .bind(("user_id", format!("users:{}", id)))
        .await?;

    Ok(())
}

/// Hashes a refresh token using SHA-256 for secure storage in the database.
///
/// # Arguments
/// * `token` - The refresh token to be hashed.
///
/// # Returns
/// * A `String` representing the SHA-256 hash of the token.
///
/// # Example
/// ```no_run
/// use quorum_public::db::queries::tokens::hash_token;
///
/// let hashed_token = hash_token("some_refresh_token");
/// ```
pub(crate) fn hash_token(token: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(token.as_bytes());
    hex::encode(hasher.finalize())
}

/// Atomically rotates a refresh token: stores the new one and revokes the old
/// one inside a single transaction, so a failure never leaves two live tokens.
///
/// # Arguments
/// * `db` - A reference to the database connection.
/// * `user_id` - The ID of the user the tokens belong to.
/// * `old_refresh_token` - The presented token, which is revoked.
/// * `new_refresh_token` - The freshly minted token, which is stored.
/// * `expires_at` - The expiration time of the new token (Unix timestamp).
pub async fn rotate_refresh_token(
    db: &DB,
    user_id: &str,
    old_refresh_token: &str,
    new_refresh_token: &str,
    expires_at: i64,
) -> Result<(), Box<dyn Error + Send + Sync>> {
    let query = r#"
        BEGIN TRANSACTION;
        CREATE refresh_tokens
            SET user_id = <record> $user_id,
                token_hash = $new_hash,
                expires_at = time::from_unix($expires_at),
                is_revoked = false;
        UPDATE refresh_tokens SET is_revoked = true WHERE token_hash = $old_hash;
        COMMIT TRANSACTION;
    "#;

    let response = db
        .query(query)
        .bind(("user_id", format!("users:{user_id}")))
        .bind(("new_hash", hash_token(new_refresh_token)))
        .bind(("old_hash", hash_token(old_refresh_token)))
        .bind(("expires_at", expires_at))
        .await?;

    response.check()?;

    Ok(())
}
