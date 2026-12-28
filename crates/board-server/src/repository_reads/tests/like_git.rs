//! What the server works out in the place of `git` is what `git` itself would say.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::fs;
use std::time::{Duration, Instant};

use super::super::Lines;
use super::super::files::Tree;
use super::super::ignore_rules::IgnoreList;
use super::super::new_files::{Bounds, IgnoreRules, Tracked, new_files};
use super::fixture::{Fixture, path};

const FILES: &[&str] = &[
    "a",
    "b",
    "z",
    "]",
    "-",
    "a.log",
    "b.txt",
    "UPPER",
    "trail ",
    "x y",
    "[z]",
    "!bang",
    "#hash",
    "back\\slash",
    "*star",
    "a\\",
    "foo-bar",
    "foo.bar",
    "\u{e9}",
    "a b/c",
    "dir/a",
    "dir/a.log",
    "dir/b",
    "dir/sub/a",
    "dir/sub/deep/a.log",
    "other/dir/a",
    "other/sub/a",
    "doc/[x]/a",
];

const LISTS: &[&str] = &[
    "a",
    "/a",
    "a/",
    "dir",
    "dir/",
    "/dir/",
    "dir/a",
    "/dir/a",
    "dir/*",
    "dir/**",
    "dir/**/",
    "**/a",
    "**/sub/a",
    "**/sub",
    "dir/**/a",
    "dir/**/a.log",
    "**",
    "**/",
    "*",
    "*/",
    "*.log",
    "*a",
    "*a*",
    "*\n!a",
    "*\n!dir/\n!dir/a",
    "dir/*\n!dir/sub",
    "dir\n!dir/a",
    "*.log\n!a.log",
    "!a.log\n*.log",
    "*.log\n!/dir/*.log",
    "\\#hash",
    "#hash",
    "\\!bang",
    "!bang",
    "x\\ y",
    "x y",
    "trail\\ ",
    "trail ",
    "trail  ",
    "trail\\  ",
    "[ab]",
    "[!ab]",
    "[^ab]",
    "[a-c]",
    "[]z]",
    "[!]z]",
    "\\[z\\]",
    "[[]z]",
    "[[:alpha:]]",
    "[[:upper:]]*",
    "[[:nope:]]",
    "[[:alpha:][:punct:]]",
    "[[:alpha]",
    "a\\",
    "a\\\\",
    "[a",
    "?",
    "??",
    "dir?a",
    "dir*a",
    "dir[/]a",
    "dir/?",
    "**a",
    "a**",
    "d**/a",
    "**r/a",
    "dir/***/a",
    "***",
    "/**/a",
    "/**",
    "\\*star",
    "back\\\\slash",
    "a\r",
    "\u{feff}a",
    "foo[+--]bar",
    "foo[--/]bar",
    "foo?bar",
    "foo[!x]bar",
    "upper",
    "[u]pper",
    "[a-z]PPER",
    "[[:lower:]]PPER",
    "/",
    "//",
    "dir//a",
    "!",
    "./a",
    "[\\]z]",
    "[a-",
    "[z-a]",
    "[\\-]",
    "[a\\-z]",
    "\u{e9}",
    "a b/",
    "a\\ b/c",
    "doc/\\[x]/a",
    "other/**\n!other/dir/a",
    "\n\n  \na",
];

const LIST_BELOW: &str = "!a.log\n/b\nsub/a\n";

