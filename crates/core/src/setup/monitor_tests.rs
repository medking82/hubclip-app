use super::*;
use crate::monitor::Ddc;

#[derive(Default)]
pub(super) struct Screens {
    found: Mutex<Vec<Display>>,
    pub(super) no_tv: AtomicBool,
    pub(super) search_fails: AtomicBool,
    pub(super) save_fails: AtomicBool,
    pub(super) elapsed: AtomicU64,
}

#[derive(Clone)]
struct Display {
    target: MonitorTarget,
    ddc: Arc<Simulated>,
}

impl Display {
    fn new(serial: u32, connector: &str) -> Self {
        let ddc = Arc::new(Simulated::default());
        ddc.input.store(0x11, SeqCst);
        Self {
            target: MonitorTarget {
                identity: Identity {
                    maker: "XYZ".into(),
                    model: 27,
                    serial,
                    serial_text: None,
                    name: Some("XYZ 27".into()),
                },
                connector: connector.into(),
            },
            ddc,
        }
    }
}

#[derive(Default)]
struct Simulated {
    input: AtomicU8,
    opens: AtomicUsize,
    reads: AtomicUsize,
    caps: AtomicUsize,
    writes: AtomicUsize,
    denied: AtomicUsize,
    ambiguous_bus: AtomicBool,
    silent: AtomicBool,
    block: AtomicBool,
    bytes: Mutex<Option<Vec<u8>>>,
}

impl Drop for Simulated {
    fn drop(&mut self) {
        assert_eq!(self.writes.load(SeqCst), 0);
    }
}

struct Connection(Arc<Simulated>);

impl Ddc for Connection {
    fn read_input(&mut self) -> Result<u16> {
        self.0.reads.fetch_add(1, SeqCst);
        until(|| !self.0.block.load(SeqCst));
        if self.0.silent.load(SeqCst) {
            bail!("no reply");
        }
        Ok(u16::from(self.0.input.load(SeqCst)))
    }

    fn write_input(&mut self, _: u8) -> Result<()> {
        self.0.writes.fetch_add(1, SeqCst);
        bail!("the wizard must never switch a monitor");
    }

    fn capabilities(&mut self) -> Result<Vec<u8>> {
        self.0.caps.fetch_add(1, SeqCst);
        until(|| !self.0.block.load(SeqCst));
        self.0
            .bytes
            .lock()
            .unwrap()
            .clone()
            .ok_or_else(|| anyhow::anyhow!("no capabilities"))
    }
}

impl Screens {
    pub(super) fn list(&self) -> Vec<MonitorTarget> {
        self.found
            .lock()
            .unwrap()
            .iter()
            .map(|display| display.target.clone())
            .collect()
    }

    pub(super) fn open(&self, target: &MonitorTarget) -> Result<ReadOnly, MonitorError> {
        let found = self.found.lock().unwrap();
        let mut matches = found
            .iter()
            .filter(|display| display.target.identity == target.identity);
        let display = matches.next().ok_or(MonitorError::Silent)?;
        if matches.next().is_some() || display.ddc.ambiguous_bus.load(SeqCst) {
            return Err(MonitorError::Alike);
        }
        if display.target.connector != target.connector {
            return Err(MonitorError::Silent);
        }
        let sim = &display.ddc;
        sim.opens.fetch_add(1, SeqCst);
        if sim
            .denied
            .try_update(SeqCst, SeqCst, |left| left.checked_sub(1))
            .is_ok()
        {
            return Err(MonitorError::Permission);
        }
        Ok(ReadOnly::new(Connection(sim.clone())))
    }
}

fn displays(host: &Fake, monitors: &[&Display]) {
    *host.screens.found.lock().unwrap() = monitors.iter().map(|&display| display.clone()).collect();
}

fn choose(wizard: &Wizard, tv: Option<usize>, monitors: &[usize]) -> View {
    wizard.ask(Ask::UseScreens {
        tv,
        monitors: monitors.to_vec(),
    })
}

