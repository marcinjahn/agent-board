//! Sessions whose program runs without a lifeline, which are not started a second time.

use board_session_host::protocol::{self, Hello, Role};
use tokio::net::UnixListener;

use super::*;

/// The program every stand-in of [`serve_listings`] runs.
const PROGRAM: u32 = 4242;
/// Well under the two seconds a session host has to answer.
const AT_ONCE: Duration = Duration::from_secs(1);

impl Bench {
    /// A bench whose session `SID`, linked to the program `program_pid`, can be started again as
    /// long as nothing is served.
    async fn resumable(program_pid: u32) -> Self {
        let bench = Self::new();
        bench.write_conversation(SID);
        bench.link_to(program_pid, "host");
        bench.read_titles_until_resumable(SID).await
    }

    fn link_to(&self, program_pid: u32, location: &str) {
        let mut link = self.link(EARLIER_NAME, location);
        link["programPid"] = json!(program_pid);
        self.write_linked(SID, &link);
    }

    /// Serves the session host `name`, which reports the processes `pids` of itself and the id of a
    /// resumed start as `tells` says.
    fn serve_named(&self, name: &SessionName, pids: Vec<u32>, tells: Tells) -> Listed {
        let answered = Arc::new(AtomicUsize::new(0));
        let serving = serve_listings(
            &self.desk.sockets(),
            name,
            pids,
            self.told(tells),
            Arc::clone(&answered),
        );
        Listed { serving, answered }
    }

    /// Has a resumed start fail whose launcher runs on.
    async fn fail_with_a_running_launcher(&self, tells: Tells) -> Listed {
        let launcher = self.serve_named(&self.desk.name(), Vec::new(), tells);
        let started = self.resume(SID, &json!({})).await;
        assert_eq!(started.status, StatusCode::OK, "{}", started.text());
        assert_eq!(self.failure().await, failed("it did not register"));
        launcher
    }

    async fn controls_once(&self, what: &str, is_so: impl Fn(&Value) -> bool) {
        for _ in 0..500 {
            if is_so(&self.controls().await[SID]) {
                return;
            }
            tokio::time::sleep(POLL).await;
        }
        panic!("not {what}: {}", self.controls().await[SID]);
    }

    async fn assert_controls_say(&self, why: &str) {
        let controls = &self.controls().await[SID];
        assert_eq!(controls["resumable"], false, "{controls}");
        assert_eq!(controls["whyNotResumable"], why, "{controls}");
    }

    /// Neither the route nor the session controls let the session be started, before `host` has
    /// told what it runs and after.
    async fn assert_running(&self, host: &Listed) {
        let starts = self.starts().len();
        let answered = host.answered.load(Ordering::SeqCst);
        self.assert_controls_say("running").await;

        let reply = self.resume(SID, &json!({})).await;

        assert_refused(&reply, "running", "this session is running");
        assert_eq!(self.starts().len(), starts);
        assert!(host.answered.load(Ordering::SeqCst) > answered);
        self.assert_controls_say("running").await;
    }

    async fn assert_starts_again(&self) {
        let starts = self.starts().len();
        let reply = self.resume(SID, &json!({})).await;
        assert_eq!(reply.status, StatusCode::OK, "{}", reply.text());
        assert_eq!(self.starts().len(), starts + 1);
    }
}

#[tokio::test]
async fn a_session_whose_linked_program_runs_without_a_lifeline_is_running() {
    let bench = Bench::resumable(PROGRAM).await;
    let host = bench.serve_named(&earlier_name(), vec![4240, 1], Tells::Nothing);

    bench.assert_running(&host).await;
    assert_eq!(bench.session().await["live"], false);

    bench.end_host_named(&earlier_name(), host).await;

    assert_eq!(bench.controls().await[SID]["resumable"], true);
    let next = bench.serve_identified_host();
    bench.assert_starts_again().await;
    next.serving.abort();
}

#[tokio::test]
async fn a_session_whose_failed_start_has_a_launcher_that_runs_is_running() {
    let bench = Bench::resumable(PROGRAM).await;
    let launcher = bench.fail_with_a_running_launcher(Tells::ItsOwn).await;

    bench.assert_running(&launcher).await;

    bench.end_host(launcher).await;

    assert_eq!(bench.controls().await[SID]["resumable"], true);
    let next = bench.serve_identified_host();
    bench.assert_starts_again().await;
    next.serving.abort();
}

