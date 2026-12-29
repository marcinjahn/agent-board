//! How a listing and a removal are written for people.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use board_core::time;
use board_server::cleanup::{
    HeldBack, Kind, ListedEntry, Listing, RemovalReport, paused_kept_line,
};
use jiff::Timestamp;
use jiff::tz::TimeZone;

use super::layout::{Align, INDENT, aligned, item, wrapped};

const UNITS: [&str; 6] = ["KB", "MB", "GB", "TB", "PB", "EB"];

/// What can go, and what stays because it cannot be told.
pub(super) fn listing(listing: &Listing, zone: &TimeZone) -> String {
    let mut text = if listing.entries.is_empty() {
        "Nothing to remove.\n".to_owned()
    } else {
        entries(&listing.entries, listing.bytes, zone)
    };
    if !listing.unclear.is_empty() {
        text.push_str("\nStaying, as it cannot be told whether they are in use:\n");
        for unclear in &listing.unclear {
            text.push_str(&item(
                &printable(&unclear.name),
                &printable(&unclear.reason),
            ));
        }
    }
    if let Some(held) = &listing.held_back {
        text.push_str(&held_back(held));
    }
    text.push_str(&paused_kept(listing.paused_kept));
    text
}

/// That sessions stay because they have a pause; nothing without any.
fn paused_kept(count: usize) -> String {
    paused_kept_line(count).map_or_else(String::new, |line| format!("\n{line}\n"))
}

/// That the files of session hosts stay, and everything that is to blame for it.
fn held_back(held: &HeldBack) -> String {
    let count = held.names.len();
    let hosts = if count == 1 {
        "session host"
    } else {
        "session hosts"
    };
    let heading =
        format!("Staying, as they may be in use: the files of {count} {hosts} old enough to go");
    let mut text = format!("\n{}", wrapped(&heading, 0));
    for board in &held.boards {
        text.push_str(&item(
            &printable(&board.name),
            &format!(
                "its board may link any of them: {}",
                printable(&board.reason)
            ),
        ));
    }
    if let Some(reason) = &held.session_hosts {
        text.push_str(&wrapped(
            &format!(
                "it cannot be told which session hosts are there: {}",
                printable(reason)
            ),
            INDENT,
        ));
    }
    if let Some(reason) = &held.boards_directory {
        text.push_str(&wrapped(
            &format!(
                "it cannot be told which boards link them: {}",
                printable(reason)
            ),
            INDENT,
        ));
    }
    text
}

/// What was removed, and what was kept and why. What failed is for standard error.
pub(super) fn removal(report: &RemovalReport, zone: &TimeZone) -> String {
    let mut text = if report.removed.is_empty() {
        "Nothing was removed.\n".to_owned()
    } else {
        format!("Removed:\n{}", entries(&report.removed, report.bytes, zone))
    };
    if !report.kept.is_empty() {
        text.push_str("\nKept:\n");
        for kept in &report.kept {
            text.push_str(&item(&printable(&kept.id), &printable(&kept.reason)));
        }
    }
    text.push_str(&paused_kept(report.paused_kept));
    text
}

/// `text` with its control characters replaced, so that nothing read from a file or a server
/// steers the terminal.
pub(super) fn printable(text: &str) -> String {
    text.chars()
        .map(|character| {
            if character.is_control() {
                char::REPLACEMENT_CHARACTER
            } else {
                character
            }
        })
        .collect()
}

