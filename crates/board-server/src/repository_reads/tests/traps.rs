//! No program that a repository names runs in a read.
//!
//! Each test sets one trap, makes every call of a read, and then shows with plain `git` that the
//! trap does work.
//!
//! Some traps keep an address under `.invalid`, because their controls need a remote address. That
//! name can never resolve, so no control reaches a network.
//!
//! The configuration keys by which a repository can make `git` 2.56.1 start a program, from its
//! manual. A read asks the repository itself with `rev-parse`, `config`, `remote` and
//! `for-each-ref`; its other calls have a git directory with a configuration of its own.
//!
//! Held by a test:
//!
//! - `filter.<driver>.clean`: [`a_clean_filter_does_not_run`]
//! - `filter.<driver>.smudge`: [`a_smudge_filter_does_not_run`]
//! - `filter.<driver>.process`: [`a_required_process_filter_does_not_run`]
//! - `diff.external`: [`an_external_diff_does_not_run`]
//! - `diff.<driver>.command`: [`the_command_of_a_diff_driver_does_not_run`]
//! - `diff.<driver>.textconv`: [`a_text_conversion_does_not_run`]
//! - `core.fsmonitor`: [`a_file_system_monitor_does_not_run`], and in a submodule
//!   [`a_submodule_is_not_entered`]
//! - `core.hooksPath`: [`a_hook_of_a_configured_directory_does_not_run`]
//! - `hook.<name>.command` with `hook.<name>.event`:
//!   [`a_hook_named_in_the_configuration_does_not_run`]
//! - `core.pager`, `pager.<cmd>`: [`a_pager_does_not_run`]
//! - `alias.*`: [`an_alias_does_not_run`]
//! - `core.sshCommand`: [`an_ssh_command_does_not_run`]
//! - `core.gitProxy`: [`a_git_proxy_does_not_run`]
//! - `credential.helper`, `credential.<url>.helper`: [`a_credential_helper_does_not_run`]
//! - `include.path`: [`a_program_of_an_included_file_does_not_run`]
//! - `includeIf.<condition>.path`: [`a_program_of_a_conditionally_included_file_does_not_run`]
//! - `core.attributesFile`, which leads to a driver:
//!   [`a_program_named_through_a_configured_attributes_file_does_not_run`]
//! - `extensions.partialClone`, `remote.<name>.promisor`, by which a missing object is fetched:
//!   [`a_missing_object_is_not_fetched`]
//!
//! Not reached by any call of a read:
//!
//! - `remote.<name>.url` (as `ext::`), `.vcs`, `.uploadpack`, `url.<base>.insteadOf`,
//!   `protocol.allow`, `protocol.<name>.allow`, `core.askPass`: for a connection only. `remote`
//!   lists names, `for-each-ref` reads local refs, and nothing is fetched (see above).
//! - `remote.<name>.receivepack`, `url.<base>.pushInsteadOf`, `core.alternateRefsCommand`,
//!   `receive.procReceiveRefs`, `uploadpack.packObjectsHook`, `fetch.bundleURI`: for a fetch or a
//!   push, or the other side of one.
//! - `gpg.program`, `gpg.<format>.program`, `gpg.ssh.defaultKeyCommand`, and `log.showSignature`,
//!   which asks for them: `log` and `show` get `--no-show-signature`, their formats ask for no
//!   signature, and nothing is signed or merged.
//! - `merge.<driver>.driver`: no call merges contents. `merge-base` finds a commit, and `show`
//!   compares a merge with its first parent.
//! - `core.editor`, `sequence.editor`, `interactive.diffFilter`: no call edits or asks.
//! - `diff.tool`, `diff.guitool`, `difftool.<tool>.cmd` and `.path`, `merge.tool`,
//!   `merge.guitool`, `mergetool.<tool>.cmd` and `.path`, `guitool.<name>.cmd`: no tool is run.
//! - `help.browser`, `web.browser`, `browser.<tool>.cmd` and `.path`, `man.viewer`,
//!   `man.<tool>.cmd` and `.path`, `instaweb.*`: `help` and `instaweb` are not run.
//! - `help.autoCorrect`: for a mistyped command only.
//! - `gc.recentObjectsHook`, `maintenance.auto`: no call starts `gc` or `maintenance`.
//! - `submodule.<name>.update` with `!`: `submodule update` is not run.
//! - `imap.tunnel`, `sendemail.*`: no mail is sent.
//! - `trailer.<key-alias>.cmd` and `.command`: no call adds a trailer or formats one.
//! - `tar.<format>.command`: `archive` is not run.
//! - `gitcvs.dbDriver`: `cvsserver` is not run.
//! - `init.templateDir`, from which hooks are copied: `init` and `clone` are not run.
//! - `trace2.*Target`, which names no program: not read from a repository.

