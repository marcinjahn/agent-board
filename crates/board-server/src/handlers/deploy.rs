use std::sync::Arc;

use board_core::board::Fields;
use board_core::deployments::{WaitedRow, latest_row_of};
use board_core::pull_request::PullRequest;
use serde::Serialize;
use serde_json::{Value, json};

use crate::error::Error;
use crate::routes::Id;
use crate::state::{AppState, Locked};
use crate::typed_delivery;

/// Where the deployment of a pull request stands.
pub(crate) fn get(locked: &Locked<'_>, query: &Fields) -> Result<Value, Error> {
    let url = query.get("url").and_then(Value::as_str);
    let status = locked.deploys().status(url, locked.at())?;
    Ok(serde_json::to_value(status)?)
}

/// How many pull requests [`rows_of`] answers for at once.
const MAX_PULLS: usize = 50;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct HeldRow {
    #[serde(flatten)]
    row: WaitedRow,
    /// Whether the session whose board holds the row runs.
    hub_live: bool,
}

/// The latest row of each pull request that `pulls` names, `null` for one without a row, in the
/// order of the request.
///
/// It reads every board, so the answer must hold nothing but these rows.
pub(crate) fn rows_of(locked: &Locked<'_>, query: &Fields) -> Result<Value, Error> {
    let pulls = named_pulls(query.get("pulls").and_then(Value::as_str))?;
    let boards = locked.store().boards()?;
    let answers = pulls
        .iter()
        .map(|pull| {
            let row = match latest_row_of(&boards, pull) {
                Some((sid, row)) => Some(HeldRow {
                    row,
                    hub_live: locked.store().is_live(sid)?,
                }),
                None => None,
            };
            Ok(json!({"pull": pull.url(), "row": row}))
        })
        .collect::<Result<Vec<_>, Error>>()?;
    Ok(json!({"pulls": answers}))
}

/// The pull requests of a list of addresses with white space between them.
fn named_pulls(addresses: Option<&str>) -> Result<Vec<PullRequest>, Error> {
    let addresses: Vec<&str> = addresses.unwrap_or_default().split_whitespace().collect();
    if addresses.is_empty() {
        return Err(Error::bad_request("name at least one pull request"));
    }
    if addresses.len() > MAX_PULLS {
        return Err(Error::bad_request(format!(
            "name at most {MAX_PULLS} pull requests at once"
        )));
    }
    addresses
        .into_iter()
        .map(|address| {
            PullRequest::from_url(address).ok_or_else(|| {
                Error::bad_request(format!("not the URL of a GitHub pull request: {address}"))
            })
        })
        .collect()
}

/// Puts a pull request on the board of the deploy hub as requested, unless its deployment is
/// under way or done. The request is then typed into the hub's session.
pub(crate) async fn request(app: Arc<AppState>, body: Fields) -> Result<Value, Error> {
    let placed = app
        .with_lock(move |locked| Ok(locked.deploys().request(body.get("url"), locked.at())?))
        .await?;
    if let Some(hub) = placed.session.as_deref().and_then(Id::parse) {
        typed_delivery::start(&app, &hub);
    }
    Ok(serde_json::to_value(placed)?)
}
