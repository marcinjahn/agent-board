//! Removing the link that made a checkout the user's `board` skill.

use std::fs;
use std::io;
use std::path::Path;

use super::{Action, InstallContext, InstallError};

/// Removes `~/.claude/skills/board` if it is a link to this checkout. Anything else there is the
/// user's and is left alone.
///
/// # Errors
///
/// Fails when the path cannot be inspected or the link cannot be removed.
pub fn remove(ctx: &InstallContext) -> Result<Vec<Action>, InstallError> {
    let link = ctx.skill_link();
    let metadata = match fs::symlink_metadata(&link) {
        Ok(metadata) => metadata,
        Err(err) if err.kind() == io::ErrorKind::NotFound => {
            return Ok(vec![Action::SkillLinkAbsent { link }]);
        }
        Err(err) => return Err(InstallError::io("inspect", &link)(err)),
    };
    let repo_root = ctx.repo_root.clone();
    if !(metadata.is_symlink() && resolves_to(&link, &repo_root)) {
        return Ok(vec![Action::SkillLinkLeft { link, repo_root }]);
    }
    fs::remove_file(&link).map_err(InstallError::io("remove", &link))?;
    Ok(vec![Action::SkillLinkRemoved { link, repo_root }])
}

/// Whether `link` leads to `directory`, a canonical path. A link that leads nowhere does not.
fn resolves_to(link: &Path, directory: &Path) -> bool {
    fs::canonicalize(link).is_ok_and(|target| target == directory)
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::symlink;

    use super::*;
    use crate::install::test_support::{Fixture, unused_port};

    fn lines(fixture: &Fixture) -> Vec<String> {
        remove(&fixture.ctx)
            .unwrap()
            .iter()
            .map(ToString::to_string)
            .collect()
    }

    fn fixture_with_skills_dir() -> Fixture {
        let fixture = Fixture::bare(unused_port());
        fs::create_dir_all(fixture.ctx.skills_dir()).unwrap();
        fixture
    }

    fn left_line(fixture: &Fixture) -> String {
        format!(
            "left {} as it is: it is not a link to {}",
            fixture.ctx.skill_link().display(),
            fixture.ctx.repo_root.display()
        )
    }

    #[test]
    fn the_link_to_this_checkout_is_removed_and_a_second_run_finds_nothing() {
        let fixture = fixture_with_skills_dir();
        let link = fixture.ctx.skill_link();
        symlink(&fixture.ctx.repo_root, &link).unwrap();

        assert_eq!(
            lines(&fixture),
            [format!(
                "removed the board skill link {} to {}",
                link.display(),
                fixture.ctx.repo_root.display()
            )]
        );
        assert!(fs::symlink_metadata(&link).is_err());
        assert!(fixture.installed_binary().is_file());

        assert_eq!(
            lines(&fixture),
            [format!(
                "no board skill link to remove at {}",
                link.display()
            )]
        );
    }

    #[test]
    fn a_relative_link_to_this_checkout_is_removed() {
        let fixture = fixture_with_skills_dir();
        let link = fixture.ctx.skill_link();
        symlink("../../code/board", &link).unwrap();

        lines(&fixture);

        assert!(fs::symlink_metadata(&link).is_err());
    }

    #[test]
    fn a_link_to_another_place_or_to_nowhere_stays() {
        let elsewhere = fixture_with_skills_dir();
        let other = elsewhere.root().join("other-checkout");
        fs::create_dir_all(&other).unwrap();
        let nowhere = fixture_with_skills_dir();

        for (fixture, target) in [
            (&elsewhere, other.clone()),
            (&nowhere, nowhere.root().join("gone")),
        ] {
            let link = fixture.ctx.skill_link();
            symlink(&target, &link).unwrap();

            assert_eq!(lines(fixture), [left_line(fixture)]);
            assert_eq!(fs::read_link(&link).unwrap(), target);
        }
    }

    #[test]
    fn a_real_directory_and_a_file_stay() {
        let directory = fixture_with_skills_dir();
        let notes = directory.ctx.skill_link().join("notes.txt");
        fs::create_dir_all(directory.ctx.skill_link()).unwrap();
        fs::write(&notes, "mine").unwrap();
        let file = fixture_with_skills_dir();
        fs::write(file.ctx.skill_link(), "mine").unwrap();

        assert_eq!(lines(&directory), [left_line(&directory)]);
        assert_eq!(lines(&file), [left_line(&file)]);

        assert_eq!(fs::read_to_string(&notes).unwrap(), "mine");
        assert_eq!(fs::read_to_string(file.ctx.skill_link()).unwrap(), "mine");
    }
}
