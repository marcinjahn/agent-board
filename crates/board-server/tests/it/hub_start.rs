//! Starting a deploy hub over HTTP: when one is started, with what words, which session is accepted
//! for it and what is told of one that does not come up. The launches start nothing: a case serves
//! the session host itself.

#![allow(clippy::expect_used, reason = "a helper that fails fails its test")]

use std::path::PathBuf;
use std::time::Duration;

use axum::http::StatusCode;
use board_core::start_location::{CageMode, StartLocation};
use board_session_host::error_file::{self, ErrorReport};
use serde_json::{Value, json};

use crate::common::deploy_hub::{
    DeployHub, ENTRY, HubDesk, PULL, assert_refused, done, until, without_marks,
};
use crate::common::desktop::{LAUNCHER, launcher_option};

const OTHER_PULL: &str = "https://github.com/example-org/depot/pull/7";
const REQUESTED: &str = "Board: deploy requested: https://github.com/example-org/shop/pull/42 (deployment deploy-example-org-shop-42)";
const OTHER_REQUESTED: &str = "Board: deploy requested: https://github.com/example-org/depot/pull/7 (deployment deploy-example-org-depot-7)";
const ONE_UNFINISHED: &str = "Board: deployments left unfinished: 1";
const HUB_STARTED: &str = "deploy_hub_started";
const DID_NOT_COME_UP: &str = "The hub did not come up.";
/// A time to come up that a case can wait out.
const SHORT: Duration = Duration::from_millis(400);

/// A desk whose hubs must say within [`SHORT`] that they are the hub.
fn impatient_desk() -> HubDesk {
    HubDesk::starting_hubs_as(|_, timings| timings.hub_declaration = SHORT)
}

async fn start_hub(desk: &HubDesk) -> Value {
    done(&desk.owner("/hub/start", &json!({})).await)["hub"].clone()
}

async fn hub_state(desk: &HubDesk) -> Value {
    desk.deploys().await["hub"]["state"].clone()
}

/// The keys of what the owner is called for.
async fn calls(desk: &HubDesk) -> Vec<String> {
    done(&desk.board.get("/api/board").await)["deploys"]["calls"]
        .as_array()
        .expect("calls")
        .iter()
        .filter_map(|call| call["key"].as_str())
        .map(str::to_owned)
        .collect()
}

async fn until_start_is_recorded(desk: &HubDesk) {
    until("recorded the start", || {
        desk.told(&[HUB_STARTED]) == [HUB_STARTED]
    })
    .await;
}

/// Has the hub of the first launch come up and say that it is the hub.
async fn comes_up_and_declares(desk: &HubDesk, sid: &str) -> DeployHub {
    let hub = desk.comes_up(1, sid).await;
    desk.declare(&hub, true).await;
    hub
}

#[tokio::test]
async fn a_press_starts_a_hub_which_is_accepted_and_given_the_line_once_it_declares_itself() {
    let desk = HubDesk::starting_hubs();

    let reply = desk.request_pull().await;

    assert_eq!(reply["item"]["deployState"], "requested");
    let starting = desk.deploys().await["hub"].clone();
    assert_eq!(starting["state"], "starting");
    assert_eq!(starting["canStart"], false);
    assert_eq!(desk.entry(ENTRY).await.get("waits"), None);

    let hub = desk.comes_up(1, "fresh").await;
    until_start_is_recorded(&desk).await;
    assert_eq!(hub_state(&desk).await, "starting");
    assert_eq!(hub.typed(), [""; 0]);

    desk.declare(&hub, true).await;

    let running = desk.until_hub_is("running").await;
    assert_eq!(running["sid"], "fresh");
    assert_eq!(running["location"], "cage");
    let typed = hub.until_typed_count(1).await;
    assert_eq!(without_marks(&typed), [REQUESTED]);
    assert_eq!(calls(&desk).await, [""; 0]);
}

#[tokio::test]
async fn presses_at_once_start_one_hub() {
    let desk = HubDesk::starting_hubs();
    let other = json!({"url": OTHER_PULL});

    let (_, second, third) =
        tokio::join!(desk.request_pull(), desk.request(&other), start_hub(&desk));

    done(&second);
    assert_eq!(third["state"], "starting");
    let hub = comes_up_and_declares(&desk, "fresh").await;
    desk.until_hub_is("running").await;
    hub.until_typed_count(2).await;
    assert_eq!(start_hub(&desk).await["state"], "running");
    assert_eq!(desk.launches(), 1);
    assert_eq!(desk.told(&[HUB_STARTED]), [HUB_STARTED]);
}