#[tokio::test]
async fn another_program_under_the_name_of_the_link_does_not_keep_the_session_from_starting() {
    let bench = Bench::resumable(PROGRAM + 1).await;
    let other = bench.serve_named(&earlier_name(), vec![4240, 1], Tells::Nothing);

    bench
        .controls_once("resumable", |controls| controls["resumable"] == true)
        .await;
    let next = bench.serve_identified_host();
    bench.assert_starts_again().await;

    for host in [other, next] {
        host.serving.abort();
    }
}

#[tokio::test]
async fn another_program_under_the_name_of_a_failed_start_does_not_keep_the_session_from_starting()
{
    for tells in [Tells::Another, Tells::Nothing] {
        let bench = Bench::resumable(PROGRAM).await;
        let other = bench.fail_with_a_running_launcher(tells).await;

        bench
            .controls_once("resumable", |controls| controls["resumable"] == true)
            .await;
        bench.assert_starts_again().await;

        other.serving.abort();
    }
}

/// It shakes hands and then holds its answer for as long as the test runs.
fn serve_silent(bench: &Bench, name: &SessionName, asked: Arc<AtomicUsize>) -> JoinHandle<()> {
    let directory = bench.desk.sockets();
    directory.ensure().expect("a control-socket directory");
    let listener = UnixListener::bind(directory.socket_path(name)).expect("a control socket");
    tokio::spawn(async move {
        let mut held = Vec::new();
        while let Ok((mut stream, _)) = listener.accept().await {
            let hello = Hello::new(Role::SessionHost);
            if protocol::accept(&mut stream, &hello).await.is_ok() {
                held.push(stream);
                asked.fetch_add(1, Ordering::SeqCst);
            }
        }
    })
}

#[tokio::test]
async fn a_session_host_that_never_answers_is_running_and_the_session_controls_do_not_wait() {
    let bench = Bench::resumable(PROGRAM).await;
    let asked = Arc::<AtomicUsize>::default();
    let silent = serve_silent(&bench, &earlier_name(), Arc::clone(&asked));

    for _ in 0..500 {
        tokio::time::timeout(AT_ONCE, bench.assert_controls_say("running"))
            .await
            .expect("the session controls answer while the session host holds its answer");
        if asked.load(Ordering::SeqCst) > 0 {
            break;
        }
        tokio::time::sleep(POLL).await;
    }
    assert_eq!(asked.load(Ordering::SeqCst), 1, "asked once at a time");
    tokio::time::timeout(AT_ONCE, bench.assert_controls_say("running"))
        .await
        .expect("the session controls answer while they have asked");

    let reply = bench.resume(SID, &json!({})).await;

    assert_refused(&reply, "running", "this session is running");
    bench.assert_nothing_started("a silent session host");
    bench.assert_controls_say("running").await;
    silent.abort();
}

#[tokio::test]
async fn a_session_with_a_running_program_and_no_record_is_running_and_not_without_a_record() {
    let without_record = "the board has no record of where it ran";

    let bench = Bench::resumable(PROGRAM).await;
    bench.link_to(PROGRAM, "elsewhere");
    let host = bench.serve_named(&earlier_name(), vec![4240, 1], Tells::Nothing);
    bench.assert_running(&host).await;
    bench.end_host_named(&earlier_name(), host).await;
    bench.assert_controls_say("no_record").await;
    let reply = bench.resume(SID, &json!({})).await;
    assert_refused(&reply, "no_record", without_record);

    let bench = Bench::resumable(PROGRAM).await;
    let launcher = bench.fail_with_a_running_launcher(Tells::ItsOwn).await;
    bench.write_linked(SID, &Value::Null);
    bench.assert_running(&launcher).await;
    bench.end_host(launcher).await;
    bench.assert_controls_say("no_record").await;
    let reply = bench.resume(SID, &json!({})).await;
    assert_refused(&reply, "no_record", without_record);
}
