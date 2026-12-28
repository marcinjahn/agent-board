//! Which files the lists of ignored files name, by the rules of `git`.
//!
//! `git` itself reads the lists of a workspace by their paths, so the server does it in its place.

use std::rc::Rc;

/// The rules of one list, in its order.
#[derive(Debug, Default)]
pub(super) struct IgnoreList(Vec<Rule>);

#[derive(Debug)]
struct Rule {
    ignores: bool,
    directories_only: bool,
    /// Whether it is held against the whole path below the list's directory, not the name alone.
    whole_path: bool,
    pattern: Pattern,
}

impl IgnoreList {
    pub fn parse(content: &[u8], ignore_case: bool) -> Self {
        let content = content.strip_prefix(b"\xef\xbb\xbf").unwrap_or(content);
        Self(
            content
                .split(|byte| *byte == b'\n')
                .map(|line| without_trailing_spaces(line.strip_suffix(b"\r").unwrap_or(line)))
                .filter(|line| !line.is_empty() && !line.starts_with(b"#"))
                .map(|line| Rule::parse(line, ignore_case))
                .collect(),
        )
    }

    /// Whether the last rule for `path` ignores it; `None` when there is no rule for it.
    fn ignores(&self, path: &[u8], is_directory: bool) -> Option<bool> {
        self.0
            .iter()
            .rev()
            .find(|rule| rule.is_for(path, is_directory))
            .map(|rule| rule.ignores)
    }
}

/// The lists that count in one directory: its own, then those of the directories above.
#[derive(Debug, Clone, Default)]
pub(super) struct DirectoryLists(Option<Rc<DirectoryList>>);

#[derive(Debug)]
struct DirectoryList {
    /// How long the path of the list's directory is, with the `/` at its end.
    base: usize,
    list: IgnoreList,
    above: DirectoryLists,
}

impl DirectoryLists {
    pub fn with(&self, base: usize, list: IgnoreList) -> Self {
        Self(Some(Rc::new(DirectoryList {
            base,
            list,
            above: self.clone(),
        })))
    }

    /// Whether `path`, which lies in the directory, is ignored by these lists, else by `general`,
    /// of which the first one with a rule for it decides.
    pub fn ignore(&self, path: &[u8], is_directory: bool, general: &[IgnoreList]) -> bool {
        let mut next = &self.0;
        while let Some(level) = next {
            if let Some(ignores) = path
                .get(level.base..)
                .and_then(|below| level.list.ignores(below, is_directory))
            {
                return ignores;
            }
            next = &level.above.0;
        }
        general
            .iter()
            .find_map(|list| list.ignores(path, is_directory))
            .unwrap_or(false)
    }
}

impl Rule {
    fn parse(line: &[u8], ignore_case: bool) -> Self {
        let (ignores, line) = match line.strip_prefix(b"!") {
            Some(rest) => (false, rest),
            None => (true, line),
        };
        let (directories_only, line) = match line.strip_suffix(b"/") {
            Some(rest) => (true, rest),
            None => (false, line),
        };
        let whole_path = line.contains(&b'/');
        let line = line.strip_prefix(b"/").unwrap_or(line);
        Self {
            ignores,
            directories_only,
            whole_path,
            pattern: Pattern::parse(line, ignore_case),
        }
    }

    fn is_for(&self, path: &[u8], is_directory: bool) -> bool {
        if self.directories_only && !is_directory {
            return false;
        }
        let name_start = path.iter().rposition(|byte| *byte == b'/');
        let subject = match name_start {
            Some(slash) if !self.whole_path => &path[slash + 1..],
            _ => path,
        };
        self.pattern.matches(subject)
    }
}

/// Spaces at the end do not count, unless a backslash stands before them.
fn without_trailing_spaces(line: &[u8]) -> &[u8] {
    let mut end = 0;
    let mut position = 0;
    while position < line.len() {
        match line[position] {
            b' ' => position += 1,
            b'\\' => {
                position = (position + 2).min(line.len());
                end = position;
            }
            _ => {
                position += 1;
                end = position;
            }
        }
    }
    &line[..end]
}

#[derive(Debug)]
struct Pattern {
    /// `None` for a pattern that is not well formed, which matches nothing.
    parts: Option<Vec<Part>>,
    ignore_case: bool,
}

#[derive(Debug)]
enum Part {
    Byte(u8),
    /// `?`
    Any,
    Class {
        negated: bool,
        items: Vec<Item>,
    },
    /// `*`, which stays in one name.
    Star,
    /// `**` between slashes, which spans directories.
    Deep,
}

#[derive(Debug)]
enum Item {
    Range(u8, u8),
    Named(fn(&u8) -> bool),
}

