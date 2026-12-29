use super::*;
use anyhow::bail;
use std::sync::Mutex;

const HDMI_1: &str = "com.webos.app.hdmi1";
const HDMI_2: &str = "com.webos.app.hdmi2";
const HDMI_3: &str = "com.webos.app.hdmi3";
const APP: &str = "example.player";
const WAIT: Duration = Duration::from_secs(5);

#[derive(Debug, PartialEq)]
enum Command {
    Switch(u8),
    Launch(String),
}

#[derive(Default)]
struct Screen {
    app: String,
    reported: String,
    pending_reads: Option<usize>,
    lagged_reads: usize,
    never_reports: Option<&'static str>,
    ignore_next_switch: bool,
    lose_after_switch: Option<&'static str>,
    connections: usize,
    lost: Option<usize>,
}

impl Screen {
    fn choose(&mut self, app: &str) {
        self.app = app.into();
        self.reported = app.into();
        self.pending_reads = None;
    }
}

struct StandIn {
    screen: Arc<Mutex<Screen>>,
    connection: usize,
    commands: mpsc::Sender<Command>,
}

impl StandIn {
    fn screen(&self) -> Result<std::sync::MutexGuard<'_, Screen>> {
        let screen = self.screen.lock().unwrap();
        if screen.lost == Some(self.connection) {
            bail!("the connection was lost");
        }
        Ok(screen)
    }

    fn show(&self, app: String, command: Command) -> Result<()> {
        let mut screen = self.screen()?;
        if std::mem::take(&mut screen.ignore_next_switch) {
            let _ = self.commands.send(command);
            return Ok(());
        }
        screen.pending_reads = None;
        if screen.never_reports != Some(app.as_str()) {
            if screen.lagged_reads == 0 {
                screen.reported.clone_from(&app);
            } else {
                screen.pending_reads = Some(screen.lagged_reads);
            }
        }
        if screen.lose_after_switch == Some(app.as_str()) {
            screen.lost = Some(self.connection);
            screen.lose_after_switch = None;
        }
        screen.app = app;
        let _ = self.commands.send(command);
        Ok(())
    }
}

impl TrialTv for StandIn {
    fn on_screen(&mut self) -> Result<String> {
        let mut screen = self.screen()?;
        if let Some(reads) = screen.pending_reads.take() {
            if reads == 0 {
                screen.reported = screen.app.clone();
            } else {
                screen.pending_reads = Some(reads - 1);
            }
        }
        Ok(screen.reported.clone())
    }

    fn switch_input(&mut self, hdmi: u8) -> Result<()> {
        self.show(format!("com.webos.app.hdmi{hdmi}"), Command::Switch(hdmi))
    }

    fn launch(&mut self, app: &str) -> Result<()> {
        self.show(app.into(), Command::Launch(app.into()))
    }
}

fn setup(app: &str) -> (Trial, Arc<Mutex<Screen>>, mpsc::Receiver<Command>) {
    let screen = Arc::new(Mutex::new(Screen {
        app: app.into(),
        reported: app.into(),
        ..Screen::default()
    }));
    let shared = screen.clone();
    let (commands, observed) = mpsc::channel();
    let trial = Trial::new(move || {
        let mut screen = shared.lock().unwrap();
        screen.connections += 1;
        Ok(Box::new(StandIn {
            screen: shared.clone(),
            connection: screen.connections,
            commands: commands.clone(),
        }))
    });
    (trial, screen, observed)
}

#[test]
fn only_the_four_hdmi_apps_identify_inputs() {
    for (app, input) in [
        (HDMI_1, 1),
        (HDMI_2, 2),
        (HDMI_3, 3),
        ("com.webos.app.hdmi4", 4),
    ] {
        assert_eq!(hdmi_input(app), Some(input));
    }
    for app in [APP, "", "com.webos.app.hdmi0", "com.webos.app.hdmi5"] {
        assert_eq!(hdmi_input(app), None);
    }
}

#[test]
fn confirming_keeps_the_tried_input_and_ends_the_countdown() {
    let (mut trial, screen, commands) = setup(HDMI_1);
    trial.start(2).unwrap();
    assert!((1..=8).contains(&trial.seconds_left()));
    assert!(trial.confirm().unwrap());
    assert_eq!(trial.seconds_left(), 0);
    assert!(!trial.confirm().unwrap());
    drop(trial);
    assert_eq!(screen.lock().unwrap().app, HDMI_2);
    assert_eq!(
        commands.into_iter().collect::<Vec<_>>(),
        [Command::Switch(2)]
    );
}

#[test]
fn cancelling_as_soon_as_the_countdown_starts_restores_a_slow_picture() {
    cancelling_a_slow_picture(false);
}

#[test]
fn cancelling_a_slow_picture_still_works_after_losing_the_switch_connection() {
    cancelling_a_slow_picture(true);
}

