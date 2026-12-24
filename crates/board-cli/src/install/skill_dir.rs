//! Replacing the `board` skill directory with a symlink to the checkout.

use std::collections::BTreeMap;
use std::fmt::{self, Write as _};
use std::fs;
use std::io::{self, Read as _};
use std::os::unix::fs::symlink;
use std::path::Path;

use jiff::Timestamp;
use sha2::{Digest, Sha256};
use thiserror::Error;

use super::{Action, InstallContext, InstallError};
use crate::skill_backup;

const BOOTSTRAP_MANIFEST: &str = include_str!("bootstrap.sha256");
const TEMP_LINK_NAME: &str = ".board.link.tmp";
const IGNORED_DIR: &str = "__pycache__";
const DIGEST_HEX_LEN: usize = 64;

/// Why a manifest could not be parsed.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum ManifestError {
    #[error("line {line} is not `<sha256>  <path>`")]
    MalformedLine { line: usize },
    #[error("line {line} has an invalid SHA-256 digest")]
    InvalidDigest { line: usize },
    #[error("line {line} repeats the path {path}")]
    DuplicatePath { line: usize, path: String },
}

/// The expected SHA-256 digest of every file of a skill directory, by
/// slash-separated relative path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Manifest {
    digests: BTreeMap<String, String>,
}

impl Manifest {
    /// Parses `sha256sum` output (`<hex>  <path>` per line).
    ///
    /// # Errors
    ///
    /// Fails on a line that is not in that format, has a malformed digest, or
    /// repeats a path.
    pub fn parse(text: &str) -> Result<Self, ManifestError> {
        let mut digests = BTreeMap::new();
        for (index, line) in text.lines().enumerate() {
            let line_number = index + 1;
            let (digest, path) = line
                .split_once("  ")
                .filter(|(_, path)| !path.is_empty())
                .ok_or(ManifestError::MalformedLine { line: line_number })?;
            let is_hex_digest = digest.len() == DIGEST_HEX_LEN
                && digest
                    .bytes()
                    .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'));
            if !is_hex_digest {
                return Err(ManifestError::InvalidDigest { line: line_number });
            }
            if digests.insert(path.to_owned(), digest.to_owned()).is_some() {
                return Err(ManifestError::DuplicatePath {
                    line: line_number,
                    path: path.to_owned(),
                });
            }
        }
        Ok(Self { digests })
    }

    /// The manifest of the repository's bootstrap commit, embedded at build time.
    ///
    /// # Errors
    ///
    /// Fails if the embedded manifest is malformed.
    pub fn bootstrap() -> Result<Self, ManifestError> {
        Self::parse(BOOTSTRAP_MANIFEST)
    }

    /// The manifest's paths in sorted order.
    pub fn paths(&self) -> impl Iterator<Item = &str> {
        self.digests.keys().map(String::as_str)
    }

    fn digest(&self, path: &str) -> Option<&str> {
        self.digests.get(path).map(String::as_str)
    }
}

/// How a path differs from the manifest.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DifferenceKind {
    /// Listed in the manifest, but with other content or as another kind of entry.
    Changed,
    /// Listed in the manifest, but absent.
    Missing,
    /// Present, but not listed in the manifest.
    Extra,
}

impl fmt::Display for DifferenceKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Changed => "changed",
            Self::Missing => "missing",
            Self::Extra => "extra",
        })
    }
}

/// One path of a skill directory that differs from the manifest.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Difference {
    pub path: String,
    pub kind: DifferenceKind,
}

/// The differences found in a skill directory, sorted by path. Displays as one
/// `<kind> <path>` line per difference.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Differences(pub Vec<Difference>);

impl fmt::Display for Differences {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (index, difference) in self.0.iter().enumerate() {
            if index > 0 {
                writeln!(f)?;
            }
            write!(f, "  {} {}", difference.kind, difference.path)?;
        }
        Ok(())
    }
}

/// What a directory walk found at a path.
enum Entry {
    File {
        digest: String,
    },
    /// Anything that is neither a regular file nor a directory, such as a symlink.
    Other,
}