#[tokio::test]
async fn going_on_with_a_held_deployment_starts_a_hub_and_calling_it_off_does_not() {
    for (action, launches) in [("go-on", 1), ("call-off", 0)] {
        let desk = HubDesk::starting_hubs();
        let hub = desk.accepted("ended").await;
        desk.request_pull().await;
        hub.until_typed_count(1).await;
        desk.hub_does(&hub, "hold", &json!({"before": "production"}))
            .await;
        desk.end(hub).await;

        desk.press(action, &json!({})).await;

        let state = if launches == 1 { "starting" } else { "none" };
        assert_eq!(hub_state(&desk).await, state, "{action}");
        if launches == 1 {
            desk.launched(1).await;
        }
        assert_eq!(desk.launches(), launches, "{action}");
    }
}

#[tokio::test]
async fn the_launcher_is_given_the_settings_words() {
    for (location, window, options, program_words) in [
        (
            StartLocation::Cage(CageMode::default()),
            false,
            "'--cage'",
            "'--mode' 'auto' '--mount-cwd' '--' '--' '/deploy-hub'",
        ),
        (
            StartLocation::Cage(CageMode::Plan),
            true,
            "'--cage'",
            "'--mode' 'plan' '--mount-cwd' '--' '--' '/deploy-hub'",
        ),
        (StartLocation::Host, false, "'--host'", "'--' '/deploy-hub'"),
        (StartLocation::Host, true, "'--host'", "'--' '/deploy-hub'"),
    ] {
        let desk = HubDesk::starting_hubs_as(|hub, _| {
            hub.location = location;
            hub.open_window = window;
        });

        start_hub(&desk).await;

        let command = desk.launched(1).await.command;
        let id = launcher_option(&command, "--resumed-start").expect("a start id");
        let no_window = if window { "" } else { " '--no-terminal'" };
        let words = format!(
            "'{LAUNCHER}' 'launch' {options} '--name' '{}' '--cwd' '{}' '--resumed-start' \
             '{id}'{no_window} '--' {program_words}",
            desk.desktop.name(),
            desk.desktop.directory().display(),
        );
        assert!(command.ends_with(&words), "{command}\n{words}");
        assert_eq!(command.contains("alacritty"), window, "{command}");
    }
}

#[tokio::test]
async fn the_launcher_is_given_the_model_of_the_settings_for_the_program() {
    for (location, window, program_words) in [
        (
            StartLocation::Cage(CageMode::default()),
            false,
            "'--mode' 'auto' '--mount-cwd' '--' '--model' 'sonnet[1m]' '--' '/deploy-hub'",
        ),
        (
            StartLocation::Host,
            true,
            "'--model' 'sonnet[1m]' '--' '/deploy-hub'",
        ),
    ] {
        let desk = HubDesk::starting_hubs_as(|hub, _| {
            hub.location = location;
            hub.open_window = window;
            hub.model = Some("sonnet[1m]".to_owned());
        });

        start_hub(&desk).await;

        let command = desk.launched(1).await.command;
        let id = launcher_option(&command, "--resumed-start").expect("a start id");
        let no_window = if window { "" } else { " '--no-terminal'" };
        let words = format!("'--resumed-start' '{id}'{no_window} '--' {program_words}");
        assert!(command.ends_with(&words), "{command}\n{words}");
    }
}

#[tokio::test]
async fn a_start_is_recorded_without_its_prompt_and_directory_which_is_no_recent_one() {
    let desk = HubDesk::starting_hubs();
    start_hub(&desk).await;
    let hub = desk.comes_up(1, "fresh").await;
    until_start_is_recorded(&desk).await;

    let events = desk.board.events();
    let event = events
        .iter()
        .find(|event| event["event"] == HUB_STARTED)
        .expect("the start");
    assert_eq!(event["name"], desk.desktop.name().as_str());
    assert_eq!(event["location"], "cage");
    assert_eq!(event["mode"], "auto");
    assert!(event["remote"].is_string(), "{event}");
    let told = event.to_string();
    assert!(!told.contains("/deploy-hub"), "{told}");
    let directory = desk.desktop.directory();
    assert!(!told.contains(&*directory.to_string_lossy()), "{told}");
    let form = done(&desk.board.get("/api/start").await);
    assert_eq!(form["recentDirectories"], json!([]));
    assert!(!desk.board.path("recent-directories.json").exists());
    desk.end(hub).await;
}

