//! Finds LG webOS TVs without opening a connection to them.

mod mdns;

use anyhow::{Context, Result, ensure};
use if_addrs::{IfAddr, IfOperStatus};
use socket2::SockRef;
use std::collections::{BTreeMap, BTreeSet};
use std::io::{self, ErrorKind};
use std::net::{IpAddr, Ipv4Addr, SocketAddr, UdpSocket};
use std::time::{Duration, Instant};

const SERVICE: &str = "urn:lge-com:service:webos-second-screen:1";
const REQUEST: &str = "M-SEARCH * HTTP/1.1\r\n\
                       HOST: 239.255.255.250:1900\r\n\
                       MAN: \"ssdp:discover\"\r\n\
                       MX: 1\r\n\
                       ST: urn:lge-com:service:webos-second-screen:1\r\n\r\n";
const SSDP_ROUND: Duration = Duration::from_secs(1); // Matches MX in the request.
/// How many addresses of one network are asked one by one: those of a /24.
const NEAR: u32 = 256;
const MAX_NETWORKS: usize = 4;
const MAX_REPLY_BYTES: usize = 4096;
const MAX_NAME_CHARS: usize = 80;
pub(crate) const FALLBACK_NAME: &str = "LG TV";

/// A TV's display name and the address that answered the search.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FoundTv {
    pub name: String,
    pub address: IpAddr,
}

/// Searches the local IPv4 network for up to `wait`, returning each TV once, sorted by name.
/// A search with no replies returns an empty list.
///
/// Some TVs on Wi-Fi miss everything sent to a group but answer what is sent to
/// them. So when the first round finds nothing, the nearby addresses are asked
/// one by one, with one small packet each.
pub fn tvs(wait: Duration) -> Result<Vec<FoundTv>> {
    let interfaces = active_interfaces().context("listing network interfaces for TV discovery")?;
    ensure!(
        !interfaces.is_empty(),
        "no active IPv4 interface supports multicast TV discovery"
    );
    let near = nearby_addresses(&interfaces);
    let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0))
        .context("opening the UDP socket for TV discovery")?;
    // Packets to absent devices wait in the buffer for a moment. They must neither
    // fill it nor hold up the search.
    let _ = SockRef::from(&socket).set_send_buffer_size(1 << 20);
    socket
        .set_write_timeout(Some(Duration::from_millis(50)))
        .context("setting the send timeout for TV discovery")?;
    let destination = (Ipv4Addr::new(239, 255, 255, 250), 1900);
    search(
        &socket,
        wait,
        |one_by_one| {
            let mut result = Err(io::Error::other("no multicast interface could send"));
            for (address, _) in &interfaces {
                let attempt = SockRef::from(&socket)
                    .set_multicast_if_v4(address)
                    .and_then(|()| {
                        let ssdp = socket.send_to(REQUEST.as_bytes(), destination);
                        // SSDP can still find TVs if the mDNS queries fail.
                        for query in [mdns::CAST_QUERY, mdns::AIRPLAY_QUERY] {
                            let _ = socket.send_to(query, mdns::DESTINATION);
                        }
                        ssdp
                    });
                result = attempt.or(result);
            }
            if one_by_one {
                for &address in &near {
                    let sent = socket.send_to(mdns::AIRPLAY_QUERY, (address, mdns::DESTINATION.1));
                    if sent.is_err_and(|e| {
                        matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut)
                    }) {
                        break;
                    }
                }
            }
            result.map(|_| ())
        },
        |ip| ip.is_private() || ip.is_link_local(),
    )
}

