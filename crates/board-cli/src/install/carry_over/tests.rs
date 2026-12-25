use std::collections::BTreeMap;
use std::fs::Permissions;
use std::os::unix::fs::PermissionsExt as _;
use std::os::unix::net::UnixListener;
use std::time::SystemTime;

use board_core::config::Endpoint;
use board_session_host::socket_dir::SocketDirectory;

use super::*;
use crate::install;
use crate::install::test_support::{
    DEPLOY_WATCH_SUPPORT_TEXT, Fixture, OnShutdown, StubServer, contents_below, modified,
    unused_port,
};

const SETTINGS: &str = "{\n  \"model\": \"opus\",\n  \"hooks\": {}\n}\n";
const OLD_ENV: &str = "\
# SESSION_BOARD_HOST_NAMES is not set.
SESSION_BOARD_DEPLOY_OWNERS=example-org
OTHER_VARIABLE = SESSION_BOARD_PORT

  SESSION_BOARD_CAGE_WORK_ROOTS=~/code ~/session-board
";
const NEW_ENV: &str = "\
# SESSION_BOARD_HOST_NAMES is not set.
AGENT_BOARD_DEPLOY_OWNERS=example-org
OTHER_VARIABLE = SESSION_BOARD_PORT

  AGENT_BOARD_CAGE_WORK_ROOTS=~/code ~/session-board
";
const ENV_MODE: u32 = 0o600;

/// The parts up to and with the rename of the state directory.
const UP_TO_THE_RENAME: usize = 9;

/// A home whose install goes by the old name and runs: boards, settings and a unit, which was
/// written when the checkout had another path. `deploy-watch` loads the fixture by that path.
struct OldInstall {
    fixture: Fixture,
}

impl OldInstall {
    fn new() -> Self {
        Self::on_port(unused_port())
    }

    fn on_port(port: u16) -> Self {
        let mut fixture = Fixture::bare(port);
        let state = fixture.ctx.claude_dir().join(OLD_BOARD_NAME);
        fixture.ctx.state_dir.clone_from(&state);
        fixture.ctx.socket_dir =
            SocketDirectory::new(fixture.root().join("runtime").join(OLD_BOARD_NAME));
        let install = Self { fixture };
        for (name, text) in [
            ("boards/one.json", "{\"version\": 1}"),
            ("boards/two.json", "not a board"),
            ("lifelines/one", "1"),
            ("events.jsonl", "{}\n"),
            ("server.lock", ""),
        ] {
            write(&state.join(name), text);
        }
        install.fixture.write_settings(SETTINGS);
        install
            .fixture
            .write_deploy_watch(&deploy_watch_loading(&install.previous_fixture_path()));
        write(&install.old_env_file(), OLD_ENV);
        fs::set_permissions(install.old_env_file(), Permissions::from_mode(ENV_MODE)).unwrap();
        write(
            &install.old_unit(),
            &format!(
                "[Service]\nExecStart={}/bin/session-board serve\n",
                install.previous_checkout().display()
            ),
        );
        for marker in [
            install.fixture.active_marker_of(OLD_BOARD_NAME),
            install.fixture.enabled_marker_of(OLD_BOARD_NAME),
        ] {
            write(&marker, "");
        }
        install
    }

    fn ctx(&self) -> &InstallContext {
        &self.fixture.ctx
    }

    fn old_state(&self) -> PathBuf {
        self.ctx().claude_dir().join(OLD_BOARD_NAME)
    }

    fn new_state(&self) -> PathBuf {
        self.ctx().claude_dir().join(BOARD_NAME)
    }

    fn old_env_file(&self) -> PathBuf {
        self.ctx().env_file_path_of(OLD_BOARD_NAME)
    }

    fn new_env_file(&self) -> PathBuf {
        self.ctx().env_file_path_of(BOARD_NAME)
    }

    fn old_unit(&self) -> PathBuf {
        self.ctx().unit_path_of(OLD_BOARD_NAME)
    }

    fn new_unit(&self) -> PathBuf {
        self.ctx().unit_path_of(BOARD_NAME)
    }

