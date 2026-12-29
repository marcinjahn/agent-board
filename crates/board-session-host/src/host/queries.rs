//! The query filter: the program's output with its terminal queries removed, for the viewers that
//! must not answer them.
//!
//! A terminal query is a sequence that makes a terminal answer on the program's input. The program
//! must get exactly one set of answers, so only one viewer, the responder, receives the queries;
//! every other viewer gets the same output without them. The filter recognises:
//!
//! - `ENQ`;
//! - the CSI queries: device attributes (`CSI c`, `CSI 0 c`, `CSI > c`, `CSI > 0 c`, `CSI = c`,
//!   `CSI = 0 c`), device status reports (`CSI … n`, `CSI ? … n`), mode reports (`CSI … $ p`,
//!   `CSI ? … $ p`), the kitty keyboard query `CSI ? u`, the terminal version query (`CSI > q`,
//!   `CSI > 0 q`), window reports (`CSI Ps … t` with `Ps` one of 11, 13, 14, 15, 16, 18, 19, 20,
//!   21), terminal parameters (`CSI x`, `CSI 0 x`, `CSI 1 x`) and the key-modifier query
//!   (`CSI ? … m`);
//! - `ESC Z`;
//! - DCS strings whose intermediate and final bytes are `$ q` or `+ q`, whole;
//! - OSC strings whose last `;`-separated field is exactly `?`, whole, terminator included.
//!
//! Everything else passes byte for byte, with one exception that comes after the filter: while the
//! session has a session tag, a desktop viewer with room for a held row is sent its output through
//! [`TagEdge`](crate::tag_edge::TagEdge). APC, PM and SOS strings are followed only so that the
//! bytes inside them are not mistaken for sequences. Only the 7-bit, ESC-introduced forms are
//! recognised: the output is UTF-8, so a byte from the C1 range is part of a character.

use std::mem;

/// The longest CSI, OSC or DCS header held back while it could still be a query. Queries are
/// short; anything longer streams through, which bounds the delay a long hyperlink or clipboard
/// write would otherwise see.
const HELD_LIMIT: usize = 64;

const ENQ: u8 = 0x05;
const BEL: u8 = 0x07;
const CAN: u8 = 0x18;
const SUB: u8 = 0x1a;
const ESC: u8 = 0x1b;
const DEL: u8 = 0x7f;

/// One step of filtered output. Both outputs cover the same stretch of the stream, so a viewer may
/// switch between them from one step to the next without seeing a byte twice or missing one.
#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct Filtered {
    /// The output unchanged, for the responder.
    pub(super) all: Vec<u8>,
    /// The output with the terminal queries removed, for every other viewer.
    pub(super) without_queries: Vec<u8>,
    /// How many primary device attributes queries (`CSI c`, `CSI 0 c`) ended in this step.
    pub(super) device_attributes: usize,
}

impl Filtered {
    fn both(&mut self, bytes: &[u8]) {
        self.all.extend_from_slice(bytes);
        self.without_queries.extend_from_slice(bytes);
    }

    fn responder_only(&mut self, bytes: &[u8]) {
        self.all.extend_from_slice(bytes);
    }
}

/// Splits the program's output, chunk by chunk, into what the responder gets and what every other
/// viewer gets.
///
/// A trailing piece of a chunk that could still turn out to be a query (an incomplete `ESC`, CSI,
/// DCS header or OSC of at most [`HELD_LIMIT`] bytes) is held back and given out with a later
/// chunk; nothing else is delayed. A query DCS is recognised at its final byte, and from there on
/// left out of [`Filtered::without_queries`] as its bytes arrive. No byte is ever reordered,
/// altered or left out of [`Filtered::all`]; only the tag edge of a session with a session tag
/// changes the output, later and for desktop viewers alone.
#[derive(Debug, Default)]
pub(super) struct QueryFilter {
    state: State,
    /// The piece held back while it is classified; it starts with the `ESC` that introduced it.
    held: Vec<u8>,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
enum State {
    #[default]
    Ground,
    /// Holding an `ESC`, and any controls the terminal executes after it.
    Escape,
    /// Holding a CSI that has not reached its final byte.
    Csi,
    /// Holding an OSC that has not reached its terminator.
    Osc,
    /// Holding an OSC followed by `ESC`, which is either its terminator or the start of the next
    /// sequence.
    OscEscape,
    /// Holding a DCS that has not reached the final byte of its header.
    DcsHeader,
    /// Inside a query DCS, which only the responder gets.
    DcsQuery,
    /// Holding an `ESC` inside a query DCS, which is either its terminator or the start of the next
    /// sequence.
    DcsQueryEscape,
    /// Inside an escape or control sequence that is known not to be a query; it ends at the first
    /// byte from `first_final` on.
    Sequence { first_final: u8 },
    /// Inside a string that is known not to be a query: APC, PM, SOS, a DCS that is not a query or
    /// an OSC too long to be one.
    String { ends_at_bell: bool },
}

impl State {
    /// Whether the terminal executes the controls inside the held piece, rather than ignoring them
    /// as part of a string.
    fn executes_controls(self) -> bool {
        matches!(self, Self::Escape | Self::Csi)
    }
}

impl QueryFilter {
    pub(super) fn new() -> Self {
        Self::default()
    }