fn find(wizard: &Wizard) -> View {
    wizard.ask(Ask::FindTv);
    look(wizard, Step::TvFound)
}

fn ready(wizard: &Wizard, step: Step) -> View {
    let mut view = wizard.ask(Ask::Look);
    until(|| {
        view = wizard.ask(Ask::Look);
        view.step == step && !view.monitor_busy
    });
    view
}

fn configured(wizard: &Wizard) -> View {
    wizard.ask(Ask::Skip);
    look(wizard, Step::Code);
    wizard.ask(Ask::Skip)
}

#[test]
fn a_monitor_can_be_set_up_when_tv_search_fails_or_finds_nothing() {
    for failed in [false, true] {
        let host = Fake::new();
        host.screens.no_tv.store(true, SeqCst);
        host.screens.search_fails.store(failed, SeqCst);
        let monitor = Display::new(27, "card0-DP-1");
        monitor.ddc.input.store(0xee, SeqCst);
        displays(&host, &[&monitor]);
        let wizard = host.wizard();
        let found = find(&wizard);
        assert!(found.tvs.is_empty());
        assert_eq!(found.monitors, ["XYZ 27"]);
        assert_eq!(monitor.ddc.opens.load(SeqCst), 0);
        choose(&wizard, None, &[0]);
        assert_eq!(look(&wizard, Step::MonitorInput).monitor_input, Some(0xee));
        wizard.ask(Ask::ConfirmInput);
        look(&wizard, Step::Learn);
        let check = configured(&wizard);
        assert_eq!(check.step, Step::Check);
        assert_eq!(
            check.screens,
            [ScreenInfo {
                screen: ScreenId::Monitor(monitor.target.identity.clone()),
                name: "XYZ 27".into(),
                input: 0xee,
                enabled: true,
            }]
        );
        assert!(!host.wizard().needed());
        assert_eq!(monitor.ddc.writes.load(SeqCst), 0);
    }
}

#[test]
fn a_tv_and_two_monitors_are_set_up_in_the_chosen_order_without_monitor_writes() {
    let host = Fake::new();
    let first = Display::new(27, "card0-DP-1");
    let second = Display::new(28, "card1-DP-2");
    displays(&host, &[&first, &second]);
    let wizard = host.wizard();
    assert_eq!(find(&wizard).monitors, ["XYZ 27 (DP-1)", "XYZ 27 (DP-2)"]);
    choose(&wizard, Some(0), &[1, 1, 0]);
    look(&wizard, Step::Hdmi);
    assert_eq!(second.ddc.opens.load(SeqCst), 0);
    wizard.ask(Ask::ConfirmInput);
    assert_eq!(
        ready(&wizard, Step::MonitorInput).monitor.as_deref(),
        Some("XYZ 27 (DP-2)")
    );
    assert_eq!(first.ddc.opens.load(SeqCst), 0);
    wizard.ask(Ask::ConfirmInput);
    until(|| ready(&wizard, Step::MonitorInput).monitor.as_deref() == Some("XYZ 27 (DP-1)"));
    wizard.ask(Ask::ConfirmInput);
    look(&wizard, Step::Learn);
    let check = configured(&wizard);
    assert_eq!(
        check
            .screens
            .iter()
            .map(|screen| screen.screen.clone())
            .collect::<Vec<_>>(),
        [
            ScreenId::Tv,
            ScreenId::Monitor(second.target.identity),
            ScreenId::Monitor(first.target.identity),
        ]
    );
    assert_eq!(check.screens[0].name, "Test screen");
    assert_eq!(
        first.ddc.writes.load(SeqCst) + second.ddc.writes.load(SeqCst),
        0
    );
}

