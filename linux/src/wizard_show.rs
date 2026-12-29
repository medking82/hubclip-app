//! Draws the same GTK window with fixed replies and a login switch in memory.
//! The snapshot command has no path to the socket or the user service manager.
use crate::wizard::{Later, Login, Wizard};
use crate::wizard_words::Words;
use adw::prelude::AdwDialogExt;
use anyhow::{Context, Result, ensure};
use gtk::{glib, graphene, prelude::*};
use hubclip_core::{
    detector::Side,
    local::{Language, ScreenId, ScreenInfo},
    monitor::Identity,
    setup::{Ask, Done, Step, Trouble, View},
};
use std::{
    fs,
    path::Path,
    rc::Rc,
    time::{Duration, Instant},
};

struct StandInLogin;

impl Login for StandInLogin {
    fn get(&self) -> Later<Option<bool>> {
        Box::pin(async { Some(true) })
    }
    fn set(&self, _: bool) -> Later<bool> {
        Box::pin(async { true })
    }
}

struct Fixture {
    name: &'static str,
    view: View,
    address: &'static str,
    digits: &'static str,
    login: bool,
    clear_choices: bool,
}

impl Fixture {
    fn new(name: &'static str, step: Step, w: Words) -> Self {
        let tv = w.t("Living Room TV", "客厅电视");
        Self {
            name,
            view: View {
                side: Some(Side::Here),
                ..View::example(step, false, tv, "Mac")
            },
            address: "",
            digits: if step == Step::Join { "48291" } else { "" },
            login: true,
            clear_choices: false,
        }
    }
}

