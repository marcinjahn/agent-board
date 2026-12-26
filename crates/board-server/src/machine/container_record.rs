//! The record of the container that the program of a session in a cage started.
//!
//! The cage leaves it in the user's runtime directory. What it says is believed only as far as it
//! can be checked, and why a record is refused is not told: it counts as none.

use std::fs::{self, File};
use std::io::Read;
use std::os::fd::AsFd;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

use rustix::fs::{CWD, FileType, Mode, OFlags, fstat, openat};
use serde::Deserialize;

use super::processes::ProcessKey;

const VERSION: u64 = 1;
const DIRECTORY: &str = "agent-cage";
const MAX_BYTES: u64 = 4096;
const CONTAINER_ID_DIGITS: usize = 64;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Record {
    version: u64,
    wrapper_pid: u32,
    wrapper_start_ticks: u64,
    container_id: String,
    cgroup_path: String,
}

/// The directory of the control group of the container that `program` started, below the root
/// `control_groups`, if there is a valid record of it in `runtime_directory`. The record and the
/// group must belong to `user`. It blocks.
pub(super) fn control_group(
    program: ProcessKey,
    runtime_directory: &Path,
    control_groups: &Path,
    user: u32,
) -> Option<PathBuf> {
    let record: Record =
        serde_json::from_slice(&read(program.pid, runtime_directory, user)?).ok()?;
    let is_of_program = record.version == VERSION
        && record.wrapper_pid == program.pid
        && record.wrapper_start_ticks == program.started;
    if !is_of_program || !is_container_id(&record.container_id) {
        return None;
    }
    let path = path_below_root(&record.cgroup_path, &record.container_id)?;
    let directory = fs::canonicalize(control_groups).ok()?.join(path);
    // A link anywhere on the way would lead to another path.
    if fs::canonicalize(&directory).ok()? != directory {
        return None;
    }
    let metadata = fs::symlink_metadata(&directory).ok()?;
    (metadata.is_dir() && metadata.uid() == user).then_some(directory)
}

/// The content of the record of the program `pid`.
fn read(pid: u32, runtime_directory: &Path, user: u32) -> Option<Vec<u8>> {
    let flags = OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::CLOEXEC;
    let directory = openat(
        CWD,
        runtime_directory.join(DIRECTORY),
        flags | OFlags::DIRECTORY,
        Mode::empty(),
    )
    .ok()?;
    if !is_kept_by(user, &directory, FileType::Directory) {
        return None;
    }
    // Without `NONBLOCK`, opening a pipe would wait for its writer.
    let file = openat(
        &directory,
        format!("container-{pid}.json"),
        flags | OFlags::NONBLOCK,
        Mode::empty(),
    )
    .ok()?;
    if !is_kept_by(user, &file, FileType::RegularFile) {
        return None;
    }
    let mut content = Vec::new();
    let length = File::from(file)
        .take(MAX_BYTES + 1)
        .read_to_end(&mut content)
        .ok()?;
    (u64::try_from(length).ok()? <= MAX_BYTES).then_some(content)
}

/// Whether the opened `file` is of `kind`, belongs to `user` and can be written by nobody else.
fn is_kept_by(user: u32, file: impl AsFd, kind: FileType) -> bool {
    fstat(file).is_ok_and(|stat| {
        FileType::from_raw_mode(stat.st_mode) == kind
            && stat.st_uid == user
            && !Mode::from_raw_mode(stat.st_mode).intersects(Mode::WGRP | Mode::WOTH)
    })
}

fn is_container_id(id: &str) -> bool {
    id.len() == CONTAINER_ID_DIGITS
        && id
            .bytes()
            .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
}

/// The path of a control group without its leading `/`, if it can only lead down and its last
/// part names the container.
fn path_below_root<'a>(path: &'a str, container_id: &str) -> Option<&'a str> {
    let path = path.strip_prefix('/')?;
    let leads_down = path.split('/').all(|part| !matches!(part, "" | "." | ".."));
    let (_, last) = path.rsplit_once('/').unwrap_or(("", path));
    (leads_down && last.contains(container_id)).then_some(path)
}

#[cfg(test)]
mod tests {
    use std::fs::Permissions;
    use std::os::unix::fs::{PermissionsExt, symlink};

    use rustix::fs::mkfifoat;
    use serde_json::{Value, json};
    use tempfile::TempDir;

    use super::*;