/// Replaces the `board` skill directory with a symlink to the checkout, after
/// checking the directory against the bootstrap manifest.
///
/// # Errors
///
/// Fails, changing nothing, when the directory differs from the bootstrap
/// content, is a symlink elsewhere, or is not a directory.
pub fn install(ctx: &InstallContext) -> Result<Vec<Action>, InstallError> {
    install_verified_against(ctx, &Manifest::bootstrap()?, Timestamp::now())
}

fn install_verified_against(
    ctx: &InstallContext,
    manifest: &Manifest,
    now: Timestamp,
) -> Result<Vec<Action>, InstallError> {
    let skill_dir = ctx.skill_dir();
    let metadata = match fs::symlink_metadata(&skill_dir) {
        Ok(metadata) => metadata,
        Err(err) if err.kind() == io::ErrorKind::NotFound => {
            return link_missing(ctx, &skill_dir);
        }
        Err(err) => return Err(InstallError::io("inspect", &skill_dir)(err)),
    };

    if metadata.is_symlink() {
        return check_existing_link(ctx, &skill_dir);
    }
    if !metadata.is_dir() {
        return Err(InstallError::NotADirectory { path: skill_dir });
    }

    let differences = verify(&skill_dir, manifest)?;
    if !differences.0.is_empty() {
        return Err(InstallError::Drift {
            path: skill_dir,
            repo_root: ctx.repo_root.clone(),
            differences,
        });
    }
    replace_directory(ctx, &skill_dir, now)
}

fn link_missing(ctx: &InstallContext, link: &Path) -> Result<Vec<Action>, InstallError> {
    let skills_dir = ctx.skills_dir();
    fs::create_dir_all(&skills_dir).map_err(InstallError::io("create", &skills_dir))?;
    symlink(&ctx.repo_root, link).map_err(InstallError::io("create symlink", link))?;
    Ok(vec![linked(ctx)])
}

fn check_existing_link(
    ctx: &InstallContext,
    skill_dir: &Path,
) -> Result<Vec<Action>, InstallError> {
    let resolved = fs::canonicalize(skill_dir).ok();
    let expected =
        fs::canonicalize(&ctx.repo_root).map_err(InstallError::io("resolve", &ctx.repo_root))?;
    if resolved.as_deref() == Some(expected.as_path()) {
        return Ok(vec![Action::SkillDirAlreadyLinked {
            skill_dir: skill_dir.to_path_buf(),
            repo_root: ctx.repo_root.clone(),
        }]);
    }
    let target = fs::read_link(skill_dir).map_err(InstallError::io("read symlink", skill_dir))?;
    Err(InstallError::ForeignSymlink {
        path: skill_dir.to_path_buf(),
        target,
        repo_root: ctx.repo_root.clone(),
    })
}

/// Moves the verified directory to a backup outside the skills directory and
/// puts the symlink in its place.
fn replace_directory(
    ctx: &InstallContext,
    skill_dir: &Path,
    now: Timestamp,
) -> Result<Vec<Action>, InstallError> {
    let backup = ctx.claude_dir().join(skill_backup::name(now));
    if fs::symlink_metadata(&backup).is_ok() {
        return Err(InstallError::BackupExists { path: backup });
    }

    // The symlink is built beside its destination first so that the final
    // rename is atomic and `skill_dir` is missing only between the last two
    // renames. Renaming (rather than copying) the old directory leaves
    // processes running from it undisturbed.
    let temp_link = ctx.skills_dir().join(TEMP_LINK_NAME);
    remove_stale(&temp_link)?;
    symlink(&ctx.repo_root, &temp_link).map_err(InstallError::io("create symlink", &temp_link))?;

    if let Err(err) = fs::rename(skill_dir, &backup) {
        let _ = fs::remove_file(&temp_link);
        return Err(InstallError::io("move", skill_dir)(err));
    }
    if let Err(err) = fs::rename(&temp_link, skill_dir) {
        let _ = fs::rename(&backup, skill_dir);
        let _ = fs::remove_file(&temp_link);
        return Err(InstallError::io("replace", skill_dir)(err));
    }

    Ok(vec![
        Action::SkillDirMoved {
            skill_dir: skill_dir.to_path_buf(),
            backup,
        },
        linked(ctx),
    ])
}

fn linked(ctx: &InstallContext) -> Action {
    Action::SkillDirLinked {
        skill_dir: ctx.skill_dir(),
        repo_root: ctx.repo_root.clone(),
    }
}

