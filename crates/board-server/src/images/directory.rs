//! The images directory: `<state directory>/images/<session host's name>/<image>`.
//!
//! The directories are opened without following links and everything in them is reached relative
//! to the opened directory, so a link put in their place never leads a write or a removal
//! elsewhere.

use std::fs::File;
use std::io::{self, Write};
use std::os::fd::{AsFd, OwnedFd};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use board_core::state_directory::IMAGES;
use board_session_host::socket_dir::SessionName;
use jiff::civil::DateTime;
use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp};
use rustix::fs::{AtFlags, CWD, Dir, FileType, Mode, OFlags};
use rustix::io::Errno;

use super::ImageError;
use super::image::{Image, ImageType};

/// How the time an image was taken stands in its file name, in UTC.
const STAMP_FORMAT: &str = "%Y%m%dT%H%M%SZ";
const NAME_ATTEMPTS: usize = 5;

/// How much the images directory holds at most.
#[derive(Debug, Clone, Copy)]
struct Limits {
    images_per_session_host: usize,
    total_bytes: u64,
    age: SignedDuration,
}

const LIMITS: Limits = Limits {
    images_per_session_host: 20,
    total_bytes: 200 * 1024 * 1024,
    age: SignedDuration::from_hours(24),
};

/// The images directory of a state directory. Its operations block on the filesystem.
#[derive(Debug)]
pub(crate) struct ImagesDirectory {
    state_dir: PathBuf,
    limits: Limits,
    /// Held while the directory is read and changed, so that the limits hold for every image.
    lock: Mutex<()>,
}

impl ImagesDirectory {
    pub(crate) fn new(state_dir: impl Into<PathBuf>) -> Self {
        Self::with_limits(state_dir, LIMITS)
    }

    fn with_limits(state_dir: impl Into<PathBuf>, limits: Limits) -> Self {
        Self {
            state_dir: state_dir.into(),
            limits,
            lock: Mutex::new(()),
        }
    }

    /// Stores `image` for the session host `host`, after removing what the limits leave no room
    /// for, and returns the absolute path of its file.
    ///
    /// `live` names the session hosts that have a control socket, `None` when they could not be
    /// listed. `host` counts as one of them.
    pub(crate) fn take(
        &self,
        host: &SessionName,
        image: &Image,
        live: Option<&[SessionName]>,
        now: Timestamp,
    ) -> Result<PathBuf, ImageError> {
        let _held = self.lock.lock().unwrap_or_else(PoisonError::into_inner);
        let path = std::path::absolute(&self.state_dir)?
            .join(IMAGES)
            .join(host.as_str());
        if !can_be_pasted(&path) {
            return Err(ImageError::PathCharacter);
        }
        let images = open_or_create(self.open_state_dir().map_err(io::Error::from)?, IMAGES)?;
        let directory = open_or_create(&images, host.as_str())?;
        let incoming = Incoming {
            host,
            bytes: image.data().len() as u64,
        };
        if !self.enforce_limits(&images, Some(&incoming), live, now)? {
            return Err(io::Error::new(
                io::ErrorKind::StorageFull,
                "no room can be made in the images directory",
            )
            .into());
        }
        let name = write_image(&directory, image, now, || {
            getrandom::u32().map_err(io::Error::from)
        })?;
        Ok(path.join(name))
    }

    /// Removes what is over the limits, and what belongs to session hosts that are gone. `live` is
    /// as for [`Self::take`].
    pub(crate) fn sweep(
        &self,
        live: Option<&[SessionName]>,
        now: Timestamp,
    ) -> Result<(), ImageError> {
        let _held = self.lock.lock().unwrap_or_else(PoisonError::into_inner);
        let images = match self
            .open_state_dir()
            .and_then(|dir| open_directory(dir, IMAGES))
        {
            Ok(images) => images,
            Err(Errno::NOENT) => return Ok(()),
            Err(error) => return Err(directory_error(error)),
        };
        self.enforce_limits(&images, None, live, now)?;
        Ok(())
    }

