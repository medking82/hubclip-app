use super::*;
use crate::live::Live;
use std::collections::VecDeque;

const INPUT: u8 = 0x11;
const OTHER: u16 = 0x12;

#[derive(Debug, PartialEq, Eq)]
enum Call {
    Read(u8, Option<u16>),
    Write(u8, u8),
    Capabilities,
}

struct Fake<'a> {
    calls: &'a mut Vec<Call>,
    reads: VecDeque<Result<u16>>,
    after_read: &'a dyn Fn(usize),
}

impl Ddc for Fake<'_> {
    fn read_input(&mut self) -> Result<u16> {
        let read = self.reads.pop_front().expect("unexpected read");
        self.calls
            .push(Call::Read(0x60, read.as_ref().ok().copied()));
        (self.after_read)(self.calls.len());
        read
    }

    fn write_input(&mut self, input: u8) -> Result<()> {
        self.calls.push(Call::Write(0x60, input));
        Ok(())
    }

    fn capabilities(&mut self) -> Result<Vec<u8>> {
        self.calls.push(Call::Capabilities);
        Ok(Vec::new())
    }
}

fn simulate<T>(
    reads: impl IntoIterator<Item = Result<u16>>,
    after_read: &dyn Fn(usize),
    run: impl FnOnce(&mut dyn Screen) -> T,
) -> (T, Vec<Call>) {
    let mut calls = Vec::new();
    let fake = Fake {
        calls: &mut calls,
        reads: reads.into_iter().collect(),
        after_read,
    };
    let mut monitor =
        Monitor::new(fake, INPUT).with_read_back(Duration::ZERO, NonZeroUsize::new(3).unwrap());
    let result = run(&mut monitor);

    let mut good_read = false;
    let mut wrote = false;
    for call in &calls {
        match *call {
            Call::Read(0x60, value) => good_read |= value.is_some(),
            Call::Write(0x60, INPUT) => {
                assert!(good_read, "wrote before a good read: {calls:?}");
                assert!(!wrote, "wrote more than once: {calls:?}");
                wrote = true;
            }
            _ => panic!("unexpected DDC call: {call:?}"),
        }
    }
    (result, calls)
}

fn show(reads: impl IntoIterator<Item = Result<u16>>) -> (Result<Switched>, Vec<Call>) {
    simulate(reads, &|_| {}, |screen| screen.show())
}

#[test]
fn the_monitor_switches_to_the_chosen_input() {
    let (result, calls) = show([Ok(OTHER), Ok(0xfa11)]);
    assert_eq!(result.unwrap(), Switched::Done);
    assert_eq!(
        calls,
        [
            Call::Read(0x60, Some(OTHER)),
            Call::Write(0x60, INPUT),
            Call::Read(0x60, Some(0xfa11)),
        ]
    );
}

#[test]
fn an_already_selected_input_needs_no_write() {
    for value in [0x0011, 0xfe11] {
        let (result, calls) = show([Ok(value)]);
        assert_eq!(result.unwrap(), Switched::AlreadyThere);
        assert_eq!(calls, [Call::Read(0x60, Some(value))]);
    }
}

#[test]
fn a_monitor_that_never_answers_is_not_written_to() {
    let (result, calls) = show([Err(anyhow::anyhow!("monitor timed out"))]);
    assert_eq!(result.unwrap_err().to_string(), "monitor timed out");
    assert_eq!(calls, [Call::Read(0x60, None)]);
}

#[test]
fn a_monitor_without_input_select_is_not_written_to() {
    let (result, calls) = show([Err(anyhow::anyhow!("input select is unsupported"))]);
    assert_eq!(
        result.unwrap_err().to_string(),
        "input select is unsupported"
    );
    assert_eq!(calls, [Call::Read(0x60, None)]);
}

#[test]
fn a_monitor_that_only_obeys_its_current_input_is_reported_as_ignoring_us() {
    let (result, calls) = show([Ok(OTHER), Ok(OTHER), Err(silent()), Ok(OTHER)]);
    assert_eq!(
        result.unwrap_err().downcast_ref::<Ignored>(),
        Some(&Ignored {
            expected: INPUT,
            actual: 0x12,
        })
    );
    assert_eq!(
        calls,
        [
            Call::Read(0x60, Some(OTHER)),
            Call::Write(0x60, INPUT),
            Call::Read(0x60, Some(OTHER)),
            Call::Read(0x60, None),
            Call::Read(0x60, Some(OTHER)),
        ]
    );
}

