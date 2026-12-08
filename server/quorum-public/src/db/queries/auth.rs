//! Authentication related database queries
//!
//! This file contains functions for Creating an account (signup), login, token management and deleting a user account.

use crate::db::queries::tokens;
use crate::models::user::User;
use crate::utility::auth_common::check_email_address;
use axum::http::StatusCode;
use quorum_core::db::init::DB;
use std::error::Error;

/// Creates a new user account in the database
///
/// # Arguments
///* `db` - A reference to the database connection
/// * `username` - The desired username for the new account
/// * `email` - An optional email address for the new account
/// * `password_hash` - The hashed password for the new account
///
/// # Returns
/// * `Ok(User)` - The newly created user object if the operation was successful
/// * `Err(Box<dyn Error>)` - An error if the operation failed, such as if the username is already taken or if there was a database error
///
/// # Errors
/// * "Failed to create user" - If the database query did not return a user object, indicating that the user creation failed
///
/// # Example
/// ```no_run
/// use quorum_core::db::init::DB;
/// use quorum_public::db::queries::auth;
/// async fn example_signup(db: &DB) {
///     let username = "new_user";
///     let email = Some("123@example.com");
///     let password = "hashed_password".to_string();
///     match auth::signup_user(db, username, email, password, None).await {
///         Ok(user) => println!("User created: {:?}", user),
///         Err(e) => eprintln!("Error creating user: {}", e),
///     }
/// }
/// ```
pub async fn signup_user(
    db: &DB,
    username: &str,
    email: Option<&str>,
    password: String,
    email_backup_codes: Option<Vec<String>>,
) -> Result<User, Box<dyn Error + Send + Sync>> {
    if password.len() < 12 || password.len() > 35 {
        return Err("Invalid password length".into());
    }

    if let Some(email) = email
        && !check_email_address(email)
    {
        return Err("Invalid email address".into());
    }

    let password_hash = crate::utility::auth_common::hash(password)
        .await
        .map_err(|e| format!("Failed to hash password: {}", e))?;

    let mut response = db
        .query(
            "CREATE users SET
            username = $username,
            email = $email,
            password_hash = $password_hash,
            email_backup_codes = $email_backup_codes,
            is_banned = false,
            is_deleted = false",
        )
        .bind(("username", username.to_string()))
        .bind(("email", email.map(|e| e.to_string())))
        .bind(("password_hash", password_hash))
        .bind(("email_backup_codes", email_backup_codes))
        .await?;

    let user: Vec<User> = response.take(0)?;
    user.into_iter()
        .next()
        .ok_or("Failed to create user".into())
}

/// Deletes a user from the database by their ID
///
/// # Arguments
/// * `db` - A reference to the database connection
/// * `user_id` - The ID of the user to delete
///
/// # Returns
/// * `Ok(())` - If the user was successfully deleted
/// * `Err(Box<dyn Error>)` - An error if the operation failed, such as if there was a database error
///
/// # Errors
/// * "Failed to delete user" - If the database query did not execute successfully, indicating that the user could not be deleted
///
/// # Example
/// ```no_run
/// use quorum_core::db::init::DB;
/// use quorum_public::db::queries::auth;
/// async fn example_delete_user(db: &DB) {
///     let user_id = "user_id_to_delete";
///     match auth::delete_user_by_id(db, user_id).await {
///         Ok(()) => println!("User deleted successfully"),
///         Err(e) => eprintln!("Error deleting user: {}", e),
///     }
/// }
/// ```
pub async fn delete_user_by_id(db: &DB, user_id: &str) -> Result<(), Box<dyn Error + Send + Sync>> {
    let id = user_id.trim();
    let id = id.strip_prefix("users:").unwrap_or(id);

    if id.is_empty() {
        return Err("Invalid user ID".into());
    }

    tokens::delete_all_user_tokens(db, id).await?;

    let query = format!("DELETE FROM users:{} RETURN BEFORE", id);
    let mut response = db.query(&query).await?;
    let deleted: Vec<serde_json::Value> = response.take(0)?;

    if deleted.is_empty() {
        return Err(format!("No user found with ID '{}'", id).into());
    }

    Ok(())
}