    /// Filters the next chunk of the program's output.
    pub(super) fn filter(&mut self, chunk: &[u8]) -> Filtered {
        let mut out = Filtered::default();
        let mut rest = chunk;
        while let Some((&byte, tail)) = rest.split_first() {
            if self.state == State::Ground {
                let text = rest
                    .iter()
                    .position(|&byte| byte == ESC || byte == ENQ)
                    .unwrap_or(rest.len());
                if text > 0 {
                    out.both(&rest[..text]);
                    rest = &rest[text..];
                    continue;
                }
            }
            self.advance(byte, &mut out);
            rest = tail;
        }
        out
    }

    /// Gives out whatever is held back, for when the output ends. An unfinished sequence is not a
    /// query: no terminal answers it.
    pub(super) fn flush(&mut self) -> Filtered {
        let mut out = Filtered::default();
        self.release(&mut out);
        self.state = State::Ground;
        out
    }

    fn advance(&mut self, byte: u8, out: &mut Filtered) {
        match self.state {
            State::Ground => match byte {
                ESC => self.begin_escape(),
                ENQ => out.responder_only(&[byte]),
                _ => out.both(&[byte]),
            },
            State::Escape => self.escape(byte, out),
            State::Csi => self.csi(byte, out),
            State::Osc => self.osc(byte, out),
            State::OscEscape => self.osc_escape(byte, out),
            State::DcsHeader => self.dcs_header(byte, out),
            State::DcsQuery => match byte {
                ESC => {
                    self.held.push(byte);
                    self.state = State::DcsQueryEscape;
                }
                CAN | SUB => {
                    out.both(&[byte]);
                    self.state = State::Ground;
                }
                _ => out.responder_only(&[byte]),
            },
            State::DcsQueryEscape => {
                if byte == b'\\' {
                    self.held.push(byte);
                    out.responder_only(&mem::take(&mut self.held));
                    self.state = State::Ground;
                } else {
                    self.state = State::Escape;
                    self.advance(byte, out);
                }
            }
            State::Sequence { first_final } => {
                if self.interrupt(byte, out) {
                    return;
                }
                if byte == ENQ {
                    out.responder_only(&[byte]);
                } else {
                    out.both(&[byte]);
                }
                if byte >= first_final && byte != DEL {
                    self.state = State::Ground;
                }
            }
            State::String { ends_at_bell } => {
                if ends_at_bell && byte == BEL {
                    out.both(&[byte]);
                    self.state = State::Ground;
                } else if !self.interrupt(byte, out) {
                    out.both(&[byte]);
                }
            }
        }
    }

    fn escape(&mut self, byte: u8, out: &mut Filtered) {
        if self.interrupt(byte, out) {
            return;
        }
        self.held.push(byte);
        match byte {
            b'[' => self.state = State::Csi,
            b']' => self.state = State::Osc,
            b'P' => self.state = State::DcsHeader,
            b'Z' => self.finish(true, out),
            b'_' | b'^' | b'X' => {
                self.release(out);
                self.state = State::String {
                    ends_at_bell: false,
                };
            }
            0x20..=0x2f => {
                self.release(out);
                self.state = State::Sequence { first_final: 0x30 };
            }
            0x00..=0x1f | DEL => {}
            _ => self.finish(false, out),
        }
    }

    fn csi(&mut self, byte: u8, out: &mut Filtered) {
        if self.interrupt(byte, out) {
            return;
        }
        self.held.push(byte);
        if matches!(byte, 0x00..=0x3f | DEL) {
            self.release_if_too_long(State::Sequence { first_final: 0x40 }, out);
        } else {
            let csi = ControlFunction::parse(&self.held[2..]);
            if csi
                .as_ref()
                .is_some_and(ControlFunction::asks_for_device_attributes)
            {
                out.device_attributes += 1;
            }
            self.finish(csi.is_some_and(|csi| csi.is_query()), out);
        }
    }

