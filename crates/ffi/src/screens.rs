//! The names and inputs Swift shows, and the identity it sends back.
use hubclip_core::local::{self, ScreenInfo};
use hubclip_core::monitor::{self, Identity};

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum ScreenId {
    Tv,
    Monitor {
        maker: String,
        model: u16,
        serial: u32,
        serial_text: Option<String>,
        name: Option<String>,
    },
}

impl From<local::ScreenId> for ScreenId {
    fn from(id: local::ScreenId) -> Self {
        match id {
            local::ScreenId::Tv => Self::Tv,
            local::ScreenId::Monitor(Identity {
                maker,
                model,
                serial,
                serial_text,
                name,
            }) => Self::Monitor {
                maker,
                model,
                serial,
                serial_text,
                name,
            },
        }
    }
}

impl From<ScreenId> for local::ScreenId {
    fn from(id: ScreenId) -> Self {
        match id {
            ScreenId::Tv => Self::Tv,
            ScreenId::Monitor {
                maker,
                model,
                serial,
                serial_text,
                name,
            } => Self::Monitor(Identity {
                maker,
                model,
                serial,
                serial_text,
                name,
            }),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct Screen {
    pub id: ScreenId,
    pub name: String,
    pub input: u8,
    pub enabled: bool,
}

impl From<ScreenInfo> for Screen {
    fn from(screen: ScreenInfo) -> Self {
        Self {
            id: screen.screen.into(),
            name: screen.name,
            input: screen.input,
            enabled: screen.enabled,
        }
    }
}

impl From<Screen> for ScreenInfo {
    fn from(screen: Screen) -> Self {
        Self {
            screen: screen.id.into(),
            name: screen.name,
            input: screen.input,
            enabled: screen.enabled,
        }
    }
}

#[uniffi::export]
pub fn monitor_input_name(input: u8) -> Option<String> {
    monitor::input_name(input).map(str::to_owned)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn swift_gets_a_name_only_for_known_inputs() {
        assert_eq!(monitor_input_name(0x0f).as_deref(), Some("DisplayPort 1"));
        assert_eq!(monitor_input_name(0x1b).as_deref(), Some("USB-C"));
        assert_eq!(monitor_input_name(0xee), None);
    }
}
