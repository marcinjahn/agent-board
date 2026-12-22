//! The umbriel placement: switch to the empty last workspace of the session output, spawn the
//! terminal there, find its window, and switch the desktop back.
//!
//! The only requests ever sent are `workspace-switch`, `spawn` and `window-focus`, the last one
//! only for the window that had the keyboard before. No window is ever moved, closed or resized.
//!
//! A screens-off start sends the spawn and then gives the focus back to the window that had it,
//! because umbriel moves the focus to the waiting window although no monitor shows it. It asks for
//! no workspace: while no monitor is powered, umbriel refuses every workspace request, and it lists
//! the spawned window on no workspace until a monitor comes on.

use std::collections::HashSet;
use std::ffi::OsString;
use std::path::PathBuf;
use std::thread;
use std::time::Instant;

use crate::umbriel::Umbriel;

use self::compositor::{Compositor, CompositorError, Output, Window, Workspace};
use super::{
    FallbackReason, Opened, Opening, OutputFallback, Placed, Placement, PlacementError,
    SessionWatch, SpawnFailure, StartKind, Stopped, Timings, WindowManagerFailure,
};
use crate::user_manager::UserEnvironment;

mod compositor;
#[cfg(test)]
mod tests;

/// Opens the terminal command through the `umbriel` window manager on a new last workspace of the
/// session output.
#[derive(Debug, Clone)]
pub struct UmbrielPlacement {
    program: PathBuf,
    timings: Timings,
}

impl UmbrielPlacement {
    /// A placement that runs `program`, the `umbriel` found on the desktop's `PATH`, with the
    /// given waits.
    #[must_use]
    pub fn new(program: impl Into<PathBuf>, timings: Timings) -> Self {
        Self {
            program: program.into(),
            timings,
        }
    }

    fn client(&self, environment: &UserEnvironment) -> Umbriel {
        Umbriel::in_environment(
            &self.program,
            environment
                .variables()
                .map(|(name, value)| (OsString::from(name), value.to_owned())),
            self.timings.request,
        )
    }
}

impl Placement for UmbrielPlacement {
    fn open(
        &self,
        opening: &Opening<'_>,
        watch: &mut dyn SessionWatch,
    ) -> Result<Opened, PlacementError> {
        place(
            &self.client(opening.environment),
            self.timings,
            opening,
            watch,
        )
    }

    fn start_kind(&self, environment: &UserEnvironment) -> Result<StartKind, WindowManagerFailure> {
        let outputs = Compositor::outputs(&self.client(environment)).map_err(|error| error.0)?;
        Ok(start_kind(&outputs))
    }
}

/// A screens-off start when some output is enabled and no enabled output is powered.
fn start_kind(outputs: &[Output]) -> StartKind {
    let mut enabled = outputs.iter().filter(|output| output.enabled).peekable();
    if enabled.peek().is_some() && enabled.all(|output| !output.powered) {
        StartKind::ScreensOff
    } else {
        StartKind::Ordinary
    }
}

/// What the desktop looked like before the placement changed it.
#[derive(Debug)]
struct Recorded {
    target: Shown,
    /// The output umbriel called focused, which is where the pointer was.
    focused_output: Option<Shown>,
    /// The window that had the keyboard.
    focused_window: Option<String>,
    /// Every window there was, by id.
    windows: HashSet<String>,
}

/// An output and the id of the workspace it showed.
#[derive(Debug)]
struct Shown {
    output: String,
    workspace: String,
}

impl Shown {
    fn of(output: &Output) -> Self {
        Self {
            output: output.name.clone(),
            workspace: output.active_workspace.clone(),
        }
    }
}

fn place(
    desktop: &impl Compositor,
    timings: Timings,
    opening: &Opening<'_>,
    watch: &mut dyn SessionWatch,
) -> Result<Opened, PlacementError> {
    let outputs = desktop.outputs().map_err(window_manager)?;
    match start_kind(&outputs) {
        StartKind::Ordinary => place_on_new_workspace(desktop, timings, &outputs, opening, watch),
        StartKind::ScreensOff => {
            place_waiting(desktop, timings, opening.command, watch).map(Into::into)
        }
    }
}