#[test]
fn permission_can_arrive_late_or_stay_missing_for_three_seconds() {
    for granted in [true, false] {
        let host = Fake::new();
        let monitor = Display::new(27, "card0-DP-1");
        monitor
            .ddc
            .denied
            .store(if granted { 4 } else { usize::MAX }, SeqCst);
        displays(&host, &[&monitor]);
        let wizard = host.wizard();
        find(&wizard);
        choose(&wizard, None, &[0]);
        assert_eq!(look(&wizard, Step::MonitorAllow).trouble, None);
        assert_eq!(monitor.ddc.opens.load(SeqCst), 1);
        let waiting = wizard.ask(Ask::MonitorAllowed);
        assert_eq!(waiting.step, Step::MonitorAllow);
        assert!(waiting.monitor_busy);
        if granted {
            assert_eq!(look(&wizard, Step::MonitorInput).monitor_input, Some(0x11));
            assert_eq!(monitor.ddc.opens.load(SeqCst), 5);
            assert_eq!(host.screens.elapsed.load(SeqCst), 150);
        } else {
            assert_eq!(
                ready(&wizard, Step::MonitorAllow).trouble,
                Some(Trouble::NotAllowed)
            );
            assert_eq!(host.screens.elapsed.load(SeqCst), 3000);
            assert_eq!(monitor.ddc.reads.load(SeqCst), 0);
        }
    }
}

#[test]
fn a_silent_monitor_is_opened_afresh_on_each_try_and_can_be_retried() {
    let host = Fake::new();
    let monitor = Display::new(27, "card0-DP-1");
    monitor.ddc.silent.store(true, SeqCst);
    displays(&host, &[&monitor]);
    let wizard = host.wizard();
    find(&wizard);
    choose(&wizard, None, &[0]);
    assert_eq!(look(&wizard, Step::MonitorSilent).trouble, None);
    assert_eq!(monitor.ddc.opens.load(SeqCst), 3);
    monitor.ddc.silent.store(false, SeqCst);
    assert_eq!(wizard.ask(Ask::RetryMonitor).step, Step::MonitorSilent);
    look(&wizard, Step::MonitorInput);
    assert_eq!(monitor.ddc.opens.load(SeqCst), 4);
    displays(&host, &[]);
    wizard.ask(Ask::Back);
    choose(&wizard, None, &[0]);
    look(&wizard, Step::MonitorSilent);
}

#[test]
fn the_picker_uses_advertised_inputs_or_defaults_and_includes_the_read_value() {
    for bytes in [
        None,
        Some(b"(vcp(10))".to_vec()),
        Some(b"(vcp(60(12 1B 12)))".to_vec()),
    ] {
        let host = Fake::new();
        let monitor = Display::new(27, "card0-DP-1");
        monitor.ddc.input.store(0xff, SeqCst);
        *monitor.ddc.bytes.lock().unwrap() = bytes.clone();
        displays(&host, &[&monitor]);
        let wizard = host.wizard();
        find(&wizard);
        choose(&wizard, None, &[0]);
        look(&wizard, Step::MonitorInput);
        let busy = wizard.ask(Ask::PickInput);
        assert_eq!(busy.step, Step::MonitorPick);
        assert!(busy.monitor_busy && busy.monitor_inputs.is_empty());
        let picked = ready(&wizard, Step::MonitorPick);
        let expected = if bytes.as_deref() == Some(b"(vcp(60(12 1B 12)))") {
            vec![0x12, 0x1b, 0xff]
        } else {
            vec![0x0f, 0x10, 0x11, 0x12, 0x1b, 0xff]
        };
        assert_eq!(picked.monitor_inputs, expected);
        assert_eq!(wizard.ask(Ask::UseMonitorInput(0x44)), picked);
        host.screens.save_fails.store(true, SeqCst);
        wizard.ask(Ask::UseMonitorInput(0x1b));
        until(|| wizard.ask(Ask::Look).trouble == Some(Trouble::CouldNotSave));
        assert_eq!(wizard.ask(Ask::Look).step, Step::MonitorPick);
        host.screens.save_fails.store(false, SeqCst);
        wizard.ask(Ask::UseMonitorInput(0x1b));
        assert_eq!(look(&wizard, Step::Learn).screens[0].input, 0x1b);
        assert_eq!(monitor.ddc.writes.load(SeqCst), 0);
    }
}

