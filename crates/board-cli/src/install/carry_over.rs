//! Carrying an install that still goes by its old name over to the new one.
//!
//! The work is a list of parts, each of which looks first whether it is done already, so that a
//! run that was interrupted anywhere is finished by the next one. Only the marker, written last,
//! says that nothing is left to do; no directory's mere existence does.

use std::fs::{self, DirBuilder, File};
use std::io;
use std::os::unix::fs::{DirBuilderExt as _, symlink};
use std::path::{Path, PathBuf};
use std::time::Duration;

use board_core::config::{self, BOARD_NAME};
use board_core::forwarding::{self, OLD_BOARD_NAME};
use board_core::settings::Settings;
use board_core::store::Store;
use jiff::Timestamp;

use super::service::{self, systemctl_failed};
use super::{Action, InstallContext, InstallError, deploy_watch, service_files, text_file};
use crate::client;
use crate::env_file::{self, EnvFile};
use crate::service::Service;
use crate::state_lock::{self, StateLockError};

/// What the directories holding the copies of a run are called, up to the time of the run.
const COPIES_PREFIX: &str = "agent-board-before-";
const DEPLOY_WATCH_COPY: &str = "deploy-watch-support.py";
const MARKER_TEXT: &str = "\
This board install goes by the name agent-board. `agent-board install` wrote this file when nothing
was left to carry over from the old name; without it, it would look for that again.
";

type Part<'a> = fn(&mut CarryOver<'a>) -> Result<Vec<Action>, InstallError>;

/// Carries the install of `ctx` over, unless the marker says that this is done; then it returns
/// `None`. Otherwise it returns the lock that keeps every server off the state directory, to be
/// held until the service is started.
///
/// # Errors
///
/// Fails before anything is changed when it cannot tell which directory holds the board's state,
/// or when no unit can be written; afterwards with the error of the first part that fails, the
/// parts before it staying done.
pub(super) fn run(
    ctx: &InstallContext,
    report: &mut impl FnMut(&Action),
) -> Result<Option<File>, InstallError> {
    if forwarding::carried_over_marker(&ctx.home).exists() {
        return Ok(None);
    }
    let mut carry_over = CarryOver::prepare(ctx)?;
    carry_over.run_parts(&CarryOver::PARTS, report)?;
    Ok(carry_over.server_lock)
}

struct CarryOver<'a> {
    ctx: &'a InstallContext,
    old_state: PathBuf,
    new_state: PathBuf,
    old_env_file: PathBuf,
    new_env_file: PathBuf,
    /// The state directory when the user put it somewhere else than an install does. It stays
    /// there.
    chosen_state: Option<PathBuf>,
    /// Whether no install had a state directory before this run, under either name.
    is_first_install: bool,
    /// The directory with this run's copies, once there was something to put into it.
    copies: Option<PathBuf>,
    server_lock: Option<File>,
    lock_limit: Duration,
}

impl<'a> CarryOver<'a> {
    /// The copies come before any change. The lock on the state directory is held from
    /// [`CarryOver::take_server_lock`] on, so that no server writes to a directory that is being
    /// renamed, whoever starts one.
    const PARTS: [Part<'a>; 13] = [
        Self::copy_originals,
        Self::remove_old_unit,
        Self::stop_server,
        Self::take_server_lock,
        Self::set_other_state_directory_aside,
        Self::remove_stale_marker,
        Self::rename_settings,
        Self::repoint_deploy_watch,
        Self::rename_state_directory,
        Self::link_old_state_directory,
        Self::remove_old_env_file,
        Self::write_unit,
        Self::write_marker,
    ];

