use super::*;

type Usb = Device<u32>;

fn device(instance: u32, bus: &str, ports: &[u8], product: u16, class: u8) -> Usb {
    Usb {
        instance,
        vendor: 0x05e3,
        product,
        version: 0x6604,
        class,
        bus: bus.into(),
        ports: ports.into(),
        interface_classes: Vec::new(),
    }
}

fn mainboard() -> Usb {
    Usb {
        version: 0x9391,
        ..device(1, "usb2", &[1], 0x0610, HUB)
    }
}

fn halves() -> [Usb; 2] {
    [
        device(10, "usb2", &[1, 4], 0x0610, HUB),
        device(11, "usb3", &[2], 0x0625, HUB),
    ]
}

fn link(instance: u32) -> Usb {
    Usb {
        version: 0x7802,
        // As the CM691 reports it: storage and HID.
        interface_classes: vec![0x08, 0x03],
        ..device(instance, "usb2", &[1, 5], 0x0627, 0)
    }
}

fn ms(ms: u64) -> Duration {
    Duration::from_millis(ms)
}

struct Lesson {
    learner: Learner<u32>,
    devices: Vec<Usb>,
    now: u64,
}

impl Lesson {
    fn new(devices: Vec<Usb>) -> Self {
        Self {
            learner: Learner::new(Duration::ZERO, &devices),
            devices,
            now: 0,
        }
    }

    fn add(&mut self, device: Usb) {
        self.devices.push(device);
        self.observe();
    }

    fn remove(&mut self, instance: u32) {
        self.devices.retain(|d| d.instance != instance);
        self.observe();
    }

    fn observe(&mut self) {
        self.now += 40;
        self.learner.observe(ms(self.now), &self.devices);
    }

    fn wait(&mut self, time: u64) {
        self.now += time;
        self.learner.tick(ms(self.now));
    }

    fn settle(&mut self, steps: u8) {
        assert!(self.learner.progress().settling);
        self.wait(1000);
        if self.learner.progress().settling {
            // Nothing was left behind so far, so it looks a little longer.
            assert!(!steps.is_multiple_of(2));
            self.wait(6999);
            assert!(self.learner.progress().settling);
            self.wait(1);
        }
        assert_eq!(
            self.learner.progress(),
            Progress {
                steps,
                settling: false,
            }
        );
    }

    fn switch(&mut self, step: u8, parts: &[Usb]) {
        for part in parts {
            if step.is_multiple_of(2) {
                self.add(part.clone());
            } else {
                self.remove(part.instance);
            }
        }
        self.settle(step);
    }
}

#[test]
fn learns_the_default_model_with_peripherals_in_different_orders() {
    for order in [[0, 1, 2], [1, 2, 0], [2, 0, 1]] {
        let [usb2, usb3] = halves();
        let nested = device(12, "usb2", &[1, 4, 1], 0x0612, HUB);
        let peripherals = order.map(|i| {
            let mut d = device(20 + i, "usb2", &[1, 4, 1, i as u8 + 1], 50 + i as u16, 0);
            d.interface_classes.push([3, 3, 1][i as usize]);
            d
        });
        let parts = [usb2, nested, usb3]
            .into_iter()
            .chain(peripherals)
            .collect::<Vec<_>>();
        let mut lesson = Lesson::new([vec![mainboard(), link(2)], parts.clone()].concat());
        let mut present = parts;

        for step in 1u8..=4 {
            if step == 1 {
                lesson.remove(1 + step as u32);
                lesson.add(link(2 + step as u32)); // The trace can arrive before the hub is gone.
            }
            if step.is_multiple_of(2) {
                for d in &mut present {
                    d.instance += 100;
                    lesson.add(d.clone());
                }
            } else {
                for d in present.iter().rev() {
                    lesson.remove(d.instance);
                }
            }
            if step != 1 {
                lesson.remove(1 + step as u32);
                lesson.add(link(2 + step as u32));
            }
            lesson.settle(step);
        }
        assert_eq!(
            lesson.learner.result(),
            Some(&Learned::Known(Model::default()))
        );
    }
}

