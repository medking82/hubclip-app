//! Reads what a TV says about itself over mDNS: the display name of its Google
//! Cast receiver, and whether its AirPlay receiver is that of an LG webOS TV.

use std::net::Ipv4Addr;

const CAST: &[u8] = b"\x0b_googlecast\x04_tcp\x05local\0";
const AIRPLAY: &[u8] = b"\x08_airplay\x04_tcp\x05local\0";
pub(super) const DESTINATION: (Ipv4Addr, u16) = (Ipv4Addr::new(224, 0, 0, 251), 5353);
// A PTR question with the unicast-response bit set in the IN class.
pub(super) const CAST_QUERY: &[u8] =
    b"\0\0\0\0\0\x01\0\0\0\0\0\0\x0b_googlecast\x04_tcp\x05local\0\0\x0c\x80\x01";
pub(super) const AIRPLAY_QUERY: &[u8] =
    b"\0\0\0\0\0\x01\0\0\0\0\0\0\x08_airplay\x04_tcp\x05local\0\0\x0c\x80\x01";

#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct Reply {
    pub cast_name: Option<String>,
    /// The name of an LG webOS TV. Other makers' AirPlay receivers leave it empty.
    pub lg_tv: Option<String>,
}

pub(super) fn parse(packet: &[u8]) -> Option<Reply> {
    let flags = word(packet, 2)?;
    // Accept complete, successful replies to standard queries.
    if flags & 0xfa0f != 0x8000 {
        return None;
    }
    let questions = word(packet, 4)?;
    let records: usize = [6, 8, 10]
        .into_iter()
        .map(|offset| word(packet, offset).map(usize::from))
        .sum::<Option<usize>>()?;

    let mut offset = 12;
    for _ in 0..questions {
        read_name(packet, &mut offset)?;
        packet.get(offset..offset + 4)?;
        offset += 4;
    }
    let mut reply = Reply::default();
    for _ in 0..records {
        let owner = read_name(packet, &mut offset)?;
        let kind = word(packet, offset)?;
        let class = word(packet, offset + 2)? & 0x7fff;
        let length = usize::from(word(packet, offset + 8)?);
        offset += 10;
        let end = offset + length;
        let data = packet.get(offset..end)?;
        if kind == 12 {
            // Validate PTR names too, even though only TXT supplies a display name.
            read_name(packet, &mut offset)?;
            if offset != end {
                return None;
            }
        } else if kind == 16 && class == 1 {
            if instance(&owner, CAST).is_some() {
                let name = read_txt(data, b"fn")?.and_then(text);
                reply.cast_name = reply.cast_name.or(name);
            } else if let Some(label) = instance(&owner, AIRPLAY) {
                // The TV calls this service "[LG] webOS TV" and its model.
                let lg = read_txt(data, b"manufacturer")? == Some(b"LG");
                let name = text(label).filter(|name| lg && name.contains("webOS TV"));
                reply.lg_tv = reply.lg_tv.or(name);
            }
        }
        offset = end;
    }
    Some(reply)
}

fn word(packet: &[u8], offset: usize) -> Option<u16> {
    Some(u16::from_be_bytes(
        packet.get(offset..offset + 2)?.try_into().ok()?,
    ))
}

// Keep labels in wire format so a literal dot in an instance label stays part of that label.
fn read_name(packet: &[u8], offset: &mut usize) -> Option<Vec<u8>> {
    let mut cursor = *offset;
    let mut resume = None;
    let mut name = Vec::new();
    let mut jumps = 0;
    loop {
        let label = *packet.get(cursor)?;
        match label {
            0 => {
                name.push(0);
                *offset = resume.unwrap_or(cursor + 1);
                return Some(name);
            }
            1..=63 => {
                let end = cursor + 1 + usize::from(label);
                if name.len() + end - cursor >= 255 {
                    return None;
                }
                name.extend_from_slice(packet.get(cursor..end)?);
                cursor = end;
            }
            0xc0..=0xff => {
                let target = usize::from(word(packet, cursor)? & 0x3fff);
                // Pointers refer to earlier labels. Cap hops in case labels lead back to a pointer.
                if target >= cursor || jumps == 16 {
                    return None;
                }
                jumps += 1;
                resume.get_or_insert(cursor + 2);
                cursor = target;
            }
            _ => return None,
        }
    }
}

/// The first label of `owner` if the rest of it is `service`.
fn instance<'a>(owner: &'a [u8], service: &[u8]) -> Option<&'a [u8]> {
    let (&length, rest) = owner.split_first()?;
    let (label, rest) = rest.split_at_checked(usize::from(length))?;
    (!label.is_empty() && rest.eq_ignore_ascii_case(service)).then_some(label)
}

fn text(value: &[u8]) -> Option<String> {
    std::str::from_utf8(value).ok().and_then(super::clean_name)
}

