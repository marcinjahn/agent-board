//! What the owner is shown of the queue, what waits for them and what they can do.

use std::collections::BTreeSet;
use std::hash::{DefaultHasher, Hash, Hasher};

use jiff::Timestamp;
use serde::{Serialize, Serializer};
use serde_json::Value;

use super::DeployQueue;
use super::entry::{DeployNote, Entry, EntryState, Hold, Question, Requester, Signal};
use super::facts::{Facts, HubFacts, Offer, ShownSession, Standing};
use super::lines::{Line, ShownKind};
use super::refusal::{KEYLESS, QueueRefusal};
use crate::deploy::{DEPLOY_OVER, taken_pull};
use crate::deploy_follow::{Followed, FollowedPullView};
use crate::deploy_lines::ReadingKind;
use crate::deployment_wait::WaitingView;
use crate::deployments::{Address, RowState, RunState, run_state};
use crate::hub_message::HubMessage;
use crate::pull_request::PullRequest;
use crate::time;
use crate::typed_delivery::TypedState;

/// Everything the page of the deployments shows.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct DeploysAnswer {
    /// It differs when anything else in the answer does.
    pub stamp: String,
    pub hub: HubView,
    pub entries: Vec<EntryView>,
    pub offers: Vec<Offer>,
    /// The pull requests waited for that the queue does not hold and are followed all the same.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub followed: Vec<FollowedPullView>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum HubState {
    None,
    Starting,
    Running,
    Paused,
    /// A session says it is the hub and waits to be accepted.
    Declared,
    /// The last start ended without a hub.
    Failed,
    /// The accepted hub has no session key.
    Keyless,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HubView {
    pub state: HubState,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sid: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub location: Option<String>,
    #[serde(
        with = "time::optional_millis",
        skip_serializing_if = "Option::is_none"
    )]
    pub since: Option<Timestamp>,
    /// Whether the accepted hub reads deploy notes. Said only when it does.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub notes: bool,
    /// Whether the accepted hub is typed what is read of the deployments. Said only when it is.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub lines: bool,
    /// How many entries need a hub while none lives.
    pub needing: usize,
    /// Whether the owner is offered to start a hub.
    pub can_start: bool,
    /// Why the last start failed, or what is missing, in one sentence.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub problem: Option<String>,
    /// There is one also beside a hub that lives, as the owner may let another take over.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub to_accept: Option<HubToAccept>,
}

/// A session that says it is the hub and waits to be accepted.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct HubToAccept {
    pub sid: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum LineState {
    Due,
    Sent,
    Confirmed,
    Unconfirmed,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct LineView {
    pub kind: ShownKind,
    pub state: LineState,
    #[serde(with = "time::millis")]
    pub at: Timestamp,
    #[serde(rename = "ref", skip_serializing_if = "Option::is_none")]
    pub reference: Option<i64>,
    /// The address of the run it is about, if it is about one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
}

/// What a reading asks of the owner while there is no hub.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Need {
    pub kind: ReadingKind,
    /// Since when, which tells one such event from the next.
    pub since: Timestamp,
}

/// The page is told the kind only.
impl Serialize for Need {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.kind.need())
    }
}

/// What the lines about readings add to an entry.
#[derive(Debug, Default)]
pub(crate) struct Heard {
    pub(crate) lines: Vec<LineView>,
    pub(crate) need: Option<Need>,
    /// Whether a line that "Send again" repeats is among them.
    pub(crate) is_lost: bool,
}

/// The heading an entry is shown under.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Section {
    Waiting,
    UnderWay,
    Deployed,
}

/// What an entry waits for the owner with.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Waits {
    Held,
    Failed,
    Asks,
    NeedsHub,
    NoteUnread,
}

/// What the owner can do with an entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Action {
    Note,
    GoOn,
    CallOff,
    GiveUp,
    DeployAgain,
    Resend,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EntryView {
    pub id: String,
    pub url: String,
    pub owner: String,
    pub repo: String,
    pub number: Option<u64>,
    pub title: Option<String>,
    pub order: u64,
    pub state: EntryState,
    pub requested_by: Requester,
    #[serde(with = "time::millis")]
    pub requested_at: Timestamp,
    #[serde(
        with = "time::optional_millis",
        skip_serializing_if = "Option::is_none"
    )]
    pub finished_at: Option<Timestamp>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub offered_by: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<DeployNote>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hold: Option<Hold>,
    pub signals: Vec<Signal>,
    pub runs: Vec<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hub_note: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub question: Option<Question>,
    pub lines: Vec<LineView>,
    pub section: Section,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub waits: Option<Waits>,
    /// Why it needs a hub, if a reading says why. Only with [`Waits::NeedsHub`].
    #[serde(skip_serializing_if = "Option::is_none")]
    pub needs: Option<Need>,
    pub can: Vec<Action>,
    /// The sessions that wait for it.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub waiting: Vec<WaitingView>,
    /// What was read of it from GitHub. The queue itself knows nothing of that.
    #[serde(flatten)]
    pub followed: Option<Followed>,
}

