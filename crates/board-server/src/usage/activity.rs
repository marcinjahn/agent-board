//! Which accounts are in use, told from the rise of their figures from one reading to the next.

use std::collections::BTreeMap;
use std::mem;
use std::time::Duration;

use jiff::Timestamp;

use super::elapsed;
use super::reading::{AccountStatus, Reading, Usage, Window};

/// Observations no further apart than this count as the same one, told again.
const SAME_OBSERVATION: Duration = Duration::from_mins(1);

/// In percentage points.
const LEAST_RISE: f64 = 0.01;

/// Takes up the error of floating point, by which 11.01 less 11.0 is below 0.01.
const TOLERANCE: f64 = 1e-9;

/// `cswap` waits 180 to 600 seconds, give or take 10 percent, so up to about 11 minutes, before it
/// asks for an account's usage anew. The board reads only on its own timer, so two observations can
/// lie 15 minutes apart, which three short intervals would not cover with certainty.
const SHORTEST_SPAN: Duration = Duration::from_mins(20);

const SPAN_INTERVALS: u32 = 3;

/// How far apart two observations may be to be compared, and how long what they showed holds, with
/// readings set to be taken every `refresh`.
pub(super) fn span(refresh: Duration) -> Duration {
    refresh.saturating_mul(SPAN_INTERVALS).max(SHORTEST_SPAN)
}

/// The figures of an account at the time they were taken, which is before that of the reading.
#[derive(Debug, Clone, PartialEq)]
struct Observation {
    at: Timestamp,
    five_hour: Option<Window>,
    seven_day: Option<Window>,
}

impl Observation {
    /// What `usage` of a reading taken `read_at` tells, if it can be told when that was.
    fn of(usage: &Usage, read_at: Timestamp) -> Option<Self> {
        Some(Self {
            at: read_at.checked_sub(usage.age?).ok()?,
            five_hour: usage.five_hour.clone(),
            seven_day: usage.seven_day.clone(),
        })
    }
}

type WindowOf = fn(&Observation) -> Option<&Window>;

/// Whether the window's figure is higher in `new` than in `kept`; `None` if they cannot be compared.
fn has_risen(window: WindowOf, kept: &Observation, new: &Observation) -> Option<bool> {
    let (before, after) = (window(kept)?, window(new)?);
    let growth = after.percent? - before.percent?;
    if has_ended(before, kept.at) || has_ended(after, new.at) {
        return None;
    }
    if growth >= LEAST_RISE - TOLERANCE {
        return Some(true);
    }
    // After a reset the figure starts from zero, so a lower one may hide new use.
    (!has_ended(before, new.at)).then_some(false)
}

/// Whether the window has reset by `at`, so that its figures say nothing of the current one.
pub(super) fn has_ended(window: &Window, at: Timestamp) -> bool {
    window.resets_at.is_some_and(|resets_at| resets_at <= at)
}

/// What is known of the use of one account.
#[derive(Debug, Clone, PartialEq)]
pub struct Activity {
    observed: Observation,
    compared_at: Option<Timestamp>,
    rose_at: Option<Timestamp>,
}

impl Activity {
    fn new(observed: Observation) -> Self {
        Self {
            observed,
            compared_at: None,
            rose_at: None,
        }
    }

    fn observe(&mut self, new: Observation, span: Duration) {
        const WINDOWS: [WindowOf; 2] = [
            |observation| observation.five_hour.as_ref(),
            |observation| observation.seven_day.as_ref(),
        ];

        let gap = elapsed(self.observed.at, new.at);
        if gap <= SAME_OBSERVATION {
            return;
        }
        if gap <= span {
            let rises = WINDOWS.map(|window| has_risen(window, &self.observed, &new));
            if rises.iter().any(Option::is_some) {
                self.compared_at = Some(new.at);
            }
            if rises.contains(&Some(true)) {
                self.rose_at = Some(new.at);
            }
        }
        self.observed = new;
    }

    /// Whether the account is in use as far as can be told `now`; `None` if it cannot.
    pub(super) fn is_active(&self, now: Timestamp, span: Duration) -> Option<bool> {
        let holds = |time: Option<Timestamp>| time.is_some_and(|time| elapsed(time, now) <= span);
        if holds(self.rose_at) {
            Some(true)
        } else {
            holds(self.compared_at).then_some(false)
        }
    }

