use std::os::unix::net::UnixListener;

use super::super::test_support::{Fixture, OLD, assert_is_temporary, name};
use super::*;

async fn gather_in(fixture: &Fixture, starting: BTreeSet<SessionName>) -> Present {
    let directories = fixture.directories();
    assert_is_temporary(directories.state());
    let asked = ask_session_hosts(&directories).await;
    gather(&directories, asked, starting)
}

#[tokio::test]
async fn what_is_in_use_is_found_without_a_trace() {
    let fixture = Fixture::new();
    fixture.session("dead", OLD);
    fixture.session("live", OLD);
    fixture.file("state/lifelines/live-without-a-board", "", OLD);
    fixture.symlink("state/lifelines/linked", "outside", OLD);
    fixture.file("run/claimed.lock", "", OLD);
    let _held = [
        fixture.hold_lifeline("live"),
        fixture.hold_lifeline("live-without-a-board"),
    ];
    let directories = fixture.directories();
    let _claim = directories.runtime().unwrap().claim(&name("claimed"));
    let _listener = UnixListener::bind(fixture.root().join("run/answering.sock")).unwrap();
    let before = fixture.tree();

    let present = gather_in(&fixture, [name("started")].into()).await;

    assert_eq!(
        present.live,
        ["live", "live-without-a-board"].map(str::to_owned).into()
    );
    assert_eq!(present.unprobed.keys().collect::<Vec<_>>(), ["linked"]);
    assert_eq!(
        present.session_hosts,
        SessionHosts::There([name("answering"), name("claimed")].into())
    );
    assert_eq!(present.starting, [name("started")].into());
    assert_eq!(fixture.tree(), before);
}

#[test]
fn the_second_look_adds_the_names_claimed_since_and_forgets_none() {
    let fixture = Fixture::new();
    fixture.file("run/claimed.lock", "", OLD);
    let directories = fixture.directories();
    let _claim = directories.runtime().unwrap().claim(&name("claimed"));

    let asked = SessionHosts::There([name("answered")].into());
    let present = gather(&directories, asked, BTreeSet::new());

    assert_eq!(
        present.session_hosts,
        SessionHosts::There([name("answered"), name("claimed")].into())
    );

    let asked = SessionHosts::CannotTell("made up".to_owned());
    let present = gather(&directories, asked.clone(), BTreeSet::new());
    assert_eq!(present.session_hosts, asked);
}

#[tokio::test]
async fn a_runtime_directory_that_cannot_be_read_leaves_the_session_hosts_untold() {
    let fixture = Fixture::new();
    fixture.file("run-file", "", OLD);
    let directories = fixture.directories_at("state", Some("run-file"));

    let asked = ask_session_hosts(&directories).await;

    assert!(matches!(asked, SessionHosts::CannotTell(_)));
}

#[tokio::test]
async fn directories_that_do_not_exist_hold_nothing_and_are_not_created() {
    let fixture = Fixture::new();
    let directories = fixture.directories_at("no-state", Some("no-run"));
    let before = fixture.tree();

    let asked = ask_session_hosts(&directories).await;
    let present = gather(&directories, asked, BTreeSet::new());

    assert!(present.live.is_empty() && present.unprobed.is_empty());
    assert_eq!(present.session_hosts, SessionHosts::There(BTreeSet::new()));
    assert_eq!(fixture.tree(), before);
}
