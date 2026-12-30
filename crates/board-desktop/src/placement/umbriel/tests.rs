use std::cell::RefCell;
use std::collections::VecDeque;
use std::time::Duration;

use crate::placement::WindowManagerFailure;
use crate::umbriel::test_support::{StubUmbriel, powered_off};
use crate::user_manager::UserEnvironment;

use super::*;

const COMMAND: &str = "alacritty -e '/checkout/bin/agent-board' 'launch' '--cage'";
/// The identity of `eDP-1` in [`Desktop::two_outputs`].
const PANEL: &str = "Lenovo Group Limited 0x40A9 Unknown";
/// The identity of `DP-3` in [`Desktop::two_outputs`].
const MONITOR: &str = "LG Electronics LG ULTRAGEAR 000000000000";

/// A request the placement sent to the fake desktop.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Request {
    Switch { index: u32, output: String },
    Spawn(String),
    Focus(String),
}

fn switch(index: u32, output: &str) -> Request {
    Request::Switch {
        index,
        output: output.to_owned(),
    }
}

fn spawn() -> Request {
    Request::Spawn(COMMAND.to_owned())
}

fn focus(window: &str) -> Request {
    Request::Focus(window.to_owned())
}

/// The window a spawn opens.
struct Opens {
    pid: u32,
    /// The id of the workspace it opens on; `None` is the workspace the focused output shows at
    /// the spawn, or no workspace when every enabled output is powered off, as umbriel does.
    workspace: Option<String>,
    /// How many window listings after the spawn still leave it out.
    after_listings: usize,
}

type Change = Box<dyn FnOnce(&mut Desktop)>;

/// The desktop the fake window manager shows.
struct Desktop {
    outputs: Vec<Output>,
    workspaces: Vec<Workspace>,
    windows: Vec<Window>,
    focused_window: Option<String>,
    /// Whether a switch shows the workspace and focuses its output, as umbriel does.
    switch_takes_focus: bool,
    refuses_focus: bool,
    refuses_spawn: bool,
    opens: Option<Opens>,
    /// What else happens to the desktop when the terminal is spawned.
    on_spawn: Option<Change>,
    pending: Option<(usize, Window)>,
    requests: Vec<Request>,
    next_workspace: u32,
}

impl Desktop {
    /// `eDP-1` ([`PANEL`]) with workspaces `ws-1` (index 1, shown, focused, holding `w-edp`)
    /// and `ws-2` (index 2, empty); `DP-3` ([`MONITOR`]) with `ws-3` (index 1, shown, holding
    /// `w-dp`) and `ws-4` (index 2, empty). The keyboard is in `w-edp`; a spawn opens a window of
    /// pid 400 at once.
    fn two_outputs() -> Self {
        Self {
            outputs: vec![
                output("eDP-1", Some(PANEL), true, "ws-1"),
                output("DP-3", Some(MONITOR), false, "ws-3"),
            ],
            workspaces: vec![
                workspace("ws-4", 2, "DP-3", 0),
                workspace("ws-1", 1, "eDP-1", 1),
                workspace("ws-3", 1, "DP-3", 1),
                workspace("ws-2", 2, "eDP-1", 0),
            ],
            windows: vec![
                window("w-edp", 100, "ws-1", "eDP-1"),
                window("w-dp", 200, "ws-3", "DP-3"),
            ],
            focused_window: Some("w-edp".to_owned()),
            switch_takes_focus: true,
            refuses_focus: false,
            refuses_spawn: false,
            opens: Some(Opens {
                pid: 400,
                workspace: None,
                after_listings: 0,
            }),
            on_spawn: None,
            pending: None,
            requests: Vec::new(),
            next_workspace: 5,
        }
    }

    fn output_mut(&mut self, name: &str) -> &mut Output {
        self.outputs
            .iter_mut()
            .find(|output| output.name == name)
            .expect("the output exists")
    }

    /// Powers the output off, as idle does: umbriel then calls it unfocused and refuses every
    /// workspace request that names it.
    fn power_off(&mut self, name: &str) {
        let output = self.output_mut(name);
        output.powered = false;
        output.focused = false;
    }

    /// [`Desktop::two_outputs`] with both outputs powered off.
    fn screens_off() -> Self {
        let mut desktop = Self::two_outputs();
        desktop.power_off("eDP-1");
        desktop.power_off("DP-3");
        desktop
    }

    fn shown(&self) -> Vec<(String, String)> {
        self.outputs
            .iter()
            .map(|output| (output.name.clone(), output.active_workspace.clone()))
            .collect()
    }

    fn focused_output(&self) -> Option<&str> {
        self.outputs
            .iter()
            .find(|output| output.focused)
            .map(|output| output.name.as_str())
    }

    /// Whether every enabled output is powered off.
    fn dark(&self) -> bool {
        self.outputs
            .iter()
            .all(|output| !output.enabled || !output.powered)
    }

    /// The workspace a spawned window opens on when it is not told: the one the focused output
    /// shows, or none, as an empty id, while every enabled output is powered off.
    fn focused_workspace(&self) -> String {
        if let Some(focused) = self.outputs.iter().find(|output| output.focused) {
            return focused.active_workspace.clone();
        }
        assert!(
            self.dark(),
            "a spawn with no output focused while a monitor is lit"
        );
        String::new()
    }

