//! A whole control sequence, taken apart.

/// The number a parameter starts with, before any `:`; `None` for one left empty.
pub(super) fn number(param: &[u8]) -> Option<u16> {
    let digits = param.split(|&byte| byte == b':').next()?;
    if digits.is_empty() {
        return None;
    }
    Some(digits.iter().fold(0_u16, |number, digit| {
        number
            .saturating_mul(10)
            .saturating_add(u16::from(digit.saturating_sub(b'0')))
    }))
}

#[derive(Debug)]
pub(super) struct Csi<'a> {
    /// The private marker, one of `<`, `=`, `>` and `?`.
    pub(super) prefix: Option<u8>,
    pub(super) params: Vec<&'a [u8]>,
    pub(super) intermediates: &'a [u8],
    pub(super) last: u8,
}

impl<'a> Csi<'a> {
    /// Takes apart what follows `ESC [`, the final byte included. `None` for a malformed one, which
    /// terminals ignore.
    pub(super) fn parse(body: &'a [u8]) -> Option<Self> {
        let (&last, body) = body.split_last()?;
        let (prefix, body) = match body.split_first() {
            Some((&prefix @ b'<'..=b'?', rest)) => (Some(prefix), rest),
            _ => (None, body),
        };
        let split = body
            .iter()
            .position(|byte| matches!(byte, b' '..=b'/'))
            .unwrap_or(body.len());
        let (params, intermediates) = body.split_at(split);
        let well_formed = params.iter().all(|byte| matches!(byte, b'0'..=b';'))
            && intermediates.iter().all(|byte| matches!(byte, b' '..=b'/'));
        well_formed.then(|| Self {
            prefix,
            params: params.split(|&byte| byte == b';').collect(),
            intermediates,
            last,
        })
    }

    /// The parameter at `index`, where one left out and 0 both mean the default.
    pub(super) fn param(&self, index: usize) -> Option<u16> {
        self.params
            .get(index)
            .and_then(|param| number(param))
            .filter(|&value| value > 0)
    }

    /// The first parameter as a count or a place, which is 1 by default.
    pub(super) fn count(&self) -> u16 {
        self.param(0).unwrap_or(1)
    }

    /// Every parameter as a number, with 0 for one left out.
    pub(super) fn numbers(&self) -> impl Iterator<Item = u16> {
        self.params.iter().map(|param| number(param).unwrap_or(0))
    }

    pub(super) fn has_params(&self) -> bool {
        self.params.iter().any(|param| !param.is_empty())
    }
}
