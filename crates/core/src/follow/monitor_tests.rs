use super::*;
use crate::monitor::{Ddc, Monitor};
use std::num::NonZeroUsize;
use std::sync::Mutex;
use std::sync::atomic::AtomicUsize;
use std::sync::mpsc::Sender;

const LIMIT: Duration = Duration::from_secs(3);
const INPUT: u8 = 0x11;
const OTHER: u16 = 0x12;

fn next<T>(receive: &Receiver<T>) -> T {
    receive.recv_timeout(LIMIT).unwrap()
}

fn config(model: u16) -> MonitorConfig {
    MonitorConfig {
        enabled: true,
        maker: "XYZ".into(),
        model,
        serial: 1234,
        serial_text: None,
        name: None,
        input: INPUT,
    }
}

enum Command {
    Press,
    Side(Side),
}

struct Watch {
    commands: Sender<Command>,
    applied: Receiver<()>,
    events: Receiver<Event>,
}

impl Watch {
    fn apply(&self, command: Command) {
        self.commands.send(command).unwrap();
        next(&self.applied);
    }

    fn press(&self) {
        self.apply(Command::Press);
    }

    fn note(&self) -> String {
        match next(&self.events) {
            Event::Note(text) => text,
            event => panic!("expected a monitor note, got {event:?}"),
        }
    }
}

fn with_watch(model: &Model, screens: Screens<'_>, test: impl FnOnce(Watch)) {
    let live = Live::default();
    let stop = Stop::default();
    let (commands, receive) = mpsc::channel();
    let (applied, done) = mpsc::channel();
    let (report, events) = mpsc::channel();
    thread::scope(|scope| {
        let worker = scope.spawn(|| {
            let generation = live.pause_state().generation;
            dispatch(
                model,
                &live,
                &stop,
                &|event| {
                    let _ = report.send(event);
                },
                &screens,
                move |report, pressed| {
                    for command in receive {
                        match command {
                            Command::Press => pressed(Instant::now(), Duration::ZERO, generation),
                            Command::Side(side) => report(Event::Side(side)),
                        }
                        let _ = applied.send(());
                    }
                    Ok(())
                },
            )
            .unwrap()
            .unwrap();
        });
        test(Watch {
            commands,
            applied: done,
            events,
        });
        worker.join().unwrap();
    });
}

struct DdcFake<R, W>(R, W);

impl<R, W> Ddc for DdcFake<R, W>
where
    R: FnMut() -> Result<u16>,
    W: FnMut(u8) -> Result<()>,
{
    fn read_input(&mut self) -> Result<u16> {
        (self.0)()
    }

    fn write_input(&mut self, input: u8) -> Result<()> {
        assert_eq!(input, INPUT);
        (self.1)(input)
    }

    fn capabilities(&mut self) -> Result<Vec<u8>> {
        panic!("following never asks for capabilities")
    }
}

fn monitor(
    read: impl FnMut() -> Result<u16> + 'static,
    write: impl FnMut(u8) -> Result<()> + 'static,
) -> Box<dyn Screen> {
    Box::new(
        Monitor::new(DdcFake(read, write), INPUT).with_read_back(Duration::ZERO, NonZeroUsize::MIN),
    )
}

fn changing_reads(after_write: impl FnOnce() -> Result<u16>) -> impl FnMut() -> Result<u16> {
    let mut first = true;
    let mut after_write = Some(after_write);
    move || {
        if std::mem::take(&mut first) {
            Ok(OTHER)
        } else {
            after_write.take().unwrap()()
        }
    }
}

struct TvFake(Option<(Sender<()>, Receiver<()>)>, Option<Receiver<()>>);

impl Screen for TvFake {
    fn check(&mut self) -> Result<()> {
        Ok(())
    }

    fn show_following(&mut self, press: Press<'_>) -> Result<Option<Switched>> {
        if let Some(ready) = self.1.take() {
            next(&ready);
        }
        press.send(|| self.show()).transpose()
    }

    fn show(&mut self) -> Result<Switched> {
        if let Some((entered, release)) = &self.0 {
            entered.send(()).unwrap();
            next(release);
        }
        Ok(Switched::Done)
    }
}

