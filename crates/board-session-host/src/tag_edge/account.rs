//! What the program has done to its terminal, as far as it has to be put back after the tag edge
//! was drawn: the account is of a terminal without the held row.

use unicode_width::UnicodeWidthStr as _;

use super::attributes::Attributes;

const TAB_WIDTH: usize = 8;

/// Rows and columns count from 0.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct Cursor {
    pub(super) row: u16,
    pub(super) col: u16,
    /// Whether the last column is written and the next character wraps.
    pub(super) waits: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Region {
    pub(super) top: u16,
    pub(super) bottom: u16,
}

#[derive(Debug, Clone, Copy)]
pub(super) struct Modes {
    pub(super) origin: bool,
    pub(super) autowrap: bool,
    /// Whether a line feed also returns to the first column.
    pub(super) newline: bool,
}

impl Default for Modes {
    fn default() -> Self {
        Self {
            origin: false,
            autowrap: true,
            newline: false,
        }
    }
}

/// The character after which the cursor waits to wrap. Only writing it again makes a terminal wait
/// again.
#[derive(Debug, Clone)]
pub(super) struct LastInRow {
    pub(super) text: String,
    pub(super) width: u16,
    pub(super) attributes: Attributes,
    pub(super) link: Option<Vec<u8>>,
}

#[derive(Debug, Clone, Default)]
struct Saved {
    cursor: Cursor,
    origin: bool,
    attributes: Attributes,
    last_in_row: Option<LastInRow>,
    /// Whether the terminal's own copy may lie outside the program's rows, as it was made in a
    /// larger size.
    outgrown: bool,
}

#[derive(Debug)]
pub(super) struct Account {
    cols: u16,
    rows: u16,
    pub(super) cursor: Cursor,
    /// The program's scroll region; `None` is all of its rows.
    region: Option<Region>,
    pub(super) modes: Modes,
    /// The private mode that switched to the other screen, while that one is shown.
    pub(super) other_screen: Option<u16>,
    /// The saved cursor of the main and of the other screen.
    saved: [Saved; 2],
    pub(super) attributes: Attributes,
    /// The body of the OSC that opened the hyperlink in force.
    pub(super) link: Option<Vec<u8>>,
    tab_stops: Vec<bool>,
    /// The last printed character with what was combined into it, until the cursor moves.
    cluster: String,
    /// Kept while the cursor waits and nothing changed its row since.
    pub(super) last_in_row: Option<LastInRow>,
    pub(super) last_printed: Option<char>,
}

impl Account {
    pub(super) fn new(cols: u16, rows: u16) -> Self {
        Self {
            cols,
            rows,
            cursor: Cursor::default(),
            region: None,
            modes: Modes::default(),
            other_screen: None,
            saved: Default::default(),
            attributes: Attributes::default(),
            link: None,
            tab_stops: default_tab_stops(0..usize::from(cols)).collect(),
            cluster: String::new(),
            last_in_row: None,
            last_printed: None,
        }
    }

    pub(super) fn resize(&mut self, cols: u16, rows: u16) {
        let known = self.tab_stops.len();
        self.tab_stops
            .extend(default_tab_stops(known..usize::from(cols)));
        (self.cols, self.rows) = (cols, rows);
        self.region = None;
        self.moved();
        self.cursor = self.inside(self.cursor);
        for index in 0..self.saved.len() {
            let inside = self.inside(self.saved[index].cursor);
            let saved = &mut self.saved[index];
            if saved.cursor != inside {
                saved.cursor = inside;
                saved.last_in_row = None;
                saved.outgrown = true;
            }
        }
    }

    fn inside(&self, cursor: Cursor) -> Cursor {
        let inside = Cursor {
            row: cursor.row.min(self.rows - 1),
            col: cursor.col.min(self.cols - 1),
            waits: cursor.waits,
        };
        Cursor {
            waits: cursor.waits && inside == cursor && cursor.col == self.cols - 1,
            ..inside
        }
    }

    pub(super) fn region(&self) -> Region {
        self.region.unwrap_or(Region {
            top: 0,
            bottom: self.rows - 1,
        })
    }

    pub(super) fn set_region(&mut self, region: Region) {
        self.region = Some(region);
        self.home();
    }