    const RECORD: &str = r#"{
  "version": 1,
  "wrapperPid": 48211,
  "wrapperStartTicks": 1234567,
  "containerId": "0f1e2d3c4b5a69788796a5b4c3d2e1f00f1e2d3c4b5a69788796a5b4c3d2e1f0",
  "cgroupPath": "/user.slice/user-1000.slice/user@1000.service/agentcage.slice/libpod-0f1e2d3c4b5a69788796a5b4c3d2e1f00f1e2d3c4b5a69788796a5b4c3d2e1f0.scope"
}
"#;
    const ID: &str = "0f1e2d3c4b5a69788796a5b4c3d2e1f00f1e2d3c4b5a69788796a5b4c3d2e1f0";
    const SLICE: &str = "user.slice/user-1000.slice/user@1000.service/agentcage.slice";
    const PROGRAM: ProcessKey = ProcessKey {
        pid: 48211,
        started: 1_234_567,
    };

    /// A runtime directory with the record above, and the control group it names.
    struct Fixture {
        root: TempDir,
        user: u32,
    }

    impl Fixture {
        fn new() -> Self {
            let fixture = Self {
                root: tempfile::tempdir().unwrap(),
                user: rustix::process::geteuid().as_raw(),
            };
            fs::create_dir_all(fixture.records()).unwrap();
            // Whatever the umask of the test is.
            set_mode(&fixture.records(), 0o700);
            fixture.write(RECORD);
            fs::create_dir_all(fixture.group()).unwrap();
            fixture
        }

        fn runtime_directory(&self) -> PathBuf {
            self.root.path().join("run")
        }

        fn records(&self) -> PathBuf {
            self.runtime_directory().join("agent-cage")
        }

        fn file(&self) -> PathBuf {
            self.records().join("container-48211.json")
        }

        fn control_groups(&self) -> PathBuf {
            fs::canonicalize(self.root.path()).unwrap().join("cgroup")
        }

        fn group(&self) -> PathBuf {
            self.control_groups()
                .join(SLICE)
                .join(format!("libpod-{ID}.scope"))
        }

        fn write(&self, record: &str) {
            fs::write(self.file(), record).unwrap();
            set_mode(&self.file(), 0o600);
        }

        /// Writes the record with the value of one field changed.
        fn write_with(&self, field: &str, value: Value) {
            let mut record: Value = serde_json::from_str(RECORD).unwrap();
            record[field] = value;
            self.write(&record.to_string());
        }

        fn found(&self) -> Option<PathBuf> {
            control_group(
                PROGRAM,
                &self.runtime_directory(),
                &self.control_groups(),
                self.user,
            )
        }
    }

    fn set_mode(path: &Path, mode: u32) {
        fs::set_permissions(path, Permissions::from_mode(mode)).unwrap();
    }

    #[test]
    fn a_valid_record_gives_the_control_group() {
        let fixture = Fixture::new();
        assert_eq!(fixture.found(), Some(fixture.group()));
    }

    #[test]
    fn unknown_fields_are_ignored() {
        let fixture = Fixture::new();
        fixture.write_with("containerName", json!("made-up"));
        assert_eq!(fixture.found(), Some(fixture.group()));
    }

    #[test]
    fn without_a_record_there_is_no_group() {
        let fixture = Fixture::new();
        fs::remove_file(fixture.file()).unwrap();
        assert_eq!(fixture.found(), None);

        fs::remove_dir(fixture.records()).unwrap();
        assert_eq!(fixture.found(), None);
    }

    #[test]
    fn a_record_with_another_value_in_a_field_is_refused() {
        let upper_case = ID.to_uppercase();
        let refused = [
            ("version", json!(2)),
            ("wrapperPid", json!(48212)),
            ("wrapperStartTicks", json!(1_234_568)),
            ("containerId", json!(upper_case)),
            ("containerId", json!(&ID[1..])),
            ("containerId", json!("")),
        ];
        for (field, value) in refused {
            let fixture = Fixture::new();
            // A group whose name fits, so that the form of the id alone refuses the record.
            if let Some(id) = value.as_str() {
                let path = format!("/{SLICE}/libpod-{id}.scope");
                fs::create_dir_all(fixture.control_groups().join(&path[1..])).unwrap();
                let mut record: Value = serde_json::from_str(RECORD).unwrap();
                record["containerId"] = value.clone();
                record["cgroupPath"] = json!(path);
                fixture.write(&record.to_string());
            } else {
                fixture.write_with(field, value.clone());
            }
            assert_eq!(fixture.found(), None, "{field} {value}");
        }
    }

    #[test]
    fn a_record_that_is_not_json_is_refused() {
        let fixture = Fixture::new();
        for record in ["", "{", "[]", "container"] {
            fixture.write(record);
            assert_eq!(fixture.found(), None, "{record:?}");
        }
    }

    #[test]
    fn a_record_has_at_most_4096_bytes() {
        let fixture = Fixture::new();
        fixture.write(&format!("{RECORD:<4096}"));
        assert_eq!(fixture.found(), Some(fixture.group()));

        fixture.write(&format!("{RECORD:<4097}"));
        assert_eq!(fixture.found(), None);
    }

    #[test]
    fn a_path_that_does_not_plainly_lead_down_to_the_container_is_refused() {
        let fixture = Fixture::new();
        fs::create_dir_all(fixture.control_groups().join(ID).join("payload")).unwrap();
        let scope = format!("libpod-{ID}.scope");
        for path in [
            format!("{SLICE}/{scope}"),
            format!("/{SLICE}/../agentcage.slice/{scope}"),
            format!("/{SLICE}/./{scope}"),
            format!("/{SLICE}//{scope}"),
            format!("/{SLICE}/{scope}/"),
            format!("/{SLICE}"),
            format!("/{ID}/payload"),
            format!("/{SLICE}/absent-{ID}.scope"),
            "/".to_owned(),
            String::new(),
        ] {
            fixture.write_with("cgroupPath", json!(path));
            assert_eq!(fixture.found(), None, "{path}");
        }
    }

    #[test]
    fn a_control_group_reached_through_a_link_is_refused() {
        let fixture = Fixture::new();
        let outside = fixture.root.path().join("outside");
        fs::create_dir(&outside).unwrap();
        fs::remove_dir(fixture.group()).unwrap();
        symlink(&outside, fixture.group()).unwrap();
        assert_eq!(fixture.found(), None);
    }

    #[test]
    fn a_root_of_the_control_groups_that_is_a_link_is_resolved() {
        let fixture = Fixture::new();
        let link = fixture.root.path().join("link");
        symlink(fixture.control_groups(), &link).unwrap();
        let found = control_group(PROGRAM, &fixture.runtime_directory(), &link, fixture.user);
        assert_eq!(found, Some(fixture.group()));
    }

    #[test]
    fn a_control_group_that_is_a_file_is_refused() {
        let fixture = Fixture::new();
        fs::remove_dir(fixture.group()).unwrap();
        fs::write(fixture.group(), "").unwrap();
        assert_eq!(fixture.found(), None);
    }

    #[test]
    fn what_another_user_owns_is_refused() {
        let mut fixture = Fixture::new();
        fixture.user += 1;
        assert_eq!(fixture.found(), None);
    }

    #[test]
    fn each_owner_is_checked() {
        let fixture = Fixture::new();
        let directory = File::open(fixture.records()).unwrap();
        let file = File::open(fixture.file()).unwrap();
        for (opened, kind) in [
            (&directory, FileType::Directory),
            (&file, FileType::RegularFile),
        ] {
            assert!(is_kept_by(fixture.user, opened, kind));
            assert!(!is_kept_by(fixture.user + 1, opened, kind));
        }
    }

    #[test]
    fn a_record_that_others_can_write_is_refused() {
        for mode in [0o620, 0o602] {
            let fixture = Fixture::new();
            set_mode(&fixture.file(), mode);
            assert_eq!(fixture.found(), None, "{mode:o}");
        }
    }

    #[test]
    fn a_directory_that_others_can_write_is_refused() {
        for mode in [0o720, 0o702] {
            let fixture = Fixture::new();
            set_mode(&fixture.records(), mode);
            assert_eq!(fixture.found(), None, "{mode:o}");
        }
    }

    #[test]
    fn a_record_that_is_a_link_is_refused() {
        let fixture = Fixture::new();
        let elsewhere = fixture.records().join("elsewhere.json");
        fs::rename(fixture.file(), &elsewhere).unwrap();
        symlink(&elsewhere, fixture.file()).unwrap();
        assert_eq!(fixture.found(), None);
    }

    #[test]
    fn a_directory_that_is_a_link_is_refused() {
        let fixture = Fixture::new();
        let elsewhere = fixture.runtime_directory().join("elsewhere");
        fs::rename(fixture.records(), &elsewhere).unwrap();
        symlink(&elsewhere, fixture.records()).unwrap();
        assert_eq!(fixture.found(), None);
    }

    #[test]
    fn a_record_that_is_no_regular_file_is_refused_without_waiting() {
        let fixture = Fixture::new();
        fs::remove_file(fixture.file()).unwrap();
        mkfifoat(CWD, fixture.file(), Mode::RUSR | Mode::WUSR).unwrap();
        assert_eq!(fixture.found(), None);

        fs::remove_file(fixture.file()).unwrap();
        fs::create_dir(fixture.file()).unwrap();
        assert_eq!(fixture.found(), None);
    }
}
