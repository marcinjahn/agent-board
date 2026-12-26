//! `scripts/build` as a process: what it does about sessions that run while it replaces a binary.
//! It runs as a copy in a temporary source checkout, with stand-ins for `rustup` and `cargo`, so
//! nothing is compiled and no real checkout is written to.

#![allow(clippy::expect_used, reason = "a helper that fails fails its test")]

use std::fs::{self, Permissions};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use board_session_host::Size;
use rustix::process::Signal;
use tempfile::TempDir;

use crate::pty::{FakeSessionHost, Running, Sandbox, Terminal, launch_args, report_dir};

const BUILT: &str = "target/x86_64-unknown-linux-musl/release/agent-board";
const INSTALLED: &str = ".bin/agent-board";
/// Where the binary was installed before the board was renamed.
const OLD_PATH: &str = ".bin/session-board";
/// A binary from before: its help lists `toggle`.
const OLD_BINARY: &str = "#!/bin/sh\nprintf '  start  stop  serve  toggle  relink\\n'\n";
const NEW_BINARY: &str = "#!/bin/sh\nprintf '  start  stop  serve  relink\\n'\n";
/// A build whose listing names a running session, whatever it is asked.
const BUILD_THAT_LISTS_A_SESSION: &str = "#!/bin/sh\necho older\n";
const REFUSAL: &str = "scripts/build: sessions are still running, so ";

/// A sandbox with a source checkout whose "build" links `product` to where `cargo` puts the
/// binary.
struct Build {
    sandbox: Sandbox,
    root: TempDir,
    product: PathBuf,
}

impl Build {
    /// A build that produces the `agent-board` under test.
    fn new() -> Self {
        let root = report_dir();
        let build = Self {
            sandbox: Sandbox::new(),
            product: assert_cmd::cargo::cargo_bin!("agent-board").to_owned(),
            root,
        };
        // A space in the path shows whether the printed commands can be run as they are.
        let source = build.source();
        checkout(&source);
        fs::create_dir(source.join("scripts")).expect("a directory for the script");
        fs::copy(
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scripts/build"),
            source.join("scripts/build"),
        )
        .expect("the script is copied");
        build.sandbox.stand_in_as_given("rustup", "#!/bin/sh\n");
        build.stand_in_cargo();
        build
    }

    /// As [`Build::new`], with a build that produces the script `product`.
    fn producing(product: &str) -> Self {
        let mut build = Self::new();
        build.product = build.root.path().join("product");
        write_program(&build.product, product);
        build.stand_in_cargo();
        build
    }

    /// The product is hard linked, as the debug binary is too large to copy in every test. The
    /// sources are in the target directory's file system for that, and a symbolic link would not
    /// do: the script prints the resolved path of what it built.
    fn stand_in_cargo(&self) {
        self.sandbox.stand_in_as_given(
            "cargo",
            &format!(
                "#!/bin/sh\nmkdir -p '{directory}'\nrm -f '{BUILT}'\nln '{product}' '{BUILT}'\n",
                directory = Path::new(BUILT).parent().expect("its directory").display(),
                product = self.product.display(),
            ),
        );
    }

    fn source(&self) -> PathBuf {
        self.root.path().join("the sources")
    }

    fn built(&self) -> PathBuf {
        self.source()
            .canonicalize()
            .expect("the sources are there")
            .join(BUILT)
    }

    fn run(&self, args: &[&str]) -> Output {
        Command::new("bash")
            .arg(self.source().join("scripts/build"))
            .args(args)
            .env_clear()
            .envs(self.sandbox.env())
            .stdin(Stdio::null())
            .output()
            .expect("the script runs")
    }

    /// Runs `command` as a user would paste it into a shell.
    fn shell(&self, command: &str) -> Output {
        Command::new("sh")
            .args(["-c", command])
            .env_clear()
            .envs(self.sandbox.env())
            .stdin(Stdio::null())
            .output()
            .expect("the shell runs")
    }
}

/// Makes `directory` a board checkout.
fn checkout(directory: &Path) {
    fs::create_dir_all(directory.join("bin")).expect("bin");
    fs::create_dir_all(directory.join("crates/board-cli")).expect("the crate directory");
    fs::write(directory.join("bin/agent-board"), "").expect("the shim");
    fs::write(directory.join("Cargo.toml"), "").expect("the manifest");
}

