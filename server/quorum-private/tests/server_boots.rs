//! Integration test: `quorum-private` server boots

use quorum_core::utility::config_schema::default_config_fields;
use quorum_core::utility::secrets::save_encrypted_config;
use serde_json::{Value, json};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::time::Duration;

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
async fn the_real_private_binary_boots_and_serves() {
    let dir = tempfile::tempdir().unwrap();
    let original_cwd = std::env::current_dir().unwrap();

    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    drop(listener);

    let mut fields = default_config_fields();
    fields.server_port = port;
    fields.surreal_data_path = dir.path().join("data/db").to_string_lossy().into_owned();

    std::env::set_current_dir(dir.path()).unwrap();
    save_encrypted_config(&fields, "correct horse battery staple").unwrap();

    let mut child = Command::new(env!("CARGO_BIN_EXE_quorum-private"))
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let stdin = child.stdin.take().expect("server stdin should be piped");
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

    let echoed: Value = reqwest::Client::new()
        .post(format!("{}/echo", server.base))
        .json(&json!({"message": "hello private"}))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(echoed["echoed"], "hello private");
}
