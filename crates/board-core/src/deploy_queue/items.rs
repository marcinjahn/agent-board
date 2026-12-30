//! The entries for those who read them as rows of a board, and as text.

use std::fmt::Write as _;

use jiff::Timestamp;
use serde_json::Value;

use super::DeployQueue;
use super::entry::{Entry, EntryState, Requester};
use super::lines::LineKind;
use super::refusal::QueueRefusal;
use crate::board::Fields;
use crate::deployments::{Address, RowSummary, WaitedRow, has_ended, run_addresses};
use crate::pull_request::PullRequest;
use crate::time::format_seconds;
use crate::typed_delivery::TypedState;
use crate::views::DEPLOYMENTS;

impl DeployQueue {
    /// Every entry as the item the API shows of a row, with its `id`. They belong to the board of
    /// [`last_hub`](Self::last_hub).
    #[must_use]
    pub fn items(&self, now: Timestamp) -> Vec<Fields> {
        self.entries.iter().map(|entry| entry.item(now)).collect()
    }

    /// One entry as [`items`](Self::items) has it.
    ///
    /// # Errors
    ///
    /// Returns [`QueueRefusal`] when there is no such entry.
    pub fn item(&self, id: &str, now: Timestamp) -> Result<Fields, QueueRefusal> {
        self.entry(id).map(|entry| entry.item(now))
    }

    /// The entry of a pull request as [`items`](Self::items) has it.
    #[must_use]
    pub fn item_of(&self, pull: &PullRequest, now: Timestamp) -> Option<Fields> {
        let position = self.position_of(&Address::PullRequest(pull.clone()))?;
        Some(self.entries[position].item(now))
    }

    /// Every entry in short, finished ones too, in the order of the queue.
    #[must_use]
    pub fn rows(&self) -> Vec<RowSummary<'_>> {
        let mut entries: Vec<&Entry> = self.entries.iter().collect();
        entries.sort_by_key(|entry| entry.order);
        entries.into_iter().map(Entry::summary).collect()
    }

    /// What someone who waits for a pull request is told of its entry.
    #[must_use]
    pub fn waited(&self, pull: &PullRequest) -> Option<WaitedRow> {
        let position = self.position_of(&Address::PullRequest(pull.clone()))?;
        let entry = &self.entries[position];
        Some(WaitedRow {
            url: entry.url.clone(),
            deploy_state: Some(entry.state.as_str().to_owned()),
            title: Some(entry.shown_title()),
            note: entry.hub_note.clone(),
            runs: run_addresses(&entry.runs),
        })
    }

    /// An entry as text for the hub, with the deploy note and the signals the owner gave.
    ///
    /// # Errors
    ///
    /// Returns [`QueueRefusal`] when there is no such entry.
    pub fn show(&self, id: &str) -> Result<String, QueueRefusal> {
        self.entry(id).map(Entry::text)
    }
}

impl Entry {
    fn item(&self, now: Timestamp) -> Fields {
        let mut item = Fields::new();
        let mut set = |key: &str, value: Value| {
            item.insert(key.to_owned(), value);
        };
        set("id", self.id.as_str().into());
        set(
            "kind",
            DEPLOYMENTS.item_kind.map_or(Value::Null, Value::from),
        );
        set("repo", self.repo.as_str().into());
        if let Some(number) = self.number {
            set("number", number.into());
        }
        set("title", self.shown_title().into());
        set("url", self.url.as_str().into());
        set("runs", self.runs.clone().into());
        set("order", self.order.into());
        set("status", self.state.status().into());
        set("deployState", self.state.as_str().into());
        if let Some(note) = &self.hub_note {
            set("note", note.as_str().into());
        }
        set("createdAt", format_seconds(self.requested_at).into());
        set("requestedAt", format_seconds(self.requested_at).into());
        set("updatedAt", format_seconds(self.updated_at).into());
        if let Some(finished) = self.finished_at {
            set("resolvedAt", format_seconds(finished).into());
        }
        set("seq", self.seq.into());
        let request = self
            .lines
            .iter()
            .find(|line| line.kind == LineKind::Requested);
        if let Some(line) = request {
            if let Some(reference) = line.reference {
                set("requestSeq", reference.into());
            }
            let typed = line.typed_state(now);
            if self.state == EntryState::Requested && !line.is_confirmed() {
                set("pending", true.into());
            }
            if let Some(typed) = typed.filter(|typed| {
                self.state == EntryState::Requested || *typed == TypedState::Delivered
            }) {
                set("typed", typed.as_str().into());
            }
        }
        item
    }