    /// Lists the window that opened on its workspace; a window on the last workspace of an
    /// output gets a new empty last workspace after it, as umbriel does. A window on no
    /// workspace changes no workspace. With every enabled output powered off, umbriel moves the
    /// focus from the window that had it to the one that opens.
    fn open_window(&mut self, window: Window) {
        if self.dark() && self.focused_window.is_some() {
            self.focused_window = Some(window.id.clone());
        }
        if window.workspace.is_empty() {
            self.windows.push(window);
            return;
        }
        let opened_on = self
            .workspaces
            .iter_mut()
            .find(|workspace| workspace.id == window.workspace)
            .expect("the window's workspace exists");
        opened_on.window_count = Some(opened_on.window_count.unwrap_or(0) + 1);
        let (index, output) = (opened_on.index, opened_on.output.clone());
        if last_workspace(&self.workspaces, &output).map(|last| last.index) == Some(index) {
            let id = format!("ws-{}", self.next_workspace);
            self.next_workspace += 1;
            self.workspaces.push(workspace(&id, index + 1, &output, 0));
        }
        self.windows.push(window);
    }
}

fn output(name: &str, identity: Option<&str>, focused: bool, active_workspace: &str) -> Output {
    Output {
        name: name.to_owned(),
        config_name: identity.map(str::to_owned),
        enabled: true,
        powered: true,
        focused,
        active_workspace: active_workspace.to_owned(),
    }
}

fn workspace(id: &str, index: u32, output: &str, window_count: u64) -> Workspace {
    Workspace {
        id: id.to_owned(),
        name: index.to_string(),
        index,
        output: output.to_owned(),
        window_count: Some(window_count),
    }
}

fn window(id: &str, pid: u32, workspace: &str, output: &str) -> Window {
    Window {
        id: id.to_owned(),
        pid: Some(pid),
        workspace: workspace.to_owned(),
        output: output.to_owned(),
    }
}

/// A request the fake window manager refuses with `words`.
fn refused(words: String) -> CompositorError {
    CompositorError(WindowManagerFailure::Refused {
        request: "umbriel msg".to_owned(),
        words,
    })
}

/// An in-memory window manager that behaves as the facts of umbriel say, and records every
/// request.
struct Fake(RefCell<Desktop>);

impl Fake {
    fn requests(&self) -> Vec<Request> {
        self.0.borrow().requests.clone()
    }
}

impl Compositor for Fake {
    fn outputs(&self) -> Result<Vec<Output>, CompositorError> {
        Ok(self.0.borrow().outputs.clone())
    }

    fn workspaces(&self) -> Result<Vec<Workspace>, CompositorError> {
        Ok(self.0.borrow().workspaces.clone())
    }

    fn windows(&self) -> Result<Vec<Window>, CompositorError> {
        let mut desktop = self.0.borrow_mut();
        match desktop.pending.take() {
            Some((0, window)) => desktop.open_window(window),
            Some((later, window)) => desktop.pending = Some((later - 1, window)),
            None => {}
        }
        Ok(desktop.windows.clone())
    }

    fn focused_window(&self) -> Option<String> {
        self.0.borrow().focused_window.clone()
    }

    fn switch(&self, index: u32, output: &str) -> Result<(), CompositorError> {
        let mut desktop = self.0.borrow_mut();
        desktop.requests.push(switch(index, output));
        if desktop
            .outputs
            .iter()
            .any(|each| each.name == output && !each.powered)
        {
            return Err(refused(powered_off::unknown_output(output)));
        }
        let shown = desktop
            .workspaces
            .iter()
            .find(|workspace| workspace.output == output && workspace.index == index)
            .map(|workspace| workspace.id.clone())
            .ok_or_else(|| refused(format!("error: unknown output: {output}")))?;
        if desktop.switch_takes_focus {
            for each in &mut desktop.outputs {
                each.focused = each.name == output;
            }
            desktop.output_mut(output).active_workspace = shown;
        }
        Ok(())
    }

    fn spawn(&self, command: &str) -> Result<(), CompositorError> {
        let mut desktop = self.0.borrow_mut();
        desktop.requests.push(Request::Spawn(command.to_owned()));
        if desktop.refuses_spawn {
            return Err(refused("error: cannot spawn".to_owned()));
        }
        if let Some(change) = desktop.on_spawn.take() {
            change(&mut desktop);
        }
        if let Some(opens) = desktop.opens.take() {
            let on = opens
                .workspace
                .unwrap_or_else(|| desktop.focused_workspace());
            let output = if on.is_empty() {
                String::new()
            } else {
                desktop
                    .workspaces
                    .iter()
                    .find(|workspace| workspace.id == on)
                    .map(|workspace| workspace.output.clone())
                    .expect("the workspace exists")
            };
            desktop.pending = Some((
                opens.after_listings,
                window("w-new", opens.pid, &on, &output),
            ));
        }
        Ok(())
    }

    fn focus(&self, window: &str) -> Result<(), CompositorError> {
        let mut desktop = self.0.borrow_mut();
        desktop.requests.push(focus(window));
        if desktop.refuses_focus {
            return Err(refused(format!("error: unknown window: {window}")));
        }
        desktop.focused_window = Some(window.to_owned());
        Ok(())
    }
}

/// Answers from a script, then keeps giving its last answer.
struct Scripted {
    answers: VecDeque<Result<Option<Vec<u32>>, Stopped>>,
    then: Result<Option<Vec<u32>>, Stopped>,
}

impl Scripted {
    fn up(ancestry: &[u32]) -> Self {
        Self::after(0, Ok(Some(ancestry.to_vec())))
    }