    fn marker(&self) -> PathBuf {
        forwarding::carried_over_marker(&self.ctx().home)
    }

    fn previous_checkout(&self) -> PathBuf {
        self.ctx().home.join("code/previous")
    }

    fn previous_fixture_path(&self) -> PathBuf {
        InstallContext::python_fixture_of(&self.previous_checkout())
    }

    /// Runs the first `count` parts, as a run that is interrupted then does.
    fn run_parts(&self, count: usize) {
        let mut carry_over = CarryOver::prepare(self.ctx()).unwrap();
        carry_over
            .run_parts(&CarryOver::PARTS[..count], &mut |_| {})
            .unwrap();
    }

    /// Runs the whole carry-over and returns its report.
    fn carry_over(&self) -> Vec<String> {
        let mut lines = Vec::new();
        let lock = run(self.ctx(), &mut |action| lines.push(action.to_string())).unwrap();
        assert!(lock.is_some(), "the marker was there already");
        lines
    }

    /// Everything of the home and the configuration, and the units' states, without the copies.
    /// Paths and contents hold no path of the temporary directory, so that two installs compare.
    fn end_state(&self) -> BTreeMap<String, String> {
        let root = fs::canonicalize(self.fixture.root()).unwrap();
        let root = root.to_str().unwrap();
        let mut state = BTreeMap::new();
        for directory in [&self.ctx().home, &self.ctx().config_home] {
            for (path, content) in contents_below(directory) {
                let path = path.to_str().unwrap().to_owned();
                if !path.contains(COPIES_PREFIX) {
                    let content = String::from_utf8(content).unwrap();
                    state.insert(path.replace(root, ""), content.replace(root, ""));
                }
            }
        }
        for name in [OLD_BOARD_NAME, BOARD_NAME] {
            for marker in [
                self.fixture.active_marker_of(name),
                self.fixture.enabled_marker_of(name),
            ] {
                let name = marker.file_name().unwrap().to_str().unwrap().to_owned();
                state.insert(name, marker.exists().to_string());
            }
        }
        state
    }

    fn copies_directories(&self) -> Vec<PathBuf> {
        CarryOver::prepare(self.ctx())
            .unwrap()
            .copies_directories()
            .unwrap()
    }

    fn newest_copy(&self, name: &str) -> PathBuf {
        self.copies_directories()
            .into_iter()
            .rev()
            .map(|directory| directory.join(name))
            .find(|copy| copy.exists())
            .unwrap()
    }

    /// Brings the old names back by hand. The marker moves along with the state directory unless
    /// it is deleted.
    fn go_back(&self, delete_marker: bool) {
        let ctx = self.ctx();
        let copies = [
            ("session-board.env", self.old_env_file()),
            ("session-board.service", self.old_unit()),
            (DEPLOY_WATCH_COPY, ctx.deploy_watch_test_support_path()),
        ]
        .map(|(name, original)| (self.newest_copy(name), original));
        fs::remove_file(self.new_unit()).unwrap();
        if delete_marker {
            fs::remove_file(self.marker()).unwrap();
        }
        fs::remove_file(self.old_state()).unwrap();
        fs::rename(self.new_state(), self.old_state()).unwrap();
        for (copy, original) in copies {
            fs::create_dir_all(original.parent().unwrap()).unwrap();
            fs::copy(copy, original).unwrap();
        }
    }
}

fn write(path: &Path, text: &str) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

fn mode(path: &Path) -> u32 {
    fs::metadata(path).unwrap().permissions().mode() & 0o777
}

fn deploy_watch_loading(fixture: &Path) -> String {
    format!(
        "support = load(\"board_test_support\", \"{}\")\n",
        fixture.display()
    )
}

/// The state every run of an [`OldInstall`] has to end in, however often it was interrupted.
fn uninterrupted_end_state() -> BTreeMap<String, String> {
    let install = OldInstall::new();
    install.carry_over();
    install.end_state()
}

fn modification_times(directory: &Path) -> BTreeMap<PathBuf, SystemTime> {
    contents_below(directory)
        .into_keys()
        .filter(|path| path.is_file())
        .map(|path| (path.clone(), modified(&path)))
        .collect()
}

