//! The DNS messages of the name check: the question that asks for a name, and the reading of the
//! answers to it.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

const HEADER_LEN: usize = 12;
const FLAG_RESPONSE: u16 = 0x8000;
const TYPE_A: u16 = 1;
const TYPE_AAAA: u16 = 28;
const CLASS_IN: u16 = 1;
const CLASS_MASK: u16 = 0x7fff;
/// Compression pointers can chain; real messages need a handful of hops at most, so more is a
/// sign of a hostile packet.
const MAX_POINTERS: usize = 16;

/// A question for the A record of `name`, with every other header field zero. The unicast-response
/// bit stays clear: the query comes from an ephemeral port, which makes the responder answer to the
/// sender's address in any case (a legacy unicast query).
pub(crate) fn query(id: u16, name: &str) -> Vec<u8> {
    let mut packet = Vec::with_capacity(HEADER_LEN + name.len() + 6);
    packet.extend_from_slice(&id.to_be_bytes());
    packet.extend_from_slice(&0u16.to_be_bytes());
    packet.extend_from_slice(&1u16.to_be_bytes());
    packet.extend_from_slice(&[0; 6]);
    for label in name.split('.') {
        let length = u8::try_from(label.len()).unwrap_or(u8::MAX);
        packet.push(length);
        packet.extend_from_slice(label.as_bytes());
    }
    packet.push(0);
    packet.extend_from_slice(&TYPE_A.to_be_bytes());
    packet.extend_from_slice(&CLASS_IN.to_be_bytes());
    packet
}

/// The addresses that the answer section of `packet` gives for `name` (compared ignoring ASCII
/// case), when `packet` is a response with this `id`. A packet that is not, or that is malformed
/// anywhere, gives none.
pub(crate) fn answered_addresses(packet: &[u8], id: u16, name: &str) -> Vec<IpAddr> {
    parse_answers(packet, id, name).unwrap_or_default()
}

fn parse_answers(packet: &[u8], id: u16, name: &str) -> Option<Vec<IpAddr>> {
    if read_u16(packet, 0)? != id || read_u16(packet, 2)? & FLAG_RESPONSE == 0 {
        return None;
    }
    let questions = read_u16(packet, 4)?;
    let answers = read_u16(packet, 6)?;

    let mut offset = HEADER_LEN;
    for _ in 0..questions {
        offset = skip_name(packet, offset)? + 4;
    }

    let mut addresses = Vec::new();
    for _ in 0..answers {
        let (labels, after_name) = read_name(packet, offset)?;
        let record_type = read_u16(packet, after_name)?;
        let class = read_u16(packet, after_name + 2)?;
        let data_length = usize::from(read_u16(packet, after_name + 8)?);
        let data_start = after_name + 10;
        let data = packet.get(data_start..data_start.checked_add(data_length)?)?;
        offset = data_start + data_length;

        if class & CLASS_MASK != CLASS_IN || !labels_match(&labels, name) {
            continue;
        }
        match (record_type, data) {
            (TYPE_A, &[a, b, c, d]) => addresses.push(Ipv4Addr::new(a, b, c, d).into()),
            (TYPE_AAAA, data) if data.len() == 16 => {
                let octets: [u8; 16] = data.try_into().ok()?;
                addresses.push(Ipv6Addr::from(octets).into());
            }
            _ => {}
        }
    }
    Some(addresses)
}

fn labels_match(labels: &[&[u8]], name: &str) -> bool {
    let mut expected = name.split('.');
    labels.iter().all(|label| {
        expected
            .next()
            .is_some_and(|e| e.as_bytes().eq_ignore_ascii_case(label))
    }) && expected.next().is_none()
}

fn read_u16(packet: &[u8], offset: usize) -> Option<u16> {
    let bytes = packet.get(offset..offset.checked_add(2)?)?;
    Some(u16::from_be_bytes([bytes[0], bytes[1]]))
}

/// The offset just after the name that starts at `offset`.
fn skip_name(packet: &[u8], offset: usize) -> Option<usize> {
    read_name(packet, offset).map(|(_, end)| end)
}