#[test]
fn skipping_one_monitor_keeps_the_next_and_back_from_learn_reads_the_last() {
    let host = Fake::new();
    let first = Display::new(27, "card0-DP-1");
    let last = Display::new(28, "card0-DP-2");
    displays(&host, &[&first, &last]);
    let wizard = host.wizard();
    find(&wizard);
    choose(&wizard, None, &[0, 1]);
    look(&wizard, Step::MonitorInput);
    wizard.ask(Ask::ConfirmInput);
    until(|| ready(&wizard, Step::MonitorInput).monitor.as_deref() == Some("XYZ 27 (DP-2)"));
    wizard.ask(Ask::Skip);
    assert_eq!(look(&wizard, Step::Learn).screens.len(), 1);
    last.ddc.input.store(0x10, SeqCst);
    wizard.ask(Ask::Back);
    let back = ready(&wizard, Step::MonitorInput);
    assert_eq!(back.monitor_input, Some(0x10));
    assert_eq!(
        back.screens[0].screen,
        ScreenId::Monitor(first.target.identity)
    );
}

fn monitor_step(host: &Fake, wizard: &Wizard, monitor: &Display, step: Step) {
    if step == Step::MonitorAllow {
        monitor.ddc.denied.store(1, SeqCst);
    }
    if step == Step::MonitorSilent {
        monitor.ddc.silent.store(true, SeqCst);
    }
    displays(host, &[monitor]);
    find(wizard);
    choose(wizard, None, &[0]);
    if step == Step::MonitorPick {
        look(wizard, Step::MonitorInput);
        wizard.ask(Ask::PickInput);
    }
    ready(wizard, step);
}

const MONITOR_STEPS: [Step; 4] = [
    Step::MonitorAllow,
    Step::MonitorInput,
    Step::MonitorPick,
    Step::MonitorSilent,
];

#[test]
fn back_from_the_picker_keeps_the_read_value_and_other_monitor_steps_show_the_list() {
    for step in MONITOR_STEPS {
        let host = Fake::new();
        let monitor = Display::new(27, "card0-DP-1");
        let wizard = host.wizard();
        monitor_step(&host, &wizard, &monitor, step);
        if step == Step::MonitorPick {
            let back = wizard.ask(Ask::Back);
            assert_eq!(back.step, Step::MonitorInput);
            assert_eq!(back.monitor_input, Some(0x11));
            assert!(back.monitor_inputs.is_empty());
        }
        let back = wizard.ask(Ask::Back);
        assert_eq!(back.step, Step::TvFound);
        assert_eq!(back.tvs, ["Test screen"]);
        assert_eq!(back.monitors, ["XYZ 27"]);
        assert!(back.monitor.is_none());
    }
}

#[test]
fn an_idle_monitor_page_stays_when_the_window_disappears() {
    for step in MONITOR_STEPS {
        let host = Fake::new();
        let monitor = Display::new(27, "card0-DP-1");
        let wizard = host.wizard();
        monitor_step(&host, &wizard, &monitor, step);
        host.elapsed.store(16, SeqCst);
        assert_eq!(wizard.ask(Ask::Look).step, step);
    }
}