    fn osc(&mut self, byte: u8, out: &mut Filtered) {
        match byte {
            BEL => {
                self.held.push(byte);
                let query = is_osc_query(&self.held[2..self.held.len() - 1]);
                self.finish(query, out);
            }
            ESC => {
                self.held.push(byte);
                self.state = State::OscEscape;
            }
            _ if self.interrupt(byte, out) => {}
            _ => {
                self.held.push(byte);
                self.release_if_too_long(State::String { ends_at_bell: true }, out);
            }
        }
    }

    /// An `ESC` ends an OSC whatever follows it; only `ESC \` belongs to the string.
    fn osc_escape(&mut self, byte: u8, out: &mut Filtered) {
        if byte == b'\\' {
            self.held.push(byte);
            let query = is_osc_query(&self.held[2..self.held.len() - 2]);
            self.finish(query, out);
        } else {
            self.held.pop();
            let query = is_osc_query(&self.held[2..]);
            self.finish(query, out);
            self.begin_escape();
            self.advance(byte, out);
        }
    }

    fn dcs_header(&mut self, byte: u8, out: &mut Filtered) {
        if self.interrupt(byte, out) {
            return;
        }
        self.held.push(byte);
        if matches!(byte, 0x00..=0x3f | DEL) {
            self.release_if_too_long(
                State::String {
                    ends_at_bell: false,
                },
                out,
            );
        } else if ControlFunction::parse(&self.held[2..]).is_some_and(|dcs| dcs.is_dcs_query()) {
            self.drop_query(out);
            self.state = State::DcsQuery;
        } else {
            self.release(out);
            self.state = State::String {
                ends_at_bell: false,
            };
        }
    }

    fn begin_escape(&mut self) {
        self.held.push(ESC);
        self.state = State::Escape;
    }

    /// `ESC` starts a new sequence and `CAN` or `SUB` cancels the current one, wherever they occur
    /// outside a query DCS. Returns whether `byte` was one of them.
    fn interrupt(&mut self, byte: u8, out: &mut Filtered) -> bool {
        match byte {
            ESC => {
                self.release(out);
                self.begin_escape();
                true
            }
            CAN | SUB => {
                self.release(out);
                out.both(&[byte]);
                self.state = State::Ground;
                true
            }
            _ => false,
        }
    }

    /// Ends the held piece, now complete, and returns to the ground state.
    fn finish(&mut self, query: bool, out: &mut Filtered) {
        if query {
            self.drop_query(out);
        } else {
            self.release(out);
        }
        self.state = State::Ground;
    }

    /// Gives out the held piece once it is longer than any query, and goes on in `streaming`.
    fn release_if_too_long(&mut self, streaming: State, out: &mut Filtered) {
        if self.held.len() > HELD_LIMIT {
            self.release(out);
            self.state = streaming;
        }
    }

    /// Gives out the held piece, which is not a query, to every viewer. An `ENQ` the terminal
    /// would execute inside it is still a query.
    fn release(&mut self, out: &mut Filtered) {
        out.all.extend_from_slice(&self.held);
        if self.state.executes_controls() {
            out.without_queries
                .extend(self.held.iter().filter(|&&byte| byte != ENQ));
        } else {
            out.without_queries.extend_from_slice(&self.held);
        }
        self.held.clear();
    }

