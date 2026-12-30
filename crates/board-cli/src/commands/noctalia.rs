//! The `noctalia` command: the files of the bar widget in the directory where Noctalia finds
//! plugins placed by hand. It writes and removes files only and runs no program; turning the plugin
//! on and putting it on a bar stay with the user.

use std::collections::BTreeSet;
use std::env;
use std::fs::{self, Permissions};
use std::io;
use std::os::unix::fs::PermissionsExt as _;
use std::path::{Component, Path, PathBuf};
use std::process::ExitCode;

use board_noctalia::{DIRECTORY, FILES, PLUGIN_ID, VERSION};
use clap::{Args, Subcommand};
use serde::{Deserialize, Serialize};

use crate::commands::running_server::printable;
use crate::commands::{Failure, help, refuse_in_cage};
use crate::install::InstallError;
use crate::install::text_file::{self, NEW_FILE_MODE};

const MANIFEST: &str = "plugin.toml";
/// Written by `install` beside the plugin's files; the bar widget reads the program and the version
/// from it.
const RECORD: &str = "installed.json";
const NOT_INSTALLED: &str = "Not installed.";
const CAGE_REASON: &str = "it changes the plugins of your desktop";

/// What `agent-board noctalia` is asked to do.
#[derive(Debug, PartialEq, Eq, Subcommand)]
pub enum Verb {
    /// Write the files of the bar widget, or bring them up to date
    Install(Location),
    /// Say whether they are installed, and in which version
    Status(Location),
    /// Remove the files of the bar widget
    Uninstall(Location),
}

#[derive(Debug, PartialEq, Eq, Args)]
pub struct Location {
    #[arg(long, value_name = "directory", help = help::NOCTALIA_DATA_DIR_HELP)]
    data_dir: Option<PathBuf>,
}

impl Location {
    fn plugin_directory(self) -> Result<PathBuf, Failure> {
        let data = match self.data_dir {
            Some(data) => data,
            None => default_data_directory()?,
        };
        Ok(data.join("noctalia/plugins").join(DIRECTORY))
    }
}

fn default_data_directory() -> Result<PathBuf, Failure> {
    let absolute = |name: &str| {
        env::var_os(name)
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
    };
    absolute("XDG_DATA_HOME")
        .or_else(|| absolute("HOME").map(|home| home.join(".local/share")))
        .ok_or_else(|| Failure::new(InstallError::UnknownHome.to_string()))
}

/// What is where the plugin's directory goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Found {
    /// Nothing, or an empty directory.
    Nothing,
    /// A directory whose manifest names this plugin.
    ThisPlugin,
    /// Anything else, which is left as it is.
    SomethingElse,
}

/// The content of [`RECORD`].
#[derive(Serialize, Deserialize)]
struct Record {
    binary: String,
    version: String,
    #[serde(default)]
    files: Vec<String>,
}

/// Runs a verb of `noctalia`.
///
/// # Errors
///
/// Fails inside a cage for the verbs that write, without a data directory, and when a file cannot
/// be read, written or removed.
pub fn run(verb: Verb) -> Result<ExitCode, Failure> {
    match verb {
        Verb::Install(location) => {
            refuse_in_cage("noctalia install", CAGE_REASON)?;
            install(&location.plugin_directory()?)
        }
        Verb::Status(location) => status(&location.plugin_directory()?),
        Verb::Uninstall(location) => {
            refuse_in_cage("noctalia uninstall", CAGE_REASON)?;
            uninstall(&location.plugin_directory()?)
        }
    }
}

fn install(directory: &Path) -> Result<ExitCode, Failure> {
    if find(directory).map_err(failed)? == Found::SomethingElse {
        return Ok(refuse(directory));
    }
    // A link among the plugin's own directories would take the writes somewhere else.
    if let Some(link) = linked_directory(directory).map_err(failed)? {
        eprintln!(
            "{} is a symbolic link; nothing was changed.",
            link.display()
        );
        return Ok(ExitCode::FAILURE);
    }
    let binary = env::current_exe()
        .map_err(|error| Failure::new(format!("cannot tell where this program is: {error}")))?
        .into_os_string()
        .into_string()
        .map_err(|_| Failure::new("the path of this program is not valid UTF-8"))?;
    let earlier = read_record(directory).map_or_else(Vec::new, |record| record.files);

    // The manifest goes first: with it, a directory left half written is still this plugin's.
    let mut files: Vec<_> = FILES.iter().collect();
    files.sort_by_key(|file| file.path != MANIFEST);
    for file in files {
        write(&directory.join(file.path), file.content)?;
    }
    remove_dropped(directory, &earlier)?;
    let record = Record {
        binary,
        version: VERSION.to_owned(),
        files: FILES.iter().map(|file| file.path.to_owned()).collect(),
    };
    let mut text = serde_json::to_string_pretty(&record)
        .map_err(|error| Failure::new(format!("cannot write {RECORD}: {error}")))?;
    text.push('\n');
    write(&directory.join(RECORD), text.as_bytes())?;
    print!("{}", help::noctalia_steps_after_install());
    Ok(ExitCode::SUCCESS)
}

