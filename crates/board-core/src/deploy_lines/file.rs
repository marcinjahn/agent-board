//! The form of the lines' file.

use serde::{Deserialize, Serialize};

use super::DeployLines;
use crate::pull_request::PullRequest;
use crate::workflow_run::WorkflowRun;

const FORMAT_VERSION: u64 = 1;

/// Content that holds no lines this board can read.
#[derive(Debug, thiserror::Error)]
pub enum FileError {
    /// The parser's own message is not kept: it can quote what the file holds.
    #[error("it holds no deploy lines this board can read (line {line}, column {column})")]
    Unreadable { line: usize, column: usize },
    #[error("it has format version {0} and this board reads version {FORMAT_VERSION}")]
    OtherVersion(u64),
    #[error("it holds an address that is none of a pull request or a workflow run")]
    Unsound,
}

#[derive(Deserialize)]
struct Version {
    version: u64,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct StoredFile<L> {
    version: u64,
    lines: L,
}

impl DeployLines {
    /// The content of the lines' file.
    ///
    /// # Errors
    ///
    /// Returns the serializer's error.
    pub fn encode(&self) -> Result<Vec<u8>, serde_json::Error> {
        let mut content = serde_json::to_vec_pretty(&StoredFile {
            version: FORMAT_VERSION,
            lines: self,
        })?;
        content.push(b'\n');
        Ok(content)
    }

    /// # Errors
    ///
    /// Returns [`FileError`] for content that [`encode`](Self::encode) of this version did not
    /// write, an unknown member included.
    pub fn decode(content: &[u8]) -> Result<Self, FileError> {
        // The version is read by itself, as the rest of a file of another version has another form.
        let Version { version } = serde_json::from_slice(content).map_err(unreadable)?;
        if version != FORMAT_VERSION {
            return Err(FileError::OtherVersion(version));
        }
        let file: StoredFile<Self> = serde_json::from_slice(content).map_err(unreadable)?;
        if file.lines.is_sound() {
            Ok(file.lines)
        } else {
            Err(FileError::Unsound)
        }
    }

    /// Addresses are typed into a session, so a file in which they could be any text is not taken.
    fn is_sound(&self) -> bool {
        let is_pull =
            |url: &String| PullRequest::from_url(url).is_some_and(|pull| pull.url() == *url);
        let is_run = |url: &str| WorkflowRun::from_url(url).is_some_and(|run| run.url() == url);
        self.ready.keys().all(is_pull)
            && self
                .records
                .iter()
                .filter_map(|record| record.line.kind.run())
                .all(is_run)
    }
}

#[expect(
    clippy::needless_pass_by_value,
    reason = "it is given to map_err, which hands over the error"
)]
fn unreadable(error: serde_json::Error) -> FileError {
    FileError::Unreadable {
        line: error.line(),
        column: error.column(),
    }
}
