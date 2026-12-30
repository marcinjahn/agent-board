//! `agent-board noctalia` run as the user runs it. Every run here writes into a temporary data
//! directory, and none runs Noctalia.

#![allow(clippy::expect_used, reason = "a helper that fails fails its test")]

use std::collections::BTreeMap;
use std::fs;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};

use board_noctalia::{FILES, PLUGIN_ID, VERSION};
use serde_json::{Value, json};
use tempfile::TempDir;

use crate::common::{Board, Output};

const NOT_INSTALLED: &str = "Not installed.\n";

fn steps_after_install() -> String {
    format!(
        "\
Two steps are left, both in Noctalia:
  1. noctalia msg plugins enable {PLUGIN_ID}
  2. Settings, the bar, \"Add widget\", \"agent-board\"; or, in the configuration, a widget with
     type = \"{PLUGIN_ID}:mark\" named in a bar's start, center or end
"
    )
}

fn steps_after_uninstall() -> String {
    format!(
        "\
Two steps are left, both in Noctalia:
  1. take the widget off the bar
  2. noctalia msg plugins disable {PLUGIN_ID}
"
    )
}

struct World {
    board: Board,
    data: TempDir,
}

impl World {
    fn new() -> Self {
        Self {
            board: Board::without_service(),
            data: tempfile::tempdir().expect("a data directory"),
        }
    }

    fn plugins(&self) -> PathBuf {
        self.data.path().join("noctalia/plugins")
    }

    fn plugin(&self) -> PathBuf {
        self.plugins().join("agent-board")
    }

    fn noctalia(&self, verb: &str) -> Output {
        let data = self.data.path().to_str().expect("a UTF-8 path");
        self.board.sb(&["noctalia", verb, "--data-dir", data])
    }

    fn install(&self) {
        let output = self.noctalia("install");
        assert!(output.success(), "{output:?}");
    }

    fn record(&self) -> Value {
        let text = fs::read_to_string(self.plugin().join("installed.json")).expect("the record");
        serde_json::from_str(&text).expect("JSON")
    }

    /// Makes the record of the installation name `files` as well.
    fn record_also(&self, files: &[&str]) {
        let mut record = self.record();
        record["files"]
            .as_array_mut()
            .expect("the files")
            .extend(files.iter().map(|&file| json!(file)));
        fs::write(self.plugin().join("installed.json"), record.to_string()).expect("the record");
    }

    /// Everything in the data directory.
    fn tree(&self) -> BTreeMap<PathBuf, Entry> {
        let mut tree = BTreeMap::new();
        walk(self.data.path(), &mut tree);
        tree
    }
}

#[derive(Debug, PartialEq, Eq)]
enum Entry {
    Directory,
    File(Vec<u8>),
    Link(PathBuf),
}

fn walk(directory: &Path, tree: &mut BTreeMap<PathBuf, Entry>) {
    for entry in fs::read_dir(directory).expect("a directory") {
        let path = entry.expect("an entry").path();
        let kind = fs::symlink_metadata(&path).expect("its metadata");
        let found = if kind.is_symlink() {
            Entry::Link(fs::read_link(&path).expect("the link"))
        } else if kind.is_dir() {
            walk(&path, tree);
            Entry::Directory
        } else {
            Entry::File(fs::read(&path).expect("the file"))
        };
        tree.insert(path, found);
    }
}

fn write(path: &Path, content: &str) {
    fs::create_dir_all(path.parent().expect("a directory above")).expect("the directories");
    fs::write(path, content).expect("a file");
}

fn refused(message: &str) -> Output {
    Output {
        code: Some(1),
        stdout: String::new(),
        stderr: format!("{message}\n"),
    }
}

fn wrote(plugin: &Path, file: &str) -> String {
    format!("Wrote {}\n", plugin.join(file).display())
}

fn removed(plugin: &Path, file: &str) -> String {
    format!("Removed {}\n", plugin.join(file).display())
}

fn left_outside(name: &str) -> String {
    format!("Left {name} alone: it is not a file inside the plugin's directory.\n")
}

/// The plugin's files, the manifest first.
fn carried() -> Vec<&'static str> {
    let mut paths: Vec<_> = FILES.iter().map(|file| file.path).collect();
    paths.sort_by_key(|&path| path != "plugin.toml");
    paths
}

/// What `install` prints, with `between` ahead of the line of the record.
fn installation(plugin: &Path, between: &str) -> String {
    let files: String = carried().iter().map(|file| wrote(plugin, file)).collect();
    let record = wrote(plugin, "installed.json");
    let steps = steps_after_install();
    format!("{files}{between}{record}{steps}")
}