#[tokio::test]
async fn a_hub_that_ended_with_a_deployment_left_is_replaced_at_the_next_press_alone() {
    let desk = HubDesk::starting_hubs();
    let ended = desk.accepted("ended").await;
    desk.request_pull().await;
    ended.until_typed_count(1).await;
    desk.hub_does(&ended, "state", &json!({"state": "queued"}))
        .await;
    desk.end(ended).await;

    let left = desk.deploys().await["hub"].clone();
    assert_eq!(left["state"], "none");
    assert_eq!(left["needing"], 1);
    assert_eq!(left["canStart"], true);
    assert_eq!(desk.entry(ENTRY).await["waits"], "needs_hub");
    assert_eq!(desk.launches(), 0);

    done(&desk.request(&json!({"url": OTHER_PULL})).await);

    let hub = comes_up_and_declares(&desk, "fresh").await;
    let typed = hub.until_typed_count(2).await;
    assert_eq!(without_marks(&typed), [ONE_UNFINISHED, OTHER_REQUESTED]);
}

#[tokio::test]
async fn a_living_hub_is_reused_also_while_it_is_paused() {
    let desk = HubDesk::starting_hubs();
    let hub = desk.accepted("hub").await;
    assert_eq!(start_hub(&desk).await["state"], "running");
    let paused = json!({"force": false});
    done(&desk.board.post("/api/sessions/hub/pause", &paused).await);
    hub.until_typed_count(1).await;

    desk.request_pull().await;

    let shown = start_hub(&desk).await;
    assert_eq!(shown["state"], "paused");
    assert_eq!(shown["canStart"], false);
    assert_eq!(desk.launches(), 0);

    desk.end(hub).await;
    assert_eq!(start_hub(&desk).await["state"], "starting");
    desk.launched(1).await;
}

#[tokio::test]
async fn nothing_is_started_while_a_hub_started_by_hand_waits_to_be_accepted() {
    let desk = HubDesk::starting_hubs();
    let by_hand = desk.session("by-hand");
    desk.declare(&by_hand, true).await;

    desk.request_pull().await;

    let shown = start_hub(&desk).await;
    assert_eq!(shown["state"], "declared");
    assert_eq!(shown["sid"], "by-hand");
    assert_eq!(shown["toAccept"]["sid"], "by-hand");
    assert_eq!(shown["canStart"], false);
    assert_eq!(desk.launches(), 0);
    assert_eq!(by_hand.typed(), [""; 0]);

    desk.accept(&by_hand).await;
    let typed = by_hand.until_typed_count(1).await;
    assert_eq!(without_marks(&typed), [REQUESTED]);
}

#[tokio::test]
async fn a_hub_by_hand_during_a_start_does_not_keep_the_started_one_from_being_accepted() {
    let desk = HubDesk::starting_hubs();
    desk.request_pull().await;
    desk.launched(1).await;
    let by_hand = desk.session("by-hand");
    desk.declare(&by_hand, true).await;
    assert_eq!(hub_state(&desk).await, "starting");

    let hub = comes_up_and_declares(&desk, "fresh").await;

    assert_eq!(desk.until_hub_is("running").await["sid"], "fresh");
    hub.until_typed_count(1).await;
    assert_eq!(by_hand.typed(), [""; 0]);
    assert_eq!(calls(&desk).await, ["accept:by-hand"]);
    let shown = desk.deploys().await["hub"].clone();
    assert_eq!(shown["state"], "running");
    assert_eq!(shown["toAccept"]["sid"], "by-hand");

    assert_eq!(desk.accept(&by_hand).await["sid"], "by-hand");
    assert_eq!(desk.launches(), 1);
}