    /// Gives out the held piece, which is a query, to the responder only. The controls the terminal
    /// executes inside it are not part of the query, so the other viewers still get them.
    fn drop_query(&mut self, out: &mut Filtered) {
        out.all.extend_from_slice(&self.held);
        if self.state.executes_controls() {
            out.without_queries.extend(
                self.held[1..]
                    .iter()
                    .filter(|&&byte| byte < 0x20 && byte != ENQ),
            );
        }
        self.held.clear();
    }
}

/// Whether an OSC payload (between `ESC ]` and the terminator) asks for a value: its last
/// `;`-separated field is `?`.
fn is_osc_query(payload: &[u8]) -> bool {
    payload.rsplit(|&byte| byte == b';').next() == Some(b"?")
}

/// The parts of a CSI, or of a DCS header, after the introducer.
struct ControlFunction {
    prefix: Option<u8>,
    params: Vec<u8>,
    intermediates: Vec<u8>,
    final_byte: u8,
}

impl ControlFunction {
    /// Parses the bytes after the introducer up to and including the final byte. The controls among
    /// them are left out, as the terminal executes or ignores them apart from the sequence. `None`
    /// when the bytes are out of order, which the terminal ignores.
    fn parse(bytes: &[u8]) -> Option<Self> {
        let bytes: Vec<u8> = bytes
            .iter()
            .copied()
            .filter(|&byte| byte >= 0x20 && byte != DEL)
            .collect();
        let (&final_byte, rest) = bytes.split_last()?;
        let (prefix, rest) = match rest.split_first() {
            Some((&marker @ b'<'..=b'?', tail)) => (Some(marker), tail),
            _ => (None, rest),
        };
        let params_end = rest
            .iter()
            .position(|byte| !matches!(byte, b'0'..=b'9' | b';' | b':'))
            .unwrap_or(rest.len());
        let (params, intermediates) = rest.split_at(params_end);
        intermediates
            .iter()
            .all(|byte| (0x20..=0x2f).contains(byte))
            .then(|| Self {
                prefix,
                params: params.to_vec(),
                intermediates: intermediates.to_vec(),
                final_byte,
            })
    }

    fn is_query(&self) -> bool {
        let params = self.params.as_slice();
        match (self.prefix, self.intermediates.as_slice(), self.final_byte) {
            (None | Some(b'>' | b'='), b"", b'c') | (Some(b'>'), b"", b'q') => {
                matches!(params, b"" | b"0")
            }
            (None | Some(b'?'), b"", b'n')
            | (None | Some(b'?'), b"$", b'p')
            | (Some(b'?'), b"", b'm') => true,
            (Some(b'?'), b"", b'u') => params.is_empty(),
            (None, b"", b't') => is_window_report(params),
            (None, b"", b'x') => matches!(params, b"" | b"0" | b"1"),
            _ => false,
        }
    }

    /// Whether this is the primary device attributes query, DA1.
    fn asks_for_device_attributes(&self) -> bool {
        self.prefix.is_none()
            && self.intermediates.is_empty()
            && self.final_byte == b'c'
            && matches!(self.params.as_slice(), b"" | b"0")
    }

    fn is_dcs_query(&self) -> bool {
        matches!(
            (self.intermediates.as_slice(), self.final_byte),
            (b"$" | b"+", b'q')
        )
    }
}

/// Whether the parameters of `CSI … t` ask for a report rather than change the window.
fn is_window_report(params: &[u8]) -> bool {
    let first = params
        .split(|&byte| byte == b';')
        .next()
        .unwrap_or_default();
    std::str::from_utf8(first)
        .ok()
        .and_then(|first| first.parse::<u16>().ok())
        .is_some_and(|operation| matches!(operation, 11 | 13..=16 | 18..=21))
}

#[cfg(test)]
mod tests {
    use super::*;

    const QUERIES: &[&[u8]] = &[
        b"\x05",
        b"\x1b[c",
        b"\x1b[0c",
        b"\x1b[>c",
        b"\x1b[>0c",
        b"\x1b[=c",
        b"\x1b[=0c",
        b"\x1b[5n",
        b"\x1b[6n",
        b"\x1b[n",
        b"\x1b[?6n",
        b"\x1b[?15n",
        b"\x1b[?996n",
        b"\x1b[2$p",
        b"\x1b[?2004$p",
        b"\x1b[?u",
        b"\x1b[>q",
        b"\x1b[>0q",
        b"\x1b[11t",
        b"\x1b[13t",
        b"\x1b[13;2t",
        b"\x1b[14t",
        b"\x1b[14;2t",
        b"\x1b[15t",
        b"\x1b[16t",
        b"\x1b[18t",
        b"\x1b[19t",
        b"\x1b[20t",
        b"\x1b[21t",
        b"\x1b[x",
        b"\x1b[0x",
        b"\x1b[1x",
        b"\x1b[?4m",
        b"\x1b[?m",
        b"\x1bZ",
        b"\x1bP$qm\x1b\\",
        b"\x1bP$q\"p\x1b\\",
        b"\x1bP+q544e\x1b\\",
        b"\x1bP+q544e;636f6c6f7273\x1b\\",
        b"\x1b]4;1;?\x07",
        b"\x1b]4;1;?\x1b\\",
        b"\x1b]5;0;?\x07",
        b"\x1b]10;?\x07",
        b"\x1b]11;?\x1b\\",
        b"\x1b]12;?\x07",
        b"\x1b]13;?\x07",
        b"\x1b]14;?\x07",
        b"\x1b]15;?\x07",
        b"\x1b]16;?\x07",
        b"\x1b]17;?\x07",
        b"\x1b]18;?\x07",
        b"\x1b]19;?\x07",
        b"\x1b]52;c;?\x07",
        b"\x1b]52;;?\x1b\\",
        b"\x1b]777;anything;?\x07",
    ];