#[test]
fn a_hung_switch_on_either_screen_leaves_the_other_free_to_switch() {
    for tv_hangs in [true, false] {
        let (entered, hanging) = mpsc::channel();
        let (release, wait) = mpsc::channel();
        let (hold, ready) = mpsc::channel();
        let ready = Mutex::new(Some(ready));
        let hang = Mutex::new(Some((entered, wait)));
        let open_tv = |_: &Stop| -> Result<Box<dyn Screen>> {
            let hold = if tv_hangs {
                hang.lock().unwrap().take()
            } else {
                None
            };
            let ready = if tv_hangs {
                None
            } else {
                ready.lock().unwrap().take()
            };
            Ok(Box::new(TvFake(hold, ready)))
        };
        let open_monitor = |_: &MonitorConfig, _: Press<'_>| {
            if tv_hangs {
                next(&ready.lock().unwrap().take().unwrap());
            }
            let hold = if tv_hangs {
                None
            } else {
                hang.lock().unwrap().take()
            };
            Ok(Some(monitor(
                changing_reads(|| Ok(INPUT.into())),
                move |_| {
                    if let Some((entered, release)) = &hold {
                        entered.send(()).unwrap();
                        next(release);
                    }
                    Ok(())
                },
            )))
        };
        with_watch(
            &Model::default(),
            Screens {
                tv: Some(&open_tv),
                monitors: &[config(1)],
                open_monitor: Some(&open_monitor),
            },
            |watch| {
                assert!(matches!(next(&watch.events), Event::TvConnected));
                watch.press();
                next(&hanging);
                hold.send(()).unwrap();
                if tv_hangs {
                    assert!(watch.note().contains("switched"));
                } else {
                    assert!(matches!(
                        next(&watch.events),
                        Event::Followed {
                            outcome: Switched::Done,
                            ..
                        }
                    ));
                }
                release.send(()).unwrap();
                next(&watch.events);
            },
        );
    }
}

#[test]
fn an_absent_monitor_leaves_another_free_to_switch() {
    let (entered, absent) = mpsc::channel();
    let (release, wait) = mpsc::channel();
    let wait = Mutex::new(Some(wait));
    let open = |config: &MonitorConfig, _: Press<'_>| {
        if config.model == 1 {
            if let Some(wait) = wait.lock().unwrap().take() {
                entered.send(()).unwrap();
                next(&wait);
            }
            anyhow::bail!("the monitor was not found");
        }
        Ok(Some(monitor(changing_reads(|| Ok(INPUT.into())), |_| {
            Ok(())
        })))
    };
    with_watch(
        &Model::default(),
        Screens {
            tv: None,
            monitors: &[config(1), config(2)],
            open_monitor: Some(&open),
        },
        |watch| {
            watch.press();
            next(&absent);
            assert!(watch.note().contains("XYZ 0x0002: switched"));
            release.send(()).unwrap();
            assert!(
                watch
                    .note()
                    .contains("XYZ 0x0001: could not switch: the monitor was not found")
            );
        },
    );
}

#[test]
fn a_panicking_monitor_takes_the_next_press_and_the_tv_keeps_following() {
    let calls = AtomicUsize::new(0);
    let open = |_: &MonitorConfig, _: Press<'_>| {
        let first = calls.fetch_add(1, Ordering::Relaxed) == 0;
        Ok(Some(monitor(
            changing_reads(|| Ok(INPUT.into())),
            move |_| {
                assert!(!first, "simulated write panic");
                Ok(())
            },
        )))
    };
    with_watch(
        &Model::default(),
        Screens {
            tv: Some(&|_| Ok(Box::new(TvFake(None, None)))),
            monitors: &[config(1)],
            open_monitor: Some(&open),
        },
        |watch| {
            assert!(matches!(next(&watch.events), Event::TvConnected));
            watch.press();
            let events = [next(&watch.events), next(&watch.events)];
            assert!(events.iter().any(|e| matches!(
                e,
                Event::Restarting {
                    module: "monitor",
                    ..
                }
            )));
            assert!(events.iter().any(|e| matches!(e, Event::Followed { .. })));
            watch.press();
            let events = [next(&watch.events), next(&watch.events)];
            assert!(
                events
                    .iter()
                    .any(|e| matches!(e, Event::Note(text) if text.contains("switched")))
            );
            assert!(events.iter().any(|e| matches!(e, Event::Followed { .. })));
        },
    );
}

