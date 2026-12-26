//! The last points of one meter, in memory only.

use std::collections::VecDeque;
use std::time::Duration;

use jiff::Timestamp;

const MOST_POINTS: usize = 60;
const LONGEST_KEPT: Duration = Duration::from_mins(5);

#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Point<V> {
    pub at: Timestamp,
    pub value: V,
}

/// Points in the order of their times, oldest first.
#[derive(Debug, Clone, Default)]
pub(super) struct History<V>(VecDeque<Point<V>>);

impl<V> History<V> {
    pub fn add(&mut self, at: Timestamp, value: V) {
        // A point that is not before the new one is left from before the clock was set back.
        self.0.retain(|point| {
            point.at < at
                && Duration::try_from(at.duration_since(point.at))
                    .is_ok_and(|age| age <= LONGEST_KEPT)
        });
        self.0.push_back(Point { at, value });
        if self.0.len() > MOST_POINTS {
            self.0.pop_front();
        }
    }

    pub fn points(&self) -> impl Iterator<Item = &Point<V>> {
        self.0.iter()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(second: i64) -> Timestamp {
        Timestamp::from_second(second).unwrap()
    }

    fn seconds_after(additions: impl IntoIterator<Item = i64>) -> Vec<i64> {
        let mut history = History::default();
        for second in additions {
            history.add(at(second), ());
        }
        history.points().map(|point| point.at.as_second()).collect()
    }

    #[test]
    fn at_most_sixty_points_are_kept() {
        assert_eq!(seconds_after(0..70), (10..70).collect::<Vec<_>>());
    }

    #[test]
    fn a_pause_shorter_than_five_minutes_keeps_the_old_points_with_the_gap() {
        assert_eq!(seconds_after([0, 5, 200]), [0, 5, 200]);
    }

    #[test]
    fn points_older_than_five_minutes_are_dropped_when_one_is_added() {
        assert_eq!(seconds_after([0, 100, 300]), [0, 100, 300]);
        assert_eq!(seconds_after([0, 100, 301]), [100, 301]);
        assert_eq!(seconds_after([0, 5, 400]), [400]);
    }

    #[test]
    fn a_clock_set_back_drops_the_points_that_are_not_before_the_new_one() {
        assert_eq!(seconds_after([40, 100, 105, 50]), [40, 50]);
        assert_eq!(seconds_after([100, 100]), [100]);
    }
}
