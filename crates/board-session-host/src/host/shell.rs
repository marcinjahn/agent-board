//! What a session host does for a shell alone: it keeps the shell's record, ends the shell as a
//! closing terminal does, and ends one that has long been unused.

use std::future;
use std::path::PathBuf;
use std::pin::Pin;
use std::process::ExitStatus;
use std::time::Duration;

use board_core::procfs;
use rustix::process::{Pid, Signal};
use tokio::time::{Instant, Sleep};

use super::exit;
use super::master::Master;
use super::record_keeper::RecordKeeper;
use super::viewers::ViewerId;
use crate::end::EndTimings;
use crate::end::program::Program;
use crate::protocol::{SessionKind, ViewerKind};
use crate::shell_record::HowEnded;

/// How long a shell may be unused in one stretch before it is ended. Time in which the machine is
/// suspended does not count.
const IDLE_LIMIT: Duration = Duration::from_hours(12);
/// How often it is looked at whether a shell is in use.
const LOOK_INTERVAL: Duration = Duration::from_mins(1);

/// How long a shell is given.
#[derive(Debug, Clone, Copy)]
pub(super) struct ShellLimits {
    /// Without use, until it is ended.
    pub(super) idle: Duration,
    /// Between two looks at whether it is in use.
    pub(super) look_interval: Duration,
    /// From being asked to end until SIGKILL.
    pub(super) grace: Duration,
}

