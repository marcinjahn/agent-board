//! The CPU use of one session between two samples.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use super::processes::{Process, ProcessKey, ProcessTable};

const MICROSECONDS_PER_SECOND: u128 = 1_000_000;

/// What one walk saw of the whole machine, the same for all sessions of a sample.
#[derive(Debug)]
pub(super) struct Walk {
    processes: ProcessTable,
    /// The processes that are members of any session.
    in_sessions: HashSet<ProcessKey>,
}

impl Walk {
    /// `members` are those of each session among `processes`.
    pub fn new(processes: ProcessTable, members: &HashMap<ProcessKey, Vec<Process>>) -> Self {
        Self {
            processes,
            in_sessions: members
                .values()
                .flatten()
                .map(|process| process.key)
                .collect(),
        }
    }
}

/// What one sample saw of a session.
#[derive(Debug, Clone)]
pub(super) struct SessionCpuSample {
    mark: u64,
    walk: Arc<Walk>,
    members: ProcessTable,
    container_usec: Option<u64>,
}

impl SessionCpuSample {
    /// `mark` is the uptime in ticks read before the `walk` that found `members`.
    /// `container_usec` is the time that the container of a session in a cage has used, `None`
    /// for a session on the host.
    pub fn new(
        mark: u64,
        walk: Arc<Walk>,
        members: Vec<Process>,
        container_usec: Option<u64>,
    ) -> Self {
        Self {
            mark,
            walk,
            members: members.into_iter().collect(),
            container_usec,
        }
    }

    /// The share of `capacity`, the ticks of all cores between the two samples, that the session
    /// used since `earlier`, as a percentage with one decimal. `None` without capacity, or when
    /// the container's time went backwards or is not in both samples.
    pub fn percent_since(
        &self,
        earlier: &Self,
        capacity: u64,
        ticks_per_second: u64,
    ) -> Option<f64> {
        let container_usec = match (self.container_usec, earlier.container_usec) {
            (None, None) => 0,
            (Some(now), Some(before)) => now.checked_sub(before)?,
            _ => return None,
        };
        if capacity == 0 {
            return None;
        }
        // In millionths of a tick, so that neither part is rounded before the sum.
        let tree = u128::from(self.ticks_since(earlier).min(capacity)) * MICROSECONDS_PER_SECOND;
        let container = u128::from(container_usec).saturating_mul(u128::from(ticks_per_second));
        let whole = u128::from(capacity) * MICROSECONDS_PER_SECOND;
        let used = tree.saturating_add(container).min(whole);
        let tenths = (used * 1000 + whole / 2) / whole;
        Some(f64::from(u32::try_from(tenths).ok()?) / 10.0)
    }

    /// The ticks that the members used since `earlier`.
    ///
    /// The plain growth of the sum would not do: a parent takes over the time of a child it waits
    /// for, which was counted while the child lived, and the time of a child nobody waits for
    /// leaves the sum. The same way a member takes over the time of a session launched inside this
    /// one, whose processes are no members and whose time was never this session's.
    fn ticks_since(&self, earlier: &Self) -> u64 {
        // What the earlier sample knew already of the processes that have gone, by the pid of the
        // member that can have taken it over.
        let mut counted = HashMap::<u32, u64>::new();
        for gone in earlier
            .walk
            .processes
            .iter()
            .filter(|process| self.is_gone(earlier, process.key))
        {
            if let Some(ancestor) = self.nearest_remaining_ancestor(earlier, gone) {
                let ticks = counted.entry(ancestor.pid).or_default();
                *ticks = ticks.saturating_add(gone.total());
            }
        }
        self.members
            .iter()
            .map(|process| match earlier.members.find(process.key) {
                Some(before) => {
                    let counted = counted.get(&process.key.pid).copied().unwrap_or(0);
                    let waited = process.waited.saturating_sub(before.waited);
                    process
                        .own
                        .saturating_sub(before.own)
                        .saturating_add(waited.saturating_sub(counted))
                }
                None if process.key.started >= earlier.mark => process.total(),
                // The earlier walk missed it, so its time may be of any age.
                None => 0,
            })
            .fold(0, u64::saturating_add)
    }