/// What the board's own answer tells of the deployments.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeploysSummary {
    /// That of the [`DeploysAnswer`].
    pub stamp: String,
    /// How many `calls` there are.
    pub waiting: usize,
    pub under_way: usize,
    pub offered: usize,
    pub calls: Vec<Call>,
}

/// What a [`Call`] is about: what an entry waits with, or a session that waits to be accepted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CallKind {
    Accept,
    #[serde(untagged)]
    Entry(Waits),
}

/// One thing the owner is called for.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Call {
    /// The same while the owner is called for the same thing, so that they are told once.
    pub key: String,
    pub kind: CallKind,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub repo: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub number: Option<u64>,
    /// The entry's [`needs`](EntryView::needs).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub needs: Option<Need>,
}

/// What a pull request's own item tells of its deployment.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(untagged)]
pub enum PullDeploy {
    /// Whether a request for it is taken. It is only said when it is.
    Can {
        can: bool,
    },
    Entry {
        id: String,
        state: EntryState,
    },
}

impl DeployQueue {
    #[must_use]
    pub fn answer(&self, facts: &Facts<'_>) -> DeploysAnswer {
        self.answer_hearing(facts, false, &|_| Heard::default())
    }

    /// The [`answer`](Self::answer) with what the lines about readings add. `takes_lines` is
    /// whether the accepted hub is typed them.
    pub(crate) fn answer_hearing(
        &self,
        facts: &Facts<'_>,
        takes_lines: bool,
        hears: &dyn Fn(&Entry) -> Heard,
    ) -> DeploysAnswer {
        let hub = self.hub_view_hearing(facts, takes_lines, hears);
        let entries: Vec<EntryView> = self
            .in_order()
            .into_iter()
            .map(|entry| self.view_hearing(entry, facts, hears(entry)))
            .collect();
        let offers: Vec<Offer> = facts
            .offers
            .iter()
            .filter(|offer| self.is_offered(offer, facts.owners))
            .cloned()
            .collect();
        DeploysAnswer {
            stamp: String::new(),
            hub,
            entries,
            offers,
            followed: Vec::new(),
        }
        .stamped()
    }

    /// What the board's own answer tells, or `None` while there is no entry, no offer, no session
    /// to accept and nothing followed for a waiting session.
    #[must_use]
    pub fn summary(&self, facts: &Facts<'_>) -> Option<DeploysSummary> {
        self.summary_of(&self.answer(facts), facts)
    }

    /// The [`summary`](Self::summary) with the stamp of `answer`, which is this queue's own with
    /// what was read from GitHub.
    #[must_use]
    pub fn summary_of(&self, answer: &DeploysAnswer, facts: &Facts<'_>) -> Option<DeploysSummary> {
        let is_empty =
            answer.entries.is_empty() && answer.offers.is_empty() && answer.followed.is_empty();
        if is_empty && facts.hub.declared.is_none() {
            return None;
        }
        let calls = self.calls(answer, facts);
        Some(DeploysSummary {
            stamp: answer.stamp.clone(),
            waiting: calls.len(),
            under_way: answer
                .entries
                .iter()
                .filter(|entry| entry.section == Section::UnderWay)
                .count(),
            offered: answer.offers.len(),
            calls,
        })
    }

    /// One entry as the [`answer`](Self::answer) has it.
    ///
    /// # Errors
    ///
    /// Returns [`QueueRefusal`] when there is no such entry.
    pub fn view(&self, id: &str, facts: &Facts<'_>) -> Result<EntryView, QueueRefusal> {
        self.entry(id)
            .map(|entry| self.view_hearing(entry, facts, Heard::default()))
    }

    /// The hub as the [`answer`](Self::answer) has it.
    #[must_use]
    pub fn hub_view(&self, facts: &Facts<'_>) -> HubView {
        self.hub_view_hearing(facts, false, &|_| Heard::default())
    }

    pub(crate) fn hub_view_hearing(
        &self,
        facts: &Facts<'_>,
        takes_lines: bool,
        hears: &dyn Fn(&Entry) -> Heard,
    ) -> HubView {
        let hub = &facts.hub;
        let (state, problem) = self.hub_state(hub);
        let (sid, shown, since) = match state {
            HubState::Declared => {
                let sid = hub.declared.map(|session| session.sid);
                let shown = hub.declared.map_or_default(|session| session.shown);
                let since = self
                    .declared
                    .iter()
                    .find(|known| Some(known.sid.as_str()) == sid)
                    .map(|known| known.since);
                (sid, shown, since)
            }
            _ if hub.standing != Standing::Ended => {
                let accepted = self.hub.as_ref();
                (
                    accepted.map(|accepted| accepted.sid.as_str()),
                    hub.shown,
                    accepted.map(|accepted| accepted.since),
                )
            }
            _ => (None, ShownSession::default(), None),
        };
        let accepted = self
            .hub
            .as_ref()
            .filter(|_| matches!(state, HubState::Running | HubState::Paused))
            .filter(|accepted| accepted.declared);
        HubView {
            state,
            sid: sid.map(str::to_owned),
            title: shown.title.map(str::to_owned),
            location: shown.location.map(str::to_owned),
            since,
            notes: accepted.is_some_and(|accepted| accepted.reads_notes),
            lines: takes_lines && accepted.is_some(),
            needing: if self.has_living_hub(hub) {
                0
            } else {
                self.entries
                    .iter()
                    .filter(|entry| {
                        entry.needs_hands()
                            || (!entry.state.is_finished() && hears(entry).need.is_some())
                    })
                    .count()
            },
            can_start: hub.may_start(),
            problem: problem.map(str::to_owned),
            to_accept: hub.declared.map(|session| HubToAccept {
                sid: session.sid.to_owned(),
                title: session.shown.title.map(str::to_owned),
            }),
        }
    }