#[test]
fn a_right_answer_after_a_wrong_or_failed_read_confirms_the_switch() {
    for first in [Ok(OTHER), Err(silent())] {
        let value = first.as_ref().ok().copied();
        let (result, calls) = show([Ok(OTHER), first, Ok(u16::from(INPUT))]);
        assert_eq!(result.unwrap(), Switched::Done);
        assert_eq!(
            calls,
            [
                Call::Read(0x60, Some(OTHER)),
                Call::Write(0x60, INPUT),
                Call::Read(0x60, value),
                Call::Read(0x60, Some(u16::from(INPUT))),
            ]
        );
    }
}

fn silent() -> anyhow::Error {
    anyhow::anyhow!("monitor timed out")
}

#[test]
fn silence_after_the_write_has_its_own_result() {
    let (result, calls) = show([Ok(OTHER), Err(silent()), Err(silent()), Err(silent())]);
    let error = result.unwrap_err();
    assert!(error.downcast_ref::<Ignored>().is_none());
    assert_eq!(
        error.to_string(),
        "monitor did not answer after switching to input 0x11"
    );
    assert_eq!(
        calls,
        [
            Call::Read(0x60, Some(OTHER)),
            Call::Write(0x60, INPUT),
            Call::Read(0x60, None),
            Call::Read(0x60, None),
            Call::Read(0x60, None),
        ]
    );
}

#[test]
fn an_expired_press_sends_nothing_after_the_initial_read() {
    let live = Live::default();
    let generation = live.pause_state().generation;
    let (result, calls) = simulate([Ok(OTHER)], &|_| drop(live.pause_new_presses()), |screen| {
        screen.show_following(Press::new(&live, generation))
    });
    assert_eq!(result.unwrap(), None);
    assert_eq!(calls, [Call::Read(0x60, Some(OTHER))]);
}

#[test]
fn pausing_during_read_back_does_not_wait_or_report_a_failed_switch() {
    use std::sync::{Arc, mpsc};

    for (pause_at, answer) in [
        (3, Some(OTHER)),
        (5, Some(OTHER)),
        (5, None),
        (5, Some(0x11)),
    ] {
        let live = Arc::new(Live::default());
        let generation = live.pause_state().generation;
        let (result, calls) = simulate(
            [Ok(OTHER)].into_iter().chain((3..=pause_at).map(|call| {
                if call == pause_at {
                    answer.ok_or_else(silent)
                } else {
                    Ok(OTHER)
                }
            })),
            &|call| {
                if call == pause_at {
                    let (paused, done) = mpsc::channel();
                    let live = Arc::clone(&live);
                    let worker = std::thread::spawn(move || {
                        drop(live.pause());
                        let _ = paused.send(());
                    });
                    done.recv_timeout(Duration::from_secs(3))
                        .expect("pause waited for the read back");
                    worker.join().unwrap();
                }
            },
            |screen| screen.show_following(Press::new(&live, generation)),
        );
        assert_eq!(result.unwrap(), None);
        assert_eq!(calls[1], Call::Write(0x60, INPUT));
        assert_eq!(calls.len(), pause_at);
    }
}

#[test]
fn checking_the_screen_causes_no_ddc_traffic() {
    let (result, calls) = simulate([], &|_| {}, |screen| screen.check());
    result.unwrap();
    assert!(calls.is_empty());
}

fn edid() -> [u8; 128] {
    let mut block = [0; 128];
    block[..8].copy_from_slice(&[0, 255, 255, 255, 255, 255, 255, 0]);
    block[8..16].copy_from_slice(&[0x04, 0x43, 0x12, 0x34, 0x78, 0x56, 0x34, 0x12]);
    block[54..72].copy_from_slice(b"\0\0\0\xff\0Unit-7\n      ");
    block[72..90].copy_from_slice(b"\0\0\0\xfc\0Test Panel\n  ");
    checksum(&mut block);
    block
}

fn checksum(block: &mut [u8; 128]) {
    block[127] = 0u8.wrapping_sub(block[..127].iter().copied().fold(0, u8::wrapping_add));
}