/// Get's user's data to allow them to be verified
///
/// # Arguments
/// * `db` - A reference to the database connection
/// * `username` - The username of the user to retrieve
/// * `password` - The password of the user to retrieve
///
/// # Returns
/// * `Ok(User)` - The user object if the operation was successful
/// * `Err(Box<dyn Error>)` - An error if the operation failed, such
///
/// # Example
/// ```no_run
/// use quorum_core::db::init::DB;
/// use quorum_public::db::queries::auth;
/// async fn example_verify_credentials(db: &DB) {
///     let username_or_email = "existing_user";
///     let password = "user_password".to_string();
///     match auth::verify_user_credentials(db, username_or_email, password).await {
///         Ok(user) => println!("User retrieved: {:?}", user),
///         Err((status, message)) => eprintln!("Error retrieving user ({}): {}", status, message),
///     }
/// }
/// ```
pub async fn verify_user_credentials(
    db: &DB,
    username_or_email: &str,
    password: String,
) -> Result<User, (StatusCode, String)> {
    let mut response = db
        .query(
            "SELECT id, username, email, password_hash, created_at, is_banned, is_deleted
             FROM users WHERE (username = $value OR email = $value) AND is_banned = false AND is_deleted = false LIMIT 1",
        )
        .bind(("value", username_or_email.to_string()))
        .await
        .map_err(|_| (StatusCode::INTERNAL_SERVER_ERROR, "Database error".to_string()))?;

    let user: Option<User> = response.take::<Option<User>>(0).map_err(|_| {
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            "Database error".to_string(),
        )
    })?;

    match user {
        Some(mut u) => {
            let Some(hash) = u.password_hash.take() else {
                return Err((
                    StatusCode::UNAUTHORIZED,
                    "Invalid username or password".to_string(),
                ));
            };

            if crate::utility::auth_common::verify(password, hash)
                .await
                .unwrap_or(false)
            {
                Ok(u)
            } else {
                Err((
                    StatusCode::UNAUTHORIZED,
                    "Invalid username or password".to_string(),
                ))
            }
        }
        None => Err((
            StatusCode::UNAUTHORIZED,
            "Invalid username or password".to_string(),
        )),
    }
}

/// Reports whether a user account is active (not banned and not deleted).
/// Fails closed: users missing these fields are treated as inactive.
pub async fn is_user_active(db: &DB, user_id: &str) -> Result<bool, Box<dyn Error + Send + Sync>> {
    let id = user_id
        .trim()
        .strip_prefix("users:")
        .unwrap_or(user_id.trim());
    if id.is_empty() {
        return Ok(false);
    }

    let query = format!("SELECT is_banned, is_deleted FROM users:{id}");
    let mut response = db.query(&query).await?;
    let rows: Vec<serde_json::Value> = response.take(0)?;

    Ok(rows.len() == 1
        && !rows[0]["is_banned"].as_bool().unwrap_or(true)
        && !rows[0]["is_deleted"].as_bool().unwrap_or(true))
}

/// Updates a user's profile information in the database
///
/// # Arguments
/// * `db` - A reference to the database connection
/// * `user_id` - The ID of the user whose profile is being updated
/// * `email` - The new email address for the user
/// * `username` - The new username for the user
///
/// # Returns
/// * `Ok(User)` - The updated user object if the operation was successful
/// * `Err((StatusCode, String))` - An error if the operation failed, containing an HTTP status code and an error message
///
/// # Example
/// ```no_run
/// use quorum_core::db::init::DB;
/// use quorum_public::db::queries::auth;
/// async fn example_update_user_profile(db: &DB) {
///     let user_id = "user_id";
///     let new_email = Some("test@example.com".to_string());
///     let new_username = "new_username".to_string();
///     match auth::update_user_profile(db, user_id, new_email, new_username).await {
///         Ok(user) => println!("User profile updated: {:?}", user),
///         Err((status, message)) => eprintln!("Error updating user profile ({}): {}", status, message),
///     }
/// }
/// ```
pub async fn update_user_profile(
    db: &DB,
    user_id: &str,
    email: Option<String>,
    username: String,
) -> Result<User, (StatusCode, String)> {
    let mut response = db
        .query(format!(
            "UPDATE ONLY users:{} SET email = $email, username = $username RETURN AFTER",
            user_id
        ))
        .bind(("email", email))
        .bind(("username", username))
        .await
        .map_err(|_| {
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                "Database error".to_string(),
            )
        })?;

    let user: Option<User> = response.take(0).map_err(|_| {
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to parse user".to_string(),
        )
    })?;

    user.ok_or_else(|| (StatusCode::NOT_FOUND, "User not found".to_string()))
}

