//! The answers about the CPU and memory of the machine and its sessions: with a history and
//! sessions in every state, and before the first sample.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use board_session_host::protocol::SessionLocation;
use jiff::Timestamp;

use super::{answered, check};
use crate::common::Harness;
use crate::machine::{Files, Machine, sockets_in};

/// The CPU use of the machine and the available KiB of each sample; the last goes on.
const SAMPLES: [(u64, u64); 5] = [
    (18, 9_961_472),
    (34, 9_437_184),
    (61, 8_388_608),
    (47, 7_864_320),
    (42, 7_235_174),
];
/// The ticks of all cores between two samples, so that ticks used in them are percent.
const CAPACITY: u64 = 100;
const WORKING_TICKS: u64 = 6;
/// The anonymous memory of each of the two processes of the working session.
const PROCESS_KIB: u64 = 734_003;
const UPTIME_SECONDS: u64 = 1_000_000;

#[tokio::test]
async fn machine() {
    let machine = Machine::start_with(
        |config, files| config.control_sockets = Some(sockets_in(files)),
        |settings| {
            let directory = settings.proc_directory.parent().expect("a parent");
            let files = Files(directory.to_owned());
            settings.runtime_directory = Some(directory.join("run"));
            write_sample(&files, 0);
            // Asked for the time once after each sample, which is when the next one's files go in.
            let taken = AtomicUsize::new(0);
            settings.clock = Arc::new(move || {
                let index = taken.fetch_add(1, Ordering::SeqCst);
                write_sample(&files, index + 1);
                // The time stands still after the last step, so the history stops growing.
                let step = index.min(SAMPLES.len() - 1);
                let seconds = 1_893_470_400 + 5 * i64::try_from(step).expect("a step");
                Timestamp::from_second(seconds).expect("a timestamp")
            });
        },
        write_sessions,
    );
    let mut live = Vec::new();
    for (sid, name, session_host, program, location) in [
        ("sample-new", "new-host", 500, 501, SessionLocation::Cage),
        (
            "sample-working",
            "working-host",
            400,
            401,
            SessionLocation::Host,
        ),
    ] {
        machine.serve_session_host(name, location, session_host, program);
        live.push(machine.live_session(sid, name, program));
    }
    // No session host answers under its name, so nothing of it can be read.
    live.push(machine.live_session("sample-unreadable", "gone-host", 601));

    let sample = machine
        .until(
            |answer| {
                let list = &answer["sessions"]["list"];
                let has_figures = list
                    .as_array()
                    .is_some_and(|list| list.iter().any(|session| session["state"] == "ok"));
                has_figures && answer["cpu"]["history"].as_array().map(Vec::len) == Some(4)
            },
            "a history and the figures of the working session",
        )
        .await;
    machine.stop().await;

    check("machine.ts", "MachineReply", &sample);
}

#[tokio::test]
async fn machine_measuring() {
    let sample = answered(&Harness::new().get("/api/machine").await);

    check("machine-measuring.ts", "MachineReply", &sample);
}

/// The files that the sample with `index` reads.
fn write_sample(files: &Files, index: usize) {
    let (mut busy, mut idle) = (1000, 9000);
    for step in 1..=index {
        let (percent, _) = SAMPLES[step.min(SAMPLES.len() - 1)];
        busy += percent;
        idle += CAPACITY - percent;
    }
    let (_, available) = SAMPLES[index.min(SAMPLES.len() - 1)];
    files.write("stat", &format!("cpu  {busy} 0 0 {idle} 0 0 0 0 0 0\n"));
    files.write(
        "meminfo",
        &format!("MemTotal: 16777216 kB\nMemAvailable: {available} kB\n"),
    );
    let used_ticks = WORKING_TICKS * u64::try_from(index).expect("an index");
    write_process(files, 401, 400, used_ticks, 1000);
}

fn write_sessions(files: &Files) {
    files.write("proc/uptime", &format!("{UPTIME_SECONDS}.00 1.00\n"));
    write_process(files, 400, 1, 0, 1000);
    // Started a moment ago, so that the record of its container is still awaited.
    let just_now = UPTIME_SECONDS * rustix::param::clock_ticks_per_second() - 1;
    write_process(files, 500, 1, 0, just_now);
    write_process(files, 501, 500, 0, just_now);
}

fn write_process(files: &Files, pid: u32, parent: u32, used_ticks: u64, started: u64) {
    files.write(
        &format!("proc/{pid}/stat"),
        &format!(
            "{pid} (stand-in) S {parent} 1 1 0 -1 0 0 0 0 0 {used_ticks} 0 0 0 20 0 1 0 {started} 0 0\n"
        ),
    );
    files.write(
        &format!("proc/{pid}/smaps_rollup"),
        &format!("Pss_Anon: {PROCESS_KIB} kB\n"),
    );
}