    /// Whether a process of the `earlier` walk has ended, or was a member and lives on outside
    /// all sessions. One that is in another session now still has its time to itself.
    fn is_gone(&self, earlier: &Self, key: ProcessKey) -> bool {
        self.walk.processes.find(key).is_none()
            || (earlier.members.find(key).is_some() && !self.walk.in_sessions.contains(&key))
    }

    /// The nearest ancestor of `gone`, by the parents of the `earlier` walk, that is a member in
    /// both samples. `None` when a process before it remains, as that one took the time over.
    fn nearest_remaining_ancestor(&self, earlier: &Self, gone: &Process) -> Option<ProcessKey> {
        let mut parent = gone.parent;
        // The bound ends a loop of parents.
        for _ in 0..earlier.walk.processes.len() {
            let ancestor = earlier.walk.processes.by_pid(parent)?;
            if !self.is_gone(earlier, ancestor.key) {
                let is_member = |sample: &Self| sample.members.find(ancestor.key).is_some();
                return (is_member(earlier) && is_member(self)).then_some(ancestor.key);
            }
            parent = ancestor.parent;
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::machine::members::members;

    const HOST: u32 = 10;

    /// A process that started at tick 1 of the machine.
    fn old(pid: u32, parent: u32, own: u64, waited: u64) -> Process {
        started(1, pid, parent, own, waited)
    }

    fn started(started: u64, pid: u32, parent: u32, own: u64, waited: u64) -> Process {
        Process {
            key: ProcessKey { pid, started },
            parent,
            own,
            waited,
        }
    }

    /// A sample of a session on a machine that has no other processes.
    fn sample(mark: u64, members: &[Process]) -> SessionCpuSample {
        sample_with(mark, members, None)
    }

    fn with_container(own: u64, container_usec: u64) -> SessionCpuSample {
        sample_with(1000, &[old(HOST, 1, own, 0)], Some(container_usec))
    }

    fn sample_with(
        mark: u64,
        members: &[Process],
        container_usec: Option<u64>,
    ) -> SessionCpuSample {
        let by_session_host = HashMap::from([(old(HOST, 1, 0, 0).key, members.to_vec())]);
        let walk = Walk::new(members.iter().copied().collect(), &by_session_host);
        SessionCpuSample::new(mark, Arc::new(walk), members.to_vec(), container_usec)
    }

    /// The ticks counted from each of `samples` to the next, taken 500 ticks apart from tick
    /// 1000 on.
    fn ticks(samples: &[&[Process]]) -> Vec<u64> {
        let samples: Vec<SessionCpuSample> = (1000..)
            .step_by(500)
            .zip(samples)
            .map(|(mark, members)| sample(mark, members))
            .collect();
        ticks_between(&samples)
    }

    fn ticks_between(samples: &[SessionCpuSample]) -> Vec<u64> {
        samples
            .windows(2)
            .map(|pair| pair[1].ticks_since(&pair[0]))
            .collect()
    }

    /// As [`ticks`], of the session of `session_host` among all processes of the machine. Each
    /// of `samples` begins with the session hosts confirmed by then.
    fn ticks_of(session_host: u32, samples: &[(&[u32], &[Process])]) -> Vec<u64> {
        let key = |pid| old(pid, 1, 0, 0).key;
        let samples: Vec<SessionCpuSample> = (1000..)
            .step_by(500)
            .zip(samples)
            .map(|(mark, (session_hosts, processes))| {
                let table: ProcessTable = processes.iter().copied().collect();
                let session_hosts: Vec<ProcessKey> =
                    session_hosts.iter().copied().map(key).collect();
                let mut members = members(&table, &session_hosts);
                let walk = Arc::new(Walk::new(table, &members));
                let own = members.remove(&key(session_host)).unwrap();
                SessionCpuSample::new(mark, walk, own, None)
            })
            .collect();
        ticks_between(&samples)
    }

    #[test]
    fn members_add_the_growth_of_their_own_time() {
        assert_eq!(
            ticks(&[
                &[old(HOST, 1, 100, 7), old(11, HOST, 50, 0)],
                &[old(HOST, 1, 130, 7), old(11, HOST, 90, 0)],
            ]),
            [70]
        );
    }

    #[test]
    fn a_child_that_was_waited_for_is_counted_once() {
        // It used 200 in all, of which 150 were seen while it lived.
        assert_eq!(
            ticks(&[
                &[old(HOST, 1, 0, 0), old(11, HOST, 0, 0)],
                &[old(HOST, 1, 0, 0), old(11, HOST, 150, 0)],
                &[old(HOST, 1, 0, 200)],
                &[old(HOST, 1, 0, 200)],
            ]),
            [150, 50, 0]
        );
    }

    #[test]
    fn an_ended_child_not_yet_waited_for_is_counted_once() {
        assert_eq!(
            ticks(&[
                &[old(HOST, 1, 0, 0), old(11, HOST, 150, 0)],
                &[old(HOST, 1, 0, 0), old(11, HOST, 200, 0)],
                &[old(HOST, 1, 0, 200)],
            ]),
            [50, 0]
        );
    }

    #[test]
    fn short_children_of_a_middle_process_are_counted_through_it() {
        // 30 children of 10 each, none of them seen by a walk; then the middle process ends too.
        assert_eq!(
            ticks(&[
                &[old(HOST, 1, 0, 0), old(11, HOST, 0, 0)],
                &[old(HOST, 1, 0, 0), old(11, HOST, 1, 200)],
                &[old(HOST, 1, 0, 301)],
            ]),
            [201, 100]
        );
    }

    #[test]
    fn a_child_nobody_waits_for_does_not_make_the_use_negative() {
        assert_eq!(
            ticks(&[
                &[old(HOST, 1, 0, 0), old(11, HOST, 200, 0)],
                &[old(HOST, 1, 0, 0)],
                &[old(HOST, 1, 5, 0)],
            ]),
            [0, 5]
        );
    }

    #[test]
    fn a_child_whose_parent_ended_first_leaves_the_session() {
        // The child 12 lives on below pid 1, so it is no member any more.
        assert_eq!(
            ticks(&[
                &[old(HOST, 1, 0, 0), old(11, HOST, 10, 0), old(12, 11, 50, 0),],
                &[old(HOST, 1, 5, 12)],
            ]),
            [5]
        );
    }

    #[test]
    fn what_is_lost_with_one_child_is_not_taken_off_a_busy_one() {
        assert_eq!(
            ticks(&[
                &[
                    old(HOST, 1, 0, 0),
                    old(11, HOST, 100, 0),
                    old(12, HOST, 200, 0),
                ],
                &[old(HOST, 1, 0, 0), old(11, HOST, 600, 30)],
            ]),
            [530]
        );
    }

    #[test]
    fn what_a_gone_member_used_is_taken_off_its_nearest_remaining_ancestor() {
        // 13 went with its parent 12, and 11 waited for 12, which had waited for 13. The host
        // waited for a child of its own meanwhile.
        assert_eq!(
            ticks(&[
                &[
                    old(HOST, 1, 0, 0),
                    old(11, HOST, 0, 0),
                    old(12, 11, 20, 0),
                    old(13, 12, 80, 0),
                ],
                &[old(HOST, 1, 0, 40), old(11, HOST, 0, 105)],
            ]),
            [45]
        );
    }

    #[test]
    fn a_member_first_seen_counts_whole_only_if_it_started_since_the_last_sample() {
        let host = old(HOST, 1, 0, 0);
        for (start, expected) in [(999, 0), (1000, 33), (1200, 33)] {
            assert_eq!(
                ticks(&[&[host], &[host, started(start, 11, HOST, 30, 3)]]),
                [expected],
                "started at {start}"
            );
        }
    }

    #[test]
    fn a_member_that_one_walk_missed_starts_from_a_new_base() {
        let host = old(HOST, 1, 0, 0);
        assert_eq!(
            ticks(&[
                &[host, old(11, HOST, 5000, 0)],
                &[host],
                &[host, old(11, HOST, 5020, 0)],
                &[host, old(11, HOST, 5030, 0)],
            ]),
            [0, 0, 10]
        );
    }

    #[test]
    fn a_pid_used_again_is_a_new_member() {
        let host = old(HOST, 1, 0, 0);
        assert_eq!(
            ticks(&[
                &[host, old(11, HOST, 5000, 0)],
                &[host, started(1100, 11, HOST, 8, 0)],
            ]),
            [8]
        );
    }

    #[test]
    fn a_counter_that_goes_backwards_adds_nothing_and_takes_nothing_off() {
        assert_eq!(
            ticks(&[
                &[old(HOST, 1, 100, 100), old(11, HOST, 0, 0)],
                &[old(HOST, 1, 90, 80), old(11, HOST, 25, 0)],
            ]),
            [25]
        );
    }

    #[test]
    fn parents_that_form_a_loop_end_the_search_for_an_ancestor() {
        assert_eq!(
            ticks(&[
                &[old(HOST, 1, 0, 0), old(11, 12, 5, 0), old(12, 11, 5, 0)],
                &[old(HOST, 1, 3, 0)],
            ]),
            [3]
        );
    }

    #[test]
    fn a_member_that_lives_on_outside_is_taken_off_as_one_that_ended() {
        assert_eq!(
            ticks_of(
                HOST,
                &[
                    (
                        &[HOST],
                        &[old(HOST, 1, 0, 0), old(11, HOST, 10, 0), old(12, 11, 50, 0)],
                    ),
                    (&[HOST], &[old(HOST, 1, 5, 12), old(12, 1, 50, 0)]),
                ],
            ),
            [5]
        );
    }

    /// The outer session of the tests below: its session host, its program and a shell.
    fn outer(program_own: u64, shell_own: u64, shell_waited: u64) -> [Process; 3] {
        [
            old(HOST, 1, 0, 0),
            old(11, HOST, program_own, 0),
            old(12, 11, shell_own, shell_waited),
        ]
    }

    const INNER: u32 = 20;

    /// The inner session that the shell of [`outer`] launched, which has used 60000.
    fn inner() -> [Process; 2] {
        [old(INNER, 12, 1000, 0), old(21, INNER, 59_000, 0)]
    }

    #[test]
    fn an_inner_session_that_was_waited_for_adds_nothing_to_the_outer_one() {
        let running = [&outer(0, 0, 0)[..], &inner()].concat();
        // Its board can tell of the end in the same sample, or not yet.
        for session_hosts in [&[HOST, INNER][..], &[HOST]] {
            assert_eq!(
                ticks_of(
                    HOST,
                    &[
                        (&[HOST, INNER], &running),
                        (&[HOST, INNER], &running),
                        (session_hosts, &outer(0, 0, 60_000)),
                        (&[HOST], &outer(0, 0, 60_000)),
                    ],
                ),
                [0, 0, 0]
            );
        }
    }

    #[test]
    fn an_inner_session_that_ended_with_the_shell_above_it_adds_nothing_to_the_outer_one() {
        let running = [&outer(0, 5, 0)[..], &inner()].concat();
        assert_eq!(
            ticks_of(
                HOST,
                &[
                    (&[HOST, INNER], &running),
                    (&[HOST], &[old(HOST, 1, 0, 0), old(11, HOST, 0, 60_005)]),
                ],
            ),
            [0]
        );
    }

    #[test]
    fn the_use_of_an_outer_session_counts_while_an_inner_one_ends() {
        // The shell waited for a child of its own too, which used 7.
        let running = [&outer(100, 200, 40)[..], &inner()].concat();
        assert_eq!(
            ticks_of(
                HOST,
                &[
                    (&[HOST, INNER], &running),
                    (&[HOST], &outer(130, 220, 40 + 60_000 + 7)),
                ],
            ),
            [57]
        );
    }

    #[test]
    fn an_inner_session_that_still_runs_takes_nothing_off_when_it_is_confirmed_or_unlisted() {
        let before = [&outer(0, 0, 0)[..], &inner()].concat();
        let after = [&outer(0, 0, 40)[..], &inner()].concat();
        for (first, second) in [(&[HOST][..], &[HOST, INNER][..]), (&[HOST, INNER], &[HOST])] {
            assert_eq!(
                ticks_of(HOST, &[(first, &before), (second, &after)]),
                [40],
                "{first:?} then {second:?}"
            );
        }
    }

    #[test]
    fn what_ended_in_an_inner_session_that_still_runs_takes_nothing_off_the_outer_one() {
        let before = [&outer(0, 0, 0)[..], &inner()].concat();
        let mut after = outer(0, 0, 40).to_vec();
        after.push(old(INNER, 12, 1000, 59_000));
        for first in [&[HOST][..], &[HOST, INNER]] {
            assert_eq!(
                ticks_of(HOST, &[(first, &before), (&[HOST, INNER], &after)]),
                [40],
                "{first:?} at first"
            );
        }
    }

    #[test]
    fn an_inner_session_nobody_waited_for_is_not_taken_off_another_process() {
        let running = [&outer(0, 0, 0)[..], &inner()].concat();
        // The program waited for a child of its own.
        let after = [old(HOST, 1, 0, 0), old(11, HOST, 0, 40), old(12, 11, 0, 0)];
        assert_eq!(
            ticks_of(HOST, &[(&[HOST, INNER], &running), (&[HOST], &after)]),
            [40]
        );
    }

    #[test]
    fn an_innermost_session_is_taken_off_the_session_that_waited_for_it_alone() {
        const INNERMOST: u32 = 30;
        let all = [
            &outer(0, 0, 0)[..],
            &inner(),
            &[
                old(22, 21, 0, 0),
                old(INNERMOST, 22, 1000, 0),
                old(31, INNERMOST, 4000, 0),
            ],
        ]
        .concat();
        // The shell of the outer session waited for a child of its own meanwhile.
        let without_innermost = [&outer(0, 0, 40)[..], &inner(), &[old(22, 21, 0, 5000)]].concat();
        let samples: [(&[u32], &[Process]); 3] = [
            (&[HOST, INNER, INNERMOST], &all),
            (&[HOST, INNER], &without_innermost),
            (&[HOST], &outer(0, 0, 40 + 65_000)),
        ];
        assert_eq!(ticks_of(INNER, &samples[..2]), [0]);
        assert_eq!(ticks_of(HOST, &samples), [40, 0]);
    }

    #[test]
    fn the_percentage_is_the_share_of_all_cores() {
        let earlier = sample(1000, &[old(HOST, 1, 100, 0)]);
        let later = sample(1500, &[old(HOST, 1, 350, 0)]);
        // One core and eight, 500 ticks long.
        assert_eq!(later.percent_since(&earlier, 500, 100), Some(50.0));
        assert_eq!(later.percent_since(&earlier, 4000, 100), Some(6.3));
    }

    #[test]
    fn the_percentage_is_at_most_a_hundred() {
        let earlier = sample(1000, &[old(HOST, 1, 0, 0)]);
        let later = sample(1500, &[old(HOST, 1, 501, 0)]);
        assert_eq!(later.percent_since(&earlier, 500, 100), Some(100.0));
        assert_eq!(
            with_container(400, 9_000_000).percent_since(&with_container(0, 0), 500, 100),
            Some(100.0)
        );
        assert_eq!(
            with_container(0, u64::MAX).percent_since(&with_container(0, 0), u64::MAX, u64::MAX),
            Some(100.0)
        );
    }

    #[test]
    fn no_capacity_gives_no_value() {
        let one = sample(1000, &[old(HOST, 1, 0, 0)]);
        assert_eq!(one.percent_since(&one, 0, 100), None);
        assert_eq!(one.percent_since(&one, 500, 100), Some(0.0));
    }

    #[test]
    fn the_time_of_a_container_is_added_to_that_of_the_tree() {
        // 50 ticks of the tree, and 1.5 s of the container, which are 150 ticks.
        let earlier = with_container(100, 2_000_000);
        let later = with_container(150, 3_500_000);
        assert_eq!(later.percent_since(&earlier, 1000, 100), Some(20.0));
    }

    #[test]
    fn a_container_has_no_value_before_its_second_sample_or_when_its_time_goes_backwards() {
        let without = sample(1000, &[old(HOST, 1, 0, 0)]);
        let first = with_container(0, 5000);
        assert_eq!(first.percent_since(&without, 500, 100), None);
        assert_eq!(without.percent_since(&first, 500, 100), None);
        assert_eq!(with_container(0, 10).percent_since(&first, 500, 100), None);
    }
}