use std::fs;
use std::path::Path;

use board_core::task_changes::BranchName;

use super::super::{ReadSettings, RepositoryReads};
use super::fixture::{Fixture, path};

impl Fixture {
    /// A [`Fixture::new`] with a remote, a repository next to it, that has the branch `phase`, so
    /// that a read also looks up the refs of a remote.
    fn with_remote() -> Self {
        let fixture = Self::new();
        fixture.git("", &["init", "-q", "--bare", "remote.git"]);
        let remote = fixture.path("remote.git");
        let remote = remote.to_str().expect("text");
        fixture.git("repository", &["remote", "add", "origin", remote]);
        fixture.git(
            "repository",
            &["push", "-q", "origin", "main", "main:phase"],
        );
        fixture
    }

    /// Makes every call of a read, among them one that finds a commit of the remote.
    async fn read_with_remote(&self) {
        let found = self.read_everything().await;
        assert!(found.is_some(), "the remote's branch was not found");
    }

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

    /// Whether `git` runs a hook that its configuration names, which it does from 2.54.
    fn git_runs_configured_hooks(&self) -> bool {
        let output = self.git("", &["version"]);
        let version = output.split_whitespace().nth(2).expect("a version");
        let mut numbers = version
            .split('.')
            .map(|number| number.parse::<u32>().expect("a number"));
        (numbers.next(), numbers.next()) >= (Some(2), Some(54))
    }

    async fn assert_does_not_run_in_a_read(&self) {
        // What set the trap may have sprung it.
        let _ = fs::remove_file(self.path("marks/ran"));

        self.read_with_remote().await;
        assert!(!self.has_run(), "the trap ran in a read");
    }

    async fn assert_runs_only_in(&self, control: &[&str]) {
        self.assert_does_not_run_in_a_read().await;

        self.try_git("workspace", control);
        assert!(self.has_run(), "the trap does not work");
    }
}

#[tokio::test]
async fn a_clean_filter_does_not_run() {
    let fixture = Fixture::with_remote();
    fixture.configure("filter.trap.clean", &fixture.trap("cat"));
    fixture.write("workspace/.gitattributes", "* filter=trap\n");

    fixture.assert_runs_only_in(&["diff", "HEAD"]).await;
}

#[tokio::test]
async fn a_smudge_filter_does_not_run() {
    let fixture = Fixture::with_remote();
    fixture.configure("filter.trap.smudge", &fixture.trap("cat"));
    fixture.write("workspace/.gitattributes", "* filter=trap\n");

    fixture
        .assert_runs_only_in(&["checkout", "--", "changed.txt"])
        .await;
}

#[tokio::test]
async fn a_required_process_filter_does_not_run() {
    let fixture = Fixture::with_remote();
    fixture.configure("filter.trap.process", &fixture.trap("exit 1"));
    fixture.configure("filter.trap.required", "true");
    fixture.write("workspace/.gitattributes", "* filter=trap\n");

    fixture.assert_runs_only_in(&["diff", "HEAD"]).await;
}

#[tokio::test]
async fn an_external_diff_does_not_run() {
    let fixture = Fixture::with_remote();
    fixture.configure("diff.external", &fixture.trap(""));

    fixture.assert_runs_only_in(&["diff", "HEAD"]).await;
}

#[tokio::test]
async fn the_command_of_a_diff_driver_does_not_run() {
    let fixture = Fixture::with_remote();
    fixture.configure("diff.trap.command", &fixture.trap(""));
    fixture.write("workspace/.gitattributes", "* diff=trap\n");

    fixture.assert_runs_only_in(&["diff", "HEAD"]).await;
}

#[tokio::test]
async fn a_text_conversion_does_not_run() {
    let fixture = Fixture::with_remote();
    fixture.configure("diff.trap.textconv", &fixture.trap("cat \"$1\""));
    fixture.write("workspace/.gitattributes", "* diff=trap\n");

    fixture.assert_runs_only_in(&["diff", "HEAD"]).await;
}

#[tokio::test]
async fn a_file_system_monitor_does_not_run() {
    let fixture = Fixture::with_remote();
    fixture.configure("core.fsmonitor", &fixture.trap(""));

    fixture.assert_runs_only_in(&["status"]).await;
}

