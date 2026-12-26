//! The file that holds the paired devices. It has the digests of their tokens and no token.

use std::path::{Path, PathBuf};

use board_core::private_directory::{PrivateDirectory, PrivateDirectoryError};
use board_core::time;
use board_session_host::secret::SecretDigest;
use jiff::Timestamp;
use jiff::civil::Date;
use serde::{Deserialize, Serialize};

pub(super) const FILE_NAME: &str = "paired-devices.json";
const FORMAT_VERSION: u64 = 1;

/// A device that is known by its token.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Device {
    pub token: SecretDigest,
    /// No two devices have the same.
    pub name: String,
    pub paired_on: Date,
    pub last_use: Option<Timestamp>,
}

#[derive(Debug, thiserror::Error)]
pub(crate) enum ListError {
    #[error(transparent)]
    Directory(#[from] PrivateDirectoryError),
    /// The parser's own message is not kept: it can quote what the file holds.
    #[error(
        "{} is not a list of paired devices this board can read (line {line}, column {column}); it \
         is left as it is",
        path.display()
    )]
    Unreadable {
        path: PathBuf,
        line: usize,
        column: usize,
    },
    #[error(
        "{} has format version {version} and this board reads version {FORMAT_VERSION}; it is left \
         as it is",
        path.display()
    )]
    OtherVersion { path: PathBuf, version: u64 },
    #[error("{} holds a time that cannot be read; it is left as it is", .0.display())]
    UnreadableTime(PathBuf),
    #[error("cannot write the list of paired devices: {0}")]
    Serialize(#[from] serde_json::Error),
}

#[derive(Deserialize)]
struct Version {
    version: u64,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct StoredFile {
    version: u64,
    devices: Vec<StoredDevice>,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct StoredDevice {
    token_sha256: SecretDigest,
    name: String,
    paired_on: String,
    last_use: Option<String>,
}

/// The devices in `directory`; none when it has no list yet. Blocks on the disk.
pub(super) fn read(directory: &PrivateDirectory) -> Result<Vec<Device>, ListError> {
    let path = directory.path().join(FILE_NAME);
    match directory.read(FILE_NAME)? {
        Some(content) => decode(&path, &content),
        None => Ok(Vec::new()),
    }
}

/// Puts `devices` in the place of the list in `directory`. Blocks on the disk, and takes one
/// caller at a time.
pub(super) fn write(directory: &PrivateDirectory, devices: &[Device]) -> Result<(), ListError> {
    let mut content = serde_json::to_vec_pretty(&StoredFile {
        version: FORMAT_VERSION,
        devices: devices.iter().map(StoredDevice::from).collect(),
    })?;
    content.push(b'\n');
    Ok(directory.write(FILE_NAME, &content)?)
}

fn decode(path: &Path, content: &[u8]) -> Result<Vec<Device>, ListError> {
    let unreadable = |error: serde_json::Error| ListError::Unreadable {
        path: path.to_owned(),
        line: error.line(),
        column: error.column(),
    };
    // The version is read by itself, as the rest of a file of another version has another form.
    let Version { version } = serde_json::from_slice(content).map_err(unreadable)?;
    if version != FORMAT_VERSION {
        return Err(ListError::OtherVersion {
            path: path.to_owned(),
            version,
        });
    }
    let file: StoredFile = serde_json::from_slice(content).map_err(unreadable)?;
    file.devices
        .into_iter()
        .map(StoredDevice::into_device)
        .collect::<Option<_>>()
        .ok_or_else(|| ListError::UnreadableTime(path.to_owned()))
}

impl From<&Device> for StoredDevice {
    fn from(device: &Device) -> Self {
        Self {
            token_sha256: device.token,
            name: device.name.clone(),
            paired_on: device.paired_on.to_string(),
            last_use: device.last_use.map(time::format_seconds),
        }
    }
}

impl StoredDevice {
    /// `None` when one of its times cannot be read.
    fn into_device(self) -> Option<Device> {
        Some(Device {
            token: self.token_sha256,
            name: self.name,
            paired_on: self.paired_on.parse().ok()?,
            last_use: match self.last_use {
                Some(text) => Some(time::parse(&text).ok()?),
                None => None,
            },
        })
    }
}

#[cfg(test)]
mod tests {
    use board_session_host::secret::DeviceToken;

    use super::*;

    #[test]
    fn the_paired_devices_are_read_as_they_were_written() {
        let parent = tempfile::tempdir().unwrap();
        let directory = PrivateDirectory::new(parent.path().join("private"));
        assert_eq!(read(&directory).unwrap(), []);
        let device = |text: &str, last_use: Option<&str>| Device {
            token: DeviceToken::shown(text).unwrap().digest(),
            name: text.replace("abd_", ""),
            paired_on: "2030-01-02".parse().unwrap(),
            last_use: last_use.map(|at| at.parse().unwrap()),
        };
        let devices = [
            device("abd_phone", None),
            device("abd_tablet", Some("2030-01-03T10:00:00Z")),
        ];

        write(&directory, &devices).unwrap();

        assert_eq!(read(&directory).unwrap(), devices);
    }

    #[test]
    fn a_list_of_paired_devices_that_is_not_understood_is_an_error() {
        let read = |content: &str| decode(Path::new("/private/list"), content.as_bytes());
        let with = |device: &str| format!(r#"{{"version":1,"devices":[{device}]}}"#);

        for content in [
            String::new(),
            "[]".to_owned(),
            r#"{"devices":[]}"#.to_owned(),
            r#"{"version":1}"#.to_owned(),
            r#"{"version":1,"devices":[],"more":1}"#.to_owned(),
            with(r#"{"tokenSha256":"AAAA","name":"Phone","pairedOn":"2030-01-02","lastUse":null}"#),
        ] {
            assert!(
                matches!(read(&content), Err(ListError::Unreadable { .. })),
                "{content}"
            );
        }
        assert!(matches!(
            read(r#"{"version":2,"machines":{}}"#),
            Err(ListError::OtherVersion { version: 2, .. })
        ));
        let digest = "A".repeat(43);
        let paired = |day: &str| {
            with(&format!(
                r#"{{"tokenSha256":"{digest}","name":"Phone","pairedOn":"{day}","lastUse":null}}"#
            ))
        };
        assert_eq!(read(&paired("2030-01-02")).unwrap().len(), 1);
        assert!(matches!(
            read(&paired("once")),
            Err(ListError::UnreadableTime(_))
        ));
    }
}