    fn never_up() -> Self {
        Self::after(0, Ok(None))
    }

    /// Not up for `polls` polls, then `then`.
    fn after(polls: usize, then: Result<Option<Vec<u32>>, Stopped>) -> Self {
        Self {
            answers: std::iter::repeat_n(Ok(None), polls).collect(),
            then,
        }
    }
}

impl SessionWatch for Scripted {
    fn window_ancestry(&mut self) -> Result<Option<Vec<u32>>, Stopped> {
        self.answers
            .pop_front()
            .unwrap_or_else(|| self.then.clone())
    }
}

fn quick() -> Timings {
    Timings {
        request: Duration::from_secs(10),
        focus: Duration::from_millis(50),
        appear: Duration::from_millis(100),
        poll: Duration::from_millis(1),
    }
}

/// Runs a placement on `desktop` and checks that the only requests sent were switches, the one
/// spawn, and focusing the window that had the keyboard.
fn open(
    desktop: Desktop,
    session_output: Option<&str>,
    watch: &mut Scripted,
) -> (Result<Opened, PlacementError>, Fake) {
    let had_keyboard = desktop.focused_window.clone();
    let fake = Fake(RefCell::new(desktop));
    let environment = UserEnvironment::default();
    let placed = place(
        &fake,
        quick(),
        &Opening {
            command: COMMAND,
            session_output,
            environment: &environment,
        },
        watch,
    );
    let requests = fake.requests();
    assert!(
        requests
            .iter()
            .filter(|request| **request == spawn())
            .count()
            <= 1,
        "{requests:?}"
    );
    for request in &requests {
        if let Request::Focus(window) = request {
            assert_eq!(Some(window), had_keyboard.as_ref(), "{requests:?}");
        }
    }
    (placed, fake)
}

fn on_new_workspace(output: &str, workspace: &str) -> Placed {
    Placed::OnNewWorkspace {
        output: output.to_owned(),
        workspace: workspace.to_owned(),
    }
}

fn shown_at_start() -> Vec<(String, String)> {
    Desktop::two_outputs().shown()
}

#[test]
fn a_connected_session_output_gets_the_window_and_both_outputs_come_back() {
    let (placed, fake) = open(
        Desktop::two_outputs(),
        Some("DP-3"),
        &mut Scripted::up(&[500, 400, 1]),
    );

    assert_eq!(
        placed.expect("window is placed").placed,
        on_new_workspace("DP-3", "2")
    );
    assert_eq!(
        fake.requests(),
        [
            switch(2, "DP-3"),
            spawn(),
            switch(1, "DP-3"),
            switch(1, "eDP-1"),
            focus("w-edp"),
        ]
    );
    let desktop = fake.0.borrow();
    assert_eq!(desktop.shown(), shown_at_start());
    assert_eq!(desktop.focused_output(), Some("eDP-1"));
    assert_eq!(desktop.focused_window.as_deref(), Some("w-edp"));
}

#[test]
fn without_a_usable_session_output_the_focused_output_gets_the_window() {
    let mut disabled = Desktop::two_outputs();
    disabled.output_mut("DP-3").enabled = false;
    let mut disabled_by_identity = Desktop::two_outputs();
    disabled_by_identity.output_mut("DP-3").enabled = false;
    let cases = [
        (Desktop::two_outputs(), Some("HDMI-1")),
        (disabled, Some("DP-3")),
        (disabled_by_identity, Some(MONITOR)),
        (Desktop::two_outputs(), None),
    ];

    for (desktop, session_output) in cases {
        let (opened, fake) = open(desktop, session_output, &mut Scripted::up(&[500, 400]));

        assert_eq!(
            opened.expect("window is placed"),
            Opened {
                placed: on_new_workspace("eDP-1", "2"),
                fallback: session_output.map(|configured| OutputFallback {
                    configured: configured.to_owned(),
                    reason: FallbackReason::NotConnected,
                    used: "eDP-1".to_owned(),
                    used_identity: Some(PANEL.to_owned()),
                }),
            },
            "for {session_output:?}"
        );
        assert_eq!(
            fake.requests(),
            [
                switch(2, "eDP-1"),
                spawn(),
                switch(1, "eDP-1"),
                focus("w-edp")
            ],
            "for {session_output:?}"
        );
        assert_eq!(fake.0.borrow().shown(), shown_at_start());
    }
}

#[test]
fn a_session_output_matches_its_connector_name_or_its_identity_in_any_case() {
    for session_output in ["DP-3", "dp-3", MONITOR, &MONITOR.to_uppercase()] {
        let (opened, _fake) = open(
            Desktop::two_outputs(),
            Some(session_output),
            &mut Scripted::up(&[400]),
        );

        assert_eq!(
            opened.expect("window is placed"),
            on_new_workspace("DP-3", "2").into(),
            "for {session_output:?}"
        );
    }
}

#[test]
fn an_identity_wins_over_another_outputs_connector_name() {
    let mut desktop = Desktop::two_outputs();
    // The monitor reports an identity that is the panel's connector name.
    desktop.output_mut("DP-3").config_name = Some("eDP-1".to_owned());

    let (opened, _fake) = open(desktop, Some("EDP-1"), &mut Scripted::up(&[400]));

    assert_eq!(
        opened.expect("window is placed"),
        on_new_workspace("DP-3", "2").into()
    );
}

