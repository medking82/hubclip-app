//! Choices for an Apple silicon display, without opening a service.

pub(super) fn external(location: Option<&str>) -> bool {
    location == Some("External")
}

// The wizard may list the same ports in a different order when it opens one.
pub(super) fn port_name(entry_id: u64) -> String {
    format!("DCP-{entry_id:X}")
}

pub(super) fn chip_address(parent_class: Option<&str>) -> u32 {
    match parent_class {
        Some("AppleDCPMCDP29XX") => 0xb7,
        _ => u32::from(super::DDC_ADDRESS),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_an_explicitly_external_location_is_listed() {
        assert!(external(Some("External")));
        for other in [None, Some("Internal"), Some(""), Some("External Display")] {
            assert!(!external(other));
        }
    }

    #[test]
    fn only_the_mcdp29xx_parent_changes_the_chip_address() {
        assert_eq!(chip_address(Some("AppleDCPMCDP29XX")), 0xb7);
        for other in [None, Some("OtherBridge"), Some("AppleDCPMCDP29XX-2")] {
            assert_eq!(chip_address(other), 0x37);
        }
    }

    #[test]
    fn port_names_use_the_whole_registry_id() {
        assert_eq!(port_name(0x2a), "DCP-2A");
        assert_ne!(port_name(0x2a), port_name(0x1_0000_002a));
    }
}
