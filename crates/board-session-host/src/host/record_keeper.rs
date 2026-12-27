//! Keeping the record of a shell while it runs.

use std::path::PathBuf;

use jiff::Timestamp;

use super::viewers::ViewerId;
use crate::private_file;
use crate::protocol::ViewerKind;
use crate::shell_record::{AttachedRole, Attachment, End, HowEnded, ShellRecord, VERSION};

/// How many attachments a record holds.
const MAX_ATTACHMENTS: usize = 200;

/// Writes the record anew at every event. One that cannot be written is let be: the shell goes
/// first.
pub(super) struct RecordKeeper {
    path: PathBuf,
    record: ShellRecord,
    /// The viewer of each of the record's attachments, in the same order.
    viewers: Vec<ViewerId>,
}

impl RecordKeeper {
    /// Starts the record of a shell that starts now, in place of an earlier one at `path`.
    pub(super) fn start(path: PathBuf) -> Self {
        let keeper = Self {
            path,
            record: ShellRecord {
                version: VERSION,
                started: Timestamp::now(),
                attachments: Vec::new(),
                dropped_attachments: 0,
                end: None,
            },
            viewers: Vec::new(),
        };
        keeper.write();
        keeper
    }

    /// Viewer `id` of `kind`, whose connection process `pid` made, has attached.
    pub(super) fn attached(&mut self, id: ViewerId, pid: Option<u32>, kind: ViewerKind) {
        if self.viewers.len() == MAX_ATTACHMENTS {
            self.viewers.remove(0);
            self.record.attachments.remove(0);
            self.record.dropped_attachments += 1;
        }
        self.viewers.push(id);
        self.record.attachments.push(Attachment {
            at: Timestamp::now(),
            pid,
            role: match kind {
                ViewerKind::Desktop => AttachedRole::DesktopViewer,
                ViewerKind::Browser => AttachedRole::BoardServer,
            },
            left: None,
        });
        self.write();
    }

    pub(super) fn left(&mut self, id: ViewerId) {
        let Some(index) = self.viewers.iter().position(|&viewer| viewer == id) else {
            return;
        };
        self.record.attachments[index].left = Some(Timestamp::now());
        self.write();
    }

    /// The shell ends. Only the first cause counts: what follows, such as the signal the session
    /// host ends the shell with, is its effect.
    pub(super) fn ended(&mut self, how: HowEnded) {
        if self.record.end.is_none() {
            self.record.end = Some(End {
                at: Timestamp::now(),
                how,
            });
            self.write();
        }
    }

    fn write(&self) {
        let _ = private_file::write(&self.path, &self.record);
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::os::unix::fs::PermissionsExt;

    use super::*;
    use crate::shell_record;
    use crate::test_support::{Fixture, name};

    #[test]
    fn the_newest_attachments_stay_and_the_dropped_ones_are_counted() {
        let fixture = Fixture::new();
        let shell = name("shell");
        let mut keeper = RecordKeeper::start(fixture.dir.record_path(&shell));

        for id in 1..=203 {
            keeper.attached(ViewerId(id), u32::try_from(id).ok(), ViewerKind::Browser);
        }
        keeper.left(ViewerId(3));
        keeper.left(ViewerId(4));

        let record = shell_record::read(&fixture.dir, &shell).unwrap().unwrap();
        assert_eq!(record.attachments.len(), 200);
        assert_eq!(record.dropped_attachments, 3);
        assert_eq!(record.attachments[0].pid, Some(4));
        assert_eq!(record.attachments[199].pid, Some(203));
        let left = record.attachments.iter().filter(|one| one.left.is_some());
        assert_eq!(left.count(), 1);
        assert!(record.attachments[0].left.is_some());
    }

    #[test]
    fn the_first_cause_of_the_end_stays() {
        let fixture = Fixture::new();
        let shell = name("shell");
        let mut keeper = RecordKeeper::start(fixture.dir.record_path(&shell));

        keeper.ended(HowEnded::IdleLimit);
        keeper.ended(HowEnded::Signal(1));

        let record = shell_record::read(&fixture.dir, &shell).unwrap().unwrap();
        assert_eq!(record.end.unwrap().how, HowEnded::IdleLimit);
    }

    #[test]
    fn a_record_is_private_and_replaces_the_one_of_an_earlier_shell() {
        let fixture = Fixture::new();
        let shell = name("shell");
        let path = fixture.dir.record_path(&shell);
        RecordKeeper::start(path.clone()).ended(HowEnded::ExitCode(0));

        RecordKeeper::start(path.clone());

        let record = shell_record::read(&fixture.dir, &shell).unwrap().unwrap();
        assert_eq!(record.end, None);
        let mode = fs::metadata(path).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
    }
}