#[test]
fn a_fallback_to_an_output_without_an_identity_names_only_its_connector() {
    let mut desktop = Desktop::two_outputs();
    desktop.output_mut("eDP-1").config_name = None;

    let (opened, _fake) = open(desktop, Some("DP-4"), &mut Scripted::up(&[400]));

    assert_eq!(
        opened.expect("window is placed").fallback,
        Some(OutputFallback {
            configured: "DP-4".to_owned(),
            reason: FallbackReason::NotConnected,
            used: "eDP-1".to_owned(),
            used_identity: None,
        })
    );
}

#[test]
fn an_empty_last_workspace_already_shown_on_the_focused_output_is_not_switched_to() {
    let mut desktop = Desktop::two_outputs();
    desktop.output_mut("eDP-1").active_workspace = "ws-2".to_owned();

    let (placed, fake) = open(desktop, Some("eDP-1"), &mut Scripted::up(&[400]));

    assert_eq!(
        placed.expect("window is placed").placed,
        on_new_workspace("eDP-1", "2")
    );
    assert_eq!(fake.requests(), [spawn(), focus("w-edp")]);
}

#[test]
fn an_empty_last_workspace_shown_on_an_output_without_focus_is_switched_to() {
    let mut desktop = Desktop::two_outputs();
    desktop.output_mut("DP-3").active_workspace = "ws-4".to_owned();

    let (placed, fake) = open(desktop, Some("DP-3"), &mut Scripted::up(&[400]));

    assert_eq!(
        placed.expect("window is placed").placed,
        on_new_workspace("DP-3", "2")
    );
    assert_eq!(
        fake.requests(),
        [
            switch(2, "DP-3"),
            spawn(),
            switch(1, "eDP-1"),
            focus("w-edp")
        ]
    );
    let desktop = fake.0.borrow();
    assert_eq!(desktop.focused_output(), Some("eDP-1"));
    assert_eq!(
        desktop.shown(),
        [
            ("eDP-1".to_owned(), "ws-1".to_owned()),
            ("DP-3".to_owned(), "ws-4".to_owned())
        ]
    );
}

#[test]
fn without_a_focused_window_no_window_is_focused_back() {
    let mut desktop = Desktop::two_outputs();
    desktop.focused_window = None;

    let (placed, fake) = open(desktop, Some("DP-3"), &mut Scripted::up(&[400]));

    assert_eq!(
        placed.expect("window is placed").placed,
        on_new_workspace("DP-3", "2")
    );
    assert_eq!(
        fake.requests(),
        [
            switch(2, "DP-3"),
            spawn(),
            switch(1, "DP-3"),
            switch(1, "eDP-1")
        ]
    );
}

#[test]
fn a_switch_that_does_not_take_the_focus_is_no_focus_and_nothing_is_spawned() {
    let mut desktop = Desktop::two_outputs();
    desktop.switch_takes_focus = false;

    let (placed, fake) = open(desktop, Some("DP-3"), &mut Scripted::up(&[400]));

    assert!(
        matches!(&placed, Err(PlacementError::NoFocus { output }) if output == "DP-3"),
        "{placed:?}"
    );
    assert_eq!(fake.requests(), [switch(2, "DP-3"), focus("w-edp")]);
    assert_eq!(fake.0.borrow().shown(), shown_at_start());
}

#[test]
fn a_last_workspace_that_is_not_empty_is_refused_before_any_request() {
    let mut desktop = Desktop::two_outputs();
    desktop.workspaces[0].window_count = Some(1);

    let (placed, fake) = open(desktop, Some("DP-3"), &mut Scripted::up(&[400]));

    assert!(
        matches!(&placed, Err(PlacementError::NoEmptyWorkspace { output }) if output == "DP-3"),
        "{placed:?}"
    );
    assert_eq!(fake.requests(), []);
}

#[test]
fn without_a_focused_output_there_is_no_output() {
    let mut desktop = Desktop::two_outputs();
    desktop.output_mut("eDP-1").focused = false;

    let (placed, fake) = open(desktop, None, &mut Scripted::up(&[400]));

    assert!(
        matches!(placed, Err(PlacementError::NoOutput)),
        "{placed:?}"
    );
    assert_eq!(fake.requests(), []);
}

#[test]
fn a_window_from_before_the_spawn_is_never_the_sessions_window() {
    let mut desktop = Desktop::two_outputs();
    desktop.opens = Some(Opens {
        pid: 100,
        workspace: None,
        after_listings: 2,
    });

    let (placed, fake) = open(desktop, Some("DP-3"), &mut Scripted::up(&[500, 100]));

    assert_eq!(
        placed.expect("window is placed").placed,
        on_new_workspace("DP-3", "2")
    );
    assert_eq!(fake.0.borrow().windows.len(), 3);

    let mut desktop = Desktop::two_outputs();
    desktop.opens = None;

    let (placed, fake) = open(desktop, Some("DP-3"), &mut Scripted::up(&[500, 100]));

    assert!(
        matches!(placed, Err(PlacementError::WindowTimeout)),
        "{placed:?}"
    );
    assert_eq!(
        fake.requests(),
        [
            switch(2, "DP-3"),
            spawn(),
            switch(1, "DP-3"),
            switch(1, "eDP-1"),
            focus("w-edp"),
        ]
    );
}

