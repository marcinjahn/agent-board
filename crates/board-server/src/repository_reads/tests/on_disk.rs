//! No content of a working file is ever on the disk, also while a read runs.

use std::fs;
use std::path::{Path, PathBuf};

use super::super::{ReadFailure, ReadSettings, RepositoryReads, WorkspaceReads};
use super::fixture::{Fixture, path};

const SECRET: &str = "made-up-secret-4711";

impl Fixture {
    /// Opens the workspace with a `git` that looks through the directory of the reads before and
    /// after each call. A loose object is compressed, so all names are kept as well.
    async fn watched(&self) -> Result<WorkspaceReads, ReadFailure> {
        let program = self.script(
            "watching-git",
            &format!(
                r#"look() {{
  if grep -rq '{SECRET}' '{private}'; then echo leaked >> '{leaked}'; fi
  find '{private}' -type f >> '{files}'
}}
look
git "$@"
status=$?
look
exit "$status""#,
                private = self.path("state/private").display(),
                leaked = self.path("leaked").display(),
                files = self.path("files").display(),
            ),
        );
        RepositoryReads::open(ReadSettings {
            program: program.into(),
            ..self.settings()
        })
        .workspace(&self.path("repository"), &self.path("workspace"))
        .await
    }

    fn assert_never_on_disk(&self) {
        assert!(!self.path("leaked").exists(), "a file held the content");
        let files = fs::read_to_string(self.path("files")).expect("the watch ran");
        assert!(files.contains("/config"), "the watch saw no read");
        for file in files.lines() {
            let file = Path::new(file);
            let name = file.file_name().and_then(|name| name.to_str());
            let is_known = matches!(
                name,
                Some("HEAD" | "config" | "index" | "attribute-index")
            );
            let is_loose_object = name.is_some_and(|name| name.len() == 38)
                && !file.to_string_lossy().contains("/pack/");
            assert!(is_known || is_loose_object, "{}", file.display());
        }
    }

    fn directory_of_the_read(&self) -> PathBuf {
        fs::read_dir(self.path("state/private/repository-reads"))
            .expect("listed")
            .next()
            .expect("the read's directory")
            .expect("an entry")
            .path()
    }

    /// The kinds of the loose objects that a read has written.
    fn loose_objects(&self) -> Vec<String> {
        let directory = self.directory_of_the_read();
        let git_directory = format!("--git-dir={}", directory.display());
        let mut kinds = Vec::new();
        for entry in fs::read_dir(directory.join("objects")).expect("listed") {
            let entry = entry.expect("an entry");
            let start = entry.file_name().into_string().expect("text");
            if start.len() != 2 {
                continue;
            }
            for object in fs::read_dir(entry.path()).expect("listed") {
                let rest = object.expect("an entry").file_name();
                let id = format!("{start}{}", rest.to_str().expect("text"));
                let kind = self.git("", &[&git_directory, "cat-file", "-t", &id]);
                kinds.push(kind.trim_end().to_owned());
            }
        }
        kinds
    }

    fn hard_link(&self, name: &str) {
        let place = self.path(name);
        fs::create_dir_all(place.parent().expect("a directory")).expect("a directory");
        let _ = fs::remove_file(&place);
        fs::hard_link(self.path("workspace/secret"), place).expect("a hard link");
    }
}

#[tokio::test]
async fn a_secret_that_the_repository_names_as_a_list_is_never_on_disk() {
    let fixture = Fixture::new();
    fixture.write("workspace/secret", &format!("{SECRET}\nnew.txt\n"));
    fixture.write("workspace/.gitattributes", &format!("*.txt note={SECRET}\n"));
    fixture.write("workspace/changed.txt", &format!("{SECRET}\n"));
    fixture.git("repository", &["config", "core.excludesFile", "secret"]);
    fixture.hard_link("repository/.git/info/exclude");
    fixture.hard_link("repository/.git/info/attributes");

    let reads = fixture.watched().await.expect("the workspace");
    let changes = reads.changes().await.expect("the changes");
    let patch = reads.patch(&path("changed.txt"), None).await.expect("a patch");
    let new_files = reads.new_files().await.expect("the new files");
    reads.attributes(&[path("changed.txt")]).await.expect("attributes");
    reads.new_file(&path("secret")).await.expect("a new file");

    assert_eq!(changes.len(), 3);
    assert!(String::from_utf8_lossy(&patch).contains(SECRET));
    // The rules of the list still count.
    assert_eq!(new_files, [path(".gitattributes"), path("secret")]);
    fixture.assert_never_on_disk();
    assert_eq!(fixture.loose_objects(), ["tree"]);

    // The same search finds what does lie on the disk.
    fs::write(fixture.directory_of_the_read().join("control"), SECRET).expect("written");
    reads.commits().commit(reads.head()).await.expect("a commit");
    assert!(fixture.path("leaked").exists(), "the search does not work");
}

#[tokio::test]
async fn a_secret_in_place_of_a_file_of_the_repository_is_never_on_disk() {
    for name in ["repository/.git/shallow", "repository/.git/worktrees/workspace/index"] {
        let fixture = Fixture::new();
        fixture.write("workspace/secret", &format!("{SECRET}\n"));
        fixture.hard_link(name);

        let failed = match fixture.watched().await {
            Ok(reads) => reads.changes().await.is_err(),
            Err(_) => true,
        };

        assert!(failed, "{name}");
        assert!(!fixture.path("leaked").exists(), "{name}");
        assert_eq!(fixture.left(), 0, "{name}");
    }
}
