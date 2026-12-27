use std::io::{BufRead, BufReader};
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::Duration;

use doppio_server::test_support::TestServer;
use uuid::Uuid;

fn mode(path: &Path) -> u32 {
    path.metadata().unwrap().permissions().mode() & 0o777
}

#[tokio::test]
async fn a_new_library_and_its_sqlite_files_are_private() {
    let server = TestServer::start().await;
    assert_eq!(mode(&server.dir), 0o700);
    for name in ["doppio.db", "doppio.db-wal", "doppio.db-shm"] {
        assert_eq!(mode(&server.dir.join(name)), 0o600, "{name}");
    }
}

#[tokio::test]
async fn restarting_respects_permissions_set_by_the_operator() {
    use std::fs::{Permissions, set_permissions};

    let mut server = TestServer::start().await;
    let db = server.stop().await;
    set_permissions(&server.dir, Permissions::from_mode(0o750)).unwrap();
    set_permissions(&db, Permissions::from_mode(0o640)).unwrap();
    server.restart().await;
    assert_eq!(mode(&server.dir), 0o750);
    assert_eq!(mode(&db), 0o640);
}

fn free_port() -> u16 {
    std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

fn doppio(dir: &Path, port: u16) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_doppio"));
    command
        .env("DOPPIO_DATA_DIR", dir)
        .env("DOPPIO_LISTEN", format!("127.0.0.1:{port}"))
        .env_remove("DOPPIO_WEB_DIR")
        .env("RUST_LOG", "warn");
    command
}

#[test]
fn the_binary_serves_prints_the_setup_token_answers_health_and_exits_cleanly_on_sigterm() {
    let dir = std::env::temp_dir().join(format!("doppio-proc-{}", Uuid::now_v7()));
    let port = free_port();

    let down = doppio(&dir, port).arg("health").status().unwrap();
    assert_eq!(
        down.code(),
        Some(1),
        "health fails when nothing is listening"
    );

    let mut serve = doppio(&dir, port)
        .arg("serve")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let stdout = serve.stdout.take().unwrap();
    let mut lines = BufReader::new(stdout).lines();
    let mut token_line = None;
    for line in lines.by_ref() {
        let line = line.unwrap();
        if line.contains("setup token") {
            token_line = Some(line);
            break;
        }
    }
    assert!(
        token_line
            .expect("the setup token is logged")
            .contains("dps_")
    );

    let up = doppio(&dir, port)
        .arg("health")
        .env("http_proxy", "http://127.0.0.1:1")
        .status()
        .unwrap();
    assert_eq!(
        up.code(),
        Some(0),
        "health succeeds against a running server"
    );

    use std::io::Write;
    let mut stalled = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
    stalled
        .write_all(b"POST /api/v1/session HTTP/1.1\r\nHost: x\r\nContent-Type: application/json\r\nContent-Length: 500\r\n\r\n{")
        .unwrap();
    std::thread::sleep(Duration::from_millis(200));

    let signal = Command::new("kill")
        .args(["-TERM", &serve.id().to_string()])
        .status()
        .unwrap();
    assert!(signal.success());
    let deadline = std::time::Instant::now() + Duration::from_secs(8);
    let status = loop {
        if let Some(status) = serve.try_wait().unwrap() {
            break status;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "docker kills a server that takes ten seconds to stop"
        );
        std::thread::sleep(Duration::from_millis(50));
    };
    assert!(
        status.success(),
        "a graceful shutdown exits 0, got {status}"
    );
    assert!(
        !dir.join("doppio.db-wal").exists(),
        "after a clean stop the one database file is the whole library"
    );
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn a_bad_environment_value_stops_the_binary_with_a_message() {
    let dir = std::env::temp_dir().join("doppio-unused");
    let output = doppio(&dir, 1)
        .env("DOPPIO_LISTEN", "nonsense")
        .arg("serve")
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&output.stderr).contains("DOPPIO_LISTEN"));
}

#[test]
fn the_server_does_not_start_when_it_cannot_store_backups() {
    let dir = std::env::temp_dir().join(format!("doppio-proc-{}", Uuid::now_v7()));
    std::fs::create_dir_all(&dir).unwrap();
    let taken = dir.join("a-file");
    std::fs::write(&taken, "").unwrap();
    let serve = doppio(&dir, free_port())
        .arg("serve")
        .env("DOPPIO_BACKUP_DIR", &taken)
        .output()
        .unwrap();
    assert_eq!(serve.status.code(), Some(1));
    let said = String::from_utf8_lossy(&serve.stderr);
    assert!(said.contains("store backups in"), "{said}");
    assert!(
        !dir.join("doppio.db").exists(),
        "it noticed before it made a library"
    );
    std::fs::remove_dir_all(&dir).unwrap();
}
