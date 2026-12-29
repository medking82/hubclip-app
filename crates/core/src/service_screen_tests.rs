use super::*;
use crate::local::{ScreenId, ScreenInfo};
use crate::monitor::Identity;
use serde::Deserialize;

const TV: &str = "[tv] # TV\nhost = 'screen.example'\nhdmi = 2\n";
const OTHER: &str = "# Hand written\n[clipboard] # keep\nsync = false\n";
const MONITOR: &str =
    "[[monitor]] # Monitor\nmaker = 'XYZ'\nmodel = 27\nserial = 123\ninput = 0x0f\n";

fn service(dir: &Path, text: &str) -> Service {
    fs::write(dir.join("config.toml"), text).unwrap();
    Service::open_in(
        dir.join("history"),
        "Maple".into(),
        Arc::new(Live::open(dir).unwrap()),
        || {},
        dir.into(),
        Preferences::default(),
    )
    .unwrap()
}

fn state(service: &Service, request: Request, status: &Status) -> State {
    let Answer::State(state) = service.answer(request, status).unwrap() else {
        panic!("expected a state reply");
    };
    state
}

#[test]
fn each_screen_can_be_switched_and_removed_by_identity() {
    let dir = tempfile::tempdir().unwrap();
    let dir = dir.path();
    let paired = dir.join("tv-pairing");
    fs::write(&paired, b"test pairing").unwrap();
    let service = service(dir, &format!("{OTHER}\n{TV}\n{MONITOR}"));
    let status = Status::default();
    status.note(&Event::Side(Side::Here));
    let initial = state(&service, Request::State, &status);
    assert_eq!(
        initial.screens[0],
        ScreenInfo {
            screen: ScreenId::Tv,
            name: "LG TV".into(),
            input: 2,
            enabled: true,
        }
    );
    let monitor = initial.screens[1].screen.clone();
    let off = state(
        &service,
        Request::EnableScreen(ScreenId::Tv, false),
        &status,
    );
    assert!(!off.follows && !off.screens[0].enabled);
    assert_eq!(off.side, Some(Side::Here));
    assert!(service.follows());
    assert_eq!(fs::read(&paired).unwrap(), b"test pairing");

    let off = state(
        &service,
        Request::EnableScreen(monitor.clone(), false),
        &status,
    );
    assert!(!off.screens[1].enabled);
    assert_eq!(off.side, None);
    assert!(!service.follows());
    assert!(state(&service, Request::EnableScreen(ScreenId::Tv, true), &status).follows);
    assert!(
        state(
            &service,
            Request::EnableScreen(monitor.clone(), true),
            &status
        )
        .screens[1]
            .enabled
    );

    let removed = state(&service, Request::RemoveScreen(ScreenId::Tv), &status);
    assert!(!removed.follows);
    assert_eq!(removed.screens[0].screen, monitor);
    assert_eq!(removed.side, Some(Side::Here));
    assert!(!paired.exists());
    let text = fs::read_to_string(dir.join("config.toml")).unwrap();
    assert!(text.contains(OTHER) && text.contains(MONITOR) && text.contains("[hub]"));
    assert!(!text.contains("[tv]"));
    let Answer::Setup(view) = service
        .answer(Request::Setup(setup::Ask::Open(None)), &status)
        .unwrap()
    else {
        panic!("expected a wizard reply");
    };
    assert!(view.done.hub);

    let last = state(&service, Request::RemoveScreen(monitor), &status);
    assert!(!last.needs_setup && last.screens.is_empty());
    assert!(
        fs::read_to_string(dir.join("config.toml"))
            .unwrap()
            .contains(OTHER)
    );
}

#[test]
fn removing_the_last_screen_does_not_open_setup_after_restarting() {
    for text in [TV, MONITOR] {
        let dir = tempfile::tempdir().unwrap();
        let status = Status::default();
        let id = {
            let service = service(dir.path(), text);
            let before = state(&service, Request::State, &status);
            assert!(!before.needs_setup);
            let id = before.screens[0].screen.clone();
            let removed = state(&service, Request::RemoveScreen(id.clone()), &status);
            assert!(removed.screens.is_empty() && !removed.needs_setup);
            id
        };
        let restarted = Service::open_in(
            dir.path().join("history"),
            "Maple".into(),
            Arc::new(Live::open(dir.path()).unwrap()),
            || {},
            dir.path().into(),
            Preferences::default(),
        )
        .unwrap();
        assert!(!state(&restarted, Request::State, &status).needs_setup);
        assert!(
            restarted
                .answer(Request::RemoveScreen(id), &status)
                .is_err()
        );
    }
}