/// Puts `binary` where the checkout at `directory` has its installed binary.
fn install(directory: &Path, binary: &str) {
    install_at(directory, INSTALLED, binary);
}

fn install_at(directory: &Path, path: &str, binary: &str) {
    fs::create_dir_all(directory.join(".bin")).expect(".bin");
    write_program(&directory.join(path), binary);
}

fn write_program(path: &Path, script: &str) {
    fs::write(path, script).expect("a program is written");
    fs::set_permissions(path, Permissions::from_mode(0o755)).expect("it is runnable");
}

fn installed(directory: &Path) -> Vec<u8> {
    fs::read(directory.join(INSTALLED)).expect("an installed binary")
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

#[track_caller]
fn assert_goes_on(build: &Build, output: &Output, checkout: &Path) {
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert_eq!(
        installed(checkout),
        fs::read(&build.product).expect("the product")
    );
}

/// The two commands a refusal prints, the one without `--force` first.
fn printed_commands(refusal: &str) -> [String; 2] {
    let mut quoted = refusal
        .lines()
        .find(|line| line.starts_with("End each with "))
        .expect("the way on")
        .split('`')
        .skip(1)
        .step_by(2)
        .map(str::to_owned);
    [(); 2].map(|()| quoted.next().expect("a command"))
}

#[test]
fn an_old_binary_is_kept_while_a_session_runs() {
    let build = Build::new();
    install(&build.source(), OLD_BINARY);
    let _session = FakeSessionHost::start(&build.sandbox, "older", &[0]);

    let output = build.run(&[]);

    assert_eq!(output.status.code(), Some(1), "{output:?}");
    assert!(build.built().is_file(), "what was built stays");
    assert_eq!(installed(&build.source()), OLD_BINARY.as_bytes());
    let said = stderr(&output);
    assert!(said.contains(REFUSAL), "{said}");
    assert!(
        said.lines().any(|line| line.starts_with("older ")
            && line.contains("cannot be reached: started by an agent-board")),
        "{said}"
    );
    let program = build.built().display().to_string().replace(' ', "\\ ");
    assert_eq!(
        printed_commands(&said),
        [
            format!("{program} kill <name>"),
            format!("{program} kill --force <name>")
        ]
    );
}

#[test]
fn an_old_binary_is_replaced_once_no_session_runs() {
    let build = Build::new();
    install(&build.source(), OLD_BINARY);

    let output = build.run(&[]);

    assert_goes_on(&build, &output, &build.source());
}

#[test]
fn a_new_binary_is_replaced_while_a_session_runs() {
    let build = Build::producing(BUILD_THAT_LISTS_A_SESSION);
    install(&build.source(), NEW_BINARY);

    let output = build.run(&[]);

    assert_goes_on(&build, &output, &build.source());
}

#[test]
fn the_age_of_the_binary_of_the_target_checkout_counts() {
    let build = Build::producing(BUILD_THAT_LISTS_A_SESSION);
    let target = build.root.path().join("target-checkout");
    checkout(&target);
    let into = ["--into", target.to_str().expect("a UTF-8 path")];
    install(&build.source(), NEW_BINARY);
    install(&target, OLD_BINARY);

    let refused = build.run(&into);

    assert_eq!(refused.status.code(), Some(1), "{refused:?}");
    assert_eq!(installed(&target), OLD_BINARY.as_bytes());

    install(&build.source(), OLD_BINARY);
    install(&target, NEW_BINARY);

    let output = build.run(&into);

    assert_goes_on(&build, &output, &target);
}

#[test]
fn without_a_binary_to_replace_no_session_is_asked_for() {
    let build = Build::producing("#!/bin/sh\nexit 1\n");

    let output = build.run(&[]);

    assert_goes_on(&build, &output, &build.source());
}

#[test]
fn a_listing_that_fails_refuses_with_what_it_printed() {
    let build = Build::producing("#!/bin/sh\nprintf 'list: no runtime directory\\n' >&2\nexit 1\n");
    install(&build.source(), OLD_BINARY);

    let output = build.run(&[]);

    assert_eq!(output.status.code(), Some(1), "{output:?}");
    assert!(
        stderr(&output).contains("list: no runtime directory\n"),
        "{output:?}"
    );
    assert_eq!(installed(&build.source()), OLD_BINARY.as_bytes());
}

#[track_caller]
fn assert_old_path_runs_the_installed_binary(checkout: &Path) {
    assert_eq!(
        fs::read_link(checkout.join(OLD_PATH)).expect("a link at the old path"),
        Path::new("agent-board")
    );
}

#[test]
fn the_old_path_runs_the_new_program_in_place_of_an_old_binary() {
    let build = Build::producing("#!/bin/sh\nprintf 'new [%s]' \"$@\"\n");
    install_at(&build.source(), OLD_PATH, NEW_BINARY);

    let output = build.run(&[]);

    assert_goes_on(&build, &output, &build.source());
    assert_old_path_runs_the_installed_binary(&build.source());
    let ran = Command::new(build.source().join(OLD_PATH))
        .arg("an argument")
        .output()
        .expect("the old path runs");
    assert_eq!(String::from_utf8_lossy(&ran.stdout), "new [an argument]");
}

#[test]
fn a_second_build_leaves_the_link_at_the_old_path() {
    let build = Build::producing(NEW_BINARY);
    let first = build.run(&[]);
    assert_goes_on(&build, &first, &build.source());

    let second = build.run(&[]);

    assert_goes_on(&build, &second, &build.source());
    assert_old_path_runs_the_installed_binary(&build.source());
}

#[test]
fn an_old_binary_under_the_old_path_only_is_kept_while_a_session_runs() {
    let build = Build::new();
    install_at(&build.source(), OLD_PATH, OLD_BINARY);
    let _session = FakeSessionHost::start(&build.sandbox, "older", &[0]);

    let output = build.run(&[]);

    assert_eq!(output.status.code(), Some(1), "{output:?}");
    assert!(stderr(&output).contains(REFUSAL), "{output:?}");
    assert_eq!(
        fs::read(build.source().join(OLD_PATH)).expect("the old binary"),
        OLD_BINARY.as_bytes()
    );
    assert!(!build.source().join(INSTALLED).exists());
}

#[test]
fn a_directory_without_the_crates_is_no_checkout() {
    let build = Build::new();
    fs::remove_dir(build.source().join("crates/board-cli")).expect("the crate directory goes");

    let output = build.run(&[]);

    assert_eq!(output.status.code(), Some(1), "{output:?}");
    assert!(
        stderr(&output).contains("is not a board checkout"),
        "{output:?}"
    );
    assert!(!build.source().join(INSTALLED).exists());
}

#[test]
fn a_silent_session_host_is_ended_with_the_printed_forced_command() {
    let build = Build::new();
    install(&build.source(), OLD_BINARY);
    build
        .sandbox
        .stand_in("claude", "#!/bin/sh\nprintf READY\nexec sleep 300\n");
    let terminal = Terminal::new(Size { cols: 97, rows: 31 });
    let directory = report_dir();
    let mut command = build
        .sandbox
        .session_command(&terminal, launch_args("silent", &[]));
    command.current_dir(directory.path());
    let mut launcher = Running::spawn(command);
    terminal.wait_for(b"READY");
    launcher.signal(Signal::STOP);

    let refused = build.run(&[]);

    assert_eq!(refused.status.code(), Some(1), "{refused:?}");
    let said = stderr(&refused);
    assert!(
        said.lines()
            .any(|line| line.starts_with("silent ") && line.ends_with("not answering")),
        "{said}"
    );
    let [plain, forced] =
        printed_commands(&said).map(|command| command.replace("<name>", "silent"));

    let plain = build.shell(&plain);

    assert_eq!(plain.status.code(), Some(1), "{plain:?}");
    assert!(launcher.try_wait().is_none(), "the session still runs");

    let forced = build.shell(&forced);

    assert_eq!(forced.status.code(), Some(0), "{forced:?}");
    launcher.wait();
    let output = build.run(&[]);
    assert_goes_on(&build, &output, &build.source());
}