#[test]
fn a_busy_monitor_page_returns_to_the_list_and_cancels_further_reads() {
    for (step, ask) in [
        (Step::MonitorAllow, Ask::MonitorAllowed),
        (Step::MonitorSilent, Ask::RetryMonitor),
        (Step::MonitorInput, Ask::Skip),
        (Step::MonitorPick, Ask::PickInput),
        (
            Step::TvFound,
            Ask::UseScreens {
                tv: None,
                monitors: vec![0],
            },
        ),
    ] {
        let host = Fake::new();
        let monitor = Display::new(27, "card0-DP-1");
        let next = Display::new(28, "card0-DP-2");
        let wizard = host.wizard();
        match step {
            Step::TvFound => {
                displays(&host, &[&monitor]);
                find(&wizard);
            }
            Step::MonitorInput => {
                displays(&host, &[&next, &monitor]);
                find(&wizard);
                choose(&wizard, None, &[0, 1]);
                look(&wizard, Step::MonitorInput);
            }
            Step::MonitorPick => monitor_step(&host, &wizard, &monitor, Step::MonitorInput),
            _ => monitor_step(&host, &wizard, &monitor, step),
        }
        let reads = monitor.ddc.reads.load(SeqCst);
        let opens = monitor.ddc.opens.load(SeqCst);
        monitor.ddc.block.store(true, SeqCst);
        let busy = wizard.ask(ask);
        assert!(busy.monitor_busy);
        assert_eq!(busy.step, step);
        until(|| monitor.ddc.reads.load(SeqCst) > reads || monitor.ddc.caps.load(SeqCst) > 0);
        let (send, receive) = mpsc::channel();
        thread::scope(|scope| {
            scope.spawn(|| send.send(wizard.ask(Ask::Look)).unwrap());
            let look = receive.recv_timeout(Duration::from_millis(100));
            if look.is_err() {
                monitor.ddc.block.store(false, SeqCst);
            }
            assert!(look.unwrap().monitor_busy);
        });
        host.elapsed.store(16, SeqCst);
        assert!(!look(&wizard, Step::TvFound).monitor_busy);
        monitor.ddc.silent.store(true, SeqCst);
        monitor.ddc.block.store(false, SeqCst);
        let _work = wizard.inner.monitor_work.lock().unwrap();
        assert_eq!(monitor.ddc.opens.load(SeqCst), opens + 1);
        assert_eq!(wizard.ask(Ask::Look).step, Step::TvFound);
    }
}

#[test]
fn the_second_computer_sets_up_its_own_monitors_after_its_tv() {
    for tv in [false, true] {
        for has_monitor in [false, true] {
            let host = Fake::new();
            host.screens.no_tv.store(!tv, SeqCst);
            let monitor = Display::new(27, "card0-DP-1");
            if has_monitor {
                displays(&host, &[&monitor]);
            }
            let wizard = host.wizard();
            wizard.ask(Ask::GoJoin);
            wizard.ask(Ask::Join(Digits("234567".into())));
            if tv {
                look(&wizard, Step::Hdmi);
                wizard.ask(Ask::ConfirmInput);
            }
            if has_monitor {
                let found = look(&wizard, Step::TvFound);
                assert!(found.tvs.is_empty());
                assert_eq!(found.monitors, ["XYZ 27"]);
                if tv {
                    assert_eq!(wizard.ask(Ask::Back).step, Step::Hdmi);
                    wizard.ask(Ask::ConfirmInput);
                    look(&wizard, Step::TvFound);
                }
                choose(&wizard, None, &[0]);
                look(&wizard, Step::MonitorInput);
                wizard.ask(Ask::ConfirmInput);
            }
            let check = look(&wizard, Step::Check);
            assert!(check.joined);
            assert_eq!(
                check.screens.len(),
                usize::from(tv) + usize::from(has_monitor)
            );
            if has_monitor {
                monitor.ddc.input.store(0x12, SeqCst);
                wizard.ask(Ask::Back);
                assert_eq!(ready(&wizard, Step::MonitorInput).monitor_input, Some(0x12));
            }
        }
    }
}