#[test]
fn recognises_a_hub_without_a_trace_without_enabling_replug() {
    let [hub, _] = halves();
    let parts = [hub];
    let mut lesson = Lesson::new(parts.to_vec());
    for step in 1u8..=4 {
        lesson.switch(step, &parts);
    }
    assert_eq!(
        lesson.learner.result(),
        Some(&Learned::NoTrace(Model {
            hub_products: vec![0x0610],
            link_product: None,
            ..Model::default()
        }))
    );
}

/// Windows takes seconds to remove the hub, one half after the other, and shows
/// the link device only then.
#[test]
fn waits_for_a_trace_that_arrives_long_after_the_hub_has_gone() {
    let [usb2, usb3] = halves();
    let within = |instance| Usb {
        ports: vec![2, 1],
        bus: "usb3".into(),
        ..link(instance)
    };
    let mut lesson = Lesson::new(vec![mainboard(), usb2.clone(), usb3.clone(), within(50)]);
    for step in [1u8, 3] {
        lesson.remove(usb2.instance);
        lesson.wait(2460);
        lesson.remove(49 + u32::from(step));
        lesson.wait(40);
        lesson.remove(usb3.instance);
        lesson.wait(2460);
        assert_eq!(lesson.learner.progress().steps, step - 1);
        let trace = Usb {
            ports: vec![2],
            bus: "usb3".into(),
            ..link(60 + u32::from(step))
        };
        lesson.add(trace.clone());
        lesson.wait(999);
        assert_eq!(lesson.learner.progress().steps, step - 1);
        lesson.wait(1);
        assert_eq!(lesson.learner.progress().steps, step);

        lesson.remove(trace.instance);
        lesson.add(usb2.clone());
        lesson.add(usb3.clone());
        lesson.add(within(51 + u32::from(step)));
        lesson.settle(step + 1);
    }
    assert_eq!(
        lesson.learner.result(),
        Some(&Learned::Known(Model::default()))
    );
}

/// The link device has a serial number, so Windows knows it as the same one
/// inside the hub and alone, and can move it within 20 ms.
#[test]
fn a_link_device_that_only_moves_out_of_the_hub_is_the_trace() {
    let parts = halves();
    let within = Usb {
        ports: vec![2, 1],
        bus: "usb3".into(),
        ..link(50)
    };
    let alone = Usb {
        ports: vec![2],
        ..within.clone()
    };
    let here = [vec![mainboard(), within.clone()], parts.to_vec()].concat();
    let mut lesson = Lesson::new(here.clone());
    for step in [1u8, 3] {
        lesson.remove(parts[0].instance);
        lesson.wait(2540);
        lesson.devices = vec![mainboard(), alone.clone()];
        lesson.observe();
        lesson.settle(step);
        lesson.wait(4000);
        lesson.remove(alone.instance);
        lesson.wait(500);
        lesson.devices = here.clone();
        lesson.observe();
        lesson.settle(step + 1);
    }
    assert_eq!(
        lesson.learner.result(),
        Some(&Learned::Known(Model::default()))
    );
}

/// As HubClip logged it on Windows: Away came 5 s after Absent.
#[test]
fn a_trace_that_comes_later_still_counts_while_the_hub_is_gone() {
    for late in [5400, 12_000] {
        let parts = halves();
        let mut lesson = Lesson::new([vec![mainboard()], parts.to_vec()].concat());
        for step in [1u8, 3] {
            for part in &parts {
                lesson.remove(part.instance);
            }
            // The program ticks all the time, not just when something changes.
            for _ in 0..late / 100 {
                lesson.wait(100);
            }
            lesson.add(link(60 + u32::from(step)));
            for _ in 0..50 {
                lesson.wait(100);
            }
            assert_eq!(lesson.learner.progress().steps, step);
            lesson.remove(60 + u32::from(step));
            lesson.wait(500);
            lesson.switch(step + 1, &parts);
        }
        assert_eq!(
            lesson.learner.result(),
            Some(&Learned::Known(Model::default()))
        );
    }
}

