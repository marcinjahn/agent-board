//! The initiative a session names: its plan, and naming its directory or taking it back.
//!
//! The directory's path goes no further than the board file. No reply tells it.

use std::collections::BTreeSet;
use std::path::Path;
use std::sync::Arc;
use std::time::Instant;

use axum::http::StatusCode;
use board_core::board::{Board, Fields};
use board_core::initiative::Plan;
use board_core::task_activity::{Cursor, TaskId};
use serde_json::Value;

use crate::error::Error;
use crate::handlers::sessions;
use crate::plan_facts::PlanFacts;
use crate::routes::Id;
use crate::state::{AppState, Locked};

/// The plan of the initiative the session names, looked at again if that is due, with what is true
/// of it for this session.
pub(crate) async fn get(app: Arc<AppState>, sid: Id) -> Result<Value, Error> {
    let (plan, facts) = looked_at(app, sid, |_, plan, facts| Ok((plan, facts))).await?;
    Ok(serde_json::to_value(facts.tell(&plan))?)
}

/// The timeline of a task of that plan, with what is known of its agents. `before` in the query
/// asks for the lines before the ones an earlier answer began with.
pub(crate) async fn task_timeline(
    app: Arc<AppState>,
    sid: Id,
    task: TaskId,
    input: &Fields,
) -> Result<Value, Error> {
    let before = match input.get("before") {
        Some(Value::String(cursor)) => Some(
            cursor
                .parse::<Cursor>()
                .map_err(|refused| Error::bad_request(refused.to_string()))?,
        ),
        _ => None,
    };
    let session = sid.clone();
    looked_at(app, sid, move |locked, plan, facts| {
        let (timeline, is_off) = locked.task_timeline(session.as_str(), &plan, &task, before);
        let answer = facts
            .tell(&plan)
            .task_timeline(&task, is_off, timeline)
            .ok_or_else(|| Error::not_found("the plan has no such task"))?;
        Ok(serde_json::to_value(answer)?)
    })
    .await
}

/// How many agents worked for a phase of that plan.
pub(crate) async fn phase_agents(
    app: Arc<AppState>,
    sid: Id,
    phase: String,
) -> Result<Value, Error> {
    looked_at(app, sid, move |_, plan, facts| {
        let answer = facts
            .tell(&plan)
            .phase_agents(&phase)
            .ok_or_else(|| Error::not_found("the plan has no such phase"))?;
        Ok(serde_json::to_value(answer)?)
    })
    .await
}

/// Looks at the plan of the initiative the session names, if that is due, and answers with `answer`
/// under the board-write lock.
pub(super) async fn looked_at<R: Send + 'static>(
    app: Arc<AppState>,
    sid: Id,
    answer: impl FnOnce(&mut Locked<'_>, Arc<Plan>, PlanFacts) -> Result<R, Error> + Send + 'static,
) -> Result<R, Error> {
    let session = sid.clone();
    let looks = app
        .with_lock(move |locked| {
            let board = locked.load(&session)?;
            let directory = directory_to_show(&board)?;
            Ok(locked
                .app()
                .initiatives
                .refresh_one(directory, Instant::now()))
        })
        .await?;
    looks.finished().await;
    // The board may have changed during the look, so nothing of it is taken over from before.
    app.with_lock(move |locked| {
        let board = locked.load(&sid)?;
        let directory = directory_to_show(&board)?;
        let plan = locked.app().initiatives.plan(directory).ok_or_else(|| {
            Error::rejected(
                StatusCode::SERVICE_UNAVAILABLE,
                "the initiative has not been read yet",
            )
        })?;
        let live = locked.store().is_live(sid.as_str())?;
        let facts = locked.plan_facts(sid.as_str(), &board, &plan, live);
        answer(locked, plan, facts)
    })
    .await
}

fn directory_to_show(board: &Board) -> Result<&str, Error> {
    named_directory(board).ok_or_else(|| Error::not_found("this session names no initiative"))
}

/// Names the initiative directory of the session, or takes it back with `directory: null`, and
/// answers with the session. A directory that is refused leaves the session as it was.
pub(crate) async fn name(app: Arc<AppState>, sid: Id, input: &Fields) -> Result<Value, Error> {
    let named = match input.get("directory") {
        Some(Value::String(directory)) => {
            Some(app.initiatives.read_named(directory.clone()).await?)
        }
        Some(Value::Null) => None,
        _ => {
            return Err(Error::bad_request(
                "directory must be the path of an initiative directory, or null",
            ));
        }
    };
    app.with_lock(move |locked| {
        let mut board = locked.load(&sid)?;
        board.set_initiative_dir(named.as_ref().map(|named| named.directory.as_str()));
        board.session_mut().set_updated_at(&locked.stamp());
        locked.store().touch(&mut board)?;
        locked.save(sid.as_str(), &board)?;
        if let Some(named) = named {
            locked.app().initiatives.keep(named);
        }
        sessions::view(locked, &sid, &board)
    })
    .await
}

/// The initiative directories that the sessions name.
pub(super) fn named_directories(locked: &mut Locked<'_>) -> Result<BTreeSet<String>, Error> {
    let boards = locked.all_boards()?;
    Ok(boards
        .iter()
        .filter_map(|(_, board)| named_directory(board.as_ref().ok()?))
        .map(str::to_owned)
        .collect())
}