    fn open_state_dir(&self) -> Result<OwnedFd, Errno> {
        rustix::fs::openat(
            CWD,
            &self.state_dir,
            OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC,
            Mode::empty(),
        )
    }

    /// Removes files until the limits hold, the oldest first, and answers whether they hold with
    /// the incoming image.
    fn enforce_limits(
        &self,
        images: &OwnedFd,
        incoming: Option<&Incoming<'_>>,
        live: Option<&[SessionName]>,
        now: Timestamp,
    ) -> io::Result<bool> {
        let is_incoming = |host: &SessionName| incoming.is_some_and(|image| image.host == host);
        let is_gone = |host: &SessionName| {
            !is_incoming(host) && live.is_some_and(|live| !live.contains(host))
        };

        let hosts = host_directories(images)?;
        let mut files = Vec::new();
        for host in &hosts {
            match host.files() {
                Ok(found) => files.extend(found),
                Err(error) if is_incoming(&host.name) => return Err(error),
                Err(error) => tracing::warn!("cannot list the images of {}: {error}", host.name),
            }
        }
        files.sort_by_key(|file| (file.at, file.modified));

        files.retain(|file| {
            let unwanted =
                is_gone(&file.host.name) || now.duration_since(file.at) >= self.limits.age;
            !(unwanted && file.remove())
        });

        let mut has_room = true;
        for host in &hosts {
            let is_incoming = is_incoming(&host.name);
            let allowed = self.limits.images_per_session_host - usize::from(is_incoming);
            let counts = |file: &StoredFile<'_>| file.is_image && file.host.name == host.name;
            let count = files.iter().filter(|file| counts(file)).count();
            let mut excess = count.saturating_sub(allowed);
            files.retain(|file| {
                let removed = excess > 0 && counts(file) && file.remove();
                excess -= usize::from(removed);
                !removed
            });
            has_room &= excess == 0 || !is_incoming;
        }

        let stored: u64 = files.iter().map(|file| file.bytes).sum();
        let mut excess = (stored + incoming.map_or(0, |image| image.bytes))
            .saturating_sub(self.limits.total_bytes);
        for file in &files {
            if excess == 0 {
                break;
            }
            if file.remove() {
                excess = excess.saturating_sub(file.bytes);
            }
        }
        has_room &= excess == 0;

        for host in hosts.iter().filter(|host| is_gone(&host.name)) {
            remove_if_empty(images, &host.name);
        }
        Ok(has_room)
    }
}

/// An image about to be written.
struct Incoming<'a> {
    host: &'a SessionName,
    bytes: u64,
}

/// The directory of one session host in the images directory.
struct HostDirectory {
    name: SessionName,
    directory: OwnedFd,
}

impl HostDirectory {
    /// The files in the directory that the board wrote. Anything else is left alone.
    fn files(&self) -> io::Result<Vec<StoredFile<'_>>> {
        let mut files = Vec::new();
        for name in entry_names(&self.directory)? {
            let Some(written) = WrittenName::parse(&name) else {
                continue;
            };
            match StoredFile::read(self, name, written) {
                Ok(file) => files.extend(file),
                Err(error) => {
                    tracing::warn!("cannot look at an image of {}: {error}", self.name);
                }
            }
        }
        Ok(files)
    }
}

/// A file the board wrote: an image, or what an interrupted write left of one.
struct StoredFile<'a> {
    host: &'a HostDirectory,
    name: String,
    is_image: bool,
    /// When the image was taken, or the unfinished file last written.
    at: Timestamp,
    /// Orders images taken within one second.
    modified: Timestamp,
    bytes: u64,
}

impl<'a> StoredFile<'a> {
    /// The file `name` of `host`, or `None` when it is no regular file.
    fn read(
        host: &'a HostDirectory,
        name: String,
        written: WrittenName,
    ) -> io::Result<Option<Self>> {
        let stat = match rustix::fs::statat(&host.directory, &name, AtFlags::SYMLINK_NOFOLLOW) {
            Ok(stat) => stat,
            Err(Errno::NOENT) => return Ok(None),
            Err(error) => return Err(error.into()),
        };
        if FileType::from_raw_mode(stat.st_mode) != FileType::RegularFile {
            return Ok(None);
        }
        let modified = Timestamp::new(
            stat.st_mtime,
            i32::try_from(stat.st_mtime_nsec).unwrap_or_default(),
        )
        .map_err(io::Error::other)?;
        Ok(Some(Self {
            host,
            name,
            is_image: matches!(written, WrittenName::Image { .. }),
            at: match written {
                WrittenName::Image { taken } => taken,
                WrittenName::Unfinished => modified,
            },
            modified,
            bytes: u64::try_from(stat.st_size).unwrap_or_default(),
        }))
    }