#[test]
fn moving_on_during_read_back_voids_the_press_but_a_link_dropout_does_not() {
    for (side, link, counts) in [
        (Side::Away, true, false),
        (Side::Absent, false, false),
        (Side::Absent, true, true),
    ] {
        let (entered, reading) = mpsc::channel();
        let (release, wait) = mpsc::channel();
        let (closed, finished) = mpsc::channel();
        let wait = Mutex::new(Some(wait));
        let opens = AtomicUsize::new(0);
        let writes = std::sync::Arc::new(AtomicUsize::new(0));
        let open = |_: &MonitorConfig, _: Press<'_>| {
            opens.fetch_add(1, Ordering::Relaxed);
            let wait = wait.lock().unwrap().take();
            let entered = entered.clone();
            let closed = closed.clone();
            let writes = writes.clone();
            let mut reads = 0;
            let read = move || {
                reads += 1;
                match reads {
                    1 => Ok(OTHER),
                    2 => {
                        if let Some(wait) = &wait {
                            entered.send(()).unwrap();
                            next(wait);
                            Ok(OTHER)
                        } else {
                            Ok(INPUT.into())
                        }
                    }
                    3 => {
                        assert!(counts, "an expired press read again");
                        Ok(INPUT.into())
                    }
                    _ => unreachable!(),
                }
            };
            let ddc = DdcFake(read, move |_| {
                writes.fetch_add(1, Ordering::Relaxed);
                Ok(())
            });
            Ok(Some(Box::new(ScreenOnDrop {
                screen: Monitor::new(ddc, INPUT)
                    .with_read_back(Duration::ZERO, NonZeroUsize::new(2).unwrap()),
                closed,
            }) as Box<dyn Screen>))
        };
        let model = Model {
            link_product: link.then_some(0x9999),
            replug_counts: !link,
            ..Model::default()
        };
        with_watch(
            &model,
            Screens {
                tv: None,
                monitors: &[config(1)],
                open_monitor: Some(&open),
            },
            |watch| {
                watch.press();
                next(&reading);
                watch.apply(Command::Side(side));
                assert!(matches!(next(&watch.events), Event::Side(reported) if reported == side));
                release.send(()).unwrap();
                next(&finished);
                if !counts {
                    watch.press();
                }
                assert!(watch.note().contains("switched"));
                assert!(watch.events.try_recv().is_err());
            },
        );
        let expected = if counts { 1 } else { 2 };
        assert_eq!(opens.load(Ordering::Relaxed), expected);
        assert_eq!(writes.load(Ordering::Relaxed), expected);
    }
}

struct ScreenOnDrop<S> {
    screen: S,
    closed: Sender<()>,
}

impl<S> Drop for ScreenOnDrop<S> {
    fn drop(&mut self) {
        let _ = self.closed.send(());
    }
}

impl<S: Screen> Screen for ScreenOnDrop<S> {
    fn check(&mut self) -> Result<()> {
        self.screen.check()
    }

    fn show(&mut self) -> Result<Switched> {
        self.screen.show()
    }

    fn show_following(&mut self, press: Press<'_>) -> Result<Option<Switched>> {
        self.screen.show_following(press)
    }
}

#[test]
fn moving_on_before_a_retry_stops_it_without_reporting_failure() {
    let (entered, opening) = mpsc::channel();
    let (release, wait) = mpsc::channel();
    let (checked, expired) = mpsc::channel();
    let wait = Mutex::new(Some(wait));
    let opens = AtomicUsize::new(0);
    let open = |_: &MonitorConfig, press: Press<'_>| {
        opens.fetch_add(1, Ordering::Relaxed);
        if let Some(wait) = wait.lock().unwrap().take() {
            entered.send(()).unwrap();
            next(&wait);
            checked.send(!press.counts()).unwrap();
            anyhow::bail!("the monitor was not found");
        }
        Ok(Some(monitor(changing_reads(|| Ok(INPUT.into())), |_| {
            Ok(())
        })))
    };
    with_watch(
        &Model::default(),
        Screens {
            tv: None,
            monitors: &[config(1)],
            open_monitor: Some(&open),
        },
        |watch| {
            watch.press();
            next(&opening);
            watch.apply(Command::Side(Side::Away));
            assert!(matches!(next(&watch.events), Event::Side(Side::Away)));
            release.send(()).unwrap();
            assert!(next(&expired));
            watch.press();
            assert!(watch.note().contains("switched"));
            assert!(watch.events.try_recv().is_err());
        },
    );
    assert_eq!(opens.load(Ordering::Relaxed), 2);
}

#[test]
fn only_the_newest_queued_press_is_served_after_a_read_back() {
    let (entered, reading) = mpsc::channel();
    let (release, wait) = mpsc::channel();
    let wait = Mutex::new(Some(wait));
    let opens = AtomicUsize::new(0);
    let (wrote, writes) = mpsc::channel();
    let open = |_: &MonitorConfig, _: Press<'_>| {
        opens.fetch_add(1, Ordering::Relaxed);
        let entered = entered.clone();
        let wait = wait.lock().unwrap().take();
        let wrote = wrote.clone();
        Ok(Some(monitor(
            changing_reads(move || {
                if let Some(wait) = wait {
                    entered.send(()).unwrap();
                    next(&wait);
                    Ok(OTHER)
                } else {
                    Ok(INPUT.into())
                }
            }),
            move |_| {
                wrote.send(()).unwrap();
                Ok(())
            },
        )))
    };
    with_watch(
        &Model::default(),
        Screens {
            tv: None,
            monitors: &[config(1)],
            open_monitor: Some(&open),
        },
        |watch| {
            watch.apply(Command::Side(Side::Here));
            assert!(matches!(next(&watch.events), Event::Side(Side::Here)));
            assert_eq!(opens.load(Ordering::Relaxed), 0);
            assert!(writes.try_recv().is_err());

            watch.press();
            next(&reading);
            watch.press();
            watch.press();
            release.send(()).unwrap();

            assert!(watch.note().contains("switched"));
            assert!(watch.events.try_recv().is_err());
            assert_eq!(opens.load(Ordering::Relaxed), 2);
            assert_eq!(writes.try_iter().count(), 2);
        },
    );
}