/// A screens-off start: the terminal is spawned, its window found, and the keyboard given back
/// to the window that had it, however the wait ended. No workspace is asked for, and the session
/// output plays no part, since every output is powered off.
fn place_waiting(
    desktop: &impl Compositor,
    timings: Timings,
    command: &str,
    watch: &mut dyn SessionWatch,
) -> Result<Placed, PlacementError> {
    let focused_window = desktop.focused_window();
    let before = window_ids(desktop)?;
    spawn(desktop, command)?;
    let found = session_window(desktop, timings, &before, watch);
    give_focus_back(desktop, focused_window.as_deref());
    let window = found?;
    Ok(if window.workspace.is_empty() {
        Placed::Waiting
    } else {
        elsewhere(desktop, window)
    })
}

/// An ordinary start: the window goes to a new last workspace of the session output when that
/// is enabled and powered, else of the focused output, and the desktop is switched back.
fn place_on_new_workspace(
    desktop: &impl Compositor,
    timings: Timings,
    outputs: &[Output],
    opening: &Opening<'_>,
    watch: &mut dyn SessionWatch,
) -> Result<Opened, PlacementError> {
    let workspaces = desktop.workspaces().map_err(window_manager)?;
    let enabled = || outputs.iter().filter(|output| output.enabled);
    let session_output = opening.session_output.map(|configured| {
        let lit = matching_output(&enabled().filter(|output| output.powered), configured);
        (configured, lit)
    });
    let target = session_output
        .and_then(|(_, lit)| lit)
        .or_else(|| {
            outputs
                .iter()
                .find(|output| output.focused && output.powered)
        })
        .ok_or(PlacementError::NoOutput)?;
    let fallback = match session_output {
        Some((configured, None)) => Some(OutputFallback {
            configured: configured.to_owned(),
            reason: if matching_output(&enabled(), configured).is_some() {
                FallbackReason::PoweredOff
            } else {
                FallbackReason::NotConnected
            },
            used: target.name.clone(),
            used_identity: target.config_name.clone(),
        }),
        _ => None,
    };
    let workspace = last_workspace(&workspaces, &target.name)
        .filter(|workspace| workspace.window_count == Some(0))
        .ok_or_else(|| PlacementError::NoEmptyWorkspace {
            output: target.name.clone(),
        })?;
    let recorded = Recorded {
        target: Shown::of(target),
        focused_output: outputs.iter().find(|output| output.focused).map(Shown::of),
        focused_window: desktop.focused_window(),
        windows: window_ids(desktop)?,
    };
    let switching = !(target.focused && target.active_workspace == workspace.id);

    let placing = Placing {
        desktop,
        timings,
        recorded: &recorded,
    };
    let placed = placing.switch_spawn_and_find(switching, target, workspace, opening, watch);
    placing.restore(switching);
    Ok(Opened {
        placed: placed?,
        fallback,
    })
}

/// Of `candidates`, the output that `configured` names, by its identity or else by its connector
/// name, either without regard to case. An identity match wins, so that a monitor named by its
/// identity is found even when another monitor took its old connector name.
fn matching_output<'a>(
    candidates: &(impl Iterator<Item = &'a Output> + Clone),
    configured: &str,
) -> Option<&'a Output> {
    let wanted = configured.to_lowercase();
    let names = |name: &str| name.to_lowercase() == wanted;
    candidates
        .clone()
        .find(|output| output.config_name.as_deref().is_some_and(names))
        .or_else(|| candidates.clone().find(|output| names(&output.name)))
}

/// The workspace with the highest index on `output`.
fn last_workspace<'a>(workspaces: &'a [Workspace], output: &str) -> Option<&'a Workspace> {
    workspaces
        .iter()
        .filter(|workspace| workspace.output == output)
        .max_by_key(|workspace| workspace.index)
}

fn window_manager(error: CompositorError) -> PlacementError {
    PlacementError::WindowManager(error.0)
}