#[test]
fn an_old_install_is_carried_over_whole() {
    let port = unused_port();
    let install = OldInstall::on_port(port);
    let ctx = install.ctx();
    let _unit_server =
        StubServer::start_when(install.fixture.active_marker(), port, OnShutdown::Exit);
    let state_before = contents_below(&install.old_state());
    let deploy_watch = ctx.deploy_watch_test_support_path();
    let old_unit_text = fs::read(install.old_unit()).unwrap();

    let lines: Vec<String> = install::run(ctx)
        .unwrap()
        .iter()
        .map(ToString::to_string)
        .collect();

    let mut state_after = contents_below(&install.new_state());
    assert!(state_after.remove(&install.marker()).is_some());
    let moved: BTreeMap<_, _> = state_before
        .into_iter()
        .map(|(path, content)| {
            let path = path.strip_prefix(install.old_state()).unwrap();
            (install.new_state().join(path), content)
        })
        .collect();
    assert_eq!(state_after, moved);
    assert_eq!(
        fs::read_link(install.old_state()).unwrap(),
        Path::new(BOARD_NAME)
    );
    assert_eq!(fs::read_to_string(install.new_env_file()).unwrap(), NEW_ENV);
    assert_eq!(mode(&install.new_env_file()), ENV_MODE);
    assert!(!install.old_env_file().parent().unwrap().exists());
    assert!(!install.old_unit().exists());
    assert_eq!(
        fs::read_to_string(install.new_unit()).unwrap(),
        service_files::unit_text(&ctx.repo_root, &install.new_env_file()).unwrap()
    );
    for (name, expected) in [(OLD_BOARD_NAME, false), (BOARD_NAME, true)] {
        let fixture = &install.fixture;
        assert_eq!(fixture.active_marker_of(name).exists(), expected, "{name}");
        assert_eq!(fixture.enabled_marker_of(name).exists(), expected, "{name}");
    }

    let directories = install.copies_directories();
    let [copies] = directories.as_slice() else {
        panic!("one directory with copies, not {directories:?}");
    };
    assert_eq!(mode(copies), 0o700);
    assert_eq!(mode(&copies.join("session-board.env")), ENV_MODE);
    assert_eq!(
        fs::read(copies.join("session-board.service")).unwrap(),
        old_unit_text
    );

    let [old_state, new_state, old_env, new_env, old_unit, new_unit] = [
        install.old_state(),
        install.new_state(),
        install.old_env_file(),
        install.new_env_file(),
        install.old_unit(),
        install.new_unit(),
    ]
    .map(|path| path.display().to_string());
    let deploy_watch = deploy_watch.display();
    let settings = ctx.settings_path();
    let skill_link = ctx.skill_link();
    assert_eq!(
        lines,
        [
            "systemd user services are available".to_owned(),
            format!(
                "copied {old_env}, {old_unit}, {deploy_watch} to {}",
                copies.display()
            ),
            format!("stopped and disabled session-board.service and removed its unit {old_unit}"),
            format!("wrote the settings of {old_env} to {new_env} under their new names"),
            format!(
                "updated {deploy_watch} to load the board's Python fixture {}",
                ctx.python_fixture_path().display()
            ),
            format!("renamed the state directory {old_state} to {new_state}"),
            format!("linked {old_state} to {new_state}"),
            format!("removed the old environment file {old_env}"),
            format!("wrote the board service unit {new_unit}"),
            format!("kept the board service's environment file {new_env} as it is"),
            format!(
                "noted in {} that this install has its new names",
                install.marker().display()
            ),
            format!("no board hooks to remove in {}", settings.display()),
            format!("no board skill link to remove at {}", skill_link.display()),
            "enabled agent-board.service, so it starts with your user session".to_owned(),
            format!("started agent-board.service; the board answers at http://127.0.0.1:{port}/"),
        ]
    );
}