fn fixtures(w: Words) -> Vec<Fixture> {
    use Step::*;
    let mut all: Vec<_> = [
        ("welcome", Welcome),
        ("tvSearch", TvSearch),
        ("tvFound", TvFound),
        ("tvAllow", TvAllow),
        ("tvNone", TvNone),
        ("hdmi", Hdmi),
        ("hdmiPick", HdmiPick),
        ("hdmiTry", HdmiTry),
        ("learn", Learn),
        ("learned", Learned),
        ("learnNone", LearnNone),
        ("learnTrace", LearnTrace),
        ("code", Code),
        ("join", Join),
        ("check", Check),
    ]
    .into_iter()
    .map(|(name, step)| Fixture::new(name, step, w))
    .collect();
    let mut learn = Fixture::new("learnSettling", Learn, w);
    learn.view.presses = 1;
    learn.view.side = Some(Side::Away);
    learn.view.settling = true;
    all.push(learn);
    let mut learn = Fixture::new("learnTwo", Learn, w);
    learn.view.presses = 2;
    all.push(learn);
    let mut skipped = Fixture::new("checkSkipped", Check, w);
    skipped.view.done.hub = false;
    skipped.view.done.peer = false;
    skipped.view.peer = None;
    all.push(skipped);
    let mut replug = Fixture::new("checkReplug", Check, w);
    replug.view.replug = true;
    replug.login = false;
    all.push(replug);
    let mut clipboard = Fixture::new("checkClipboardOnly", Check, w);
    clipboard.view.done = Done::default();
    clipboard.view.tv = None;
    clipboard.view.input = None;
    clipboard.view.peer = None;
    clipboard.view.screens.clear();
    all.push(clipboard);
    let mut joined = Fixture::new("checkJoined", Check, w);
    joined.view.joined = true;
    joined.view.input = Some(2);
    joined.view.screens[0].input = 2;
    all.push(joined);
    let second = [
        ("joinedAllow", TvAllow),
        ("joinedHdmi", Hdmi),
        ("joinedPick", HdmiPick),
        ("joinedTry", HdmiTry),
    ];
    for (name, step) in second {
        let mut second = Fixture::new(name, step, w);
        let tv = second.view.tv.take().unwrap_or_default();
        second.view = View::example(step, true, &tv, "Mac");
        all.push(second);
    }
    let mut wrong = Fixture::new("joinWrong", Join, w);
    wrong.digits = "482919";
    wrong.view.trouble = Some(Trouble::WrongDigits { tries_left: 2 });
    all.push(wrong);
    let mut joining = Fixture::new("joining", Join, w);
    joining.digits = "482916";
    joining.view.joining = true;
    all.push(joining);
    let mut address = Fixture::new("tvNoneAddress", TvNone, w);
    address.address = "192.0.2.10";
    all.push(address);
    let mut not_allowed = Fixture::new("notAllowed", TvFound, w);
    not_allowed.view.trouble = Some(Trouble::NotAllowed);
    all.push(not_allowed);
    let mut over = Fixture::new("digitsOver", Code, w);
    over.view.digits = None;
    over.view.trouble = Some(Trouble::DigitsOver);
    all.push(over);
    for (name, step) in [("tvFoundLong", TvFound), ("checkLong", Check)] {
        let mut long = Fixture::new(name, step, w);
        let tv = w
            .t(
                "A Very Long Living Room Television Name for Checking Truncation",
                "客厅里用来检查过长名字是否会在电视轮廓内收起的电视",
            )
            .to_owned();
        long.view.tv = Some(tv.clone());
        long.view.tvs = vec![tv.clone()];
        if step == Check {
            long.view.screens[0].name = tv.clone();
            long.view.peer = Some(
                w.t(
                    "An Extremely Long Name for the Other Computer on the Desk",
                    "摆在书桌上的另一台名字长到需要在电脑轮廓内收起的电脑",
                )
                .into(),
            );
        }
        all.push(long);
    }
    let tv = w.t("Living Room TV", "客厅电视");
    let [monitor, other] = sample_monitors(w);
    let one = [monitor.clone()];
    let mut with = |name, step, tv, monitors: &[ScreenInfo], change: &dyn Fn(&mut Fixture)| {
        let mut fixture = Fixture::new(name, step, w);
        fixture.view = View {
            side: Some(Side::Here),
            ..View::example_with_monitors(step, tv, monitors, "Mac")
        };
        change(&mut fixture);
        all.push(fixture);
    };
    with("foundTvAndMonitor", TvFound, Some(tv), &one, &|_| {});
    with("foundOnlyMonitor", TvFound, None, &one, &|_| {});
    with("foundTwoTvsAndMonitor", TvFound, Some(tv), &one, &|f| {
        f.view.tvs.push(w.t("Guest Room TV", "客房电视").into());
    });
    with("foundNothingChosen", TvFound, Some(tv), &one, &|f| {
        f.clear_choices = true;
    });
    with("monitorAllow", MonitorAllow, Some(tv), &one, &|_| {});
    with("monitorAllowTrouble", MonitorAllow, Some(tv), &one, &|f| {
        f.view.trouble = Some(Trouble::NotAllowed);
    });
    with("monitorInput", MonitorInput, Some(tv), &one, &|_| {});
    with("monitorPick", MonitorPick, Some(tv), &one, &|_| {});
    with("monitorPickBusy", MonitorPick, Some(tv), &one, &|f| {
        f.view.monitor_inputs.clear();
        f.view.monitor_busy = true;
    });
    with("monitorSilent", MonitorSilent, Some(tv), &one, &|_| {});
    with("monitorSilentAlike", MonitorSilent, Some(tv), &one, &|f| {
        f.view.trouble = Some(Trouble::MonitorsAlike);
    });
    with("checkTwoScreens", Check, Some(tv), &one, &|_| {});
    with("checkOnlyMonitor", Check, None, &one, &|_| {});
    with(
        "checkThreeScreens",
        Check,
        Some(tv),
        &[monitor, other],
        &|_| {},
    );
    all
}

fn sample_monitors(w: Words) -> [ScreenInfo; 2] {
    let monitor = |name: &str, model, input| ScreenInfo {
        screen: ScreenId::Monitor(Identity {
            maker: "XYZ".into(),
            model,
            serial: 0,
            serial_text: None,
            name: Some(name.into()),
        }),
        name: name.into(),
        input,
        enabled: true,
    };
    [
        monitor("Dell U2723QE", 1, 0x0f),
        monitor(w.t("Desk Monitor", "书桌显示器"), 2, 0x1b),
    ]
}