#[test]
fn the_same_files_are_ignored() {
    let fixture = Fixture::new();
    fixture.git("", &["init", "-q", "rules"]);
    for file in FILES {
        let place = fixture.path("rules").join(file);
        fs::create_dir_all(place.parent().expect("a directory")).expect("a directory");
        fs::write(place, "").expect("written");
    }
    let tree = Tree::open(&fixture.path("rules").canonicalize().expect("a path")).expect("a tree");
    let compare = |list: &str, ignore_case: bool, general: &str, place: &str| {
        let ignore_case_setting = format!("core.ignoreCase={ignore_case}");
        let output = fixture.git(
            "rules",
            &[
                "-c",
                &ignore_case_setting,
                "ls-files",
                "-z",
                "--others",
                "--exclude-standard",
            ],
        );
        let mut expected: Vec<_> = output.split_terminator('\0').map(path).collect();
        expected.sort();
        let rules = IgnoreRules {
            ignore_case,
            general: vec![IgnoreList::parse(general.as_bytes(), ignore_case)],
        };
        let bounds = Bounds {
            until: Instant::now() + Duration::from_mins(1),
            names: 10_000,
        };
        let found = new_files(&tree, &Tracked::new(&[]), &rules, bounds).expect("a search");
        assert_eq!(found, expected, "{list:?} {place} {ignore_case}");
    };

    for list in LISTS {
        for ignore_case in [false, true] {
            fixture.write("rules/.gitignore", list);
            compare(list, ignore_case, "", "in the root");
            fixture.write("rules/dir/.gitignore", LIST_BELOW);
            compare(list, ignore_case, "", "with a list below");
            fs::remove_file(fixture.path("rules/.gitignore")).expect("removed");
            fs::create_dir_all(fixture.path("rules/.git/info")).expect("a directory");
            fixture.write("rules/.git/info/exclude", list);
            compare(list, ignore_case, list, "of the repository");
            fixture.write("rules/.git/info/exclude", "");
            fs::remove_file(fixture.path("rules/dir/.gitignore")).expect("removed");
        }
    }
}

const ATTRIBUTES: [&str; 10] = [
    "",
    "text",
    "-text",
    "text=auto",
    "eol=crlf",
    "eol=lf",
    "crlf",
    "-crlf",
    "crlf=input",
    "text=auto eol=crlf",
];
const COMMITTED: [&str; 4] = ["a\nb\nc\n", "a\r\nb\r\nc\r\n", "a\r\nb\nc\n", "a\nb\0\nc\n"];
const WORKING: [&str; 5] = [
    "a\r\nb\r\nc\r\n",
    "a\r\nB\r\nc\r\n",
    "a\r\nB\nc\n",
    "a\r\nb\0\r\nc\r\n",
    "a\r\nb\rB\r\nc\r\n",
];

#[tokio::test]
async fn the_same_lines_differ_whatever_their_ends() {
    let fixture = Fixture::new();
    let mut working = Vec::new();
    let mut attributes = String::new();
    for (rule, attribute) in ATTRIBUTES.iter().enumerate() {
        writeln!(attributes, "r{rule}-* {attribute}").expect("written");
        for (before, committed) in COMMITTED.iter().enumerate() {
            for (after, content) in WORKING.iter().enumerate() {
                let name = format!("workspace/r{rule}-{before}-{after}");
                fixture.write(&name, committed);
                working.push((name, content));
            }
        }
    }
    fixture.commit("workspace", "line ends");
    for (name, content) in working {
        fixture.write(&name, content);
    }
    fixture.write("workspace/.gitattributes", &attributes);

    for automatic in ["false", "true", "input"] {
        fixture.git("repository", &["config", "core.autocrlf", automatic]);
        let output = fixture.git("workspace", &["diff", "--numstat", "-z", "HEAD"]);
        let expected: BTreeMap<String, String> = output
            .split_terminator('\0')
            .map(|line| line.rsplit_once('\t').expect("a line"))
            .map(|(counts, name)| (name.to_owned(), counts.to_owned()))
            // The same bytes as committed. `git` calls them changed or not by the time of the file,
            // the server never does.
            .filter(|(name, _)| !name.ends_with("-1-0"))
            .collect();

        let changes = fixture
            .workspace()
            .await
            .changes()
            .await
            .expect("the changes");

        let told: BTreeMap<_, _> = changes
            .into_iter()
            .map(|change| {
                let counts = match change.lines.expect("lines") {
                    Lines::Binary => "-\t-".to_owned(),
                    Lines::Counted { added, removed } => format!("{added}\t{removed}"),
                };
                let name = String::from_utf8_lossy(change.path.as_bytes()).into_owned();
                (name, counts)
            })
            .collect();
        assert!(expected.len() > 50, "{}", expected.len());
        let names: BTreeSet<_> = told.keys().chain(expected.keys()).collect();
        let differing: Vec<_> = names
            .into_iter()
            .map(|name| (name, told.get(name), expected.get(name)))
            .filter(|(_, told, expected)| told != expected)
            .collect();
        assert!(differing.is_empty(), "{automatic}: {differing:?}");
    }
}