#[test]
fn unrelated_plugs_and_resets_do_not_count_or_become_the_trace() {
    let parts = halves();
    let mut lesson = Lesson::new(parts.to_vec());
    let mut reset = device(30, "usb3", &[6], 0x1234, 0);
    reset.vendor = 0x1111;
    reset.interface_classes = vec![0xff, 8]; // Composite storage device.
    let phone = device(31, "usb3", &[7], 0x1235, 0xef);
    let stick = device(33, "usb3", &[9], 0x1237, 0xff);
    let spare_hub = device(32, "usb3", &[8], 0x1236, HUB);
    lesson.add(reset.clone());
    lesson.add(spare_hub.clone());
    lesson.add(phone.clone());
    lesson.wait(1200);
    assert_eq!(lesson.learner.progress(), Progress::default());
    for step in 1u8..=4 {
        lesson.remove(reset.instance);
        reset.instance += 10;
        lesson.add(reset.clone());
        if step == 1 {
            lesson.remove(spare_hub.instance);
            lesson.add(stick.clone());
        }
        if step == 2 {
            lesson.remove(phone.instance);
            lesson.remove(stick.instance);
        }
        lesson.switch(step, &parts);
    }
    assert_eq!(
        lesson.learner.result(),
        Some(&Learned::NoTrace(Model {
            link_product: None,
            ..Model::default()
        }))
    );
}

#[test]
fn times_out_thirty_seconds_after_the_last_counted_step() {
    let parts = halves();
    let mut idle = Lesson::new(parts.to_vec());
    idle.wait(29_999);
    assert_eq!(idle.learner.result(), None);
    idle.wait(1);
    assert_eq!(idle.learner.result(), Some(&Learned::Nothing));

    let mut partial = Lesson::new(parts.to_vec());
    partial.wait(21_000);
    partial.switch(1, &parts);
    partial.wait(29_999);
    assert_eq!(partial.learner.result(), None);
    partial.wait(1);
    assert_eq!(partial.learner.result(), Some(&Learned::Nothing));
}

#[test]
fn ignores_a_quick_cable_replug_between_presses() {
    let parts = halves();
    let mut lesson = Lesson::new(parts.to_vec());
    lesson.switch(1, &parts);
    lesson.switch(2, &parts);
    for part in &parts {
        lesson.remove(part.instance);
    }
    assert!(lesson.learner.progress().settling);
    for part in &parts {
        let mut replugged = part.clone();
        replugged.instance += 100;
        lesson.add(replugged);
    }
    lesson.wait(1000);
    assert_eq!(
        lesson.learner.progress(),
        Progress {
            steps: 2,
            settling: false
        }
    );
    let replugged = parts.map(|mut d| {
        d.instance += 100;
        d
    });
    lesson.switch(3, &replugged);
    lesson.switch(4, &replugged);
    assert!(matches!(lesson.learner.result(), Some(Learned::NoTrace(_))));
}

#[test]
fn a_cable_replug_that_does_not_leave_the_same_trace_disagrees() {
    let parts = halves();
    let mut lesson = Lesson::new([parts.to_vec(), vec![link(2)]].concat());
    lesson.remove(2);
    lesson.add(link(3));
    lesson.switch(1, &parts);
    lesson.remove(3);
    lesson.add(link(4));
    lesson.switch(2, &parts);
    lesson.remove(4);
    lesson.switch(3, &parts); // Cable out: there is no fresh trace.
    lesson.add(link(5));
    lesson.switch(4, &parts);
    assert_eq!(lesson.learner.result(), Some(&Learned::Nothing));
}