    pub(super) fn reset_region(&mut self) {
        self.region = None;
    }

    /// Whether the cursor is on the last row with the region ending above it. A terminal of the
    /// program's size has no row to go to from there and does not scroll.
    pub(super) fn is_stuck_on_last_row(&self) -> bool {
        self.cursor.row == self.rows - 1 && self.region().bottom != self.cursor.row
    }

    /// Whether no move leads back to the cursor's place: in origin mode moves stay in the region,
    /// and only a cursor that was saved elsewhere comes to stand outside of it.
    pub(super) fn is_out_of_reach(&self) -> bool {
        self.modes.origin && !self.is_in_region()
    }

    fn is_in_region(&self) -> bool {
        let region = self.region();
        (region.top..=region.bottom).contains(&self.cursor.row)
    }

    /// Notes that the cursor went elsewhere, which ends its waiting.
    fn moved(&mut self) {
        self.cursor.waits = false;
        self.cluster.clear();
        self.last_in_row = None;
    }

    /// Notes that cells changed under a cursor that stays where it is.
    pub(super) fn cells_changed(&mut self) {
        self.last_in_row = None;
    }

    pub(super) fn home(&mut self) {
        self.moved();
        self.cursor.col = 0;
        self.cursor.row = if self.modes.origin {
            self.region().top
        } else {
            0
        };
    }

    /// Goes to a row counted from 1, and from the region's top in origin mode.
    pub(super) fn go_to_row(&mut self, row: u16) {
        self.moved();
        self.cursor.row = if self.modes.origin {
            let Region { top, bottom } = self.region();
            top.saturating_add(row - 1).min(bottom)
        } else {
            (row - 1).min(self.rows - 1)
        };
    }

    /// Goes to a column counted from 1.
    pub(super) fn go_to_col(&mut self, col: u16) {
        self.moved();
        self.cursor.col = (col - 1).min(self.cols - 1);
    }

    pub(super) fn up(&mut self, count: u16) {
        let top = if self.is_in_region() {
            self.region().top
        } else {
            0
        };
        self.moved();
        self.cursor.row = self.cursor.row.saturating_sub(count).max(top);
    }

    /// How many of `count` rows the cursor can go down.
    pub(super) fn rows_down(&self, count: u16) -> u16 {
        let bottom = if self.is_in_region() {
            self.region().bottom
        } else {
            self.rows - 1
        };
        count.min(bottom - self.cursor.row)
    }

    /// Whether going down `count` rows would pass the last one.
    pub(super) fn passes_last_row(&self, count: u16) -> bool {
        self.cursor.row.saturating_add(count) > self.rows - 1
    }

    pub(super) fn down(&mut self, count: u16) {
        self.cursor.row += self.rows_down(count);
        self.moved();
    }

    pub(super) fn left(&mut self, count: u16) {
        self.moved();
        self.cursor.col = self.cursor.col.saturating_sub(count);
    }

    pub(super) fn right(&mut self, count: u16) {
        self.moved();
        self.cursor.col = self.cursor.col.saturating_add(count).min(self.cols - 1);
    }

    pub(super) fn carriage_return(&mut self) {
        self.moved();
        self.cursor.col = 0;
    }

    /// Goes one row down, scrolling at the region's end. The cursor goes on waiting.
    pub(super) fn index(&mut self) {
        if self.is_stuck_on_last_row() {
            return;
        }
        if self.cursor.row != self.region().bottom {
            self.cursor.row += 1;
        }
        self.cells_changed();
    }

    pub(super) fn reverse_index(&mut self) {
        if self.cursor.row != self.region().top {
            self.cursor.row = self.cursor.row.saturating_sub(1);
        }
        self.cells_changed();
    }

    pub(super) fn set_tab_stop(&mut self) {
        if let Some(stop) = self.tab_stops.get_mut(usize::from(self.cursor.col)) {
            *stop = true;
        }
    }

    pub(super) fn clear_tab_stop(&mut self) {
        if let Some(stop) = self.tab_stops.get_mut(usize::from(self.cursor.col)) {
            *stop = false;
        }
    }

    pub(super) fn clear_tab_stops(&mut self) {
        self.tab_stops.fill(false);
    }