#[test]
fn an_ignored_write_is_not_retried_but_another_error_gets_three_tries() {
    for ignored in [true, false] {
        let (opened, opens) = mpsc::channel();
        let (written, writes) = mpsc::channel();
        let open = |_: &MonitorConfig, _: Press<'_>| {
            opened.send(()).unwrap();
            let written = written.clone();
            Ok(Some(monitor(changing_reads(|| Ok(OTHER)), move |_| {
                written.send(()).unwrap();
                if ignored {
                    Ok(())
                } else {
                    anyhow::bail!("simulated write failure")
                }
            })))
        };
        with_watch(
            &Model::default(),
            Screens {
                tv: None,
                monitors: &[config(1)],
                open_monitor: Some(&open),
            },
            |watch| {
                watch.press();
                let note = watch.note();
                let expected = if ignored {
                    "ignored the switch"
                } else {
                    "simulated write failure"
                };
                assert!(note.contains(expected), "{note}");
            },
        );
        let attempts = if ignored { 1 } else { 3 };
        assert_eq!(opens.try_iter().count(), attempts);
        assert_eq!(writes.try_iter().count(), attempts);
    }
}

#[test]
fn pause_waits_for_both_screens_and_refuses_new_switches_immediately() {
    let live = Live::default();
    let generation = live.pause_state().generation;
    let (entered, switching) = mpsc::channel();
    let (release_tv, tv) = mpsc::channel();
    let (release_monitor, monitor) = mpsc::channel();
    let (paused, guard) = mpsc::channel();
    let (refused, refusal) = mpsc::channel();
    thread::scope(|scope| {
        for release in [tv, monitor] {
            let entered = entered.clone();
            let live = &live;
            scope.spawn(move || {
                Press::new(live, generation)
                    .send(|| {
                        entered.send(()).unwrap();
                        next(&release);
                    })
                    .unwrap();
            });
        }
        next(&switching);
        next(&switching);
        scope.spawn(|| paused.send(live.pause()).unwrap());
        let deadline = Instant::now() + LIMIT;
        while live.can_follow(generation) {
            assert!(Instant::now() < deadline);
            thread::yield_now();
        }
        scope.spawn(|| {
            let new = live.pause_state().generation;
            refused
                .send(Press::new(&live, new).send(|| unreachable!()))
                .unwrap();
        });
        assert_eq!(next(&refusal), None::<()>);
        assert!(guard.try_recv().is_err());
        release_tv.send(()).unwrap();
        assert!(guard.try_recv().is_err());
        release_monitor.send(()).unwrap();
        drop(next(&guard));
    });
}

#[test]
fn saving_a_monitor_change_restarts_following_even_without_a_tv() {
    use crate::settings::{Changes, MonitorChange, apply_in};

    let dir = tempfile::tempdir().unwrap();
    let live = Live::open(dir.path()).unwrap();
    let stop = Stop::default();
    let (lifecycle, events) = mpsc::channel();
    let save = |monitor: &MonitorConfig| {
        apply_in(
            dir.path(),
            Changes {
                monitor: Some(MonitorChange::Save(monitor)),
                ..Changes::default()
            },
        )
        .unwrap();
        live.reload(dir.path()).unwrap();
    };
    let first = config(1);
    save(&first);

    struct StopWhenDone<'a>(&'a Stop);
    impl Drop for StopWhenDone<'_> {
        fn drop(&mut self) {
            self.0.stop();
        }
    }

    thread::scope(|scope| {
        let _stop = StopWhenDone(&stop);
        scope.spawn(|| {
            live.run(&stop, settings, |selection, cancel| {
                let input = selection.map(|(_, tv, monitors)| {
                    assert!(tv.is_none());
                    monitors[0].input
                });
                lifecycle.send(input).unwrap();
                while !cancel.wait(LIMIT) {}
                if input.is_some() {
                    lifecycle.send(None).unwrap();
                }
            });
        });

        assert_eq!(next(&events), Some(INPUT));
        let changed = MonitorConfig {
            input: 0x12,
            ..first
        };
        save(&changed);
        assert_eq!(next(&events), None);
        assert_eq!(next(&events), Some(0x12));
        save(&MonitorConfig {
            enabled: false,
            ..changed
        });
        assert_eq!(next(&events), None);
        assert_eq!(next(&events), None);
    });
}