/// Promotes a user to admin status in the database
///
/// This function uses `#[allow(dead_code)]` due to rust providing a false positive warning
/// that this is dead code and not used, despite obvious usage in `cli/server.rs` -> called from `cli/mod.rs`
/// # Arguments
/// * `db` - A reference to the database connection
/// * `username` - The username of the user to promote to admin
///
/// # Returns
/// * `Ok(())` - If the user was successfully promoted to admin
/// * `Err(Box<dyn Error>)` - An error if the operation failed, such as if an admin already exists or if there was a database error
///
/// # Example
/// ```no_run
/// use quorum_core::db::init::DB;
/// use quorum_public::db::queries::auth;
/// async fn example_make_admin(db: &DB) {
///     let username = "user_to_promote";
///     match auth::make_admin(db, username).await {
///         Ok(()) => println!("User promoted to admin successfully"),
///         Err(e) => eprintln!("Error promoting user to admin: {}", e),
///     }
/// }
/// ```
#[allow(dead_code)]
pub async fn make_admin(db: &DB, username: &str) -> Result<(), Box<dyn Error + Send + Sync>> {
    // Check bootstrap flag first
    let mut response = db
        .query("SELECT first_admin_bootstrapped FROM server_config LIMIT 1")
        .await?;

    let bootstrapped: Option<bool> = response.take("first_admin_bootstrapped")?;
    if bootstrapped.unwrap_or(false) {
        return Err("An admin already exists. This command is one time only.".into());
    }

    // Promote the user
    db.query("UPDATE users SET is_admin = true WHERE username = $username")
        .bind(("username", username))
        .await?;

    // Lock the bootstrap
    db.query("UPDATE server_config SET first_admin_bootstrapped = true")
        .await?;

    Ok(())
}

/// A lightweight summary of a user account for CLI listings.
pub struct UserSummary {
    pub id: String,
    pub username: String,
    pub email: Option<String>,
    pub created_at: Option<String>,
    pub is_banned: bool,
    pub is_deleted: bool,
}

/// Lists user accounts with lightweight fields (no credentials or secrets),
/// ordered by username.
///
/// # Arguments
/// * `db` - A reference to the database connection
/// * `search` - An optional search term; when given, only users whose ID,
///   username, or email contains it (case-insensitive) are returned.
///
/// # Returns
/// * `Ok(Vec<UserSummary>)` - The matching users.
/// * `Err(Box<dyn Error + Send + Sync>)` - If the database query fails.
///
/// # Example
/// ```no_run
/// use quorum_core::db::init::DB;
/// use quorum_public::db::queries::auth;
///
/// # async fn example(db: &DB) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
/// let users = auth::list_users(db, Some("alice")).await?;
/// # Ok(())
/// # }
/// ```
pub async fn list_users(
    db: &DB,
    search: Option<&str>,
) -> Result<Vec<UserSummary>, Box<dyn Error + Send + Sync>> {
    let mut response = db
        .query(
            "SELECT id, username, email, created_at, is_banned, is_deleted \
             FROM users ORDER BY username",
        )
        .await?;

    let rows: Vec<serde_json::Value> = response.take(0)?;

    let search = search.map(|s| s.to_lowercase());

    Ok(rows
        .into_iter()
        .filter(|row| match &search {
            None => true,
            Some(term) => {
                let id = row["id"].to_string().to_lowercase();
                let username = row["username"].as_str().unwrap_or("").to_lowercase();
                let email = row["email"].as_str().unwrap_or("").to_lowercase();
                id.contains(term) || username.contains(term) || email.contains(term)
            }
        })
        .map(|row| UserSummary {
            id: row["id"]
                .as_str()
                .map(|s| s.to_string())
                .unwrap_or_default(),
            username: row["username"].as_str().unwrap_or_default().to_string(),
            email: row["email"].as_str().map(|s| s.to_string()),
            created_at: row["created_at"].as_str().map(|s| s.to_string()),
            is_banned: row["is_banned"].as_bool().unwrap_or(false),
            is_deleted: row["is_deleted"].as_bool().unwrap_or(false),
        })
        .collect())
}

