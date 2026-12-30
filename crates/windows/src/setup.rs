//! The C# wizard reads JSON by hand. A new case or field needs a matching
//! change on that side, even if the new value is only used by one step.
use hubclip_core::local::ScreenInfo;
use hubclip_core::setup::{Done, Item, Step, Trouble, View};

macro_rules! cases {
    ($type:ident, $names:ident: $($case:ident $({ $($member:ident),+ })?),+ $(,)?) => {
        const _: fn($type) = |value| match value {
            $($type::$case $({ $($member: _),+ })? => (),)+
        };
        #[cfg(test)]
        const $names: &[&str] = &[$(stringify!($case)),+];
    };
}

macro_rules! fields {
    ($type:ident, $names:ident: $($field:ident),+ $(,)?) => {
        const _: fn($type) = |$type { $($field: _,)+ }| {};
        #[cfg(test)]
        const $names: &[&str] = &[$(stringify!($field)),+];
    };
}

cases!(Step, STEPS:
    Welcome, TvSearch, TvFound, TvAllow, TvNone, Hdmi, HdmiPick, HdmiTry,
    MonitorAllow, MonitorInput, MonitorPick, MonitorSilent,
    Learn, Learned, LearnNone, LearnTrace, Code, Join, Check,
);
cases!(Item, ITEMS: Tv, Input, Hub, Peer, Screens);
cases!(Trouble, TROUBLES:
    NotAllowed, TvUnreachable, WrongDigits { tries_left }, DigitsOver,
    NoPeer, CouldNotSave, Other, MonitorsAlike,
);

fields!(View, VIEW:
    step, joined, tvs, tv, input, seconds_left, presses, settling, side,
    digits, joining, peer, done, replug, trouble,
    monitors, monitor, monitor_input, monitor_inputs, monitor_busy, screens,
);
fields!(Done, DONE: tv, input, hub, peer);
fields!(ScreenInfo, SCREEN: screen, name, input, enabled);

#[cfg(test)]
mod tests {
    use super::*;
    use hubclip_core::local::Request;
    use hubclip_core::setup::Ask;
    use serde_json::json;

    const CS: &str = include_str!("../../../windows/src/Setup.cs");

    #[test]
    fn csharp_names_every_wizard_case() {
        for (name, expected) in [("Step", STEPS), ("Item", ITEMS), ("Trouble", TROUBLES)] {
            let (_, body) = CS.split_once(&format!("enum {name}")).unwrap();
            let (_, body) = body.split_once('{').unwrap();
            let (body, _) = body.split_once('}').unwrap();
            let cases: Vec<_> = body
                .split(',')
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .collect();
            let cases = if name == "Trouble" {
                cases.strip_prefix(&["None"]).unwrap_or(&cases)
            } else {
                &cases
            };
            assert_eq!(cases, expected, "{name}");
        }
    }

    #[test]
    fn csharp_reads_every_wizard_field() {
        for field in VIEW.iter().chain(DONE).chain(SCREEN) {
            assert!(CS.contains(&format!("[\"{field}\"]")), "missing {field}");
        }
    }

    #[test]
    fn the_monitor_asks_keep_the_names_and_values_csharp_sends() {
        for (ask, json) in [
            (Ask::Open(Some(Item::Screens)), json!({"Open":"Screens"})),
            (
                Ask::UseScreens {
                    tv: None,
                    monitors: vec![2, 0],
                },
                json!({"UseScreens":{"tv":null,"monitors":[2,0]}}),
            ),
            (Ask::RetryMonitor, json!("RetryMonitor")),
            (Ask::UseMonitorInput(27), json!({"UseMonitorInput":27})),
        ] {
            let request = json!({"Setup":json});
            let Request::Setup(read) = serde_json::from_value(request.clone()).unwrap() else {
                panic!("expected a wizard request");
            };
            assert_eq!(read, ask);
            assert_eq!(serde_json::to_value(Request::Setup(ask)).unwrap(), request);
        }
    }
}