    /// The time of the figures in which the last rise was seen.
    pub(super) fn rose_at(&self) -> Option<Timestamp> {
        self.rose_at
    }
}

/// The activity of each account that was observed, by the number of its slot.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Activities(BTreeMap<u64, Activity>);

impl Activities {
    pub(super) fn of(&self, slot: u64) -> Option<&Activity> {
        self.0.get(&slot)
    }

    /// Takes in a reading taken `read_at`. Accounts that are not in it are forgotten.
    pub(super) fn update(&mut self, reading: &Reading, read_at: Timestamp, span: Duration) {
        let mut earlier = mem::take(&mut self.0);
        for account in &reading.accounts {
            let slot = account.slot;
            let sharing = reading.accounts.iter().filter(|other| other.slot == slot);
            if sharing.count() > 1 {
                continue;
            }
            // One observed later than this reading is from before the clock was set back.
            let kept = earlier
                .remove(&slot)
                .filter(|activity| activity.observed.at <= read_at);
            let activity = match &account.status {
                AccountStatus::Ok(usage) => observed(kept, Observation::of(usage, read_at), span),
                AccountStatus::Stale(_) | AccountStatus::Error | AccountStatus::Unknown => kept,
                AccountStatus::SignInNeeded
                | AccountStatus::NoCredentials
                | AccountStatus::ApiKey => None,
            };
            if let Some(activity) = activity {
                self.0.insert(slot, activity);
            }
        }
    }
}