#[test]
fn a_second_run_changes_no_file() {
    let port = unused_port();
    let install = OldInstall::on_port(port);
    let _unit_server =
        StubServer::start_when(install.fixture.active_marker(), port, OnShutdown::Exit);
    install::run(install.ctx()).unwrap();
    let snapshot = || {
        [&install.ctx().home, &install.ctx().config_home]
            .map(|directory| (contents_below(directory), modification_times(directory)))
    };
    let before = snapshot();

    let actions = install::run(install.ctx()).unwrap();

    assert_eq!(snapshot(), before);
    assert_eq!(actions.len(), 8, "only the ordinary steps: {actions:?}");
}

#[test]
fn a_run_interrupted_after_any_part_is_finished_by_the_next() {
    let expected = uninterrupted_end_state();
    for count in 0..=CarryOver::PARTS.len() {
        let install = OldInstall::new();
        let originals = [
            ("session-board.env", install.old_env_file()),
            ("session-board.service", install.old_unit()),
            (
                DEPLOY_WATCH_COPY,
                install.ctx().deploy_watch_test_support_path(),
            ),
        ]
        .map(|(name, path)| (name, fs::read(path).unwrap()));

        install.run_parts(count);
        let is_finished = run(install.ctx(), &mut |_| {}).unwrap().is_none();

        assert_eq!(is_finished, count == CarryOver::PARTS.len(), "{count}");
        assert_eq!(install.end_state(), expected, "after {count} parts");
        for (name, original) in originals {
            assert_eq!(
                fs::read(install.newest_copy(name)).unwrap(),
                original,
                "{name} after {count} parts"
            );
        }
    }
}

#[test]
fn a_board_registered_before_the_install_is_carried_over() {
    let install = OldInstall::new();
    let endpoint = Endpoint::from_lookup(|_| None, Some(&install.ctx().home)).unwrap();
    assert_eq!(endpoint.state_dir, install.old_state());
    write(
        &Store::new(endpoint.state_dir).board_file("late"),
        "a late board",
    );

    install.carry_over();

    let endpoint = Endpoint::from_lookup(|_| None, Some(&install.ctx().home)).unwrap();
    assert_eq!(endpoint.state_dir, install.new_state());
    let board = Store::new(endpoint.state_dir).board_file("late");
    assert_eq!(fs::read_to_string(board).unwrap(), "a late board");
}

#[test]
fn two_state_directories_with_boards_are_refused_and_nothing_changes() {
    let install = OldInstall::new();
    write(&install.new_state().join("boards/other.json"), "{}");
    let before = install.end_state();

    let error = install::run(install.ctx()).unwrap_err();

    assert!(
        matches!(error, InstallError::TwoStateDirectories { .. }),
        "{error}"
    );
    assert_eq!(
        error.to_string(),
        format!(
            "both {} and {} hold boards, and nothing tells which of them is in use, so nothing \
             was changed; move the one that is not away, then run install again",
            install.old_state().display(),
            install.new_state().display()
        )
    );
    assert_eq!(install.end_state(), before);
}

#[test]
fn the_user_settings_stay_byte_equal() {
    let port = unused_port();
    let install = OldInstall::on_port(port);
    let _unit_server =
        StubServer::start_when(install.fixture.active_marker(), port, OnShutdown::Exit);

    install::run(install.ctx()).unwrap();

    assert_eq!(install.fixture.settings(), SETTINGS);
    let copies = install.copies_directories();
    assert!(!copies[0].join("settings.json").exists());
}

#[test]
fn a_session_under_either_name_refuses_the_run_and_nothing_changes() {
    for name in [OLD_BOARD_NAME, BOARD_NAME] {
        let install = OldInstall::new();
        let runtime = install.fixture.root().join("runtime");
        fs::create_dir(&runtime).unwrap();
        let sockets = SocketDirectory::new(runtime.join(name));
        sockets.ensure().unwrap();
        let session = "api".parse().unwrap();
        let claim = sockets.claim(&session).unwrap();
        let _socket = UnixListener::bind(sockets.socket_path(&session)).unwrap();
        let before = install.end_state();

        let error = install::run(install.ctx()).unwrap_err();

        assert!(matches!(error, InstallError::Sessions(_)), "{error}");
        assert!(error.to_string().contains("\n  api: "), "{error}");
        assert_eq!(install.end_state(), before, "{name}");
        assert_eq!(install.fixture.systemctl_calls(), Vec::<String>::new());
        claim.release().unwrap();
    }
}

