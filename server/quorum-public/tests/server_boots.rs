//! Integration test: `quorum-public` server boots

use std::process::{Child, ChildStdin, Command, Stdio};
use std::time::Duration;

use quorum_core::utility::config_schema::default_config_fields;
use quorum_core::utility::secrets::save_encrypted_config;
use serde_json::{Value, json};

struct ServerGuard {
    child: Child,
    _stdin: ChildStdin,
    base: String,
    _dir: tempfile::TempDir,
}

impl Drop for ServerGuard {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[cfg(debug_assertions)]
#[tokio::test]
async fn the_real_public_binary_boots_and_serves() {
    let dir = tempfile::tempdir().unwrap();
    let original_cwd = std::env::current_dir().unwrap();

    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    drop(listener);

    let mut fields = default_config_fields();
    fields.server_port = port;
    fields.surreal_data_path = dir.path().join("data/db").to_string_lossy().into_owned();
    fields.jwt_secret = "smoke-test-secret-0123456789abcdef".to_string();

    std::env::set_current_dir(dir.path()).unwrap();
    save_encrypted_config(&fields, "correct horse battery staple").unwrap();

    let mut child = Command::new(env!("CARGO_BIN_EXE_quorum-public"))
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let stdin = child.stdin.take().unwrap();
    std::env::set_current_dir(original_cwd).unwrap();

    let server = ServerGuard {
        child,
        _stdin: stdin,
        base: format!("http://127.0.0.1:{port}"),
        _dir: dir,
    };

    let deadline = tokio::time::Instant::now() + Duration::from_secs(30);
    loop {
        assert!(
            tokio::time::Instant::now() < deadline,
            "server never became ready"
        );
        if let Ok(resp) = reqwest::get(format!("{}/health", server.base)).await
            && resp.status().is_success()
        {
            break;
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
    }

    let health: Value = reqwest::get(format!("{}/health", server.base))
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(health["status"], "ok");

    let client = reqwest::Client::new();
    let resp = client
        .post(format!("{}/auth/signup", server.base))
        .json(&json!({"username": "smoketest", "password": "TestPassword123!"}))
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), 201);

    let body: Value = resp.json().await.unwrap();
    let token = body["tokens"]["access_token"]
        .as_str()
        .expect("signup should return an access token");

    let me: Value = client
        .post(format!("{}/auth/me", server.base))
        .bearer_auth(token)
        .json(&json!({
            "username_or_email": "smoketest",
            "password": "TestPassword123!",
            "fields": ["username"]
        }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(me["data"]["username"], "smoketest");
}
