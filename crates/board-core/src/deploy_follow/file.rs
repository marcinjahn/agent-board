//! The form of the readings' file.

use serde::{Deserialize, Serialize};

use super::DeployReadings;
use super::facts::{Read, Repository, Request, is_full_commit};
use super::reading::{EntryReading, RunKey, RunReading};

const FORMAT_VERSION: u64 = 1;

/// Content that holds no readings this board can read. All of it can be read from GitHub again.
#[derive(Debug, thiserror::Error)]
pub enum FileError {
    /// The parser's own message is not kept: it can quote what the file holds.
    #[error("it holds no deploy readings this board can read (line {line}, column {column})")]
    Unreadable { line: usize, column: usize },
    #[error("it has format version {0} and this board reads version {FORMAT_VERSION}")]
    OtherVersion(u64),
    #[error("it holds a repository, a workflow run or a commit that is none, or a run twice")]
    Unsound,
}

#[derive(Deserialize)]
struct Version {
    version: u64,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct StoredFile<R> {
    version: u64,
    readings: R,
}

impl DeployReadings {
    /// The content of the readings' file.
    ///
    /// # Errors
    ///
    /// Returns the serializer's error.
    pub fn encode(&self) -> Result<Vec<u8>, serde_json::Error> {
        let mut content = serde_json::to_vec_pretty(&StoredFile {
            version: FORMAT_VERSION,
            readings: self,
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
        if file.readings.is_sound() {
            Ok(file.readings)
        } else {
            Err(FileError::Unsound)
        }
    }

    /// Addresses are built from repositories, ids and commits, so a file in which they could be any
    /// text is not taken.
    fn is_sound(&self) -> bool {
        let is_once = |(index, run): (usize, &RunReading)| {
            self.runs[..index].iter().all(|other| other.key != run.key)
        };
        self.entries.values().all(EntryReading::is_sound)
            && self
                .runs
                .iter()
                .all(|run| run.key.is_sound() && is_full_commit(&run.commit))
            && self.runs.iter().enumerate().all(is_once)
            && self
                .templates
                .iter()
                .all(|template| template.repository.is_sound())
            && self.marks.iter().all(|mark| mark.request.is_sound())
    }
}

impl Repository {
    fn is_sound(&self) -> bool {
        let run = RunKey {
            repository: self.clone(),
            id: 1,
        };
        run.is_sound()
    }
}

impl RunKey {
    /// Whether its parts make the address of a run and nothing else.
    pub(super) fn is_sound(&self) -> bool {
        Self::from_url(&self.url()).as_ref() == Some(self)
    }
}

impl EntryReading {
    fn is_sound(&self) -> bool {
        self.repository.is_sound()
            && self
                .merge()
                .is_none_or(|merge| is_full_commit(&merge.commit))
            && self.runs.iter().all(|run| run.key.is_sound())
            && self
                .contains
                .keys()
                .chain(&self.questions.contains)
                .all(|commit| is_full_commit(commit))
    }
}

impl Request {
    fn is_sound(&self) -> bool {
        self.repository.is_sound()
            && match &self.read {
                Read::Runs { commit } => is_full_commit(commit),
                Read::Contains { base, head } => is_full_commit(base) && is_full_commit(head),
                _ => true,
            }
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

    use super::super::facts::{Count, Failure, Outcome};
    use super::super::test_support::{
        BUILD, DEPLOY, GitHub, ID, LATER, MERGE, PULL, at, follow, job, pull, queue_of, run,
    };
    use super::*;

    fn stored(readings: &DeployReadings) -> Value {
        serde_json::from_slice(&readings.encode().unwrap()).unwrap()
    }

    fn read(content: &Value) -> Result<DeployReadings, FileError> {
        DeployReadings::decode(content.to_string().as_bytes())
    }

    /// Readings with something in every part.
    fn full() -> DeployReadings {
        let mut readings = DeployReadings::default();
        let queue = queue_of(PULL);
        let cancelled = run(3, BUILD, "push", MERGE, "completed", Some("cancelled"));
        let mut github = GitHub {
            pulls: vec![(42, pull(MERGE, 1))],
            runs: vec![
                run(4, DEPLOY, "push", MERGE, "completed", Some("success")),
                run(5, BUILD, "push", LATER, "completed", Some("success")),
                cancelled,
            ],
            jobs: [3, 4, 5]
                .map(|id| {
                    let conclusion = if id == 3 { "cancelled" } else { "success" };
                    let job = job(id, "Build", "completed", Some(conclusion), Some(5), Some(9));
                    (id, vec![job])
                })
                .to_vec(),
            contains: vec![(MERGE.to_owned(), LATER.to_owned())],
            ..GitHub::default()
        };
        follow(&mut readings, &queue, &github, 5..=300);
        github.runs.clear();
        let request = readings.marks[0].request.clone();
        let slowed = Outcome::Failed(Failure::Slowed { until: None });
        let count = Count {
            remaining: 4000,
            reset: at(900),
        };
        readings.record(&request, slowed, Some(count), at(301));
        std::mem::take(&mut readings.starts);
        for entry in readings.entries.values_mut() {
            entry.looks.clear();
        }
        assert_ne!(readings.templates, []);
        readings
    }

    #[test]
    fn readings_are_read_as_they_were_written() {
        for readings in [DeployReadings::default(), full()] {
            assert_eq!(
                DeployReadings::decode(&readings.encode().unwrap()).unwrap(),
                readings
            );
        }
        let content = stored(&full());
        let entry = &content["readings"]["entries"][ID];
        assert_eq!(entry["pull"]["state"], json!("merged"));
        assert_eq!(entry["runs"][2]["attachedBy"], json!("replacement"));
        assert_eq!(entry["contains"], json!({LATER: true}));
    }

    #[test]
    fn the_file_of_an_installed_board_is_read() {
        let written = r#"{
  "version": 1,
  "readings": {
    "entries": {},
    "runs": [],
    "templates": [],
    "marks": [],
    "counts": [
      {
        "remaining": 4000,
        "reset": "2025-12-15T07:00:00.000Z"
      }
    ]
  }
}
"#;
        let readings = DeployReadings::decode(written.as_bytes()).unwrap();
        assert_eq!(readings.counts[0].remaining, 4000);
    }

    #[test]
    fn a_file_that_is_not_understood_is_refused_with_a_sentence() {
        let mut more = stored(&full());
        more["readings"]["runs"][0]["more"] = 1.into();
        let mut word = stored(&full());
        word["readings"]["runs"][0]["state"] = "new_word".into();
        for content in [json!([]), json!({"version": 1}), more, word] {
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
    fn a_file_with_parts_that_make_no_address_is_refused() {
        let owner = json!("example-org/shop/x?");
        for (pointer, value) in [
            (format!("/entries/{ID}/repository/owner"), owner.clone()),
            (format!("/entries/{ID}/pull/merge/commit"), json!("abc1234")),
            (format!("/entries/{ID}/runs/0/key/id"), json!(0)),
            ("/runs/0/commit".to_owned(), json!("../..")),
            ("/runs/0/key/repository/name".to_owned(), json!("a b")),
            ("/templates/0/repository/owner".to_owned(), owner.clone()),
            ("/marks/0/request/repository/owner".to_owned(), owner),
        ] {
            let mut content = stored(&full());
            *content["readings"].pointer_mut(&pointer).unwrap() = value;
            assert!(
                matches!(read(&content), Err(FileError::Unsound)),
                "{pointer}"
            );
        }
        let mut twice = stored(&full());
        let run = twice["readings"]["runs"][0].clone();
        twice["readings"]["runs"].as_array_mut().unwrap().push(run);
        assert!(matches!(read(&twice), Err(FileError::Unsound)));
    }
}