fn remove_stale(path: &Path) -> Result<(), InstallError> {
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(err) => Err(InstallError::io("remove", path)(err)),
    }
}

/// Compares every regular file under `dir`, ignoring `__pycache__` directories,
/// with the manifest.
///
/// # Errors
///
/// Fails if the directory cannot be read.
pub fn verify(dir: &Path, manifest: &Manifest) -> Result<Differences, InstallError> {
    let mut found = BTreeMap::new();
    scan(dir, "", &mut found)?;

    let mut differences = BTreeMap::new();
    for (path, entry) in &found {
        let kind = match (manifest.digest(path), entry) {
            (Some(expected), Entry::File { digest }) if expected == digest => continue,
            (Some(_), _) => DifferenceKind::Changed,
            (None, _) => DifferenceKind::Extra,
        };
        differences.insert(path.clone(), kind);
    }
    for path in manifest.paths().filter(|path| !found.contains_key(*path)) {
        differences.insert(path.to_owned(), DifferenceKind::Missing);
    }

    Ok(Differences(
        differences
            .into_iter()
            .map(|(path, kind)| Difference { path, kind })
            .collect(),
    ))
}

fn scan(dir: &Path, prefix: &str, found: &mut BTreeMap<String, Entry>) -> Result<(), InstallError> {
    for item in fs::read_dir(dir).map_err(InstallError::io("read", dir))? {
        let item = item.map_err(InstallError::io("read", dir))?;
        let path = item.path();
        let name = item.file_name().to_string_lossy().into_owned();
        let relative = if prefix.is_empty() {
            name.clone()
        } else {
            format!("{prefix}/{name}")
        };
        let file_type = item
            .file_type()
            .map_err(InstallError::io("inspect", &path))?;

        if file_type.is_dir() {
            if name != IGNORED_DIR {
                scan(&path, &relative, found)?;
            }
        } else if file_type.is_file() {
            let digest = sha256_hex(&path)?;
            found.insert(relative, Entry::File { digest });
        } else {
            found.insert(relative, Entry::Other);
        }
    }
    Ok(())
}

fn sha256_hex(path: &Path) -> Result<String, InstallError> {
    let mut file = fs::File::open(path).map_err(InstallError::io("open", path))?;
    let mut hasher = Sha256::new();
    let mut buffer = [0_u8; 16 * 1024];
    loop {
        match file.read(&mut buffer) {
            Ok(0) => break,
            Ok(read) => hasher.update(&buffer[..read]),
            Err(err) if err.kind() == io::ErrorKind::Interrupted => {}
            Err(err) => return Err(InstallError::io("read", path)(err)),
        }
    }
    Ok(hex(&hasher.finalize()))
}