#[test]
fn of_several_new_windows_the_closest_ancestor_of_the_session_host_is_chosen() {
    let mut desktop = Desktop::two_outputs();
    desktop.on_spawn = Some(Box::new(|desktop| {
        desktop
            .windows
            .push(window("w-shell", 450, "ws-1", "eDP-1"));
    }));

    let (placed, _fake) = open(desktop, Some("DP-3"), &mut Scripted::up(&[500, 400, 450]));

    assert_eq!(
        placed.expect("window is placed").placed,
        on_new_workspace("DP-3", "2")
    );
}

#[test]
fn a_session_host_that_never_comes_up_is_a_session_timeout_and_the_desktop_comes_back() {
    let (placed, fake) = open(
        Desktop::two_outputs(),
        Some("DP-3"),
        &mut Scripted::never_up(),
    );

    assert!(
        matches!(placed, Err(PlacementError::SessionTimeout)),
        "{placed:?}"
    );
    assert_returned(&fake);
}

#[test]
fn a_session_host_without_a_new_window_of_its_own_is_a_window_timeout() {
    let mut desktop = Desktop::two_outputs();
    desktop.opens = Some(Opens {
        pid: 999,
        workspace: None,
        after_listings: 0,
    });

    let (placed, fake) = open(desktop, Some("DP-3"), &mut Scripted::up(&[500, 400]));

    assert!(
        matches!(placed, Err(PlacementError::WindowTimeout)),
        "{placed:?}"
    );
    assert_returned(&fake);
}

#[test]
fn no_new_window_at_all_is_a_window_timeout() {
    let mut desktop = Desktop::two_outputs();
    desktop.opens = None;

    let (placed, fake) = open(desktop, Some("DP-3"), &mut Scripted::never_up());

    assert!(
        matches!(placed, Err(PlacementError::WindowTimeout)),
        "{placed:?}"
    );
    assert_returned(&fake);
}

#[test]
fn a_stopping_watch_stops_the_wait_and_the_desktop_comes_back() {
    let mut desktop = Desktop::two_outputs();
    desktop.opens = None;

    let (placed, fake) = open(desktop, Some("DP-3"), &mut Scripted::after(2, Err(Stopped)));

    assert!(matches!(placed, Err(PlacementError::Stopped)), "{placed:?}");
    assert_returned(&fake);
}

#[test]
fn the_session_host_coming_up_late_is_waited_for() {
    let mut desktop = Desktop::two_outputs();
    desktop.opens = Some(Opens {
        pid: 400,
        workspace: None,
        after_listings: 3,
    });

    let (placed, fake) = open(
        desktop,
        Some("DP-3"),
        &mut Scripted::after(5, Ok(Some(vec![500, 400]))),
    );

    assert_eq!(
        placed.expect("window is placed").placed,
        on_new_workspace("DP-3", "2")
    );
    assert_returned(&fake);
}

/// The switch to `DP-3`, the spawn, and the whole desktop put back.
fn assert_returned(fake: &Fake) {
    assert_eq!(
        fake.requests(),
        [
            switch(2, "DP-3"),
            spawn(),
            switch(1, "DP-3"),
            switch(1, "eDP-1"),
            focus("w-edp"),
        ]
    );
    let desktop = fake.0.borrow();
    assert_eq!(desktop.shown(), shown_at_start());
    assert_eq!(desktop.focused_output(), Some("eDP-1"));
    assert_eq!(desktop.focused_window.as_deref(), Some("w-edp"));
}

#[test]
fn a_window_on_another_workspace_is_reported_and_left_there() {
    let mut desktop = Desktop::two_outputs();
    desktop.opens = Some(Opens {
        pid: 400,
        workspace: Some("ws-1".to_owned()),
        after_listings: 0,
    });

    let (placed, fake) = open(desktop, Some("DP-3"), &mut Scripted::up(&[400]));

    assert_eq!(
        placed.expect("window is placed").placed,
        Placed::Elsewhere {
            output: "eDP-1".to_owned(),
            workspace: "1".to_owned(),
        }
    );
    assert_returned(&fake);
}

#[test]
fn a_recorded_workspace_that_is_gone_is_not_switched_back_to() {
    let mut desktop = Desktop::two_outputs();
    desktop.on_spawn = Some(Box::new(|desktop| {
        desktop
            .workspaces
            .retain(|workspace| workspace.id != "ws-3");
    }));

    let (placed, fake) = open(desktop, Some("DP-3"), &mut Scripted::up(&[400]));

    assert_eq!(
        placed.expect("window is placed").placed,
        on_new_workspace("DP-3", "2")
    );
    assert_eq!(
        fake.requests(),
        [
            switch(2, "DP-3"),
            spawn(),
            switch(1, "eDP-1"),
            focus("w-edp")
        ]
    );
}

#[test]
fn a_recorded_window_that_is_gone_is_not_focused_back() {
    let mut desktop = Desktop::two_outputs();
    desktop.on_spawn = Some(Box::new(|desktop| {
        desktop.windows.retain(|window| window.id != "w-edp");
    }));

    let (placed, fake) = open(desktop, Some("DP-3"), &mut Scripted::up(&[400]));

    assert_eq!(
        placed.expect("window is placed").placed,
        on_new_workspace("DP-3", "2")
    );
    assert_eq!(
        fake.requests(),
        [
            switch(2, "DP-3"),
            spawn(),
            switch(1, "DP-3"),
            switch(1, "eDP-1")
        ]
    );
}