    /// How the hub stands, and the sentence on it if there is one.
    fn hub_state<'a>(&self, facts: &HubFacts<'a>) -> (HubState, Option<&'a str>) {
        let accepted = self.hub.as_ref();
        if let Some(hub) = accepted.filter(|_| facts.is_usable()) {
            return match facts.failure {
                _ if facts.standing == Standing::Paused => (HubState::Paused, None),
                _ if hub.declared => (HubState::Running, None),
                Some(failure) => (HubState::Failed, Some(failure)),
                None => (HubState::Starting, None),
            };
        }
        if facts.starting {
            (HubState::Starting, None)
        } else if facts.declared.is_some() {
            (HubState::Declared, None)
        } else if accepted.is_some() && facts.standing == Standing::Keyless {
            (HubState::Keyless, Some(KEYLESS))
        } else if let Some(failure) = facts.failure {
            (HubState::Failed, Some(failure))
        } else {
            (HubState::None, facts.missing)
        }
    }

    pub(crate) fn view_hearing(&self, entry: &Entry, facts: &Facts<'_>, heard: Heard) -> EntryView {
        let waits = self.waits(entry, &facts.hub, heard.need);
        let section = if entry.state.is_finished() {
            Section::Deployed
        } else if waits.is_some() {
            Section::Waiting
        } else {
            Section::UnderWay
        };
        let can = self.can(entry, facts, heard.is_lost);
        let mut lines: Vec<LineView> = entry
            .lines
            .iter()
            .map(|line| line.view(ShownKind::Press(line.kind), None, facts.now))
            .chain(heard.lines)
            .collect();
        lines.sort_by_key(|line| line.at);
        EntryView {
            id: entry.id.clone(),
            url: entry.url.clone(),
            owner: entry.owner.clone(),
            repo: entry.repo.clone(),
            number: entry.number,
            title: entry.title.clone(),
            order: entry.order,
            state: entry.state,
            requested_by: entry.requested_by,
            requested_at: entry.requested_at,
            finished_at: entry.finished_at,
            offered_by: entry.offered_by.clone(),
            note: entry.note.clone(),
            hold: entry.hold.clone(),
            signals: entry.signals.clone(),
            runs: entry.runs.clone(),
            hub_note: entry.hub_note.clone(),
            question: entry.question.clone(),
            lines,
            section,
            waits,
            needs: heard.need.filter(|_| waits == Some(Waits::NeedsHub)),
            can,
            waiting: Vec::new(),
            followed: None,
        }
    }

    fn waits(&self, entry: &Entry, hub: &HubFacts<'_>, need: Option<Need>) -> Option<Waits> {
        const FAILED: EntryState = EntryState::Taken(RowState::Failed);
        const NEEDS_YOU: EntryState = EntryState::Taken(RowState::NeedsYou);
        let lives = self.has_living_hub(hub);
        if entry.state.is_finished() || (lives && entry.is_called_off()) {
            None
        } else if entry.state == FAILED {
            Some(Waits::Failed)
        } else if entry.hold.is_some() {
            Some(Waits::Held)
        } else if lives && self.is_unread(entry) {
            Some(Waits::NoteUnread)
        } else if entry.state == NEEDS_YOU {
            Some(Waits::Asks)
        } else if !lives && !hub.is_coming() && (entry.needs_hands() || need.is_some()) {
            Some(Waits::NeedsHub)
        } else {
            None
        }
    }

    fn can(&self, entry: &Entry, facts: &Facts<'_>, lost_reading: bool) -> Vec<Action> {
        let lives = self.has_living_hub(&facts.hub);
        let is_lost = lost_reading || entry.has_unconfirmed(facts.now);
        if lives && entry.is_called_off() {
            return is_lost.then_some(Action::Resend).into_iter().collect();
        }
        let is_open = !entry.state.is_finished();
        let is_failed = entry.state == EntryState::Taken(RowState::Failed);
        let is_takeable = taken_pull(Some(&entry.url), facts.owners).is_ok();
        [
            (Action::Note, is_open),
            (Action::GoOn, entry.hold.is_some()),
            (
                Action::CallOff,
                is_open && !is_failed && (!lives || entry.awaits_owner()),
            ),
            (Action::GiveUp, is_failed),
            (Action::DeployAgain, is_takeable && may_be_requested(entry)),
            (Action::Resend, is_open && is_lost),
        ]
        .into_iter()
        .filter_map(|(action, is_possible)| is_possible.then_some(action))
        .collect()
    }

    /// What the owner is called for. An entry whose question is an open item is not among it: that
    /// item calls on the board of its session.
    fn calls(&self, answer: &DeploysAnswer, facts: &Facts<'_>) -> Vec<Call> {
        let accept = facts.hub.declared.map(|session| Call {
            key: format!("accept:{}", session.sid),
            kind: CallKind::Accept,
            id: None,
            repo: None,
            number: None,
            needs: None,
        });
        let entries = answer.entries.iter().filter_map(|view| {
            let is_asked_elsewhere = view
                .question
                .as_ref()
                .is_some_and(|question| facts.open_questions.contains(question));
            let waits = view
                .waits
                .filter(|waits| *waits != Waits::Asks || !is_asked_elsewhere)?;
            let entry = self.entry(&view.id).ok()?;
            Some(Call {
                key: self.call_key(entry, waits, view.needs),
                kind: CallKind::Entry(waits),
                id: Some(entry.id.clone()),
                repo: Some(entry.repo.clone()),
                number: entry.number,
                needs: view.needs,
            })
        });
        accept.into_iter().chain(entries).collect()
    }

    fn call_key(&self, entry: &Entry, waits: Waits, need: Option<Need>) -> String {
        let hub = self.last_hub.as_deref().unwrap_or_default();
        let id = &entry.id;
        let since = entry.state_since.as_millisecond();
        match waits {
            Waits::Held => {
                let held = entry
                    .hold
                    .as_ref()
                    .map_or(since, |hold| hold.since.as_millisecond());
                format!("held:{id}:{held}")
            }
            Waits::Failed => format!("failed:{id}:{since}"),
            Waits::Asks => format!("asks:{id}:{since}"),
            Waits::NeedsHub => {
                let requested = entry.requested_at.as_millisecond();
                match need {
                    // One call for each event.
                    Some(Need { kind, since }) => format!(
                        "needs_hub:{id}:{requested}:{}:{}",
                        kind.need(),
                        since.as_millisecond()
                    ),
                    None => format!("needs_hub:{id}:{requested}:{hub}"),
                }
            }
            Waits::NoteUnread => {
                let noted = entry
                    .note
                    .as_ref()
                    .map_or(since, |note| note.at.as_millisecond());
                format!("note_unread:{id}:{noted}:{hub}")
            }
        }
    }

    /// What the item of a pull request tells of its deployment: that a request for it is taken, or
    /// the entry it has. `is_open` is whether the item is. `None` when there is neither.
    #[must_use]
    pub fn pull_deploy(
        &self,
        pull: &PullRequest,
        is_open: bool,
        owners: &BTreeSet<String>,
    ) -> Option<PullDeploy> {
        let entry = self
            .position_of(&Address::PullRequest(pull.clone()))
            .map(|position| &self.entries[position]);
        let is_taken = is_open && taken_pull(Some(&pull.url()), owners).is_ok();
        if is_taken && entry.is_none_or(may_be_requested) {
            return Some(PullDeploy::Can { can: true });
        }
        entry.map(|entry| PullDeploy::Entry {
            id: entry.id.clone(),
            state: entry.state,
        })
    }

    fn is_offered(&self, offer: &Offer, owners: &BTreeSet<String>) -> bool {
        PullRequest::from_url(&offer.url).is_some_and(|pull| {
            matches!(
                self.pull_deploy(&pull, true, owners),
                Some(PullDeploy::Can { .. })
            )
        })
    }

    fn in_order(&self) -> Vec<&Entry> {
        let mut entries: Vec<&Entry> = self.entries.iter().collect();
        entries.sort_by_key(|entry| entry.order);
        entries
    }
}