#[track_caller]
fn assert_installed(world: &World) {
    let plugin = world.plugin();
    for file in FILES {
        let written = fs::read(plugin.join(file.path)).expect("a file of the plugin");
        assert_eq!(written, file.content, "{}", file.path);
    }
    let binary = fs::canonicalize(world.board.checkout().join(".bin/agent-board"))
        .expect("the program that ran");
    let files: Vec<&str> = FILES.iter().map(|file| file.path).collect();
    assert_eq!(
        world.record(),
        json!({"binary": binary, "version": VERSION, "files": files})
    );
}

#[test]
fn a_fresh_install_writes_every_file_and_the_record_and_nothing_else() {
    let world = World::new();
    let neighbour = world.plugins().join("other/plugin.toml");
    write(&neighbour, "id = \"example/other\"\n");

    let output = world.noctalia("install");

    assert_eq!(output, Output::of(0, &installation(&world.plugin(), "")));
    assert_installed(&world);
    let outside: Vec<PathBuf> = world
        .tree()
        .into_iter()
        .filter(|(path, entry)| *entry != Entry::Directory && !path.starts_with(world.plugin()))
        .map(|(path, _)| path)
        .collect();
    assert_eq!(outside, [neighbour]);
    let files = world
        .tree()
        .into_iter()
        .filter(|(path, entry)| *entry != Entry::Directory && path.starts_with(world.plugin()))
        .count();
    assert_eq!(files, FILES.len() + 1);
}

#[test]
fn an_empty_directory_takes_the_plugin() {
    let world = World::new();
    fs::create_dir_all(world.plugin()).expect("the directory");

    world.install();

    assert_installed(&world);
}

#[test]
fn a_second_install_leaves_the_same() {
    let world = World::new();
    world.install();
    let before = world.tree();

    let output = world.noctalia("install");

    assert_eq!(output, Output::of(0, &installation(&world.plugin(), "")));
    assert_eq!(world.tree(), before);
}

#[test]
fn the_data_directory_is_taken_from_the_environment() {
    let world = World::new();
    let data = world.data.path().to_str().expect("a UTF-8 path");

    let output = world
        .board
        .sb_with(&["noctalia", "install"], "", &[("XDG_DATA_HOME", data)]);

    assert_eq!(output, Output::of(0, &installation(&world.plugin(), "")));
    assert_installed(&world);
}

#[test]
fn a_file_that_is_no_longer_carried_is_removed() {
    let world = World::new();
    world.install();
    let plugin = world.plugin();
    write(&plugin.join("old/gone.luau"), "-- gone\n");
    world.record_also(&["old/gone.luau"]);

    let output = world.noctalia("install");

    assert_eq!(
        output,
        Output::of(
            0,
            &installation(&plugin, &removed(&plugin, "old/gone.luau"))
        )
    );
    assert!(!plugin.join("old").exists());
    assert_installed(&world);
}

#[test]
fn another_directory_is_refused_with_nothing_changed() {
    for (name, content) in [
        ("plugin.toml", "id = \"example/other\"\n"),
        ("plugin.toml", "name = \"A plugin without an id\"\n"),
        ("plugin.toml", "not a manifest ["),
        ("notes.txt", "a file and no manifest\n"),
    ] {
        let world = World::new();
        write(&world.plugin().join(name), content);
        let before = world.tree();
        let message = format!(
            "{} holds another plugin; nothing was changed.",
            world.plugin().display()
        );

        assert_eq!(world.noctalia("install"), refused(&message), "{content}");
        assert_eq!(world.noctalia("uninstall"), refused(&message), "{content}");
        assert_eq!(
            world.noctalia("status"),
            Output::of(0, NOT_INSTALLED),
            "{content}"
        );
        assert_eq!(world.tree(), before, "{content}");
    }
}

#[test]
fn a_plugin_directory_that_is_a_link_or_a_file_is_refused() {
    let linked = World::new();
    linked.install();
    let elsewhere = linked.plugins().join("elsewhere");
    fs::rename(linked.plugin(), &elsewhere).expect("the installation moves");
    symlink(&elsewhere, linked.plugin()).expect("a link");
    let file = World::new();
    write(&file.plugin(), "no directory\n");

    for world in [linked, file] {
        let before = world.tree();
        let message = format!(
            "{} holds another plugin; nothing was changed.",
            world.plugin().display()
        );

        assert_eq!(world.noctalia("install"), refused(&message));
        assert_eq!(world.noctalia("uninstall"), refused(&message));
        assert_eq!(world.tree(), before);
    }
}

#[test]
fn a_linked_directory_inside_the_plugin_is_not_written_through() {
    let world = World::new();
    world.install();
    let translations = world.plugin().join("translations");
    let elsewhere = world.data.path().join("elsewhere");
    fs::rename(&translations, &elsewhere).expect("the directory moves");
    symlink(&elsewhere, &translations).expect("a link");
    let before = world.tree();

    assert_eq!(
        world.noctalia("install"),
        refused(&format!(
            "{} is a symbolic link; nothing was changed.",
            translations.display()
        ))
    );
    assert_eq!(world.tree(), before);
}

