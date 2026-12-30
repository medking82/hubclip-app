use super::*;
use crate::monitor::i2c::tests::Device;
use crate::monitor::{Found, find_monitor};
use std::os::unix::fs::symlink;
use std::path::PathBuf;

fn edid() -> [u8; 256] {
    let mut bytes = [0; 256];
    bytes[..8].copy_from_slice(&[0, 255, 255, 255, 255, 255, 255, 0]);
    bytes[8..12].copy_from_slice(&[0x04, 0x43, 0x34, 0x12]);
    bytes[126] = 1;
    bytes[127] = 0u8.wrapping_sub(bytes[..127].iter().copied().fold(0, u8::wrapping_add));
    bytes[128] = 2;
    bytes[255] = 254;
    bytes
}

fn connector(drm: &Path, name: &str, status: &str) -> PathBuf {
    let path = drm.join("cards").join(name);
    fs::create_dir_all(&path).unwrap();
    fs::write(path.join("status"), status).unwrap();
    fs::write(path.join("edid"), edid()).unwrap();
    symlink(&path, drm.join(name)).unwrap();
    path
}

fn nvidia_connector(root: &Path) -> (PathBuf, PathBuf, PathBuf) {
    let drm = root.join("class/drm");
    let pci = root.join("pci/display-a");
    let connector = pci.join("drm/card1/card1-HDMI-A-1");
    fs::create_dir_all(&drm).unwrap();
    fs::create_dir_all(&connector).unwrap();
    fs::write(connector.join("status"), "connected\n").unwrap();
    fs::write(connector.join("edid"), edid()).unwrap();
    symlink("..", connector.join("device")).unwrap();
    symlink("../..", connector.parent().unwrap().join("device")).unwrap();
    symlink(&connector, drm.join("card1-HDMI-A-1")).unwrap();
    fs::write(pci.join("class"), "0x030000\n").unwrap();
    (drm, pci, connector)
}

#[test]
fn listing_finds_only_adapters_on_the_connectors_own_display_device() {
    let root = tempfile::tempdir().unwrap();
    let (drm, pci, _) = nvidia_connector(root.path());
    for adapter in [
        "display-a/i2c-82",
        "display-a/i2c-81",
        "display-a/nested/i2c-83",
        "display-b/i2c-84",
        "smbus/i2c-85",
    ] {
        fs::create_dir_all(root.path().join("pci").join(adapter)).unwrap();
    }
    fs::write(root.path().join("pci/display-b/class"), "0x030000\n").unwrap();
    fs::write(root.path().join("pci/smbus/class"), "0x0c0500\n").unwrap();
    symlink("../smbus/i2c-85", pci.join("i2c-85")).unwrap();
    assert!(!root.path().join("dev").exists());
    assert_eq!(
        list_monitors(&drm).unwrap()[0].bus,
        Bus::Findable(vec![81, 82])
    );

    fs::write(pci.join("class"), "0x0c0500\n").unwrap();
    assert_eq!(list_monitors(&drm).unwrap()[0].bus, Bus::None);
    fs::remove_file(pci.join("class")).unwrap();
    assert_eq!(list_monitors(&drm).unwrap()[0].bus, Bus::None);
}

#[test]
fn connector_buses_prevent_fallback_to_the_card() {
    let root = tempfile::tempdir().unwrap();
    let (drm, pci, connector) = nvidia_connector(root.path());
    fs::create_dir(pci.join("i2c-81")).unwrap();
    fs::create_dir(connector.join("i2c-82")).unwrap();
    assert_eq!(list_monitors(&drm).unwrap()[0].bus, Bus::Known(82));

    fs::create_dir(connector.join("i2c-83")).unwrap();
    assert_eq!(list_monitors(&drm).unwrap()[0].bus, Bus::None);

    symlink("../i2c-84", connector.join("ddc")).unwrap();
    assert_eq!(list_monitors(&drm).unwrap()[0].bus, Bus::Known(84));
}

