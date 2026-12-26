//! Which processes belong to which session.

use std::collections::{HashMap, HashSet};

use super::processes::{Process, ProcessKey, ProcessTable};

/// The members of each session, by its session host: the session host and every process below it
/// that is not below a nearer one of `session_hosts`. A session host that `table` does not have
/// is left out.
pub(super) fn members(
    table: &ProcessTable,
    session_hosts: &[ProcessKey],
) -> HashMap<ProcessKey, Vec<Process>> {
    let session_hosts: HashSet<ProcessKey> = session_hosts.iter().copied().collect();
    // The nearest session host of each process looked at so far, by pid.
    let mut nearest: HashMap<u32, Option<ProcessKey>> = HashMap::with_capacity(table.len());
    let mut members: HashMap<ProcessKey, Vec<Process>> = HashMap::new();
    for process in table.iter() {
        if let Some(session_host) =
            nearest_session_host(table, &session_hosts, &mut nearest, process)
        {
            members.entry(session_host).or_default().push(*process);
        }
    }
    members
}

fn nearest_session_host(
    table: &ProcessTable,
    session_hosts: &HashSet<ProcessKey>,
    nearest: &mut HashMap<u32, Option<ProcessKey>>,
    process: &Process,
) -> Option<ProcessKey> {
    let mut passed = Vec::new();
    let mut current = Some(process);
    let found = loop {
        let Some(process) = current else {
            break None;
        };
        let pid = process.key.pid;
        if let Some(known) = nearest.get(&pid) {
            break *known;
        }
        passed.push(pid);
        if session_hosts.contains(&process.key) {
            break Some(process.key);
        }
        // Noted before the parent is looked at, so that a loop of parents ends here.
        nearest.insert(pid, None);
        current = table.by_pid(process.parent);
    };
    nearest.extend(passed.into_iter().map(|pid| (pid, found)));
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(pid: u32) -> ProcessKey {
        ProcessKey {
            pid,
            started: u64::from(pid) * 10,
        }
    }

    /// A table of processes given as pid and parent.
    fn table(processes: &[(u32, u32)]) -> ProcessTable {
        processes
            .iter()
            .map(|&(pid, parent)| Process {
                key: key(pid),
                parent,
                own: 0,
                waited: 0,
            })
            .collect()
    }

    fn pids(members: &HashMap<ProcessKey, Vec<Process>>, session_host: u32) -> Vec<u32> {
        let mut pids: Vec<u32> = members
            .get(&key(session_host))
            .into_iter()
            .flatten()
            .map(|process| process.key.pid)
            .collect();
        pids.sort_unstable();
        pids
    }

    #[test]
    fn a_session_has_its_session_host_and_all_below_it() {
        let table = table(&[
            (1, 0),
            (10, 1),
            (11, 10),
            (12, 11),
            (13, 11),
            (20, 1),
            (21, 20),
            (30, 1),
        ]);
        let members = members(&table, &[key(10), key(20)]);
        assert_eq!(pids(&members, 10), [10, 11, 12, 13]);
        assert_eq!(pids(&members, 20), [20, 21]);
        assert_eq!(members.len(), 2);
    }

    #[test]
    fn an_outer_session_stops_at_the_session_host_of_an_inner_one() {
        let table = table(&[(1, 0), (10, 1), (11, 10), (20, 11), (21, 20), (22, 21)]);
        let both = members(&table, &[key(10), key(20)]);
        assert_eq!(pids(&both, 10), [10, 11]);
        assert_eq!(pids(&both, 20), [20, 21, 22]);

        let outer_alone = members(&table, &[key(10)]);
        assert_eq!(pids(&outer_alone, 10), [10, 11, 20, 21, 22]);
    }

    #[test]
    fn a_process_that_left_its_tree_belongs_to_no_session() {
        let table = table(&[(1, 0), (10, 1), (11, 10), (12, 1)]);
        assert_eq!(pids(&members(&table, &[key(10)]), 10), [10, 11]);
    }

    #[test]
    fn a_pid_used_again_is_not_the_session_host() {
        let table = table(&[(1, 0), (10, 1), (11, 10)]);
        let earlier = ProcessKey {
            pid: 10,
            started: 5,
        };
        assert!(members(&table, &[earlier]).is_empty());
    }

    #[test]
    fn parents_that_form_a_loop_belong_to_no_session() {
        let table = table(&[
            (1, 0),
            (10, 1),
            (30, 32),
            (31, 30),
            (32, 31),
            (33, 32),
            (40, 40),
        ]);
        let members = members(&table, &[key(10)]);
        assert_eq!(pids(&members, 10), [10]);
        assert_eq!(members.len(), 1);
    }
}
