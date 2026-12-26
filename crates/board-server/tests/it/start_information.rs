//! What the page asks before and after it starts a session: the directories to pick from and the
//! session a name has become.

#![allow(clippy::expect_used, reason = "a helper that fails fails its test")]

use std::ffi::OsStr;
use std::fs::{self, File};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::{Path, PathBuf};

use crate::common::{self, Harness};
use axum::http::StatusCode;
use board_core::config::StartSettings;
use board_session_host::socket_dir::{SessionName, SocketDirectory};
use serde_json::{Value, json};
use tempfile::TempDir;

/// A board that knows `home` as the home directory, and a control-socket directory.
struct Bench {
    board: Harness,
    home: TempDir,
    sockets: TempDir,
    lifelines: Vec<File>,
}

impl Bench {
    fn new() -> Self {
        let home = tempfile::tempdir().expect("a home directory");
        let sockets = tempfile::tempdir().expect("a control-socket directory");
        let board = Harness::with_config(|config| {
            config.start = StartSettings::defaults(Some(home.path()));
            config.control_sockets = Some(sockets.path().to_owned());
        });
        Self {
            board,
            home,
            sockets,
            lifelines: Vec::new(),
        }
    }

    fn home(&self) -> PathBuf {
        fs::canonicalize(self.home.path()).expect("a canonical home directory")
    }

    async fn directories(&self, path: Option<&Path>) -> common::Reply {
        let query = path.map_or_else(String::new, |path| {
            let path = path.to_str().expect("a UTF-8 path");
            let query = form_urlencoded::Serializer::new(String::new())
                .append_pair("path", path)
                .finish();
            format!("?{query}")
        });
        self.board.get(&format!("/api/directories{query}")).await
    }

    /// A board linked to the session host `name`, which runs while the bench is kept when
    /// `running`.
    fn linked(&mut self, sid: &str, seq: i64, name: &str, cwd: &str, running: bool) {
        self.board.write_board(
            sid,
            &json!({
                "version": 1,
                "seq": seq,
                "session": {},
                "link": {"name": name, "programPid": 42, "location": "cage", "cwd": cwd},
                "items": {},
                "deliveries": {},
            }),
        );
        if running {
            let lifelines = self.board.path("lifelines");
            fs::create_dir_all(&lifelines).expect("lifelines directory");
            let lifeline = File::create(lifelines.join(sid)).expect("lifeline");
            lifeline.try_lock().expect("nothing else locks it");
            self.lifelines.push(lifeline);
        }
    }

    fn socket_file(&self, name: &str) {
        let name: SessionName = name.parse().expect("a session name");
        let path = SocketDirectory::new(self.sockets.path().to_owned()).socket_path(&name);
        File::create(path).expect("a socket file");
    }

    async fn session(&self, name: &str) -> common::Reply {
        self.board.get(&format!("/api/start/{name}")).await
    }
}

fn names(reply: &common::Reply) -> Vec<String> {
    reply.json()["directories"]
        .as_array()
        .expect("a list of directories")
        .iter()
        .map(|name| name.as_str().expect("a name").to_owned())
        .collect()
}

#[tokio::test]
async fn no_path_lists_the_home_directory() {
    let bench = Bench::new();
    fs::create_dir(bench.home().join("code")).expect("a directory");

    let reply = bench.directories(None).await;

    assert_eq!(reply.status, StatusCode::OK, "{}", reply.text());
    assert_eq!(
        reply.json(),
        json!({
            "path": bench.home(),
            "parent": bench.home().parent(),
            "directories": ["code"],
        })
    );
}

#[tokio::test]
async fn directories_are_listed_by_name_without_files_and_hidden_ones() {
    let bench = Bench::new();
    let home = bench.home();
    for name in ["zeta", "Alpha", "beta", ".hidden"] {
        fs::create_dir(home.join(name)).expect("a directory");
    }
    File::create(home.join("file")).expect("a file");
    fs::create_dir(home.join("beta").join("inner")).expect("a nested directory");

    let reply = bench.directories(Some(&home)).await;

    assert_eq!(names(&reply), ["Alpha", "beta", "zeta"]);
}