#[test]
fn a_failure_while_returning_does_not_change_the_result() {
    let mut desktop = Desktop::two_outputs();
    desktop.refuses_focus = true;

    let (placed, fake) = open(desktop, Some("DP-3"), &mut Scripted::up(&[400]));

    assert_eq!(
        placed.expect("window is placed").placed,
        on_new_workspace("DP-3", "2")
    );
    assert_eq!(fake.requests().last(), Some(&focus("w-edp")));
}

/// On outputs that do not report `powered` at all, which counts as powered.
#[test]
fn the_real_client_sends_the_exact_command_lines() {
    let stub = StubUmbriel::new()
        .reply(
            "outputs",
            r#"[{"name": "eDP-1", "enabled": true, "focused": true, "active_workspace": "ws-1"},
                {"name": "DP-3", "enabled": true, "focused": false, "active_workspace": "ws-3"}]"#,
        )
        .reply_after_first(
            "outputs",
            r#"[{"name": "eDP-1", "enabled": true, "focused": false, "active_workspace": "ws-1"},
                {"name": "DP-3", "enabled": true, "focused": true, "active_workspace": "ws-4"}]"#,
        )
        .reply(
            "workspaces",
            r#"[{"id": "ws-1", "name": "1", "index": 1, "output": "eDP-1", "window_count": 1},
                {"id": "ws-4", "name": "2", "index": 2, "output": "DP-3", "window_count": 0},
                {"id": "ws-3", "name": "1", "index": 1, "output": "DP-3", "window_count": 2},
                {"id": "ws-2", "name": "2", "index": 2, "output": "eDP-1", "window_count": 0}]"#,
        )
        .reply(
            "windows",
            r#"[{"id": "854dc9d5", "pid": 100, "app_id": "Alacritty", "workspace": "ws-1", "output": "eDP-1"}]"#,
        )
        .reply_after_first(
            "windows",
            r#"[{"id": "854dc9d5", "pid": 100, "app_id": "Alacritty", "workspace": "ws-1", "output": "eDP-1"},
                {"id": "0f1e2d3c", "pid": 4242, "app_id": "Alacritty", "workspace": "ws-4", "output": "DP-3"}]"#,
        )
        .reply(
            "focused-window",
            r#"{"id": "854dc9d5", "pid": 100, "app_id": "Alacritty", "workspace": "ws-1", "output": "eDP-1"}"#,
        );
    let path = std::env::var("PATH").expect("PATH is set");
    let environment = UserEnvironment::parse(&format!("PATH={path}\n"));
    let placement = UmbrielPlacement::new(
        stub.program(),
        Timings {
            request: Duration::from_secs(10),
            poll: Duration::from_millis(10),
            ..Timings::default()
        },
    );

    let placed = placement.open(
        &Opening {
            command: COMMAND,
            session_output: Some("DP-3"),
            environment: &environment,
        },
        &mut Scripted::up(&[4300, 4242]),
    );

    assert_eq!(
        placed.expect("window is placed").placed,
        on_new_workspace("DP-3", "2")
    );
    assert_eq!(
        stub.words(),
        [
            "[outputs][--json]",
            "[workspaces][--json]",
            "[focused-window][--json]",
            "[windows][--json]",
            "[msg][workspace-switch][--index][2][--output][DP-3]",
            "[outputs][--json]",
            &format!("[msg][spawn][{COMMAND}]"),
            "[windows][--json]",
            "[outputs][--json]",
            "[workspaces][--json]",
            "[msg][workspace-switch][--index][1][--output][DP-3]",
            "[msg][workspace-switch][--index][1][--output][eDP-1]",
            "[windows][--json]",
            "[msg][window-focus][854dc9d5]",
        ]
    );
}

/// What a screens-off start must leave as it was.
fn untouched(desktop: &Desktop) -> (Vec<Output>, Vec<Workspace>, Option<String>) {
    (
        desktop.outputs.clone(),
        desktop.workspaces.clone(),
        desktop.focused_window.clone(),
    )
}

#[test]
fn with_every_output_powered_off_the_window_waits_and_the_keyboard_is_given_back() {
    for session_output in [None, Some("DP-3"), Some(MONITOR), Some("HDMI-1")] {
        let before = untouched(&Desktop::screens_off());

        let (opened, fake) = open(
            Desktop::screens_off(),
            session_output,
            &mut Scripted::up(&[500, 400]),
        );

        assert_eq!(
            opened.expect("window is placed"),
            Opened {
                placed: Placed::Waiting,
                fallback: None,
            },
            "for {session_output:?}"
        );
        assert_eq!(
            fake.requests(),
            [spawn(), focus("w-edp")],
            "for {session_output:?}"
        );
        let desktop = fake.0.borrow();
        assert_eq!(untouched(&desktop), before, "for {session_output:?}");
        assert!(
            desktop
                .windows
                .iter()
                .any(|window| window.pid == Some(400) && window.workspace.is_empty()),
            "for {session_output:?}"
        );
    }
}

#[test]
fn a_screens_off_window_that_umbriel_put_on_a_workspace_is_reported_there() {
    let mut desktop = Desktop::screens_off();
    desktop.opens = Some(Opens {
        pid: 400,
        workspace: Some("ws-1".to_owned()),
        after_listings: 0,
    });

    let (opened, fake) = open(desktop, Some("DP-3"), &mut Scripted::up(&[400]));

    assert_eq!(
        opened.expect("window is placed"),
        Opened {
            placed: Placed::Elsewhere {
                output: "eDP-1".to_owned(),
                workspace: "1".to_owned(),
            },
            fallback: None,
        }
    );
    assert_eq!(fake.requests(), [spawn(), focus("w-edp")]);
}