    /// Finds out what there is and refuses what cannot be carried over. Changes nothing.
    fn prepare(ctx: &'a InstallContext) -> Result<Self, InstallError> {
        let old_state = ctx.claude_dir().join(OLD_BOARD_NAME);
        let new_state = ctx.claude_dir().join(BOARD_NAME);
        let old_env_file = ctx.env_file_path_of(OLD_BOARD_NAME);
        let new_env_file = ctx.env_file_path_of(BOARD_NAME);
        let chosen_state = chosen_state(
            ctx,
            &old_state,
            &new_state,
            [old_env_file.as_path(), new_env_file.as_path()],
        )?;
        service_files::unit_text(&ctx.repo_root, &new_env_file)?;
        if chosen_state.is_none() {
            if is_real_directory(&old_state) {
                if holds_boards(&old_state)? && holds_boards(&new_state)? {
                    return Err(InstallError::TwoStateDirectories {
                        old: old_state,
                        new: new_state,
                    });
                }
            } else if is_there(&old_state) && !is_link_to(&old_state, &new_state) {
                return Err(InstallError::OldStatePathTaken {
                    old: old_state,
                    new: new_state,
                });
            }
        }
        Ok(Self {
            ctx,
            is_first_install: !is_there(&old_state) && !is_there(&new_state),
            old_state,
            new_state,
            old_env_file,
            new_env_file,
            chosen_state,
            copies: None,
            server_lock: None,
            lock_limit: service::STOP_LIMIT,
        })
    }

