//! The bound of one answer.

use serde::Serialize;

/// How many bytes an answer has left.
#[derive(Debug)]
pub struct Budget(usize);

impl Budget {
    pub const fn new(bytes: usize) -> Self {
        Self(bytes)
    }

    /// Takes the bytes of `part`, and of a comma after it; whether there were as many left. Nothing
    /// is taken otherwise.
    pub fn spend(&mut self, part: &impl Serialize) -> bool {
        let left = serde_json::to_vec(part)
            .ok()
            .and_then(|json| self.0.checked_sub(json.len() + 1));
        if let Some(left) = left {
            self.0 = left;
        }
        left.is_some()
    }
}