/// Whether a request for the address of an entry starts a new round.
fn may_be_requested(entry: &Entry) -> bool {
    entry.state != EntryState::Taken(RowState::Succeeded)
        && DEPLOY_OVER.contains(&entry.state.as_str())
}

impl Entry {
    fn has_unconfirmed(&self, now: Timestamp) -> bool {
        self.lines.iter().any(|line| line.is_unconfirmed(now))
    }

    /// Whether it does not get on without a hub. What was merged runs by itself until a workflow
    /// run waits for approval, unless the hub has not heard of a press yet.
    fn needs_hands(&self) -> bool {
        let runs_by_itself = matches!(
            self.state,
            EntryState::Taken(RowState::Merging | RowState::Deploying)
        ) && self.lines.iter().all(Line::is_confirmed)
            && !self
                .runs
                .iter()
                .any(|run| run_state(run) == Some(RunState::WaitingApproval));
        !self.state.is_finished()
            && self.state != EntryState::Taken(RowState::Failed)
            && self.hold.is_none()
            && !runs_by_itself
    }
}

impl<K> HubMessage<K> {
    pub(crate) fn view(&self, kind: ShownKind, url: Option<String>, now: Timestamp) -> LineView {
        LineView {
            kind,
            url,
            state: match self.typed_state(now) {
                None => LineState::Due,
                Some(TypedState::Sending) => LineState::Sent,
                Some(TypedState::Delivered) => LineState::Confirmed,
                Some(TypedState::Failed | TypedState::Unconfirmed) => LineState::Unconfirmed,
            },
            at: self.at,
            reference: self.reference,
        }
    }
}