#[test]
fn a_request_between_two_parts_brings_no_server_up() {
    let install = OldInstall::new();
    let ctx = install.ctx();
    let mut carry_over = CarryOver::prepare(ctx).unwrap();
    let (before_the_unit_goes, rest) = CarryOver::PARTS.split_at(2);
    carry_over
        .run_parts(before_the_unit_goes, &mut |_| {})
        .unwrap();

    for (index, part) in rest.iter().enumerate() {
        carry_over.run_parts(&[*part], &mut |_| {}).unwrap();

        // What a client does when no server answers, one of the old build included.
        for unit in [ctx.service(), old_service()] {
            let started = ctx.systemctl.start(&unit).is_ok();
            let state = Endpoint::from_lookup(|_| None, Some(&ctx.home))
                .unwrap()
                .state_dir;
            assert!(
                !started || state_lock::is_held(&state).unwrap(),
                "{unit} got a server after part {index} of the rest"
            );
        }
    }
}

#[test]
fn deploy_watch_is_repointed_only_from_paths_known_to_be_the_checkouts() {
    let unknown = Path::new("/srv/other/tests/support.py");
    let install = OldInstall::new();
    let loading_previous = deploy_watch_loading(&install.previous_fixture_path());
    let loading_current = deploy_watch_loading(&install.ctx().python_fixture_path());
    install.carry_over();
    assert_eq!(install.fixture.deploy_watch(), loading_current);
    assert_eq!(
        fs::read_to_string(install.newest_copy(DEPLOY_WATCH_COPY)).unwrap(),
        loading_previous
    );

    let install = OldInstall::new();
    install
        .fixture
        .write_deploy_watch(DEPLOY_WATCH_SUPPORT_TEXT);
    install.carry_over();
    let literal = format!("\"{}\"", install.ctx().python_fixture_path().display());
    assert_eq!(
        install.fixture.deploy_watch(),
        DEPLOY_WATCH_SUPPORT_TEXT.replace(crate::install::DEPLOY_WATCH_FIXTURE_IMPORT, &literal)
    );

    let install = OldInstall::new();
    let text = deploy_watch_loading(unknown);
    install.fixture.write_deploy_watch(&text);
    let lines = install.carry_over();
    assert_eq!(install.fixture.deploy_watch(), text);
    let left = format!(
        "left {} as it is: it loads {}, which is not known to be this checkout's",
        install.ctx().deploy_watch_test_support_path().display(),
        unknown.display()
    );
    assert!(lines.contains(&left), "{lines:?}");
    assert!(
        !install.copies_directories()[0]
            .join(DEPLOY_WATCH_COPY)
            .exists()
    );
}

#[test]
fn the_way_back_gives_the_old_install_again() {
    let install = OldInstall::new();
    let state_before = contents_below(&install.old_state());
    let files = [
        install.old_env_file(),
        install.old_unit(),
        install.ctx().deploy_watch_test_support_path(),
        install.ctx().settings_path(),
    ];
    let before = files.clone().map(|path| fs::read(path).unwrap());
    install.carry_over();

    install.go_back(true);

    assert!(forwarding::is_old_shaped(&install.ctx().home));
    assert_eq!(contents_below(&install.old_state()), state_before);
    assert_eq!(files.map(|path| fs::read(path).unwrap()), before);
    assert_eq!(mode(&install.old_env_file()), ENV_MODE);
    assert!(!install.new_state().exists());
    assert!(!install.new_unit().exists());
}

#[test]
fn a_marker_brought_along_on_the_way_back_does_not_end_the_next_run_early() {
    let install = OldInstall::new();
    install.carry_over();
    install.go_back(false);
    assert!(install.old_state().join("carried-over").exists());

    install.run_parts(UP_TO_THE_RENAME);

    assert!(is_real_directory(&install.new_state()));
    assert!(!is_there(&install.old_state()));
    assert!(!install.marker().exists());
    install.carry_over();
    assert_eq!(install.end_state(), uninterrupted_end_state());
}