    fn summary(&self) -> RowSummary<'_> {
        RowSummary {
            id: &self.id,
            state: self.state.as_str(),
            finished: self.state.is_finished(),
            ended_runs: self.runs.iter().filter(|run| has_ended(run)).count(),
            runs: self.runs.len(),
            title: self.shown_title(),
            note: self.hub_note.as_deref().unwrap_or_default(),
        }
    }

    fn text(&self) -> String {
        let mut text = String::new();
        // Writing to a String does not fail.
        let _ = self.write_text(&mut text);
        text
    }

    fn write_text(&self, text: &mut String) -> std::fmt::Result {
        writeln!(text, "deployment {}", self.id)?;
        writeln!(text, "url: {}", self.url)?;
        writeln!(text, "title: {}", self.shown_title())?;
        writeln!(text, "state: {}", self.state.as_str())?;
        let requester = match self.requested_by {
            Requester::Owner => "the owner",
            Requester::Hub => "the deploy hub",
        };
        let requested_at = format_seconds(self.requested_at);
        writeln!(text, "requested by: {requester}, {requested_at}")?;
        if self.is_called_off() {
            writeln!(text, "the owner called it off: end it as cancelled")?;
        }
        if let Some(hold) = &self.hold {
            writeln!(
                text,
                "held before: {}, since {}",
                hold.before,
                format_seconds(hold.since)
            )?;
        }
        if let Some(note) = &self.hub_note {
            writeln!(text, "your note: {note}")?;
        }
        for run in &self.runs {
            let field = |key: &str| run.get(key).and_then(Value::as_str).unwrap_or_default();
            writeln!(text, "run: {} {}", field("url"), field("state"))?;
        }
        if let Some(note) = &self.note {
            writeln!(
                text,
                "deploy note, the owner's words, {}:",
                format_seconds(note.at)
            )?;
            for line in note.text.lines() {
                writeln!(text, "> {line}")?;
            }
        } else {
            writeln!(text, "deploy note: none")?;
        }
        if self.signals.is_empty() {
            return writeln!(text, "signals of the owner: none");
        }
        writeln!(text, "signals of the owner:")?;
        for signal in &self.signals {
            writeln!(
                text,
                "- {}: go on, held before {}",
                format_seconds(signal.at),
                signal.before
            )?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::super::test_support::{
        Hub, ID, OTHER_PULL, PULL, RUN, at, queue_with_hub, request, send_all,
    };
    use super::*;
    use crate::deployments::{RowState, RunReport, RunState};

    fn with_run() -> DeployQueue {
        let mut queue = queue_with_hub(Hub::ReadsNotes);
        request(&mut queue, PULL, Some("wait for me\nthen ship"), at(1));
        let run = RunReport {
            url: RUN,
            state: RunState::Succeeded,
            label: None,
            stage: None,
        };
        assert!(queue.report_run(ID, &run, at(2)).unwrap().changed);
        assert!(
            queue
                .set_hub_note(ID, "one run done", at(3))
                .unwrap()
                .changed
        );
        queue
    }

    #[test]
    fn an_entry_is_shown_as_the_item_of_a_row() {
        let mut queue = with_run();
        assert!(
            queue
                .set_state(ID, RowState::Succeeded, None, at(4))
                .unwrap()
                .changed
        );
        assert_eq!(
            json!(queue.items(at(5))),
            json!([{
                "id": ID,
                "kind": "deploy",
                "repo": "shop",
                "number": 42,
                "title": "shop#42",
                "url": PULL,
                "runs": [{"url": RUN, "state": "succeeded"}],
                "order": 1,
                "status": "done",
                "deployState": "succeeded",
                "note": "one run done",
                "createdAt": format_seconds(at(1)),
                "requestedAt": format_seconds(at(1)),
                "updatedAt": format_seconds(at(4)),
                "resolvedAt": format_seconds(at(4)),
                "seq": 4,
            }])
        );
    }

    #[test]
    fn the_item_of_a_request_tells_how_far_its_message_got() {
        let mut queue = queue_with_hub(Hub::ReadsNotes);
        request(&mut queue, PULL, None, at(1));
        let typed = |queue: &DeployQueue, when| {
            let item = queue.items(when).remove(0);
            (item.get("pending").cloned(), item.get("typed").cloned())
        };
        assert_eq!(typed(&queue, at(1)), (Some(true.into()), None));
        send_all(&mut queue, 8, at(2));
        assert_eq!(
            typed(&queue, at(3)),
            (Some(true.into()), Some("sending".into()))
        );
        assert_eq!(
            typed(&queue, at(40)),
            (Some(true.into()), Some("unconfirmed".into()))
        );
        assert_eq!(queue.items(at(3))[0]["requestSeq"], 8);
        assert_eq!(queue.item(ID, at(3)).unwrap(), queue.items(at(3))[0]);
        let pull = PullRequest::from_url(PULL).unwrap();
        assert_eq!(queue.item_of(&pull, at(3)), queue.item(ID, at(3)).ok());
        assert!(queue.add(PULL, None, at(4)).unwrap().changed);
        assert_eq!(typed(&queue, at(40)), (None, Some("delivered".into())));
    }

    #[test]
    fn the_entries_are_listed_in_their_order_with_those_that_are_finished_marked() {
        let mut queue = with_run();
        request(&mut queue, OTHER_PULL, None, at(4));
        let listed: Vec<(String, usize, usize)> = queue
            .rows()
            .into_iter()
            .map(|row| (row.title, row.ended_runs, row.runs))
            .collect();
        assert_eq!(
            listed,
            [("shop#42".to_owned(), 1, 1), ("depot#7".to_owned(), 0, 0)]
        );
        assert!(
            queue
                .set_state(ID, RowState::Cancelled, None, at(5))
                .unwrap()
                .changed
        );
        let finished: Vec<bool> = queue.rows().iter().map(|row| row.finished).collect();
        assert_eq!(finished, [true, false]);
    }

    #[test]
    fn someone_who_waits_is_told_of_the_entry_and_not_of_the_deploy_note() {
        let queue = with_run();
        let pull = PullRequest::from_url(PULL).unwrap();
        assert_eq!(
            json!(queue.waited(&pull)),
            json!({
                "url": PULL,
                "deployState": "queued",
                "title": "shop#42",
                "note": "one run done",
                "runs": [{"url": RUN}],
            })
        );
        let other = PullRequest::from_url(OTHER_PULL).unwrap();
        assert_eq!(queue.waited(&other), None);
    }

    #[test]
    fn the_hub_reads_the_note_as_the_words_of_the_owner() {
        let mut queue = with_run();
        assert!(queue.hold(ID, "production", at(4)).unwrap().changed);
        assert!(queue.go_on(ID, at(5)).unwrap().changed);
        assert!(queue.hold(ID, "the last gate", at(6)).unwrap().changed);
        let time = |second| format_seconds(at(second));
        assert_eq!(
            queue.show(ID).unwrap(),
            format!(
                "deployment {ID}\nurl: {PULL}\ntitle: shop#42\nstate: needs_you\n\
                 requested by: the owner, {}\nheld before: the last gate, since {}\n\
                 your note: one run done\nrun: {RUN} succeeded\n\
                 deploy note, the owner's words, {}:\n> wait for me\n> then ship\n\
                 signals of the owner:\n- {}: go on, held before production\n",
                time(1),
                time(6),
                time(1),
                time(5)
            )
        );
        assert_eq!(queue.show("deploy-none").unwrap_err().status(), 404);
    }
}