#[tokio::test]
async fn a_link_to_a_directory_is_listed_and_a_broken_one_is_not() {
    let bench = Bench::new();
    let home = bench.home();
    fs::create_dir(home.join("real")).expect("a directory");
    symlink(home.join("real"), home.join("link")).expect("a link");
    symlink(home.join("gone"), home.join("broken")).expect("a broken link");
    File::create(home.join("file")).expect("a file");
    symlink(home.join("file"), home.join("to-file")).expect("a link to a file");

    let reply = bench.directories(Some(&home)).await;

    assert_eq!(names(&reply), ["link", "real"]);
}

#[tokio::test]
async fn a_name_that_is_not_utf_8_is_left_out() {
    let bench = Bench::new();
    let home = bench.home();
    fs::create_dir(home.join("fine")).expect("a directory");
    fs::create_dir(home.join(OsStr::from_bytes(b"caf\xe9"))).expect("a directory");

    let reply = bench.directories(Some(&home)).await;

    assert_eq!(names(&reply), ["fine"]);
}

#[tokio::test]
async fn the_path_is_made_canonical_and_has_a_parent() {
    let bench = Bench::new();
    let home = bench.home();
    fs::create_dir_all(home.join("a").join("b")).expect("directories");
    symlink(home.join("a"), home.join("via")).expect("a link");

    let reply = bench
        .directories(Some(&home.join("via").join("b").join("..")))
        .await;

    assert_eq!(reply.status, StatusCode::OK, "{}", reply.text());
    assert_eq!(reply.json()["path"], json!(home.join("a")));
    assert_eq!(reply.json()["parent"], json!(home));
}

#[tokio::test]
async fn the_root_has_no_parent() {
    let bench = Bench::new();

    let reply = bench.directories(Some(Path::new("/"))).await;

    assert_eq!(reply.status, StatusCode::OK, "{}", reply.text());
    assert_eq!(reply.json()["path"], json!("/"));
    assert_eq!(reply.json()["parent"], Value::Null);
}

#[tokio::test]
async fn a_tilde_stands_for_the_home_directory() {
    let bench = Bench::new();
    fs::create_dir_all(bench.home().join("code").join("app")).expect("directories");

    let home = bench.directories(Some(Path::new("~"))).await;
    let below = bench.directories(Some(Path::new("~/code"))).await;

    assert_eq!(home.json()["path"], json!(bench.home()));
    assert_eq!(below.json()["path"], json!(bench.home().join("code")));
    assert_eq!(names(&below), ["app"]);
}

#[tokio::test]
async fn a_path_that_is_not_absolute_is_refused() {
    let bench = Bench::new();

    for path in ["code", "./code", "~other"] {
        let reply = bench.directories(Some(Path::new(path))).await;

        assert_eq!(reply.status, StatusCode::BAD_REQUEST, "{path:?}");
        assert_eq!(reply.error(), "give the directory as an absolute path");
    }
}

#[tokio::test]
async fn without_a_home_directory_no_path_is_refused() {
    let board = Harness::new();

    let reply = board.get("/api/directories").await;
    let tilde = board.get("/api/directories?path=~").await;

    for reply in [reply, tilde] {
        assert_eq!(reply.status, StatusCode::BAD_REQUEST);
        assert_eq!(reply.error(), "give the directory as an absolute path");
    }
}

#[tokio::test]
async fn a_missing_directory_and_a_file_are_not_found() {
    let bench = Bench::new();
    let home = bench.home();
    File::create(home.join("file")).expect("a file");

    for path in [home.join("missing"), home.join("file"), home.join("file/x")] {
        let reply = bench.directories(Some(&path)).await;

        assert_eq!(reply.status, StatusCode::NOT_FOUND, "{path:?}");
        assert_eq!(
            reply.error(),
            format!("there is no directory at {}", path.display())
        );
    }
}

