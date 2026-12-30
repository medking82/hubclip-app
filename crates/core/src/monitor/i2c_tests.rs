use super::*;
use ddc::commands::SaveCurrentSettings;
use std::collections::VecDeque;

const INPUT_REPLY: [u8; 11] = [0x6e, 0x88, 2, 0, 0x60, 0, 0, 0x1b, 0, 0x11, 0xde];

#[derive(Default)]
pub(in crate::monitor) struct Device {
    pub(in crate::monitor) addresses: Vec<(u16, bool)>,
    pub(in crate::monitor) writes: Vec<Vec<u8>>,
    pub(in crate::monitor) reads: Vec<usize>,
    replies: VecDeque<Vec<u8>>,
    pub(in crate::monitor) read_error: Option<io::ErrorKind>,
    endless: bool,
}

#[cfg(target_os = "linux")]
impl Device {
    pub(in crate::monitor) fn replying(bytes: &[u8]) -> Self {
        Self {
            replies: [bytes.to_vec()].into(),
            ..Self::default()
        }
    }
}

impl Master for Device {
    type Error = io::Error;
}

impl Address for Device {
    fn set_slave_address(&mut self, addr: u16, tenbit: bool) -> io::Result<()> {
        self.addresses.push((addr, tenbit));
        Ok(())
    }
}

impl ReadWrite for Device {
    fn i2c_write(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.writes.push(bytes.to_vec());
        Ok(())
    }

    fn i2c_read(&mut self, bytes: &mut [u8]) -> io::Result<usize> {
        self.reads.push(bytes.len());
        if let Some(kind) = self.read_error {
            return Err(kind.into());
        }
        let reply = if self.endless {
            let sent = self.writes.last().unwrap();
            assert_eq!(sent[2], 0xf3);
            let offset = u16::from_be_bytes([sent[3], sent[4]]);
            capabilities_reply(offset, &[b'x'; 32])
        } else {
            self.replies.pop_front().unwrap()
        };
        bytes[..reply.len()].copy_from_slice(&reply);
        Ok(reply.len())
    }
}

fn capabilities_reply(offset: u16, data: &[u8]) -> Vec<u8> {
    let [high, low] = offset.to_be_bytes();
    let mut reply = vec![0x6e, 0x80 | (3 + data.len()) as u8, 0xe3, high, low];
    reply.extend_from_slice(data);
    reply.push(reply[1..].iter().fold(0x3e, |sum, byte| sum ^ byte));
    reply
}

#[test]
fn reading_returns_the_current_input_and_writing_sends_only_input_select() {
    let mut connection = Connection::new(Device {
        replies: [INPUT_REPLY.to_vec()].into(),
        ..Device::default()
    });
    assert_eq!(connection.read_input().unwrap(), 0x11);
    connection.write_input(0x12).unwrap();
    let device = &connection.0.inner_ref().0;
    assert_eq!(device.addresses, [(0x37, false), (0x37, false)]);
    assert_eq!(
        device.writes,
        [
            vec![0x51, 0x82, 0x01, 0x60, 0xdc],
            vec![0x51, 0x84, 0x03, 0x60, 0, 0x12, 0xca],
        ]
    );
}

#[test]
fn capabilities_are_collected_until_an_empty_fragment() {
    let mut connection = Connection::new(Device {
        replies: [
            capabilities_reply(0, b"(vcp("),
            capabilities_reply(5, b"60))"),
            capabilities_reply(9, b""),
        ]
        .into(),
        ..Device::default()
    });
    assert_eq!(connection.capabilities().unwrap(), b"(vcp(60))");
    assert_eq!(
        connection.0.inner_ref().0.writes,
        [
            vec![0x51, 0x83, 0xf3, 0, 0, 0x4f],
            vec![0x51, 0x83, 0xf3, 0, 5, 0x4a],
            vec![0x51, 0x83, 0xf3, 0, 9, 0x46],
        ]
    );
}

