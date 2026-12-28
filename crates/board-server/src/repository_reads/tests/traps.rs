//! No program that a repository names runs in a read.
//!
//! Each test sets one trap, makes every call of a read, and then shows with plain `git` that the
//! trap does work.

use std::fs;
use std::path::Path;

use super::super::{ReadSettings, RepositoryReads};
use super::fixture::{Fixture, path};

impl Fixture {
    /// A program that leaves a mark and then runs `text`.
    fn trap(&self, text: &str) -> String {
        let mark = self.path("marks/ran");
        let script = self.script("trap", &format!("echo ran >> '{}'\n{text}", mark.display()));
        script.to_str().expect("text").to_owned()
    }

    fn configure(&self, name: &str, value: &str) {
        self.git("repository", &["config", name, value]);
    }

    fn has_run(&self) -> bool {
        self.path("marks/ran").exists()
    }

    async fn assert_runs_only_in(&self, control: &[&str]) {
        // What set the trap may have sprung it.
        let _ = fs::remove_file(self.path("marks/ran"));

        self.read_everything().await;
        assert!(!self.has_run(), "the trap ran in a read");

        self.try_git("workspace", control);
        assert!(self.has_run(), "the trap does not work");
    }
}

#[tokio::test]
async fn a_clean_filter_does_not_run() {
    let fixture = Fixture::new();
    fixture.configure("filter.trap.clean", &fixture.trap("cat"));
    fixture.write("workspace/.gitattributes", "* filter=trap\n");

    fixture.assert_runs_only_in(&["diff", "HEAD"]).await;
}

#[tokio::test]
async fn a_smudge_filter_does_not_run() {
    let fixture = Fixture::new();
    fixture.configure("filter.trap.smudge", &fixture.trap("cat"));
    fixture.write("workspace/.gitattributes", "* filter=trap\n");

    fixture
        .assert_runs_only_in(&["checkout", "--", "changed.txt"])
        .await;
}

#[tokio::test]
async fn a_required_process_filter_does_not_run() {
    let fixture = Fixture::new();
    fixture.configure("filter.trap.process", &fixture.trap("exit 1"));
    fixture.configure("filter.trap.required", "true");
    fixture.write("workspace/.gitattributes", "* filter=trap\n");

    fixture.assert_runs_only_in(&["diff", "HEAD"]).await;
}

#[tokio::test]
async fn an_external_diff_does_not_run() {
    let fixture = Fixture::new();
    fixture.configure("diff.external", &fixture.trap(""));

    fixture.assert_runs_only_in(&["diff", "HEAD"]).await;
}

#[tokio::test]
async fn the_command_of_a_diff_driver_does_not_run() {
    let fixture = Fixture::new();
    fixture.configure("diff.trap.command", &fixture.trap(""));
    fixture.write("workspace/.gitattributes", "* diff=trap\n");

    fixture.assert_runs_only_in(&["diff", "HEAD"]).await;
}

#[tokio::test]
async fn a_text_conversion_does_not_run() {
    let fixture = Fixture::new();
    fixture.configure("diff.trap.textconv", &fixture.trap("cat \"$1\""));
    fixture.write("workspace/.gitattributes", "* diff=trap\n");

    fixture.assert_runs_only_in(&["diff", "HEAD"]).await;
}

#[tokio::test]
async fn a_file_system_monitor_does_not_run() {
    let fixture = Fixture::new();
    fixture.configure("core.fsmonitor", &fixture.trap(""));

    fixture.assert_runs_only_in(&["status"]).await;
}

#[tokio::test]
async fn a_hook_of_a_configured_directory_does_not_run() {
    let fixture = Fixture::new();
    fs::create_dir(fixture.path("hooks")).expect("a directory");
    fs::copy(fixture.trap(""), fixture.path("hooks/post-index-change")).expect("a hook");
    let hooks = fixture.path("hooks");
    fixture.configure("core.hooksPath", hooks.to_str().expect("text"));

    fixture.assert_runs_only_in(&["add", "changed.txt"]).await;
}

#[tokio::test]
async fn a_hook_of_the_repository_does_not_run() {
    let fixture = Fixture::new();
    let hooks = fixture.path("repository/.git/hooks");
    fs::create_dir_all(&hooks).expect("a directory");
    fs::copy(fixture.trap(""), hooks.join("post-index-change")).expect("a hook");

    fixture.assert_runs_only_in(&["add", "changed.txt"]).await;
}