#[tokio::test]
async fn a_session_under_the_name_of_the_start_is_not_accepted_without_its_id() {
    let desk = impatient_desk();
    desk.request_pull().await;
    let mut info = desk.launched(1).await.session_info();
    info.resumed_start = None;

    let hub = desk.register(desk.host(info), "stranger").await;
    desk.declare(&hub, true).await;

    let shown = desk.until_hub_is("declared").await;
    assert_eq!(shown["sid"], "stranger");
    assert_eq!(hub.typed(), [""; 0]);
}

#[tokio::test]
async fn a_session_with_the_id_of_the_start_in_another_host_is_not_accepted() {
    let desk = HubDesk::starting_hubs();
    desk.request_pull().await;
    let info = desk.launched(1).await.session_info();
    let host = desk.host(info.clone());
    until_start_is_recorded(&desk).await;
    desk.end_host(host).await;
    desk.until_hub_is("failed").await;

    let mut other = info;
    other.program_pid += 100;
    let hub = desk.register(desk.host(other), "stranger").await;
    desk.declare(&hub, true).await;

    assert_eq!(desk.until_hub_is("declared").await["sid"], "stranger");
    assert_eq!(hub.typed(), [""; 0]);
}

#[tokio::test]
async fn a_start_whose_host_ends_is_told_with_its_reason_and_can_be_made_again() {
    let desk = HubDesk::starting_hubs();
    desk.request_pull().await;
    let info = desk.launched(1).await.session_info();
    let name = info.name.parse().expect("a session name");
    let host = desk.host(info);
    until_start_is_recorded(&desk).await;

    let report = ErrorReport::ended(&name, 3, b"no such skill\n");
    error_file::write(&desk.desktop.sockets(), &report).expect("a report");
    desk.end_host(host).await;

    let failed = desk.until_hub_is("failed").await;
    assert_eq!(
        failed["problem"],
        "it ended before it registered, with exit status 3; its last line was \"no such skill\""
    );
    assert_eq!(failed["canStart"], true);
    assert_eq!(failed["needing"], 1);
    assert_eq!(desk.entry(ENTRY).await["waits"], "needs_hub");

    assert_eq!(start_hub(&desk).await["state"], "starting");
    desk.launched(2).await;
}

#[tokio::test]
async fn a_start_that_fails_at_once_is_told_with_its_reason() {
    let desk = HubDesk::starting_hubs();
    desk.desktop
        .systemd_run("echo 'no unit for you' >&2\nexit 1");

    desk.request_pull().await;

    let failed = desk.until_hub_is("failed").await;
    let problem = failed["problem"].as_str().expect("a problem");
    assert!(problem.contains("no unit for you"), "{problem}");
    assert_eq!(failed["canStart"], true);
    assert_eq!(desk.entry(ENTRY).await["state"], "requested");
    assert_eq!(desk.told(&[HUB_STARTED]), [""; 0]);
}

#[tokio::test]
async fn a_hub_that_never_registers_did_not_come_up() {
    let desk = impatient_desk();
    desk.request_pull().await;
    let _host = desk.host(desk.launched(1).await.session_info());

    let failed = desk.until_hub_is("failed").await;

    assert_eq!(failed["problem"], DID_NOT_COME_UP);
    assert_eq!(failed.get("sid"), None);
    assert_eq!(failed["canStart"], true);
}

#[tokio::test]
async fn a_started_session_that_does_not_declare_itself_is_named_and_not_doubled() {
    let desk = impatient_desk();
    desk.request_pull().await;
    let hub = desk.comes_up(1, "fresh").await;

    let failed = desk.until_hub_is("failed").await;

    assert_eq!(failed["problem"], DID_NOT_COME_UP);
    assert_eq!(failed["sid"], "fresh");
    assert_eq!(failed["canStart"], false);
    done(&desk.request(&json!({"url": OTHER_PULL})).await);
    assert_eq!(start_hub(&desk).await["state"], "failed");
    assert_eq!(desk.launches(), 1);
    assert_eq!(hub.typed(), [""; 0]);

    desk.declare(&hub, true).await;

    assert_eq!(desk.until_hub_is("running").await["sid"], "fresh");
    let typed = hub.until_typed_count(2).await;
    assert_eq!(without_marks(&typed), [REQUESTED, OTHER_REQUESTED]);
}