    /// Removes the file and answers whether it is gone. A failure is logged.
    fn remove(&self) -> bool {
        match rustix::fs::unlinkat(&self.host.directory, &self.name, AtFlags::empty()) {
            Ok(()) | Err(Errno::NOENT) => true,
            Err(error) => {
                tracing::warn!(
                    "cannot remove the image {} of {}: {error}",
                    self.name,
                    self.host.name
                );
                false
            }
        }
    }
}

/// What the name of a file says when the board gave it that name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum WrittenName {
    /// `<stamp>-<8 lowercase hex digits>.<extension>`
    Image { taken: Timestamp },
    /// `.<name of an image>.part`
    Unfinished,
}

impl WrittenName {
    fn parse(name: &str) -> Option<Self> {
        match name.strip_prefix('.') {
            Some(hidden) => {
                taken_at(hidden.strip_suffix(".part")?)?;
                Some(Self::Unfinished)
            }
            None => taken_at(name).map(|taken| Self::Image { taken }),
        }
    }
}

fn image_name(now: Timestamp, digits: u32, image_type: ImageType) -> String {
    let stamp = now.strftime(STAMP_FORMAT);
    format!("{stamp}-{digits:08x}.{}", image_type.extension())
}

fn unfinished_name(image_name: &str) -> String {
    format!(".{image_name}.part")
}

/// The time in the name of an image, or `None` for a name [`image_name`] does not give.
fn taken_at(name: &str) -> Option<Timestamp> {
    let (stamp, rest) = name.split_once('-')?;
    let (digits, extension) = rest.split_once('.')?;
    let taken = DateTime::strptime(STAMP_FORMAT, stamp)
        .and_then(|taken| TimeZone::UTC.to_timestamp(taken))
        .ok()?;
    let digits = u32::from_str_radix(digits, 16).ok()?;
    let image_type = ImageType::ALL
        .into_iter()
        .find(|image_type| image_type.extension() == extension)?;
    // The parsers take more spellings than the one that is written.
    (image_name(taken, digits, image_type) == name).then_some(taken)
}

/// Whether a session takes `path` as it is when it is pasted: Claude Code reads quotes and
/// backslashes in a pasted path as shell quoting.
fn can_be_pasted(path: &Path) -> bool {
    path.to_str().is_some_and(|path| {
        !path
            .chars()
            .any(|character| matches!(character, '\'' | '"' | '\\') || character.is_control())
    })
}

/// Opens the directory `name` in `parent`, not following a link, and makes it private to the user.
fn open_directory(parent: impl AsFd, name: &str) -> Result<OwnedFd, Errno> {
    let directory = rustix::fs::openat(
        parent,
        name,
        OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::empty(),
    )?;
    rustix::fs::fchmod(&directory, Mode::RWXU)?;
    Ok(directory)
}

fn open_or_create(parent: impl AsFd, name: &str) -> Result<OwnedFd, ImageError> {
    match rustix::fs::mkdirat(&parent, name, Mode::RWXU) {
        Ok(()) | Err(Errno::EXIST) => {}
        Err(error) => return Err(io::Error::from(error).into()),
    }
    open_directory(parent, name).map_err(directory_error)
}

/// What a failure of [`open_directory`] means. A link is reported as either of the two.
fn directory_error(error: Errno) -> ImageError {
    match error {
        Errno::NOTDIR | Errno::LOOP => ImageError::NotOwnDirectory,
        error => ImageError::Io(error.into()),
    }
}

