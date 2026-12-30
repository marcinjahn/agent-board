//! Text as a component of an address of the page.

use std::fmt::Write as _;

/// As the JavaScript function `encodeURIComponent`, with which the page writes its own addresses.
#[must_use]
pub fn encode(text: &str) -> String {
    let mut encoded = String::with_capacity(text.len());
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || b"-_.!~*'()".contains(&byte) {
            encoded.push(char::from(byte));
        } else {
            let _ = write!(encoded, "%{byte:02X}");
        }
    }
    encoded
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_text_is_written_as_the_page_writes_it() {
        assert_eq!(
            encode("aZ09-_.!~*'()/ #ż"),
            "aZ09-_.!~*'()%2F%20%23%C5%BC"
        );
    }
}
