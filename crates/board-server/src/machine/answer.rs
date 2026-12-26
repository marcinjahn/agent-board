//! What the board answers of the machine and its sessions, from what it has kept.

use board_core::time::format_millis;
use serde::Serialize;
use serde_json::{Value, json};

use super::sampler::{Current, MachineSnapshot, SessionsSnapshot};
use super::sessions::{SessionFigures, SessionLine};

#[derive(Serialize)]
struct MachineAnswer {
    cpu: CpuAnswer,
    memory: MemoryAnswer,
    sessions: SessionsAnswer,
}

#[derive(Serialize)]
struct CpuAnswer {
    state: State,
    #[serde(skip_serializing_if = "Option::is_none")]
    percent: Option<f64>,
    history: Vec<CpuPoint>,
}

#[derive(Serialize)]
struct CpuPoint {
    at: String,
    percent: f64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct MemoryAnswer {
    state: State,
    #[serde(skip_serializing_if = "Option::is_none")]
    used_bytes: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    total_bytes: Option<u64>,
    history: Vec<MemoryPoint>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct MemoryPoint {
    at: String,
    used_bytes: u64,
}

#[derive(Serialize)]
struct SessionsAnswer {
    state: State,
    list: Vec<SessionAnswer>,
    #[serde(skip_serializing_if = "Option::is_none")]
    other: Option<OtherAnswer>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct SessionAnswer {
    session_id: String,
    state: SessionState,
    #[serde(skip_serializing_if = "Option::is_none")]
    cpu_percent: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    memory_bytes: Option<u64>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct OtherAnswer {
    #[serde(skip_serializing_if = "Option::is_none")]
    cpu_percent: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    memory_bytes: Option<u64>,
}

#[derive(Serialize)]
#[serde(rename_all = "snake_case")]
enum SessionState {
    Ok,
    Measuring,
    CannotBeRead,
}

#[derive(Serialize)]
#[serde(rename_all = "snake_case")]
enum State {
    Ok,
    Measuring,
    NotAvailable,
}

pub(crate) fn build(snapshot: &MachineSnapshot) -> Value {
    let (cpu_state, percent) = told(snapshot.cpu.current);
    let (memory_state, memory) = told(snapshot.memory.current);
    json!(MachineAnswer {
        cpu: CpuAnswer {
            state: cpu_state,
            percent,
            history: snapshot
                .cpu
                .history
                .points()
                .map(|point| CpuPoint {
                    at: format_millis(point.at),
                    percent: point.value,
                })
                .collect(),
        },
        memory: MemoryAnswer {
            state: memory_state,
            used_bytes: memory.map(|memory| memory.used_bytes),
            total_bytes: memory.map(|memory| memory.total_bytes),
            history: snapshot
                .memory
                .history
                .points()
                .map(|point| MemoryPoint {
                    at: format_millis(point.at),
                    used_bytes: point.value,
                })
                .collect(),
        },
        sessions: sessions(&snapshot.sessions),
    })
}

fn sessions(snapshot: &SessionsSnapshot) -> SessionsAnswer {
    let (state, other) = told(snapshot.other);
    SessionsAnswer {
        state,
        list: snapshot.list.iter().map(session).collect(),
        other: other.map(|other| OtherAnswer {
            cpu_percent: other.cpu_percent,
            memory_bytes: other.memory_bytes,
        }),
    }
}

fn session(line: &SessionLine) -> SessionAnswer {
    let (state, used) = match line.figures {
        SessionFigures::Ok(used) => (SessionState::Ok, Some(used)),
        SessionFigures::Measuring => (SessionState::Measuring, None),
        SessionFigures::CannotBeRead => (SessionState::CannotBeRead, None),
    };
    SessionAnswer {
        session_id: line.sid.clone(),
        state,
        cpu_percent: used.map(|used| used.cpu_percent),
        memory_bytes: used.map(|used| used.memory_bytes),
    }
}

/// The state of a meter, with its value if it has one.
fn told<V>(current: Current<V>) -> (State, Option<V>) {
    match current {
        Current::Ok(value) => (State::Ok, Some(value)),
        Current::Measuring => (State::Measuring, None),
        Current::NotAvailable => (State::NotAvailable, None),
    }
}