    const NEAR_MISSES: &[&[u8]] = &[
        b"\x1b[>1n",
        b"\x1b[>4n",
        b"\x1b[8;24;80t",
        b"\x1b[22t",
        b"\x1b[22;0t",
        b"\x1b[23t",
        b"\x1b[1t",
        b"\x1b[12t",
        b"\x1b[?2004h",
        b"\x1b[=5u",
        b"\x1b[>1u",
        b"\x1b[<u",
        b"\x1b[?1u",
        b"\x1b[1c",
        b"\x1b[>1c",
        b"\x1b[?c",
        b"\x1b[>1q",
        b"\x1b[2 q",
        b"\x1b[2x",
        b"\x1b[>4;2m",
        b"\x1b[>4m",
        b"\x1b[1;31m",
        b"\x1b[2p",
        b"\x1b[!p",
        b"\x1b[6#n",
        b"\x1b]52;c;aGVsbG8=\x07",
        b"\x1b]11;rgb:1e1e/1e1e/2e2e\x1b\\",
        b"\x1b]8;;https://example.com/a?b=c\x1b\\",
        b"\x1b]8;;\x1b\\",
        b"\x1b]2;a title?\x07",
        b"\x1b]2;?x\x07",
        b"\x1bPq#0;2;0;0;0#0~~@@vv@@~~$-\x1b\\",
        b"\x1bP1$r0m\x1b\\",
        b"\x1bPq\x1b\\",
        b"\x1b_Gi=1;[c[6n[>q\x05\x1b\\",
        b"\x1b_Gi=31,s=1,v=1,a=q,t=d,f=24;AAAA\x1b\\",
        b"\x1b^[c[6n\x1b\\",
        b"\x1bX[>c\x05\x1b\\",
        b"\x1b(B",
        b"\x1b#8",
        b"\x1b7",
        b"\x1b8",
        b"\x1b=",
        b"\x1b>",
        b"\x1bc",
        b"\x1b\\",
        b"plain [c [6n ]11;? text",
    ];

    fn filtered_whole(stream: &[u8]) -> Filtered {
        filtered_in_chunks(&[stream])
    }

    fn filtered_in_chunks(chunks: &[&[u8]]) -> Filtered {
        let mut filter = QueryFilter::new();
        let mut out = Filtered::default();
        for chunk in chunks {
            append(&mut out, filter.filter(chunk));
        }
        append(&mut out, filter.flush());
        out
    }

    fn append(out: &mut Filtered, step: Filtered) {
        out.all.extend(step.all);
        out.without_queries.extend(step.without_queries);
        out.device_attributes += step.device_attributes;
    }

    /// A stream of every query and every near miss, interleaved with text, as segments that know
    /// whether they are queries.
    fn segments() -> Vec<(&'static [u8], bool)> {
        let mut segments = Vec::new();
        for query in QUERIES {
            segments.push((&b"t\xc3\xa9xt "[..], false));
            segments.push((*query, true));
        }
        for near_miss in NEAR_MISSES {
            segments.push((&b"\xe2\x9c\x93 "[..], false));
            segments.push((*near_miss, false));
        }
        segments.push((b" end", false));
        segments
    }

    fn concatenated(segments: &[(&[u8], bool)]) -> Vec<u8> {
        segments
            .iter()
            .flat_map(|(bytes, _)| *bytes)
            .copied()
            .collect()
    }

    /// What the other viewers should have got once the first `position` bytes of the stream are
    /// given out.
    fn without_queries_up_to(segments: &[(&[u8], bool)], position: usize) -> Vec<u8> {
        let mut expected = Vec::new();
        let mut start = 0;
        for (bytes, query) in segments {
            let end = (start + bytes.len()).min(position.max(start));
            if !query {
                expected.extend_from_slice(&bytes[..end - start]);
            }
            start += bytes.len();
        }
        expected
    }

    fn stream() -> (Vec<u8>, Vec<u8>) {
        let segments = segments();
        let stream = concatenated(&segments);
        let expected = without_queries_up_to(&segments, stream.len());
        (stream, expected)
    }

    fn surrounded(sequence: &[u8]) -> Vec<u8> {
        [b"before ", sequence, b" after"].concat()
    }

