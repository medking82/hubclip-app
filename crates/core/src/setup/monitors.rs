//! Discovers monitors and reads their input without switching them.
use super::*;
use crate::monitor::capability_inputs;
use std::collections::VecDeque;

const PERMISSION_WAIT: Duration = Duration::from_secs(3);
const DEFAULT_INPUTS: [u8; 5] = [0x0f, 0x10, 0x11, 0x12, 0x1b];

#[derive(Clone)]
pub(super) struct MonitorTarget {
    pub(super) identity: Identity,
    pub(super) connector: String,
}

fn ordinary_monitor(id: &Identity) -> bool {
    !(id.maker == "GSM"
        && id
            .name
            .as_deref()
            .is_some_and(|name| name.starts_with("LG TV")))
}

#[derive(Clone, Copy, PartialEq, Eq)]
#[cfg_attr(not(any(target_os = "linux", test)), allow(dead_code))]
pub(super) enum MonitorError {
    Permission,
    Silent,
    Alike,
}

#[derive(Default)]
pub(super) struct MonitorSetup {
    pub(super) found: Vec<MonitorTarget>,
    pub(super) next: VecDeque<usize>,
    pub(super) current: Option<usize>,
    pub(super) last: Option<usize>,
    pub(super) offer_after_tv: bool,
    pub(super) after_tv_list: bool,
}

impl MonitorSetup {
    pub(super) fn clear_choice(&mut self) {
        self.current = None;
        self.last = None;
        self.next.clear();
    }
}

impl Session {
    pub(super) fn set_monitors(&mut self, mut found: Vec<MonitorTarget>) {
        found.retain(|monitor| ordinary_monitor(&monitor.identity));
        let labels: Vec<_> = found
            .iter()
            .map(|monitor| monitor.identity.label())
            .collect();
        self.view.monitors = found
            .iter()
            .zip(&labels)
            .map(|(monitor, label)| {
                if labels.iter().filter(|other| *other == label).count() > 1 {
                    let port = monitor
                        .connector
                        .split_once('-')
                        .map_or(monitor.connector.as_str(), |(_, port)| port);
                    format!("{label} ({port})")
                } else {
                    label.clone()
                }
            })
            .collect();
        self.monitors.found = found;
    }

    pub(super) fn clear_monitor(&mut self) {
        self.view.monitor = None;
        self.view.monitor_input = None;
        self.view.monitor_inputs.clear();
    }

    pub(super) fn has_choices(&self) -> bool {
        !self.found.is_empty() || !self.monitors.found.is_empty()
    }

    pub(super) fn screen_list(&mut self) {
        self.monitors.clear_choice();
        self.clear_monitor();
        self.go(if self.has_choices() {
            Step::TvFound
        } else {
            Step::TvNone
        });
    }
}

impl Inner {
    pub(super) fn use_screens(
        self: &Arc<Self>,
        s: &mut Session,
        tv: Option<usize>,
        monitors: Vec<usize>,
    ) {
        if (tv.is_none() && monitors.is_empty())
            || tv.is_some_and(|index| index >= s.found.len())
            || monitors
                .iter()
                .any(|&index| index >= s.monitors.found.len())
        {
            return;
        }
        s.monitors.clear_choice();
        s.monitors.offer_after_tv = false;
        for index in monitors {
            if !s.monitors.next.contains(&index) {
                s.monitors.next.push_back(index);
            }
        }
        if let Some(index) = tv {
            let reuse = !s.view.joined;
            self.connect(s, s.found[index].clone(), reuse);
        } else {
            self.after_input(s);
        }
    }

    pub(super) fn finish_monitor(self: &Arc<Self>, s: &mut Session) {
        s.monitors.last = s.monitors.current.take();
        self.after_input(s);
    }

    fn monitor_job(
        self: &Arc<Self>,
        s: &mut Session,
        step: Step,
        run: impl FnOnce(Arc<Self>, Stop, MonitorTarget) + Send + 'static,
    ) {
        let Some(index) = s.monitors.current else {
            return;
        };
        let target = s.monitors.found[index].clone();
        s.go(step);
        s.view.monitor = Some(s.view.monitors[index].clone());
        s.view.monitor_busy = true;
        s.busy = true;
        self.worker(s, move |me, stop| {
            let _monitor = me.monitor_work.lock().unwrap();
            if !stop.is_stopped() {
                run(me.clone(), stop, target);
            }
        });
    }