/// The sessions, the oldest first, then each kind of leftover with its number and size, then the
/// total.
fn entries(entries: &[ListedEntry], bytes: u64, zone: &TimeZone) -> String {
    let session = Kind::SESSION.as_str();
    let mut sessions: Vec<(Option<Timestamp>, &ListedEntry)> = entries
        .iter()
        .filter(|entry| entry.kind == session)
        .map(|entry| (time::parse(&entry.last_changed).ok(), entry))
        .collect();
    sessions.sort_by(|a, b| (a.0, &a.1.id).cmp(&(b.0, &b.1.id)));
    let mut leftovers: BTreeMap<&str, (u64, u64)> = BTreeMap::new();
    for entry in entries.iter().filter(|entry| entry.kind != session) {
        let (count, size) = leftovers.entry(&entry.kind).or_default();
        *count += 1;
        *size = size.saturating_add(entry.bytes);
    }

    let mut text = String::new();
    if !sessions.is_empty() {
        text.push_str("Dead sessions:\n");
        let rows: Vec<[String; 3]> = sessions
            .iter()
            .map(|(changed, entry)| {
                let archived = if entry.archived { "  archived" } else { "" };
                [
                    changed.map_or_else(
                        || "time unknown".to_owned(),
                        |changed| {
                            changed
                                .to_zoned_datetime(zone.clone())
                                .strftime("%Y-%m-%d %H:%M")
                                .to_string()
                        },
                    ),
                    size(entry.bytes),
                    format!("{}{archived}", printable(&entry.name)),
                ]
            })
            .collect();
        for row in aligned(&rows, [Align::Left, Align::Right, Align::Left]) {
            let _ = writeln!(text, "  {row}");
        }
    }
    if !leftovers.is_empty() {
        text.push_str("Leftovers:\n");
        let rows: Vec<[String; 3]> = leftovers
            .into_iter()
            .map(|(kind, (count, bytes))| {
                [
                    printable(&kind.replace('-', " ")),
                    count.to_string(),
                    size(bytes),
                ]
            })
            .collect();
        for row in aligned(&rows, [Align::Left, Align::Right, Align::Right]) {
            let _ = writeln!(text, "  {row}");
        }
    }
    let noun = if entries.len() == 1 {
        "entry"
    } else {
        "entries"
    };
    let _ = writeln!(text, "Total: {} {noun}, {}", entries.len(), size(bytes));
    text
}