    pub(super) fn tab(&mut self, count: u16) {
        self.moved();
        for _ in 0..count.min(self.cols) {
            self.cursor.col = (self.cursor.col + 1..self.cols)
                .find(|&col| self.is_tab_stop(col))
                .unwrap_or(self.cols - 1);
        }
    }

    pub(super) fn tab_back(&mut self, count: u16) {
        self.moved();
        for _ in 0..count.min(self.cols) {
            self.cursor.col = (0..self.cursor.col)
                .rev()
                .find(|&col| self.is_tab_stop(col))
                .unwrap_or(0);
        }
    }

    fn is_tab_stop(&self, col: u16) -> bool {
        self.tab_stops
            .get(usize::from(col))
            .copied()
            .unwrap_or(false)
    }

    /// Whether a character of `width` columns goes to the start of a next row.
    pub(super) fn wraps(&self, width: u16) -> bool {
        self.modes.autowrap
            && (self.cursor.waits || self.cursor.col.saturating_add(width) > self.cols)
    }

    pub(super) fn print(&mut self, character: char, width: u16) {
        let width = width.min(self.cols);
        if width == 0 {
            self.combine(character);
            return;
        }
        if self.wraps(width) {
            self.index();
            self.cursor.col = 0;
        }
        self.moved();
        self.cluster.push(character);
        self.last_printed = Some(character);
        self.cursor.col = self.cursor.col.min(self.cols - width);
        self.advance(width, width);
    }

    /// Moves past `step` columns that end a character of `width`.
    fn advance(&mut self, step: u16, width: u16) {
        self.cursor.col += step;
        if self.cursor.col < self.cols {
            return;
        }
        self.cursor.col = self.cols - 1;
        self.cursor.waits = self.modes.autowrap;
        if self.cursor.waits {
            self.last_in_row = Some(LastInRow {
                text: self.cluster.clone(),
                width,
                attributes: self.attributes.clone(),
                link: self.link.clone(),
            });
        }
    }

    /// Adds a character without a width of its own to the one before it. A variation selector can
    /// make that one wide, and then the cursor goes one column further.
    fn combine(&mut self, character: char) {
        if self.cluster.is_empty() {
            return;
        }
        let was_narrow = self.cluster.width() < 2;
        self.cluster.push(character);
        let widened = was_narrow && self.cluster.width() > 1;
        if !widened {
            if let Some(last) = &mut self.last_in_row {
                last.text.push(character);
            }
        } else if self.cursor.waits {
            // The character no longer fits and moves to the next row.
            self.index();
            self.cursor = Cursor {
                row: self.cursor.row,
                col: 2.min(self.cols - 1),
                waits: false,
            };
        } else {
            self.advance(1, 2);
        }
    }

    pub(super) fn save_cursor(&mut self) {
        self.saved[usize::from(self.other_screen.is_some())] = Saved {
            cursor: self.cursor,
            origin: self.modes.origin,
            attributes: self.attributes.clone(),
            last_in_row: self.last_in_row.clone(),
            outgrown: false,
        };
    }

    /// Brings back the saved cursor. Returns whether the terminal's own copy may be another place.
    pub(super) fn restore_cursor(&mut self) -> bool {
        let saved = self.saved[usize::from(self.other_screen.is_some())].clone();
        self.moved();
        self.cursor = saved.cursor;
        self.modes.origin = saved.origin;
        self.attributes = saved.attributes;
        self.last_in_row = saved.last_in_row;
        saved.outgrown
    }

    /// Shows the other screen, or the main one for `None`. What waits belongs to a character of the
    /// screen that is left.
    pub(super) fn switch_screen(&mut self, other: Option<u16>) {
        self.moved();
        self.other_screen = other;
    }

    pub(super) fn soft_reset(&mut self) {
        self.modes = Modes::default();
        self.region = None;
        self.attributes = Attributes::default();
        self.saved[usize::from(self.other_screen.is_some())] = Saved::default();
    }
}

fn default_tab_stops(cols: std::ops::Range<usize>) -> impl Iterator<Item = bool> + use<> {
    cols.map(|col| col.is_multiple_of(TAB_WIDTH))
}
