//! JWT token generation and verification.
//!
//! Creates access and refresh tokens with the appropriate claims, and validates
//! tokens against the configured JWT secret. All configuration values come from
//! the encrypted `Config` singleton.

use chrono::{Duration, Utc};
use jsonwebtoken::{DecodingKey, EncodingKey, Header, Validation, decode, encode};
use quorum_core::utility::config::Config;
use serde::{Deserialize, Serialize};
use std::error::Error;
use std::sync::{Arc, OnceLock, RwLock};

#[derive(Debug, Clone, Serialize, Deserialize)]
/// The JWT payload carried by both access and refresh tokens.
pub struct Claims {
    pub sub: String,
    pub username: String,
    pub exp: i64,
    pub iat: i64,
    pub token_type: String,
    #[serde(default)]
    pub jti: String,
}

struct JwtKeys {
    secret: Vec<u8>,
    encoding: EncodingKey,
    decoding: DecodingKey,
}

static JWT_KEYS: RwLock<Option<Arc<JwtKeys>>> = RwLock::new(None);
static VALIDATION: OnceLock<Validation> = OnceLock::new();

/// Runs `f` with the cached key pair for `secret`.
fn keys_for(secret: &[u8]) -> Arc<JwtKeys> {
    {
        let read = JWT_KEYS.read().unwrap();
        if let Some(keys) = read.as_ref()
            && keys.secret.as_slice() == secret
        {
            return Arc::clone(keys);
        }
    }

    let mut write = JWT_KEYS.write().unwrap();

    if let Some(keys) = write.as_ref()
        && keys.secret.as_slice() == secret
    {
        return Arc::clone(keys);
    }

    let keys = Arc::new(JwtKeys {
        secret: secret.to_vec(),
        encoding: EncodingKey::from_secret(secret).expect("Encoded secret key expected"),
        decoding: DecodingKey::from_secret(secret).expect("Decoded secret key expected"),
    });
    *write = Some(Arc::clone(&keys));
    keys
}

/// The shared `Validation` profile for incoming tokens: default algorithms
/// and expiry enforcement, initialised once.
fn validation() -> &'static Validation {
    VALIDATION.get_or_init(Validation::default)
}

/// Generates a new access token for a user.
///
/// Creates a JWT access token with the user's ID and username. The token is signed using
/// the configured `JWT_SECRET` and expires after `JWT_ACCESS_MINUTES` minutes.
/// Access tokens are short-lived and used for API request authentication.
///
/// # Arguments
/// * `user_id` - The unique identifier of the user.
/// * `username` - The username of the user.
///
/// # Returns
/// * `Ok(String)` - The encoded JWT token string.
/// * `Err(Box<dyn Error>)` - If token encoding fails or config is not initialised.
///
/// # Errors
/// Returns an error if:
/// - JWT encoding fails (invalid secret or configuration)
/// - The configured JWT secret is missing or invalid
/// - Config has not been initialised via `Config::load()`
///
/// # Example
/// ```rust,no_run
/// use quorum_public::utility::jwt;
///
/// let token = jwt::generate_access_token("user123", "john_doe")
///     .expect("Failed to generate token");
/// println!("Access token: {}", token);
/// ```
pub fn generate_access_token(user_id: &str, username: &str) -> Result<String, Box<dyn Error>> {
    let config = Config::get();
    let now = Utc::now();
    let expiry = now + Duration::minutes(config.jwt_access_minutes);

    let claims = Claims {
        sub: user_id.to_string(),
        username: username.to_string(),
        exp: expiry.timestamp(),
        iat: now.timestamp(),
        token_type: "access".to_string(),
        jti: new_jti(),
    };

    let keys = keys_for(config.jwt_secret.as_ref());
    let token = encode(&Header::default(), &claims, &keys.encoding)?;

    Ok(token)
}