#[test]
fn a_full_read_buffer_can_hold_a_shorter_capabilities_reply() {
    let mut data = capabilities_reply(0, b"abc");
    let mut end = capabilities_reply(3, b"");
    // IOAVServiceReadI2C returns the full buffer with no byte count.
    data.resize(38, 0xff);
    end.resize(38, 0xff);
    let mut connection = Connection::new(Device {
        replies: [data, end].into(),
        ..Device::default()
    });
    assert_eq!(connection.capabilities().unwrap(), b"abc");
}

#[test]
fn endless_capabilities_stop_at_the_size_limit() {
    let mut connection = Connection::new(Device {
        endless: true,
        ..Device::default()
    });
    let error = connection.capabilities().unwrap_err();
    assert_eq!(error.downcast_ref::<Error>(), Some(&Error::NoAnswer));
    assert!(format!("{error:#}").contains("exceed 4096 bytes"));
    assert_eq!(connection.0.inner_ref().0.writes.len(), 129);
}

#[test]
fn unsupported_input_select_is_a_valid_answer() {
    let mut connection = Connection::new(Device {
        replies: [vec![0x6e, 0x88, 2, 1, 0x60, 0, 0, 0, 0, 0, 0xd5]].into(),
        ..Device::default()
    });
    let error = connection.read_input().unwrap_err();
    assert_eq!(error.downcast_ref::<Error>(), None);
    assert!(error.to_string().contains("Unsupported VCP code"));
}

#[test]
fn malformed_or_empty_replies_report_no_answer() {
    let mut bad_checksum = INPUT_REPLY;
    bad_checksum[10] ^= 1;
    let mut too_long = INPUT_REPLY;
    too_long[1] = 0x89;
    let mut wrong_code = INPUT_REPLY;
    wrong_code[4] ^= 1;
    wrong_code[10] ^= 1;
    for reply in [
        bad_checksum.to_vec(),
        vec![],
        too_long.to_vec(),
        wrong_code.to_vec(),
    ] {
        let mut connection = Connection::new(Device {
            replies: [reply].into(),
            ..Device::default()
        });
        let error = connection.read_input().unwrap_err();
        assert_eq!(error.downcast_ref::<Error>(), Some(&Error::NoAnswer));
    }
}

#[test]
fn the_offset_is_separate_and_the_checksum_stays_with_the_data() {
    for data in [
        &[0x82, 0x01, 0x60, 0xdc][..],
        &[0x84, 0x03, 0x60, 0, 0x12, 0xca],
        &[0x83, 0xf3, 0, 5, 0x4a],
    ] {
        let packet = [&[0x51], data].concat();
        assert_eq!(split_packet(&packet).unwrap(), (0x51, data));
        for end in 0..packet.len() {
            assert!(split_packet(&packet[..end]).is_err());
        }
    }
    for bad in [
        &[0x50, 0x82, 0x01, 0x60, 0xdd][..],
        &[0x51, 0x82, 0x01, 0x60, 0xdd],
        &[0x51, 0x82, 0x01, 0x60, 0xdc, 0],
    ] {
        assert!(split_packet(bad).is_err());
    }
}

#[test]
fn forbidden_addresses_and_commands_never_reach_the_bus() {
    let mut connection = Connection::new(Device::default());
    for (address, tenbit) in [(0x50, false), (0xb7, false), (0x37, true)] {
        assert!(
            connection
                .0
                .inner_mut()
                .set_slave_address(address, tenbit)
                .is_err()
        );
    }
    assert!(connection.0.inner_ref().0.addresses.is_empty());

    assert!(connection.0.get_vcp_feature(0x10).is_err());
    assert!(connection.0.set_vcp_feature(0x10, 0x12).is_err());
    assert!(connection.0.set_vcp_feature(INPUT, 0x0112).is_err());
    assert!(connection.0.execute(SaveCurrentSettings).is_err());
    assert!(connection.0.inner_ref().0.writes.is_empty());
}