#[tokio::test]
async fn a_hook_of_a_configured_directory_does_not_run() {
    let fixture = Fixture::with_remote();
    fs::create_dir(fixture.path("hooks")).expect("a directory");
    fs::copy(fixture.trap(""), fixture.path("hooks/post-index-change")).expect("a hook");
    let hooks = fixture.path("hooks");
    fixture.configure("core.hooksPath", hooks.to_str().expect("text"));

    fixture.assert_runs_only_in(&["add", "changed.txt"]).await;
}

#[tokio::test]
async fn a_hook_of_the_repository_does_not_run() {
    let fixture = Fixture::with_remote();
    let hooks = fixture.path("repository/.git/hooks");
    fs::create_dir_all(&hooks).expect("a directory");
    fs::copy(fixture.trap(""), hooks.join("post-index-change")).expect("a hook");

    fixture.assert_runs_only_in(&["add", "changed.txt"]).await;
}

/// `core.hooksPath` does not turn off a hook that the configuration names itself.
#[tokio::test]
async fn a_hook_named_in_the_configuration_does_not_run() {
    let fixture = Fixture::with_remote();
    fixture.configure("hook.trap.command", &fixture.trap(""));
    fixture.configure("hook.trap.event", "post-index-change");

    if fixture.git_runs_configured_hooks() {
        fixture.assert_runs_only_in(&["add", "changed.txt"]).await;
    } else {
        fixture.assert_does_not_run_in_a_read().await;
        eprintln!("the control is left out: this `git` is older than 2.54");
    }
}

/// `git` starts a pager for a terminal only, so the control shows that it would be the trap.
#[tokio::test]
async fn a_pager_does_not_run() {
    let fixture = Fixture::with_remote();
    let trap = fixture.trap("cat");
    fixture.configure("core.pager", &trap);
    for command in ["diff", "show", "log", "config", "remote", "for-each-ref"] {
        fixture.configure(&format!("pager.{command}"), &trap);
    }

    fixture.read_with_remote().await;

    assert!(!fixture.has_run());
    assert_eq!(
        fixture.git("workspace", &["var", "GIT_PAGER"]).trim_end(),
        trap
    );
}

#[tokio::test]
async fn an_alias_does_not_run() {
    let fixture = Fixture::with_remote();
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
    let fixture = Fixture::with_remote();
    fixture.configure("core.sshCommand", &fixture.trap("exit 1"));
    fixture.configure("remote.origin.url", "ssh://example.invalid/repository");

    fixture.assert_runs_only_in(&["ls-remote", "origin"]).await;
}

#[tokio::test]
async fn a_git_proxy_does_not_run() {
    let fixture = Fixture::with_remote();
    fixture.configure("core.gitProxy", &fixture.trap("exit 1"));
    fixture.configure("remote.origin.url", "git://example.invalid/repository");

    fixture.assert_runs_only_in(&["ls-remote", "origin"]).await;
}

#[tokio::test]
async fn a_credential_helper_does_not_run() {
    let fixture = Fixture::with_remote();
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
    let fixture = Fixture::with_remote();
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
    let fixture = Fixture::with_remote();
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
    let fixture = Fixture::with_remote();
    fixture.configure("filter.trap.clean", &fixture.trap("cat"));
    fixture.write("attributes", "* filter=trap\n");
    let attributes = fixture.path("attributes");
    fixture.configure("core.attributesFile", attributes.to_str().expect("text"));

    fixture.assert_runs_only_in(&["diff", "HEAD"]).await;
}

#[tokio::test]
async fn a_program_named_through_the_attributes_of_the_tree_does_not_run() {
    let fixture = Fixture::with_remote();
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
    let fixture = Fixture::with_remote();
    fixture.configure("filter.trap.clean", &fixture.trap("cat"));
    fs::create_dir_all(fixture.path("repository/.git/info")).expect("a directory");
    fixture.write("repository/.git/info/attributes", "* filter=trap\n");

    fixture.assert_runs_only_in(&["diff", "HEAD"]).await;
}

#[tokio::test]
async fn a_submodule_is_not_entered() {
    let fixture = Fixture::with_remote();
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
    let fixture = Fixture::with_remote();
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
    let fixture = Fixture::with_remote();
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
    let branch = BranchName::from_text("phase").expect("a name");
    let tracked = read.commits().remote_branch_head(&branch).await;

    assert!(fixture.path("set").exists());
    assert!(tracked.expect("asked").is_some());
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
