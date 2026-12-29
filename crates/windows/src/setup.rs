//! The C# wizard reads JSON by hand. A new case or field needs a matching
//! change on that side, even if the new value is only used by one step. What
//! follows the semicolon is about ordinary monitors, which Windows cannot
//! switch yet; `without_monitors` keeps it from the window.
use hubclip_core::setup::{Done, Item, Step, Trouble, View};

macro_rules! cases {
    ($type:ident, $names:ident: $($case:ident $({ $($member:ident),+ })?),+ $(,)?; $($hidden:ident),* $(,)?) => {
        const _: fn($type) = |value| match value {
            $($type::$case $({ $($member: _),+ })? => (),)+
            $($type::$hidden => (),)*
        };
        #[cfg(test)]
        const $names: &[&str] = &[$(stringify!($case)),+];
    };
}

macro_rules! fields {
    ($type:ident, $names:ident: $($field:ident),+ $(,)?; $($unread:ident),* $(,)?) => {
        const _: fn($type) = |$type { $($field: _,)+ $($unread: _,)* }| {};
        #[cfg(test)]
        const $names: &[&str] = &[$(stringify!($field)),+];
    };
}

cases!(Step, STEPS:
    Welcome, TvSearch, TvFound, TvAllow, TvNone, Hdmi, HdmiPick, HdmiTry,
    Learn, Learned, LearnNone, LearnTrace, Code, Join, Check;
    MonitorAllow, MonitorInput, MonitorPick, MonitorSilent,
);
cases!(Item, ITEMS: Tv, Input, Hub, Peer; Screens);
cases!(Trouble, TROUBLES:
    NotAllowed, TvUnreachable, WrongDigits { tries_left }, DigitsOver,
    NoPeer, CouldNotSave, Other;
    MonitorsAlike,
);

fields!(View, VIEW:
    step, joined, tvs, tv, input, seconds_left, presses, settling, side,
    digits, joining, peer, done, replug, trouble;
    monitors, monitor, monitor_input, monitor_inputs, monitor_busy, screens,
);
fields!(Done, DONE: tv, input, hub, peer;);

/// Windows finds no monitors, so the wizard never gets to their steps. If it
/// did, the page without a TV offers to look again, and its Skip goes on.
pub(crate) fn without_monitors(mut view: View) -> View {
    let about_monitors = match view.step {
        Step::MonitorAllow | Step::MonitorInput | Step::MonitorPick | Step::MonitorSilent => true,
        // A list without a TV would be empty.
        Step::TvFound => view.tvs.is_empty(),
        _ => false,
    };
    if about_monitors {
        view.step = Step::TvNone;
    }
    if view.trouble == Some(Trouble::MonitorsAlike) {
        view.trouble = Some(Trouble::Other);
    }
    view
}

#[cfg(test)]
mod tests {
    use super::*;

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
    fn the_window_never_gets_a_step_about_monitors() {
        for step in [
            Step::TvFound,
            Step::MonitorAllow,
            Step::MonitorInput,
            Step::MonitorPick,
            Step::MonitorSilent,
        ] {
            let view = without_monitors(View {
                step,
                trouble: Some(Trouble::MonitorsAlike),
                ..View::default()
            });
            assert_eq!(view.step, Step::TvNone);
            assert_eq!(view.trouble, Some(Trouble::Other));
        }
        let found = View {
            step: Step::TvFound,
            tvs: vec!["Example TV".into()],
            ..View::default()
        };
        assert_eq!(without_monitors(found.clone()), found);
    }

    #[test]
    fn csharp_reads_every_wizard_field() {
        for field in VIEW.iter().chain(DONE) {
            assert!(CS.contains(&format!("\"{field}\"")), "missing {field}");
        }
    }
}
