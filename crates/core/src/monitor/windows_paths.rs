//! Match Windows display paths without opening any device.

use super::{Identity, system::Error};

pub(super) struct Path {
    pub gdi: String,
    pub target: Option<Target>,
}

pub(super) struct Target {
    pub device: Vec<u16>,
    pub connector: u32,
}

impl Target {
    pub fn external(technology: i32, device: &[u16], connector: u32) -> Option<Self> {
        // DISPLAYCONFIG output kinds for internal, embedded DP, embedded UDI and LVDS.
        if matches!(technology, i32::MIN | 11 | 13 | 6) {
            return None;
        }
        let end = device.iter().position(|&unit| unit == 0)?;
        (end != 0).then(|| Self {
            device: device[..=end].to_vec(),
            connector,
        })
    }

    pub fn identity(&self, read_edid: impl FnOnce(&[u16]) -> Option<Vec<u8>>) -> Option<Identity> {
        Identity::from_edid(&read_edid(&self.device)?).ok()
    }
}

pub(super) fn name(units: &[u16]) -> Option<String> {
    let end = units.iter().position(|&unit| unit == 0)?;
    (end != 0).then(|| String::from_utf16(&units[..end]).ok())?
}

pub(super) fn unique_gdi<'a, T>(
    name: &str,
    named: impl IntoIterator<Item = (&'a str, T)>,
) -> Result<T, Error> {
    let mut matches = named
        .into_iter()
        .filter(|(candidate, _)| candidate.eq_ignore_ascii_case(name));
    let (_, found) = matches.next().ok_or(Error::Missing)?;
    if matches.next().is_some() {
        return Err(Error::AmbiguousPath);
    }
    Ok(found)
}

pub(super) fn choose_path(paths: &[Path], gdi: &str, device: &[u16]) -> Result<(), Error> {
    let path = unique_gdi(gdi, paths.iter().map(|path| (path.gdi.as_str(), path)))?;
    match &path.target {
        Some(target) if target.device == device => Ok(()),
        _ => Err(Error::Missing),
    }
}

pub(super) fn one_physical_monitor(count: u32) -> Result<(), Error> {
    if count == 1 {
        Ok(())
    } else {
        Err(Error::AmbiguousPath)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn internal_and_embedded_outputs_are_left_out() {
        for kind in [i32::MIN, 11, 13, 6] {
            assert!(Target::external(kind, &[65, 0], 9).is_none());
        }
        for kind in [5, 10, 12] {
            let target = Target::external(kind, &[65, 0, 0], 9).unwrap();
            assert_eq!(target.device, [65, 0]);
            assert_eq!(target.connector, 9);
        }
        assert!(Target::external(5, &[0], 9).is_none());
        assert!(Target::external(5, &[65], 9).is_none());
    }

    #[test]
    fn utf16_names_end_at_the_first_null_and_must_be_valid() {
        assert_eq!(name(&[65, 0x96ea, 0, 0xd800]).as_deref(), Some("A雪"));
        assert_eq!(name(&[0xd800, 0]), None);
        assert_eq!(name(&[65]), None);
        assert_eq!(name(&[0]), None);
    }

    #[test]
    fn gdi_names_match_ignoring_case_and_must_be_unique() {
        assert_eq!(
            unique_gdi("DISPLAY2", [("display2", 2), ("DISPLAY3", 3)]),
            Ok(2)
        );
        assert_eq!(
            unique_gdi("DISPLAY2", [("display3", 3)]),
            Err(Error::Missing)
        );
        assert_eq!(
            unique_gdi("DISPLAY2", [("display2", 2), ("DISPLAY2", 3)]),
            Err(Error::AmbiguousPath)
        );
    }

    #[test]
    fn a_clone_is_ambiguous_even_if_one_target_cannot_be_listed() {
        let mut paths = vec![Path {
            gdi: "DISPLAY2".into(),
            target: Target::external(5, &[65, 0], 9),
        }];
        assert_eq!(choose_path(&paths, "display2", &[65, 0]), Ok(()));
        assert_eq!(
            choose_path(&paths, "display2", &[66, 0]),
            Err(Error::Missing)
        );
        paths.push(Path {
            gdi: "DISPLAY2".into(),
            target: None,
        });
        assert_eq!(
            choose_path(&paths, "display2", &[65, 0]),
            Err(Error::AmbiguousPath)
        );
    }

    #[test]
    fn the_gdi_handle_must_represent_exactly_one_physical_monitor() {
        assert_eq!(one_physical_monitor(0), Err(Error::AmbiguousPath));
        assert_eq!(one_physical_monitor(1), Ok(()));
        assert_eq!(one_physical_monitor(2), Err(Error::AmbiguousPath));
    }

    #[test]
    fn the_identity_comes_from_the_edid_at_the_selected_device_path() {
        let target = Target::external(5, &[65, 0], 9).unwrap();
        let mut edid = vec![0u8; 128];
        edid[..16].copy_from_slice(&[
            0, 255, 255, 255, 255, 255, 255, 0, 0x04, 0x43, 0x34, 0x12, 8, 7, 6, 5,
        ]);
        edid[127] = 0u8.wrapping_sub(edid.iter().copied().fold(0, u8::wrapping_add));
        let id = target
            .identity(|path| {
                assert_eq!(path, [65, 0]);
                Some(edid.clone())
            })
            .unwrap();
        assert_eq!(id.maker, "ABC");
        assert_eq!(id.model, 0x1234);
        assert_eq!(id.serial, 0x0506_0708);
        edid[127] ^= 1;
        assert!(target.identity(|_| Some(edid)).is_none());
        assert!(target.identity(|_| None).is_none());
    }
}