/// `git` starts a pager for a terminal only, so the control shows that it would be the trap.
#[tokio::test]
async fn a_pager_does_not_run() {
    let fixture = Fixture::new();
    let trap = fixture.trap("cat");
    fixture.configure("core.pager", &trap);
    for command in ["diff", "show", "log", "config", "remote", "for-each-ref"] {
        fixture.configure(&format!("pager.{command}"), &trap);
    }

    fixture.read_everything().await;

    assert!(!fixture.has_run());
    assert_eq!(
        fixture.git("workspace", &["var", "GIT_PAGER"]).trim_end(),
        trap
    );
}

#[tokio::test]
async fn an_alias_does_not_run() {
    let fixture = Fixture::new();
    let trap = format!("!{}", fixture.trap(""));
    for command in [
        "trap",
        "diff",
        "show",
        "log",
        "ls-files",
        "ls-tree",
        "cat-file",
        "check-attr",
        "merge-base",
        "rev-parse",
        "config",
        "remote",
        "for-each-ref",
        "hash-object",
        "update-index",
        "write-tree",
    ] {
        fixture.configure(&format!("alias.{command}"), &trap);
    }

    fixture.assert_runs_only_in(&["trap"]).await;
}

#[tokio::test]
async fn an_ssh_command_does_not_run() {
    let fixture = Fixture::new();
    fixture.configure("core.sshCommand", &fixture.trap("exit 1"));
    fixture.configure("remote.origin.url", "ssh://example.invalid/repository");

    fixture.assert_runs_only_in(&["ls-remote", "origin"]).await;
}

#[tokio::test]
async fn a_git_proxy_does_not_run() {
    let fixture = Fixture::new();
    fixture.configure("core.gitProxy", &fixture.trap("exit 1"));
    fixture.configure("remote.origin.url", "git://example.invalid/repository");

    fixture.assert_runs_only_in(&["ls-remote", "origin"]).await;
}

#[tokio::test]
async fn a_credential_helper_does_not_run() {
    let fixture = Fixture::new();
    fixture.configure("credential.helper", &fixture.trap(""));
    fixture.configure("remote.origin.url", "https://example.invalid/repository");
    // `credential fill` reads what it is asked for from its input, which an alias can give it.
    fixture.configure(
        "alias.ask",
        "!printf 'protocol=https\\nhost=example.invalid\\n\\n' | git credential fill",
    );

    fixture.assert_runs_only_in(&["ask"]).await;
}

#[tokio::test]
async fn a_program_of_an_included_file_does_not_run() {
    let fixture = Fixture::new();
    let trap = fixture.trap("");
    fixture.write(
        "workspace/included",
        &format!("[diff]\n\texternal = {trap}\n"),
    );
    let included = fixture.path("workspace/included");
    fixture.configure("include.path", included.to_str().expect("text"));

    fixture.assert_runs_only_in(&["diff", "HEAD"]).await;
}

#[tokio::test]
async fn a_program_of_a_conditionally_included_file_does_not_run() {
    let fixture = Fixture::new();
    let trap = fixture.trap("");
    fixture.write(
        "workspace/included",
        &format!("[diff]\n\texternal = {trap}\n"),
    );
    let included = fixture.path("workspace/included");
    fixture.configure("includeIf.gitdir:**.path", included.to_str().expect("text"));

    fixture.assert_runs_only_in(&["diff", "HEAD"]).await;
}

#[tokio::test]
async fn a_program_named_through_a_configured_attributes_file_does_not_run() {
    let fixture = Fixture::new();
    fixture.configure("filter.trap.clean", &fixture.trap("cat"));
    fixture.write("attributes", "* filter=trap\n");
    let attributes = fixture.path("attributes");
    fixture.configure("core.attributesFile", attributes.to_str().expect("text"));

    fixture.assert_runs_only_in(&["diff", "HEAD"]).await;
}

#[tokio::test]
async fn a_program_named_through_the_attributes_of_the_tree_does_not_run() {
    let fixture = Fixture::new();
    let trap = fixture.trap("cat \"$1\"");
    fixture.configure("diff.trap.textconv", &trap);
    // Committed, so that the reads of commits meet them as well.
    fixture.write("repository/.gitattributes", "* diff=trap\n");
    fixture.commit("repository", "attributes");
    fixture.write("workspace/.gitattributes", "* diff=trap\n");

    fixture.assert_runs_only_in(&["show", "main"]).await;
}