/// The addresses of this computer that can send, each with the length of its network's prefix.
fn active_interfaces() -> io::Result<Vec<(Ipv4Addr, u8)>> {
    Ok(if_addrs::get_if_addrs()?
        .into_iter()
        // Some systems cannot report whether a configured interface can send.
        // Let the socket decide for interfaces with unknown status.
        .filter(|interface| {
            !interface.is_loopback()
                && matches!(
                    interface.oper_status,
                    IfOperStatus::Up | IfOperStatus::Unknown
                )
        })
        .filter_map(|interface| match interface.addr {
            IfAddr::V4(v4) if !v4.ip.is_unspecified() => Some((v4.ip, v4.prefixlen)),
            _ => None,
        })
        .collect())
}

/// The other addresses of the home networks this computer is in. Of a large network
/// only those around the computer.
fn nearby_addresses(interfaces: &[(Ipv4Addr, u8)]) -> BTreeSet<Ipv4Addr> {
    let mut networks = BTreeSet::new();
    for &(ip, prefix) in interfaces {
        // A longer prefix has no room for other devices.
        if ip.is_private() && prefix <= 30 {
            let size = (1 << (32 - u32::from(prefix.max(1)))).min(NEAR);
            networks.insert((ip.to_bits() & !(size - 1), size));
        }
    }
    let mut near: BTreeSet<_> = networks
        .into_iter()
        .take(MAX_NETWORKS)
        // The first and last address stand for the network and for everybody in it.
        .flat_map(|(first, size)| first + 1..first + size - 1)
        .map(Ipv4Addr::from_bits)
        .collect();
    for (own, _) in interfaces {
        near.remove(own);
    }
    near
}

fn search(
    socket: &UdpSocket,
    wait: Duration,
    // Told whether nobody has answered so far, so that a second way is worth trying.
    mut send: impl FnMut(bool) -> io::Result<()>,
    accept_source: impl Fn(Ipv4Addr) -> bool,
) -> Result<Vec<FoundTv>> {
    let start = Instant::now();
    // Receive the whole datagram so Windows can discard oversized replies without a socket error.
    let mut buffer = [0; 65_536];
    let mut replies = BTreeMap::new();
    let mut cast_names = BTreeMap::new();
    let mut airplay_names = BTreeMap::new();
    let mut sent = send(false);
    let interval = (wait / 3).max(SSDP_ROUND);
    for round in 0..3 {
        if round != 0 {
            if start.elapsed() >= wait {
                break;
            }
            sent = send(replies.is_empty()).or(sent);
        }
        let end = if round == 2 {
            wait
        } else {
            start.elapsed().saturating_add(interval).min(wait)
        };
        while let Some(left) = end.checked_sub(start.elapsed()).filter(|d| !d.is_zero()) {
            socket
                .set_read_timeout(Some(left.min(Duration::from_secs(1))))
                .context("setting the receive timeout for TV discovery")?;
            match socket.recv_from(&mut buffer) {
                Ok((len, SocketAddr::V4(source)))
                    if len <= MAX_REPLY_BYTES && sent.is_ok() && accept_source(*source.ip()) =>
                {
                    let packet = &buffer[..len];
                    if let Some(name) = parse_reply(packet) {
                        record_reply(&mut replies, *source.ip(), name);
                    } else if let Some(reply) = mdns::parse(packet) {
                        if let Some(name) = reply.cast_name {
                            cast_names.entry(*source.ip()).or_insert(name);
                        }
                        if let Some(name) = reply.lg_tv {
                            record_reply(&mut replies, *source.ip(), None);
                            airplay_names.entry(*source.ip()).or_insert(name);
                        }
                    }
                }
                Ok(_) => {}
                Err(e)
                    if matches!(
                        e.kind(),
                        ErrorKind::WouldBlock
                            | ErrorKind::TimedOut
                            | ErrorKind::Interrupted
                            // Windows may report an ICMP error from an earlier UDP send.
                            | ErrorKind::ConnectionReset
                    ) => {}
                Err(_) => break,
            }
        }
        // A second TV can answer near the end of the SSDP response window.
        if start.elapsed() >= end
            && !replies.is_empty()
            && replies.iter().all(|(ip, name)| {
                name.is_some() || cast_names.contains_key(ip) || airplay_names.contains_key(ip)
            })
        {
            break;
        }
    }

    sent.context("sending the TV discovery search on any interface")?;
    let mut found: Vec<_> = replies
        .into_iter()
        .map(|(address, name)| FoundTv {
            name: name
                .or_else(|| cast_names.remove(&address))
                .or_else(|| airplay_names.remove(&address))
                .unwrap_or_else(|| FALLBACK_NAME.into()),
            address: address.into(),
        })
        .collect();
    found.sort_unstable_by(|a, b| a.name.cmp(&b.name).then(a.address.cmp(&b.address)));
    Ok(found)
}