#[test]
fn equal_monitors_are_listed_in_connector_order_and_stay_ambiguous() {
    let drm = tempfile::tempdir().unwrap();
    let second = connector(drm.path(), "card1-HDMI-A-2", "connected\n");
    symlink("../../i2c-82", second.join("ddc")).unwrap();
    connector(drm.path(), "card0-HDMI-A-1", "connected\n");

    let monitors = list_monitors(drm.path()).unwrap();
    assert_eq!(monitors.len(), 2);
    assert_eq!(monitors[0].connector, "card0-HDMI-A-1");
    assert_eq!(monitors[0].bus, Bus::None);
    assert_eq!(monitors[1].connector, "card1-HDMI-A-2");
    assert_eq!(monitors[1].bus, Bus::Known(82));
    let identities: Vec<_> = monitors
        .into_iter()
        .map(|monitor| monitor.identity)
        .collect();
    assert_eq!(identities[0].maker, "ABC");
    assert_eq!(find_monitor(&identities[0], &identities), Found::Ambiguous);
}

#[test]
fn a_unique_connector_bus_takes_precedence_over_the_ddc_link() {
    let drm = tempfile::tempdir().unwrap();
    let dp = connector(drm.path(), "card0-DP-1", "connected");
    fs::create_dir_all(dp.join("drm_dp_aux0/i2c-71")).unwrap();
    let hdmi = connector(drm.path(), "card0-HDMI-A-1", "connected");
    fs::create_dir(hdmi.join("i2c-73")).unwrap();
    assert_eq!(list_monitors(drm.path()).unwrap()[0].bus, Bus::Known(71));

    symlink("../i2c-72", dp.join("ddc")).unwrap();
    symlink("../i2c-74", hdmi.join("ddc")).unwrap();
    let monitors = list_monitors(drm.path()).unwrap();
    assert_eq!(monitors[0].bus, Bus::Known(71));
    assert_eq!(monitors[1].bus, Bus::Known(73));

    fs::create_dir(dp.join("i2c-75")).unwrap();
    assert_eq!(list_monitors(drm.path()).unwrap()[0].bus, Bus::Known(72));
    fs::remove_file(dp.join("ddc")).unwrap();
    assert_eq!(list_monitors(drm.path()).unwrap()[0].bus, Bus::None);
}

#[test]
fn panels_inactive_ports_and_broken_entries_do_not_hide_a_good_monitor() {
    let drm = tempfile::tempdir().unwrap();
    for name in [
        "card0-eDP-1",
        "card0-LVDS-1",
        "card0-DSI-1",
        "card0",
        "renderD128",
    ] {
        connector(drm.path(), name, "connected");
    }
    connector(drm.path(), "card0-DP-1", "disconnected");
    let unreadable = connector(drm.path(), "card0-DP-2", "connected");
    fs::remove_file(unreadable.join("edid")).unwrap();
    fs::create_dir(unreadable.join("edid")).unwrap();
    let invalid = connector(drm.path(), "card0-DP-3", "connected");
    fs::write(invalid.join("edid"), [0; 128]).unwrap();
    symlink("missing", drm.path().join("card0-DP-4")).unwrap();
    connector(drm.path(), "card0-DP-5", "connected");

    let monitors = list_monitors(drm.path()).unwrap();
    assert_eq!(monitors.len(), 1);
    assert_eq!(monitors[0].connector, "card0-DP-5");
}

#[test]
fn no_bus_and_a_missing_device_have_the_same_error() {
    let devices = tempfile::tempdir().unwrap();
    for bus in [Bus::None, Bus::Known(76)] {
        let error = open_monitor(&listed(bus), devices.path()).err().unwrap();
        assert_eq!(error.downcast_ref::<Error>(), Some(&Error::NoBus));
    }
}

fn listed(bus: Bus) -> ListedMonitor {
    ListedMonitor {
        identity: Identity::from_edid(&edid()).unwrap(),
        connector: "card0-DP-5".into(),
        bus,
        edid: edid()[..128].try_into().unwrap(),
    }
}

#[test]
fn opening_a_known_bus_sends_nothing() {
    let mut opened = Vec::new();
    let connection = open_with(&listed(Bus::Known(81)), |bus| {
        opened.push(bus);
        Ok(Device::default())
    })
    .unwrap();
    assert_eq!(opened, [81]);
    let device = connection.device();
    assert!(device.addresses.is_empty());
    assert!(device.writes.is_empty());
    assert!(device.reads.is_empty());
}

