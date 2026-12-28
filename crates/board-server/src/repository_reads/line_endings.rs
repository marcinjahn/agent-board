//! The line ends that `git` compares a working file with.

/// What the attributes and the configuration say of the line ends of a file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum LineEndings {
    AsTheyAre,
    Normalised,
    /// Normalised if the content looks like text and is not stored with other line ends.
    NormalisedForText,
}

impl LineEndings {
    /// From the values of the attributes `text`, `crlf` and `eol`.
    pub fn new(text: &[u8], crlf: &[u8], eol: &[u8], automatic: bool) -> Self {
        // `crlf` is the older name of `text`.
        let text = if text == b"unspecified" { crlf } else { text };
        match text {
            b"unset" => Self::AsTheyAre,
            b"auto" => Self::NormalisedForText,
            b"set" | b"input" => Self::Normalised,
            _ if matches!(eol, b"lf" | b"crlf") => Self::Normalised,
            _ if automatic => Self::NormalisedForText,
            _ => Self::AsTheyAre,
        }
    }
}

pub(super) fn has_crlf(content: &[u8]) -> bool {
    content.windows(2).any(|pair| pair == b"\r\n")
}

pub(super) fn normalised(content: &[u8]) -> Vec<u8> {
    let mut normalised = Vec::with_capacity(content.len());
    for (position, byte) in content.iter().enumerate() {
        if *byte != b'\r' || content.get(position + 1) != Some(&b'\n') {
            normalised.push(*byte);
        }
    }
    normalised
}

/// Whether `git` takes `content` for text.
pub(super) fn is_text(content: &[u8]) -> bool {
    let (mut printable, mut others) = (0_usize, 0_usize);
    for (position, byte) in content.iter().enumerate() {
        match byte {
            0 => return false,
            b'\r' if content.get(position + 1) != Some(&b'\n') => return false,
            b'\r' | b'\n' => {}
            0x08 | b'\t' | 0x1b | 0x0c => printable += 1,
            // The end mark of old text files.
            0x1a if position + 1 == content.len() => {}
            0x7f | ..0x20 => others += 1,
            _ => printable += 1,
        }
    }
    printable >> 7 >= others
}
