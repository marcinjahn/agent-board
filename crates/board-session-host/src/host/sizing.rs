//! The session size and how size changes compute it.

use crate::Size;
use crate::protocol::SizeChange;

/// The size [`SizeChange::Phone`] applies.
pub(super) const PHONE: Size = Size { cols: 46, rows: 30 };

/// The session size, and the size it had before the first of a run of resize changes.
#[derive(Debug)]
pub(super) struct SessionSize {
    current: Size,
    before_change: Option<Size>,
}

impl SessionSize {
    pub(super) fn new(current: Size) -> Self {
        Self {
            current,
            before_change: None,
        }
    }

    pub(super) fn current(&self) -> Size {
        self.current
    }

    /// Records that `size` has been applied to the pseudo-terminal.
    pub(super) fn set_current(&mut self, size: Size) {
        self.current = size;
    }

    /// The size `change` asks for. The first `Narrower` or `Phone` remembers the size they started
    /// from, which `Restore` returns to.
    pub(super) fn change(&mut self, change: SizeChange) -> Size {
        match change {
            SizeChange::Narrower => {
                self.remember_current();
                Size {
                    cols: self.current.cols.saturating_sub(1).max(1),
                    ..self.current
                }
            }
            SizeChange::Phone => {
                self.remember_current();
                PHONE
            }
            SizeChange::Restore => self.before_change.take().unwrap_or(self.current),
        }
    }

    /// A desktop viewer reported its own size, which supersedes any earlier change.
    pub(super) fn forget_change(&mut self) {
        self.before_change = None;
    }

    fn remember_current(&mut self) {
        self.before_change.get_or_insert(self.current);
    }
}

/// A size one column off `size`, which makes the program redraw when it is applied and `size` is
/// applied again: narrower, or wider for a session one column wide.
pub(super) fn nudge(size: Size) -> Size {
    let cols = if size.cols > 1 {
        size.cols - 1
    } else {
        size.cols + 1
    };
    Size { cols, ..size }
}

#[cfg(test)]
mod tests {
    use super::*;

    const START: Size = Size {
        cols: 120,
        rows: 40,
    };

    fn size(cols: u16, rows: u16) -> Size {
        Size { cols, rows }
    }

    fn applied(session: &mut SessionSize, change: SizeChange) -> Size {
        let target = session.change(change);
        session.set_current(target);
        target
    }

    #[test]
    fn narrower_takes_one_column_off() {
        let mut session = SessionSize::new(START);

        let target = session.change(SizeChange::Narrower);

        assert_eq!(target, size(119, 40));
    }

    #[test]
    fn narrower_never_goes_below_one_column() {
        let mut session = SessionSize::new(size(1, 10));

        let target = session.change(SizeChange::Narrower);

        assert_eq!(target, size(1, 10));
    }

    #[test]
    fn phone_applies_the_phone_size() {
        let mut session = SessionSize::new(START);

        let target = session.change(SizeChange::Phone);

        assert_eq!(target, PHONE);
    }

    #[test]
    fn restore_returns_to_the_size_before_the_first_change() {
        let mut session = SessionSize::new(START);
        applied(&mut session, SizeChange::Narrower);
        applied(&mut session, SizeChange::Narrower);
        applied(&mut session, SizeChange::Phone);

        let target = applied(&mut session, SizeChange::Restore);

        assert_eq!(target, START);
    }

    #[test]
    fn restore_clears_the_stored_size() {
        let mut session = SessionSize::new(START);
        applied(&mut session, SizeChange::Phone);
        applied(&mut session, SizeChange::Restore);
        session.set_current(size(90, 30));

        let target = session.change(SizeChange::Restore);

        assert_eq!(target, size(90, 30));
    }

    #[test]
    fn restore_with_nothing_stored_changes_nothing() {
        let mut session = SessionSize::new(START);

        let target = session.change(SizeChange::Restore);

        assert_eq!(target, START);
    }

    #[test]
    fn a_reported_size_clears_the_stored_size() {
        let mut session = SessionSize::new(START);
        applied(&mut session, SizeChange::Phone);
        session.forget_change();
        session.set_current(size(100, 50));

        let target = session.change(SizeChange::Restore);

        assert_eq!(target, size(100, 50));
    }

    #[test]
    fn a_change_after_a_reported_size_stores_the_reported_size() {
        let mut session = SessionSize::new(START);
        applied(&mut session, SizeChange::Phone);
        session.forget_change();
        session.set_current(size(100, 50));
        applied(&mut session, SizeChange::Narrower);

        let target = session.change(SizeChange::Restore);

        assert_eq!(target, size(100, 50));
    }

    #[test]
    fn the_nudge_is_one_column_narrower() {
        let target = nudge(START);

        assert_eq!(target, size(119, 40));
    }

    #[test]
    fn the_nudge_of_a_one_column_session_is_one_column_wider() {
        let target = nudge(size(1, 40));

        assert_eq!(target, size(2, 40));
    }
}