/// The id of every window there is.
fn window_ids(desktop: &impl Compositor) -> Result<HashSet<String>, PlacementError> {
    Ok(desktop
        .windows()
        .map_err(window_manager)?
        .into_iter()
        .map(|window| window.id)
        .collect())
}

fn spawn(desktop: &impl Compositor, command: &str) -> Result<(), PlacementError> {
    desktop
        .spawn(command)
        .map_err(|error| PlacementError::Spawn(SpawnFailure::WindowManager(error.0)))
}

/// Gives the keyboard back to the window that had it, when there was one and it still exists. A
/// failure is logged and goes no further.
fn give_focus_back(desktop: &impl Compositor, focused_window: Option<&str>) {
    let Some(id) = focused_window else {
        return;
    };
    match desktop.windows() {
        Ok(windows) if windows.iter().any(|window| window.id == id) => {
            if let Err(error) = desktop.focus(id) {
                tracing::warn!("cannot give the focus back after a placement: {error}");
            }
        }
        Ok(_) => {}
        Err(error) => {
            tracing::warn!("cannot give the focus back after a placement: {error}");
        }
    }
}

/// Waits for a window that is not in `before` and belongs to the session host's process
/// ancestry.
fn session_window(
    desktop: &impl Compositor,
    timings: Timings,
    before: &HashSet<String>,
    watch: &mut dyn SessionWatch,
) -> Result<Window, PlacementError> {
    let spawned = Instant::now();
    let mut ancestry = None;
    let mut new_windows_seen = false;
    loop {
        match watch.session_host() {
            Ok(Some(up)) => ancestry = Some(up),
            Ok(None) => {}
            Err(Stopped) => return Err(PlacementError::Stopped),
        }
        let windows = desktop.windows().map_err(window_manager)?;
        let new_windows: Vec<Window> = windows
            .into_iter()
            .filter(|window| !before.contains(&window.id))
            .collect();
        new_windows_seen |= !new_windows.is_empty();
        if let Some(window) = ancestry
            .as_deref()
            .and_then(|ancestry| closest_window(new_windows, ancestry))
        {
            return Ok(window);
        }
        let remaining = timings.appear.saturating_sub(spawned.elapsed());
        if remaining.is_zero() {
            return Err(if ancestry.is_none() && new_windows_seen {
                PlacementError::SessionTimeout
            } else {
                PlacementError::WindowTimeout
            });
        }
        thread::sleep(timings.poll.min(remaining));
    }
}

/// Where a window that did not open on the new workspace is, by its workspace's name when that
/// can still be found.
fn elsewhere(desktop: &impl Compositor, window: Window) -> Placed {
    let workspaces = desktop.workspaces().unwrap_or_else(|error| {
        tracing::warn!("cannot name the workspace the session's window opened on: {error}");
        Vec::new()
    });
    match workspaces
        .into_iter()
        .find(|workspace| workspace.id == window.workspace)
    {
        Some(workspace) => Placed::Elsewhere {
            output: workspace.output,
            workspace: workspace.name,
        },
        None => Placed::Elsewhere {
            output: window.output,
            workspace: window.workspace,
        },
    }
}

/// One placement under way, from the switch on.
struct Placing<'a, C> {
    desktop: &'a C,
    timings: Timings,
    recorded: &'a Recorded,
}

