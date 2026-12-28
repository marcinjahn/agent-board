//! The words of a shell command line, as far as they can be told without parsing the shell.

/// The words of a shell command line, without telling quoted text from the rest.
pub(crate) fn words(line: &str) -> impl Iterator<Item = &str> {
    line.split(|c: char| {
        c.is_whitespace() || matches!(c, '\'' | '"' | ';' | '&' | '|' | '(' | ')' | '`')
    })
    .filter(|word| !word.is_empty())
}

/// Whether `word` is `program`, as it is or as the file name of a path.
pub(crate) fn is_program(word: &str, program: &str) -> bool {
    word == program
        || word
            .rsplit_once('/')
            .is_some_and(|(_, file_name)| file_name == program)
}