fn observed(kept: Option<Activity>, new: Option<Observation>, span: Duration) -> Option<Activity> {
    let Some(new) = new else {
        return kept;
    };
    let Some(mut activity) = kept else {
        return Some(Activity::new(new));
    };
    activity.observe(new, span);
    Some(activity)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SPAN: Duration = Duration::from_mins(20);
    /// Later than any observation of these tests.
    const NEVER: i64 = 1_000_000;

    fn at(second: i64) -> Timestamp {
        Timestamp::from_second(1_893_470_400 + second).unwrap()
    }

    #[expect(
        clippy::unnecessary_wraps,
        reason = "a window of an observation is optional"
    )]
    fn window(percent: f64, resets_at: i64) -> Option<Window> {
        Some(Window {
            percent: Some(percent),
            resets_at: Some(at(resets_at)),
        })
    }

    #[expect(
        clippy::unnecessary_wraps,
        reason = "a window of an observation is optional"
    )]
    fn without_figure() -> Option<Window> {
        Some(Window {
            percent: None,
            resets_at: Some(at(NEVER)),
        })
    }

    fn seen(second: i64, five_hour: Option<Window>, seven_day: Option<Window>) -> Observation {
        Observation {
            at: at(second),
            five_hour,
            seven_day,
        }
    }

    /// Both windows with the given figures, none of which resets.
    fn figures(second: i64, five_hour: f64, seven_day: f64) -> Observation {
        seen(second, window(five_hour, NEVER), window(seven_day, NEVER))
    }

    fn after(observations: impl IntoIterator<Item = Observation>, span: Duration) -> Activity {
        let mut observations = observations.into_iter();
        let mut activity = Activity::new(observations.next().unwrap());
        for observation in observations {
            activity.observe(observation, span);
        }
        activity
    }

    /// The verdict at the time of the second observation.
    fn verdict(first: Observation, second: Observation) -> Option<bool> {
        let now = second.at;
        after([first, second], SPAN).is_active(now, SPAN)
    }

    #[test]
    fn a_rise_in_either_window_is_use() {
        for (five_hour, seven_day, expected) in [
            (12.0, 22.0, true),
            (11.0, 23.0, true),
            (12.0, 23.0, true),
            (10.0, 23.0, true),
            (11.0, 22.0, false),
            (10.0, 22.0, false),
            (10.0, 21.0, false),
        ] {
            assert_eq!(
                verdict(figures(0, 11.0, 22.0), figures(300, five_hour, seven_day)),
                Some(expected),
                "{five_hour} {seven_day}"
            );
        }
    }

    #[test]
    fn one_observation_tells_nothing() {
        let activity = after([figures(0, 11.0, 22.0)], SPAN);
        assert_eq!(activity.is_active(at(0), SPAN), None);
        assert_eq!(activity.rose_at(), None);
    }

    #[test]
    fn a_rise_is_at_least_a_hundredth_of_a_point() {
        for (before, now, expected) in [
            (11.0, 11.01, true),
            (0.0, 0.01, true),
            (99.99, 100.0, true),
            (11.0, 11.009, false),
            (130.0, 130.5, true),
            (130.0, 130.0, false),
        ] {
            assert_eq!(
                verdict(figures(0, before, 22.0), figures(300, now, 22.0)),
                Some(expected),
                "{before} {now}"
            );
        }
    }

    #[test]
    fn a_figure_that_is_not_higher_after_a_reset_says_nothing() {
        let reset = 200;
        let first = |seven_day| seen(0, window(50.0, reset), seven_day);
        for five_hour in [3.0, 50.0] {
            let second = |seven_day| seen(300, window(five_hour, NEVER), seven_day);

            assert_eq!(
                verdict(first(window(22.0, NEVER)), second(window(22.0, NEVER))),
                Some(false),
                "the week decides"
            );
            assert_eq!(
                verdict(first(window(22.0, NEVER)), second(window(23.0, NEVER))),
                Some(true),
                "the week decides"
            );
            assert_eq!(verdict(first(None), second(None)), None);
        }
        assert_eq!(
            verdict(first(None), seen(300, window(51.0, NEVER), None)),
            Some(true),
            "higher in the new window"
        );
    }

    #[test]
    fn a_reset_at_the_time_of_the_new_observation_is_between_the_two() {
        let lower_after_reset = |reset| {
            verdict(
                seen(0, window(50.0, reset), None),
                seen(300, window(3.0, NEVER), None),
            )
        };
        assert_eq!(lower_after_reset(300), None);
        assert_eq!(lower_after_reset(301), Some(false));
    }

    #[test]
    fn a_window_is_compared_only_with_a_figure_on_both_sides() {
        for missing in [None, without_figure()] {
            for (first, second) in [
                (window(11.0, NEVER), missing.clone()),
                (missing.clone(), window(12.0, NEVER)),
                (missing.clone(), missing.clone()),
            ] {
                assert_eq!(
                    verdict(
                        seen(0, first.clone(), None),
                        seen(300, second.clone(), None)
                    ),
                    None,
                    "{first:?} {second:?}"
                );
                assert_eq!(
                    verdict(
                        seen(0, first.clone(), window(22.0, NEVER)),
                        seen(300, second.clone(), window(22.0, NEVER))
                    ),
                    Some(false),
                    "{first:?} {second:?}"
                );
            }
        }
    }

    #[test]
    fn a_window_without_a_reset_time_is_compared() {
        let endless = |percent| {
            Some(Window {
                percent: Some(percent),
                resets_at: None,
            })
        };
        for (percent, expected) in [(12.0, true), (11.0, false)] {
            assert_eq!(
                verdict(
                    seen(0, endless(11.0), None),
                    seen(300, endless(percent), None)
                ),
                Some(expected)
            );
        }
    }

    #[test]
    fn a_window_that_had_ended_when_observed_is_not_compared() {
        for (first_reset, second_reset, expected) in [
            (0, NEVER, None),
            (1, NEVER, Some(true)),
            (NEVER, 300, None),
            (NEVER, 301, Some(true)),
        ] {
            assert_eq!(
                verdict(
                    seen(0, window(11.0, first_reset), None),
                    seen(300, window(12.0, second_reset), None)
                ),
                expected,
                "{first_reset} {second_reset}"
            );
        }
    }

    #[test]
    fn an_observation_that_cannot_be_compared_only_replaces_the_kept_one() {
        let rise = [figures(0, 11.0, 22.0), figures(300, 12.0, 22.0)];
        let mut activity = after(rise, SPAN);

        activity.observe(seen(600, None, None), SPAN);
        assert_eq!(activity.compared_at, Some(at(300)));
        assert_eq!(activity.rose_at, Some(at(300)));

        activity.observe(figures(900, 13.0, 23.0), SPAN);
        assert_eq!(activity.compared_at, Some(at(300)));
        assert_eq!(activity.observed, figures(900, 13.0, 23.0));
    }

    #[test]
    fn an_observation_is_new_only_more_than_a_minute_after_the_kept_one() {
        for (second, is_new) in [(-300, false), (0, false), (60, false), (61, true)] {
            let new = figures(second, 12.0, 22.0);
            let activity = after([figures(0, 11.0, 22.0), new.clone()], SPAN);

            let kept = if is_new { new } else { figures(0, 11.0, 22.0) };
            assert_eq!(activity.observed, kept, "{second}");
            assert_eq!(activity.rose_at.is_some(), is_new, "{second}");
            assert_eq!(activity.compared_at.is_some(), is_new, "{second}");
        }
    }

    #[test]
    fn observations_further_apart_than_the_span_are_not_compared() {
        for (gap, is_compared) in [(1200, true), (1201, false)] {
            let new = figures(gap, 12.0, 22.0);
            let activity = after([figures(0, 11.0, 22.0), new.clone()], SPAN);

            assert_eq!(activity.rose_at.is_some(), is_compared, "{gap}");
            assert_eq!(activity.compared_at.is_some(), is_compared, "{gap}");
            assert_eq!(activity.observed, new, "{gap}");
        }
    }

    #[test]
    fn the_times_stay_when_an_observation_comes_too_late() {
        let activity = after(
            [
                figures(0, 11.0, 22.0),
                figures(300, 12.0, 22.0),
                figures(1800, 13.0, 23.0),
            ],
            SPAN,
        );
        assert_eq!(activity.compared_at, Some(at(300)));
        assert_eq!(activity.rose_at, Some(at(300)));
    }

    #[test]
    fn the_span_is_three_intervals_but_at_least_twenty_minutes() {
        for (refresh, expected) in [(4, 20), (5, 20), (6, 20), (7, 21), (10, 30), (60, 180)] {
            assert_eq!(
                span(Duration::from_mins(refresh)),
                Duration::from_mins(expected),
                "{refresh}"
            );
        }
    }

    #[test]
    fn observations_a_quarter_of_an_hour_apart_are_compared_at_the_usual_interval() {
        let span = span(Duration::from_mins(5));
        let activity = after([figures(0, 11.0, 22.0), figures(900, 12.0, 22.0)], span);
        assert_eq!(activity.is_active(at(900), span), Some(true));
    }

    #[test]
    fn what_was_seen_holds_for_the_span() {
        let activity = after(
            [
                figures(0, 11.0, 22.0),
                figures(300, 12.0, 22.0),
                figures(600, 12.0, 22.0),
            ],
            SPAN,
        );
        for (second, expected) in [
            (600, Some(true)),
            (1500, Some(true)),
            (1501, Some(false)),
            (1800, Some(false)),
            (1801, None),
        ] {
            assert_eq!(activity.is_active(at(second), SPAN), expected, "{second}");
            assert_eq!(activity.rose_at(), Some(at(300)), "{second}");
        }
    }

    #[test]
    fn an_observation_is_timed_by_the_age_of_its_figures() {
        let usage = |age| Usage {
            five_hour: window(11.0, NEVER),
            seven_day: window(22.0, NEVER),
            age,
        };
        let aged = |seconds| usage(Some(Duration::from_secs(seconds)));

        assert_eq!(
            Observation::of(&aged(40), at(100)),
            Some(figures(60, 11.0, 22.0))
        );
        assert_eq!(
            Observation::of(&aged(340), at(400)),
            Some(figures(60, 11.0, 22.0)),
            "the same figures, told again"
        );
        assert_eq!(Observation::of(&usage(None), at(100)), None);
        assert_eq!(Observation::of(&aged(1), Timestamp::MIN), None);
        assert_eq!(Observation::of(&aged(u64::MAX), at(100)), None);
    }

    #[test]
    fn without_a_new_observation_the_kept_activity_stays() {
        let kept = after([figures(0, 11.0, 22.0), figures(300, 12.0, 22.0)], SPAN);
        assert_eq!(observed(Some(kept.clone()), None, SPAN), Some(kept));
        assert_eq!(observed(None, None, SPAN), None);
    }
}