#[test]
fn a_recorded_path_that_leads_outside_is_left_alone() {
    let world = World::new();
    world.install();
    let neighbour = world.plugins().join("keep.txt");
    write(&neighbour, "keep\n");
    let distant = world.data.path().join("distant/keep.txt");
    write(&distant, "keep\n");
    symlink(
        distant.parent().expect("a directory above"),
        world.plugin().join("link"),
    )
    .expect("a link");
    let absolute = distant.to_str().expect("a UTF-8 path");
    let recorded = ["../keep.txt", absolute, "link/keep.txt"];
    let said: String = recorded.iter().map(|&name| left_outside(name)).collect();

    world.record_also(&recorded);
    let output = world.noctalia("install");

    assert_eq!(output, Output::of(0, &installation(&world.plugin(), &said)));
    world.record_also(&recorded);
    let output = world.noctalia("uninstall");

    assert!(output.success(), "{output:?}");
    assert!(output.stdout.contains(&said), "{output:?}");
    assert_eq!(fs::read_to_string(neighbour).expect("it stays"), "keep\n");
    assert_eq!(fs::read_to_string(distant).expect("it stays"), "keep\n");
}

#[test]
fn status_has_its_three_answers_and_writes_nothing() {
    let world = World::new();

    assert_eq!(world.noctalia("status"), Output::of(0, NOT_INSTALLED));
    assert_eq!(world.tree(), BTreeMap::new());

    world.install();
    let before = world.tree();
    assert_eq!(
        world.noctalia("status"),
        Output::of(
            0,
            &format!("Installed, version {VERSION}, the one this agent-board carries.\n")
        )
    );
    assert_eq!(world.tree(), before);

    let mut record = world.record();
    record["version"] = json!("0.0.1");
    write(&world.plugin().join("installed.json"), &record.to_string());
    let before = world.tree();
    assert_eq!(
        world.noctalia("status"),
        Output::of(
            0,
            &format!(
                "Installed, version 0.0.1; this agent-board carries {VERSION}. Run: agent-board \
                 noctalia install\n"
            )
        )
    );
    assert_eq!(world.tree(), before);
}

/// What `uninstall` prints for the files of an installation: the manifest goes last.
fn removal(plugin: &Path) -> String {
    FILES
        .iter()
        .map(|file| file.path)
        .filter(|&path| path != "plugin.toml")
        .chain(["installed.json", "plugin.toml"])
        .map(|file| removed(plugin, file))
        .collect()
}

#[test]
fn uninstall_removes_the_files_and_the_directory() {
    let world = World::new();
    world.install();

    let output = world.noctalia("uninstall");

    assert_eq!(
        output,
        Output::of(
            0,
            &format!("{}{}", removal(&world.plugin()), steps_after_uninstall())
        )
    );
    assert!(!world.plugin().exists());
    assert!(world.plugins().is_dir());
    assert_eq!(world.noctalia("uninstall"), Output::of(0, NOT_INSTALLED));
}

#[test]
fn uninstall_keeps_a_file_it_does_not_know() {
    let world = World::new();
    world.install();
    let own = world.plugin().join("notes.txt");
    write(&own, "mine\n");

    let output = world.noctalia("uninstall");

    let left = format!(
        "Left {} alone: it is not a file of this plugin.\n",
        own.display()
    );
    assert_eq!(
        output,
        Output::of(
            0,
            &format!(
                "{}{left}{}",
                removal(&world.plugin()),
                steps_after_uninstall()
            )
        )
    );
    let remaining: Vec<PathBuf> = fs::read_dir(world.plugin())
        .expect("the directory stays")
        .map(|entry| entry.expect("an entry").path())
        .collect();
    assert_eq!(remaining, [own]);
}

#[test]
fn the_verbs_that_write_are_refused_in_a_cage() {
    let world = World::new();
    world.install();
    let before = world.tree();
    let data = world.data.path().to_str().expect("a UTF-8 path");
    let in_cage = |verb: &str| {
        world.board.sb_with(
            &["noctalia", verb, "--data-dir", data],
            "",
            &[("AGENT_CAGE", "1")],
        )
    };

    for verb in ["install", "uninstall"] {
        assert_eq!(
            in_cage(verb),
            refused(&format!(
                "agent-board: noctalia {verb}: this runs on the host, not inside a cage: it \
                 changes the plugins of your desktop; run it in a terminal on the host"
            ))
        );
    }
    assert!(in_cage("status").success());
    assert_eq!(world.tree(), before);
}