/// The names in `directory` that are text, `.` and `..` included.
fn entry_names(directory: &OwnedFd) -> io::Result<Vec<String>> {
    let mut names = Vec::new();
    for entry in Dir::read_from(directory)? {
        names.extend(entry?.file_name().to_str().ok().map(str::to_owned));
    }
    Ok(names)
}

/// The directories of session hosts in the images directory. One that cannot be opened is logged
/// and left out.
fn host_directories(images: &OwnedFd) -> io::Result<Vec<HostDirectory>> {
    let mut hosts = Vec::new();
    for name in entry_names(images)? {
        let Ok(name) = name.parse::<SessionName>() else {
            continue;
        };
        match open_directory(images, name.as_str()) {
            Ok(directory) => hosts.push(HostDirectory { name, directory }),
            // Not the board's: a file or a link.
            Err(Errno::NOTDIR | Errno::LOOP) => {}
            Err(error) => tracing::warn!("cannot open the images of {name}: {error}"),
        }
    }
    Ok(hosts)
}

fn remove_if_empty(images: &OwnedFd, host: &SessionName) {
    match rustix::fs::unlinkat(images, host.as_str(), AtFlags::REMOVEDIR) {
        Ok(()) | Err(Errno::NOTEMPTY | Errno::EXIST | Errno::NOENT) => {}
        Err(error) => tracing::warn!("cannot remove the images directory of {host}: {error}"),
    }
}

/// Writes `image` into `directory` under a name that is not taken, made with `random_digits`, and
/// returns that name. The file has the name only once it is whole.
fn write_image(
    directory: &OwnedFd,
    image: &Image,
    now: Timestamp,
    mut random_digits: impl FnMut() -> io::Result<u32>,
) -> io::Result<String> {
    for _ in 0..NAME_ATTEMPTS {
        let name = image_name(now, random_digits()?, image.image_type());
        match rustix::fs::statat(directory, &name, AtFlags::SYMLINK_NOFOLLOW) {
            Err(Errno::NOENT) => {}
            Ok(_) => continue,
            Err(error) => return Err(error.into()),
        }
        let unfinished = unfinished_name(&name);
        let file = match rustix::fs::openat(
            directory,
            &unfinished,
            OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::NOFOLLOW | OFlags::CLOEXEC,
            Mode::RUSR | Mode::WUSR,
        ) {
            Ok(file) => File::from(file),
            Err(Errno::EXIST) => continue,
            Err(error) => return Err(error.into()),
        };
        let written = finish(directory, file, image.data(), &unfinished, &name);
        if written.is_err()
            && let Err(error) = rustix::fs::unlinkat(directory, &unfinished, AtFlags::empty())
        {
            tracing::warn!("cannot remove the unfinished image {unfinished}: {error}");
        }
        return written.map(|()| name);
    }
    Err(io::Error::new(
        io::ErrorKind::AlreadyExists,
        "no free name for an image was found",
    ))
}