fn status(directory: &Path) -> Result<ExitCode, Failure> {
    let record = match find(directory).map_err(failed)? {
        Found::ThisPlugin => read_record(directory),
        Found::Nothing | Found::SomethingElse => None,
    };
    match record {
        None => println!("{NOT_INSTALLED}"),
        Some(record) if record.version == VERSION => {
            println!("Installed, version {VERSION}, the one this agent-board carries.");
        }
        Some(record) => println!(
            "Installed, version {}; this agent-board carries {VERSION}. Run: agent-board \
             noctalia install",
            printable(&record.version)
        ),
    }
    Ok(ExitCode::SUCCESS)
}

fn uninstall(directory: &Path) -> Result<ExitCode, Failure> {
    match find(directory).map_err(failed)? {
        Found::Nothing => {
            println!("{NOT_INSTALLED}");
            return Ok(ExitCode::SUCCESS);
        }
        Found::SomethingElse => return Ok(refuse(directory)),
        Found::ThisPlugin => {}
    }
    let recorded = read_record(directory).map_or_else(Vec::new, |record| record.files);
    let carried = FILES.iter().map(|file| file.path);
    let mut names: Vec<&str> = carried
        .chain(recorded.iter().map(String::as_str))
        .chain([RECORD])
        .collect();
    // The manifest goes last: until then an interrupted removal can be run again.
    names.retain(|&name| name != MANIFEST);
    names.push(MANIFEST);

    let mut directories = BTreeSet::new();
    let mut listed = BTreeSet::new();
    for name in names {
        if listed.insert(Path::new(name)) {
            remove(directory, name, &mut directories)?;
        }
    }
    remove_empty(directory, &directories)?;
    say_what_stays(directory).map_err(failed)?;
    if text_file::if_there(fs::read_dir(directory))
        .map_err(InstallError::io("read", directory))
        .map_err(failed)?
        .is_some_and(|mut entries| entries.next().is_none())
    {
        remove_directory(directory)?;
    }
    print!("{}", help::noctalia_steps_after_uninstall());
    Ok(ExitCode::SUCCESS)
}

#[allow(
    clippy::needless_pass_by_value,
    reason = "it is what `map_err` hands over"
)]
fn failed(error: InstallError) -> Failure {
    Failure::new(error.to_string())
}

fn refuse(directory: &Path) -> ExitCode {
    eprintln!(
        "{} holds another plugin; nothing was changed.",
        directory.display()
    );
    ExitCode::FAILURE
}

fn find(directory: &Path) -> Result<Found, InstallError> {
    let inspect = InstallError::io("inspect", directory);
    let Some(metadata) = text_file::if_there(fs::symlink_metadata(directory)).map_err(inspect)?
    else {
        return Ok(Found::Nothing);
    };
    if !metadata.is_dir() {
        return Ok(Found::SomethingElse);
    }
    match fs::read_to_string(directory.join(MANIFEST)) {
        Ok(manifest) if board_noctalia::id_of(&manifest).as_deref() == Some(PLUGIN_ID) => {
            Ok(Found::ThisPlugin)
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            let mut entries =
                fs::read_dir(directory).map_err(InstallError::io("read", directory))?;
            Ok(if entries.next().is_none() {
                Found::Nothing
            } else {
                Found::SomethingElse
            })
        }
        _ => Ok(Found::SomethingElse),
    }
}

/// The first directory inside the plugin's, on the way to a file it gets, that is a symbolic link.
fn linked_directory(directory: &Path) -> Result<Option<PathBuf>, InstallError> {
    for file in FILES {
        for inner in directories_of(Path::new(file.path)) {
            let path = directory.join(inner);
            if is_link(&path)? {
                return Ok(Some(path));
            }
        }
    }
    Ok(None)
}

/// The directories a relative path goes through, deepest first.
fn directories_of(relative: &Path) -> impl Iterator<Item = &Path> {
    relative
        .ancestors()
        .skip(1)
        .filter(|path| !path.as_os_str().is_empty())
}

fn is_link(path: &Path) -> Result<bool, InstallError> {
    text_file::if_there(fs::symlink_metadata(path))
        .map(|metadata| metadata.is_some_and(|metadata| metadata.is_symlink()))
        .map_err(InstallError::io("inspect", path))
}