impl<C: Compositor> Placing<'_, C> {
    fn switch_spawn_and_find(
        &self,
        switching: bool,
        target: &Output,
        workspace: &Workspace,
        opening: &Opening<'_>,
        watch: &mut dyn SessionWatch,
    ) -> Result<Placed, PlacementError> {
        if switching {
            self.show(target, workspace)?;
        }
        spawn(self.desktop, opening.command)?;
        let window = session_window(self.desktop, self.timings, &self.recorded.windows, watch)?;
        Ok(if window.workspace == workspace.id {
            Placed::OnNewWorkspace {
                output: target.name.clone(),
                workspace: workspace.name.clone(),
            }
        } else {
            elsewhere(self.desktop, window)
        })
    }

    /// Switches `target` to `workspace` and waits until it has the focus and shows it.
    fn show(&self, target: &Output, workspace: &Workspace) -> Result<(), PlacementError> {
        self.desktop
            .switch(workspace.index, &target.name)
            .map_err(window_manager)?;
        let switched = Instant::now();
        loop {
            let shown = self
                .desktop
                .outputs()
                .map_err(window_manager)?
                .iter()
                .any(|output| {
                    output.name == target.name
                        && output.focused
                        && output.active_workspace == workspace.id
                });
            if shown {
                return Ok(());
            }
            let remaining = self.timings.focus.saturating_sub(switched.elapsed());
            if remaining.is_zero() {
                return Err(PlacementError::NoFocus {
                    output: target.name.clone(),
                });
            }
            thread::sleep(self.timings.poll.min(remaining));
        }
    }

    /// Puts the desktop back as it was recorded. A failure is logged and the rest goes on.
    fn restore(&self, switched: bool) {
        if switched {
            match self
                .desktop
                .outputs()
                .and_then(|outputs| Ok((outputs, self.desktop.workspaces()?)))
            {
                Ok((outputs, workspaces)) => {
                    let last_switch = self.switch_back_changed_outputs(&outputs, &workspaces);
                    self.refocus_output(&outputs, &workspaces, last_switch.as_deref());
                }
                Err(error) => {
                    tracing::warn!("cannot switch the desktop back after a placement: {error}");
                }
            }
        }
        give_focus_back(self.desktop, self.recorded.focused_window.as_deref());
    }

    /// Switches the target output, and then the focused output, back to the workspace it showed
    /// when either shows another one now. Returns the output switched last.
    fn switch_back_changed_outputs(
        &self,
        outputs: &[Output],
        workspaces: &[Workspace],
    ) -> Option<String> {
        let focused_elsewhere = self
            .recorded
            .focused_output
            .as_ref()
            .filter(|focused| focused.output != self.recorded.target.output);
        let mut last_switch = None;
        for shown in std::iter::once(&self.recorded.target).chain(focused_elsewhere) {
            let changed = outputs.iter().any(|output| {
                output.name == shown.output && output.active_workspace != shown.workspace
            });
            if changed && self.switch_back(shown, workspaces) {
                last_switch = Some(shown.output.clone());
            }
        }
        last_switch
    }

    /// Umbriel moves its output focus and the pointer to the output of every workspace switch,
    /// and a switch to the workspace an output already shows changes nothing else. So when the
    /// focus was left on another output, the recorded focused output is switched to the
    /// workspace it showed once more, to bring them back.
    fn refocus_output(
        &self,
        outputs: &[Output],
        workspaces: &[Workspace],
        last_switch: Option<&str>,
    ) {
        let Some(focused) = &self.recorded.focused_output else {
            return;
        };
        let focus_elsewhere = match last_switch {
            Some(output) => output != focused.output,
            None => !outputs
                .iter()
                .any(|output| output.name == focused.output && output.focused),
        };
        if focus_elsewhere {
            self.switch_back(focused, workspaces);
        }
    }

    /// Switches to the recorded workspace, found by its id wherever it is now. Returns whether a
    /// switch was sent and accepted.
    fn switch_back(&self, shown: &Shown, workspaces: &[Workspace]) -> bool {
        let Some(workspace) = workspaces
            .iter()
            .find(|workspace| workspace.id == shown.workspace)
        else {
            tracing::debug!(
                output = shown.output,
                "the workspace the output showed is gone; not switching it back"
            );
            return false;
        };
        match self.desktop.switch(workspace.index, &workspace.output) {
            Ok(()) => true,
            Err(error) => {
                tracing::warn!(
                    output = workspace.output,
                    "cannot switch the output back after a placement: {error}"
                );
                false
            }
        }
    }
}

/// Of `windows`, the one whose process comes first in `ancestry`.
fn closest_window(windows: Vec<Window>, ancestry: &[u32]) -> Option<Window> {
    windows
        .into_iter()
        .filter_map(|window| {
            let generation = ancestry.iter().position(|pid| Some(*pid) == window.pid)?;
            Some((generation, window))
        })
        .min_by_key(|(generation, _)| *generation)
        .map(|(_, window)| window)
}
