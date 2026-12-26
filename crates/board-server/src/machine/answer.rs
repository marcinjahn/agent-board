//! What the board answers of the machine, from what it has kept.

use board_core::time::format_millis;
use serde::Serialize;
use serde_json::{Value, json};

use super::sampler::{Current, MachineSnapshot};

#[derive(Serialize)]
struct MachineAnswer {
    cpu: CpuAnswer,
    memory: MemoryAnswer,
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
    })
}

/// The state of a meter, with its value if it has one.
fn told<V>(current: Current<V>) -> (State, Option<V>) {
    match current {
        Current::Ok(value) => (State::Ok, Some(value)),
        Current::Measuring => (State::Measuring, None),
        Current::NotAvailable => (State::NotAvailable, None),
    }
}