fn cancelling_a_slow_picture(disconnect: bool) {
    let (mut trial, screen, commands) = setup(HDMI_1);
    {
        let mut screen = screen.lock().unwrap();
        screen.lagged_reads = 2;
        screen.lose_after_switch = disconnect.then_some(HDMI_2);
    }
    trial.start(2).unwrap();
    assert_eq!(screen.lock().unwrap().reported, HDMI_2);
    assert!((1..=8).contains(&trial.seconds_left()));
    trial.cancel();
    drop(trial);
    assert_eq!(
        commands.into_iter().collect::<Vec<_>>(),
        [Command::Switch(2), Command::Switch(1)]
    );
    let screen = screen.lock().unwrap();
    assert_eq!(screen.reported, HDMI_1);
    assert_eq!(screen.connections, 1 + usize::from(disconnect));
}

#[test]
fn cancelling_restores_an_input_the_tv_never_reported() {
    cancelling_an_unreported_input(false);
}

#[test]
fn cancelling_restores_an_unreported_input_after_the_connection_is_lost() {
    cancelling_an_unreported_input(true);
}

fn cancelling_an_unreported_input(disconnect: bool) {
    let (mut trial, screen, commands) = setup(HDMI_1);
    screen.lock().unwrap().never_reports = Some(HDMI_2);
    trial.start(2).unwrap();
    {
        let mut screen = screen.lock().unwrap();
        assert_eq!(screen.app, HDMI_2);
        assert_eq!(screen.reported, HDMI_1);
        screen.lost = disconnect.then_some(1);
    }
    assert!((1..=8).contains(&trial.seconds_left()));
    trial.cancel();
    drop(trial);
    assert_eq!(
        commands.into_iter().collect::<Vec<_>>(),
        [Command::Switch(2), Command::Switch(1)]
    );
    let screen = screen.lock().unwrap();
    assert_eq!(screen.app, HDMI_1);
    assert_eq!(screen.connections, 1 + usize::from(disconnect));
}

#[test]
fn restoring_tries_once_more_if_the_picture_does_not_return() {
    let (mut trial, screen, commands) = setup(HDMI_1);
    trial.start(2).unwrap();
    screen.lock().unwrap().ignore_next_switch = true;
    trial.cancel();
    drop(trial);
    assert_eq!(
        commands.into_iter().collect::<Vec<_>>(),
        [Command::Switch(2), Command::Switch(1), Command::Switch(1)]
    );
    assert_eq!(screen.lock().unwrap().reported, HDMI_1);
}

#[test]
fn restoring_checks_the_picture_on_a_fresh_connection_if_the_check_is_interrupted() {
    let (mut trial, screen, commands) = setup(HDMI_1);
    trial.start(2).unwrap();
    {
        let mut screen = screen.lock().unwrap();
        screen.lagged_reads = 2;
        screen.lose_after_switch = Some(HDMI_1);
    }
    trial.cancel();
    drop(trial);
    assert_eq!(
        commands.into_iter().collect::<Vec<_>>(),
        [Command::Switch(2), Command::Switch(1)]
    );
    let screen = screen.lock().unwrap();
    assert_eq!(screen.reported, HDMI_1);
    assert_eq!(screen.connections, 2);
}

#[test]
fn an_unconfirmed_trial_restores_the_picture_on_its_own() {
    let (mut trial, screen, commands) = setup(HDMI_1);
    trial.duration = Duration::from_millis(20);
    trial.start(2).unwrap();
    assert_eq!(commands.recv_timeout(WAIT).unwrap(), Command::Switch(2));
    assert_eq!(commands.recv_timeout(WAIT).unwrap(), Command::Switch(1));
    assert_eq!(screen.lock().unwrap().app, HDMI_1);
    assert_eq!(trial.seconds_left(), 0);
    assert!(!trial.confirm().unwrap());
}

#[test]
fn cancelling_ends_the_trial_even_while_the_tv_is_busy() {
    let (mut trial, screen, commands) = setup(HDMI_1);
    trial.start(2).unwrap();

    let (done, cancelled) = mpsc::channel();
    let busy = screen.lock().unwrap();
    let caller = thread::spawn(move || {
        trial.cancel();
        done.send(trial).unwrap();
    });
    let result = cancelled.recv_timeout(WAIT);
    drop(busy);
    caller.join().unwrap();
    let mut trial = result.expect("cancelling waited for the TV");
    assert_eq!(trial.seconds_left(), 0);
    assert!(!trial.confirm().unwrap());
    assert_eq!(commands.recv_timeout(WAIT).unwrap(), Command::Switch(2));
    assert_eq!(commands.recv_timeout(WAIT).unwrap(), Command::Switch(1));
    assert_eq!(screen.lock().unwrap().app, HDMI_1);
}

#[test]
fn dropping_lets_the_worker_restore_without_waiting_for_the_tv() {
    let (mut trial, screen, commands) = setup(HDMI_1);
    trial.start(2).unwrap();

    let (done, dropped) = mpsc::channel();
    let busy = screen.lock().unwrap();
    let caller = thread::spawn(move || {
        drop(trial);
        done.send(()).unwrap();
    });
    let result = dropped.recv_timeout(WAIT);
    drop(busy);
    caller.join().unwrap();
    result.expect("dropping waited for the TV");
    assert_eq!(commands.recv_timeout(WAIT).unwrap(), Command::Switch(2));
    assert_eq!(commands.recv_timeout(WAIT).unwrap(), Command::Switch(1));
    assert_eq!(screen.lock().unwrap().app, HDMI_1);
}