    #[test]
    fn every_query_is_kept_for_the_responder_and_removed_for_the_others() {
        for query in QUERIES {
            let out = filtered_whole(&surrounded(query));

            assert_eq!(out.all, surrounded(query), "{query:?}");
            assert_eq!(out.without_queries, b"before  after", "{query:?}");
        }
    }

    #[test]
    fn near_misses_pass_to_everyone() {
        for near_miss in NEAR_MISSES {
            let out = filtered_whole(&surrounded(near_miss));

            assert_eq!(out.all, surrounded(near_miss), "{near_miss:?}");
            assert_eq!(out.without_queries, surrounded(near_miss), "{near_miss:?}");
        }
    }

    #[test]
    fn a_stream_of_every_query_and_near_miss_is_filtered_as_a_whole() {
        let (stream, expected) = stream();

        let out = filtered_whole(&stream);

        assert_eq!(out.all, stream);
        assert_eq!(out.without_queries, expected);
    }

    #[test]
    fn a_stream_split_at_any_position_gives_the_same_output() {
        let (stream, _) = stream();
        let whole = filtered_whole(&stream);

        for split in 0..=stream.len() {
            let out = filtered_in_chunks(&[&stream[..split], &stream[split..]]);

            assert_eq!(out, whole, "split at {split}");
        }
    }

    #[test]
    fn a_stream_fed_byte_by_byte_gives_the_same_output() {
        let (stream, _) = stream();
        let chunks: Vec<&[u8]> = stream.chunks(1).collect();

        let out = filtered_in_chunks(&chunks);

        assert_eq!(out, filtered_whole(&stream));
    }

    #[test]
    fn both_outputs_end_at_the_same_stream_position_after_every_chunk() {
        let segments = segments();
        let stream = concatenated(&segments);

        for size in 1..=9 {
            let mut filter = QueryFilter::new();
            let mut out = Filtered::default();
            for chunk in stream.chunks(size) {
                append(&mut out, filter.filter(chunk));

                assert!(stream.starts_with(&out.all), "chunks of {size}");
                assert_eq!(
                    out.without_queries,
                    without_queries_up_to(&segments, out.all.len()),
                    "chunks of {size}, at {}",
                    out.all.len()
                );
            }
            append(&mut out, filter.flush());
            assert_eq!(out.all, stream, "chunks of {size}");
        }
    }

    #[test]
    fn each_primary_device_attributes_query_is_counted_once_wherever_it_is_split() {
        for query in [b"\x1b[c".as_slice(), b"\x1b[0c"] {
            let stream = surrounded(query);
            for position in 0..=stream.len() {
                let (start, end) = stream.split_at(position);
                assert_eq!(
                    filtered_in_chunks(&[start, end]).device_attributes,
                    1,
                    "{} split at {position}",
                    query.escape_ascii()
                );
            }
        }
        assert_eq!(filtered_whole(b"\x1b[c\x1b[0c").device_attributes, 2);
    }

    #[test]
    fn no_other_sequence_counts_as_a_primary_device_attributes_query() {
        for other in [
            b"\x1b[>c".as_slice(),
            b"\x1b[=c",
            b"\x1b[?1;2c",
            b"\x1b[1c",
            b"\x1b[6n",
            b"\x1bZ",
            b"\x1bc",
            b"\x1b_[c\x1b\\",
        ] {
            let counted = filtered_whole(&surrounded(other)).device_attributes;
            assert_eq!(counted, 0, "{}", other.escape_ascii());
        }
    }

    #[test]
    fn a_partial_query_is_held_back_from_both_outputs_until_it_is_complete() {
        let mut filter = QueryFilter::new();

        let first = filter.filter(b"ab\x1b[6");
        let second = filter.filter(b"ncd");

        assert_eq!(first.all, b"ab");
        assert_eq!(first.without_queries, b"ab");
        assert_eq!(second.all, b"\x1b[6ncd");
        assert_eq!(second.without_queries, b"cd");
    }

    #[test]
    fn a_query_dcs_is_left_out_as_it_streams_once_its_header_is_complete() {
        let mut filter = QueryFilter::new();

        let header = filter.filter(b"a\x1bP+q");
        let payload = filter.filter(b"544e");
        let end = filter.filter(b"\x1b\\b");

        assert_eq!(header.all, b"a\x1bP+q");
        assert_eq!(header.without_queries, b"a");
        assert_eq!(payload.all, b"544e");
        assert_eq!(payload.without_queries, b"");
        assert_eq!(end.all, b"\x1b\\b");
        assert_eq!(end.without_queries, b"b");
    }