fn record_reply(
    replies: &mut BTreeMap<Ipv4Addr, Option<String>>,
    ip: Ipv4Addr,
    name: Option<String>,
) {
    // A repeat may supply a name that was missing the first time.
    let entry = replies.entry(ip).or_default();
    if entry.is_none() {
        *entry = name;
    }
}

// The outer option rejects invalid replies; the inner one allows TVs with no usable name.
fn parse_reply(packet: &[u8]) -> Option<Option<String>> {
    if packet.len() > MAX_REPLY_BYTES {
        return None;
    }
    let (headers, _) = std::str::from_utf8(packet).ok()?.split_once("\r\n\r\n")?;
    let mut lines = headers.split("\r\n");
    let mut status = lines.next()?.splitn(3, ' ');
    if status.next()? != "HTTP/1.1" || status.next()? != "200" {
        return None;
    }

    let mut matched = false;
    let mut name = None;
    for line in lines {
        let (key, value) = line.split_once(':')?;
        if key.is_empty()
            || !key
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"!#$%&'*+-.^`_|~".contains(&b))
            || value.contains(['\r', '\n'])
        {
            return None;
        }
        let value = value.trim_matches([' ', '\t']);
        if key.eq_ignore_ascii_case("ST") {
            if matched || value != SERVICE {
                return None;
            }
            matched = true;
        } else if key.eq_ignore_ascii_case("DLNADeviceName.lge.com") && name.is_none() {
            name = decode_name(value);
        }
    }
    matched.then_some(name)
}

fn decode_name(value: &str) -> Option<String> {
    let mut bytes = value.bytes();
    let mut decoded = Vec::with_capacity(value.len());
    while let Some(byte) = bytes.next() {
        let byte = if byte == b'%' {
            let high = char::from(bytes.next()?).to_digit(16)?;
            let low = char::from(bytes.next()?).to_digit(16)?;
            (high * 16 + low) as u8
        } else {
            byte
        };
        decoded.push(byte);
    }

    clean_name(std::str::from_utf8(&decoded).ok()?)
}

// Keep invisible direction and formatting marks out of device names shown to people.
pub(crate) fn visible_name_char(c: char) -> bool {
    !c.is_control()
        && !matches!(
            c,
            '\u{00ad}'
                | '\u{0600}'..='\u{0605}'
                | '\u{061c}' | '\u{06dd}' | '\u{070f}' | '\u{0890}'..='\u{0891}' | '\u{08e2}'
                | '\u{180e}' | '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}'
                | '\u{2060}'..='\u{206f}' | '\u{feff}' | '\u{fff9}'..='\u{fffb}'
                | '\u{110bd}' | '\u{110cd}' | '\u{13430}'..='\u{1343f}' | '\u{1bca0}'..='\u{1bca3}'
                | '\u{1d173}'..='\u{1d17a}' | '\u{e0001}' | '\u{e0020}'..='\u{e007f}'
        )
}