#[test]
fn restoring_uses_a_fresh_connection_if_the_old_one_died() {
    let (mut trial, screen, commands) = setup(HDMI_1);
    trial.start(2).unwrap();
    screen.lock().unwrap().lost = Some(1);
    trial.cancel();
    assert_eq!(commands.recv_timeout(WAIT).unwrap(), Command::Switch(2));
    assert_eq!(commands.recv_timeout(WAIT).unwrap(), Command::Switch(1));
    let screen = screen.lock().unwrap();
    assert_eq!(screen.app, HDMI_1);
    assert_eq!(screen.connections, 2);
}

#[test]
fn restoring_an_app_launches_it_by_id() {
    let (mut trial, screen, commands) = setup(APP);
    trial.start(2).unwrap();
    trial.cancel();
    assert_eq!(commands.recv_timeout(WAIT).unwrap(), Command::Switch(2));
    assert_eq!(
        commands.recv_timeout(WAIT).unwrap(),
        Command::Launch(APP.into())
    );
    assert_eq!(screen.lock().unwrap().app, APP);
}

#[test]
fn restoring_leaves_a_picture_somebody_else_chose() {
    let (mut trial, screen, commands) = setup(HDMI_1);
    trial.start(2).unwrap();
    screen.lock().unwrap().choose(HDMI_3);
    drop(trial);
    assert_eq!(
        commands.into_iter().collect::<Vec<_>>(),
        [Command::Switch(2)]
    );
    assert_eq!(screen.lock().unwrap().app, HDMI_3);
}

#[test]
fn a_second_trial_switches_directly_and_returns_to_the_original_input() {
    replacing_a_trial(false, false);
}

#[test]
fn a_second_trial_switches_directly_after_the_connection_is_lost() {
    replacing_a_trial(false, true);
}

#[test]
fn a_second_trial_returns_to_the_input_somebody_else_chose() {
    replacing_a_trial(true, false);
}

#[test]
fn a_second_trial_returns_to_somebody_elses_input_after_the_connection_is_lost() {
    replacing_a_trial(true, true);
}

fn replacing_a_trial(external_change: bool, disconnect: bool) {
    let (mut trial, screen, commands) = setup(HDMI_1);
    screen.lock().unwrap().lagged_reads = 2;
    trial.start(2).unwrap();
    {
        let mut screen = screen.lock().unwrap();
        if external_change {
            screen.choose(HDMI_3);
        }
        screen.lost = disconnect.then_some(1);
    }
    trial.start(4).unwrap();
    trial.cancel();
    drop(trial);
    let (input, app) = if external_change {
        (3, HDMI_3)
    } else {
        (1, HDMI_1)
    };
    assert_eq!(
        commands.into_iter().collect::<Vec<_>>(),
        [
            Command::Switch(2),
            Command::Switch(4),
            Command::Switch(input)
        ]
    );
    let screen = screen.lock().unwrap();
    assert_eq!(screen.reported, app);
    assert_eq!(screen.connections, 1 + usize::from(disconnect));
}

#[test]
fn a_second_trial_keeps_the_original_input_when_the_previous_report_is_stale() {
    let (mut trial, screen, commands) = setup(HDMI_1);
    screen.lock().unwrap().never_reports = Some(HDMI_2);
    trial.start(2).unwrap();
    {
        let mut screen = screen.lock().unwrap();
        screen.reported = HDMI_3.into();
        screen.lost = Some(1);
    }
    trial.start(4).unwrap();
    trial.cancel();
    drop(trial);
    assert_eq!(
        commands.into_iter().collect::<Vec<_>>(),
        [Command::Switch(2), Command::Switch(4), Command::Switch(1)]
    );
    assert_eq!(screen.lock().unwrap().reported, HDMI_1);
}

#[test]
fn a_second_trial_restores_the_original_input_even_when_trying_the_same_input() {
    let (mut trial, screen, commands) = setup(HDMI_1);
    trial.start(2).unwrap();
    trial.start(2).unwrap();
    drop(trial);
    assert_eq!(
        commands.into_iter().collect::<Vec<_>>(),
        [Command::Switch(2), Command::Switch(1)]
    );
    assert_eq!(screen.lock().unwrap().app, HDMI_1);
}

#[test]
fn trying_the_current_input_sends_no_switches() {
    let (mut trial, screen, commands) = setup(HDMI_2);
    trial.start(2).unwrap();
    drop(trial);
    assert!(commands.into_iter().next().is_none());
    assert_eq!(screen.lock().unwrap().app, HDMI_2);
}

#[test]
fn standby_refuses_the_trial_without_switching() {
    let (mut trial, _, commands) = setup("");
    let error = trial.start(2).unwrap_err();
    assert!(error.to_string().contains("standby"));
    assert_eq!(trial.seconds_left(), 0);
    assert!(!trial.confirm().unwrap());
    drop(trial);
    assert!(commands.into_iter().next().is_none());
}