    fn run_parts(
        &mut self,
        parts: &[Part<'a>],
        report: &mut impl FnMut(&Action),
    ) -> Result<(), InstallError> {
        for part in parts {
            let actions = part(self).map_err(|source| InstallError::CarryOverStopped {
                source: Box::new(source),
            })?;
            actions.iter().for_each(&mut *report);
        }
        Ok(())
    }

    fn copy_originals(&mut self) -> Result<Vec<Action>, InstallError> {
        let old_unit = self.ctx.unit_path_of(OLD_BOARD_NAME);
        let mut originals = vec![
            (self.old_env_file.clone(), format!("{OLD_BOARD_NAME}.env")),
            (old_unit, old_service().name().to_owned()),
        ];
        if deploy_watch::is_outdated(self.ctx, self.previous_checkout()?.as_deref())? {
            originals.push((
                self.ctx.deploy_watch_test_support_path(),
                DEPLOY_WATCH_COPY.to_owned(),
            ));
        }
        let mut files = Vec::new();
        for (original, name) in originals {
            if let Some((content, permissions)) = text_file::read_bytes(&original)? {
                let copy = self.copies_directory()?.join(name);
                text_file::put(&copy, &content, permissions)?;
                files.push(original);
            }
        }
        Ok(match &self.copies {
            Some(directory) => vec![Action::OriginalsCopied {
                files,
                directory: directory.clone(),
            }],
            None => Vec::new(),
        })
    }

    fn remove_old_unit(&mut self) -> Result<Vec<Action>, InstallError> {
        let unit = old_service();
        let path = self.ctx.unit_path_of(OLD_BOARD_NAME);
        let systemctl = &self.ctx.systemctl;
        let was_active = self.stop_if_active(&unit)?;
        let was_enabled = systemctl
            .is_enabled(&unit)
            .map_err(systemctl_failed(format!("is-enabled --quiet {unit}")))?;
        if was_enabled {
            systemctl
                .disable(&unit)
                .map_err(systemctl_failed(format!("disable {unit}")))?;
        }
        let was_there = remove_file(&path)?;
        if was_there {
            systemctl
                .daemon_reload()
                .map_err(systemctl_failed("daemon-reload".to_owned()))?;
            // A client may have started it again while its file was still there.
            self.stop_if_active(&unit)?;
        }
        Ok(if was_active || was_enabled || was_there {
            vec![Action::OldUnitRemoved { unit, path }]
        } else {
            Vec::new()
        })
    }

    fn stop_server(&mut self) -> Result<Vec<Action>, InstallError> {
        let mut actions = Vec::new();
        // The new unit runs already where the marker was lost, and would bring its server back
        // after a shutdown request.
        let unit = Service::of_name(BOARD_NAME);
        if self.stop_if_active(&unit)? {
            actions.push(Action::ServiceStopped { unit });
        }
        let port = self.ctx.port;
        if client::is_board_server(port) {
            service::stop_foreign_server(self.ctx, service::STOP_LIMIT)?;
            actions.push(Action::ForeignServerStopped { port });
        }
        Ok(actions)
    }

    fn take_server_lock(&mut self) -> Result<Vec<Action>, InstallError> {
        let state_dir = self.state_directory()?;
        let mut taken = None;
        service::wait_until(self.lock_limit, || match state_lock::acquire(&state_dir) {
            Err(StateLockError::InUse { .. }) => false,
            result => {
                taken = Some(result);
                true
            }
        });
        let lock = taken.ok_or(InstallError::ServerLockHeld { state_dir })??;
        self.server_lock = Some(lock);
        Ok(Vec::new())
    }

    /// Makes room for the rename when both state directories are there. At most one of them holds
    /// boards, and that one is the board's.
    fn set_other_state_directory_aside(&mut self) -> Result<Vec<Action>, InstallError> {
        if self.chosen_state.is_some() || !is_real_directory(&self.old_state) {
            return Ok(Vec::new());
        }
        let (other, name) = if self.state_directory()? == self.old_state {
            (self.new_state.clone(), BOARD_NAME)
        } else {
            (self.old_state.clone(), OLD_BOARD_NAME)
        };
        if !is_there(&other) {
            return Ok(Vec::new());
        }
        let aside = self.copies_directory()?.join(name);
        rename(&other, &aside)?;
        Ok(vec![Action::StateDirectorySetAside {
            from: other,
            to: aside,
        }])
    }

    /// Going back to the old name moves the marker along with the state directory. Renamed again
    /// with it, it would make an unfinished run look finished.
    fn remove_stale_marker(&mut self) -> Result<Vec<Action>, InstallError> {
        if !is_real_directory(&self.old_state) {
            return Ok(Vec::new());
        }
        let marker = forwarding::carried_over_marker(&self.ctx.home);
        let Some(name) = marker.file_name() else {
            return Ok(Vec::new());
        };
        let path = self.old_state.join(name);
        Ok(if remove_file(&path)? {
            vec![Action::StaleMarkerRemoved { path }]
        } else {
            Vec::new()
        })
    }

    fn rename_settings(&mut self) -> Result<Vec<Action>, InstallError> {
        let Some((content, permissions)) = text_file::read_bytes(&self.old_env_file)? else {
            return Ok(Vec::new());
        };
        let renamed = env_file::with_new_names(&content);
        text_file::put(&self.new_env_file, &renamed, permissions)?;
        Ok(vec![Action::SettingsRenamed {
            from: self.old_env_file.clone(),
            to: self.new_env_file.clone(),
        }])
    }

    fn repoint_deploy_watch(&mut self) -> Result<Vec<Action>, InstallError> {
        deploy_watch::repoint_from(self.ctx, self.previous_checkout()?.as_deref())
    }

    fn rename_state_directory(&mut self) -> Result<Vec<Action>, InstallError> {
        if self.chosen_state.is_some() || !is_real_directory(&self.old_state) {
            return Ok(Vec::new());
        }
        rename(&self.old_state, &self.new_state)?;
        Ok(vec![Action::StateDirectoryRenamed {
            from: self.old_state.clone(),
            to: self.new_state.clone(),
        }])
    }

    /// Sessions that were given the old path keep finding their files through the link.
    fn link_old_state_directory(&mut self) -> Result<Vec<Action>, InstallError> {
        if self.chosen_state.is_some()
            || self.is_first_install
            || is_link_to(&self.old_state, &self.new_state)
        {
            return Ok(Vec::new());
        }
        symlink(BOARD_NAME, &self.old_state)
            .map_err(InstallError::io("make a link at", &self.old_state))?;
        text_file::sync_entry(&self.old_state)?;
        Ok(vec![Action::OldStateDirectoryLinked {
            link: self.old_state.clone(),
            target: self.new_state.clone(),
        }])
    }

    fn remove_old_env_file(&mut self) -> Result<Vec<Action>, InstallError> {
        let path = self.old_env_file.clone();
        if !remove_file(&path)? {
            return Ok(Vec::new());
        }
        if let Some(directory) = path.parent() {
            match fs::remove_dir(directory) {
                Ok(()) => text_file::sync_entry(directory)?,
                Err(error) if error.kind() == io::ErrorKind::DirectoryNotEmpty => {}
                Err(error) => return Err(InstallError::io("remove", directory)(error)),
            }
        }
        Ok(vec![Action::OldEnvFileRemoved { path }])
    }

    fn write_unit(&mut self) -> Result<Vec<Action>, InstallError> {
        service_files::install_named(self.ctx, BOARD_NAME)
    }

    fn write_marker(&mut self) -> Result<Vec<Action>, InstallError> {
        let path = forwarding::carried_over_marker(&self.ctx.home);
        text_file::write(&path, MARKER_TEXT)?;
        Ok(vec![Action::CarriedOver { marker: path }])
    }

    /// The directory that holds the board's state right now.
    fn state_directory(&self) -> Result<PathBuf, InstallError> {
        if let Some(chosen) = &self.chosen_state {
            return Ok(chosen.clone());
        }
        let is_old = is_real_directory(&self.old_state)
            && (holds_boards(&self.old_state)? || !holds_boards(&self.new_state)?);
        Ok(if is_old {
            self.old_state.clone()
        } else {
            self.new_state.clone()
        })
    }

    /// The directory for this run's copies, a new one for every run, so that the copies of a run
    /// that was interrupted stay as they are.
    fn copies_directory(&mut self) -> Result<PathBuf, InstallError> {
        if let Some(directory) = &self.copies {
            return Ok(directory.clone());
        }
        let time = Timestamp::now().strftime("%Y%m%dT%H%M%SZ").to_string();
        let mut directory = self.ctx.claude_dir().join(format!("{COPIES_PREFIX}{time}"));
        let mut number = 1;
        // The copies hold settings, which are nobody else's to read.
        while let Err(error) = DirBuilder::new().mode(0o700).create(&directory) {
            if error.kind() != io::ErrorKind::AlreadyExists {
                return Err(InstallError::io("create", &directory)(error));
            }
            number += 1;
            directory.set_file_name(format!("{COPIES_PREFIX}{time}-{number:03}"));
        }
        text_file::sync_entry(&directory)?;
        self.copies = Some(directory.clone());
        Ok(directory)
    }

    /// Where the checkout was when the old unit was written, read from the unit or, once that is
    /// removed, from its newest copy.
    fn previous_checkout(&self) -> Result<Option<PathBuf>, InstallError> {
        let installed = self.ctx.unit_path_of(OLD_BOARD_NAME);
        let copies = self
            .copies_directories()?
            .into_iter()
            .rev()
            .map(|directory| directory.join(old_service().name()));
        for path in std::iter::once(installed).chain(copies) {
            if let Some((unit, _)) = text_file::read_bytes(&path)? {
                return Ok(checkout_of_unit(&String::from_utf8_lossy(&unit)));
            }
        }
        Ok(None)
    }

    /// The directories with the copies of every run, the oldest first.
    fn copies_directories(&self) -> Result<Vec<PathBuf>, InstallError> {
        let parent = self.ctx.claude_dir();
        let entries = text_file::if_there(fs::read_dir(&parent))
            .and_then(|entries| {
                entries
                    .into_iter()
                    .flatten()
                    .collect::<io::Result<Vec<_>>>()
            })
            .map_err(InstallError::io("read", &parent))?;
        let mut directories: Vec<PathBuf> = entries
            .into_iter()
            .filter(|entry| {
                entry
                    .file_name()
                    .to_str()
                    .is_some_and(|name| name.starts_with(COPIES_PREFIX))
            })
            .map(|entry| entry.path())
            .collect();
        directories.sort();
        Ok(directories)
    }

    /// Stops `unit` if it is active, and tells whether it was.
    fn stop_if_active(&self, unit: &Service) -> Result<bool, InstallError> {
        let systemctl = &self.ctx.systemctl;
        let is_active = systemctl
            .is_active(unit)
            .map_err(systemctl_failed(format!("is-active --quiet {unit}")))?;
        if is_active {
            systemctl
                .stop(unit)
                .map_err(systemctl_failed(format!("stop {unit}")))?;
        }
        Ok(is_active)
    }
}

/// The state directory the user set, in the first of `env_files` that exists or in the
/// environment, unless it is one of the two an install has by itself.
fn chosen_state(
    ctx: &InstallContext,
    old_state: &Path,
    new_state: &Path,
    env_files: [&Path; 2],
) -> Result<Option<PathBuf>, InstallError> {
    let mut state = ctx.state_dir.clone();
    if let Some(path) = env_files.into_iter().find(|path| path.exists()) {
        let env_file = EnvFile::read(path).map_err(InstallError::io("read", path))?;
        if let Some(set) = Settings::new(|name| env_file.value(name)).value(config::STATE) {
            state = PathBuf::from(set);
        }
    }
    let resolved = fs::canonicalize(&state).ok();
    let is_an_installs = state == old_state
        || state == new_state
        || resolved.is_some()
            && [old_state, new_state]
                .into_iter()
                .filter(|path| is_real_directory(path))
                .any(|path| fs::canonicalize(path).ok() == resolved);
    Ok((!is_an_installs).then_some(state))
}

fn old_service() -> Service {
    Service::of_name(OLD_BOARD_NAME)
}

/// The checkout whose server the old unit `unit` runs.
fn checkout_of_unit(unit: &str) -> Option<PathBuf> {
    unit.lines().find_map(|line| {
        let root = line
            .strip_prefix("ExecStart=")?
            .strip_suffix(" serve")?
            .strip_suffix(OLD_BOARD_NAME)?
            .strip_suffix("/bin/")?;
        Some(PathBuf::from(root.replace("%%", "%")))
    })
}

fn is_there(path: &Path) -> bool {
    path.symlink_metadata().is_ok()
}

/// Whether `path` is a directory itself, not a link to one.
fn is_real_directory(path: &Path) -> bool {
    path.symlink_metadata()
        .is_ok_and(|metadata| metadata.is_dir())
}

/// Whether `link` is a link to `target`, which need not exist.
fn is_link_to(link: &Path, target: &Path) -> bool {
    let Ok(to) = fs::read_link(link) else {
        return false;
    };
    link.parent()
        .is_some_and(|directory| directory.join(to) == target)
        || fs::canonicalize(link).is_ok_and(|link| Some(link) == fs::canonicalize(target).ok())
}

fn holds_boards(state_dir: &Path) -> Result<bool, InstallError> {
    let boards = Store::new(state_dir).boards_dir();
    let holds = || -> io::Result<bool> {
        for entry in text_file::if_there(fs::read_dir(&boards))?
            .into_iter()
            .flatten()
        {
            if entry?
                .path()
                .extension()
                .is_some_and(|extension| extension == "json")
            {
                return Ok(true);
            }
        }
        Ok(false)
    };
    holds().map_err(InstallError::io("read", &boards))
}

/// Removes the file or link at `path`, and tells whether there was one.
fn remove_file(path: &Path) -> Result<bool, InstallError> {
    let removed = text_file::if_there(fs::remove_file(path))
        .map_err(InstallError::io("remove", path))?
        .is_some();
    if removed {
        text_file::sync_entry(path)?;
    }
    Ok(removed)
}

fn rename(from: &Path, to: &Path) -> Result<(), InstallError> {
    fs::rename(from, to).map_err(InstallError::io("rename", from))?;
    text_file::sync_entry(from)?;
    text_file::sync_entry(to)
}

#[cfg(test)]
mod tests;
