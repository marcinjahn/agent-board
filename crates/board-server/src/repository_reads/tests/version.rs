//! Which `git` is read with.

use std::fs;

use super::super::{ReadFailure, ReadSettings, RepositoryReads};
use super::fixture::Fixture;

/// Writes down what it is asked, says `output` to `version` and leaves the rest to the real `git`.
fn reads_with_version(fixture: &Fixture, output: &str) -> RepositoryReads {
    fixture.write("version", output);
    let script = concat!(
        "printf '%s\\n' \"$*\" >> \"${0%/*}/calls\"\n",
        "case \"$*\" in *' -C / version') exec cat \"${0%/*}/version\" ;; esac\n",
        "exec git \"$@\"",
    );
    RepositoryReads::open(ReadSettings {
        program: fixture.script("stand-in-git", script).into(),
        ..fixture.settings()
    })
}

#[tokio::test]
async fn a_git_before_2_45_or_of_no_known_version_is_asked_for_nothing_else() {
    for output in [
        "git version 2.44.9\n",
        "git version 2.5.0\n",
        "git version 1.99.0\n",
        "git version 2\n",
        "git version x.y\n",
        "git version \n",
        "nonsense 2.45.0\n",
        "",
    ] {
        let fixture = Fixture::new();
        let reads = reads_with_version(&fixture, output);
        let repository = fixture.path("repository");

        let commits = reads.commits(&repository).await.map(drop);
        let workspace = reads
            .workspace(&repository, &fixture.path("workspace"))
            .await
            .map(drop);

        assert_eq!(commits, Err(ReadFailure::GitTooOld), "{output:?}");
        assert_eq!(workspace, Err(ReadFailure::GitTooOld), "{output:?}");
        let calls = fs::read_to_string(fixture.path("calls")).expect("calls");
        assert_eq!(calls.lines().count(), 2, "{calls}");
        assert!(
            calls.lines().all(|call| call.ends_with(" -C / version")),
            "{calls}"
        );
    }
}

#[tokio::test]
async fn a_git_from_2_45_is_read_with_however_its_build_names_itself() {
    for output in [
        "git version 2.45.0\n",
        "git version 2.46.2 (Apple Git-154)\n",
        "git version 2.47.1.windows.2\n",
        "git version 2.48.0.rc1\n",
        "git version 2.100.0\n",
        "git version 3.0.0\n",
    ] {
        let fixture = Fixture::new();
        let reads = reads_with_version(&fixture, output);

        let commits = reads.commits(&fixture.path("repository")).await.map(drop);

        assert_eq!(commits, Ok(()), "{output:?}");
    }
}