#[test]
fn waits_for_both_halves_and_uses_the_first_version_group_to_return() {
    let [mut usb2, usb3] = halves();
    usb2.version = 0x6605;
    let mut lesson = Lesson::new(vec![usb2.clone(), usb3.clone()]);
    for step in 1u8..=4 {
        if step.is_multiple_of(2) {
            lesson.add(usb3.clone());
            lesson.wait(350);
            lesson.add(usb2.clone());
            lesson.wait(700);
            assert_eq!(lesson.learner.progress().steps, step - 1);
            lesson.settle(step);
        } else {
            lesson.switch(step, &[usb2.clone(), usb3.clone()]);
        }
    }
    assert_eq!(
        lesson.learner.result(),
        Some(&Learned::NoTrace(Model {
            hub_products: vec![0x0625],
            link_product: None,
            ..Model::default()
        }))
    );
}

#[test]
fn starts_counting_only_after_the_hub_has_first_arrived() {
    let parts = halves();
    let mut lesson = Lesson::new(vec![mainboard()]);
    for part in &parts {
        lesson.add(part.clone());
    }
    lesson.wait(1000);
    assert_eq!(lesson.learner.progress(), Progress::default());
    for step in 1u8..=4 {
        lesson.switch(step, &parts);
    }
    assert!(matches!(lesson.learner.result(), Some(Learned::NoTrace(_))));
}

#[test]
fn rejects_a_model_that_would_also_match_a_hub_that_never_left() {
    let parts = halves();
    let permanent = device(99, "usb2", &[6], 0x0610, HUB);
    let mut lesson = Lesson::new([parts.to_vec(), vec![permanent]].concat());
    for step in 1u8..=4 {
        lesson.switch(step, &parts);
    }
    assert_eq!(lesson.learner.result(), Some(&Learned::Nothing));
}

#[test]
fn cancelling_during_settling_stops_progress_and_produces_no_result() {
    let parts = halves();
    let mut lesson = Lesson::new(parts.to_vec());
    lesson.remove(parts[0].instance);
    assert!(lesson.learner.progress().settling);
    lesson.learner.cancel();
    lesson.wait(35_000);
    lesson.remove(parts[1].instance);
    assert_eq!(lesson.learner.progress(), Progress::default());
    assert_eq!(lesson.learner.result(), None);
    assert_eq!(
        watch(|| true, |_| panic!("cancelled before startup")).unwrap(),
        None
    );
}

#[test]
fn learns_a_foreign_vendor_link_but_prefers_the_hubs_vendor() {
    let parts = halves();
    for has_own_link in [false, true] {
        let mut lesson = Lesson::new(parts.to_vec());
        let mut foreign = Usb {
            vendor: 0x1234,
            ..device(60, "usb3", &[3], 0x4321, 0xff)
        };
        for step in 1u8..=4 {
            if step.is_multiple_of(2) {
                lesson.remove(foreign.instance);
                if has_own_link {
                    lesson.remove(100 + u32::from(step - 1));
                }
            } else {
                foreign.instance += 1;
                lesson.add(foreign.clone());
                if has_own_link {
                    lesson.add(link(100 + u32::from(step)));
                }
            }
            lesson.switch(step, &parts);
        }
        let expected = if has_own_link {
            Model::default()
        } else {
            Model {
                link_vendor: Some(foreign.vendor),
                link_product: Some(foreign.product),
                ..Model::default()
            }
        };
        assert_eq!(lesson.learner.result(), Some(&Learned::Known(expected)));
    }
}