#[tokio::test]
async fn a_started_session_that_ends_undeclared_is_replaced_at_the_next_press() {
    let desk = HubDesk::starting_hubs();
    desk.request_pull().await;
    let hub = desk.comes_up(1, "fresh").await;
    until_start_is_recorded(&desk).await;

    desk.end(hub).await;

    let failed = desk.until_hub_is("failed").await;
    assert_eq!(
        failed["problem"],
        "it ended before it said that it is the hub"
    );
    assert_eq!(failed["canStart"], true);
    assert_eq!(start_hub(&desk).await["state"], "starting");
    desk.launched(2).await;
}

#[tokio::test]
async fn a_hub_cleared_during_its_start_is_accepted_under_its_new_id() {
    let desk = HubDesk::starting_hubs();
    desk.request_pull().await;
    let hub = desk.comes_up(1, "fresh").await;
    until_start_is_recorded(&desk).await;

    let hub = desk.clear(hub, "moved").await;
    assert_eq!(hub_state(&desk).await, "starting");
    desk.declare(&hub, true).await;

    assert_eq!(desk.until_hub_is("running").await["sid"], "moved");
    let typed = hub.until_typed_count(1).await;
    assert_eq!(without_marks(&typed), [REQUESTED]);
}

#[tokio::test]
async fn a_restart_forgets_a_start_under_way() {
    let desk = HubDesk::starting_hubs();
    desk.request_pull().await;
    let info = desk.launched(1).await.session_info();
    desk.board.app.shutdown().cancel();

    let desk = desk.restarted();

    assert_eq!(hub_state(&desk).await, "none");
    assert_eq!(desk.entry(ENTRY).await["waits"], "needs_hub");
    let hub = desk.register(desk.host(info), "late").await;
    desk.declare(&hub, true).await;
    assert_eq!(desk.until_hub_is("declared").await["sid"], "late");
    assert_eq!(hub.typed(), [""; 0]);
}

#[tokio::test]
async fn a_restart_keeps_the_started_hub_whether_it_has_declared_itself_or_not() {
    for declares_before in [true, false] {
        let desk = HubDesk::starting_hubs();
        start_hub(&desk).await;
        let hub = desk.comes_up(1, "fresh").await;
        until_start_is_recorded(&desk).await;
        if declares_before {
            desk.declare(&hub, true).await;
        }
        desk.board.app.shutdown().cancel();

        let desk = desk.restarted();
        let state = if declares_before {
            "running"
        } else {
            "starting"
        };
        assert_eq!(hub_state(&desk).await, state);
        desk.request_pull().await;
        if !declares_before {
            desk.declare(&hub, true).await;
        }

        assert_eq!(desk.until_hub_is("running").await["sid"], "fresh");
        let typed = hub.until_typed_count(1).await;
        assert_eq!(without_marks(&typed), [REQUESTED]);
        assert_eq!(desk.launches(), 1);
    }
}

#[tokio::test]
async fn where_no_hub_can_be_started_a_press_queues_and_says_what_is_missing() {
    let gone = "/nonexistent/deployments";
    for (directory, missing) in [
        (None, "AGENT_BOARD_DEPLOY_HUB_DIRECTORY is not set"),
        (Some(PathBuf::from(gone)), gone),
    ] {
        let desk = HubDesk::starting_hubs_as(|hub, _| hub.directory = directory);

        let reply = desk.request(&json!({"url": PULL})).await;

        let hub = desk.deploys().await["hub"].clone();
        assert_eq!(hub["state"], "none");
        assert_eq!(hub["canStart"], false);
        assert_eq!(hub["needing"], 1);
        let problem = hub["problem"].as_str().expect("a problem");
        assert!(problem.contains(missing), "{problem}");
        let refusal = format!(
            "no deploy hub runs and the board cannot start one: {problem}; start one with \
             /deploy-hub in a launched session"
        );
        assert_refused(&reply, StatusCode::SERVICE_UNAVAILABLE, &refusal);
        let pressed = desk.owner("/hub/start", &json!({})).await;
        assert_refused(&pressed, StatusCode::SERVICE_UNAVAILABLE, &refusal);
        assert_eq!(desk.entry(ENTRY).await["state"], "requested");
        assert_eq!(desk.launches(), 0);

        let by_hand = desk.accepted("by-hand").await;
        let typed = by_hand.until_typed_count(1).await;
        assert_eq!(without_marks(&typed), [REQUESTED]);
    }
}
