//! The switch for reports of each device it was set on. It has a file of its own beside the list of
//! subscriptions, whose format stays one that every version of the board reads.

use std::collections::BTreeMap;

use board_core::private_directory::PrivateDirectory;
use serde::{Deserialize, Serialize};

use super::subscriptions::{SubscriptionId, SubscriptionStoreError, parse_stored};

const FILE_NAME: &str = "report-notifications.json";
const FORMAT_VERSION: u64 = 1;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct ReportSwitches(BTreeMap<SubscriptionId, bool>);

impl ReportSwitches {
    /// The switches stored in `directory`, none when it holds no file of them.
    pub fn read(directory: &PrivateDirectory) -> Result<Self, SubscriptionStoreError> {
        let Some(content) = directory.read(FILE_NAME)? else {
            return Ok(Self::default());
        };
        let path = directory.path().join(FILE_NAME);
        let file: StoredFile = parse_stored(&path, "report switches", &content)?;
        let refused = |reason: &'static str| SubscriptionStoreError::Refused {
            path: path.clone(),
            reason,
        };
        if file.version != FORMAT_VERSION {
            return Err(refused("a format version this board does not read"));
        }
        let mut switches = BTreeMap::new();
        for StoredSwitch { id, reports } in file.switches {
            let id = SubscriptionId::parse(id).ok_or_else(|| refused("an id that is none"))?;
            if switches.insert(id, reports).is_some() {
                return Err(refused("two switches of one device"));
            }
        }
        Ok(Self(switches))
    }

    pub fn write(&self, directory: &PrivateDirectory) -> Result<(), SubscriptionStoreError> {
        let switches = self
            .0
            .iter()
            .map(|(id, reports)| StoredSwitch {
                id: id.as_str().to_owned(),
                reports: *reports,
            })
            .collect();
        let content = serde_json::to_vec_pretty(&StoredFile {
            version: FORMAT_VERSION,
            switches,
        })?;
        directory.write(FILE_NAME, &content)?;
        Ok(())
    }

    /// What the switch of the device was set to; `None` when it never was.
    pub fn get(&self, id: &SubscriptionId) -> Option<bool> {
        self.0.get(id).copied()
    }

    /// Sets the switch of the device, or with `None` makes it one that was never set.
    pub fn set(&mut self, id: &SubscriptionId, reports: Option<bool>) {
        match reports {
            Some(reports) => self.0.insert(id.clone(), reports),
            None => self.0.remove(id),
        };
    }

    /// Drops the switch of every device that `is_held` does not name.
    pub fn retain(&mut self, is_held: impl Fn(&SubscriptionId) -> bool) {
        self.0.retain(|id, _| is_held(id));
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct StoredFile {
    version: u64,
    switches: Vec<StoredSwitch>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct StoredSwitch {
    id: String,
    reports: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_damaged_file_is_reported_without_its_content_and_left_as_it_is() {
        const ID: &str = "AAAAAAAAAAAAAAAAAAAAAA";
        let twice = format!(
            r#"{{"version":1,"switches":[{{"id":"{ID}","reports":true}},{{"id":"{ID}","reports":false}}]}}"#
        );
        let damaged = [
            "half a fi",
            r#"{"version":1,"switches":"secret-token"}"#,
            r#"{"version":1,"switches":[],"secret-token":1}"#,
            r#"{"version":2,"switches":[]}"#,
            r#"{"version":1,"switches":[{"id":"secret-token","reports":true}]}"#,
            r#"{"version":1,"switches":[{"id":"AAAAAAAAAAAAAAAAAAAAAA","reports":"secret-token"}]}"#,
            twice.as_str(),
        ];
        for content in damaged {
            let root = tempfile::tempdir().expect("temporary directory");
            let directory = PrivateDirectory::new(root.path().join("private"));
            directory
                .write(FILE_NAME, content.as_bytes())
                .expect("written");

            let error = ReportSwitches::read(&directory).expect_err("refused");

            let shown = format!("{error} {error:?}");
            assert!(shown.contains(FILE_NAME), "{shown}");
            for secret in ["secret-token", ID] {
                assert!(!shown.contains(secret), "{shown}");
            }
            assert_eq!(
                directory.read(FILE_NAME).expect("read"),
                Some(content.as_bytes().to_vec())
            );
        }
    }
}