#[test]
fn a_held_lock_stops_the_run_with_the_state_directory_where_it_was() {
    let install = OldInstall::new();
    let _server = state_lock::acquire(&install.old_state()).unwrap();
    let mut carry_over = CarryOver::prepare(install.ctx()).unwrap();
    carry_over.lock_limit = Duration::ZERO;

    let error = carry_over
        .run_parts(&CarryOver::PARTS, &mut |_| {})
        .unwrap_err();

    assert_eq!(
        error.to_string(),
        format!(
            "the lock of the state directory {} is not free: a board server started by hand, or \
             another install, holds it; stop that first\nEverything after that is left undone. \
             Once it is solved, run install again: it goes on from there.",
            install.old_state().display()
        )
    );
    assert!(is_real_directory(&install.old_state()));
    assert!(!is_there(&install.new_state()));
    assert!(install.old_env_file().exists());
}

#[test]
fn a_server_that_no_unit_runs_is_stopped() {
    let server = StubServer::start(OnShutdown::Exit);
    let install = OldInstall::on_port(server.port);

    let lines = install.carry_over();

    let stopped = format!(
        "stopped the board server on port {}, which the service does not run",
        server.port
    );
    assert!(lines.contains(&stopped), "{lines:?}");
}

#[test]
fn a_state_directory_the_user_chose_stays_where_it_is() {
    let install = OldInstall::new();
    let chosen = install.fixture.root().join("chosen");
    fs::rename(install.old_state(), &chosen).unwrap();
    write(
        &install.old_env_file(),
        &format!("SESSION_BOARD_STATE={}\n", chosen.display()),
    );

    install.carry_over();

    assert!(chosen.join("boards/one.json").exists());
    assert_eq!(
        fs::read_to_string(install.new_env_file()).unwrap(),
        format!("AGENT_BOARD_STATE={}\n", chosen.display())
    );
    assert!(!is_there(&install.old_state()));
    assert_eq!(
        contents_below(&install.new_state())
            .into_keys()
            .collect::<Vec<_>>(),
        [install.marker()]
    );
}

#[test]
fn the_state_directory_without_boards_is_set_aside() {
    for (with_boards, without) in [(OLD_BOARD_NAME, BOARD_NAME), (BOARD_NAME, OLD_BOARD_NAME)] {
        let install = OldInstall::new();
        if with_boards == BOARD_NAME {
            fs::rename(install.old_state(), install.new_state()).unwrap();
        }
        let other = install.ctx().claude_dir().join(without);
        write(&other.join("notes"), "kept");

        install.carry_over();

        let aside = install.copies_directories()[0].join(without);
        assert_eq!(fs::read_to_string(aside.join("notes")).unwrap(), "kept");
        assert_eq!(install.end_state(), uninterrupted_end_state(), "{without}");
    }
}

#[test]
fn something_else_at_the_old_path_is_refused_and_nothing_changes() {
    let install = OldInstall::new();
    let elsewhere = install.fixture.root().join("elsewhere");
    fs::rename(install.old_state(), &elsewhere).unwrap();
    symlink(&elsewhere, install.old_state()).unwrap();
    let mut ctx = install.ctx().clone();
    ctx.state_dir = install.new_state();
    let before = install.end_state();

    let error = install::run(&ctx).unwrap_err();

    assert!(
        matches!(error, InstallError::OldStatePathTaken { .. }),
        "{error}"
    );
    assert_eq!(install.end_state(), before);
}

#[test]
fn a_fresh_machine_gets_the_marker_and_nothing_is_moved() {
    let mut fixture = Fixture::bare(unused_port());
    fixture.ctx.state_dir = fixture.ctx.claude_dir().join(BOARD_NAME);
    let install = OldInstall { fixture };

    install.carry_over();

    assert!(install.marker().exists());
    assert!(install.new_unit().exists());
    assert!(install.new_env_file().exists());
    assert!(!is_there(&install.old_state()));
    assert_eq!(install.copies_directories(), Vec::<PathBuf>::new());
}