#[test]
fn a_match_is_opened_again_for_ddc_after_failed_and_short_reads() {
    let monitor = listed(Bus::Findable(vec![81, 82, 83, 84]));
    let mut opened = Vec::new();
    let connection = open_with(&monitor, |bus| {
        opened.push(bus);
        match bus {
            81 => Err(io::ErrorKind::NotFound.into()),
            82 => {
                let mut device = Device::default();
                device.read_error = Some(io::ErrorKind::TimedOut);
                Ok(device)
            }
            83 => Ok(Device::replying(&monitor.edid[..127])),
            84 if opened.len() == 4 => Ok(Device::replying(&monitor.edid)),
            84 => Ok(Device::default()),
            _ => panic!("unexpected bus"),
        }
    })
    .unwrap();
    assert_eq!(opened, [81, 82, 83, 84, 84]);
    assert!(connection.device().addresses.is_empty());
}

#[test]
fn two_matching_buses_are_ambiguous() {
    let monitor = listed(Bus::Findable(vec![81, 82]));
    let mut opened = Vec::new();
    let error = open_with(&monitor, |bus| {
        opened.push(bus);
        Ok(Device::replying(&monitor.edid))
    })
    .err()
    .unwrap();
    assert_eq!(error.downcast_ref::<Error>(), Some(&Error::AmbiguousBus));
    assert_eq!(opened, [81, 82]);
}

#[test]
fn an_edid_that_differs_by_one_byte_does_not_match() {
    let monitor = listed(Bus::Findable(vec![81]));
    let mut different = monitor.edid;
    different[127] ^= 1;
    let error = open_with(&monitor, |_| Ok(Device::replying(&different)))
        .err()
        .unwrap();
    assert_eq!(error.downcast_ref::<Error>(), Some(&Error::NoBus));
}

#[test]
fn a_short_reply_does_not_match_even_if_the_missing_byte_is_zero() {
    let mut monitor = listed(Bus::Findable(vec![81]));
    monitor.edid.swap(20, 127);
    let error = open_with(&monitor, |_| Ok(Device::replying(&monitor.edid[..127])))
        .err()
        .unwrap();
    assert_eq!(error.downcast_ref::<Error>(), Some(&Error::NoBus));
}

#[test]
fn a_refusal_is_reported_if_no_bus_matches() {
    let monitor = listed(Bus::Findable(vec![81, 82]));
    for all_refused in [true, false] {
        let mut opened = Vec::new();
        let error = open_with(&monitor, |bus| {
            opened.push(bus);
            if all_refused || bus == 82 {
                Err(io::ErrorKind::PermissionDenied.into())
            } else {
                Ok(Device::replying(&[0; 128]))
            }
        })
        .err()
        .unwrap();
        assert_eq!(error.downcast_ref::<Error>(), Some(&Error::NoPermission));
        assert_eq!(opened, [81, 82]);
    }
}

#[test]
fn the_edid_reader_sends_only_the_base_block_read() {
    let block: [u8; 128] = edid()[..128].try_into().unwrap();
    let mut reader = EdidReader(Device::replying(&block));
    assert_eq!(reader.read().unwrap(), block);
    assert_eq!(reader.0.addresses, [(0x50, false)]);
    assert_eq!(reader.0.writes, [vec![0]]);
    assert_eq!(reader.0.reads, [128]);
}

#[test]
fn an_open_permission_error_is_typed_and_other_causes_are_kept() {
    let permission = open_error(io::Error::from(io::ErrorKind::PermissionDenied));
    assert_eq!(
        permission.downcast_ref::<Error>(),
        Some(&Error::NoPermission)
    );
    let other = open_error(io::Error::from(io::ErrorKind::IsADirectory));
    assert_eq!(other.downcast_ref::<Error>(), None);
    assert_eq!(
        other.downcast_ref::<io::Error>().unwrap().kind(),
        io::ErrorKind::IsADirectory
    );
}