    #[test]
    fn a_dcs_that_is_not_a_query_streams_once_its_header_is_complete() {
        let mut filter = QueryFilter::new();

        let header = filter.filter(b"\x1bPq");
        let payload = filter.filter(b"#0~~");

        assert_eq!(header.without_queries, b"\x1bPq");
        assert_eq!(payload.without_queries, b"#0~~");
    }

    #[test]
    fn apc_pm_and_sos_strings_stream_without_being_held() {
        for introducer in [&b"\x1b_"[..], b"\x1b^", b"\x1bX"] {
            let mut filter = QueryFilter::new();

            let start = filter.filter(introducer);
            let payload = filter.filter(b"Gi=1;[c");

            assert_eq!(start.without_queries, introducer);
            assert_eq!(payload.without_queries, b"Gi=1;[c");
        }
    }

    #[test]
    fn an_osc_longer_than_the_limit_is_released_before_its_end() {
        let osc = [&b"\x1b]52;c;"[..], &[b'A'; 100]].concat();
        let mut filter = QueryFilter::new();

        let out = filter.filter(&osc);
        let end = filter.filter(b"\x07after");

        assert_eq!(out.all, osc);
        assert_eq!(out.without_queries, osc);
        assert_eq!(end.without_queries, b"\x07after");
    }

    #[test]
    fn an_osc_at_the_limit_is_still_held() {
        let osc = [&b"\x1b]11;"[..], &[b'x'; HELD_LIMIT - 5]].concat();
        let mut filter = QueryFilter::new();

        let out = filter.filter(&osc);

        assert_eq!(osc.len(), HELD_LIMIT);
        assert_eq!(out, Filtered::default());
    }

    #[test]
    fn a_csi_longer_than_the_limit_is_released_before_its_end() {
        let csi = [&b"\x1b["[..], &b"1;".repeat(40)].concat();
        let mut filter = QueryFilter::new();

        let out = filter.filter(&csi);
        let end = filter.filter(b"n after");

        assert_eq!(out.all, csi);
        assert_eq!(out.without_queries, csi);
        assert_eq!(end.without_queries, b"n after");
    }

    #[test]
    fn a_long_osc_query_is_released_as_it_streams_and_kept_for_everyone() {
        let osc = [&b"\x1b]777;"[..], &[b'x'; 80], b";?\x07"].concat();

        let out = filtered_whole(&osc);

        assert_eq!(out.without_queries, osc);
    }

    #[test]
    fn utf8_text_around_queries_passes_unaltered() {
        let stream = "zażółć ✓ 日本\x1b[6n🙂 gęślą\x05jaźń\x1b]11;?\x07ü".as_bytes();

        let out = filtered_whole(stream);

        assert_eq!(out.all, stream);
        assert_eq!(
            String::from_utf8(out.without_queries).as_deref(),
            Ok("zażółć ✓ 日本🙂 gęśląjaźńü")
        );
    }

    #[test]
    fn a_held_piece_is_given_out_to_everyone_on_flush() {
        let mut filter = QueryFilter::new();

        let out = filter.filter(b"a\x1b]11;");
        let flushed = filter.flush();

        assert_eq!(out.all, b"a");
        assert_eq!(flushed.all, b"\x1b]11;");
        assert_eq!(flushed.without_queries, b"\x1b]11;");
    }

    #[test]
    fn a_flushed_filter_starts_afresh() {
        let mut filter = QueryFilter::new();
        filter.filter(b"\x1bP$q");
        filter.flush();

        let out = filter.filter(b"x");

        assert_eq!(out.without_queries, b"x");
    }

    #[test]
    fn an_osc_query_ended_by_another_sequence_is_still_removed() {
        let out = filtered_whole(b"\x1b]10;?\x1b[1m");

        assert_eq!(out.without_queries, b"\x1b[1m");
    }

    #[test]
    fn a_query_dcs_ended_by_another_sequence_is_removed_up_to_it() {
        let out = filtered_whole(b"\x1bP$qm\x1b[1mx");

        assert_eq!(out.without_queries, b"\x1b[1mx");
    }

    #[test]
    fn a_cancelled_sequence_is_not_a_query() {
        for (stream, expected) in [
            (&b"\x1b[6\x18n"[..], &b"\x1b[6\x18n"[..]),
            (b"\x1b]11;\x1a?\x07", b"\x1b]11;\x1a?\x07"),
            (b"\x1bP$q\x18m", b"\x18m"),
        ] {
            let out = filtered_whole(stream);

            assert_eq!(out.all, stream);
            assert_eq!(out.without_queries, expected, "{stream:?}");
        }
    }

