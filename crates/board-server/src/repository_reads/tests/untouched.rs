//! What the repository holds keeps its time, also where a read asks `git` for a tree that the
//! repository already has.

use super::fixture::{Fixture, Objects, path};

async fn assert_no_read_touches_a_tree_of_attributes(objects: Objects) {
    let mut touched = Vec::new();
    for directory in ["", "made/"] {
        let fixture = Fixture::with_attributes_alone(directory, objects);
        let made = path(&format!("{directory}result.out"));
        let (main, phase) = (fixture.id("main"), fixture.id("phase"));

        fixture.age_objects();
        let before = fixture.files();
        let reads = fixture.read_workspace("task").await;
        reads.changes().await.expect("the changes");
        let patch = reads.patch(&path("changed.txt"), None).await;
        patch.expect("a patch");
        let new_files = reads.new_files().await.expect("the new files");
        assert_eq!(new_files, std::slice::from_ref(&made));
        reads.new_file(&made).await.expect("a new file");
        let attributes = reads.attributes(std::slice::from_ref(&made)).await;
        assert!(attributes.expect("attributes")[0].generated);
        drop(reads);
        if fixture.files() != before {
            touched.push((directory, "working files"));
        }

        fixture.age_objects();
        let before = fixture.files();
        let commits = fixture.commits().await;
        commits.changes(&main, &phase).await.expect("the changes");
        let patch = commits.patch(&main, &phase, &made, None).await;
        patch.expect("a patch");
        commits.changes_of(&phase).await.expect("the changes");
        let patch = commits.patch_of(&phase, &made, None).await;
        patch.expect("a patch");
        let attributes = commits
            .attributes(&phase, std::slice::from_ref(&made))
            .await;
        assert!(attributes.expect("attributes")[0].generated);
        if fixture.files() != before {
            touched.push((directory, "commits"));
        }
    }
    assert_eq!(touched, []);
}

#[tokio::test]
async fn no_read_renews_the_time_of_a_loose_object() {
    assert_no_read_touches_a_tree_of_attributes(Objects::Loose).await;
}

#[tokio::test]
async fn no_read_renews_the_time_of_a_pack() {
    assert_no_read_touches_a_tree_of_attributes(Objects::Packed).await;
}