/// Fetches the complete user record by ID (e.g. `users:0uu7j7h9w6xthsniws2t`).
///
/// Callers are responsible for not displaying sensitive fields
/// (password hash, 2FA secret, backup codes).
///
/// # Arguments
/// * `db` - A reference to the database connection
/// * `user_id` - The full record ID of the user.
///
/// # Returns
/// * `Ok(Some(record))` - The full user record if found.
/// * `Ok(None)` - If the ID is malformed or the user does not exist.
/// * `Err(Box<dyn Error + Send + Sync>)` - If the database query fails.
///
/// # Example
/// ```no_run
/// use quorum_core::db::init::DB;
/// use quorum_public::db::queries::auth;
///
/// # async fn example(db: &DB) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
/// let user = auth::get_user_full(db, "users:0uu7j7h9w6xthsniws2t").await?;
/// # Ok(())
/// # }
/// ```
pub async fn get_user_full(
    db: &DB,
    user_id: &str,
) -> Result<Option<serde_json::Value>, Box<dyn Error + Send + Sync>> {
    if !user_id.starts_with("users:") {
        return Ok(None);
    }

    let query = format!("SELECT * FROM {}", user_id);
    let mut response = db.query(&query).await?;
    let rows: Vec<serde_json::Value> = response.take(0)?;
    Ok(rows.into_iter().next())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::utility::test_support::test_db;

    const PASSWORD: &str = "TestPassword123!";

    fn id_of(user: &User) -> String {
        crate::utility::records::record_id_to_string(&user.id).unwrap()
    }

    #[tokio::test]
    async fn signup_creates_active_user_with_hashed_password() {
        let (db, _dir) = test_db().await;

        let user = signup_user(
            &db,
            "alice",
            Some("alice@example.com"),
            PASSWORD.to_string(),
            None,
        )
        .await
        .unwrap();

        assert_eq!(user.username, "alice");
        assert_eq!(user.email.as_deref(), Some("alice@example.com"));
        assert!(
            user.password_hash
                .as_deref()
                .unwrap_or("")
                .starts_with("$argon2")
        );
        assert!(!user.is_banned && !user.is_deleted);
    }

    #[tokio::test]
    async fn signup_enforces_password_boundaries() {
        let (db, _dir) = test_db().await;

        assert!(
            signup_user(&db, "user11", None, "a".repeat(11), None)
                .await
                .is_err()
        );
        assert!(
            signup_user(&db, "user12", None, "a".repeat(12), None)
                .await
                .is_ok()
        );
        assert!(
            signup_user(&db, "user35", None, "a".repeat(35), None)
                .await
                .is_ok()
        );
        assert!(
            signup_user(&db, "user36", None, "a".repeat(36), None)
                .await
                .is_err()
        );
    }

    #[tokio::test]
    async fn signup_rejects_invalid_email() {
        let (db, _dir) = test_db().await;

        let result = signup_user(
            &db,
            "alice",
            Some("not-an-email"),
            PASSWORD.to_string(),
            None,
        )
        .await;
        assert!(result.is_err());
    }

    #[tokio::test]
    async fn verify_credentials_roundtrip_right_and_wrong_password() {
        let (db, _dir) = test_db().await;
        signup_user(&db, "alice", None, PASSWORD.to_string(), None)
            .await
            .unwrap();

        let user = verify_user_credentials(&db, "alice", PASSWORD.to_string())
            .await
            .unwrap();
        assert_eq!(user.username, "alice");

        let err = verify_user_credentials(&db, "alice", "wrong-password-1".to_string())
            .await
            .unwrap_err();
        assert_eq!(err.0, StatusCode::UNAUTHORIZED);
    }

    #[tokio::test]
    async fn verify_credentials_works_by_email() {
        let (db, _dir) = test_db().await;
        signup_user(
            &db,
            "alice",
            Some("alice@example.com"),
            PASSWORD.to_string(),
            None,
        )
        .await
        .unwrap();

        let user = verify_user_credentials(&db, "alice@example.com", PASSWORD.to_string())
            .await
            .unwrap();
        assert_eq!(user.username, "alice");
    }

    #[tokio::test]
    async fn verify_unknown_user_is_unauthorized() {
        let (db, _dir) = test_db().await;

        let err = verify_user_credentials(&db, "nobody", PASSWORD.to_string())
            .await
            .unwrap_err();
        assert_eq!(err.0, StatusCode::UNAUTHORIZED);
    }

    #[tokio::test]
    async fn deleted_user_is_inactive_and_cannot_verify() {
        let (db, _dir) = test_db().await;
        let user = signup_user(&db, "alice", None, PASSWORD.to_string(), None)
            .await
            .unwrap();
        let id = id_of(&user);

        assert!(is_user_active(&db, &id).await.unwrap());

        delete_user_by_id(&db, &id).await.unwrap();

        assert!(!is_user_active(&db, &id).await.unwrap());
        assert!(
            verify_user_credentials(&db, "alice", PASSWORD.to_string())
                .await
                .is_err()
        );
    }

    #[tokio::test]
    async fn delete_rejects_missing_and_empty_ids() {
        let (db, _dir) = test_db().await;

        assert!(delete_user_by_id(&db, "users:doesnotexist").await.is_err());
        assert!(delete_user_by_id(&db, "").await.is_err());
    }

    #[tokio::test]
    async fn update_profile_changes_fields_and_404s_on_missing_user() {
        let (db, _dir) = test_db().await;
        let user = signup_user(&db, "alice", None, PASSWORD.to_string(), None)
            .await
            .unwrap();
        let id = id_of(&user);

        let updated = update_user_profile(
            &db,
            &id,
            Some("new@example.com".to_string()),
            "alice2".to_string(),
        )
        .await
        .unwrap();
        assert_eq!(updated.username, "alice2");

        let err = update_user_profile(&db, "doesnotexist", None, "x".to_string())
            .await
            .unwrap_err();
        assert_eq!(err.0, StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn make_admin_is_one_shot_only() {
        let (db, _dir) = test_db().await;
        signup_user(&db, "alice", None, PASSWORD.to_string(), None)
            .await
            .unwrap();

        make_admin(&db, "alice").await.unwrap();
        assert!(make_admin(&db, "alice").await.is_err());
    }

    #[tokio::test]
    async fn list_users_returns_all_and_filters() {
        let (db, _dir) = test_db().await;
        signup_user(
            &db,
            "alice",
            Some("alice@example.com"),
            PASSWORD.to_string(),
            None,
        )
        .await
        .unwrap();
        signup_user(&db, "bobby", None, PASSWORD.to_string(), None)
            .await
            .unwrap();

        let all = list_users(&db, None).await.unwrap();
        assert_eq!(all.len(), 2);

        let filtered = list_users(&db, Some("alice")).await.unwrap();
        assert_eq!(filtered.len(), 1);
        assert_eq!(filtered[0].username, "alice");
    }

    #[tokio::test]
    async fn get_user_full_returns_record_for_valid_id_none_for_malformed() {
        let (db, _dir) = test_db().await;
        let user = signup_user(&db, "alice", None, PASSWORD.to_string(), None)
            .await
            .unwrap();
        let id = id_of(&user);

        let full = get_user_full(&db, &format!("users:{id}")).await.unwrap();
        assert!(full.is_some());

        assert!(get_user_full(&db, "no-prefix").await.unwrap().is_none());
    }
}
