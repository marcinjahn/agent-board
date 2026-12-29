//! The drawing attributes a program has set, kept as the parameters it set them with, so that a
//! terminal gets back exactly what the program asked for, in the program's own notation.

use super::sequence::number;

/// What one parameter replaces: setting an attribute again takes the place of its earlier value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Attribute {
    Bold,
    Dim,
    Italic,
    Fraktur,
    Underline,
    UnderlineColour,
    Blink,
    Inverse,
    Hidden,
    Strikethrough,
    Font,
    Proportional,
    Foreground,
    Background,
    Frame,
    Overline,
    Script,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct Attributes(Vec<(Attribute, Vec<u8>)>);

impl Attributes {
    /// Follows the parameters of one `CSI … m`.
    pub(super) fn apply(&mut self, params: &[&[u8]]) {
        let mut rest = params;
        while let Some((&param, tail)) = rest.split_first() {
            let code = number(param).unwrap_or(0);
            let colour_params = match code {
                38 | 48 | 58 if !param.contains(&b':') => {
                    match tail.first().and_then(|kind| number(kind)) {
                        Some(5) => 2,
                        Some(2) => 4,
                        _ => 0,
                    }
                }
                _ => 0,
            };
            let Some((_, after)) = tail.split_at_checked(colour_params) else {
                return;
            };
            self.set(code, &rest[..=colour_params].join(&b';'));
            rest = after;
        }
    }

    fn set(&mut self, code: u16, param: &[u8]) {
        use Attribute as A;
        match code {
            0 => self.0.clear(),
            1 => self.put(A::Bold, param),
            2 => self.put(A::Dim, param),
            3 => self.put(A::Italic, param),
            4 if param == b"4:0" => self.remove(&[A::Underline]),
            4 | 21 => self.put(A::Underline, param),
            5 | 6 => self.put(A::Blink, param),
            7 => self.put(A::Inverse, param),
            8 => self.put(A::Hidden, param),
            9 => self.put(A::Strikethrough, param),
            10 => self.remove(&[A::Font]),
            11..=19 => self.put(A::Font, param),
            20 => self.put(A::Fraktur, param),
            22 => self.remove(&[A::Bold, A::Dim]),
            23 => self.remove(&[A::Italic, A::Fraktur]),
            24 => self.remove(&[A::Underline]),
            25 => self.remove(&[A::Blink]),
            26 => self.put(A::Proportional, param),
            27 => self.remove(&[A::Inverse]),
            28 => self.remove(&[A::Hidden]),
            29 => self.remove(&[A::Strikethrough]),
            30..=38 | 90..=97 => self.put(A::Foreground, param),
            39 => self.remove(&[A::Foreground]),
            40..=48 | 100..=107 => self.put(A::Background, param),
            49 => self.remove(&[A::Background]),
            50 => self.remove(&[A::Proportional]),
            51 | 52 => self.put(A::Frame, param),
            53 => self.put(A::Overline, param),
            54 => self.remove(&[A::Frame]),
            55 => self.remove(&[A::Overline]),
            58 => self.put(A::UnderlineColour, param),
            59 => self.remove(&[A::UnderlineColour]),
            73 | 74 => self.put(A::Script, param),
            75 => self.remove(&[A::Script]),
            _ => {}
        }
    }

    /// The latest value goes last: for a terminal that takes two attributes as one, such as bold
    /// and dim, the order decides.
    fn put(&mut self, attribute: Attribute, param: &[u8]) {
        self.remove(&[attribute]);
        self.0.push((attribute, param.to_vec()));
    }

    fn remove(&mut self, attributes: &[Attribute]) {
        self.0.retain(|(kept, _)| !attributes.contains(kept));
    }

    /// Sets the attributes on a terminal that has none in force. Each gets a sequence of its own,
    /// so that a terminal that does not know one of them still takes the others.
    pub(super) fn write(&self, out: &mut Vec<u8>) {
        for (_, param) in &self.0 {
            out.extend_from_slice(b"\x1b[");
            out.extend_from_slice(param);
            out.push(b'm');
        }
    }
}
