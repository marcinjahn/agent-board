use super::super::answer::Diff;
use super::*;
use crate::repository_reads::tests::fixture::Objects;

/// Asks for every kind of answer about changes, and for one file of each.
async fn assert_no_answer_touches_a_tree_of_attributes(objects: Objects) {
    let mut touched = Vec::new();
    for directory in ["", "made/"] {
        let fixture = Fixture::with_attributes_alone(directory, objects);
        let in_work = RecordedTask {
            id: "2".to_owned(),
            ..RecordedTask::default()
        };
        let mut phase = phase_with(&fixture, vec![finished("1", "Add all"), in_work]);
        phase.phase.base = Some(commit_id(&fixture, "main"));
        phase.phase.commit_url = Some(address(&fixture, "phase"));
        let of_files = task_of(&phase, &fixture, "2", Some("task"));
        let of_commit = task_of(&phase, &fixture, "1", None);
        let made = format!("{directory}result.out");
        let changes = changes(&fixture);

        for (read, asked) in [
            ("working files", &of_files),
            ("commit", &of_commit),
            ("phase", &phase),
        ] {
            fixture.age_objects();
            let before = fixture.files();
            let list = if asked.task.is_some() {
                changes.task(asked).await.expect("the changes").changes
            } else {
                changes.phase(asked).await.expect("the changes").changes
            };
            assert_eq!(named(&list, &made).diff, Diff::Folded, "{read}");
            if fixture.files() != before {
                touched.push((directory, read, "changes"));
            }

            fixture.age_objects();
            let before = fixture.files();
            let file = changes.file(asked, made.as_bytes()).await;
            text(&file.expect("the file"));
            if fixture.files() != before {
                touched.push((directory, read, "file"));
            }
        }
    }
    assert_eq!(touched, []);
}

#[tokio::test]
async fn no_answer_about_changes_renews_the_time_of_a_loose_object() {
    assert_no_answer_touches_a_tree_of_attributes(Objects::Loose).await;
}

#[tokio::test]
async fn no_answer_about_changes_renews_the_time_of_a_pack() {
    assert_no_answer_touches_a_tree_of_attributes(Objects::Packed).await;
}
