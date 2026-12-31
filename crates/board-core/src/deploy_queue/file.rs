//! The form of the queue's file.

use serde::{Deserialize, Serialize};

use super::DeployQueue;

const FORMAT_VERSION: u64 = 1;

/// Content that is no deploy queue this board can read.
#[derive(Debug, thiserror::Error)]
pub enum FileError {
    /// The parser's own message is not kept: it can quote what the file holds.
    #[error("it is not a deploy queue this board can read (line {line}, column {column})")]
    Unreadable { line: usize, column: usize },
    #[error("it has format version {0} and this board reads version {FORMAT_VERSION}")]
    OtherVersion(u64),
    #[error("it holds an entry whose id, address and parts do not belong together, or two of one")]
    Unsound,
}

#[derive(Deserialize)]
struct Version {
    version: u64,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct StoredFile<Q> {
    version: u64,
    queue: Q,
}

impl DeployQueue {
    /// The content of the queue's file.
    ///
    /// # Errors
    ///
    /// Returns the serializer's error.
    pub fn encode(&self) -> Result<Vec<u8>, serde_json::Error> {
        let mut content = serde_json::to_vec_pretty(&StoredFile {
            version: FORMAT_VERSION,
            queue: self,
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
        if file.queue.is_sound() {
            Ok(file.queue)
        } else {
            Err(FileError::Unsound)
        }
    }

    fn is_sound(&self) -> bool {
        self.entries.iter().enumerate().all(|(index, entry)| {
            entry.is_sound()
                && self.entries[..index]
                    .iter()
                    .all(|other| other.id != entry.id && other.url != entry.url)
        })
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

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::super::test_support::{Hub, PULL, at, queue_with_hub, request};
    use super::*;

    fn stored(queue: &DeployQueue) -> Value {
        serde_json::from_slice(&queue.encode().unwrap()).unwrap()
    }

    fn read(content: &Value) -> Result<DeployQueue, FileError> {
        DeployQueue::decode(content.to_string().as_bytes())
    }

    fn full() -> DeployQueue {
        let mut queue = queue_with_hub(Hub::ReadsNotes);
        let id = request(&mut queue, PULL, Some("wait for me"), at(1));
        assert!(queue.hold(&id, "production", at(2)).unwrap().changed);
        assert!(queue.go_on(&id, at(3)).unwrap().changed);
        assert!(queue.hold(&id, "the last gate", at(4)).unwrap().changed);
        assert!(queue.ask(&id, Some("which-gate"), at(5)).unwrap().changed);
        queue
    }

    #[test]
    fn a_queue_is_read_as_it_was_written() {
        for queue in [DeployQueue::default(), full()] {
            assert_eq!(
                DeployQueue::decode(&queue.encode().unwrap()).unwrap(),
                queue
            );
        }
    }

    #[test]
    fn the_file_of_an_installed_board_is_read() {
        let written = r#"{
  "version": 1,
  "queue": {
    "seq": 1,
    "hub": null,
    "lastHub": null,
    "declared": [],
    "entries": [
      {
        "id": "deploy-example-org-shop-42",
        "url": "https://github.com/example-org/shop/pull/42",
        "owner": "example-org",
        "repo": "shop",
        "number": 42,
        "title": "Add a cart",
        "order": 1,
        "state": "requested",
        "requestedBy": "owner",
        "requestedAt": "2025-12-15T07:00:00.000Z",
        "signals": [],
        "runs": [],
        "lines": [],
        "stateSince": "2025-12-15T07:00:00.000Z",
        "updatedAt": "2025-12-15T07:00:00.000Z",
        "seq": 1
      }
    ]
  }
}
"#;
        let queue = DeployQueue::decode(written.as_bytes()).unwrap();
        assert_eq!(queue.entries()[0].title.as_deref(), Some("Add a cart"));
    }

    #[test]
    fn a_file_that_is_not_understood_is_refused_with_a_sentence() {
        let mut more = stored(&full());
        more["queue"]["entries"][0]["more"] = 1.into();
        for content in [json!([]), json!({"version": 1}), more] {
            assert!(
                matches!(read(&content), Err(FileError::Unreadable { .. })),
                "{content}"
            );
        }
        let error = read(&json!({"version": 2, "rows": []})).unwrap_err();
        assert_eq!(
            error.to_string(),
            "it has format version 2 and this board reads version 1"
        );
    }

    #[test]
    fn an_entry_whose_parts_do_not_belong_together_is_refused() {
        for (member, value) in [
            ("id", json!("deploy-other-1 and more words")),
            ("owner", json!("other-org")),
            ("number", json!(43)),
            ("url", json!("https://example.org/")),
        ] {
            let mut content = stored(&full());
            content["queue"]["entries"][0][member] = value;
            assert!(
                matches!(read(&content), Err(FileError::Unsound)),
                "{member}"
            );
        }
        let mut twice = stored(&full());
        let entry = twice["queue"]["entries"][0].clone();
        twice["queue"]["entries"]
            .as_array_mut()
            .unwrap()
            .push(entry);
        assert!(matches!(read(&twice), Err(FileError::Unsound)));
    }
}