#[test]
fn the_identity_comes_from_the_first_edid_block() {
    let mut block = edid();
    block[126] = 1;
    checksum(&mut block);
    let expected = Identity {
        maker: "ABC".into(),
        model: 0x3412,
        serial: 0x12345678,
        serial_text: Some("Unit-7".into()),
        name: Some("Test Panel".into()),
    };
    assert_eq!(Identity::from_edid(&block).unwrap(), expected);

    block[126] = 0;
    checksum(&mut block);
    let mut extra = block.to_vec();
    extra.extend([0xff; 128]);
    assert_eq!(Identity::from_edid(&extra).unwrap(), expected);
}

#[test]
fn incomplete_edid_blocks_are_rejected() {
    let block = edid();
    assert!(Identity::from_edid(&block[..127]).is_err());
    let mut partial = block.to_vec();
    partial.push(0);
    assert!(Identity::from_edid(&partial).is_err());
}

#[test]
fn a_bad_edid_header_or_checksum_is_rejected() {
    let mut block = edid();
    block[0] = 1;
    checksum(&mut block);
    assert!(Identity::from_edid(&block).is_err());

    let mut block = edid();
    block[20] ^= 1;
    assert!(Identity::from_edid(&block).is_err());
}

#[test]
fn edid_text_stops_at_newline_and_drops_nonprinting_bytes() {
    let mut block = edid();
    block[59..72].copy_from_slice(b" \xffA\0B\x7f \nextra");
    block[77..90].copy_from_slice(b" \xff\r\nignored!!");
    checksum(&mut block);
    let identity = Identity::from_edid(&block).unwrap();
    assert_eq!(identity.serial_text.as_deref(), Some("AB"));
    assert_eq!(identity.name, None);
}

#[test]
fn every_identity_field_must_match_and_duplicates_are_ambiguous() {
    let saved = Identity::from_edid(&edid()).unwrap();
    let mut other = saved.clone();
    other.serial += 1;
    assert_eq!(
        find_monitor(&saved, &[other.clone(), saved.clone()]),
        Found::One(1)
    );
    assert_eq!(find_monitor(&saved, &[other]), Found::Missing);
    assert_eq!(
        find_monitor(&saved, &[saved.clone(), saved.clone()]),
        Found::Ambiguous
    );
    assert_eq!(find_monitor(&saved, &[]), Found::Missing);
    for other in [
        Identity {
            maker: "XYZ".into(),
            ..saved.clone()
        },
        Identity {
            model: 2,
            ..saved.clone()
        },
        Identity {
            serial_text: None,
            ..saved.clone()
        },
        Identity {
            name: None,
            ..saved.clone()
        },
    ] {
        assert_eq!(find_monitor(&saved, &[other]), Found::Missing);
    }
}

#[test]
fn input_values_keep_their_order_and_tolerate_malformed_capabilities() {
    for bytes in [
        b"(prot(monitor) VcP(14(05 60) 60(0F11120f) D6(01 05)))".as_slice(),
        b"vcp ( 60 ( 0f 11 12 0F ) )",
        b"(vcp(60(0f\xff11\0 12",
        b"vcp(60(0f 11 12)",
        b"vcp(60(0f?11 invalid 12) 02",
        b"vcp(020460(0F1112)62)",
        b"vcp(0260(0F1112))",
    ] {
        assert_eq!(capability_inputs(bytes), [0x0f, 0x11, 0x12]);
    }
    assert_eq!(capability_inputs(b"vcp(60(1b 01 10))"), [0x1b, 1, 0x10]);
}

#[test]
fn only_an_explicit_input_list_in_the_vcp_group_counts() {
    for bytes in [
        b"".as_slice(),
        b"\xff\0",
        b"(cmds(60(11)) vcp(14(05 60)))",
        b"cmds(vcp(60(11)))",
        b"(myvcp(60(11)) fake-vcp(60(12)))",
        b"(vcp(60 D6(01 05)))",
        b"(vcp((60(11))))",
        b"(vcp(60()))",
        b"vcp(0600(05 11))",
        b"vcp(160(05 11))",
        b"vcp(xx60(05 11))",
        b"vcp(6014(05 11))",
    ] {
        assert!(capability_inputs(bytes).is_empty());
    }
}

#[test]
fn only_known_inputs_have_names() {
    assert_eq!(input_name(0x0f), Some("DisplayPort 1"));
    assert_eq!(input_name(0x10), Some("DisplayPort 2"));
    assert_eq!(input_name(0x11), Some("HDMI 1"));
    assert_eq!(input_name(0x12), Some("HDMI 2"));
    assert_eq!(input_name(0x1b), Some("USB-C"));
    assert_eq!(input_name(0x01), None);
}