/// What the CM691 really did in four presses on a PC, from the kernel's log:
/// milliseconds, gone or here, and the port. Half of the hub is on each bus,
/// and the link device is inside the hub or, alone, in its place.
#[test]
fn learns_the_default_model_from_a_recording_of_the_cm691() {
    const PRESSES: [&[(u64, bool, &str)]; 4] = [
        &[
            (4838, false, "5-2"),
            (4844, false, "5-2.2"),
            (4865, false, "6-2"),
            (4866, false, "6-2.1"),
            (5085, false, "6-2.3"),
            (5182, false, "5-2.3"),
            (5183, false, "5-2.3.1"),
            (5188, false, "5-2.3.3"),
            (5245, false, "5-2.4"),
            (5608, true, "link"),
        ],
        &[
            (10182, false, "link"),
            (10527, true, "5-2"),
            (10668, true, "6-2"),
            (11021, true, "5-2.2"),
            (11087, true, "6-2.1"),
            (11255, true, "6-2.3"),
            (11366, true, "5-2.3"),
            (11666, true, "5-2.4"),
            (11877, true, "5-2.3.1"),
            (12266, true, "5-2.3.3"),
        ],
        &[
            (17105, false, "5-2"),
            (17106, false, "5-2.2"),
            (17132, false, "6-2"),
            (17133, false, "6-2.1"),
            (17342, false, "6-2.3"),
            (17438, false, "5-2.3"),
            (17439, false, "5-2.3.1"),
            (17440, false, "5-2.3.3"),
            (17502, false, "5-2.4"),
            (17872, true, "link"),
        ],
        &[
            (23330, false, "link"),
            (23680, true, "5-2"),
            (23820, true, "6-2"),
            (24175, true, "5-2.2"),
            (24239, true, "6-2.1"),
            (24397, true, "6-2.3"),
            (24502, true, "5-2.3"),
            (24746, true, "5-2.4"),
            (24963, true, "5-2.3.1"),
            (25355, true, "5-2.3.3"),
        ],
    ];
    let at = |instance: u32, port: &str| -> Usb {
        let (bus, ports, product, version, class) = match port {
            "5-2" => ("005", &[2][..], 0x0610, 0x6604, HUB),
            "5-2.3" => ("005", &[2, 3][..], 0x0610, 0x6400, HUB),
            "6-2" => ("006", &[2][..], 0x0625, 0x6604, HUB),
            "6-2.3" => ("006", &[2, 3][..], 0x0625, 0x6400, HUB),
            "6-2.1" => ("006", &[2, 1][..], 0x0627, 0x7802, 0),
            "link" => ("006", &[2][..], 0x0627, 0x7802, 0),
            // Keyboard, mouse and the like.
            "5-2.2" => ("005", &[2, 2][..], 1, 0x0100, 0),
            "5-2.4" => ("005", &[2, 4][..], 2, 0x0200, 0),
            "5-2.3.1" => ("005", &[2, 3, 1][..], 3, 0x0002, 0),
            "5-2.3.3" => ("005", &[2, 3, 3][..], 4, 0x0001, 0),
            _ => unreachable!(),
        };
        let mut device = Usb {
            version,
            interface_classes: match product {
                0x0627 => vec![0x08, 0x03],
                _ => vec![0x03],
            },
            ..device(instance, bus, ports, product, class)
        };
        if product < 0x0600 {
            device.vendor = 0x1234;
        }
        device
    };
    let mut devices = vec![mainboard()];
    let mut ports = vec![""];
    for (instance, _, port) in PRESSES[1].iter().skip(1) {
        devices.push(at(*instance as u32, port));
        ports.push(port);
    }
    let mut learner = Learner::new(Duration::ZERO, &devices);
    let mut now = 0;
    for (press, events) in PRESSES.iter().enumerate() {
        for &(time, here, port) in *events {
            while now + 30 < time {
                now += 30;
                learner.tick(ms(now));
            }
            assert_eq!(usize::from(learner.progress().steps), press);
            if here {
                devices.push(at(time as u32, port));
                ports.push(port);
            } else {
                let i = ports.iter().position(|p| *p == port).unwrap();
                devices.remove(i);
                ports.remove(i);
            }
            learner.observe(ms(time), &devices);
        }
    }
    learner.tick(ms(now + 3000));
    assert_eq!(learner.result(), Some(&Learned::Known(Model::default())));
}