/// Generates a new refresh token for a user.
///
/// Creates a JWT refresh token with the user's ID and username. The token is signed using
/// the configured `JWT_SECRET` and expires after `JWT_REFRESH_DAYS` days.
/// Refresh tokens are long-lived and used to obtain new access tokens without re-authentication.
///
/// # Arguments
/// * `user_id` - The unique identifier of the user.
/// * `username` - The username of the user.
///
/// # Returns
/// * `Ok(String)` - The encoded JWT token string.
/// * `Err(Box<dyn Error>)` - If token encoding fails or config is not initialised.
///
/// # Errors
/// Returns an error if:
/// - JWT encoding fails (invalid secret or configuration)
/// - The configured JWT secret is missing or invalid
/// - Config has not been initialised via `Config::load()`
///
/// # Example
/// ```rust,no_run
/// use quorum_public::utility::jwt;
///
/// let token = jwt::generate_refresh_token("user123", "john_doe")
///     .expect("Failed to generate token");
/// println!("Refresh token: {}", token);
/// ```
pub fn generate_refresh_token(user_id: &str, username: &str) -> Result<String, Box<dyn Error>> {
    let config = Config::get();
    let now = Utc::now();
    let expiry = now + Duration::days(config.jwt_refresh_days);

    let claims = Claims {
        sub: user_id.to_string(),
        username: username.to_string(),
        exp: expiry.timestamp(),
        iat: now.timestamp(),
        token_type: "refresh".to_string(),
        jti: new_jti(),
    };

    let keys = keys_for(config.jwt_secret.as_ref());
    let token = encode(&Header::default(), &claims, &keys.encoding)?;

    Ok(token)
}

/// Verifies and decodes a JWT token.
///
/// Validates the token signature against the configured `JWT_SECRET` and checks expiration.
/// Returns the decoded claims if the token is valid, allowing the caller to access the user ID
/// and other claim data without reparsing.
///
/// # Arguments
/// * `token` - The encoded JWT token string to verify.
///
/// # Returns
/// * `Ok(Claims)` - The decoded claims if the token is valid.
/// * `Err(Box<dyn Error>)` - If token verification fails.
///
/// # Errors
/// Returns an error if:
/// - The token is malformed or cannot be decoded
/// - The signature does not match the configured secret
/// - The token has expired
/// - Required claims are missing
/// - Config has not been initialised via `Config::load()`
///
/// # Example
/// ```rust,no_run
/// use quorum_public::utility::jwt;
///
/// let token = "eyJ0eXAiOiJKV1QiLCJhbGc..."; // Valid JWT
/// match jwt::verify_token(token) {
///     Ok(claims) => println!("Authenticated user: {}", claims.sub),
///     Err(_) => println!("Invalid or expired token"),
/// }
/// ```
pub fn verify_token(token: &str) -> Result<Claims, Box<dyn Error + Send + Sync>> {
    let config = Config::get();

    let keys = keys_for(config.jwt_secret.as_ref());
    let data = decode::<Claims>(token, &keys.decoding, validation())?;

    Ok(data.claims)
}

/// Generates a unique token ID (the standard `jti` claim) so that two tokens
/// minted within the same second are never byte-identical.
fn new_jti() -> String {
    hex::encode(rand::random::<[u8; 12]>())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::utility::test_support::ensure_config;

    #[test]
    fn access_token_roundtrips_through_verification() {
        ensure_config();
        let token = generate_access_token("user123", "john_doe").unwrap();
        let claims = verify_token(&token).unwrap();
        assert_eq!(claims.sub, "user123");
        assert_eq!(claims.username, "john_doe");
        assert_eq!(claims.token_type, "access");
    }

    #[test]
    fn refresh_token_carries_the_refresh_type() {
        ensure_config();
        let claims = verify_token(&generate_refresh_token("u1", "jane").unwrap()).unwrap();
        assert_eq!(claims.token_type, "refresh");
    }

    #[test]
    fn tokens_minted_in_the_same_second_are_unique() {
        ensure_config();

        let a = generate_access_token("user123", "john_doe").unwrap();
        let b = generate_access_token("user123", "john_doe").unwrap();
        assert_ne!(a, b);
    }

    #[test]
    fn expired_token_is_rejected() {
        ensure_config();

        let secret = Config::get().jwt_secret.clone();
        let claims = Claims {
            sub: "user123".into(),
            username: "john_doe".into(),
            exp: Utc::now().timestamp() - 3600,
            iat: Utc::now().timestamp() - 7200,
            token_type: "access".into(),
            jti: new_jti(),
        };

        let token = encode(
            &Header::default(),
            &claims,
            &EncodingKey::from_secret(secret.as_ref()).unwrap(),
        )
        .unwrap();
        assert!(verify_token(&token).is_err());
    }

    #[test]
    fn token_signed_with_a_foreign_secret_is_rejected() {
        ensure_config();

        let claims = Claims {
            sub: "attacker".into(),
            username: "attacker".into(),
            exp: Utc::now().timestamp() + 3600,
            iat: Utc::now().timestamp(),
            token_type: "access".into(),
            jti: new_jti(),
        };

        let forged = encode(
            &Header::default(),
            &claims,
            &EncodingKey::from_secret(b"attacker-secret".as_ref()).unwrap(),
        )
        .unwrap();
        assert!(verify_token(&forged).is_err());
    }
}
