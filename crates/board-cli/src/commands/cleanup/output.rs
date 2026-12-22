//! How a listing and a removal are written for people.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use board_core::time;
use board_server::cleanup::{Kind, ListedEntry, Listing, RemovalReport};
use jiff::Timestamp;
use jiff::tz::TimeZone;

use crate::skill_backup::Backup;

/// The longest title written whole.
const TITLE_WIDTH: usize = 60;
const UNITS: [&str; 3] = ["KB", "MB", "GB"];

/// What can go, what stays because it cannot be told, and the skill backups.
pub(super) fn listing(listing: &Listing, backups: &[Backup], zone: &TimeZone) -> String {
    let mut text = if listing.entries.is_empty() {
        "Nothing to remove.\n".to_owned()
    } else {
        entries(&listing.entries, listing.bytes, zone)
    };
    if !listing.unclear.is_empty() {
        text.push_str("\nStaying, as it cannot be told whether they are in use:\n");
        for unclear in &listing.unclear {
            let _ = writeln!(
                text,
                "  {}: {}",
                printable(&unclear.name),
                printable(&unclear.reason)
            );
        }
    }
    if !backups.is_empty() {
        text.push_str("\nNot removed (skill backups, which you can delete by hand):\n");
        let rows: Vec<[String; 2]> = backups
            .iter()
            .map(|backup| {
                [
                    printable(&backup.path.display().to_string()),
                    backup.bytes.map_or_else(|| "size unknown".to_owned(), size),
                ]
            })
            .collect();
        table(&mut text, &rows, [Align::Left, Align::Right]);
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
            let _ = writeln!(
                text,
                "  {}: {}",
                printable(&kept.id),
                printable(&kept.reason)
            );
        }
    }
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
            .into_iter()
            .map(|(changed, entry)| {
                [
                    shortened(&printable(entry.title.as_deref().unwrap_or(&entry.name))),
                    changed.map_or_else(
                        || printable(&entry.last_changed),
                        |changed| {
                            changed
                                .to_zoned_datetime(zone.clone())
                                .strftime("%Y-%m-%d %H:%M")
                                .to_string()
                        },
                    ),
                    size(entry.bytes),
                ]
            })
            .collect();
        table(&mut text, &rows, [Align::Left, Align::Left, Align::Right]);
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
        table(&mut text, &rows, [Align::Left, Align::Right, Align::Right]);
    }
    let noun = if entries.len() == 1 {
        "entry"
    } else {
        "entries"
    };
    let _ = writeln!(text, "Total: {} {noun}, {}", entries.len(), size(bytes));
    text
}

fn shortened(title: &str) -> String {
    const ELLIPSIS: &str = "...";
    if title.chars().count() <= TITLE_WIDTH {
        return title.to_owned();
    }
    let kept: String = title.chars().take(TITLE_WIDTH - ELLIPSIS.len()).collect();
    format!("{kept}{ELLIPSIS}")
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

#[derive(Debug, Clone, Copy)]
enum Align {
    Left,
    Right,
}

/// Appends the rows, indented, in columns as wide as their widest cell.
fn table<const COLUMNS: usize>(
    text: &mut String,
    rows: &[[String; COLUMNS]],
    alignment: [Align; COLUMNS],
) {
    let widths: [usize; COLUMNS] = std::array::from_fn(|column| {
        rows.iter()
            .map(|row| row[column].chars().count())
            .max()
            .unwrap_or_default()
    });
    for row in rows {
        let cells: Vec<String> = row
            .iter()
            .zip(widths)
            .zip(alignment)
            .map(|((cell, width), align)| match align {
                Align::Left => format!("{cell:<width$}"),
                Align::Right => format!("{cell:>width$}"),
            })
            .collect();
        let _ = writeln!(text, "  {}", cells.join("  ").trim_end());
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use board_server::cleanup::{Failed, Kept, Unclear};
    use jiff::tz::Offset;

    use super::*;

    fn two_hours_east() -> TimeZone {
        TimeZone::fixed(Offset::constant(2))
    }

    fn entry(
        kind: &str,
        name: &str,
        title: Option<&str>,
        changed: &str,
        bytes: u64,
    ) -> ListedEntry {
        ListedEntry {
            id: format!("{kind}/{name}"),
            kind: kind.to_owned(),
            name: name.to_owned(),
            title: title.map(str::to_owned),
            last_changed: changed.to_owned(),
            bytes,
        }
    }

    fn made_up_entries() -> Vec<ListedEntry> {
        let long =
            "A very long title that goes on and on about everything the session did ".repeat(3);
        vec![
            entry(
                "session",
                "newer",
                Some("Red \u{1b}[31malert\u{1b}[0m\nand a\tbell\u{7}"),
                "2026-12-03T23:30:00Z",
                1536,
            ),
            entry("session", "older", None, "2026-11-20T08:05:00Z", 12),
            entry(
                "session",
                "long",
                Some(&long),
                "2026-12-04T10:00:00Z",
                3 << 20,
            ),
            entry(
                "unfinished-write",
                "boards/a.tmp",
                None,
                "2026-12-01T10:00:00Z",
                10,
            ),
            entry(
                "registration-record",
                "one",
                None,
                "2026-12-01T10:00:00Z",
                100,
            ),
            entry(
                "registration-record",
                "two",
                None,
                "2026-12-01T10:00:00Z",
                1000,
            ),
        ]
    }

    fn made_up_backups() -> Vec<Backup> {
        vec![
            Backup {
                path: PathBuf::from("/home/u/.claude/board-skill-backup-20231114T221320Z"),
                bytes: Some(2048),
            },
            Backup {
                path: PathBuf::from("/home/u/.claude/board-skill-backup-20260101T000000Z"),
                bytes: None,
            },
        ]
    }

    #[test]
    fn a_listing_of_everything() {
        let listed = Listing {
            entries: made_up_entries(),
            bytes: (3 << 20) + 2658,
            unclear: vec![Unclear {
                name: "odd".to_owned(),
                reason: "its board cannot be read".to_owned(),
            }],
        };

        insta::assert_snapshot!(listing(&listed, &made_up_backups(), &two_hours_east()));
    }

    #[test]
    fn a_listing_of_nothing_still_names_the_backups() {
        let listed = Listing {
            entries: Vec::new(),
            bytes: 0,
            unclear: Vec::new(),
        };

        assert_eq!(
            listing(&listed, &[], &two_hours_east()),
            "Nothing to remove.\n"
        );
        insta::assert_snapshot!(listing(&listed, &made_up_backups(), &two_hours_east()));
    }

    #[test]
    fn a_removal_with_something_kept() {
        let report = RemovalReport {
            removed: made_up_entries(),
            bytes: (3 << 20) + 2658,
            kept: vec![Kept {
                id: "session/back".to_owned(),
                reason: "its lifeline is held".to_owned(),
            }],
            failed: vec![Failed {
                id: "layout/x".to_owned(),
                error: "denied".to_owned(),
            }],
        };

        insta::assert_snapshot!(removal(&report, &two_hours_east()));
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
            (5000 << 30, "5000.0 GB"),
        ] {
            assert_eq!(size(bytes), written, "{bytes}");
        }
    }
}
