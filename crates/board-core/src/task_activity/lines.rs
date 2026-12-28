//! The lines task activity is kept in: one JSON object each, where a later line of the same agent
//! or entry stands for the earlier ones.

use serde::{Deserialize, Serialize};

use super::agent::AgentRecord;
use super::call::Counts;
use super::{Entry, Missing, TaskActivity, Unwritten};
use crate::json;

const VERSION: u32 = 1;

#[derive(Serialize, Deserialize)]
struct VersionedLine {
    v: u32,
    #[serde(flatten)]
    content: Content,
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum Content {
    EveryCallReported,
    Agent(AgentRecord),
    Entry(EntryLine),
    NotKept(NotKept),
}

#[derive(Serialize, Deserialize)]
struct EntryLine {
    n: u64,
    entry: Entry,
    /// The numbers of the entries it took the place of.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    replaces: Vec<u64>,
}

/// What is not kept: agents of the session, or entries of an agent.
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct NotKept {
    #[serde(skip_serializing_if = "Option::is_none")]
    agents: Option<Missing>,
    #[serde(skip_serializing_if = "Option::is_none")]
    agent: Option<String>,
    /// Of all entries of the agent that went.
    counts: Counts,
    /// The numbers of the entries that went since the last such line of the agent.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    entries: Vec<u64>,
}

impl TaskActivity {
    /// Reads lines back in their order. A line that cannot be read, or is of an unknown version or
    /// kind, is skipped.
    #[must_use]
    pub fn from_lines<'a>(lines: impl IntoIterator<Item = &'a str>) -> Self {
        let mut activity = Self::default();
        for line in lines {
            if let Ok(line) = serde_json::from_str::<VersionedLine>(line)
                && line.v == VERSION
            {
                activity.read(line.content);
            }
        }
        activity.unwritten = Unwritten::default();
        activity
    }

    /// The lines to add for what changed since lines were last asked for.
    #[must_use]
    pub fn new_lines(&mut self) -> Vec<String> {
        let unwritten = std::mem::take(&mut self.unwritten);
        self.write(unwritten)
    }

    /// Takes the lines to add for said, for an activity that is kept in memory alone.
    pub fn skip_lines(&mut self) {
        self.unwritten = Unwritten::default();
    }

    /// The fewest lines that say everything, to take the place of all lines before.
    #[must_use]
    pub fn all_lines(&mut self) -> Vec<String> {
        for agent in self.agents.values_mut() {
            agent.forget_lines();
        }
        let with_gone = self
            .agents
            .values()
            .filter(|agent| agent.gone != Counts::default());
        let everything = Unwritten {
            reports_every_call: self.reports_every_call,
            missing: self.missing.clone(),
            agents: self.agents.keys().cloned().collect(),
            entries: self.entries.keys().copied().collect(),
            gone: with_gone
                .map(|agent| (Some(agent.record.id.clone()), Vec::new()))
                .collect(),
            ..Unwritten::default()
        };
        self.unwritten = Unwritten::default();
        self.write(everything)
    }

    fn write(&mut self, mut unwritten: Unwritten) -> Vec<String> {
        let mut contents = Vec::new();
        if unwritten.reports_every_call {
            contents.push(Content::EveryCallReported);
        }
        contents.extend(unwritten.missing.into_iter().map(|missing| {
            Content::NotKept(NotKept {
                agents: Some(missing),
                ..NotKept::default()
            })
        }));

        let mut entries = Vec::new();
        for n in unwritten.entries {
            let Some(entry) = self.entries.get(&n) else {
                continue;
            };
            if let Some(agent) = entry.agent().and_then(|id| self.agents.get_mut(id)) {
                for at in entry.times() {
                    agent.told(at);
                }
            }
            entries.push(Content::Entry(EntryLine {
                n,
                entry: entry.clone(),
                replaces: unwritten.replaced.remove(&n).unwrap_or_default(),
            }));
        }

        if !unwritten.agents.is_empty() {
            let mut workspaces: Vec<_> = self
                .workspaces()
                .into_iter()
                .filter(|(id, _)| unwritten.agents.contains(*id))
                .map(|(id, used)| (id.to_owned(), used))
                .collect();
            workspaces.sort_by(|(a, _), (b, _)| a.cmp(b));
            for (id, used) in workspaces {
                let agent = self.agents.get_mut(&id);
                contents.extend(
                    agent
                        .and_then(|agent| agent.to_write(used))
                        .map(Content::Agent),
                );
            }
        }

        contents.extend(entries);
        for (agent, entries) in unwritten.gone {
            let known = agent.as_ref().and_then(|id| self.agents.get(id));
            contents.push(Content::NotKept(NotKept {
                counts: known.map(|agent| agent.gone).unwrap_or_default(),
                agents: None,
                agent,
                entries,
            }));
        }
        contents
            .into_iter()
            .map(|content| {
                json::to_compact_text(&VersionedLine {
                    v: VERSION,
                    content,
                })
            })
            .collect()
    }

    fn read(&mut self, content: Content) {
        match content {
            Content::EveryCallReported => self.reports_every_call = true,
            Content::Agent(record) => {
                self.last_number = self.last_number.max(record.n);
                if let Some(agent) = self.agent(&record.id) {
                    agent.read(record);
                }
            }
            Content::Entry(line) => self.read_entry(line),
            Content::NotKept(line) => {
                self.missing.extend(line.agents);
                for number in line.entries {
                    self.drop_entry(number);
                }
                if let Some(agent) = line.agent.and_then(|id| self.agent(&id)) {
                    agent.gone = line.counts;
                }
            }
        }
    }

    fn read_entry(&mut self, line: EntryLine) {
        let EntryLine {
            n,
            mut entry,
            replaces,
        } = line;
        self.last_number = self.last_number.max(n);
        for number in replaces {
            self.drop_entry(number);
        }
        let times = entry.times();
        if times.is_empty() {
            return;
        }
        if let Some(id) = entry.agent() {
            let Some(agent) = self.agent(id) else {
                return;
            };
            for at in times {
                agent.read_event(at);
            }
        }
        match &mut entry {
            Entry::Call(call) => {
                call.is_read_back = true;
                self.calls.insert(call.id.clone(), n);
            }
            Entry::Reads(_) => {
                // Until now the number can be that of the first call the run stands for.
                self.drop_entry(n);
            }
            Entry::UnreadableBatch(_) => {}
        }
        self.entries.insert(n, entry);
    }
}