/// Whether `name`, which may come from [`RECORD`] and so is only data, names something that may be
/// removed: a relative path that stays inside the plugin's directory and meets no symbolic link.
fn is_inside(directory: &Path, name: &str) -> Result<bool, InstallError> {
    let relative = Path::new(name);
    let plain = relative
        .components()
        .all(|component| matches!(component, Component::Normal(_)));
    if name.is_empty() || !plain {
        return Ok(false);
    }
    for part in relative.ancestors() {
        if !part.as_os_str().is_empty() && is_link(&directory.join(part))? {
            return Ok(false);
        }
    }
    Ok(true)
}

/// The record of an earlier installation, if there is one that can be read.
fn read_record(directory: &Path) -> Option<Record> {
    let text = text_file::read(&directory.join(RECORD)).ok().flatten()?;
    serde_json::from_str(&text).ok()
}

fn write(path: &Path, content: &[u8]) -> Result<(), Failure> {
    text_file::put(path, content, Permissions::from_mode(NEW_FILE_MODE)).map_err(failed)?;
    println!("Wrote {}", path.display());
    Ok(())
}

/// Removes what an earlier installation recorded and this program no longer carries.
fn remove_dropped(directory: &Path, earlier: &[String]) -> Result<(), Failure> {
    let carried: BTreeSet<&Path> = FILES
        .iter()
        .map(|file| Path::new(file.path))
        .chain([Path::new(RECORD)])
        .collect();
    let mut directories = BTreeSet::new();
    for name in earlier {
        if !carried.contains(Path::new(name)) {
            remove(directory, name, &mut directories)?;
        }
    }
    remove_empty(directory, &directories)
}

/// Removes the file `name` of the plugin's directory, if it is there and may be removed, and notes
/// the directories it was in.
fn remove(
    directory: &Path,
    name: &str,
    directories: &mut BTreeSet<PathBuf>,
) -> Result<(), Failure> {
    if !is_inside(directory, name).map_err(failed)? {
        println!(
            "Left {} alone: it is not a file inside the plugin's directory.",
            printable(name)
        );
        return Ok(());
    }
    directories.extend(directories_of(Path::new(name)).map(Path::to_owned));
    let path = directory.join(name);
    let metadata = text_file::if_there(fs::symlink_metadata(&path))
        .map_err(InstallError::io("inspect", &path))
        .map_err(failed)?;
    if metadata.is_none_or(|metadata| metadata.is_dir()) {
        return Ok(());
    }
    fs::remove_file(&path)
        .map_err(InstallError::io("remove", &path))
        .map_err(failed)?;
    text_file::sync_entry(&path).map_err(failed)?;
    println!("Removed {}", path.display());
    Ok(())
}

/// Removes those of the plugin's own `directories` that hold nothing.
fn remove_empty(directory: &Path, directories: &BTreeSet<PathBuf>) -> Result<(), Failure> {
    // In reverse order a directory comes before the one that holds it.
    for inner in directories.iter().rev() {
        let path = directory.join(inner);
        match fs::remove_dir(&path) {
            Ok(()) => text_file::sync_entry(&path).map_err(failed)?,
            Err(error)
                if matches!(
                    error.kind(),
                    io::ErrorKind::NotFound | io::ErrorKind::DirectoryNotEmpty
                ) => {}
            Err(error) => return Err(failed(InstallError::io("remove", &path)(error))),
        }
    }
    Ok(())
}

fn remove_directory(directory: &Path) -> Result<(), Failure> {
    fs::remove_dir(directory)
        .map_err(InstallError::io("remove", directory))
        .map_err(failed)?;
    text_file::sync_entry(directory).map_err(failed)
}

/// Names each file that is still in `directory`, and each empty directory, none of which this
/// program knows.
fn say_what_stays(directory: &Path) -> Result<(), InstallError> {
    let read = InstallError::io("read", directory);
    let mut entries = fs::read_dir(directory)
        .and_then(Iterator::collect::<io::Result<Vec<_>>>)
        .map_err(read)?;
    entries.sort_by_key(fs::DirEntry::file_name);
    for entry in entries {
        let path = entry.path();
        let is_directory = entry
            .file_type()
            .map_err(InstallError::io("inspect", &path))?
            .is_dir();
        let holds_something = is_directory
            && fs::read_dir(&path)
                .map_err(InstallError::io("read", &path))?
                .next()
                .is_some();
        if holds_something {
            say_what_stays(&path)?;
        } else {
            println!(
                "Left {} alone: it is not a file of this plugin.",
                path.display()
            );
        }
    }
    Ok(())
}
