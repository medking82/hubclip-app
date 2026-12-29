//! The approved diagram uses logical pixels. Pango keeps names inside the
//! outlines and supplies the same font fallback as the rest of the window.
use crate::wizard_words::{Words, hdmi};
use gtk::subclass::prelude::*;
use gtk::{cairo, gdk, glib, graphene, pango, prelude::*};
use hubclip_core::{
    detector::Side,
    local::ScreenId,
    setup::{Step, View},
};
use std::{
    cell::RefCell,
    f64::consts::{FRAC_PI_2, PI},
    time::Instant,
};

#[derive(Clone, PartialEq)]
struct Scene {
    paint: Paint,
    lamp: f64,
    screen: String,
    second: String,
    peer: String,
    badge: String,
    here: &'static str,
}

impl Scene {
    fn new(w: Words, v: &View, choices: Option<&[(bool, String)]>) -> Self {
        use Step::*;
        let s = v.step;
        let stage = match s {
            Welcome | Check => 9,
            TvSearch | TvFound | TvAllow | TvNone | Join => 0,
            Hdmi | HdmiPick | HdmiTry | MonitorAllow | MonitorInput | MonitorPick
            | MonitorSilent => 1,
            Learn | Learned | LearnNone | LearnTrace => 2,
            Code => 3,
        };
        let all = s == Welcome;
        // The TV counts as done only once its input is saved.
        let asking_input = stage == 1;
        let has_tv = all || asking_input || (stage > 1 && v.done.tv) || (stage == 0 && s != Join);
        let cabled = all || asking_input || (stage > 1 && v.done.tv && v.done.input);
        let hub = all
            || (stage >= 2
                && (v.done.hub || matches!(s, Learn | Learned | LearnNone | LearnTrace)))
            || (v.joined && stage >= 1 && v.done.hub);
        let peer = all
            || matches!(s, Join | Learn | Learned | Code)
            || (s == Check && v.done.peer)
            || v.joined;
        let peer_cable = all || (s == Check && v.done.peer && has_tv) || (v.joined && stage >= 1);
        let away = match v.side {
            Some(Side::Away) => true,
            Some(Side::Here) => false,
            _ => v.presses % 2 == 1,
        };
        let monitor_step = matches!(s, MonitorAllow | MonitorInput | MonitorPick | MonitorSilent);
        let found = choices.unwrap_or_default();
        let configured = s == Check || stage >= 2 && !all;
        let count = if s == TvFound {
            found.len()
        } else if configured {
            v.screens.len()
        } else {
            0
        };
        let split = count >= 2;
        let monitor = monitor_step
            || s == TvFound && matches!(found, [(false, _)])
            || configured
                && matches!(v.screens.as_slice(), [screen] if screen.screen != ScreenId::Tv);
        let shown = s == TvFound && !found.is_empty() || has_tv || monitor || split;
        let monitor_picture = s == MonitorInput;
        let configured_picture = configured && !v.screens.is_empty();
        let cabled = if monitor_step {
            monitor_picture
        } else {
            cabled || configured_picture
        };
        let peer_cable = if monitor_step {
            false
        } else if split && s == Check {
            true
        } else {
            peer_cable || (configured_picture && v.done.peer)
        };
        let input_pick = s == HdmiPick;
        let monitor_input = v
            .monitor_input
            .map_or_else(|| "?".into(), |input| w.monitor_input(input, true));
        let tv_on_peer = s == Check && cabled && v.done.hub && v.done.peer && away;
        let peer_name = v.peer.as_deref().unwrap_or(w.there());
        let op = |on| if on { 1.0 } else { 0.3 };
        let flag = |on: bool| f64::from(u8::from(on));
        Self {
            paint: Paint {
                hdmi_a_op: op(cabled),
                hdmi_a_solid: flag(cabled && !input_pick),
                hdmi_b_op: op(peer_cable),
                hdmi_b_solid: flag(peer_cable),
                hdmi_a_blue: flag(cabled && !input_pick && !tv_on_peer),
                hdmi_b_blue: flag(tv_on_peer),
                hub_op: op(hub && s != LearnNone),
                usb_b_op: op(hub && peer),
                usb_a_blue: flag(hub && !away),
                usb_b_blue: flag(hub && away),
                tv_op: op(shown
                    && s != TvNone
                    && s != MonitorSilent
                    && (s != TvFound || !found.is_empty())),
                monitor: flag(monitor),
                split: flag(split),
                tv_fill: flag(cabled && !input_pick),
                peer_op: op(peer),
                peer_solid: flag(peer && s != Code),
                peer_ink: flag(peer),
                hub_fill: flag(s == Learn),
                badge_op: flag(
                    monitor_picture
                        || cabled && !monitor && !split && !all && !input_pick && v.input.is_some(),
                ),
            },
            lamp: flag(away) * 26.0,
            screen: match s {
                TvSearch => w.t("Looking…", "正在找…").into(),
                TvFound => found.first().map_or_else(String::new, |(tv, name)| {
                    if !*tv && split {
                        name.split_whitespace().next().unwrap_or(name).into()
                    } else {
                        name.clone()
                    }
                }),
                MonitorAllow => w.t("Allow?", "允许吗？").into(),
                MonitorInput => monitor_input.clone(),
                MonitorPick | MonitorSilent => "?".into(),
                TvAllow => w.t("Allow?", "允许吗？").into(),
                TvNone | HdmiPick => "?".into(),
                Hdmi | HdmiTry => hdmi(v),
                Join => String::new(),
                _ if tv_on_peer => peer_name.into(),
                _ if cabled => w.here().into(),
                _ => String::new(),
            },
            second: if s == TvFound {
                found.get(1).map_or_else(String::new, |(tv, name)| {
                    if *tv {
                        name.clone()
                    } else {
                        name.split_whitespace().next().unwrap_or(name).into()
                    }
                })
            } else if split {
                if tv_on_peer { peer_name } else { w.here() }.into()
            } else {
                String::new()
            },
            peer: peer_name.into(),
            badge: if monitor_picture {
                monitor_input
            } else {
                hdmi(v)
            },
            here: w.here(),
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
struct Paint {
    hdmi_a_op: f64,
    hdmi_a_solid: f64,
    hdmi_b_op: f64,
    hdmi_b_solid: f64,
    hdmi_a_blue: f64,
    hdmi_b_blue: f64,
    hub_op: f64,
    usb_b_op: f64,
    usb_a_blue: f64,
    usb_b_blue: f64,
    tv_op: f64,
    monitor: f64,
    split: f64,
    tv_fill: f64,
    peer_op: f64,
    peer_solid: f64,
    peer_ink: f64,
    hub_fill: f64,
    badge_op: f64,
}

impl Paint {
    fn blend(self, to: Self, t: f64) -> Self {
        let blend = |a, b| a + (b - a) * t;
        Self {
            hdmi_a_op: blend(self.hdmi_a_op, to.hdmi_a_op),
            hdmi_a_solid: blend(self.hdmi_a_solid, to.hdmi_a_solid),
            hdmi_b_op: blend(self.hdmi_b_op, to.hdmi_b_op),
            hdmi_b_solid: blend(self.hdmi_b_solid, to.hdmi_b_solid),
            hdmi_a_blue: blend(self.hdmi_a_blue, to.hdmi_a_blue),
            hdmi_b_blue: blend(self.hdmi_b_blue, to.hdmi_b_blue),
            hub_op: blend(self.hub_op, to.hub_op),
            usb_b_op: blend(self.usb_b_op, to.usb_b_op),
            usb_a_blue: blend(self.usb_a_blue, to.usb_a_blue),
            usb_b_blue: blend(self.usb_b_blue, to.usb_b_blue),
            tv_op: blend(self.tv_op, to.tv_op),
            monitor: blend(self.monitor, to.monitor),
            split: blend(self.split, to.split),
            tv_fill: blend(self.tv_fill, to.tv_fill),
            peer_op: blend(self.peer_op, to.peer_op),
            peer_solid: blend(self.peer_solid, to.peer_solid),
            peer_ink: blend(self.peer_ink, to.peer_ink),
            hub_fill: blend(self.hub_fill, to.hub_fill),
            badge_op: blend(self.badge_op, to.badge_op),
        }
    }
}

struct Motion {
    scene: Scene,
    from_paint: Paint,
    from_lamp: f64,
    fade: Instant,
    slide: Instant,
}

impl Motion {
    fn current(&self) -> (Paint, f64) {
        let fade = curve(self.fade.elapsed().as_secs_f64() / 0.25, 0.0, 0.0, 0.58);
        let slide = curve(self.slide.elapsed().as_secs_f64() / 0.42, 0.3, 1.5, 0.5);
        (
            self.from_paint.blend(self.scene.paint, fade),
            self.from_lamp + (self.scene.lamp - self.from_lamp) * slide,
        )
    }
}

// CSS easings specify time on the x-axis, so solve x before reading y.
fn curve(time: f64, x1: f64, y1: f64, x2: f64) -> f64 {
    if time >= 1.0 {
        return 1.0;
    }
    let bezier =
        |t: f64, a, b| 3.0 * (1.0 - t).powi(2) * t * a + 3.0 * (1.0 - t) * t * t * b + t.powi(3);
    let (mut low, mut high) = (0.0, 1.0);
    for _ in 0..16 {
        let mid = (low + high) / 2.0;
        if bezier(mid, x1, x2) < time {
            low = mid;
        } else {
            high = mid;
        }
    }
    bezier((low + high) / 2.0, y1, 1.0)
}

mod imp {
    use super::*;
    use std::cell::Cell;

    #[derive(Default)]
    pub struct Picture {
        pub(super) motion: RefCell<Option<Motion>>,
        pub(super) dark: Cell<bool>,
        pub(super) ticking: Cell<bool>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for Picture {
        const NAME: &'static str = "HubClipWizardPicture";
        type Type = super::Picture;
        type ParentType = gtk::Widget;
        fn class_init(class: &mut Self::Class) {
            class.set_accessible_role(gtk::AccessibleRole::Img);
        }
    }
    impl ObjectImpl for Picture {}
    impl WidgetImpl for Picture {
        fn measure(&self, orientation: gtk::Orientation, _: i32) -> (i32, i32, i32, i32) {
            let size = if orientation == gtk::Orientation::Horizontal {
                464
            } else {
                200
            };
            (size, size, -1, -1)
        }
        fn snapshot(&self, snapshot: &gtk::Snapshot) {
            if let Some(motion) = self.motion.borrow().as_ref() {
                let (paint, lamp) = if self.obj().settings().is_gtk_enable_animations() {
                    motion.current()
                } else {
                    (motion.scene.paint, motion.scene.lamp)
                };
                self.obj()
                    .draw(snapshot, &motion.scene, paint, lamp, self.dark.get());
            }
        }
    }
}

glib::wrapper! {
    pub struct Picture(ObjectSubclass<imp::Picture>) @extends gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

impl Picture {
    pub(crate) fn new(w: Words) -> Self {
        let picture: Self = glib::Object::new();
        picture.update_property(&[gtk::accessible::Property::Label(w.t(
            "How the screens, both computers and the hub are connected",
            "屏幕、两台电脑和 Hub 的连接图",
        ))]);
        picture
    }

    pub(crate) fn dark(&self, dark: bool) {
        self.imp().dark.set(dark);
        self.queue_draw();
    }

    pub(crate) fn show_view(&self, w: Words, view: &View, choices: Option<&[(bool, String)]>) {
        let scene = Scene::new(w, view, choices);
        let imp = self.imp();
        let mut motion = imp.motion.borrow_mut();
        if motion.as_ref().is_some_and(|m| m.scene == scene) {
            return;
        }
        let now = Instant::now();
        let animated = motion.is_some() && self.settings().is_gtk_enable_animations();
        if let Some(old) = motion.as_mut().filter(|_| animated) {
            let (paint, lamp) = old.current();
            if old.scene.paint != scene.paint {
                old.fade = now;
                old.from_paint = paint;
            }
            if old.scene.lamp != scene.lamp {
                old.slide = now;
                old.from_lamp = lamp;
            }
            old.scene = scene;
        } else {
            *motion = Some(Motion {
                from_paint: scene.paint,
                from_lamp: scene.lamp,
                scene,
                fade: now,
                slide: now,
            });
        }
        self.queue_draw();
        if animated && !imp.ticking.replace(true) {
            self.add_tick_callback(|picture, _| {
                picture.queue_draw();
                let imp = picture.imp();
                let moving = imp.motion.borrow().as_ref().is_some_and(|m| {
                    m.fade.elapsed().as_millis() < 250 || m.slide.elapsed().as_millis() < 420
                });
                if moving && picture.settings().is_gtk_enable_animations() {
                    glib::ControlFlow::Continue
                } else {
                    imp.ticking.set(false);
                    glib::ControlFlow::Break
                }
            });
        }
    }

    fn draw(&self, snapshot: &gtk::Snapshot, scene: &Scene, paint: Paint, lamp: f64, dark: bool) {
        let [ink, dim, blue, main, white, softer] = palette(dark);
        let cr = snapshot.append_cairo(&graphene::Rect::new(0., 0., 464., 200.));
        cr.set_line_width(2.5);
        cr.set_line_cap(cairo::LineCap::Round);
        let mix_position = |from, to, t| from + (to - from) * t;
        let left = mix_position(147. + 15. * paint.monitor, 100., paint.split);
        let right = 464. - left;
        for (start, end, turn, tail, opacity, solid, color) in [
            (
                66.,
                left - 1. + paint.split,
                88.,
                22.0_f64,
                paint.hdmi_a_op,
                paint.hdmi_a_solid,
                mix(ink, blue, paint.hdmi_a_blue),
            ),
            (
                398.,
                right + 1. - paint.split,
                376.,
                -22.,
                paint.hdmi_b_op,
                paint.hdmi_b_solid,
                mix(ink, blue, paint.hdmi_b_blue),
            ),
        ] {
            for (dash, alpha) in [(&[][..], solid), (&[1., 8.][..], 1.0 - solid)] {
                if alpha <= 0.0 {
                    continue;
                }
                cr.set_dash(dash, 0.);
                cr.move_to(start, 122.);
                cr.line_to(start, 72.);
                cr.curve_to(
                    start,
                    72. - tail.abs() * 2. / 3.,
                    turn - tail * 2. / 3.,
                    50.,
                    turn,
                    50.,
                );
                cr.line_to(end, 50.);
                stroke(&cr, color, opacity * alpha);
            }
        }
        cr.set_dash(&[], 0.);
        for (x, end, opacity, amount) in [
            (120., 192., paint.hub_op, paint.usb_a_blue),
            (344., 272., paint.usb_b_op, paint.usb_b_blue),
        ] {
            cr.move_to(x, 152.);
            cr.line_to(end, 152.);
            stroke(&cr, mix(ink, blue, amount), opacity);
        }

        let top = mix_position(5. + 12. * paint.monitor, 21., paint.split);
        let center = mix_position(232., 163., paint.split);
        let screen_width = mix_position(170. - 30. * paint.monitor, 126., paint.split);
        for (x, opacity) in [
            (center, paint.tv_op),
            (464. - center, paint.tv_op * paint.split),
        ] {
            if opacity <= 0. {
                continue;
            }
            rounded(
                &cr,
                x - screen_width / 2.,
                top,
                screen_width,
                101. - top,
                15.,
            );
            fill_stroke(&cr, blue, ink, opacity * paint.tv_fill * 0.2, opacity);
            cr.move_to(x - 24., 110.);
            cr.line_to(x + 24., 110.);
            stroke(&cr, ink, opacity);
        }

        rounded(&cr, 12., 122., 108., 60., 17.);
        fill_stroke(&cr, softer, ink, 1., 1.);
        rounded(&cr, 344., 122., 108., 60., 17.);
        source(&cr, softer, paint.peer_op);
        let _ = cr.fill();
        for (dash, alpha) in [
            (&[][..], paint.peer_solid),
            (&[5., 6.][..], 1.0 - paint.peer_solid),
        ] {
            if alpha <= 0.0 {
                continue;
            }
            cr.set_line_cap(cairo::LineCap::Butt);
            cr.set_dash(dash, 0.);
            rounded(&cr, 344., 122., 108., 60., 17.);
            stroke(&cr, ink, paint.peer_op * alpha);
        }
        cr.set_dash(&[], 0.);

        // The hub fades as one, so that its lamp hides what is under it.
        cr.push_group();
        rounded(&cr, 192., 132., 80., 40., 20.);
        fill_stroke(&cr, blue, ink, paint.hub_fill * 0.2, 1.);
        cr.set_line_width(2.);
        for x in [219., 245.] {
            cr.arc(x, 152., 5.5, 0., 2. * PI);
            stroke(&cr, dim, 1.);
        }
        cr.arc(219. + lamp, 152., 7.5, 0., 2. * PI);
        source(&cr, blue, 1.);
        let _ = cr.fill();
        let _ = cr.pop_group_to_source();
        let _ = cr.paint_with_alpha(paint.hub_op);
        let badge_width = if scene.paint.monitor > 0. { 84. } else { 72. };
        rounded(&cr, 66. - badge_width / 2., 76., badge_width, 26., 13.);
        source(&cr, main, paint.badge_op);
        let _ = cr.fill();
        drop(cr);

        for (text, x, baseline, width, size, weight, color) in [
            (
                scene.screen.as_str(),
                center as f32,
                mix_position(59. + 6. * paint.monitor, 67., paint.split) as f32,
                (screen_width - 24.) as i32,
                if scene.paint.split > 0. { 15 } else { 17 },
                pango::Weight::Semibold,
                alpha(ink, paint.tv_op),
            ),
            (
                scene.second.as_str(),
                (464. - center) as f32,
                67.,
                102,
                15,
                pango::Weight::Semibold,
                alpha(ink, paint.tv_op * paint.split),
            ),
            (scene.here, 66., 157., 88, 15, pango::Weight::Medium, ink),
            (
                scene.peer.as_str(),
                398.,
                157.,
                88,
                15,
                pango::Weight::Medium,
                mix(dim, ink, paint.peer_ink),
            ),
            (
                scene.badge.as_str(),
                66.,
                94.,
                badge_width as i32 - 2,
                13,
                pango::Weight::Semibold,
                alpha(white, paint.badge_op),
            ),
        ] {
            if text.is_empty() || color.alpha() == 0. {
                continue;
            }
            let layout = self.create_pango_layout(Some(text));
            // The window's own face, whatever the desktop makes of it.
            let mut font = self.pango_context().font_description().unwrap_or_default();
            font.set_absolute_size(f64::from(size * pango::SCALE));
            font.set_weight(weight);
            layout.set_font_description(Some(&font));
            layout.set_width(width * pango::SCALE);
            layout.set_alignment(pango::Alignment::Center);
            layout.set_ellipsize(pango::EllipsizeMode::End);
            layout.set_single_paragraph_mode(true);
            snapshot.save();
            snapshot.translate(&graphene::Point::new(
                x - width as f32 / 2.,
                baseline - layout.baseline() as f32 / pango::SCALE as f32,
            ));
            snapshot.append_layout(&layout, &color);
            snapshot.restore();
        }
    }
}

fn palette(dark: bool) -> [gdk::RGBA; 6] {
    let [ink, dim, blue, softer] = if dark {
        ["#f3f3f4", "#c3c5c9", "#4a9bff", "rgba(255,255,255,.07)"]
    } else {
        ["#1b1c1e", "#4b4d51", "#2a7de1", "rgba(27,28,30,.055)"]
    };
    [ink, dim, blue, "#1c71d8", "#fff", softer].map(|c| gdk::RGBA::parse(c).expect("wizard colour"))
}

fn alpha(color: gdk::RGBA, amount: f64) -> gdk::RGBA {
    gdk::RGBA::new(
        color.red(),
        color.green(),
        color.blue(),
        color.alpha() * amount as f32,
    )
}

fn mix(a: gdk::RGBA, b: gdk::RGBA, t: f64) -> gdk::RGBA {
    let blend = |a, b| a + (b - a) * t as f32;
    gdk::RGBA::new(
        blend(a.red(), b.red()),
        blend(a.green(), b.green()),
        blend(a.blue(), b.blue()),
        blend(a.alpha(), b.alpha()),
    )
}

fn source(cr: &cairo::Context, color: gdk::RGBA, opacity: f64) {
    let color = alpha(color, opacity);
    cr.set_source_rgba(
        color.red().into(),
        color.green().into(),
        color.blue().into(),
        color.alpha().into(),
    );
}

fn stroke(cr: &cairo::Context, color: gdk::RGBA, opacity: f64) {
    source(cr, color, opacity);
    let _ = cr.stroke();
}

fn fill_stroke(cr: &cairo::Context, fill: gdk::RGBA, ink: gdk::RGBA, fill_op: f64, line_op: f64) {
    source(cr, fill, fill_op);
    let _ = cr.fill_preserve();
    stroke(cr, ink, line_op);
}

fn rounded(cr: &cairo::Context, x: f64, y: f64, w: f64, h: f64, r: f64) {
    cr.new_sub_path();
    cr.arc(x + w - r, y + r, r, -FRAC_PI_2, 0.);
    cr.arc(x + w - r, y + h - r, r, 0., FRAC_PI_2);
    cr.arc(x + r, y + h - r, r, FRAC_PI_2, PI);
    cr.arc(x + r, y + r, r, PI, 3. * FRAC_PI_2);
    cr.close_path();
}

pub(crate) fn close_mark() -> gtk::DrawingArea {
    let image = gtk::DrawingArea::builder()
        .content_width(11)
        .content_height(11)
        .halign(gtk::Align::Center)
        .valign(gtk::Align::Center)
        .build();
    image.set_draw_func(|widget, cr, _, _| {
        cr.set_line_width(1.6);
        cr.set_line_cap(cairo::LineCap::Round);
        cr.move_to(1., 1.);
        cr.line_to(10., 10.);
        cr.move_to(10., 1.);
        cr.line_to(1., 10.);
        stroke(cr, widget.color(), 1.);
    });
    image
}

pub(crate) fn check_mark(size: i32, w: Words) -> gtk::DrawingArea {
    let image = gtk::DrawingArea::builder()
        .content_width(size)
        .content_height(size)
        .valign(gtk::Align::Center)
        .build();
    image.set_accessible_role(gtk::AccessibleRole::Img);
    image.set_draw_func(move |widget, cr, _, _| {
        let dark = widget
            .root()
            .and_downcast::<gtk::Window>()
            .is_some_and(|root| root.has_css_class("dark"));
        let [_, dim, blue, main, white, _] = palette(dark);
        let scale = f64::from(size) / 24.;
        cr.scale(scale, scale);
        let missing = widget.has_css_class("missing");
        if missing || widget.has_css_class("later") || widget.has_css_class("off") {
            cr.arc(12., 12., 10.5, 0., 2. * PI);
            if missing {
                cr.set_dash(&[4., 4.], 0.);
            }
            cr.set_line_width(2.);
            stroke(cr, dim, 1.);
            if widget.has_css_class("later") {
                for x in [7.5, 12., 16.5] {
                    cr.arc(x, 12., 1.4, 0., 2. * PI);
                    source(cr, dim, 1.);
                    let _ = cr.fill();
                }
            }
        } else {
            cr.arc(12., 12., 12., 0., 2. * PI);
            source(cr, if size == 24 { main } else { blue }, 1.);
            let _ = cr.fill();
            cr.move_to(7., 12.4);
            cr.line_to(10.4, 15.8);
            cr.line_to(17., 9.);
            cr.set_line_width(if size == 24 { 2.2 } else { 2.4 });
            cr.set_line_cap(cairo::LineCap::Round);
            cr.set_line_join(cairo::LineJoin::Round);
            stroke(cr, white, 1.);
        }
    });
    set_mark(&image, w, Mark::Ready);
    image
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Mark {
    Ready,
    /// Left to do, and counted in the heading. Only this one is dashed.
    Missing,
    /// Nothing to do now; the system asks when it matters.
    Later,
    Off,
}

pub(crate) fn set_mark(image: &gtk::DrawingArea, w: Words, mark: Mark) {
    for (class, of) in [
        ("missing", Mark::Missing),
        ("later", Mark::Later),
        ("off", Mark::Off),
    ] {
        if mark == of {
            image.add_css_class(class);
        } else {
            image.remove_css_class(class);
        }
    }
    image.update_property(&[gtk::accessible::Property::Label(match mark {
        Mark::Ready => w.t("Ready", "正常"),
        Mark::Missing => w.t("Not set up", "还没设置"),
        Mark::Later => w.t("Asked later", "以后会问"),
        Mark::Off => w.t("Off", "没有打开"),
    })]);
    image.queue_draw();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tv_that_answers_is_solid_and_lit_before_its_input_is_saved() {
        let scene = |step, joined| {
            let view = View::example(step, joined, "Den TV", "Mac");
            assert!(!view.done.tv);
            Scene::new(Words(false), &view, None)
        };
        for joined in [false, true] {
            let asked = scene(Step::Hdmi, joined);
            assert_eq!(
                (asked.screen.as_str(), asked.badge.as_str()),
                ("HDMI 1", "HDMI 1")
            );
            for shown in [asked, scene(Step::HdmiTry, joined)] {
                let p = shown.paint;
                assert_eq!((p.tv_op, p.tv_fill, p.badge_op), (1., 1., 1.));
                assert_eq!((p.hdmi_a_op, p.hdmi_a_solid, p.hdmi_a_blue), (1., 1., 1.));
            }
            // Which input it is on is not known here.
            let p = scene(Step::HdmiPick, joined).paint;
            assert_eq!((p.tv_op, p.tv_fill, p.badge_op), (1., 0., 0.));
            assert_eq!((p.hdmi_a_op, p.hdmi_a_solid), (1., 0.));
        }
    }
}