#[test]
fn typing_the_tvs_address_offers_the_monitors_again_and_skipping_the_address_drops_them() {
    for skip in [false, true] {
        let host = Fake::new();
        let monitor = Display::new(27, "card0-DP-1");
        displays(&host, &[&monitor]);
        let wizard = host.wizard();
        find(&wizard);
        assert_eq!(wizard.ask(Ask::NotThisTv).step, Step::TvNone);
        if skip {
            assert_eq!(wizard.ask(Ask::Skip).step, Step::Learn);
            assert_eq!(monitor.ddc.opens.load(SeqCst), 0);
        } else {
            wizard.ask(Ask::UseAddress("192.0.2.42".into()));
            look(&wizard, Step::Hdmi);
            wizard.ask(Ask::ConfirmInput);
            let found = look(&wizard, Step::TvFound);
            assert!(found.tvs.is_empty());
            assert_eq!(found.monitors, ["XYZ 27"]);
            choose(&wizard, None, &[0]);
            look(&wizard, Step::MonitorInput);
        }
    }
}

#[test]
fn a_screens_search_checks_a_known_hub_or_learns_an_unknown_hub() {
    for known in [false, true] {
        for skip in [false, true] {
            let host = Fake::new();
            if known {
                host.store.hub(&Model::default()).unwrap();
            }
            let monitor = Display::new(27, "card0-DP-1");
            displays(&host, &[&monitor]);
            let wizard = host.wizard();
            wizard.ask(Ask::Open(Some(Item::Screens)));
            look(&wizard, Step::TvFound);
            if skip {
                wizard.ask(Ask::Skip);
            } else {
                choose(&wizard, None, &[0]);
                look(&wizard, Step::MonitorInput);
                wizard.ask(Ask::ConfirmInput);
            }
            look(&wizard, if known { Step::Check } else { Step::Learn });
            if known {
                let back = wizard.ask(Ask::Back);
                assert_eq!(back.step, Step::TvFound);
                assert_eq!(back.screens.len(), usize::from(!skip));
            }
        }
    }
}

#[test]
fn indistinguishable_monitors_are_reported_and_an_lg_tv_is_left_out() {
    let host = Fake::new();
    let a = Display::new(27, "card0-DP-1");
    let b = Display::new(27, "card0-DP-2");
    let mut lg = Display::new(28, "card0-HDMI-A-1");
    lg.target.identity.maker = "GSM".into();
    lg.target.identity.name = Some("LG TV Mock".into());
    let mut ordinary = Display::new(29, "card0-DP-3");
    ordinary.target.identity.maker = "GSM".into();
    ordinary.target.identity.name = None;
    ordinary.ddc.ambiguous_bus.store(true, SeqCst);
    displays(&host, &[&a, &b, &lg, &ordinary]);
    let wizard = host.wizard();
    let found = find(&wizard);
    assert_eq!(
        found.monitors,
        ["XYZ 27 (DP-1)", "XYZ 27 (DP-2)", "GSM 0x001B"]
    );
    for index in [0, 2] {
        choose(&wizard, None, &[index]);
        assert_eq!(
            look(&wizard, Step::MonitorSilent).trouble,
            Some(Trouble::MonitorsAlike)
        );
        wizard.ask(Ask::Back);
    }
    assert_eq!(
        a.ddc.opens.load(SeqCst) + b.ddc.opens.load(SeqCst) + lg.ddc.opens.load(SeqCst),
        0
    );
}

#[test]
fn an_empty_or_invalid_selection_keeps_the_list_and_use_tv_chooses_only_the_tv() {
    let host = Fake::new();
    let monitor = Display::new(27, "card0-DP-1");
    displays(&host, &[&monitor]);
    let wizard = host.wizard();
    let found = find(&wizard);
    for (tv, monitors) in [(None, vec![]), (Some(2), vec![0]), (Some(0), vec![0, 2])] {
        assert_eq!(choose(&wizard, tv, &monitors), found);
    }
    wizard.ask(Ask::UseTv(0));
    look(&wizard, Step::Hdmi);
    wizard.ask(Ask::ConfirmInput);
    look(&wizard, Step::Learn);
    assert_eq!(monitor.ddc.opens.load(SeqCst), 0);
}

