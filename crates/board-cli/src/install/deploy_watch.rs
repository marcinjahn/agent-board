//! Pointing the `deploy-watch` skill's tests at the board's Python fixture.

use std::fs;
use std::ops::Range;
use std::path::{Path, PathBuf};

use super::{Action, DEPLOY_WATCH_FIXTURE_IMPORT, InstallContext, InstallError, text_file};

/// Makes the `deploy-watch` test support load this checkout's Python fixture by its absolute path,
/// where it loads the board's test support through the `board` skill link or by another path of the
/// same file. The file is rewritten only if it changed.
///
/// # Errors
///
/// Fails when the fixture's path is not valid UTF-8, or when the test support file cannot be
/// read or replaced.
pub fn repoint_test_support(ctx: &InstallContext) -> Result<Vec<Action>, InstallError> {
    repoint_from(ctx, None)
}

/// As [`repoint_test_support`], also where the file loads the fixture of the checkout as it was at
/// `previous`, a path that may no longer exist.
pub(super) fn repoint_from(
    ctx: &InstallContext,
    previous: Option<&Path>,
) -> Result<Vec<Action>, InstallError> {
    let path = ctx.deploy_watch_test_support_path();
    let fixture = ctx.python_fixture_path();
    let action = match look(ctx, previous)? {
        Import::NoSkill => Action::DeployWatchMissing { path },
        Import::Outdated { repointed } => {
            text_file::replace(&path, &repointed)?;
            Action::DeployWatchRepointed { path, fixture }
        }
        Import::Current => Action::DeployWatchAlreadyRepointed { path, fixture },
        Import::Unknown(loaded) => Action::DeployWatchLeft { path, loaded },
        Import::None => Action::DeployWatchNoFixtureImport { path },
    };
    Ok(vec![action])
}

/// Whether [`repoint_from`] would change the file.
pub(super) fn is_outdated(
    ctx: &InstallContext,
    previous: Option<&Path>,
) -> Result<bool, InstallError> {
    Ok(matches!(look(ctx, previous)?, Import::Outdated { .. }))
}

/// How the `deploy-watch` test support loads the board's.
enum Import {
    /// There is no `deploy-watch` skill.
    NoSkill,
    /// Not at all.
    None,
    /// By the path of this checkout's fixture.
    Current,
    /// In a way to replace, which gives the text `repointed`.
    Outdated { repointed: String },
    /// By a path that is not known to be this checkout's.
    Unknown(PathBuf),
}

fn look(ctx: &InstallContext, previous: Option<&Path>) -> Result<Import, InstallError> {
    let Some(text) = text_file::read(&ctx.deploy_watch_test_support_path())? else {
        return Ok(Import::NoSkill);
    };
    let fixture = ctx.python_fixture_path();
    let literal = python_string_literal(&fixture)?;
    let resolved = fs::canonicalize(&fixture).ok();
    let previous = previous.map(InstallContext::python_fixture_of);
    let is_the_fixture = |path: &Path| {
        previous.as_deref() == Some(path)
            || resolved.is_some() && fs::canonicalize(path).ok() == resolved
    };

    let mut repointed = String::with_capacity(text.len());
    let mut copied = 0;
    let mut current = false;
    let mut unknown = None;
    for (range, path) in test_support_literals(&text) {
        if path == fixture {
            current = true;
        } else if is_the_fixture(&path) {
            repointed.push_str(&text[copied..range.start]);
            repointed.push_str(&literal);
            copied = range.end;
        } else {
            unknown = Some(path);
        }
    }
    repointed.push_str(&text[copied..]);
    let repointed = repointed.replace(DEPLOY_WATCH_FIXTURE_IMPORT, &literal);

    Ok(if repointed != text {
        Import::Outdated { repointed }
    } else if current {
        Import::Current
    } else {
        unknown.map_or(Import::None, Import::Unknown)
    })
}