#[test]
fn a_refused_screens_off_spawn_is_a_window_manager_spawn_failure() {
    let mut desktop = Desktop::screens_off();
    desktop.refuses_spawn = true;

    let (placed, fake) = open(desktop, None, &mut Scripted::up(&[400]));

    assert!(
        matches!(
            &placed,
            Err(PlacementError::Spawn(SpawnFailure::WindowManager(
                WindowManagerFailure::Refused { words, .. }
            ))) if words == "error: cannot spawn"
        ),
        "{placed:?}"
    );
    assert_eq!(fake.requests(), [spawn()]);
}

/// Runs a screens-off start that fails, checks that the keyboard was given back after the spawn,
/// and returns the failure.
fn failed_screens_off(desktop: Desktop, watch: &mut Scripted) -> PlacementError {
    let (placed, fake) = open(desktop, Some("DP-3"), watch);
    let error = placed.expect_err("the start fails");
    assert_eq!(fake.requests(), [spawn(), focus("w-edp")], "{error:?}");
    assert_eq!(
        fake.0.borrow().focused_window.as_deref(),
        Some("w-edp"),
        "{error:?}"
    );
    error
}

#[test]
fn no_new_window_with_the_screens_off_is_a_window_timeout() {
    let mut desktop = Desktop::screens_off();
    desktop.opens = None;

    let error = failed_screens_off(desktop, &mut Scripted::up(&[500, 400]));

    assert!(matches!(error, PlacementError::WindowTimeout), "{error:?}");
}

#[test]
fn a_session_host_that_never_comes_up_with_the_screens_off_is_a_session_timeout() {
    let error = failed_screens_off(Desktop::screens_off(), &mut Scripted::never_up());

    assert!(matches!(error, PlacementError::SessionTimeout), "{error:?}");
}

#[test]
fn a_stopping_watch_stops_a_screens_off_start() {
    let mut desktop = Desktop::screens_off();
    desktop.opens = None;

    let error = failed_screens_off(desktop, &mut Scripted::after(2, Err(Stopped)));

    assert!(matches!(error, PlacementError::Stopped), "{error:?}");
}

#[test]
fn a_waiting_window_from_before_the_spawn_is_never_the_sessions_window() {
    let mut desktop = Desktop::screens_off();
    desktop.windows.push(window("w-waiting", 400, "", ""));
    desktop.opens = None;

    let (placed, fake) = open(desktop, None, &mut Scripted::up(&[500, 400]));

    assert!(
        matches!(placed, Err(PlacementError::WindowTimeout)),
        "{placed:?}"
    );
    assert_eq!(fake.requests(), [spawn(), focus("w-edp")]);
}

#[test]
fn with_the_screens_off_and_nothing_focused_no_window_is_focused() {
    let mut desktop = Desktop::screens_off();
    desktop.focused_window = None;

    let (opened, fake) = open(desktop, None, &mut Scripted::up(&[400]));

    assert_eq!(opened.expect("window is placed"), Placed::Waiting.into());
    assert_eq!(fake.requests(), [spawn()]);
    assert_eq!(fake.0.borrow().focused_window, None);
}

#[test]
fn a_window_closed_during_a_screens_off_start_is_not_focused_back() {
    let mut desktop = Desktop::screens_off();
    desktop.on_spawn = Some(Box::new(|desktop| {
        desktop.windows.retain(|window| window.id != "w-edp");
    }));

    let (opened, fake) = open(desktop, None, &mut Scripted::up(&[400]));

    assert_eq!(opened.expect("window is placed"), Placed::Waiting.into());
    assert_eq!(fake.requests(), [spawn()]);
}

#[test]
fn a_refused_focus_request_leaves_a_screens_off_start_waiting() {
    let mut desktop = Desktop::screens_off();
    desktop.refuses_focus = true;

    let (opened, fake) = open(desktop, None, &mut Scripted::up(&[400]));

    assert_eq!(opened.expect("window is placed"), Placed::Waiting.into());
    assert_eq!(fake.requests(), [spawn(), focus("w-edp")]);
}

#[test]
fn a_powered_off_session_output_beside_a_lit_one_falls_back_to_the_lit_one() {
    for session_output in ["DP-3", MONITOR] {
        let mut desktop = Desktop::two_outputs();
        desktop.power_off("DP-3");

        let (opened, fake) = open(desktop, Some(session_output), &mut Scripted::up(&[400]));

        assert_eq!(
            opened.expect("window is placed"),
            Opened {
                placed: on_new_workspace("eDP-1", "2"),
                fallback: Some(OutputFallback {
                    configured: session_output.to_owned(),
                    reason: FallbackReason::PoweredOff,
                    used: "eDP-1".to_owned(),
                    used_identity: Some(PANEL.to_owned()),
                }),
            },
            "for {session_output:?}"
        );
        assert_eq!(
            fake.requests(),
            [
                switch(2, "eDP-1"),
                spawn(),
                switch(1, "eDP-1"),
                focus("w-edp")
            ],
            "for {session_output:?}"
        );
    }
}

#[test]
fn a_session_output_naming_no_output_beside_a_powered_off_one_is_not_connected() {
    let mut desktop = Desktop::two_outputs();
    desktop.power_off("DP-3");

    let (opened, _fake) = open(desktop, Some("HDMI-1"), &mut Scripted::up(&[400]));

    assert_eq!(
        opened.expect("window is placed").fallback,
        Some(OutputFallback {
            configured: "HDMI-1".to_owned(),
            reason: FallbackReason::NotConnected,
            used: "eDP-1".to_owned(),
            used_identity: Some(PANEL.to_owned()),
        })
    );
}