/// The directory the session names. A stored path that is not absolute was not named here, and
/// would be looked for in the server's own directory.
pub(crate) fn named_directory(board: &Board) -> Option<&str> {
    board
        .initiative_dir()
        .filter(|directory| Path::new(directory).is_absolute())
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;
    use std::sync::mpsc::{Receiver, Sender, channel};
    use std::time::Duration;

    use board_core::initiative::{Problem, Reading};
    use jiff::Timestamp;
    use serde_json::json;
    use tokio::sync::Notify;

    use super::*;
    use crate::handlers::{board, new_board};
    use crate::initiative_readings::{Files, InitiativeReadings};
    use crate::starting_fixture::Fixture;

    /// Files on a disk that does not answer until the sender is dropped.
    struct HangingFiles {
        held: Mutex<Receiver<()>>,
        /// Notified when a call has arrived at the disk.
        begun: Arc<Notify>,
    }

    impl HangingFiles {
        fn new() -> (Sender<()>, Self) {
            let (release, held) = channel();
            let files = Self {
                held: Mutex::new(held),
                begun: Arc::default(),
            };
            (release, files)
        }

        fn hang(&self) {
            self.begun.notify_one();
            let _ = self.held.lock().unwrap().recv();
        }
    }

    impl Files for HangingFiles {
        fn check(&self, directory: &str) -> Result<String, Problem> {
            self.hang();
            Ok(directory.to_owned())
        }

        fn look(&self, _: &mut Reading, _: Timestamp) {
            self.hang();
        }
    }

    /// A state over hanging files, and a session `s` that names a directory on them.
    fn over_hanging_files() -> (Fixture, Sender<()>, Arc<Notify>) {
        let mut fixture = Fixture::new();
        let (release, files) = HangingFiles::new();
        let begun = Arc::clone(&files.begun);
        Arc::get_mut(&mut fixture.app).unwrap().initiatives =
            InitiativeReadings::over(Arc::new(files), Duration::from_millis(50));
        let mut board = new_board();
        board.set_initiative_dir(Some("/work/plan"));
        fixture.app.lock().store().save("s", &board).unwrap();
        (fixture, release, begun)
    }

    fn sid() -> Id {
        Id::parse("s").unwrap()
    }

    #[tokio::test]
    async fn a_disk_that_hangs_holds_up_no_reply_and_not_the_board() {
        let (fixture, _release, _) = over_hanging_files();
        let begun = Instant::now();

        let app = Arc::clone(&fixture.app);
        let shown = tokio::spawn(async move { board::get(app, &Fields::new()).await });
        tokio::time::sleep(Duration::from_millis(100)).await;
        fixture
            .app
            .with_lock(|locked| Ok(locked.load(&sid())?))
            .await
            .unwrap();
        assert!(begun.elapsed() < Duration::from_millis(400));

        let shown = shown.await.unwrap().unwrap();
        assert_eq!(shown["sessions"][0]["id"], "s");
        assert_eq!(shown["sessions"][0].get("initiative"), None);
        assert!(begun.elapsed() < Duration::from_secs(1));

        let refused = get(Arc::clone(&fixture.app), sid()).await.unwrap_err();
        assert_eq!(refused.reply().unwrap().0, StatusCode::SERVICE_UNAVAILABLE);
    }

    #[tokio::test]
    async fn a_plan_is_answered_for_what_the_session_names_after_the_look() {
        for (now_names, status) in [
            (Some("/work/other"), StatusCode::SERVICE_UNAVAILABLE),
            (None, StatusCode::NOT_FOUND),
        ] {
            let (fixture, release, look_began) = over_hanging_files();
            let asked = tokio::spawn(get(Arc::clone(&fixture.app), sid()));
            look_began.notified().await;

            let mut board = new_board();
            board.set_initiative_dir(now_names);
            fixture.app.lock().save("s", &board).unwrap();
            drop(release);

            let refused = asked.await.unwrap().unwrap_err();
            assert_eq!(refused.reply().unwrap().0, status, "{now_names:?}");
        }
    }

    #[tokio::test]
    async fn a_session_deleted_during_the_look_has_no_plan() {
        let (fixture, release, look_began) = over_hanging_files();
        let asked = tokio::spawn(get(Arc::clone(&fixture.app), sid()));
        look_began.notified().await;

        fixture.app.lock().delete("s").unwrap();
        drop(release);

        let refused = asked.await.unwrap().unwrap_err();
        assert_eq!(refused.reply().unwrap().0, StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn naming_a_directory_on_a_disk_that_hangs_is_given_up() {
        let (fixture, _release, _) = over_hanging_files();
        let body = json!({"directory": "/work/other"});

        let refused = name(Arc::clone(&fixture.app), sid(), body.as_object().unwrap())
            .await
            .unwrap_err();

        assert_eq!(refused.reply().unwrap().0, StatusCode::SERVICE_UNAVAILABLE);
        let board = fixture.app.lock().load(&sid()).unwrap();
        assert_eq!(board.initiative_dir(), Some("/work/plan"));
    }
}