impl DeploysAnswer {
    /// The answer with the stamp of what it holds now.
    pub(crate) fn stamped(self) -> Self {
        Self {
            stamp: stamp(&(&self.hub, &self.entries, &self.offers, &self.followed)),
            ..self
        }
    }
}

/// A short text that differs when the content does.
fn stamp(content: &impl Serialize) -> String {
    let mut hasher = DefaultHasher::new();
    serde_json::to_string(content)
        .unwrap_or_default()
        .hash(&mut hasher);
    format!("{:016x}", hasher.finish())
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::super::facts::DeclaredSession;
    use super::super::test_support::{
        ENDED, HUB, Hub, ID, OTHER_PULL, PAUSED, PULL, RUN, RUNNING, accept, at, facts, owners,
        queue_with_hub, request, send_all,
    };
    use super::*;
    use crate::delivery_mark::mark;
    use crate::deployments::RunReport;

    const DECLARED: HubFacts<'_> = HubFacts {
        declared: Some(DeclaredSession {
            sid: "by-hand",
            shown: ShownSession {
                title: Some("Hub by hand"),
                location: Some("host"),
            },
        }),
        ..ENDED
    };

    fn view(queue: &DeployQueue, hub: HubFacts<'_>, second: i64) -> EntryView {
        queue.view(ID, &facts(hub, &owners(), at(second))).unwrap()
    }

    fn shown(queue: &DeployQueue, hub: HubFacts<'_>) -> (Section, Option<Waits>, Vec<Action>) {
        let view = view(queue, hub, 10);
        (view.section, view.waits, view.can)
    }

    fn calls(queue: &DeployQueue, hub: HubFacts<'_>) -> Vec<Call> {
        queue
            .summary(&facts(hub, &owners(), at(10)))
            .map_or_default(|summary| summary.calls)
    }

    fn hub_of(queue: &DeployQueue, hub: HubFacts<'_>) -> HubView {
        queue.hub_view(&facts(hub, &owners(), at(10)))
    }

    fn set(queue: &mut DeployQueue, state: RowState, second: i64) {
        assert!(
            queue
                .set_state(ID, state, None, at(second))
                .unwrap()
                .changed
        );
    }

    fn hold(queue: &mut DeployQueue, second: i64) {
        assert!(queue.hold(ID, "production", at(second)).unwrap().changed);
    }

    fn requested(hub: Hub) -> DeployQueue {
        let mut queue = queue_with_hub(hub);
        request(&mut queue, PULL, None, at(1));
        queue
    }

    fn offer(url: &str) -> Offer {
        Offer {
            sid: "worker".to_owned(),
            item: "my-pr".to_owned(),
            url: url.to_owned(),
            owner: "example-org".to_owned(),
            repo: "shop".to_owned(),
            number: 42,
            title: "Add a basket".to_owned(),
        }
    }

    #[test]
    fn the_answer_has_the_members_the_page_reads() {
        let mut queue = queue_with_hub(Hub::ReadsNotes);
        request(&mut queue, PULL, Some("wait"), at(1));
        send_all(&mut queue, 7, at(2));
        hold(&mut queue, 3);
        let hub = HubFacts {
            shown: ShownSession {
                title: Some("Deploy hub"),
                location: Some("cage"),
            },
            ..RUNNING
        };
        let offers = [offer(OTHER_PULL)];
        let owners = owners();
        let facts = Facts {
            offers: &offers,
            ..facts(hub, &owners, at(4))
        };
        let time = |second| time::format_millis(at(second));
        let answer = queue.answer(&facts);
        assert_eq!(
            json!(answer),
            json!({
                "stamp": answer.stamp,
                "hub": {
                    "state": "running",
                    "sid": HUB,
                    "title": "Deploy hub",
                    "location": "cage",
                    "since": time(0),
                    "notes": true,
                    "needing": 0,
                    "canStart": false,
                },
                "entries": [{
                    "id": ID,
                    "url": PULL,
                    "owner": "example-org",
                    "repo": "shop",
                    "number": 42,
                    "title": null,
                    "order": 1,
                    "state": "needs_you",
                    "requestedBy": "owner",
                    "requestedAt": time(1),
                    "note": {"text": "wait", "at": time(1)},
                    "hold": {"before": "production", "since": time(3)},
                    "signals": [],
                    "runs": [],
                    "lines": [{
                        "kind": "requested",
                        "state": "confirmed",
                        "at": time(1),
                        "ref": 7,
                    }],
                    "section": "waiting",
                    "waits": "held",
                    "can": ["note", "go_on", "call_off"],
                }],
                "offers": [{
                    "sid": "worker",
                    "item": "my-pr",
                    "url": OTHER_PULL,
                    "owner": "example-org",
                    "repo": "shop",
                    "number": 42,
                    "title": "Add a basket",
                }],
            })
        );
        let held = at(3).as_millisecond();
        assert_eq!(
            json!(queue.summary(&facts)),
            json!({
                "stamp": answer.stamp,
                "waiting": 1,
                "underWay": 0,
                "offered": 1,
                "calls": [{
                    "key": format!("held:{ID}:{held}"),
                    "kind": "held",
                    "id": ID,
                    "repo": "shop",
                    "number": 42,
                }],
            })
        );
    }

    #[test]
    fn the_stamp_differs_when_the_answer_does() {
        let mut queue = requested(Hub::ReadsNotes);
        let owners = owners();
        let stamp = |queue: &DeployQueue| queue.answer(&facts(RUNNING, &owners, at(10))).stamp;
        let before = stamp(&queue);
        assert_eq!(stamp(&queue), before);
        assert!(queue.set_note(ID, Some("wait"), at(2)).unwrap().changed);
        assert_ne!(stamp(&queue), before);
    }

    #[test]
    fn there_is_no_summary_of_nothing() {
        let owners = owners();
        let queue = DeployQueue::default();
        assert_eq!(queue.summary(&facts(ENDED, &owners, at(1))), None);
        let summary = queue.summary(&facts(DECLARED, &owners, at(1))).unwrap();
        assert_eq!(
            json!(summary.calls),
            json!([{"key": "accept:by-hand", "kind": "accept"}])
        );
        assert_eq!(summary.waiting, 1);
    }

    #[test]
    fn an_entry_is_under_way_while_a_hub_lives() {
        let mut queue = requested(Hub::ReadsNotes);
        for hub in [RUNNING, PAUSED] {
            assert_eq!(
                shown(&queue, hub),
                (Section::UnderWay, None, vec![Action::Note, Action::CallOff])
            );
        }
        set(&mut queue, RowState::Merging, 2);
        assert_eq!(
            shown(&queue, RUNNING),
            (Section::UnderWay, None, vec![Action::Note])
        );
    }

    #[test]
    fn a_finished_entry_is_deployed_and_a_failed_one_waits() {
        let mut queue = requested(Hub::ReadsNotes);
        for (state, expected) in [
            (
                RowState::Failed,
                (
                    Section::Waiting,
                    Some(Waits::Failed),
                    vec![Action::Note, Action::GiveUp, Action::DeployAgain],
                ),
            ),
            (RowState::Succeeded, (Section::Deployed, None, vec![])),
            (
                RowState::Cancelled,
                (Section::Deployed, None, vec![Action::DeployAgain]),
            ),
        ] {
            set(&mut queue, state, 2);
            assert_eq!(shown(&queue, RUNNING), expected);
        }
    }

    #[test]
    fn an_entry_that_was_called_off_waits_for_nothing_until_the_hub_calls_again() {
        let mut queue = requested(Hub::ReadsNotes);
        hold(&mut queue, 2);
        assert!(queue.call_off(ID, &RUNNING, at(3)).unwrap().changed);
        assert_eq!(shown(&queue, RUNNING), (Section::UnderWay, None, vec![]));
        send_all(&mut queue, 1, at(4));
        assert_eq!(view(&queue, RUNNING, 60).can, [Action::Resend]);
        set(&mut queue, RowState::Failed, 5);
        assert_eq!(shown(&queue, RUNNING).1, Some(Waits::Failed));
    }

    #[test]
    fn an_entry_the_hub_ended_after_it_was_called_off_can_be_deployed_again() {
        let mut queue = requested(Hub::ReadsNotes);
        hold(&mut queue, 2);
        assert!(queue.call_off(ID, &RUNNING, at(3)).unwrap().changed);
        send_all(&mut queue, 1, at(4));
        set(&mut queue, RowState::Cancelled, 5);
        assert_eq!(
            shown(&queue, RUNNING),
            (Section::Deployed, None, vec![Action::DeployAgain])
        );
    }

    #[test]
    fn an_entry_needs_a_hub_when_none_lives_or_comes() {
        let queue = requested(Hub::ReadsNotes);
        assert_eq!(
            shown(&queue, ENDED),
            (
                Section::Waiting,
                Some(Waits::NeedsHub),
                vec![Action::Note, Action::CallOff]
            )
        );
        let starting = HubFacts {
            starting: true,
            ..ENDED
        };
        for hub in [starting, DECLARED] {
            assert_eq!(shown(&queue, hub).0, Section::UnderWay);
            assert_eq!(hub_of(&queue, hub).needing, 1);
        }
        assert_eq!(hub_of(&queue, RUNNING).needing, 0);
    }

    #[test]
    fn what_was_merged_runs_without_a_hub_until_something_waits() {
        let mut queue = requested(Hub::ReadsNotes);
        set(&mut queue, RowState::Deploying, 2);
        assert_eq!(shown(&queue, ENDED).1, None);

        let run = RunReport {
            url: RUN,
            state: RunState::WaitingApproval,
            label: None,
            stage: None,
        };
        assert!(queue.report_run(ID, &run, at(3)).unwrap().changed);
        assert_eq!(shown(&queue, ENDED).1, Some(Waits::NeedsHub));

        let run = RunReport {
            state: RunState::Running,
            ..run
        };
        assert!(queue.report_run(ID, &run, at(4)).unwrap().changed);
        hold(&mut queue, 5);
        assert!(queue.go_on(ID, at(6)).unwrap().changed);
        assert_eq!(
            shown(&queue, ENDED).1,
            Some(Waits::NeedsHub),
            "the press was not typed yet"
        );
    }

    #[test]
    fn a_note_the_hub_does_not_read_waits_for_the_owner() {
        let mut queue = queue_with_hub(Hub::ReadsNotes);
        request(&mut queue, PULL, Some("wait"), at(1));
        request(&mut queue, OTHER_PULL, None, at(1));
        assert_eq!(calls(&queue, RUNNING).len(), 0);

        accept(&mut queue, "other", Hub::IgnoresNotes, at(2));
        assert_eq!(
            shown(&queue, RUNNING),
            (
                Section::Waiting,
                Some(Waits::NoteUnread),
                vec![Action::Note, Action::CallOff]
            )
        );
        let calls_now = calls(&queue, RUNNING);
        assert_eq!(calls_now.len(), 1);
        assert_eq!(calls_now[0].kind, CallKind::Entry(Waits::NoteUnread));
        assert!(!json!(calls_now).to_string().contains("wait\""));

        accept(&mut queue, "third", Hub::ReadsNotes, at(3));
        assert_eq!(calls(&queue, RUNNING).len(), 0);
    }

    #[test]
    fn a_question_that_is_an_open_item_calls_on_its_own_board_only() {
        let mut queue = requested(Hub::ReadsNotes);
        assert!(queue.ask(ID, Some("which-gate"), at(2)).unwrap().changed);
        assert_eq!(calls(&queue, RUNNING)[0].kind, CallKind::Entry(Waits::Asks));

        let open = [Question {
            sid: HUB.to_owned(),
            item: "which-gate".to_owned(),
        }];
        let owners = owners();
        let asked = Facts {
            open_questions: &open,
            ..facts(RUNNING, &owners, at(3))
        };
        let summary = queue.summary(&asked).unwrap();
        assert_eq!((summary.waiting, summary.under_way), (0, 0));
        assert_eq!(queue.view(ID, &asked).unwrap().section, Section::Waiting);
    }

    #[test]
    fn the_key_of_a_call_changes_when_the_owner_is_called_anew() {
        let mut queue = requested(Hub::ReadsNotes);
        hold(&mut queue, 2);
        let first = calls(&queue, RUNNING).remove(0).key;
        assert!(queue.set_hub_note(ID, "still", at(3)).unwrap().changed);
        assert_eq!(calls(&queue, RUNNING)[0].key, first);
        assert!(queue.go_on(ID, at(4)).unwrap().changed);
        hold(&mut queue, 5);
        let second = calls(&queue, RUNNING).remove(0).key;
        assert_ne!(second, first);

        set(&mut queue, RowState::Failed, 6);
        let failed = calls(&queue, RUNNING).remove(0).key;
        set(&mut queue, RowState::Queued, 7);
        set(&mut queue, RowState::Failed, 8);
        assert_ne!(calls(&queue, RUNNING)[0].key, failed);

        set(&mut queue, RowState::Queued, 9);
        let needs_hub = calls(&queue, ENDED).remove(0).key;
        assert!(queue.hub_ended(HUB, at(10)).changed);
        assert_eq!(calls(&queue, ENDED)[0].key, needs_hub);
        accept(&mut queue, "other", Hub::ReadsNotes, at(11));
        assert!(queue.hub_ended("other", at(12)).changed);
        assert_ne!(calls(&queue, ENDED)[0].key, needs_hub);
    }

    #[test]
    fn the_hub_is_told_in_one_word() {
        let mut accepted = DeployQueue::default();
        assert!(accepted.accept_started(HUB, at(1)).changed);
        let failed = HubFacts {
            failure: Some("It did not say that it is the hub."),
            ..RUNNING
        };
        assert_eq!(hub_of(&accepted, RUNNING).state, HubState::Starting);
        let view = hub_of(&accepted, failed);
        assert_eq!((view.state, view.can_start), (HubState::Failed, false));
        assert_eq!(view.sid.as_deref(), Some(HUB), "it lives and is named");

        assert!(accepted.declare(HUB, true, at(2)).changed);
        assert_eq!(hub_of(&accepted, RUNNING).state, HubState::Running);
        assert_eq!(hub_of(&accepted, PAUSED).state, HubState::Paused);
        let keyless = HubFacts {
            standing: Standing::Keyless,
            ..HubFacts::default()
        };
        let view = hub_of(&accepted, keyless);
        assert_eq!((view.state, view.can_start), (HubState::Keyless, true));
        assert_eq!(view.problem.as_deref(), Some(KEYLESS));
    }

    #[test]
    fn a_hub_can_be_started_when_none_lives_or_comes_and_nothing_is_missing() {
        let mut queue = DeployQueue::default();
        let view = hub_of(&queue, ENDED);
        assert_eq!((view.state, view.can_start), (HubState::None, true));
        assert_eq!((view.sid, view.problem), (None, None));

        let missing = HubFacts {
            missing: Some("No hub can be started here."),
            ..ENDED
        };
        let view = hub_of(&queue, missing);
        assert_eq!((view.state, view.can_start), (HubState::None, false));
        assert!(view.problem.is_some());
        assert!(!missing.is_listening() && ENDED.is_listening());

        let failed = HubFacts {
            failure: Some("It ended."),
            ..ENDED
        };
        let view = hub_of(&queue, failed);
        assert_eq!((view.state, view.can_start), (HubState::Failed, true));

        let starting = HubFacts {
            starting: true,
            ..ENDED
        };
        let view = hub_of(&queue, starting);
        assert_eq!((view.state, view.can_start), (HubState::Starting, false));

        assert!(queue.declare("by-hand", true, at(3)).changed);
        let view = hub_of(&queue, DECLARED);
        assert_eq!((view.state, view.can_start), (HubState::Declared, false));
        assert_eq!(view.sid.as_deref(), Some("by-hand"));
        assert_eq!(view.title.as_deref(), Some("Hub by hand"));
        assert_eq!(view.since, Some(at(3)));
    }

    #[test]
    fn a_session_to_accept_is_told_whenever_it_calls_also_beside_a_hub_that_lives() {
        let queue = queue_with_hub(Hub::ReadsNotes);
        assert_eq!(hub_of(&queue, RUNNING).to_accept, None);
        for hub in [ENDED, RUNNING, PAUSED] {
            let with_another = HubFacts {
                declared: DECLARED.declared,
                ..hub
            };
            assert_eq!(calls(&queue, with_another)[0].kind, CallKind::Accept);
            assert_eq!(
                json!(hub_of(&queue, with_another).to_accept),
                json!({"sid": "by-hand", "title": "Hub by hand"})
            );
        }
        let beside = HubFacts {
            declared: DECLARED.declared,
            ..RUNNING
        };
        let view = hub_of(&queue, beside);
        assert_eq!(view.state, HubState::Running);
        assert_eq!(view.sid.as_deref(), Some(HUB));
    }

    #[test]
    fn a_line_tells_how_far_it_got() {
        let mut queue = requested(Hub::ReadsNotes);
        let state = |queue: &DeployQueue, second| view(queue, RUNNING, second).lines[0].state;
        assert_eq!(state(&queue, 2), LineState::Due);
        send_all(&mut queue, 1, at(2));
        assert_eq!(state(&queue, 31), LineState::Sent);
        assert_eq!(state(&queue, 32), LineState::Unconfirmed);
        assert!(view(&queue, RUNNING, 32).can.contains(&Action::Resend));
        assert!(queue.confirm_by_marks(&[mark(HUB, 1)]).changed);
        assert_eq!(state(&queue, 99), LineState::Confirmed);
    }

    #[test]
    fn a_pull_request_can_be_deployed_or_has_an_entry() {
        let mut queue = queue_with_hub(Hub::ReadsNotes);
        let owners = owners();
        let pull = PullRequest::from_url(PULL).unwrap();
        let told = |queue: &DeployQueue, is_open| json!(queue.pull_deploy(&pull, is_open, &owners));
        assert_eq!(told(&queue, true), json!({"can": true}));
        assert_eq!(told(&queue, false), json!(null));
        assert_eq!(queue.pull_deploy(&pull, true, &BTreeSet::new()), None);

        request(&mut queue, PULL, None, at(1));
        assert_eq!(told(&queue, true), json!({"id": ID, "state": "requested"}));
        set(&mut queue, RowState::Failed, 2);
        assert_eq!(told(&queue, true), json!({"can": true}));
        assert_eq!(told(&queue, false), json!({"id": ID, "state": "failed"}));
        set(&mut queue, RowState::Succeeded, 3);
        assert_eq!(told(&queue, true), json!({"id": ID, "state": "succeeded"}));
    }

    #[test]
    fn what_is_in_the_queue_is_no_offer_any_more() {
        let queue = requested(Hub::ReadsNotes);
        let offers = [offer(PULL), offer(OTHER_PULL)];
        let owners = owners();
        let facts = Facts {
            offers: &offers,
            ..facts(RUNNING, &owners, at(2))
        };
        assert_eq!(queue.answer(&facts).offers, offers[1..]);
        assert_eq!(queue.summary(&facts).unwrap().offered, 1);
    }
}