impl Default for ShellLimits {
    fn default() -> Self {
        Self {
            idle: IDLE_LIMIT,
            look_interval: LOOK_INTERVAL,
            grace: EndTimings::default().grace,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Stage {
    /// Next, it is looked at whether the shell is in use.
    Running,
    /// Next, the shell is killed.
    AskedToEnd,
    Killed,
    Exited,
}

pub(super) struct Shell {
    /// Also the id of the shell's process group and kernel session, which its trampoline made.
    pid: u32,
    limits: ShellLimits,
    record: RecordKeeper,
    last_use: Instant,
    stage: Stage,
    /// When the next thing the stage calls for is due.
    timer: Pin<Box<Sleep>>,
    /// Whether the session host has set out to end the shell.
    ended_by_host: bool,
    /// The exit code of a session host that was told to end.
    told_to_end: Option<u8>,
}

impl Shell {
    /// Shell `pid`, a child of this process that has just started.
    pub(super) fn started(pid: u32, record_path: PathBuf, limits: ShellLimits) -> Self {
        Self {
            pid,
            limits,
            record: RecordKeeper::start(record_path),
            last_use: Instant::now(),
            stage: Stage::Running,
            timer: Box::pin(tokio::time::sleep(limits.look_interval)),
            ended_by_host: false,
            told_to_end: None,
        }
    }

    /// Waits until [`on_due`](Self::on_due) has something to do.
    pub(super) async fn due(&mut self) {
        match self.stage {
            Stage::Running | Stage::AskedToEnd => self.timer.as_mut().await,
            Stage::Killed | Stage::Exited => future::pending().await,
        }
    }

    /// Looks at whether the shell is in use, or kills it when it was asked to end and has not.
    pub(super) fn on_due(&mut self, viewer_attached: bool, master: &Master) {
        match self.stage {
            Stage::Running => {
                if viewer_attached
                    || self.runs_foreground_job(master)
                    || runs_other_processes(self.pid)
                {
                    self.last_use = Instant::now();
                } else if self.last_use.elapsed() >= self.limits.idle && self.ask_to_end() {
                    self.record.ended(HowEnded::IdleLimit);
                    return;
                }
                self.wait_for(self.limits.look_interval);
            }
            Stage::AskedToEnd => {
                if let Some(program) = self.program() {
                    let _ = program.signal(Signal::KILL);
                }
                self.stage = Stage::Killed;
            }
            Stage::Killed | Stage::Exited => {}
        }
    }

    pub(super) fn attached(&mut self, id: ViewerId, pid: Option<u32>, kind: ViewerKind) {
        self.last_use = Instant::now();
        self.record.attached(id, pid, kind);
    }

    pub(super) fn left(&mut self, id: ViewerId) {
        self.last_use = Instant::now();
        self.record.left(id);
    }

    /// The session host was told to end, with exit code `code`: the shell goes first. `false` when
    /// there is no shell to wait for.
    pub(super) fn host_told_to_end(&mut self, code: u8) -> bool {
        self.told_to_end.get_or_insert(code);
        self.ended_by_host = true;
        self.record.ended(HowEnded::HostToldToEnd);
        match self.stage {
            Stage::Running => self.ask_to_end(),
            Stage::AskedToEnd | Stage::Killed => true,
            Stage::Exited => false,
        }
    }

    /// The exit code of the session host, if it was told to end.
    pub(super) fn told_to_end(&self) -> Option<u8> {
        self.told_to_end
    }

    /// Whether the session host has set out to end the shell, also once the shell has exited.
    pub(super) fn is_ended_by_host(&self) -> bool {
        self.ended_by_host
    }

    pub(super) fn exited(&mut self, status: ExitStatus) {
        self.stage = Stage::Exited;
        self.record.ended(exit::how_ended(status));
    }

    /// Asks the shell to end, and has it killed after the grace time. `false` when it cannot be
    /// asked.
    fn ask_to_end(&mut self) -> bool {
        let asked = self
            .program()
            .is_some_and(|program| program.ask_to_end(SessionKind::Shell).unwrap_or(false));
        if asked {
            self.ended_by_host = true;
            self.stage = Stage::AskedToEnd;
            self.wait_for(self.limits.grace);
        }
        asked
    }

    fn program(&self) -> Option<Program> {
        Program::of_session_host(self.pid, std::process::id())
            .ok()
            .flatten()
    }

    fn wait_for(&mut self, wait: Duration) {
        self.timer.as_mut().reset(Instant::now() + wait);
    }

    /// Whether the shell has given its terminal to a job. When that cannot be told, it counts as
    /// so.
    fn runs_foreground_job(&self, master: &Master) -> bool {
        master
            .foreground_group()
            .map_or(true, |group| Some(group) != self.process_group())
    }

    fn process_group(&self) -> Option<Pid> {
        Pid::from_raw(i32::try_from(self.pid).ok()?)
    }
}

/// Whether any other process belongs to the kernel session of shell `pid`: a job that runs in the
/// background, is stopped or was disowned. When that cannot be told, it counts as so.
fn runs_other_processes(pid: u32) -> bool {
    procfs::processes().map_or(true, |processes| {
        processes
            .into_iter()
            .any(|process| process != pid && procfs::session(process) == Some(pid))
    })
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::os::fd::OwnedFd;
    use std::path::Path;
    use std::process::Stdio;
    use std::sync::Arc;

    use rustix::fs::{Mode, OFlags};
    use tokio::process::Command;
    use tokio::sync::{mpsc, oneshot};

    use super::*;
    use crate::Size;
    use crate::host::connection::{Opening, Request, Served};
    use crate::host::master;
    use crate::host::session::{Ending, Finished, Identity, Parts, Session, Signals};
    use crate::host::viewer_queue::ViewerQueue;
    use crate::protocol::SessionLocation;
    use crate::pty::Pty;
    use crate::shell_record::{self, AttachedRole, ShellRecord};
    use crate::test_support::{Fixture, name};

    const SIZE: Size = Size { cols: 80, rows: 24 };
    const PATIENCE: Duration = Duration::from_secs(10);
    const POLL: Duration = Duration::from_millis(10);
    const LIMITS: ShellLimits = ShellLimits {
        idle: Duration::from_millis(300),
        look_interval: Duration::from_millis(20),
        grace: Duration::from_millis(300),
    };
    /// Long enough for an unused shell to have been ended.
    const WELL_PAST_THE_LIMIT: Duration = Duration::from_millis(900);
    const NAME: &str = "shell";
    /// Waits for a line without another process, once it has said that it is ready.
    const WAITS: &str = "echo ready >\"$1/ready\"; read -r line";

    /// A program on a pseudo-terminal of its own, the leader of its kernel session as a shell is.
    /// It is killed when the session that is given it is dropped.
    struct Hosted {
        session: Session<'static>,
        requests: mpsc::Sender<Request>,
        fixture: Fixture,
        reports: tempfile::TempDir,
    }

    /// Runs `script` as a session of `kind`, once it has written `$1/ready`.
    async fn host(kind: SessionKind, script: &str) -> Hosted {
        let fixture = Fixture::new();
        let reports = tempfile::tempdir().unwrap();
        let pty = Pty::open(SIZE).unwrap();
        let slave = rustix::fs::open(
            pty.slave_path(),
            OFlags::RDWR | OFlags::NOCTTY | OFlags::CLOEXEC,
            Mode::empty(),
        )
        .unwrap();
        let stream = |slave: &OwnedFd| Stdio::from(slave.try_clone().unwrap());
        let child = Command::new("setsid")
            .args(["--ctty", "sh", "-c", script, "sh"])
            .arg(reports.path())
            .stdin(stream(&slave))
            .stdout(stream(&slave))
            .stderr(stream(&slave))
            .kill_on_drop(true)
            .spawn()
            .unwrap();
        drop(slave);
        wait_for_file(&reports.path().join("ready")).await;

        let master = Arc::new(Master::new(pty.into_master()).unwrap());
        let (requests, requests_queue) = mpsc::channel(8);
        let session = Session::new(Parts {
            identity: Identity {
                name: name(NAME),
                kind,
                location: SessionLocation::Host,
                directory: PathBuf::from("/"),
                program_pid: child.id().unwrap(),
                session_host_pids: vec![std::process::id()],
                takes_deliveries: false,
            },
            launching: None,
            input: master::spawn_input_writer(Arc::clone(&master)),
            master,
            requests: requests_queue,
            child,
            signals: Signals::install().unwrap(),
            recorder: None,
            size: SIZE,
            shell_limits: LIMITS,
            record_path: fixture.dir.record_path(&name(NAME)),
        });
        Hosted {
            session,
            requests,
            fixture,
            reports,
        }
    }

    async fn wait_for_file(path: &Path) -> String {
        tokio::time::timeout(PATIENCE, async {
            loop {
                match fs::read_to_string(path) {
                    Ok(content) if content.ends_with('\n') => return content,
                    _ => tokio::time::sleep(POLL).await,
                }
            }
        })
        .await
        .unwrap()
    }

    /// What `other` gives, while the session runs on.
    async fn while_running<T>(
        session: &mut (impl Future<Output = Finished> + Unpin),
        other: impl Future<Output = T>,
    ) -> T {
        tokio::select! {
            finished = session => panic!("the session ended: {:?}", finished.ending),
            value = other => value,
        }
    }

    async fn end_of(session: impl Future<Output = Finished>) -> Ending {
        tokio::time::timeout(PATIENCE, session)
            .await
            .expect("the session ends")
            .ending
    }

    /// Attaches a desktop viewer that process 4711 connected.
    async fn attach(requests: &mpsc::Sender<Request>) -> ViewerId {
        let (reply, id) = oneshot::channel();
        let opening = Opening {
            role: Served::DesktopViewer,
            peer_pid: Some(4711),
            queue: ViewerQueue::new(),
            writer: tokio::spawn(async {}),
            reply,
        };
        requests.send(Request::Open(opening)).await.unwrap();
        id.await.unwrap()
    }

    fn record(fixture: &Fixture) -> ShellRecord {
        shell_record::read(&fixture.dir, &name(NAME))
            .unwrap()
            .expect("a record")
    }

    fn how_ended(fixture: &Fixture) -> HowEnded {
        record(fixture).end.expect("an end").how
    }

    /// A process that a stand-in left running, killed when this is dropped.
    struct Job(Pid);

    impl Job {
        async fn reported_in(path: &Path) -> Self {
            let pid = wait_for_file(path).await.trim().parse().unwrap();
            Self(Pid::from_raw(pid).unwrap())
        }

        fn signal(&self, signal: Signal) {
            rustix::process::kill_process(self.0, signal).unwrap();
        }
    }

    impl Drop for Job {
        fn drop(&mut self) {
            let _ = rustix::process::kill_process(self.0, Signal::KILL);
        }
    }

    #[tokio::test]
    async fn an_unused_shell_is_ended_after_the_limit_and_its_record_says_so() {
        let Hosted {
            session, fixture, ..
        } = host(SessionKind::Shell, WAITS).await;
        let started = Instant::now();

        let ending = end_of(session.run()).await;

        assert!(matches!(ending, Ending::Exited(129)), "{ending:?}");
        assert!(started.elapsed() + POLL >= LIMITS.idle);
        assert_eq!(how_ended(&fixture), HowEnded::IdleLimit);
        assert_eq!(record(&fixture).attachments, []);
    }

    #[tokio::test]
    async fn a_shell_is_in_use_while_a_viewer_is_attached_and_gets_the_whole_limit_afterwards() {
        let Hosted {
            session,
            requests,
            fixture,
            ..
        } = host(SessionKind::Shell, WAITS).await;
        let mut session = Box::pin(session.run());

        let id = while_running(&mut session, attach(&requests)).await;
        while_running(&mut session, tokio::time::sleep(WELL_PAST_THE_LIMIT)).await;
        let attached = record(&fixture).attachments;
        let left = Instant::now();
        requests.send(Request::Closed { id }).await.unwrap();
        end_of(session).await;

        assert!(left.elapsed() >= LIMITS.idle);
        assert_eq!(attached.len(), 1);
        assert_eq!(attached[0].pid, Some(4711));
        assert_eq!(attached[0].role, AttachedRole::DesktopViewer);
        assert_eq!(attached[0].left, None);
        assert!(record(&fixture).attachments[0].left.is_some());
        assert_eq!(how_ended(&fixture), HowEnded::IdleLimit);
    }

    #[tokio::test]
    async fn a_shell_is_in_use_while_a_job_runs_in_the_foreground() {
        let script = "set -m; echo ready >\"$1/ready\"; \
                      sh -c 'echo $$ >\"$1/job\"; exec sleep 60' sh \"$1\"; read -r line";
        let Hosted {
            session,
            fixture,
            reports,
            ..
        } = host(SessionKind::Shell, script).await;
        let mut session = Box::pin(session.run());
        let job = while_running(&mut session, Job::reported_in(&reports.path().join("job"))).await;

        while_running(&mut session, tokio::time::sleep(WELL_PAST_THE_LIMIT)).await;
        job.signal(Signal::KILL);
        end_of(session).await;

        assert_eq!(how_ended(&fixture), HowEnded::IdleLimit);
    }

    #[tokio::test]
    async fn a_background_and_a_stopped_job_spare_an_unused_shell_until_they_are_gone() {
        let script = "set -m; sleep 60 & echo $! >\"$1/background\"; \
                      sleep 60 & echo $! >\"$1/stopped\"; \
                      echo ready >\"$1/ready\"; read -r line";
        let Hosted {
            session,
            fixture,
            reports,
            ..
        } = host(SessionKind::Shell, script).await;
        let background = Job::reported_in(&reports.path().join("background")).await;
        let stopped = Job::reported_in(&reports.path().join("stopped")).await;
        stopped.signal(Signal::STOP);
        let mut session = Box::pin(session.run());

        while_running(&mut session, tokio::time::sleep(WELL_PAST_THE_LIMIT)).await;
        background.signal(Signal::KILL);
        while_running(&mut session, tokio::time::sleep(WELL_PAST_THE_LIMIT)).await;
        stopped.signal(Signal::KILL);
        end_of(session).await;

        assert_eq!(how_ended(&fixture), HowEnded::IdleLimit);
    }

    #[tokio::test]
    async fn a_claude_session_has_no_idle_limit_and_no_record() {
        let Hosted {
            session, fixture, ..
        } = host(SessionKind::Claude, WAITS).await;
        let mut session = Box::pin(session.run());

        while_running(&mut session, tokio::time::sleep(WELL_PAST_THE_LIMIT)).await;

        assert_eq!(shell_record::read(&fixture.dir, &name(NAME)).unwrap(), None);
    }

    #[tokio::test]
    async fn an_unused_shell_that_ignores_the_hang_up_is_killed_after_the_grace_time() {
        let script = format!("trap '' HUP; {WAITS}");
        let Hosted {
            session, fixture, ..
        } = host(SessionKind::Shell, &script).await;
        let started = Instant::now();

        let ending = end_of(session.run()).await;

        assert!(matches!(ending, Ending::Exited(137)), "{ending:?}");
        assert!(started.elapsed() + POLL >= LIMITS.idle + LIMITS.grace);
        assert_eq!(how_ended(&fixture), HowEnded::IdleLimit);
    }

    #[tokio::test]
    async fn an_unused_shell_that_is_stopped_is_ended_by_the_hang_up() {
        let script = "echo ready >\"$1/ready\"; kill -STOP $$; read -r line";
        let Hosted { session, .. } = host(SessionKind::Shell, script).await;

        let ending = end_of(session.run()).await;

        assert!(matches!(ending, Ending::Exited(129)), "{ending:?}");
    }

    #[tokio::test]
    async fn a_shell_runs_on_when_its_record_cannot_be_written() {
        let Hosted {
            session,
            requests,
            fixture,
            ..
        } = host(SessionKind::Shell, WAITS).await;
        let path = fixture.dir.record_path(&name(NAME));
        fs::remove_file(&path).unwrap();
        fs::create_dir(&path).unwrap();
        let mut session = Box::pin(session.run());

        let id = while_running(&mut session, attach(&requests)).await;
        requests.send(Request::Closed { id }).await.unwrap();
        let ending = end_of(session).await;

        assert!(matches!(ending, Ending::Exited(129)), "{ending:?}");
    }
}