#[tokio::test]
async fn a_program_named_through_the_attributes_of_the_repository_does_not_run() {
    let fixture = Fixture::new();
    fixture.configure("filter.trap.clean", &fixture.trap("cat"));
    fs::create_dir_all(fixture.path("repository/.git/info")).expect("a directory");
    fixture.write("repository/.git/info/attributes", "* filter=trap\n");

    fixture.assert_runs_only_in(&["diff", "HEAD"]).await;
}

#[tokio::test]
async fn a_submodule_is_not_entered() {
    let fixture = Fixture::new();
    fixture.git("", &["init", "-q", "inner"]);
    fixture.write("inner/file", "one\n");
    fixture.commit("inner", "inner");
    let inner = fixture.path("inner");
    fixture.git(
        "workspace",
        &[
            "-c",
            "protocol.file.allow=always",
            "submodule",
            "--quiet",
            "add",
            inner.to_str().expect("text"),
            "module",
        ],
    );
    fixture.git("workspace", &["commit", "-q", "-m", "module"]);
    fixture.write("workspace/module/file", "two\n");
    fixture.git("workspace/module", &["commit", "-q", "-a", "-m", "two"]);
    fixture.write("workspace/module/file", "dirty\n");
    fixture.git(
        "workspace/module",
        &["config", "core.fsmonitor", &fixture.trap("")],
    );
    // What `HEAD` holds of the moved files has changed with the commit.
    fixture.write("workspace/changed.txt", "changed again\n");

    let reads = fixture.workspace().await;
    let changes = reads.changes().await.expect("the changes");
    let module = changes
        .iter()
        .find(|change| change.path == path("module"))
        .expect("the submodule");
    assert!(module.is_submodule());
    let patch = reads.patch(&path("module"), None).await.expect("a patch");
    assert!(String::from_utf8_lossy(&patch).contains("+Subproject commit "));
    drop(reads);

    fixture.assert_runs_only_in(&["status"]).await;
}

#[tokio::test]
async fn a_missing_object_is_not_fetched() {
    let fixture = Fixture::new();
    fixture.configure("core.sshCommand", &fixture.trap("exit 1"));
    fixture.configure("remote.origin.url", "ssh://example.invalid/repository");
    fixture.configure("remote.origin.promisor", "true");
    fixture.configure("core.repositoryFormatVersion", "1");
    fixture.configure("extensions.partialClone", "origin");
    let missing = "1".repeat(40);

    let commits = fixture.commits().await;
    let id = super::super::ObjectId::new(&missing).expect("an id");
    assert!(commits.content(&id).await.is_err());
    assert!(commits.changes_of(&id).await.is_err());
    drop(commits);

    fixture
        .assert_runs_only_in(&["cat-file", "blob", &missing])
        .await;
}

/// A `git` that puts the filter in place itself, once the read has seen everything it asks the
/// repository for, and then does what it was asked for.
#[tokio::test]
async fn a_filter_that_appears_right_before_a_comparison_does_not_run() {
    let fixture = Fixture::new();
    let trap = fixture.trap("cat");
    let place = |name: &str| fixture.path(name).display().to_string();
    let program = fixture.script(
        "late-git",
        &format!(
            r#"case " $* " in
*" diff "*)
  printf '[filter "trap"]\n\tclean = %s\n\trequired = true\n' '{trap}' >> '{config}'
  printf '* filter=trap\n' > '{tree}'
  mkdir -p '{info}'
  printf '* filter=trap\n' > '{info}/attributes'
  echo set >> '{set}' ;;
esac
exec git "$@""#,
            config = place("repository/.git/config"),
            tree = place("workspace/.gitattributes"),
            info = place("repository/.git/info"),
            set = place("set"),
        ),
    );
    let reads = RepositoryReads::open(ReadSettings {
        program: program.into(),
        ..fixture.settings()
    });

    let read = reads
        .workspace(&fixture.path("repository"), &fixture.path("workspace"))
        .await
        .expect("the workspace");
    assert!(!Path::new(&place("set")).exists());
    let changes = read.changes().await.expect("the changes");
    let patch = read.patch(&path("changed.txt"), None).await;

    assert!(fixture.path("set").exists());
    assert!(
        changes
            .iter()
            .any(|change| change.path == path("changed.txt"))
    );
    assert_ne!(patch.expect("a patch"), b"");
    assert!(!fixture.has_run());
    fixture.try_git("workspace", &["diff", "HEAD"]);
    assert!(fixture.has_run(), "the trap does not work");
}