/// The string literals in the Python source `text` that hold the absolute path of a
/// `tests/support.py`, with where they are.
fn test_support_literals(text: &str) -> Vec<(Range<usize>, PathBuf)> {
    let mut found = Vec::new();
    let mut line_start = 0;
    for line in text.split_inclusive('\n') {
        let mut from = 0;
        // An apostrophe in a comment opens no literal, so every quote is tried as the first one.
        while let Some(start) = line[from..].find(['"', '\'']).map(|at| from + at) {
            from = start + 1;
            if let Some((length, path)) = path_literal(&line[start..])
                && path.is_absolute()
                && path.ends_with("tests/support.py")
            {
                from = start + length;
                found.push((line_start + start..line_start + from, path));
            }
        }
        line_start += line.len();
    }
    found
}

/// The path in the string literal that `text` starts with, and the literal's length.
fn path_literal(text: &str) -> Option<(usize, PathBuf)> {
    let quote = text.chars().next()?;
    let mut escaped = false;
    let end = text.char_indices().skip(1).find_map(|(at, c)| {
        let closes = c == quote && !escaped;
        escaped = c == '\\' && !escaped;
        closes.then_some(at)
    })?;
    let literal = &text[..=end];
    let content = if quote == '"' {
        serde_json::from_str(literal).ok()?
    } else {
        let content = &literal[1..end];
        (!content.contains('\\')).then(|| content.to_owned())?
    };
    Some((literal.len(), PathBuf::from(content)))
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
    use std::os::unix::fs::symlink;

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

    /// `deploy-watch`'s test support with `literal` where it names the board's.
    fn text_loading(literal: &str) -> String {
        DEPLOY_WATCH_SUPPORT_TEXT.replace(DEPLOY_WATCH_FIXTURE_IMPORT, literal)
    }

    /// A checkout that holds the Python fixture, with a link to it at the returned path.
    fn with_linked_checkout(fixture: &Fixture) -> PathBuf {
        let python_fixture = fixture.ctx.python_fixture_path();
        fs::create_dir_all(python_fixture.parent().unwrap()).unwrap();
        fs::write(python_fixture, "").unwrap();
        let link = fixture.root().join("previous");
        symlink(&fixture.ctx.repo_root, &link).unwrap();
        link
    }

    #[test]
    fn a_literal_path_that_resolves_to_the_fixture_is_replaced() {
        let fixture = Fixture::bare(unused_port());
        let link = with_linked_checkout(&fixture);
        for quote in ['"', '\''] {
            let literal = format!("{quote}{}/tests/support.py{quote}", link.display());
            fixture.write_deploy_watch(&text_loading(&literal));

            let actions = repoint_test_support(&fixture.ctx).unwrap();

            assert!(
                matches!(actions[..], [Action::DeployWatchRepointed { .. }]),
                "{actions:?}"
            );
            assert_eq!(
                fixture.deploy_watch(),
                repointed_text(&fixture.ctx.python_fixture_path())
            );
        }
    }

    #[test]
    fn the_fixture_at_the_previous_checkout_path_is_replaced_though_nothing_is_there() {
        let fixture = Fixture::bare(unused_port());
        fixture.write_deploy_watch(&text_loading("\"/work/gone/tests/support.py\""));
        let previous = Some(Path::new("/work/gone"));

        assert!(is_outdated(&fixture.ctx, previous).unwrap());
        repoint_from(&fixture.ctx, previous).unwrap();

        assert_eq!(
            fixture.deploy_watch(),
            repointed_text(&fixture.ctx.python_fixture_path())
        );
        assert!(!is_outdated(&fixture.ctx, previous).unwrap());
    }

    #[test]
    fn an_unknown_test_support_is_reported_and_left() {
        let fixture = Fixture::bare(unused_port());
        with_linked_checkout(&fixture);
        let text = text_loading("\"/work/other/tests/support.py\"");
        fixture.write_deploy_watch(&text);

        let actions = repoint_from(&fixture.ctx, Some(Path::new("/work/gone"))).unwrap();

        assert_eq!(
            actions[0].to_string(),
            format!(
                "left {} as it is: it loads /work/other/tests/support.py, which is not known to be \
                 this checkout's",
                fixture.ctx.deploy_watch_test_support_path().display()
            )
        );
        assert_eq!(fixture.deploy_watch(), text);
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