/// A size in steps of 1024, with one decimal from `KB` on.
fn size(bytes: u64) -> String {
    if bytes < 1024 {
        return format!("{bytes} B");
    }
    let mut unit = 0;
    let mut divisor: u128 = 1024;
    loop {
        // In tenths, so that a size that rounds up to 1024.0 is written in the next unit.
        let tenths = (u128::from(bytes) * 10 + divisor / 2) / divisor;
        if tenths < 10_240 || unit == UNITS.len() - 1 {
            return format!("{}.{} {}", tenths / 10, tenths % 10, UNITS[unit]);
        }
        unit += 1;
        divisor *= 1024;
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use board_server::cleanup::{Failed, Kept, Unclear};
    use jiff::tz::Offset;

    use super::*;

    fn two_hours_east() -> TimeZone {
        TimeZone::fixed(Offset::constant(2))
    }

    fn entry(kind: &str, name: &str, changed: &str, bytes: u64) -> ListedEntry {
        ListedEntry {
            id: format!("{kind}/{name}"),
            kind: kind.to_owned(),
            name: name.to_owned(),
            archived: false,
            last_changed: changed.to_owned(),
            bytes,
        }
    }

    fn made_up_entries() -> Vec<ListedEntry> {
        let archived = ListedEntry {
            archived: true,
            ..entry(
                "session",
                "0b7f3c1e-6a52-4a8e-9d43-5f1c2e8a7b90",
                "2026-11-28T14:20:00Z",
                48 << 10,
            )
        };
        vec![
            archived,
            entry(
                "session",
                "newer\u{1b}[31m\nand a\tbell\u{7}",
                "2026-12-03T23:30:00Z",
                1536,
            ),
            entry("session", "older", "2026-11-20T08:05:00Z", 12),
            entry("session", "long", "2026-12-04T10:00:00Z", 3 << 20),
            entry(
                "unfinished-write",
                "boards/a.tmp",
                "2026-12-01T10:00:00Z",
                10,
            ),
            entry("registration-record", "one", "2026-12-01T10:00:00Z", 100),
            entry("registration-record", "two", "2026-12-01T10:00:00Z", 1000),
        ]
    }

    fn names<const COUNT: usize>(names: [&str; COUNT]) -> BTreeSet<String> {
        names.map(str::to_owned).into()
    }

    fn assert_fits(text: &str) {
        for line in text.lines() {
            assert!(line.chars().count() <= 80, "{line:?} in:\n{text}");
        }
    }

    #[test]
    fn a_listing_of_everything() {
        let listed = Listing {
            entries: made_up_entries(),
            bytes: (3 << 20) + (48 << 10) + 2658,
            unclear: vec![Unclear {
                name: "odd".to_owned(),
                reason: "its board cannot be read".to_owned(),
            }],
            held_back: Some(HeldBack {
                names: names(["harbor-app-1", "harbor-app-2"]),
                boards: vec![Unclear {
                    name: "odd".to_owned(),
                    reason: "its board cannot be read".to_owned(),
                }],
                ..HeldBack::default()
            }),
            ..Listing::default()
        };

        insta::assert_snapshot!(listing(&listed, &two_hours_east()));
    }

    #[test]
    fn a_listing_of_nothing_says_so() {
        assert_eq!(
            listing(&Listing::default(), &two_hours_east()),
            "Nothing to remove.\n"
        );
    }

    #[test]
    fn everything_that_holds_back_the_files_of_session_hosts_is_named() {
        let listed = Listing {
            held_back: Some(HeldBack {
                names: names(["harbor-app-1"]),
                boards: vec![Unclear {
                    name: "odd".to_owned(),
                    reason: "its link cannot be read".to_owned(),
                }],
                session_hosts: Some("the runtime directory cannot be listed".to_owned()),
                boards_directory: Some("boards is no directory".to_owned()),
            }),
            ..Listing::default()
        };

        insta::assert_snapshot!(listing(&listed, &two_hours_east()));
    }

    #[test]
    fn no_line_is_wider_than_a_terminal_of_80_columns() {
        const SID: &str = "0b7f3c1e-6a52-4a8e-9d43-5f1c2e8a7b90";
        let reason = "a reason that needs quite some words to be told in full ".repeat(4);
        let in_doubt = vec![Unclear {
            name: SID.to_owned(),
            reason: reason.clone(),
        }];
        let widest = ListedEntry {
            archived: true,
            // The widest size there is.
            ..entry("session", SID, "2026-11-28T14:20:00Z", 1_048_524)
        };
        let mut entries = made_up_entries();
        entries.push(widest);
        let listed = Listing {
            entries: entries.clone(),
            bytes: u64::MAX,
            unclear: in_doubt.clone(),
            held_back: Some(HeldBack {
                names: names(["harbor-app-1"]),
                boards: in_doubt,
                session_hosts: Some(reason.clone()),
                boards_directory: Some(reason.clone()),
            }),
            paused_kept: 1000,
        };
        let report = RemovalReport {
            removed: entries,
            bytes: u64::MAX,
            kept: vec![Kept {
                id: format!("session/{SID}"),
                reason,
            }],
            failed: Vec::new(),
            paused_kept: 1000,
        };

        let listing = listing(&listed, &two_hours_east());
        let removal = removal(&report, &two_hours_east());

        assert_fits(&listing);
        assert_fits(&removal);
        let row = format!("  2026-11-28 16:20  1023.9 KB  {SID}  archived\n");
        assert!(listing.contains(&row), "{listing}");
        assert!(removal.contains(&row), "{removal}");
    }

    #[test]
    fn a_time_that_is_none_is_said_to_be_unknown() {
        let listed = Listing {
            entries: vec![entry("session", "s1", &"x".repeat(100), 1)],
            bytes: 1,
            ..Listing::default()
        };

        assert_eq!(
            listing(&listed, &two_hours_east()),
            "Dead sessions:\n  time unknown  1 B  s1\nTotal: 1 entry, 1 B\n"
        );
    }

    #[test]
    fn a_removal_with_something_kept() {
        let report = RemovalReport {
            removed: made_up_entries(),
            bytes: (3 << 20) + (48 << 10) + 2658,
            kept: vec![Kept {
                id: "session/back".to_owned(),
                reason: "its lifeline is held".to_owned(),
            }],
            failed: vec![Failed {
                id: "layout/x".to_owned(),
                error: "denied".to_owned(),
            }],
            ..RemovalReport::default()
        };

        insta::assert_snapshot!(removal(&report, &two_hours_east()));
    }

    #[test]
    fn sessions_kept_for_their_pause_are_counted_at_the_end() {
        for (paused_kept, line) in [
            (0, ""),
            (1, "\n1 paused session kept\n"),
            (3, "\n3 paused sessions kept\n"),
        ] {
            let listed = Listing {
                paused_kept,
                ..Listing::default()
            };
            let report = RemovalReport {
                paused_kept,
                ..RemovalReport::default()
            };

            assert_eq!(
                listing(&listed, &two_hours_east()),
                format!("Nothing to remove.\n{line}")
            );
            assert_eq!(
                removal(&report, &two_hours_east()),
                format!("Nothing was removed.\n{line}")
            );
        }
    }

    #[test]
    fn sizes_change_unit_at_1024() {
        for (bytes, written) in [
            (0, "0 B"),
            (1023, "1023 B"),
            (1024, "1.0 KB"),
            (1536, "1.5 KB"),
            (1_048_524, "1023.9 KB"),
            (1_048_525, "1.0 MB"),
            (1 << 20, "1.0 MB"),
            ((1 << 30) - 1, "1.0 GB"),
            (1 << 30, "1.0 GB"),
            (5000 << 30, "4.9 TB"),
            (u64::MAX, "16.0 EB"),
        ] {
            assert_eq!(size(bytes), written, "{bytes}");
        }
    }
}