    pub(super) fn read_monitor(self: &Arc<Self>, s: &mut Session, allowed: bool) {
        s.clear_monitor();
        self.monitor_job(s, s.view.step, move |me, stop, target| {
            let Some(result) = me.read_monitor_input(&stop, &target, allowed) else {
                return;
            };
            me.update(&stop, |s| match result {
                Ok(input) => {
                    s.go(Step::MonitorInput);
                    s.view.monitor_input = Some(input);
                }
                Err(error) => s.monitor_error(error, allowed),
            });
        });
    }

    fn read_monitor_input(
        &self,
        stop: &Stop,
        target: &MonitorTarget,
        allowed: bool,
    ) -> Option<Result<u8, MonitorError>> {
        let deadline = self.host.now() + PERMISSION_WAIT;
        let mut attempts = 0;
        loop {
            if stop.is_stopped() {
                return None;
            }
            let result = self.host.open_monitor(target).and_then(|mut connection| {
                if stop.is_stopped() {
                    return Err(MonitorError::Silent);
                }
                connection.read_input().map_err(|_| MonitorError::Silent)
            });
            let wait = match result {
                Err(MonitorError::Permission) if allowed => {
                    let left = deadline.saturating_duration_since(self.host.now());
                    if left.is_zero() {
                        return Some(result);
                    }
                    POLL.min(left)
                }
                Err(MonitorError::Silent) if attempts < 2 => {
                    attempts += 1;
                    POLL
                }
                _ => return Some(result),
            };
            if self.host.wait_for_monitor(stop, wait) {
                return None;
            }
            if result == Err(MonitorError::Permission) && self.host.now() >= deadline {
                return Some(result);
            }
        }
    }

    pub(super) fn pick_monitor_input(self: &Arc<Self>, s: &mut Session) {
        let Some(input) = s.view.monitor_input else {
            return;
        };
        s.view.monitor_inputs.clear();
        self.monitor_job(s, Step::MonitorPick, move |me, stop, target| {
            let mut inputs = match me.host.open_monitor(&target) {
                Ok(mut connection) if !stop.is_stopped() => connection
                    .capabilities()
                    .map(|bytes| capability_inputs(&bytes))
                    .unwrap_or_default(),
                Err(MonitorError::Alike) => {
                    me.update(&stop, |s| s.monitor_error(MonitorError::Alike, false));
                    return;
                }
                _ => Vec::new(),
            };
            if inputs.is_empty() {
                inputs.extend(DEFAULT_INPUTS);
            }
            if !inputs.contains(&input) {
                inputs.push(input);
            }
            me.update(&stop, |s| {
                s.go(Step::MonitorPick);
                s.view.monitor_inputs = inputs;
            });
        });
    }

    pub(super) fn save_monitor(self: &Arc<Self>, s: &mut Session, input: u8) {
        let Some(index) = s.monitors.current else {
            return;
        };
        let id = s.monitors.found[index].identity.clone();
        s.busy = true;
        s.view.trouble = None;
        self.worker(s, move |me, stop| {
            let _monitor = me.monitor_work.lock().unwrap();
            if stop.is_stopped() {
                return;
            }
            let saved = me.host.save_monitor(&id, input);
            let present = me.host.present();
            me.update(&stop, |s| {
                s.busy = false;
                if saved.is_ok() {
                    s.view.screens = present
                        .screens
                        .into_iter()
                        .filter(|screen| screen.enabled)
                        .collect();
                    me.finish_monitor(s);
                } else {
                    s.view.trouble = Some(Trouble::CouldNotSave);
                }
            });
        });
    }
}

impl Session {
    fn monitor_error(&mut self, error: MonitorError, allowed: bool) {
        self.go(if error == MonitorError::Permission {
            Step::MonitorAllow
        } else {
            Step::MonitorSilent
        });
        self.view.monitor_input = None;
        self.view.monitor_inputs.clear();
        self.view.trouble = match error {
            MonitorError::Permission if allowed => Some(Trouble::NotAllowed),
            MonitorError::Alike => Some(Trouble::MonitorsAlike),
            _ => None,
        };
    }
}
