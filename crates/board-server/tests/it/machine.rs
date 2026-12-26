//! `GET /api/machine`, with made-up files in place of the system's.

#![allow(clippy::expect_used, reason = "a helper that fails fails its test")]

use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use axum::http::StatusCode;
use board_server::MachineSettings;
use serde_json::{Value, json};
use tempfile::TempDir;
use tokio::task::JoinHandle;

use crate::common::Harness;

/// Long enough that a value which lasts from one sample to the next is not missed.
const SAMPLE_INTERVAL: Duration = Duration::from_millis(500);
const PATIENCE: Duration = Duration::from_secs(10);
const POLL: Duration = Duration::from_millis(10);
const NOW: &str = "2030-01-01T04:00:00Z";
const NOW_WRITTEN: &str = "2030-01-01T04:00:00.000Z";

/// A board that reads made-up files, which a test writes.
struct Machine {
    files: TempDir,
    board: Harness,
    background: JoinHandle<()>,
}

impl Machine {
    /// A board over the files that `write` made before it started.
    fn start(write: impl FnOnce(&Files)) -> Self {
        let files = tempfile::tempdir().expect("a directory for the files");
        write(&Files(files.path().to_owned()));
        let board = Harness::with_machine_files(MachineSettings {
            sample_interval: SAMPLE_INTERVAL,
            stat_file: files.path().join("stat"),
            meminfo_file: files.path().join("meminfo"),
            clock: Arc::new(|| NOW.parse().expect("a timestamp")),
            ..MachineSettings::default()
        });
        let background = board.app.spawn_background().expect("background tasks");
        Self {
            files,
            board,
            background,
        }
    }

    fn files(&self) -> Files {
        Files(self.files.path().to_owned())
    }

    async fn answer(&self) -> Value {
        let reply = self.board.get("/api/machine").await;
        assert_eq!(reply.status, StatusCode::OK);
        reply.json()
    }

    /// Asks until the answer is as `holds` says.
    async fn until(&self, holds: impl Fn(&Value) -> bool, what: &str) -> Value {
        let waiting = async {
            loop {
                let answer = self.answer().await;
                if holds(&answer) {
                    return answer;
                }
                tokio::time::sleep(POLL).await;
            }
        };
        let answer = tokio::time::timeout(PATIENCE, waiting).await;
        assert!(answer.is_ok(), "waited in vain for {what}");
        answer.expect("an answer")
    }

    async fn stop(self) {
        self.board.app.shutdown().cancel();
        tokio::time::timeout(PATIENCE, self.background)
            .await
            .expect("the background tasks end")
            .expect("no background task panics");
    }
}

struct Files(PathBuf);

impl Files {
    fn write(&self, name: &str, text: &str) {
        // Renamed into place, so that no sample reads half a file.
        let part = self.0.join(format!("{name}.part"));
        fs::write(&part, text).expect("a made-up file");
        fs::rename(part, self.0.join(name)).expect("the file in place");
    }

    fn stat(&self, busy: u64, idle: u64) {
        self.write("stat", &format!("cpu  {busy} 0 0 {idle} 0 0 0 0 0 0\n"));
    }

    fn meminfo(&self, available_kib: u64) {
        let text = format!("MemTotal: 16000 kB\nMemAvailable: {available_kib} kB\n");
        self.write("meminfo", &text);
    }
}

#[tokio::test]
async fn it_is_measuring_and_then_tells_the_values_of_the_files() {
    let machine = Machine::start(|files| {
        files.stat(100, 300);
        files.meminfo(6000);
    });

    assert_eq!(
        machine.answer().await,
        json!({
            "cpu": {"state": "measuring", "history": []},
            "memory": {"state": "measuring", "history": []},
        })
    );
    machine
        .until(|answer| answer["memory"]["state"] == "ok", "a first sample")
        .await;

    // The memory goes first: a sample that sees the new CPU times then sees the new memory too.
    machine.files().meminfo(4000);
    machine.files().stat(200, 600);
    let answer = machine
        .until(|answer| answer["cpu"]["state"] == "ok", "the CPU use")
        .await;

    // Compared whole, so that no other field, such as one of the sessions, goes unnoticed.
    assert_eq!(
        answer,
        json!({
            "cpu": {
                "state": "ok",
                "percent": 25.0,
                "history": [{"at": NOW_WRITTEN, "percent": 25.0}],
            },
            "memory": {
                "state": "ok",
                "usedBytes": 12_288_000,
                "totalBytes": 16_384_000,
                "history": [{"at": NOW_WRITTEN, "usedBytes": 12_288_000}],
            },
        })
    );
    machine.stop().await;
}

#[tokio::test]
async fn without_the_files_neither_meter_is_available() {
    let machine = Machine::start(|_| {});

    let answer = machine
        .until(
            |answer| answer["cpu"]["state"] == "not_available",
            "a sample",
        )
        .await;

    assert_eq!(
        answer,
        json!({
            "cpu": {"state": "not_available", "history": []},
            "memory": {"state": "not_available", "history": []},
        })
    );
    machine.stop().await;
}

#[tokio::test]
async fn a_missing_file_makes_its_own_meter_alone_not_available() {
    let without_stat = Machine::start(|files| files.meminfo(6000));
    let answer = without_stat
        .until(
            |answer| answer["cpu"]["state"] == "not_available",
            "a sample without the CPU times",
        )
        .await;
    assert_eq!(answer["memory"]["state"], "ok");
    without_stat.stop().await;

    let without_meminfo = Machine::start(|files| files.stat(100, 300));
    let answer = without_meminfo
        .until(
            |answer| answer["memory"]["state"] == "not_available",
            "a sample without the memory",
        )
        .await;
    assert_eq!(answer["cpu"]["state"], "measuring");
    without_meminfo.stop().await;
}