#[test]
fn skipping_the_tvs_steps_continues_with_the_selected_monitors() {
    for step in [
        Step::TvAllow,
        Step::TvNone,
        Step::Hdmi,
        Step::HdmiPick,
        Step::HdmiTry,
    ] {
        let host = Fake::new();
        let monitor = Display::new(27, "card0-DP-1");
        displays(&host, &[&monitor]);
        if step == Step::TvAllow {
            host.block_prompt.store(true, SeqCst);
        }
        if step == Step::TvNone {
            *host.refusal.lock().unwrap() = Some(Trouble::TvUnreachable);
        }
        if matches!(step, Step::HdmiPick | Step::HdmiTry) {
            host.picture.store(0, SeqCst);
        }
        let wizard = host.wizard();
        find(&wizard);
        choose(&wizard, Some(0), &[0]);
        if step == Step::HdmiTry {
            look(&wizard, Step::HdmiPick);
            wizard.ask(Ask::TryInput(2));
        }
        look(&wizard, step);
        wizard.ask(Ask::Skip);
        assert_eq!(look(&wizard, Step::MonitorInput).monitor_input, Some(0x11));
    }
}

#[test]
fn a_changed_identity_replaces_only_a_disconnected_monitor_with_the_same_usable_serial() {
    for (serial, old_connected, replace) in
        [(123, false, true), (123, true, false), (1, false, false)]
    {
        let host = Fake::new();
        let mut old = Display::new(serial, "card0-DP-1");
        old.target.identity.name = Some("First name".into());
        let new = Display::new(serial, "card0-DP-2");
        let file = host.store.dir.join("config.toml");
        fs::write(&file, format!(
            "# Keep this\n[[monitor]] # Keep the heading\nmaker = 'XYZ'\nmodel = 0x1b\nserial = {serial}\nname = 'First name' # Keep the name comment\ninput = 0x12\nenabled = false\n"
        )).unwrap();
        host.store.live.reload_written(&host.store.dir);
        if old_connected {
            displays(&host, &[&old, &new]);
        } else {
            displays(&host, &[&new]);
        }
        let wizard = host.wizard();
        find(&wizard);
        choose(&wizard, None, &[usize::from(old_connected)]);
        look(&wizard, Step::MonitorInput);
        wizard.ask(Ask::ConfirmInput);
        look(&wizard, Step::Learn);
        let (_, current) = host.store.live.current();
        let monitors = &current.config.monitors;
        assert_eq!(monitors.len(), if replace { 1 } else { 2 });
        assert_eq!(monitors.last().unwrap().identity(), new.target.identity);
        assert!(monitors.last().unwrap().enabled);
        let text = fs::read_to_string(file).unwrap();
        assert!(text.contains("# Keep the heading") && text.contains("# Keep the name comment"));
    }
}

#[test]
fn a_joined_computer_with_only_the_lg_tv_edid_goes_straight_to_check() {
    let host = Fake::new();
    host.screens.no_tv.store(true, SeqCst);
    let mut lg = Display::new(27, "card0-HDMI-A-1");
    lg.target.identity.maker = "GSM".into();
    lg.target.identity.name = Some("LG TV Mock".into());
    displays(&host, &[&lg]);
    let wizard = host.wizard();
    wizard.ask(Ask::GoJoin);
    wizard.ask(Ask::Join(Digits("234567".into())));
    let check = look(&wizard, Step::Check);
    assert!(check.monitors.is_empty() && check.screens.is_empty());
    assert_eq!(lg.ddc.opens.load(SeqCst), 0);
}

#[test]
fn the_second_computer_can_skip_the_monitor_list_and_go_back_to_its_saved_tv() {
    let host = Fake::new();
    let monitor = Display::new(27, "card0-DP-1");
    displays(&host, &[&monitor]);
    let wizard = host.wizard();
    wizard.ask(Ask::GoJoin);
    wizard.ask(Ask::Join(Digits("234567".into())));
    look(&wizard, Step::Hdmi);
    wizard.ask(Ask::ConfirmInput);
    look(&wizard, Step::TvFound);
    let check = wizard.ask(Ask::Skip);
    assert_eq!(check.step, Step::Check);
    assert_eq!(check.screens[0].screen, ScreenId::Tv);
    assert_eq!(wizard.ask(Ask::Back).step, Step::Hdmi);
    assert_eq!(monitor.ddc.opens.load(SeqCst), 0);
}