pub(crate) fn clean_name(value: &str) -> Option<String> {
    let name: String = value
        .chars()
        .filter(|&c| visible_name_char(c))
        .skip_while(|c| c.is_whitespace())
        .take(MAX_NAME_CHARS)
        .collect();
    let name = name.trim_end();
    (!name.is_empty()).then(|| name.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    const UNNAMED_REPLY: &[u8] =
        b"HTTP/1.1 200 OK\r\nST: urn:lge-com:service:webos-second-screen:1\r\n\r\n";

    fn webos_reply(name: &str) -> String {
        format!("HTTP/1.1 200 OK\r\nST: {SERVICE}\r\nDLNADeviceName.lge.com: {name}\r\n\r\n")
    }

    #[test]
    fn a_webos_reply_decodes_the_name_without_regard_to_header_case() {
        let reply = b"HTTP/1.1 200 OK\r\nsT: urn:lge-com:service:webos-second-screen:1\r\n\
                      dlnadevicename.LGE.com: Demo%20%E9%9B%BB%E8%A6%96%20%2B%20TV\r\n\
                      LOCATION: http://192.0.2.1/unused\r\n\r\n";
        assert_eq!(parse_reply(reply), Some(Some("Demo 電視 + TV".into())));
    }

    #[test]
    fn a_different_service_is_ignored_even_if_it_has_an_lg_name() {
        let reply =
            b"HTTP/1.1 200 OK\r\nST: upnp:rootdevice\r\nDLNADeviceName.lge.com: Demo\r\n\r\n";
        assert_eq!(parse_reply(reply), None);
    }

    #[test]
    fn a_reply_without_a_name_still_identifies_a_tv() {
        assert_eq!(parse_reply(UNNAMED_REPLY), Some(None));
    }

    #[test]
    fn broken_percent_encoding_leaves_the_tv_unnamed() {
        for name in ["Demo%", "Demo%A", "Demo%Q0"] {
            assert_eq!(parse_reply(webos_reply(name).as_bytes()), Some(None));
        }
    }

    #[test]
    fn non_utf8_names_are_never_displayed() {
        assert_eq!(parse_reply(webos_reply("Demo%FF").as_bytes()), Some(None));
        let raw = b"HTTP/1.1 200 OK\r\nST: urn:lge-com:service:webos-second-screen:1\r\n\
                    DLNADeviceName.lge.com: Demo\xff\r\n\r\n";
        assert_eq!(parse_reply(raw), None);
    }

    #[test]
    fn long_names_are_cut_at_a_character_boundary() {
        let reply = webos_reply(&"%E9%9B%BB".repeat(90));
        assert_eq!(parse_reply(reply.as_bytes()), Some(Some("電".repeat(80))));
    }

    #[test]
    fn control_characters_are_removed_before_displaying_the_name() {
        let reply = webos_reply("%00%1B%0ADemo%7F%0D%09%20TV%C2%85%E2%80%AE");
        assert_eq!(parse_reply(reply.as_bytes()), Some(Some("Demo TV".into())));
    }

    #[test]
    fn malformed_and_oversized_replies_are_ignored() {
        let reply = webos_reply("Demo");
        assert_eq!(parse_reply(reply.trim_end().as_bytes()), None);
        assert_eq!(parse_reply(reply.replace("200", "404").as_bytes()), None);
        assert_eq!(
            parse_reply(reply.replace("ST:", "ST: other\r\nST:").as_bytes()),
            None
        );
        let oversized = webos_reply(&"X".repeat(MAX_REPLY_BYTES));
        assert_eq!(parse_reply(oversized.as_bytes()), None);
    }

    #[test]
    fn a_loopback_tv_can_answer_a_retry_and_is_listed_only_once() {
        let tv = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        tv.set_read_timeout(Some(Duration::from_secs(4))).unwrap();
        let destination = tv.local_addr().unwrap();
        let stand_in = std::thread::spawn(move || {
            let mut request = [0; 512];
            for _ in 0..2 {
                let (len, _) = tv.recv_from(&mut request).unwrap();
                let request = std::str::from_utf8(&request[..len]).unwrap();
                assert!(request.starts_with("M-SEARCH * HTTP/1.1\r\n"));
                assert!(request.contains("\r\nST: urn:lge-com:service:webos-second-screen:1\r\n"));
            }
            let (_, requester) = tv.recv_from(&mut request).unwrap();
            tv.send_to(UNNAMED_REPLY, requester).unwrap();
            let named = webos_reply("Demo%20TV");
            tv.send_to(named.as_bytes(), requester).unwrap();
            tv.send_to(named.as_bytes(), requester).unwrap();
        });
        let socket = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let found = search(
            &socket,
            Duration::from_secs(3),
            |_| socket.send_to(REQUEST.as_bytes(), destination).map(|_| ()),
            |ip| ip.is_loopback(),
        )
        .unwrap();
        stand_in.join().unwrap();
        assert_eq!(
            found,
            [FoundTv {
                name: "Demo TV".into(),
                address: Ipv4Addr::LOCALHOST.into(),
            }]
        );
    }

    #[test]
    fn a_cast_name_is_joined_to_ssdp_by_ip_even_from_another_port() {
        let ssdp = loopback_socket(Ipv4Addr::LOCALHOST);
        let cast = loopback_socket(Ipv4Addr::LOCALHOST);
        let ssdp_addr = ssdp.local_addr().unwrap();
        let cast_addr = cast.local_addr().unwrap();
        let stand_in = std::thread::spawn(move || {
            let mut request = [0; 512];
            let (len, requester) = cast.recv_from(&mut request).unwrap();
            assert_eq!(&request[..len], mdns::CAST_QUERY);
            cast.send_to(&mdns::tests::txt_reply(b"fn=Demo Cast"), requester)
                .unwrap();
            let (_, requester) = ssdp.recv_from(&mut request).unwrap();
            ssdp.send_to(UNNAMED_REPLY, requester).unwrap();
        });
        let socket = loopback_socket(Ipv4Addr::LOCALHOST);
        let mut rounds = 0;
        let found = search(
            &socket,
            Duration::from_secs(3),
            |_| {
                rounds += 1;
                socket.send_to(REQUEST.as_bytes(), ssdp_addr)?;
                socket.send_to(mdns::CAST_QUERY, cast_addr)?;
                Ok(())
            },
            |ip| ip.is_loopback(),
        )
        .unwrap();
        stand_in.join().unwrap();
        assert_eq!(rounds, 1);
        assert_eq!(
            found,
            [FoundTv {
                name: "Demo Cast".into(),
                address: Ipv4Addr::LOCALHOST.into(),
            }]
        );
    }

    #[test]
    fn a_cast_reply_without_an_ssdp_reply_does_not_list_a_tv() {
        let cast = loopback_socket(Ipv4Addr::LOCALHOST);
        let destination = cast.local_addr().unwrap();
        let stand_in = std::thread::spawn(move || {
            let mut request = [0; 512];
            let (_, requester) = cast.recv_from(&mut request).unwrap();
            cast.send_to(&mdns::tests::txt_reply(b"fn=Demo Cast"), requester)
                .unwrap();
        });
        let socket = loopback_socket(Ipv4Addr::LOCALHOST);
        let found = search(
            &socket,
            Duration::from_millis(500),
            |_| socket.send_to(mdns::CAST_QUERY, destination).map(|_| ()),
            |ip| ip.is_loopback(),
        )
        .unwrap();
        stand_in.join().unwrap();
        assert!(found.is_empty());
    }

    #[test]
    fn a_tv_that_answers_only_when_asked_itself_is_found_by_its_airplay_name() {
        let tv = loopback_socket(Ipv4Addr::LOCALHOST);
        let destination = tv.local_addr().unwrap();
        let stand_in = std::thread::spawn(move || {
            let mut request = [0; 512];
            let (len, requester) = tv.recv_from(&mut request).unwrap();
            assert_eq!(&request[..len], mdns::AIRPLAY_QUERY);
            let reply = mdns::tests::airplay_reply("[LG] webOS TV Demo", "LG");
            tv.send_to(&reply, requester).unwrap();
        });
        let socket = loopback_socket(Ipv4Addr::LOCALHOST);
        let mut rounds = Vec::new();
        let found = search(
            &socket,
            Duration::from_secs(3),
            |one_by_one| {
                rounds.push(one_by_one);
                if one_by_one {
                    socket.send_to(mdns::AIRPLAY_QUERY, destination)?;
                }
                Ok(())
            },
            |ip| ip.is_loopback(),
        )
        .unwrap();
        stand_in.join().unwrap();
        assert_eq!(rounds, [false, true]);
        assert_eq!(
            found,
            [FoundTv {
                name: "[LG] webOS TV Demo".into(),
                address: Ipv4Addr::LOCALHOST.into(),
            }]
        );
    }

    #[test]
    fn only_the_neighbours_in_home_networks_are_asked_one_by_one() {
        let ip = |last| Ipv4Addr::new(192, 168, 7, last);
        // Windows may give one card two addresses in the same network.
        let near = nearby_addresses(&[(ip(9), 24), (ip(8), 32)]);
        assert_eq!(near.len(), 252);
        assert_eq!((near.first(), near.last()), (Some(&ip(1)), Some(&ip(254))));
        assert!(!near.contains(&ip(8)) && !near.contains(&ip(9)));

        let near = nearby_addresses(&[(Ipv4Addr::new(10, 1, 2, 3), 8)]);
        assert_eq!(near.len(), 253);
        assert_eq!(near.first(), Some(&Ipv4Addr::new(10, 1, 2, 1)));

        assert_eq!(nearby_addresses(&[(ip(5), 30)]), [ip(6)].into());
        assert!(nearby_addresses(&[(Ipv4Addr::new(192, 0, 2, 5), 24)]).is_empty());
    }

    #[cfg(target_os = "linux")] // Linux makes the other loopback addresses available by default.
    #[test]
    fn a_named_tv_does_not_hide_a_late_tv_or_give_it_the_wrong_name() {
        let first = loopback_socket(Ipv4Addr::LOCALHOST);
        let second_ip = Ipv4Addr::new(127, 0, 0, 2);
        let second = loopback_socket(second_ip);
        let cast_only = loopback_socket(Ipv4Addr::new(127, 0, 0, 3));
        let destination = first.local_addr().unwrap();
        let stand_in = std::thread::spawn(move || {
            let mut request = [0; 512];
            let (_, requester) = first.recv_from(&mut request).unwrap();
            first
                .send_to(&mdns::tests::txt_reply(b"fn=Cast Name"), requester)
                .unwrap();
            first
                .send_to(webos_reply("Demo%20TV").as_bytes(), requester)
                .unwrap();
            cast_only
                .send_to(&mdns::tests::txt_reply(b"fn=Other Cast"), requester)
                .unwrap();
            std::thread::sleep(Duration::from_millis(600));
            second.send_to(UNNAMED_REPLY, requester).unwrap();
        });
        let socket = loopback_socket(Ipv4Addr::LOCALHOST);
        let found = search(
            &socket,
            Duration::from_millis(1500),
            |_| socket.send_to(REQUEST.as_bytes(), destination).map(|_| ()),
            |ip| ip.is_loopback(),
        )
        .unwrap();
        stand_in.join().unwrap();
        assert_eq!(
            found,
            [
                FoundTv {
                    name: "Demo TV".into(),
                    address: Ipv4Addr::LOCALHOST.into(),
                },
                FoundTv {
                    name: FALLBACK_NAME.into(),
                    address: second_ip.into(),
                },
            ]
        );
    }

    fn loopback_socket(ip: Ipv4Addr) -> UdpSocket {
        let socket = UdpSocket::bind((ip, 0)).unwrap();
        socket
            .set_read_timeout(Some(Duration::from_secs(4)))
            .unwrap();
        socket
    }
}
