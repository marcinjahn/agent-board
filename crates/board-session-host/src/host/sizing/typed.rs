//! Telling typed input from the reports a terminal sends on its own when the pointer moves over
//! it or it gains or loses focus.

/// Whether input from a viewer's terminal is typing: false for input that is only focus reports
/// and mouse reports. Those are focus reports (`ESC [ I`, `ESC [ O`) and mouse reports (SGR
/// `ESC [ < b ; x ; y M` or `m`, and the legacy `ESC [ M` followed by three bytes).
#[must_use]
pub fn takes_size(input: &[u8]) -> bool {
    let mut rest = input;
    while !rest.is_empty() {
        match report_length(rest) {
            Some(length) => rest = &rest[length..],
            None => return true,
        }
    }
    false
}

/// Whether input from a desktop viewer's terminal holds a focus-in report (`ESC [ I`) and
/// otherwise only reports, focus or mouse: the terminal gained the focus, with no key typed.
pub(in crate::host) fn reports_focus_in(input: &[u8]) -> bool {
    const FOCUS_IN: &[u8] = b"\x1b[I";
    let mut rest = input;
    let mut focus_in = false;
    while !rest.is_empty() {
        let Some(length) = report_length(rest) else {
            return false;
        };
        focus_in |= rest.starts_with(FOCUS_IN);
        rest = &rest[length..];
    }
    focus_in
}

/// The length of the focus or mouse report `input` starts with.
fn report_length(input: &[u8]) -> Option<usize> {
    const INTRODUCER: usize = 2;
    let body = input.strip_prefix(b"\x1b[")?;
    match body.first()? {
        b'I' | b'O' => Some(INTRODUCER + 1),
        b'M' => (body.len() >= 4).then_some(INTRODUCER + 4),
        b'<' => sgr_mouse_length(&body[1..]).map(|length| INTRODUCER + 1 + length),
        _ => None,
    }
}

/// The length of the `b ; x ; y` parameters and the final `M` or `m` of an SGR mouse report.
fn sgr_mouse_length(input: &[u8]) -> Option<usize> {
    let end = input
        .iter()
        .position(|&byte| byte == b'M' || byte == b'm')?;
    let mut fields = input[..end].split(|&byte| byte == b';');
    let numbers = fields
        .by_ref()
        .take(3)
        .filter(|field| !field.is_empty() && field.iter().all(u8::is_ascii_digit))
        .count();
    (numbers == 3 && fields.next().is_none()).then_some(end + 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    const FOCUS_IN: &[u8] = b"\x1b[I";
    const FOCUS_OUT: &[u8] = b"\x1b[O";
    const SGR_PRESS: &[u8] = b"\x1b[<0;12;5M";
    const SGR_RELEASE: &[u8] = b"\x1b[<0;12;5m";
    const SGR_MOTION: &[u8] = b"\x1b[<35;80;24M";
    const SGR_WHEEL: &[u8] = b"\x1b[<65;1;1M";
    const LEGACY_PRESS: &[u8] = b"\x1b[M ,%";
    const LEGACY_WHEEL: &[u8] = b"\x1b[Ma!!";

    const REPORTS: &[&[u8]] = &[
        FOCUS_IN,
        FOCUS_OUT,
        SGR_PRESS,
        SGR_RELEASE,
        SGR_MOTION,
        SGR_WHEEL,
        LEGACY_PRESS,
        LEGACY_WHEEL,
    ];

    #[test]
    fn a_focus_out_or_mouse_report_takes_nothing() {
        for report in REPORTS.iter().filter(|&&report| report != FOCUS_IN) {
            assert!(!takes_size(report), "{}", report.escape_ascii());
        }
    }

    #[test]
    fn a_focus_in_report_alone_or_with_other_reports_reports_focus_in() {
        for input in [
            FOCUS_IN.to_vec(),
            [FOCUS_IN, FOCUS_IN].concat(),
            [FOCUS_OUT, FOCUS_IN].concat(),
            [FOCUS_IN, SGR_PRESS, LEGACY_WHEEL].concat(),
            [SGR_MOTION, FOCUS_IN].concat(),
            REPORTS.concat(),
        ] {
            assert!(reports_focus_in(&input), "{}", input.escape_ascii());
        }
    }

    #[test]
    fn typed_keys_or_focus_out_alone_report_no_focus_in() {
        for input in [
            &b""[..],
            FOCUS_OUT,
            SGR_PRESS,
            LEGACY_PRESS,
            b"\x1b[I\x1b[",
            b"\x1b[<0;12;5",
            b"a",
            b"\x1b[A",
        ] {
            assert!(!reports_focus_in(input), "{}", input.escape_ascii());
        }
        for input in [[FOCUS_IN, b"a"].concat(), [b"a", FOCUS_IN].concat()] {
            assert!(!reports_focus_in(&input), "{}", input.escape_ascii());
        }
    }

    #[test]
    fn several_reports_together_take_nothing() {
        let reports = REPORTS.concat();

        assert!(!takes_size(&reports));
    }

    #[test]
    fn a_report_with_a_typed_key_takes_the_size() {
        for &report in REPORTS {
            for input in [[report, b"a"].concat(), [b"a", report].concat()] {
                assert!(takes_size(&input), "{}", input.escape_ascii());
            }
        }
    }

    #[test]
    fn typed_keys_take_the_size() {
        for input in [
            &b"a"[..],
            b"\r",
            b"\x1b",
            b"\x1b[A",
            b"\x1b[1;5C",
            b"\x1b[97u",
            b"\x1b[200~pasted\x1b[201~",
        ] {
            assert!(takes_size(input), "{}", input.escape_ascii());
        }
    }

    #[test]
    fn a_malformed_or_cut_report_takes_the_size() {
        for input in [
            &b"\x1b["[..],
            b"\x1b[M ,",
            b"\x1b[<0;12M",
            b"\x1b[<0;12;5;1M",
            b"\x1b[<0;;5M",
            b"\x1b[<0;12;5",
            b"\x1b[<a;12;5M",
        ] {
            assert!(takes_size(input), "{}", input.escape_ascii());
        }
    }

    #[test]
    fn no_input_takes_nothing() {
        assert!(!takes_size(b""));
    }
}