// The outer option rejects malformed TXT data, even after a valid entry.
fn read_txt<'a>(mut data: &'a [u8], key: &[u8]) -> Option<Option<&'a [u8]>> {
    let mut found = None;
    while let Some((&length, rest)) = data.split_first() {
        let (entry, next) = rest.split_at_checked(usize::from(length))?;
        data = next;
        if let Some(at) = entry.iter().position(|&byte| byte == b'=')
            && entry[..at].eq_ignore_ascii_case(key)
        {
            // The first of two entries with one name counts.
            found = found.or(Some(&entry[at + 1..]));
        }
    }
    Some(found)
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    fn append_record(packet: &mut Vec<u8>, owner: &[u8], kind: u16, data: &[u8]) {
        packet.extend_from_slice(owner);
        packet.extend_from_slice(&kind.to_be_bytes());
        packet.extend_from_slice(b"\x80\x01\0\0\0\x78");
        packet.extend_from_slice(&u16::try_from(data.len()).unwrap().to_be_bytes());
        packet.extend_from_slice(data);
    }

    fn reply(instance: &[u8], service: &[u8], entries: &[&[u8]]) -> Vec<u8> {
        let mut packet = b"\0\0\x84\0\0\0\0\x01\0\0\0\0".to_vec();
        let mut owner = vec![u8::try_from(instance.len()).unwrap()];
        owner.extend_from_slice(instance);
        owner.extend_from_slice(service);
        let mut data = Vec::new();
        for entry in entries {
            data.push(u8::try_from(entry.len()).unwrap());
            data.extend_from_slice(entry);
        }
        append_record(&mut packet, &owner, 16, &data);
        packet
    }

    pub(in crate::discover) fn txt_reply(entry: &[u8]) -> Vec<u8> {
        reply(b"instance-id", CAST, &[entry])
    }

    pub(in crate::discover) fn airplay_reply(instance: &str, maker: &str) -> Vec<u8> {
        let maker = format!("manufacturer={maker}");
        reply(
            instance.as_bytes(),
            AIRPLAY,
            &[b"model=Demo", maker.as_bytes(), b"flags"],
        )
    }

    fn parse_name(packet: &[u8]) -> Option<String> {
        parse(packet)?.cast_name
    }

    #[test]
    fn only_the_airplay_receiver_of_an_lg_tv_names_a_tv() {
        let name = "[LG] webOS TV Demo";
        let tv = |packet: &[u8]| parse(packet).unwrap().lg_tv;
        assert_eq!(tv(&airplay_reply(name, "LG")).as_deref(), Some(name));
        assert_eq!(tv(&airplay_reply(name, "Other")), None);
        assert_eq!(tv(&airplay_reply("LG Speaker", "LG")), None);
        assert_eq!(tv(&reply(b"Demo Mac", AIRPLAY, &[b"model=Demo"])), None);
        assert_eq!(
            tv(&reply(name.as_bytes(), CAST, &[b"manufacturer=LG"])),
            None
        );
    }

    fn compressed_reply() -> Vec<u8> {
        let mut packet = b"\0\0\x84\0\0\0\0\x01\0\0\0\x01".to_vec();
        append_record(&mut packet, CAST, 12, b"\x0binstance-id\xc0\x0c");
        // The additional TXT owner points to the instance name in the PTR target.
        append_record(&mut packet, b"\xc0\x2e", 16, b"\x0afn=Demo TV");
        packet
    }

    #[test]
    fn a_cast_txt_reply_uses_the_friendly_name() {
        let packet = txt_reply("fn=\u{202e}  Demo 100% 電視\t ".as_bytes());
        assert_eq!(parse_name(&packet).as_deref(), Some("Demo 100% 電視"));
        let packet = txt_reply(format!("fn={}", "電".repeat(81)).as_bytes());
        assert_eq!(parse_name(&packet), Some("電".repeat(80)));
    }

    #[test]
    fn a_txt_name_can_reference_the_compressed_ptr_target() {
        assert_eq!(parse_name(&compressed_reply()).as_deref(), Some("Demo TV"));
    }

    #[test]
    fn a_pointer_that_returns_to_itself_through_a_label_is_rejected() {
        let mut packet = compressed_reply();
        // The pointer at offset 58 now points to the label immediately before it.
        packet[59] = 46;
        assert_eq!(parse(&packet), None);
    }

    #[test]
    fn a_truncated_record_is_rejected() {
        let packet = compressed_reply();
        for end in 0..packet.len() {
            assert_eq!(parse(&packet[..end]), None);
        }
    }

    #[test]
    fn a_reply_without_fn_does_not_use_the_instance_id() {
        assert_eq!(parse_name(&txt_reply(b"md=Demo Model")), None);
    }

    #[test]
    fn a_non_utf8_friendly_name_is_ignored() {
        assert_eq!(parse_name(&txt_reply(b"fn=Demo\xff")), None);
    }
}
