//! Pointing the `deploy-watch` skill's tests at the board's Python fixture.

use std::path::Path;

use super::{Action, DEPLOY_WATCH_FIXTURE_IMPORT, InstallContext, InstallError, text_file};

/// Replaces the `deploy-watch` test support's import of the board's test support, which
/// resolves through the `board` skill link, with this checkout's Python fixture by its
/// absolute path. The file is rewritten only if it changed.
///
/// # Errors
///
/// Fails when the fixture's path is not valid UTF-8, or when the test support file cannot be
/// read or replaced.
pub fn repoint_test_support(ctx: &InstallContext) -> Result<Vec<Action>, InstallError> {
    let path = ctx.deploy_watch_test_support_path();
    let Some(text) = text_file::read(&path)? else {
        return Ok(vec![Action::DeployWatchMissing { path }]);
    };

    let fixture = ctx.python_fixture_path();
    let literal = python_string_literal(&fixture)?;
    let action = if text.contains(DEPLOY_WATCH_FIXTURE_IMPORT) {
        text_file::replace(&path, &text.replace(DEPLOY_WATCH_FIXTURE_IMPORT, &literal))?;
        Action::DeployWatchRepointed { path, fixture }
    } else if text.contains(&literal) {
        Action::DeployWatchAlreadyRepointed { path, fixture }
    } else {
        Action::DeployWatchNoFixtureImport { path }
    };
    Ok(vec![action])
}

/// The path as a Python string literal. A JSON string is one for any text: both escape
/// quotes, backslashes and control characters the same way.
fn python_string_literal(path: &Path) -> Result<String, InstallError> {
    let text = path
        .to_str()
        .ok_or_else(|| InstallError::FixturePathNotUtf8 {
            path: path.to_path_buf(),
        })?;
    Ok(serde_json::Value::from(text).to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::install::test_support::{
        DEPLOY_WATCH_SUPPORT_TEXT, Fixture, backdate, modified, unused_port,
    };

    fn repointed_text(fixture: &Path) -> String {
        DEPLOY_WATCH_SUPPORT_TEXT.replace(
            DEPLOY_WATCH_FIXTURE_IMPORT,
            &serde_json::to_string(fixture.to_str().unwrap()).unwrap(),
        )
    }

    #[test]
    fn the_import_is_repointed_and_the_rest_of_the_file_is_untouched() {
        let fixture = Fixture::bare(unused_port());
        fixture.write_deploy_watch(DEPLOY_WATCH_SUPPORT_TEXT);
        let tests_support = fixture.ctx.python_fixture_path();

        let actions = repoint_test_support(&fixture.ctx).unwrap();

        let path = fixture.ctx.deploy_watch_test_support_path();
        assert_eq!(
            actions,
            [Action::DeployWatchRepointed {
                path: path.clone(),
                fixture: tests_support.clone()
            }]
        );
        assert_eq!(
            actions[0].to_string(),
            format!(
                "updated {} to load the board's Python fixture {}",
                path.display(),
                tests_support.display()
            )
        );
        assert_eq!(fixture.deploy_watch(), repointed_text(&tests_support));
        assert!(!fixture.deploy_watch().contains(DEPLOY_WATCH_FIXTURE_IMPORT));
    }

    #[test]
    fn a_second_run_reports_already_and_writes_nothing() {
        let fixture = Fixture::bare(unused_port());
        fixture.write_deploy_watch(DEPLOY_WATCH_SUPPORT_TEXT);
        repoint_test_support(&fixture.ctx).unwrap();
        let past = backdate(&fixture.ctx.deploy_watch_test_support_path());

        let actions = repoint_test_support(&fixture.ctx).unwrap();

        assert_eq!(
            actions[0].to_string(),
            format!(
                "{} already loads the board's Python fixture {}",
                fixture.ctx.deploy_watch_test_support_path().display(),
                fixture.ctx.python_fixture_path().display()
            )
        );
        assert_eq!(
            modified(&fixture.ctx.deploy_watch_test_support_path()),
            past
        );
    }

    #[test]
    fn a_file_without_the_import_is_left_alone() {
        let fixture = Fixture::bare(unused_port());
        fixture.write_deploy_watch("import os\n");

        let actions = repoint_test_support(&fixture.ctx).unwrap();

        assert_eq!(
            actions[0].to_string(),
            format!(
                "{} loads no board test support to update; nothing changed",
                fixture.ctx.deploy_watch_test_support_path().display()
            )
        );
        assert_eq!(fixture.deploy_watch(), "import os\n");
    }

    #[test]
    fn a_missing_skill_is_skipped() {
        let fixture = Fixture::bare(unused_port());

        let actions = repoint_test_support(&fixture.ctx).unwrap();

        assert_eq!(
            actions[0].to_string(),
            format!(
                "no deploy-watch skill at {}; skipped",
                fixture.ctx.deploy_watch_test_support_path().display()
            )
        );
        assert!(!fixture.ctx.deploy_watch_test_support_path().exists());
    }

    #[test]
    fn a_checkout_path_with_a_quote_and_a_backslash_is_written_as_an_escaped_literal() {
        let mut fixture = Fixture::bare(unused_port());
        fixture.ctx.repo_root = Path::new("/work/a\"b\\c").to_path_buf();
        fixture.write_deploy_watch(DEPLOY_WATCH_SUPPORT_TEXT);

        repoint_test_support(&fixture.ctx).unwrap();

        assert!(
            fixture
                .deploy_watch()
                .contains(r#""board_test_support", "/work/a\"b\\c/tests/support.py")"#),
            "{}",
            fixture.deploy_watch()
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_fixture_path_that_is_not_utf8_is_refused() {
        use std::ffi::OsStr;
        use std::os::unix::ffi::OsStrExt as _;

        let mut fixture = Fixture::bare(unused_port());
        fixture.ctx.repo_root = Path::new(OsStr::from_bytes(b"/work/\xff")).to_path_buf();
        fixture.write_deploy_watch(DEPLOY_WATCH_SUPPORT_TEXT);

        let error = repoint_test_support(&fixture.ctx).unwrap_err();

        assert!(
            matches!(error, InstallError::FixturePathNotUtf8 { .. }),
            "{error}"
        );
        assert_eq!(fixture.deploy_watch(), DEPLOY_WATCH_SUPPORT_TEXT);
    }
}