pub(crate) fn snapshots(folder: &Path) -> Result<()> {
    adw::init().context("Could not open the GTK display for the wizard pictures")?;
    crate::draw_whole_letters();
    fs::create_dir_all(folder).context("Could not create the wizard picture folder")?;
    let settings = gtk::Settings::default().context("GTK did not provide display settings")?;
    settings.set_gtk_enable_animations(false);

    for (dark, theme) in [(false, "light"), (true, "dark")] {
        adw::StyleManager::default().set_color_scheme(if dark {
            adw::ColorScheme::ForceDark
        } else {
            adw::ColorScheme::ForceLight
        });
        for (w, language) in [(Words(true), "zh"), (Words(false), "en")] {
            crate::words::speak(if w.0 {
                Language::Chinese
            } else {
                Language::English
            });
            for fixture in fixtures(w) {
                let filename = format!("{}-{theme}-{language}.png", fixture.name);
                save(&folder.join(&filename), w, fixture)
                    .with_context(|| format!("Could not draw {filename}"))?;
            }
            let filename = format!("settingsScreens-{theme}-{language}.png");
            let tv = w.t("Living Room TV", "客厅电视");
            let screens =
                View::example_with_monitors(Step::Check, Some(tv), &sample_monitors(w)[..1], "Mac")
                    .screens;
            let dialog = crate::settings::snapshot(&screens);
            dialog.present(None::<&gtk::Widget>);
            let window = dialog
                .root()
                .and_downcast::<gtk::Window>()
                .context("Settings did not open a window")?;
            let painted = gtk::WidgetPaintable::new(Some(&window));
            let answer = capture(&folder.join(&filename), &window, &painted, None);
            window.destroy();
            answer.with_context(|| format!("Could not draw {filename}"))?;
        }
    }
    Ok(())
}

fn save(path: &Path, w: Words, fixture: Fixture) -> Result<()> {
    let reply = fixture.view.clone();
    let (window, wizard) = Wizard::new(
        w,
        fixture.view,
        move |_: Ask| Ok(reply.clone()),
        Rc::new(StandInLogin),
        Some(fixture.login),
    );
    wizard.fixture_input(fixture.address, fixture.digits);
    if fixture.clear_choices {
        wizard.fixture_clear_choices();
    }
    let paintable = gtk::WidgetPaintable::new(Some(&window));
    window.present();
    gtk::prelude::GtkWindowExt::set_focus(&window, None::<&gtk::Widget>);
    window.set_focus_visible(false);

    let answer = capture(path, &window, &paintable, Some((520, 680)));
    window.destroy();
    answer
}

fn capture(
    path: &Path,
    window: &gtk::Window,
    paintable: &gtk::WidgetPaintable,
    expected: Option<(i32, i32)>,
) -> Result<()> {
    // WidgetPaintable needs an allocated, painted widget. Drain through its
    // first non-empty render node instead of guessing how long GTK takes.
    let deadline = Instant::now() + Duration::from_secs(5);
    let context = glib::MainContext::default();
    loop {
        while context.pending() {
            context.iteration(false);
        }
        let (width, height) = (window.width(), window.height());
        if let Some(renderer) = window.renderer()
            && expected.is_none_or(|size| size == (width, height))
            && width > 0
            && height > 0
        {
            let shot = gtk::Snapshot::new();
            shot.scale(2., 2.);
            paintable.snapshot(&shot, width.into(), height.into());
            if let Some(node) = shot.to_node()
                && node.bounds().width() >= (2 * width) as f32
                && node.bounds().height() >= (2 * height) as f32
            {
                let texture = renderer.render_texture(
                    &node,
                    Some(&graphene::Rect::new(
                        0.,
                        0.,
                        (2 * width) as f32,
                        (2 * height) as f32,
                    )),
                );
                texture
                    .save_to_png(path)
                    .context("Could not save the PNG")?;
                ensure!(path.is_file(), "GTK did not write a PNG");
                return Ok(());
            }
        }
        if Instant::now() >= deadline {
            anyhow::bail!("The window did not finish drawing ({} × {})", width, height);
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}
