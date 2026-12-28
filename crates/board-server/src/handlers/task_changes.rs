//! The changes of a task or of a phase of the plan a session names.
//!
//! What the plan and the agents' work say is gathered under the board-write lock. The repository is
//! read after the lock is given back.

use std::sync::Arc;

use board_core::board::Fields;
use board_core::pull_request::PullRequest;
use board_core::task_activity::TaskId;
use serde::Serialize;
use serde_json::Value;

use crate::error::Error;
use crate::handlers::initiative::looked_at;
use crate::routes::Id;
use crate::state::AppState;
use crate::task_changes::{Answer, Asked, AskedTask, ChangesFailure, Unavailable};

/// The changes of the task.
pub(crate) async fn task(app: Arc<AppState>, sid: Id, task: TaskId) -> Result<Value, Error> {
    let changes = app.task_changes();
    match gather(app, sid, task.phase, Some(task.task)).await? {
        Some(asked) => reply(changes.task(&asked).await.map(Answer::Changes)),
        None => switched_off(),
    }
}

/// One file of the changes of the task, the one `path` in the query names.
pub(crate) async fn task_file(
    app: Arc<AppState>,
    sid: Id,
    task: TaskId,
    input: &Fields,
) -> Result<Value, Error> {
    file(app, sid, task.phase, Some(task.task), input).await
}

/// The changes of the whole phase.
pub(crate) async fn phase(app: Arc<AppState>, sid: Id, phase: String) -> Result<Value, Error> {
    let changes = app.task_changes();
    match gather(app, sid, phase, None).await? {
        Some(asked) => reply(changes.phase(&asked).await.map(Answer::Changes)),
        None => switched_off(),
    }
}

/// One file of the changes of the phase, or of its task that `task` in the query names.
pub(crate) async fn phase_file(
    app: Arc<AppState>,
    sid: Id,
    phase: String,
    input: &Fields,
) -> Result<Value, Error> {
    let task = match input.get("task") {
        Some(Value::String(task)) => Some(task.clone()),
        _ => None,
    };
    file(app, sid, phase, task, input).await
}

async fn file(
    app: Arc<AppState>,
    sid: Id,
    phase: String,
    task: Option<String>,
    input: &Fields,
) -> Result<Value, Error> {
    let Some(Value::String(path)) = input.get("path") else {
        return Err(Error::bad_request("path must name a changed file"));
    };
    let changes = app.task_changes();
    match gather(app, sid, phase, task).await? {
        Some(asked) => reply(
            changes
                .file(&asked, path.as_bytes())
                .await
                .map(Answer::<()>::File),
        ),
        None => switched_off(),
    }
}

/// What the changes are read by, for the phase or for its task `task`. `None` while the setting has
/// nothing of the work on tasks kept.
async fn gather(
    app: Arc<AppState>,
    sid: Id,
    phase: String,
    task: Option<String>,
) -> Result<Option<Asked>, Error> {
    let session = sid.clone();
    looked_at(app, sid, move |locked, plan, _| {
        let recorded = plan.recorded_phase(&phase);
        let is_planned = |task: &String| {
            recorded
                .iter()
                .flat_map(|recorded| &recorded.tasks)
                .any(|planned| planned.id == *task)
        };
        if task.as_ref().is_some_and(|task| !is_planned(task)) {
            return Err(Error::not_found("the plan has no such task"));
        }
        let recorded = recorded.ok_or_else(|| Error::not_found("the plan has no such phase"))?;

        let activities = locked.task_activities();
        if activities.is_off() {
            return Ok(None);
        }
        let id = task.map(|task| TaskId::new(phase.as_str(), task));
        let workspaces = activities.workspaces(
            session.as_str(),
            &plan.activity_plan(),
            &phase,
            id.as_ref(),
        );
        let pull_request_head = recorded
            .pr_url
            .as_deref()
            .and_then(PullRequest::from_url)
            .and_then(|address| {
                let answers = locked.app().plan_answers.known();
                answers.pull_request(&address)?.head
            });
        Ok(Some(Asked {
            phase: recorded,
            phase_workspace: workspaces.phase,
            pull_request_head,
            task: id.map(|id| AskedTask {
                id: id.task,
                workspace: workspaces.task,
            }),
        }))
    })
    .await
}

/// A reading that failed is an answer too; only a path that names no changed file is a wrong
/// question.
fn reply<T: Serialize>(told: Result<Answer<T>, ChangesFailure>) -> Result<Value, Error> {
    let answer = match told {
        Ok(answer) => answer,
        Err(failure) => Answer::Unavailable(
            failure
                .unavailable()
                .ok_or_else(|| Error::bad_request(failure.to_string()))?,
        ),
    };
    Ok(serde_json::to_value(answer)?)
}

fn switched_off() -> Result<Value, Error> {
    let answer = Answer::<()>::Unavailable(Unavailable::SwitchedOff);
    Ok(serde_json::to_value(answer)?)
}