    #[test]
    fn a_new_escape_abandons_the_unfinished_one() {
        let out = filtered_whole(b"\x1b[6\x1b[6n\x1b\x1bZ");

        assert_eq!(out.without_queries, b"\x1b[6\x1b");
    }

    #[test]
    fn controls_inside_a_query_csi_still_reach_the_other_viewers() {
        let out = filtered_whole(b"\x1b[6\rn");

        assert_eq!(out.without_queries, b"\r");
    }

    #[test]
    fn an_enq_inside_a_sequence_is_removed_and_the_sequence_kept() {
        let out = filtered_whole(b"\x1b[3\x05m\x1b(\x05B");

        assert_eq!(out.without_queries, b"\x1b[3m\x1b(B");
    }

    #[test]
    fn look_alikes_inside_strings_are_not_queries() {
        for stream in [
            &b"\x1b]2;[c [6n \x05\x07"[..],
            b"\x1bPq[c\x05\x1b\\",
            b"\x1b_[?u[>q\x1b\\",
        ] {
            let out = filtered_whole(stream);

            assert_eq!(out.without_queries, stream, "{stream:?}");
        }
    }

    /// A deterministic generator, so that the generated cases are the same on every run.
    struct Generator(u64);

    impl Generator {
        fn next(&mut self) -> u64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            self.0
        }

        fn below(&mut self, bound: usize) -> usize {
            usize::try_from(self.next() % u64::try_from(bound).unwrap()).unwrap()
        }
    }

    /// Streams built from pieces of sequences and of text, so that sequences are cut, nested and
    /// interrupted in many ways.
    fn generated_streams() -> Vec<Vec<u8>> {
        const PIECES: &[&[u8]] = &[
            b"\x1b",
            b"[",
            b"]",
            b"P",
            b"_",
            b"Z",
            b"\\",
            b"\x07",
            b"\x05",
            b"\x18",
            b"\r",
            b"?",
            b";",
            b"$",
            b"+",
            b">",
            b"=",
            b"0",
            b"6",
            b"1",
            b"c",
            b"n",
            b"q",
            b"t",
            b"u",
            b"m",
            b"p",
            b"x",
            b"a",
            b"\xc3\xa9",
            b"\xe2\x9c\x93",
        ];
        let mut generator = Generator(0x9e37_79b9_7f4a_7c15);
        (0..300)
            .map(|_| {
                let length = generator.below(60);
                (0..length)
                    .flat_map(|_| {
                        let piece = if generator.below(4) == 0 {
                            QUERIES[generator.below(QUERIES.len())]
                        } else {
                            PIECES[generator.below(PIECES.len())]
                        };
                        piece.iter().copied()
                    })
                    .collect()
            })
            .collect()
    }

    fn is_subsequence(short: &[u8], long: &[u8]) -> bool {
        let mut long = long.iter();
        short.iter().all(|byte| long.any(|other| other == byte))
    }

    #[test]
    fn generated_streams_keep_every_byte_for_the_responder_whatever_the_chunks() {
        let mut generator = Generator(0x2545_f491_4f6c_dd1d);
        for stream in generated_streams() {
            let whole = filtered_whole(&stream);
            let mut chunks = Vec::new();
            let mut rest = &stream[..];
            while !rest.is_empty() {
                let (chunk, tail) = rest.split_at(1 + generator.below(rest.len()));
                chunks.push(chunk);
                rest = tail;
            }

            let out = filtered_in_chunks(&chunks);

            assert_eq!(whole.all, stream, "{stream:?}");
            assert!(
                is_subsequence(&whole.without_queries, &whole.all),
                "{stream:?}"
            );
            assert_eq!(out, whole, "{stream:?} in {chunks:?}");
        }
    }

    #[test]
    fn generated_streams_hold_back_no_more_than_the_limit() {
        let mut generator = Generator(0x0123_4567_89ab_cdef);
        for stream in generated_streams() {
            let mut filter = QueryFilter::new();
            let mut fed = 0;
            let mut given_out = 0;
            for chunk in stream.chunks(1 + generator.below(8)) {
                fed += chunk.len();
                given_out += filter.filter(chunk).all.len();

                assert_eq!(given_out + filter.held.len(), fed, "{stream:?}");
                assert!(filter.held.len() <= HELD_LIMIT + 1, "{stream:?}");
            }
        }
    }
}