/// The labels of the name that starts at `offset`, and the offset just after that name in the
/// message (after its first compression pointer, if it has one).
fn read_name(packet: &[u8], offset: usize) -> Option<(Vec<&[u8]>, usize)> {
    let mut labels = Vec::new();
    let mut position = offset;
    let mut end = None;
    let mut pointers = 0;
    loop {
        let length = *packet.get(position)?;
        match length & 0b1100_0000 {
            0 if length == 0 => {
                return Some((labels, end.unwrap_or(position + 1)));
            }
            0 => {
                let start = position + 1;
                labels.push(packet.get(start..start + usize::from(length))?);
                position = start + usize::from(length);
            }
            0b1100_0000 => {
                pointers += 1;
                if pointers > MAX_POINTERS {
                    return None;
                }
                let target = usize::from(u16::from_be_bytes([
                    length & 0b0011_1111,
                    *packet.get(position + 1)?,
                ]));
                end.get_or_insert(position + 2);
                position = target;
            }
            _ => return None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NAME: &str = "workstation.local";
    const ID: u16 = 0x1234;
    const AVAHI_ANSWER: &str = "1234840000010001000000000b776f726b73746174696f6e056c6f63616c0000010001c00c000100010000000a0004c0000292";

    fn hex(text: &str) -> Vec<u8> {
        (0..text.len())
            .step_by(2)
            .map(|at| u8::from_str_radix(&text[at..at + 2], 16).unwrap())
            .collect()
    }

    fn avahi_answer() -> Vec<u8> {
        hex(AVAHI_ANSWER)
    }

    /// A response to the question for [`NAME`] with the given record after it, whose owner name
    /// is `owner`.
    fn response_with(owner: &[u8], record_type: u16, class: u16, data: &[u8]) -> Vec<u8> {
        let mut packet = query(ID, NAME);
        packet[2..4].copy_from_slice(&0x8400u16.to_be_bytes());
        packet[6..8].copy_from_slice(&1u16.to_be_bytes());
        packet.extend_from_slice(owner);
        packet.extend_from_slice(&record_type.to_be_bytes());
        packet.extend_from_slice(&class.to_be_bytes());
        packet.extend_from_slice(&10u32.to_be_bytes());
        packet.extend_from_slice(&u16::try_from(data.len()).unwrap().to_be_bytes());
        packet.extend_from_slice(data);
        packet
    }

    const NONE: [IpAddr; 0] = [];
    const POINTER_TO_QUESTION: &[u8] = &[0xc0, 0x0c];

    #[test]
    fn query_is_the_question_of_the_captured_answer() {
        let expected = hex(&format!(
            "123400000001000000000000{}{}",
            "0b776f726b73746174696f6e056c6f63616c00", "00010001"
        ));
        assert_eq!(query(ID, NAME), expected);
    }

    #[test]
    fn captured_answer_gives_its_address() {
        let expected = vec![IpAddr::from([192, 0, 2, 146])];
        assert_eq!(answered_addresses(&avahi_answer(), ID, NAME), expected);
        assert_eq!(
            answered_addresses(&avahi_answer(), ID, "workstation.LOCAL"),
            expected
        );
    }

    #[test]
    fn answer_for_another_id_or_name_gives_nothing() {
        assert_eq!(answered_addresses(&avahi_answer(), ID + 1, NAME), NONE);
        assert_eq!(answered_addresses(&avahi_answer(), ID, "other.local"), NONE);
        assert_eq!(
            answered_addresses(&avahi_answer(), ID, "workstation.local.x"),
            NONE
        );
        assert_eq!(
            answered_addresses(&avahi_answer(), ID, "workstation.local"),
            NONE
        );
    }

    #[test]
    fn packet_that_is_not_a_response_gives_nothing() {
        let mut packet = avahi_answer();
        packet[2] &= 0x7f;
        assert_eq!(answered_addresses(&packet, ID, NAME), NONE);
    }

    #[test]
    fn cache_flush_bit_is_ignored() {
        let packet = response_with(POINTER_TO_QUESTION, TYPE_A, 0x8001, &[10, 0, 0, 5]);
        assert_eq!(
            answered_addresses(&packet, ID, NAME),
            vec![IpAddr::from([10, 0, 0, 5])]
        );
    }

    #[test]
    fn other_class_is_skipped() {
        let packet = response_with(POINTER_TO_QUESTION, TYPE_A, 3, &[10, 0, 0, 5]);
        assert_eq!(answered_addresses(&packet, ID, NAME), NONE);
    }

    #[test]
    fn aaaa_answer_gives_its_address() {
        let address = Ipv6Addr::new(0xfe80, 0, 0, 0, 1, 2, 3, 4);
        let packet = response_with(POINTER_TO_QUESTION, TYPE_AAAA, 1, &address.octets());
        assert_eq!(
            answered_addresses(&packet, ID, NAME),
            vec![IpAddr::from(address)]
        );
    }

    #[test]
    fn text_and_pointer_answers_are_skipped() {
        let text = response_with(POINTER_TO_QUESTION, 16, 1, b"\x05hello");
        assert_eq!(answered_addresses(&text, ID, NAME), NONE);
        let pointer = response_with(POINTER_TO_QUESTION, 12, 1, POINTER_TO_QUESTION);
        assert_eq!(answered_addresses(&pointer, ID, NAME), NONE);
    }

    #[test]
    fn record_with_a_wrong_data_length_is_skipped() {
        let packet = response_with(POINTER_TO_QUESTION, TYPE_A, 1, &[10, 0, 0]);
        assert_eq!(answered_addresses(&packet, ID, NAME), NONE);
    }

    #[test]
    fn uncompressed_answer_name_is_accepted() {
        let owner = hex("0b776f726b73746174696f6e056c6f63616c00");
        let packet = response_with(&owner, TYPE_A, 1, &[10, 0, 0, 5]);
        assert_eq!(
            answered_addresses(&packet, ID, NAME),
            vec![IpAddr::from([10, 0, 0, 5])]
        );
    }

    #[test]
    fn name_that_ends_in_a_pointer_is_accepted() {
        // "workstation" followed by a pointer to the "local" label of the question.
        let mut owner = hex("0b776f726b73746174696f6e");
        owner.extend_from_slice(&[0xc0, 0x18]);
        let packet = response_with(&owner, TYPE_A, 1, &[10, 0, 0, 5]);
        assert_eq!(
            answered_addresses(&packet, ID, NAME),
            vec![IpAddr::from([10, 0, 0, 5])]
        );
    }

    #[test]
    fn every_truncation_gives_nothing() {
        let packet = avahi_answer();
        for length in 0..packet.len() {
            assert_eq!(
                answered_addresses(&packet[..length], ID, NAME),
                NONE,
                "length {length}"
            );
        }
    }

    #[test]
    fn self_referencing_pointer_gives_nothing() {
        // The answer starts right after the 12-byte header, the 19-byte name and the 4 bytes of
        // type and class of the question.
        let packet = response_with(&[0xc0, 0x23], TYPE_A, 1, &[10, 0, 0, 5]);
        assert_eq!(packet[0x23..0x25], [0xc0, 0x23]);
        assert_eq!(answered_addresses(&packet, ID, NAME), NONE);
    }

    #[test]
    fn pointer_out_of_range_gives_nothing() {
        let packet = response_with(&[0xc0, 0xff], TYPE_A, 1, &[10, 0, 0, 5]);
        assert_eq!(answered_addresses(&packet, ID, NAME), NONE);
        let packet = response_with(&[0xff, 0xff], TYPE_A, 1, &[10, 0, 0, 5]);
        assert_eq!(answered_addresses(&packet, ID, NAME), NONE);
    }

    #[test]
    fn label_with_reserved_length_bits_gives_nothing() {
        let packet = response_with(&[0x40, 0x00], TYPE_A, 1, &[10, 0, 0, 5]);
        assert_eq!(answered_addresses(&packet, ID, NAME), NONE);
    }
}