fn hex(bytes: &[u8]) -> String {
    bytes
        .iter()
        .fold(String::with_capacity(bytes.len() * 2), |mut out, byte| {
            let _ = write!(out, "{byte:02x}");
            out
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::service::Systemctl;
    use board_session_host::socket_dir::SocketDirectory;
    use tempfile::TempDir;

    const FILES: [(&str, &str); 3] = [
        ("SKILL.md", "skill text\n"),
        ("bin/board-server", "#!/bin/sh\n"),
        ("tests/test_storage.py", "import os\n"),
    ];

    const BACKUP_NAME: &str = "board-skill-backup-20231114T221320Z";

    fn now() -> Timestamp {
        Timestamp::from_second(1_700_000_000).unwrap()
    }

    fn digest_of(content: &str) -> String {
        hex(&Sha256::digest(content.as_bytes()))
    }

    fn manifest() -> Manifest {
        let mut text = String::new();
        for (path, content) in FILES {
            writeln!(text, "{}  {path}", digest_of(content)).unwrap();
        }
        Manifest::parse(&text).unwrap()
    }

    struct Fixture {
        _root: TempDir,
        ctx: InstallContext,
    }

    impl Fixture {
        fn new() -> Self {
            let root = TempDir::new().unwrap();
            let home = root.path().join("home");
            let repo_root = root.path().join("repo");
            fs::create_dir_all(home.join(".claude/skills")).unwrap();
            fs::create_dir_all(&repo_root).unwrap();
            let tools = root.path().join("tools");
            let state_dir = root.path().join("state");
            let config_home = root.path().join("config");
            let socket_dir = SocketDirectory::new(root.path().join("session-sockets"));
            Self {
                _root: root,
                ctx: InstallContext {
                    state_dir,
                    socket_dir,
                    config_home,
                    systemctl: Systemctl::new(tools.join("systemctl")),
                    home,
                    repo_root,
                    port: 0,
                    in_cage: false,
                },
            }
        }

        fn with_skill_dir() -> Self {
            let fixture = Self::new();
            for (path, content) in FILES {
                fixture.write(path, content);
            }
            fixture
        }

        fn skill_dir(&self) -> std::path::PathBuf {
            self.ctx.skill_dir()
        }

        fn write(&self, path: &str, content: &str) {
            let target = self.skill_dir().join(path);
            fs::create_dir_all(target.parent().unwrap()).unwrap();
            fs::write(target, content).unwrap();
        }

        fn install(&self) -> Result<Vec<Action>, InstallError> {
            install_verified_against(&self.ctx, &manifest(), now())
        }

        fn backup(&self) -> std::path::PathBuf {
            self.ctx.claude_dir().join(BACKUP_NAME)
        }

        /// Asserts that the skill directory is still a real directory with all its files.
        fn assert_untouched(&self) {
            let metadata = fs::symlink_metadata(self.skill_dir()).unwrap();
            assert!(metadata.is_dir() && !metadata.is_symlink());
            assert!(!self.backup().exists());
            assert!(!self.ctx.skills_dir().join(TEMP_LINK_NAME).exists());
        }
    }

    fn drift(result: Result<Vec<Action>, InstallError>) -> (Vec<(String, String)>, String) {
        let err = result.expect_err("install should refuse");
        let InstallError::Drift { differences, .. } = &err else {
            panic!("expected a drift error, got {err:?}");
        };
        let listed = differences
            .0
            .iter()
            .map(|d| (d.kind.to_string(), d.path.clone()))
            .collect();
        (listed, err.to_string())
    }

    fn pair(kind: &str, path: &str) -> (String, String) {
        (kind.to_owned(), path.to_owned())
    }

    #[test]
    fn matching_directory_is_backed_up_and_linked() {
        let fixture = Fixture::with_skill_dir();

        let actions = fixture.install().unwrap();

        let lines: Vec<String> = actions.iter().map(ToString::to_string).collect();
        assert_eq!(
            lines,
            [
                format!(
                    "moved {} to {}",
                    fixture.skill_dir().display(),
                    fixture.backup().display()
                ),
                format!(
                    "linked {} to {}",
                    fixture.skill_dir().display(),
                    fixture.ctx.repo_root.display()
                ),
            ]
        );
        assert_eq!(
            fs::read_link(fixture.skill_dir()).unwrap(),
            fixture.ctx.repo_root
        );
        for (path, content) in FILES {
            assert_eq!(
                fs::read_to_string(fixture.backup().join(path)).unwrap(),
                content
            );
        }
        assert!(!fixture.ctx.skills_dir().join(TEMP_LINK_NAME).exists());
    }

    #[test]
    fn second_run_reports_already_linked_and_changes_nothing() {
        let fixture = Fixture::with_skill_dir();
        fixture.install().unwrap();

        let actions = fixture.install().unwrap();

        assert_eq!(
            actions.iter().map(ToString::to_string).collect::<Vec<_>>(),
            [format!(
                "skill directory {} already links to {}",
                fixture.skill_dir().display(),
                fixture.ctx.repo_root.display()
            )]
        );
        assert_eq!(
            fs::read_link(fixture.skill_dir()).unwrap(),
            fixture.ctx.repo_root
        );
        assert_eq!(fs::read_dir(fixture.ctx.claude_dir()).unwrap().count(), 2);
    }

    #[test]
    fn link_resolving_to_the_repository_root_counts_as_linked() {
        let fixture = Fixture::new();
        let indirect = fixture.ctx.home.join("indirect");
        symlink(&fixture.ctx.repo_root, &indirect).unwrap();
        symlink(&indirect, fixture.skill_dir()).unwrap();

        let actions = fixture.install().unwrap();

        assert!(matches!(
            actions[..],
            [Action::SkillDirAlreadyLinked { .. }]
        ));
    }

    #[test]
    fn pycache_directories_are_ignored_at_any_depth() {
        let fixture = Fixture::with_skill_dir();
        fixture.write("tests/__pycache__/support.pyc", "bytecode");
        fixture.write("__pycache__/nested/other.pyc", "bytecode");

        fixture.install().unwrap();

        assert!(
            fixture
                .backup()
                .join("tests/__pycache__/support.pyc")
                .is_file()
        );
    }

    #[test]
    fn changed_file_refuses_and_leaves_directory_untouched() {
        let fixture = Fixture::with_skill_dir();
        fixture.write("SKILL.md", "edited\n");

        let (listed, message) = drift(fixture.install());

        assert_eq!(listed, [pair("changed", "SKILL.md")]);
        assert!(message.ends_with(&format!(
            "{} differs from the board's bootstrap commit, so it was left as it is. \
             Move those edits into the repository at {} or undo them, then run install again.",
            fixture.skill_dir().display(),
            fixture.ctx.repo_root.display()
        )));
        assert!(message.contains("  changed SKILL.md\n"));
        fixture.assert_untouched();
        assert_eq!(
            fs::read_to_string(fixture.skill_dir().join("SKILL.md")).unwrap(),
            "edited\n"
        );
    }

    #[test]
    fn missing_file_refuses_and_leaves_directory_untouched() {
        let fixture = Fixture::with_skill_dir();
        fs::remove_file(fixture.skill_dir().join("bin/board-server")).unwrap();

        let (listed, _) = drift(fixture.install());

        assert_eq!(listed, [pair("missing", "bin/board-server")]);
        fixture.assert_untouched();
    }

    #[test]
    fn extra_file_refuses_and_leaves_directory_untouched() {
        let fixture = Fixture::with_skill_dir();
        fixture.write("notes/todo.txt", "remember\n");

        let (listed, _) = drift(fixture.install());

        assert_eq!(listed, [pair("extra", "notes/todo.txt")]);
        fixture.assert_untouched();
    }

    #[test]
    fn symlink_inside_refuses_and_leaves_directory_untouched() {
        let fixture = Fixture::with_skill_dir();
        symlink("SKILL.md", fixture.skill_dir().join("alias.md")).unwrap();
        fs::remove_file(fixture.skill_dir().join("bin/board-server")).unwrap();
        symlink("../SKILL.md", fixture.skill_dir().join("bin/board-server")).unwrap();

        let (listed, _) = drift(fixture.install());

        assert_eq!(
            listed,
            [
                pair("extra", "alias.md"),
                pair("changed", "bin/board-server")
            ]
        );
        fixture.assert_untouched();
    }

    #[test]
    fn all_differences_are_listed_in_path_order() {
        let fixture = Fixture::with_skill_dir();
        fixture.write("SKILL.md", "edited\n");
        fixture.write("zzz.txt", "extra\n");
        fs::remove_file(fixture.skill_dir().join("tests/test_storage.py")).unwrap();

        let (listed, _) = drift(fixture.install());

        assert_eq!(
            listed,
            [
                pair("changed", "SKILL.md"),
                pair("missing", "tests/test_storage.py"),
                pair("extra", "zzz.txt"),
            ]
        );
    }

    #[test]
    fn symlink_to_another_directory_refuses() {
        let fixture = Fixture::new();
        let elsewhere = fixture.ctx.home.join("elsewhere");
        fs::create_dir(&elsewhere).unwrap();
        symlink(&elsewhere, fixture.skill_dir()).unwrap();

        let err = fixture.install().unwrap_err();

        assert!(matches!(err, InstallError::ForeignSymlink { .. }));
        let message = err.to_string();
        assert!(message.contains(&fixture.skill_dir().display().to_string()));
        assert!(message.contains(&elsewhere.display().to_string()));
        assert_eq!(fs::read_link(fixture.skill_dir()).unwrap(), elsewhere);
    }

    #[test]
    fn dangling_symlink_refuses() {
        let fixture = Fixture::new();
        symlink(fixture.ctx.home.join("gone"), fixture.skill_dir()).unwrap();

        let err = fixture.install().unwrap_err();

        assert!(matches!(err, InstallError::ForeignSymlink { .. }));
    }

    #[test]
    fn regular_file_refuses() {
        let fixture = Fixture::new();
        fs::write(fixture.skill_dir(), "not a directory").unwrap();

        let err = fixture.install().unwrap_err();

        assert!(matches!(err, InstallError::NotADirectory { .. }));
        assert_eq!(
            fs::read_to_string(fixture.skill_dir()).unwrap(),
            "not a directory"
        );
    }

    #[test]
    fn missing_directory_gets_linked() {
        let fixture = Fixture::new();

        let actions = fixture.install().unwrap();

        assert_eq!(
            actions,
            [Action::SkillDirLinked {
                skill_dir: fixture.skill_dir(),
                repo_root: fixture.ctx.repo_root.clone(),
            }]
        );
        assert_eq!(
            fs::read_link(fixture.skill_dir()).unwrap(),
            fixture.ctx.repo_root
        );
    }

    #[test]
    fn missing_skills_directory_is_created() {
        let fixture = Fixture::new();
        fs::remove_dir(fixture.ctx.skills_dir()).unwrap();

        fixture.install().unwrap();

        assert_eq!(
            fs::read_link(fixture.skill_dir()).unwrap(),
            fixture.ctx.repo_root
        );
    }

    #[test]
    fn existing_backup_refuses_before_changing_anything() {
        let fixture = Fixture::with_skill_dir();
        fs::create_dir(fixture.backup()).unwrap();

        let err = fixture.install().unwrap_err();

        assert!(
            matches!(err, InstallError::BackupExists { ref path } if *path == fixture.backup())
        );
        let metadata = fs::symlink_metadata(fixture.skill_dir()).unwrap();
        assert!(metadata.is_dir() && !metadata.is_symlink());
        assert!(fixture.skill_dir().join("SKILL.md").is_file());
        assert!(!fixture.ctx.skills_dir().join(TEMP_LINK_NAME).exists());
    }

    #[test]
    fn stale_temporary_link_is_replaced() {
        let fixture = Fixture::with_skill_dir();
        symlink(
            "/nonexistent",
            fixture.ctx.skills_dir().join(TEMP_LINK_NAME),
        )
        .unwrap();

        fixture.install().unwrap();

        assert_eq!(
            fs::read_link(fixture.skill_dir()).unwrap(),
            fixture.ctx.repo_root
        );
        assert!(!fixture.ctx.skills_dir().join(TEMP_LINK_NAME).exists());
    }

    #[test]
    fn embedded_manifest_lists_the_bootstrap_files() {
        let manifest = Manifest::bootstrap().unwrap();

        assert_eq!(
            manifest.paths().collect::<Vec<_>>(),
            [
                "SKILL.md",
                "bin/board-server",
                "bin/session-board",
                "board.html",
                "deploy-hub.user.js",
                "tests/.gitignore",
                "tests/support.py",
                "tests/test_delivery_gaps.py",
                "tests/test_event_log.py",
                "tests/test_protocol.py",
                "tests/test_reminders.py",
                "tests/test_storage.py",
            ]
        );
    }

    #[test]
    fn manifest_parsing_rejects_malformed_input() {
        let digest = "a".repeat(64);
        assert_eq!(
            Manifest::parse("nonsense"),
            Err(ManifestError::MalformedLine { line: 1 })
        );
        assert_eq!(
            Manifest::parse(&format!("{digest}  a\n{digest} b")),
            Err(ManifestError::MalformedLine { line: 2 })
        );
        assert_eq!(
            Manifest::parse("XYZ  a"),
            Err(ManifestError::InvalidDigest { line: 1 })
        );
        assert_eq!(
            Manifest::parse(&format!("{digest}  a\n{digest}  a")),
            Err(ManifestError::DuplicatePath {
                line: 2,
                path: "a".to_owned()
            })
        );
    }

    #[test]
    fn digests_match_sha256sum() {
        assert_eq!(
            digest_of("abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        let dir = TempDir::new().unwrap();
        fs::write(dir.path().join("f"), "abc").unwrap();
        assert_eq!(sha256_hex(&dir.path().join("f")).unwrap(), digest_of("abc"));
    }
}