#[tokio::test]
async fn a_directory_that_cannot_be_read_is_forbidden() {
    let bench = Bench::new();
    let locked = bench.home().join("locked");
    fs::create_dir(&locked).expect("a directory");
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o000)).expect("permissions");
    // A user that may read it anyway, root, cannot show this.
    let denied = fs::read_dir(&locked).is_err();

    let reply = bench.directories(Some(&locked)).await;
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o755)).expect("permissions");

    if denied {
        assert_eq!(reply.status, StatusCode::FORBIDDEN, "{}", reply.text());
        assert!(
            reply
                .error()
                .starts_with(&format!("cannot read {}: ", locked.display())),
            "{}",
            reply.error()
        );
    }
}

#[tokio::test]
async fn a_name_nobody_uses_has_no_session_and_is_not_running() {
    let bench = Bench::new();

    let reply = bench.session("app").await;

    assert_eq!(reply.status, StatusCode::OK, "{}", reply.text());
    assert_eq!(
        reply.json(),
        json!({"sid": null, "directory": null, "running": false})
    );
}

#[tokio::test]
async fn a_name_that_is_invalid_is_refused() {
    let bench = Bench::new();

    for (name, message) in [
        ("", "a session name cannot be empty"),
        (
            "a%20b",
            "a session name may only hold letters, digits, '.', '_' and '-'",
        ),
        (".hidden", "a session name cannot start with '.' or '-'"),
        (
            &"x".repeat(65),
            "a session name may be at most 64 bytes long",
        ),
    ] {
        let reply = bench.session(name).await;

        assert_eq!(reply.status, StatusCode::BAD_REQUEST, "{name:?}");
        assert_eq!(reply.error(), message);
    }
}

#[tokio::test]
async fn the_live_session_linked_to_the_name_is_found_with_its_directory() {
    let mut bench = Bench::new();
    bench.linked("sid-1", 1, "app", "/work/app", true);
    bench.linked("other", 2, "other", "/work/other", true);
    bench.socket_file("app");

    let reply = bench.session("app").await;

    assert_eq!(
        reply.json(),
        json!({"sid": "sid-1", "directory": "/work/app", "running": true})
    );
}

#[tokio::test]
async fn of_several_live_sessions_the_one_written_last_is_found() {
    let mut bench = Bench::new();
    bench.linked("older", 5, "app", "/work/old", true);
    bench.linked("newer", 9, "app", "/work/new", true);
    bench.linked("newest-but-ended", 12, "app", "/work/ended", false);

    let reply = bench.session("app").await;

    assert_eq!(reply.json()["sid"], json!("newer"));
    assert_eq!(reply.json()["directory"], json!("/work/new"));
}

#[tokio::test]
async fn a_session_that_does_not_run_is_not_found_and_a_socket_alone_is_running() {
    let mut bench = Bench::new();
    bench.linked("ended", 1, "app", "/work/app", false);
    bench.socket_file("app");

    let reply = bench.session("app").await;

    assert_eq!(
        reply.json(),
        json!({"sid": null, "directory": null, "running": true})
    );
}

#[tokio::test]
async fn a_board_that_cannot_be_read_does_not_hide_the_others() {
    let mut bench = Bench::new();
    bench.board.write_board_text("broken", "not json");
    bench.linked("sid-1", 1, "app", "/work/app", true);

    let reply = bench.session("app").await;

    assert_eq!(reply.json()["sid"], json!("sid-1"));
}

#[tokio::test]
async fn a_server_without_a_control_socket_directory_has_no_running_session() {
    let board = Harness::new();

    let reply = board.get("/api/start/app").await;

    assert_eq!(reply.status, StatusCode::OK, "{}", reply.text());
    assert_eq!(reply.json()["running"], json!(false));
}
