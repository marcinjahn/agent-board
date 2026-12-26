//! What of the machine's CPU and memory no session accounts for.

/// The figures of one session.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct SessionUse {
    /// With one decimal, on the scale of the machine's.
    pub cpu_percent: f64,
    pub memory_bytes: u64,
}

/// The rest of the machine, each figure `None` where the machine's own is.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(super) struct OtherUse {
    pub cpu_percent: Option<f64>,
    pub memory_bytes: Option<u64>,
}

/// What is left of the machine's figures without those of `sessions`. They are read by different
/// means a moment apart, so the sessions can come to more than the machine; then nothing is left.
pub(super) fn other(
    machine_cpu_percent: Option<f64>,
    machine_memory_bytes: Option<u64>,
    sessions: &[SessionUse],
) -> OtherUse {
    OtherUse {
        cpu_percent: machine_cpu_percent.map(|machine| {
            let used: f64 = sessions
                .iter()
                .map(|session| tenths(session.cpu_percent))
                .sum();
            (tenths(machine) - used).max(0.0) / 10.0
        }),
        memory_bytes: machine_memory_bytes.map(|machine| {
            sessions.iter().fold(machine, |rest, session| {
                rest.saturating_sub(session.memory_bytes)
            })
        }),
    }
}

/// A percentage with one decimal as the whole number of its tenths, which adds up exactly.
fn tenths(percent: f64) -> f64 {
    (percent * 10.0).round()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn session(cpu_percent: f64, memory_bytes: u64) -> SessionUse {
        SessionUse {
            cpu_percent,
            memory_bytes,
        }
    }

    #[test]
    fn the_sessions_and_the_rest_add_up_to_the_machine() {
        let sessions = [session(0.1, 1000), session(0.2, 200), session(12.3, 30)];
        assert_eq!(
            other(Some(23.5), Some(5000), &sessions),
            OtherUse {
                cpu_percent: Some(10.9),
                memory_bytes: Some(3770),
            }
        );
    }

    #[test]
    fn without_sessions_the_rest_is_the_machine() {
        assert_eq!(
            other(Some(23.5), Some(5000), &[]),
            OtherUse {
                cpu_percent: Some(23.5),
                memory_bytes: Some(5000),
            }
        );
    }

    #[test]
    fn the_rest_is_never_below_zero() {
        let sessions = [session(20.0, 3000), session(3.6, 2001)];
        assert_eq!(
            other(Some(23.5), Some(5000), &sessions),
            OtherUse {
                cpu_percent: Some(0.0),
                memory_bytes: Some(0),
            }
        );
    }

    #[test]
    fn a_figure_the_machine_does_not_have_is_absent() {
        let sessions = [session(1.0, 1000)];
        assert_eq!(
            other(None, Some(5000), &sessions),
            OtherUse {
                cpu_percent: None,
                memory_bytes: Some(4000),
            }
        );
        assert_eq!(
            other(Some(23.5), None, &sessions),
            OtherUse {
                cpu_percent: Some(22.5),
                memory_bytes: None,
            }
        );
    }
}