#[test]
fn a_powered_off_focused_output_beside_a_lit_one_is_no_output() {
    let mut unfocused = Desktop::two_outputs();
    unfocused.power_off("eDP-1");
    let mut still_focused = Desktop::two_outputs();
    still_focused.output_mut("eDP-1").powered = false;

    for desktop in [unfocused, still_focused] {
        let (placed, fake) = open(desktop, None, &mut Scripted::up(&[400]));

        assert!(
            matches!(placed, Err(PlacementError::NoOutput)),
            "{placed:?}"
        );
        assert_eq!(fake.requests(), []);
    }
}

#[test]
fn without_an_enabled_output_a_start_is_ordinary_and_has_no_output() {
    let mut desktop = Desktop::screens_off();
    for output in &mut desktop.outputs {
        output.enabled = false;
    }
    assert_eq!(start_kind(&desktop.outputs), StartKind::Ordinary);

    let (placed, fake) = open(desktop, None, &mut Scripted::up(&[400]));

    assert!(
        matches!(placed, Err(PlacementError::NoOutput)),
        "{placed:?}"
    );
    assert_eq!(fake.requests(), []);
}

#[test]
fn a_start_is_screens_off_only_when_every_enabled_output_is_powered_off() {
    let mut lit_but_disabled = Desktop::screens_off();
    let disabled = lit_but_disabled.output_mut("DP-3");
    disabled.enabled = false;
    disabled.powered = true;
    let mut one_lit = Desktop::two_outputs();
    one_lit.power_off("DP-3");
    let cases = [
        (Desktop::two_outputs(), StartKind::Ordinary),
        (one_lit, StartKind::Ordinary),
        (Desktop::screens_off(), StartKind::ScreensOff),
        (lit_but_disabled, StartKind::ScreensOff),
    ];

    for (desktop, expected) in cases {
        assert_eq!(
            start_kind(&desktop.outputs),
            expected,
            "{:?}",
            desktop.outputs
        );
    }
}

fn desktop_environment() -> UserEnvironment {
    let path = std::env::var("PATH").expect("PATH is set");
    UserEnvironment::parse(&format!("PATH={path}\n"))
}

fn real_placement(stub: &StubUmbriel) -> UmbrielPlacement {
    UmbrielPlacement::new(
        stub.program(),
        Timings {
            request: Duration::from_secs(10),
            poll: Duration::from_millis(10),
            ..Timings::default()
        },
    )
}

#[test]
fn the_real_client_starts_with_the_screens_off_and_gives_the_keyboard_back() {
    let stub = StubUmbriel::new()
        .reply("outputs", powered_off::OUTPUTS)
        .reply("workspaces", powered_off::WORKSPACES)
        .reply("windows", powered_off::WINDOWS)
        .reply_after_first("windows", powered_off::WINDOWS_WITH_WAITING)
        .reply(
            "focused-window",
            r#"{"id": "3ea488c36e798a3f1d086d60afeba408", "pid": 4494}"#,
        );
    let environment = desktop_environment();

    let opened = real_placement(&stub).open(
        &Opening {
            command: COMMAND,
            session_output: Some("DP-3"),
            environment: &environment,
        },
        &mut Scripted::up(&[4300, powered_off::WAITING_PID]),
    );

    assert_eq!(opened.expect("window is placed"), Placed::Waiting.into());
    assert_eq!(
        stub.words(),
        [
            "[outputs][--json]",
            "[focused-window][--json]",
            "[windows][--json]",
            &format!("[msg][spawn][{COMMAND}]"),
            "[windows][--json]",
            "[windows][--json]",
            "[msg][window-focus][3ea488c36e798a3f1d086d60afeba408]",
        ]
    );
}

#[test]
fn the_start_kind_asks_for_the_outputs_alone() {
    let screens_off = StubUmbriel::new().reply("outputs", powered_off::OUTPUTS);

    assert_eq!(
        real_placement(&screens_off).start_kind(&desktop_environment()),
        Ok(StartKind::ScreensOff)
    );
    assert_eq!(screens_off.words(), ["[outputs][--json]"]);

    for outputs in [
        r#"[{"name": "eDP-1", "enabled": true, "powered": true},
            {"name": "DP-3", "enabled": true, "powered": true}]"#,
        r#"[{"name": "eDP-1", "enabled": true, "powered": false},
            {"name": "DP-3", "enabled": true, "powered": true}]"#,
        r#"[{"name": "eDP-1", "enabled": false, "powered": false},
            {"name": "DP-3", "enabled": false, "powered": false}]"#,
    ] {
        let stub = StubUmbriel::new().reply("outputs", outputs);

        assert_eq!(
            real_placement(&stub).start_kind(&desktop_environment()),
            Ok(StartKind::Ordinary),
            "for {outputs}"
        );
    }
}

#[test]
fn a_failing_outputs_query_is_the_start_kinds_failure() {
    let stub = StubUmbriel::new().failing("outputs");

    let kind = real_placement(&stub).start_kind(&desktop_environment());

    assert_eq!(
        kind,
        Err(WindowManagerFailure::Refused {
            request: format!("{} outputs --json", stub.program().display()),
            words: "exit status: 3".to_owned(),
        })
    );
}