impl Pattern {
    fn parse(text: &[u8], ignore_case: bool) -> Self {
        let mut parts = Vec::new();
        let mut position = 0;
        let mut is_well_formed = true;
        while let Some(byte) = text.get(position) {
            let start = position;
            position += 1;
            parts.push(match byte {
                b'?' => Part::Any,
                b'*' => {
                    while text.get(position) == Some(&b'*') {
                        position += 1;
                    }
                    let follows_slash = start == 0 || text[start - 1] == b'/';
                    let rest = &text[position..];
                    let precedes_slash =
                        rest.is_empty() || rest.starts_with(b"/") || rest.starts_with(b"\\/");
                    if position - start > 1 && follows_slash && precedes_slash {
                        Part::Deep
                    } else {
                        Part::Star
                    }
                }
                b'[' => {
                    if let Some((class, end)) = class(text, position) {
                        position = end;
                        class
                    } else {
                        is_well_formed = false;
                        break;
                    }
                }
                b'\\' => {
                    if let Some(escaped) = text.get(position) {
                        position += 1;
                        Part::Byte(*escaped)
                    } else {
                        is_well_formed = false;
                        break;
                    }
                }
                other => Part::Byte(*other),
            });
        }
        Self {
            parts: is_well_formed.then_some(parts),
            ignore_case,
        }
    }

    /// Follows all ways through the pattern at once, so that no pattern takes long.
    fn matches(&self, text: &[u8]) -> bool {
        let Some(parts) = &self.parts else {
            return false;
        };
        let mut reached = vec![false; parts.len() + 1];
        reached[0] = true;
        skip_empty(parts, &mut reached);
        for byte in text {
            let mut next = vec![false; parts.len() + 1];
            for (position, part) in parts.iter().enumerate() {
                if !reached[position] {
                    continue;
                }
                match part {
                    Part::Deep => next[position] = true,
                    Part::Star => next[position] |= *byte != b'/',
                    _ => next[position + 1] |= self.is_one(part, *byte),
                }
            }
            skip_empty(parts, &mut next);
            if !next.contains(&true) {
                return false;
            }
            reached = next;
        }
        reached[parts.len()]
    }

    fn is_one(&self, part: &Part, byte: u8) -> bool {
        let is_either = |is: &dyn Fn(u8) -> bool| {
            is(byte)
                || self.ignore_case
                    && (is(byte.to_ascii_lowercase()) || is(byte.to_ascii_uppercase()))
        };
        match part {
            Part::Byte(expected) => is_either(&|byte| byte == *expected),
            Part::Any => byte != b'/',
            Part::Class { negated, items } => {
                let is_in = is_either(&|byte| {
                    items.iter().any(|item| match item {
                        Item::Range(first, last) => (*first..=*last).contains(&byte),
                        Item::Named(is_in) => is_in(&byte),
                    })
                });
                byte != b'/' && is_in != *negated
            }
            Part::Star | Part::Deep => false,
        }
    }
}

/// Reaches what stands behind a part that can stand for nothing.
fn skip_empty(parts: &[Part], reached: &mut [bool]) {
    for (position, part) in parts.iter().enumerate() {
        if !reached[position] {
            continue;
        }
        match part {
            Part::Star => reached[position + 1] = true,
            Part::Deep => {
                reached[position + 1] = true;
                // `**/` can stand for no directory at all.
                if matches!(parts.get(position + 1), Some(Part::Byte(b'/'))) {
                    reached[position + 2] = true;
                }
            }
            _ => {}
        }
    }
}

/// The class whose text begins at `start`, behind its bracket, and where the text goes on.
fn class(text: &[u8], start: usize) -> Option<(Part, usize)> {
    let mut position = start;
    let negated = matches!(text.get(position)?, b'!' | b'^');
    if negated {
        position += 1;
    }
    let mut items = Vec::new();
    let first = position;
    loop {
        let mut byte = *text.get(position)?;
        if byte == b']' && position > first {
            return Some((Part::Class { negated, items }, position + 1));
        }
        if byte == b'[' && text.get(position + 1) == Some(&b':') {
            let name_start = position + 2;
            let length = text[name_start..].iter().position(|byte| *byte == b']')?;
            if let Some(name) = text[name_start..name_start + length].strip_suffix(b":") {
                items.push(Item::Named(named(name)?));
                position = name_start + length + 1;
                continue;
            }
        }
        if byte == b'\\' {
            position += 1;
            byte = *text.get(position)?;
        }
        position += 1;
        // The first byte of a range counts on its own, also when the range is empty.
        items.push(Item::Range(byte, byte));
        if text.get(position) == Some(&b'-') && *text.get(position + 1)? != b']' {
            position += 1;
            if text[position] == b'\\' {
                position += 1;
            }
            items.push(Item::Range(byte, *text.get(position)?));
            position += 1;
        }
    }
}

fn named(name: &[u8]) -> Option<fn(&u8) -> bool> {
    Some(match name {
        b"alnum" => u8::is_ascii_alphanumeric,
        b"alpha" => u8::is_ascii_alphabetic,
        b"blank" => |byte| matches!(byte, b' ' | b'\t'),
        b"cntrl" => u8::is_ascii_control,
        b"digit" => u8::is_ascii_digit,
        b"graph" => u8::is_ascii_graphic,
        b"lower" => u8::is_ascii_lowercase,
        b"print" => |byte| matches!(byte, b' '..=b'~'),
        b"punct" => u8::is_ascii_punctuation,
        b"space" => |byte| matches!(byte, b' ' | b'\t'..=b'\r'),
        b"upper" => u8::is_ascii_uppercase,
        b"xdigit" => u8::is_ascii_hexdigit,
        _ => return None,
    })
}