#[test]
fn the_examples_for_pictures_are_what_a_computer_with_a_monitor_shows() {
    for tv in [Some("Test screen"), None] {
        let host = Fake::new();
        host.screens.no_tv.store(tv.is_none(), SeqCst);
        let monitor = Display::new(27, "card0-DP-1");
        monitor.ddc.denied.store(1, SeqCst);
        *monitor.ddc.bytes.lock().unwrap() = Some(b"(vcp(60(0F 10 11 1B)))".to_vec());
        displays(&host, &[&monitor]);
        let screen = ScreenInfo {
            screen: ScreenId::Monitor(monitor.target.identity.clone()),
            name: "XYZ 27".into(),
            input: 0x11,
            enabled: true,
        };
        let wizard = host.wizard();
        let step = |step| {
            let example =
                View::example_with_monitors(step, tv, std::slice::from_ref(&screen), PEER);
            same_picture(ready(&wizard, step), example);
        };
        step(Step::Welcome);
        wizard.ask(Ask::FindTv);
        step(Step::TvFound);
        choose(&wizard, tv.map(|_| 0), &[0]);
        if tv.is_some() {
            step(Step::Hdmi);
            wizard.ask(Ask::ConfirmInput);
        }
        step(Step::MonitorAllow);
        monitor.ddc.silent.store(true, SeqCst);
        wizard.ask(Ask::MonitorAllowed);
        step(Step::MonitorSilent);
        monitor.ddc.silent.store(false, SeqCst);
        wizard.ask(Ask::RetryMonitor);
        step(Step::MonitorInput);
        wizard.ask(Ask::PickInput);
        step(Step::MonitorPick);
        wizard.ask(Ask::UseMonitorInput(0x11));
        until(|| wizard.ask(Ask::Look).step == Step::Learn);
        *host.learned.lock().unwrap() = Some(Learned::Known(Model::default()));
        step(Step::Learned);
        wizard.ask(Ask::ShowDigits);
        until(|| wizard.ask(Ask::Look).digits.is_some());
        step(Step::Code);
        host.offer_taken.store(true, SeqCst);
        step(Step::Check);
    }
}

#[test]
fn a_tvs_saved_name_stays_when_it_is_typed_by_address_or_switched() {
    let host = Fake::new();
    let wizard = host.wizard();
    find_tv(&wizard);
    wizard.ask(Ask::UseTv(0));
    look(&wizard, Step::Hdmi);
    wizard.ask(Ask::ConfirmInput);
    look(&wizard, Step::Learn);
    let name = || host.store.live.current().1.config.tv.name.clone();
    assert_eq!(name().as_deref(), Some("Test screen"));

    let wizard = host.wizard();
    wizard.ask(Ask::FindTv);
    look(&wizard, Step::TvFound);
    wizard.ask(Ask::NotThisTv);
    wizard.ask(Ask::UseAddress(TV.into()));
    look(&wizard, Step::Hdmi);
    wizard.ask(Ask::ConfirmInput);
    look(&wizard, Step::Learn);
    assert_eq!(configured(&wizard).tv.as_deref(), Some("Test screen"));

    host.store.enable_screen(&ScreenId::Tv, false).unwrap();
    host.store.enable_screen(&ScreenId::Tv, true).unwrap();
    assert_eq!(name().as_deref(), Some("Test screen"));
    assert_eq!(host.present().screens[0].name, "Test screen");
    host.store.remove_screen(&ScreenId::Tv).unwrap();
    assert_eq!(name(), None);
}