#[test]
fn failing_to_delete_the_tv_pairing_puts_the_settings_back() {
    let dir = tempfile::tempdir().unwrap();
    let service = service(dir.path(), TV);
    let paired = dir.path().join("tv-pairing");
    fs::create_dir(&paired).unwrap();
    fs::write(paired.join("placeholder"), b"test pairing").unwrap();
    let status = Status::default();
    assert!(
        service
            .answer(Request::RemoveScreen(ScreenId::Tv), &status)
            .is_err()
    );
    assert_eq!(
        fs::read_to_string(dir.path().join("config.toml")).unwrap(),
        TV
    );
    assert_eq!(
        fs::read(paired.join("placeholder")).unwrap(),
        b"test pairing"
    );
    assert!(!dir.path().join("setup-seen").exists());
    assert!(state(&service, Request::State, &status).follows);
}

#[test]
fn old_and_new_states_and_views_can_read_each_others_json() {
    let original_state = r#"{"entries":[],"folder":"/images","name":"Maple","side":"Here","tv_reachable":true,"follows":true,"linked":null,"preferences":{"limit":200,"language":"System","transparency":0.0,"skips_private":true,"updates":true},"version":"0.3.2","update":null,"needs_setup":false}"#;
    let original_view = r#"{"step":"Check","joined":true,"tvs":[],"tv":"Example TV","input":2,"seconds_left":0,"presses":4,"settling":false,"side":"Here","digits":null,"joining":false,"peer":"Birch","done":{"tv":true,"input":true,"hub":true,"peer":true},"replug":false,"trouble":null}"#;
    #[derive(Deserialize)]
    struct OldState {
        name: String,
        side: Option<Side>,
        follows: bool,
        tv_reachable: Option<bool>,
    }
    #[derive(Deserialize)]
    enum OldStep {
        Check,
    }
    #[derive(Deserialize)]
    struct OldView {
        step: OldStep,
        tv: Option<String>,
        input: Option<u8>,
        done: setup::Done,
    }

    let mut state: State = serde_json::from_str(original_state).unwrap();
    let mut view: setup::View = serde_json::from_str(original_view).unwrap();
    assert!(state.screens.is_empty() && view.screens.is_empty() && view.monitors.is_empty());
    assert!(
        view.monitor.is_none() && view.monitor_input.is_none() && view.monitor_inputs.is_empty()
    );
    assert!(!view.monitor_busy);
    let screen = ScreenInfo {
        screen: ScreenId::Monitor(Identity {
            maker: "XYZ".into(),
            model: 27,
            serial: 123,
            serial_text: None,
            name: None,
        }),
        name: "XYZ 0x001B".into(),
        enabled: true,
        input: 0x11,
    };
    state.screens.push(screen.clone());
    view.screens.push(screen);
    view.monitors.push("XYZ 0x001B".into());
    let new_state = serde_json::to_string(&state).unwrap();
    let new_view = serde_json::to_string(&view).unwrap();
    assert_eq!(serde_json::from_str::<State>(&new_state).unwrap(), state);
    assert_eq!(
        serde_json::from_str::<setup::View>(&new_view).unwrap(),
        view
    );
    let old: OldState = serde_json::from_str(&new_state).unwrap();
    assert_eq!(old.name, "Maple");
    assert_eq!(old.side, Some(Side::Here));
    assert!(old.follows && old.tv_reachable == Some(true));
    let old: OldView = serde_json::from_str(&new_view).unwrap();
    assert!(matches!(old.step, OldStep::Check) && old.done.hub);
    assert_eq!(old.tv.as_deref(), Some("Example TV"));
    assert_eq!(old.input, Some(2));
}