fn finish(
    directory: &OwnedFd,
    mut file: File,
    data: &[u8],
    unfinished: &str,
    name: &str,
) -> io::Result<()> {
    file.write_all(data)?;
    rustix::fs::renameat(directory, unfinished, directory, name)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::fs::{self, Permissions};
    use std::os::unix::ffi::OsStrExt;
    use std::os::unix::fs::{PermissionsExt, symlink};
    use std::time::{Duration, UNIX_EPOCH};

    use base64::Engine;
    use base64::engine::general_purpose::STANDARD;

    use super::*;

    const NOW: &str = "2026-03-04T05:06:07Z";
    const PNG: &[u8] = b"\x89PNG\r\n\x1a\n0123456789ab";
    /// Two images fit for each session host, and five of [`PNG`]'s size in all.
    const SMALL: Limits = Limits {
        images_per_session_host: 2,
        total_bytes: 100,
        age: SignedDuration::from_hours(24),
    };

    struct Fixture {
        state: tempfile::TempDir,
        directory: ImagesDirectory,
    }

    fn fixture(limits: Limits) -> Fixture {
        let state = tempfile::tempdir().unwrap();
        let directory = ImagesDirectory::with_limits(state.path(), limits);
        Fixture { state, directory }
    }

    impl Fixture {
        fn images(&self) -> PathBuf {
            self.state.path().join("images")
        }

        /// Puts a file of [`PNG`]'s size among the images of `host`.
        fn put(&self, host: &str, name: &str) -> PathBuf {
            let directory = self.images().join(host);
            fs::create_dir_all(&directory).unwrap();
            let file = directory.join(name);
            fs::write(&file, PNG).unwrap();
            file
        }

        fn put_unfinished(&self, host: &str, name: &str, written: Timestamp) -> PathBuf {
            let file = self.put(host, &format!(".{name}.part"));
            set_written(&file, written);
            file
        }

        fn take(&self, host: &str) -> Result<PathBuf, ImageError> {
            self.directory.take(&name(host), &png(), None, now())
        }

        fn sweep(&self, live: Option<&[SessionName]>) {
            self.directory.sweep(live, now()).unwrap();
        }

        /// The names of the files of `host`, sorted.
        fn names(&self, host: &str) -> Vec<String> {
            let mut names: Vec<_> = fs::read_dir(self.images().join(host))
                .unwrap()
                .map(|entry| entry.unwrap().file_name().into_string().unwrap())
                .collect();
            names.sort();
            names
        }
    }

    fn now() -> Timestamp {
        NOW.parse().unwrap()
    }

    fn ago(age: SignedDuration) -> Timestamp {
        now().checked_sub(age).unwrap()
    }

    fn name(text: &str) -> SessionName {
        text.parse().unwrap()
    }

    fn image(data: &[u8]) -> Image {
        Image::from_base64(&STANDARD.encode(data)).unwrap()
    }

    fn png() -> Image {
        image(PNG)
    }

    fn set_written(file: &Path, written: Timestamp) {
        let since_epoch = Duration::from_secs(written.as_second().try_into().unwrap());
        let file = File::options().write(true).open(file).unwrap();
        file.set_modified(UNIX_EPOCH + since_epoch).unwrap();
    }

    fn mode_of(path: &Path) -> u32 {
        fs::metadata(path).unwrap().permissions().mode() & 0o777
    }

    #[test]
    fn an_image_is_stored_under_its_session_host_with_the_time_and_its_type_in_the_name() {
        let fixture = fixture(LIMITS);
        let cases: [(&[u8], &str); 4] = [
            (PNG, "png"),
            (b"\xff\xd8\xff\xe0", "jpg"),
            (b"GIF89a", "gif"),
            (b"RIFF\0\0\0\0WEBP", "webp"),
        ];
        for (data, extension) in cases {
            let path = fixture
                .directory
                .take(&name("work"), &image(data), None, now())
                .unwrap();

            assert_eq!(path.parent(), Some(&*fixture.images().join("work")));
            let file_name = path.file_name().unwrap().to_str().unwrap();
            let digits = file_name
                .strip_prefix("20260304T050607Z-")
                .and_then(|rest| rest.strip_suffix(&format!(".{extension}")))
                .unwrap();
            assert_eq!(digits.len(), 8, "{file_name}");
            assert_eq!(fs::read(&path).unwrap(), data);
        }
        assert_eq!(fixture.names("work").len(), 4);
    }

    #[test]
    fn the_directories_and_the_file_are_private_to_the_user() {
        let fixture = fixture(LIMITS);
        fs::create_dir(fixture.images()).unwrap();
        fs::set_permissions(fixture.images(), Permissions::from_mode(0o755)).unwrap();

        let path = fixture.take("work").unwrap();

        assert_eq!(mode_of(&fixture.images()), 0o700);
        assert_eq!(mode_of(path.parent().unwrap()), 0o700);
        assert_eq!(mode_of(&path), 0o600);
    }

    #[test]
    fn the_twenty_first_image_of_a_session_host_removes_its_oldest() {
        let fixture = fixture(LIMITS);
        let stored: Vec<_> = (10..30)
            .map(|second| fixture.put("work", &format!("20260304T0500{second}Z-00000000.png")))
            .collect();
        let other = fixture.put("other", "20260304T040000Z-00000000.png");

        let path = fixture.take("work").unwrap();

        assert!(!stored[0].exists());
        assert!(stored[1..].iter().all(|file| file.exists()));
        assert!(path.exists() && other.exists());
        assert_eq!(fixture.names("work").len(), 20);
    }

    #[test]
    fn of_images_taken_within_one_second_the_first_written_is_the_oldest() {
        let fixture = fixture(SMALL);
        let later = fixture.put("work", "20260304T050000Z-00000000.png");
        let earlier = fixture.put("work", "20260304T050000Z-ffffffff.png");
        for (file, age) in [(&later, 1), (&earlier, 2)] {
            set_written(file, ago(SignedDuration::from_secs(age)));
        }

        fixture.take("work").unwrap();

        assert!(later.exists() && !earlier.exists());
    }

    #[test]
    fn an_image_over_the_total_removes_the_oldest_of_any_session_host() {
        let fixture = fixture(SMALL);
        let oldest = fixture.put("a", "20260304T010000Z-00000000.png");
        let kept = [
            fixture.put("b", "20260304T020000Z-00000000.png"),
            fixture.put("a", "20260304T030000Z-00000000.png"),
            fixture.put("b", "20260304T040000Z-00000000.png"),
            fixture.put("c", "20260304T050000Z-00000000.png"),
        ];

        let path = fixture.take("work").unwrap();

        assert!(!oldest.exists());
        assert!(kept.iter().all(|file| file.exists()));
        assert!(path.exists());
    }

    #[test]
    fn an_image_that_no_removal_makes_room_for_is_not_written() {
        let fixture = fixture(Limits {
            total_bytes: PNG.len() as u64 - 1,
            ..SMALL
        });

        let refused = fixture.take("work");

        assert!(matches!(refused, Err(ImageError::Io(_))), "{refused:?}");
        assert_eq!(fixture.names("work"), Vec::<String>::new());
    }

    #[test]
    fn a_sweep_brings_the_directory_within_the_limits() {
        let fixture = fixture(SMALL);
        let over_the_count = fixture.put("a", "20260304T040000Z-00000000.png");
        let over_the_total = fixture.put("b", "20260304T010000Z-00000000.png");
        let kept = [
            fixture.put("a", "20260304T040001Z-00000000.png"),
            fixture.put("a", "20260304T040002Z-00000000.png"),
            fixture.put("b", "20260304T020000Z-00000000.png"),
            fixture.put("c", "20260304T020000Z-00000000.png"),
            fixture.put("c", "20260304T030000Z-00000000.png"),
        ];

        fixture.sweep(None);

        assert!(!over_the_count.exists() && !over_the_total.exists());
        assert!(kept.iter().all(|file| file.exists()));
    }

    #[test]
    fn an_image_goes_after_twenty_four_hours() {
        let fixture = fixture(LIMITS);
        let expired = fixture.put("work", "20260303T050607Z-00000000.png");
        let kept = fixture.put("work", "20260303T050608Z-00000000.png");

        fixture.sweep(None);

        assert!(!expired.exists() && kept.exists());
    }

    #[test]
    fn the_images_of_a_gone_session_host_go_with_its_directory() {
        let fixture = fixture(LIMITS);
        fixture.put("gone", "20260304T050000Z-00000000.png");
        fixture.put_unfinished("gone", "20260304T050000Z-00000001.png", now());
        let live = fixture.put("live", "20260304T050000Z-00000000.png");

        fixture.sweep(Some(&[name("live")]));

        assert!(!fixture.images().join("gone").exists());
        assert!(live.exists());
    }

    #[test]
    fn a_foreign_file_stays_and_keeps_the_directory_of_a_gone_session_host() {
        let fixture = fixture(LIMITS);
        let stored = fixture.put("gone", "20260304T050000Z-00000000.png");
        let foreign = [
            "notes.txt",
            "20260304T050000Z-00000000.PNG",
            "20260304T050000Z-0000000A.png",
            "20260304T050000Z-0000000.png",
            "20260304T050000Z-+0000000.png",
            "20260304T050000Z-00000000.png.bak",
            "20261304T050000Z-00000000.png",
            "2026-03-04T05:00:00Z-00000000.png",
            ".20260304T050000Z-00000000.png",
            "20260304T050000Z-00000000.png.part",
        ]
        .map(|name| fixture.put("gone", name));

        fixture.sweep(Some(&[]));

        assert!(!stored.exists());
        for file in foreign {
            assert!(file.exists(), "{}", file.display());
        }
    }

    #[test]
    fn a_directory_that_no_session_host_can_name_is_not_entered() {
        let fixture = fixture(LIMITS);
        let file = fixture.put(".hidden", "20200101T000000Z-00000000.png");

        fixture.sweep(Some(&[]));

        assert!(file.exists());
    }

    #[test]
    fn no_session_host_counts_as_gone_when_they_could_not_be_listed() {
        let fixture = fixture(LIMITS);
        let kept = fixture.put("work", "20260304T050000Z-00000000.png");
        fixture.put("old", "20200101T000000Z-00000000.png");

        fixture.sweep(None);

        assert!(kept.exists());
        assert_eq!(fixture.names("old"), Vec::<String>::new());
    }

    #[test]
    fn the_session_host_an_image_is_taken_for_counts_as_live() {
        let fixture = fixture(LIMITS);
        let earlier = fixture.put("work", "20260304T050000Z-00000000.png");
        fixture.put("gone", "20260304T050000Z-00000000.png");

        let path = fixture
            .directory
            .take(&name("work"), &png(), Some(&[]), now())
            .unwrap();

        assert!(earlier.exists() && path.exists());
        assert!(!fixture.images().join("gone").exists());
    }

    #[test]
    fn an_unfinished_file_goes_by_the_time_it_was_last_written() {
        let fixture = fixture(LIMITS);
        let expired = fixture.put_unfinished(
            "work",
            "20260304T050000Z-00000000.png",
            ago(SignedDuration::from_hours(24)),
        );
        let kept = fixture.put_unfinished(
            "work",
            "20200101T000000Z-00000000.png",
            ago(SignedDuration::from_hours(23)),
        );

        fixture.sweep(None);

        assert!(!expired.exists() && kept.exists());
    }

    #[test]
    fn an_unfinished_file_counts_in_the_total_but_not_as_an_image() {
        let fixture = fixture(SMALL);
        let unfinished = fixture.put_unfinished(
            "work",
            "20260304T010000Z-00000000.png",
            ago(SignedDuration::from_hours(4)),
        );
        let image = fixture.put("work", "20260304T020000Z-00000000.png");

        fixture.take("work").unwrap();
        assert!(unfinished.exists() && image.exists());

        fixture.put("a", "20260304T050000Z-00000000.png");
        fixture.put("a", "20260304T050001Z-00000000.png");
        fixture.take("b").unwrap();
        assert!(!unfinished.exists() && image.exists());
    }

    #[test]
    fn a_link_or_a_file_in_place_of_the_images_directory_is_refused() {
        let fixture = fixture(LIMITS);
        let elsewhere = tempfile::tempdir().unwrap();
        fs::set_permissions(elsewhere.path(), Permissions::from_mode(0o755)).unwrap();
        fs::create_dir(elsewhere.path().join("gone")).unwrap();
        let outside = elsewhere.path().join("gone/20200101T000000Z-00000000.png");
        fs::write(&outside, PNG).unwrap();
        symlink(elsewhere.path(), fixture.images()).unwrap();

        let taken = fixture.take("work");
        let swept = fixture.directory.sweep(Some(&[]), now());

        assert!(matches!(taken, Err(ImageError::NotOwnDirectory)));
        assert!(matches!(swept, Err(ImageError::NotOwnDirectory)));
        assert!(outside.exists());
        assert!(!elsewhere.path().join("work").exists());
        assert_eq!(mode_of(elsewhere.path()), 0o755);

        fs::remove_file(fixture.images()).unwrap();
        fs::write(fixture.images(), "").unwrap();
        assert!(matches!(
            fixture.take("work"),
            Err(ImageError::NotOwnDirectory)
        ));
    }

    #[test]
    fn a_link_in_place_of_a_session_hosts_directory_is_refused() {
        let fixture = fixture(LIMITS);
        let elsewhere = tempfile::tempdir().unwrap();
        let outside = elsewhere.path().join("20200101T000000Z-00000000.png");
        fs::write(&outside, PNG).unwrap();
        fs::create_dir(fixture.images()).unwrap();
        let link = fixture.images().join("work");
        symlink(elsewhere.path(), &link).unwrap();

        let taken = fixture.take("work");
        fixture.sweep(Some(&[]));

        assert!(matches!(taken, Err(ImageError::NotOwnDirectory)));
        assert!(link.is_symlink());
        assert_eq!(fs::read_dir(elsewhere.path()).unwrap().count(), 1);
        assert!(outside.exists());
    }

    #[test]
    fn a_link_among_the_images_is_neither_followed_nor_removed() {
        let fixture = fixture(LIMITS);
        let outside = fixture.state.path().join("outside.png");
        fs::write(&outside, PNG).unwrap();
        fs::create_dir_all(fixture.images().join("gone")).unwrap();
        let link = fixture.images().join("gone/20200101T000000Z-00000000.png");
        symlink(&outside, &link).unwrap();

        fixture.sweep(Some(&[]));

        assert!(link.is_symlink() && outside.exists());
    }

    #[test]
    fn a_state_directory_with_a_character_a_session_cannot_take_is_refused() {
        let parent = tempfile::tempdir().unwrap();
        let names: [&[u8]; 6] = [b"it's", b"a\"b", b"a\\b", b"a\nb", b"a\x1bb", b"a\xffb"];
        for name_bytes in names {
            let state = parent.path().join(std::ffi::OsStr::from_bytes(name_bytes));
            fs::create_dir(&state).unwrap();

            let taken = ImagesDirectory::new(&state).take(&name("work"), &png(), None, now());

            assert!(
                matches!(taken, Err(ImageError::PathCharacter)),
                "{name_bytes:?}"
            );
            assert!(!state.join("images").exists());
        }

        let state = parent.path().join("zażółć 1 $x");
        fs::create_dir(&state).unwrap();
        let taken = ImagesDirectory::new(&state).take(&name("work"), &png(), None, now());
        assert!(taken.unwrap().exists());
    }

    #[test]
    fn a_sweep_does_not_make_the_images_directory() {
        let fixture = fixture(LIMITS);

        fixture.sweep(Some(&[]));

        assert!(!fixture.images().exists());
    }

    #[test]
    fn a_name_that_is_taken_is_given_to_no_second_image() {
        let host = tempfile::tempdir().unwrap();
        let directory = OwnedFd::from(File::open(host.path()).unwrap());
        fs::write(host.path().join("20260304T050607Z-00000001.png"), "image").unwrap();
        let unfinished = host.path().join(".20260304T050607Z-00000002.png.part");
        fs::write(&unfinished, "unfinished").unwrap();

        let mut digits = 0;
        let written = write_image(&directory, &png(), now(), || {
            digits += 1;
            Ok(digits)
        });
        let exhausted = write_image(&directory, &png(), now(), || Ok(1));

        assert_eq!(written.unwrap(), "20260304T050607Z-00000003.png");
        assert_eq!(exhausted.unwrap_err().kind(), io::ErrorKind::AlreadyExists);
        assert_eq!(
            fs::read(host.path().join("20260304T050607Z-00000001.png")).unwrap(),
            b"image"
        );
        assert_eq!(fs::read(&unfinished).unwrap(), b"unfinished");
    }

    #[test]
    fn images_taken_at_once_stay_within_the_limits() {
        let fixture = fixture(SMALL);
        std::thread::scope(|scope| {
            for host in ["a", "b", "a", "b"] {
                let fixture = &fixture;
                scope.spawn(move || {
                    for _ in 0..50 {
                        fixture.take(host).unwrap();
                        assert!(fixture.names(host).len() <= 3);
                    }
                });
            }
        });
        assert_eq!(fixture.names("a").len(), 2);
        assert_eq!(fixture.names("b").len(), 2);
    }
}
