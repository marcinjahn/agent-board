//! How the session size is nudged to make the program redraw.

use crate::Size;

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
