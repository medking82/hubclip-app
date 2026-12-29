//! A setup window talks to the service on a worker thread. A single request
//! owns the socket at a time, including when the window closes during a poll.
use crate::service;
use crate::wizard_picture::{Mark, Picture, check_mark, close_mark, set_mark};
use crate::wizard_words::{Words, digits_over, hdmi};
#[path = "wizard_screens.rs"]
mod screens;
use anyhow::Result;
use gtk::{gdk, gio, glib, graphene, pango, prelude::*};
use hubclip_core::{
    setup::{Ask, Digits, Item, Step, Trouble, View},
    socket,
};
use screens::{Choices, Ports};
use std::{
    cell::{Cell, RefCell},
    pin::Pin,
    rc::Rc,
    sync::Arc,
    time::{Duration, Instant},
};

thread_local! {
    static OPEN: glib::WeakRef<gtk::Window> = glib::WeakRef::new();
}

pub(crate) fn open(app: &adw::Application) {
    open_at(app, None);
}

pub(crate) fn open_at(app: &adw::Application, item: Option<Item>) {
    if let Some(window) = OPEN.with(glib::WeakRef::upgrade) {
        if window.is_visible() {
            window.present();
        }
        return;
    }
    let (window, wizard) = Wizard::new(
        Words(crate::words::chinese()),
        View::default(),
        |ask| socket::ask_setup(&socket::path()?, ask),
        Rc::new(UserLogin),
        None,
    );
    window.set_application(Some(app));
    OPEN.with(|open| open.set(Some(&window)));
    window.present();
    wizard.send(Ask::Open(item));
}

pub(crate) type Later<T> = Pin<Box<dyn Future<Output = T>>>;

/// Whether HubClip opens at login. None in a copy that was never installed.
pub(crate) trait Login {
    fn get(&self) -> Later<Option<bool>>;
    fn set(&self, on: bool) -> Later<bool>;
}

struct UserLogin;

impl Login for UserLogin {
    fn get(&self) -> Later<Option<bool>> {
        Box::pin(service::opens_at_login())
    }

    fn set(&self, on: bool) -> Later<bool> {
        Box::pin(async move {
            let done = service::open_at_login(on).await;
            if let Err(error) = &done {
                eprintln!("login: {error}");
            }
            done.is_ok()
        })
    }
}

type Service = dyn Fn(Ask) -> Result<View> + Send + Sync;

pub(crate) struct Wizard {
    window: glib::WeakRef<gtk::Window>,
    surface: gtk::Box,
    scroll: gtk::ScrolledWindow,
    text: gtk::Box,
    picture: Picture,
    close: gtk::Button,
    back: gtk::Button,
    skip: gtk::Button,
    second: gtk::Button,
    main: gtk::Button,
    page: RefCell<Option<Page>>,
    w: Words,
    view: RefCell<View>,
    service: Arc<Service>,
    in_flight: Cell<bool>,
    acting: Cell<bool>,
    queued: Cell<Option<Ask>>,
    timer: RefCell<Option<glib::SourceId>>,
    closing: Cell<bool>,
    gone: Cell<bool>,
    login: Rc<dyn Login>,
    login_on: Cell<Option<bool>>,
    login_busy: Cell<bool>,
    login_absent: Cell<bool>,
    login_error: Cell<bool>,
    permission_busy: Cell<bool>,
    permission_ready: Cell<bool>,
    permission_error: Cell<Option<bool>>,
    permission_page: Cell<u64>,
}

impl Wizard {
    pub(crate) fn new(
        w: Words,
        view: View,
        service: impl Fn(Ask) -> Result<View> + Send + Sync + 'static,
        login: Rc<dyn Login>,
        login_on: Option<bool>,
    ) -> (gtk::Window, Rc<Self>) {
        let window = gtk::Window::builder()
            .title("HubClip")
            .decorated(false)
            .default_width(520)
            .default_height(680)
            .resizable(false)
            .build();
        window.add_css_class("hc");
        let provider = gtk::CssProvider::new();
        provider.load_from_string(concat!(
            include_str!("wizard.css"),
            include_str!("wizard-switch.css")
        ));
        let display = gtk::prelude::WidgetExt::display(&window);
        gtk::style_context_add_provider_for_display(
            &display,
            &provider,
            gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
        );
        window.connect_destroy(move |_| {
            gtk::style_context_remove_provider_for_display(&display, &provider)
        });

        let surface = column(0);
        surface.add_css_class("wizard-surface");
        surface.set_overflow(gtk::Overflow::Hidden);
        window.set_child(Some(&surface));

        let header = row(0);
        header.set_height_request(48);
        header.add_css_class("wizard-header");
        let close = button("", "close");
        close.set_child(Some(&close_mark()));
        name(&close, w.t("Close", "关闭"));
        close.set_tooltip_text(Some(w.t("Close", "关闭")));
        close.set_valign(gtk::Align::Center);
        let spacer = row(0);
        spacer.set_hexpand(true);
        header.append(&spacer);
        header.append(&close);
        surface.append(&header);

        let picture = Picture::new(w);
        surface.append(&picture);

        let text = column(8);
        text.set_margin_top(18);
        text.add_css_class("page");
        let scroll = gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Never)
            .vscrollbar_policy(gtk::PolicyType::Automatic)
            .overlay_scrolling(true)
            .propagate_natural_height(false)
            .vexpand(true)
            .child(&text)
            .build();
        scroll.set_focusable(false);
        surface.append(&scroll);

        let footer = row(6);
        footer.set_height_request(44);
        let back = button(w.t("Back", "上一步"), "quiet");
        let skip = button("", "quiet");
        let second = button("", "pill");
        let main = button("", "pill");
        main.add_css_class("main");
        let left = row(6);
        left.add_css_class("wizard-footer-left");
        left.append(&back);
        left.append(&skip);
        footer.append(&left);
        let spacer = row(0);
        spacer.set_hexpand(true);
        footer.append(&spacer);
        footer.append(&second);
        footer.append(&main);
        surface.append(&footer);

        let wizard = Rc::new(Self {
            window: window.downgrade(),
            surface,
            scroll,
            text,
            picture,
            close,
            back,
            skip,
            second,
            main,
            page: RefCell::new(None),
            w,
            view: RefCell::new(view),
            service: Arc::new(service),
            in_flight: Cell::new(false),
            acting: Cell::new(false),
            queued: Cell::new(None),
            timer: RefCell::new(None),
            closing: Cell::new(false),
            gone: Cell::new(false),
            login,
            login_on: Cell::new(login_on),
            login_busy: Cell::new(false),
            login_absent: Cell::new(false),
            login_error: Cell::new(false),
            permission_busy: Cell::new(false),
            permission_ready: Cell::new(false),
            permission_error: Cell::new(None),
            permission_page: Cell::new(0),
        });
        wizard.wire(&window);
        wizard.render(false);
        (window, wizard)
    }

    fn wire(self: &Rc<Self>, window: &gtk::Window) {
        let me = Rc::downgrade(self);
        self.back.connect_clicked(move |_| {
            if let Some(me) = me.upgrade() {
                me.send(Ask::Back);
            }
        });
        let me = Rc::downgrade(self);
        self.skip.connect_clicked(move |_| {
            if let Some(me) = me.upgrade() {
                me.send(Ask::Skip);
            }
        });
        for (button, primary) in [(&self.main, true), (&self.second, false)] {
            let me = Rc::downgrade(self);
            button.connect_clicked(move |_| {
                if let Some(me) = me.upgrade() {
                    if primary && me.view.borrow().step == Step::MonitorAllow {
                        me.allow_monitor();
                        return;
                    }
                    let action = me.action(primary);
                    if let Some((_, ask)) = action {
                        if (primary && !me.main.is_sensitive()) || ask == Ask::Look {
                            return;
                        }
                        if ask == Ask::Close {
                            me.finish();
                        } else {
                            me.send(ask);
                        }
                    }
                }
            });
        }
        let weak = window.downgrade();
        self.close.connect_clicked(move |_| {
            if let Some(window) = weak.upgrade() {
                window.close();
            }
        });
        // The window holds the controller until GTK destroys it.
        let me = self.clone();
        window.connect_close_request(move |_| {
            me.finish();
            glib::Propagation::Stop
        });
        let keys = gtk::EventControllerKey::new();
        keys.set_propagation_phase(gtk::PropagationPhase::Capture);
        let me = Rc::downgrade(self);
        keys.connect_key_pressed(move |_, key, _, modifiers| {
            let Some(me) = me.upgrade() else {
                return glib::Propagation::Proceed;
            };
            if modifiers.intersects(gdk::ModifierType::CONTROL_MASK | gdk::ModifierType::ALT_MASK) {
                return glib::Propagation::Proceed;
            }
            match key {
                gdk::Key::Escape => {
                    if me.back.is_visible() {
                        if me.back.is_sensitive() {
                            me.back.emit_clicked();
                        }
                    } else if me.close.is_sensitive() {
                        me.close.emit_clicked();
                    }
                }
                gdk::Key::Return | gdk::Key::KP_Enter => {
                    // A button that has the focus is pressed itself.
                    let on_button = me
                        .window
                        .upgrade()
                        .and_then(|window| gtk::prelude::GtkWindowExt::focus(&window))
                        .is_some_and(|w| {
                            w.is::<gtk::Button>()
                                && (!w.is::<gtk::ToggleButton>()
                                    || w.has_css_class("screen-choice"))
                        });
                    if on_button || !me.main.is_visible() {
                        return glib::Propagation::Proceed;
                    }
                    if me.main.is_sensitive() {
                        me.main.emit_clicked();
                    }
                }
                _ => return glib::Propagation::Proceed,
            }
            glib::Propagation::Stop
        });
        window.add_controller(keys);

        let theme = adw::StyleManager::default();
        let weak = window.downgrade();
        let picture = self.picture.downgrade();
        let follow_theme = move |theme: &adw::StyleManager| {
            if let (Some(window), Some(picture)) = (weak.upgrade(), picture.upgrade()) {
                css(&window, "dark", theme.is_dark());
                picture.dark(theme.is_dark());
            }
        };
        follow_theme(&theme);
        let handler = Cell::new(Some(theme.connect_dark_notify(follow_theme)));
        window.connect_destroy(move |_| {
            if let Some(handler) = handler.take() {
                theme.disconnect(handler);
            }
        });

        let settings = window.settings();
        let surface = self.surface.downgrade();
        let follow_motion = move |settings: &gtk::Settings| {
            if let Some(surface) = surface.upgrade() {
                css(&surface, "motion", settings.is_gtk_enable_animations());
            }
        };
        follow_motion(&settings);
        let handler = Cell::new(Some(
            settings.connect_gtk_enable_animations_notify(follow_motion),
        ));
        window.connect_destroy(move |_| {
            if let Some(handler) = handler.take() {
                settings.disconnect(handler);
            }
        });
        window.connect_realize(|window| {
            let Some(surface) = window.surface() else {
                return;
            };
            if let Some(monitor) = surface.display().monitor_at_surface(&surface) {
                fit_height(window, &monitor);
            }
            let weak = window.downgrade();
            surface.connect_enter_monitor(move |_, monitor| {
                if let Some(window) = weak.upgrade() {
                    fit_height(&window, monitor);
                }
            });
        });
        drag_empty(window, &self.surface);
    }

    fn finish(self: &Rc<Self>) {
        if self.closing.replace(true) {
            return;
        }
        if let Some(window) = self.window.upgrade() {
            window.set_visible(false);
        }
        self.send(Ask::Close);
    }

    fn send(self: &Rc<Self>, ask: Ask) {
        let close = ask == Ask::Close;
        if !close && (self.closing.get() || self.acting.get() || self.view.borrow().joining) {
            return;
        }
        if self.view.borrow().step == Step::MonitorAllow && ask != Ask::MonitorAllowed {
            self.leave_permission_page();
        }
        self.cancel_timer();
        self.acting.set(true);
        if self.in_flight.get() {
            self.queued.set(Some(ask));
            self.controls();
        } else {
            self.request(ask);
        }
    }

    fn cancel_timer(&self) {
        if let Some(timer) = self.timer.borrow_mut().take() {
            timer.remove();
        }
    }

    fn request(self: &Rc<Self>, ask: Ask) {
        let close = ask == Ask::Close;
        let polled = (ask == Ask::Look).then(Instant::now);
        let service = self.service.clone();
        let me = self.clone();
        // Keep the application alive after hiding the last window until Close
        // has followed any pending request.
        let hold = self
            .window
            .upgrade()
            .and_then(|window| window.application())
            .map(|app| app.hold());
        self.in_flight.set(true);
        self.controls();
        glib::spawn_future_local(async move {
            let answer = gio::spawn_blocking(move || service(ask)).await;
            me.in_flight.set(false);
            if close {
                if let Some(window) = me.window.upgrade() {
                    window.destroy();
                }
            } else {
                if let Some(next) = me.queued.take() {
                    // Discovery indexes only belong to the list that was drawn.
                    let still_current = match (&next, &answer) {
                        (Ask::UseTv(_) | Ask::UseScreens { .. }, Ok(Ok(after))) => {
                            let before = me.view.borrow();
                            after.step == Step::TvFound
                                && before.tvs == after.tvs
                                && before.monitors == after.monitors
                        }
                        (Ask::UseTv(_) | Ask::UseScreens { .. }, _) => false,
                        _ => true,
                    };
                    if still_current {
                        me.request(next);
                        return;
                    }
                }
                me.acting.set(false);
                match answer {
                    Ok(Ok(view)) => {
                        me.gone.set(false);
                        let before = me.view.replace(view);
                        let after = me.view.borrow();
                        if before.step != after.step || before.monitor != after.monitor {
                            me.leave_permission_page();
                        }
                    }
                    _ => me.gone.set(true),
                }
                me.render(true);
                me.check_login();
                if !me.send_permission() {
                    me.poll(polled);
                }
            }
            drop(hold);
        });
    }

    fn poll(self: &Rc<Self>, last_poll: Option<Instant>) {
        let v = self.view.borrow();
        let fast = v.joining
            || v.monitor_busy
            || matches!(
                v.step,
                Step::TvSearch | Step::TvAllow | Step::HdmiTry | Step::Learn | Step::Code
            );
        let interval = Duration::from_millis(if fast { 200 } else { 1_000 });
        let wait = last_poll.map_or(interval, |started| {
            interval.saturating_sub(started.elapsed())
        });
        let me = Rc::downgrade(self);
        let timer = glib::timeout_add_local_once(wait, move || {
            if let Some(me) = me.upgrade() {
                me.timer.borrow_mut().take();
                me.request(Ask::Look);
            }
        });
        self.timer.replace(Some(timer));
    }

    fn leave_permission_page(&self) {
        self.permission_page
            .set(self.permission_page.get().wrapping_add(1));
        self.permission_ready.set(false);
        self.permission_error.set(None);
    }

    fn allow_monitor(self: &Rc<Self>) {
        if !self.main.is_sensitive() || self.acting.get() || self.permission_busy.replace(true) {
            return;
        }
        self.permission_error.set(Some(false));
        let page = self.permission_page.get();
        let me = self.clone();
        self.render(false);
        glib::spawn_future_local(async move {
            let answer = service::allow_monitors().await;
            me.permission_busy.set(false);
            if me.closing.get() {
                return;
            }
            if page == me.permission_page.get() {
                match answer {
                    Ok(true) => {
                        me.permission_error.set(None);
                        me.permission_ready.set(true);
                    }
                    Ok(false) => (),
                    Err(error) => {
                        eprintln!("monitor permission: {error}");
                        me.permission_error.set(Some(true));
                    }
                }
            }
            if !me.send_permission() {
                me.render(true);
            }
        });
    }

    fn send_permission(self: &Rc<Self>) -> bool {
        // Read an outstanding poll first. It may have moved on to another page.
        if self.in_flight.get()
            || self.gone.get()
            || self.closing.get()
            || self.view.borrow().step != Step::MonitorAllow
            || self.view.borrow().monitor_busy
            || !self.permission_ready.replace(false)
        {
            return false;
        }
        self.send(Ask::MonitorAllowed);
        true
    }

    fn check_login(self: &Rc<Self>) {
        if self.view.borrow().step == Step::Check
            && self.login_on.get().is_none()
            && !self.login_absent.get()
        {
            self.login_job(None);
        }
    }

    fn login_job(self: &Rc<Self>, change: Option<bool>) {
        if self.login_busy.replace(true) {
            return;
        }
        let login = self.login.clone();
        let me = self.clone();
        self.controls();
        let hold = self
            .window
            .upgrade()
            .and_then(|window| window.application())
            .map(|app| app.hold());
        glib::spawn_future_local(async move {
            match change {
                Some(on) => {
                    let done = login.set(on).await;
                    me.login_error.set(!done);
                    if done {
                        me.login_on.set(Some(on));
                    }
                }
                None => {
                    let on = login.get().await;
                    me.login_absent.set(on.is_none());
                    me.login_on.set(on);
                }
            }
            me.login_busy.set(false);
            if !me.closing.get() {
                me.render(true);
            }
            drop(hold);
        });
    }

    fn render(self: &Rc<Self>, announce: bool) {
        let v = self.view.borrow();
        let changed_step = self.page.borrow().as_ref().is_none_or(|p| p.step != v.step);
        if changed_step {
            while let Some(child) = self.text.first_child() {
                self.text.remove(&child);
            }
            self.scroll.vadjustment().set_value(0.);
            self.page.replace(Some(Page::new(self, v.step)));
        }
        let changed = self
            .page
            .borrow()
            .as_ref()
            .expect("page built")
            .update(self, &v);
        self.update_picture(&v);
        drop(v);
        let main = self.main.get_visible();
        self.controls();
        // The button for new digits moves when the old ones end.
        if changed_step || main != self.main.get_visible() {
            self.focus_page();
        }
        if announce && !changed.is_empty() {
            self.text
                .announce(&changed, gtk::AccessibleAnnouncementPriority::Medium);
        }
    }

    fn update_picture(&self, v: &View) {
        let page = self.page.borrow();
        let choices = page.as_ref().and_then(|page| match &page.content {
            Content::Found(choices) => Some(choices.chosen_names()),
            _ => None,
        });
        self.picture.show_view(self.w, v, choices.as_deref());
    }

    fn focus_page(&self) {
        // Not is_visible, which says no while the window itself is not shown.
        let page = self.page.borrow();
        let Some(page) = page.as_ref() else {
            return;
        };
        let port = match &page.content {
            Content::Ports(ports) => ports.selected_button(),
            _ => None,
        };
        let target = port
            .as_ref()
            .map(gtk::prelude::Cast::upcast_ref)
            .or(page
                .first
                .as_ref()
                .filter(|w| w.is_sensitive() && w.get_visible()))
            .or_else(|| self.main.get_visible().then(|| self.main.upcast_ref()))
            .or_else(|| self.second.get_visible().then(|| self.second.upcast_ref()))
            .or_else(|| self.back.get_visible().then(|| self.back.upcast_ref()))
            .unwrap_or(self.close.upcast_ref());
        target.grab_focus();
    }

    fn controls(&self) {
        use Step::*;
        let v = self.view.borrow();
        let back = matches!(
            v.step,
            TvSearch
                | TvFound
                | TvAllow
                | TvNone
                | HdmiPick
                | HdmiTry
                | MonitorAllow
                | MonitorPick
                | MonitorSilent
                | Learn
                | LearnNone
                | Code
                | Join
                | Check
        );
        let skip = !matches!(v.step, HdmiTry | Learned | Check);
        let skip_words = match v.step {
            Welcome => self
                .w
                .t("Just use the clipboard here", "先只用这台的剪贴板"),
            MonitorAllow | MonitorInput | MonitorPick | MonitorSilent => {
                self.w.t("Skip This One", "跳过这台")
            }
            LearnTrace => self.w.t("Don't follow the button", "不跟随按钮"),
            _ => self.w.t("Skip This Step", "跳过这步"),
        };
        // Not while a request is on its way: send() turns a second one down, and
        // a button that is switched off for a moment flashes and loses the focus.
        let locked = v.joining || self.closing.get();
        self.back.set_visible(back);
        self.back.set_sensitive(!locked);
        self.skip.set_visible(skip);
        self.skip.set_label(skip_words);
        self.skip.set_sensitive(!locked);
        self.close.set_sensitive(!v.joining && !self.closing.get());
        if let Some(page) = self.page.borrow().as_ref() {
            if let Content::Digits(entries) = &page.content {
                for entry in entries {
                    entry.set_sensitive(!locked);
                }
            } else {
                page.extra.set_sensitive(!locked);
            }
        }
        for (button, primary) in [(&self.main, true), (&self.second, false)] {
            let action = self.action(primary);
            button.set_visible(action.is_some());
            if let Some((words, _)) = action {
                button.set_label(words);
            }
            let incomplete = v.step == Join
                && self
                    .page
                    .borrow()
                    .as_ref()
                    .is_none_or(|p| p.digits().len() != 6);
            let unavailable = match v.step {
                TvFound => self
                    .page
                    .borrow()
                    .as_ref()
                    .is_none_or(|p| match &p.content {
                        Content::Found(choices) => choices.ask().is_none(),
                        _ => true,
                    }),
                MonitorAllow => {
                    self.permission_busy.get() || self.permission_ready.get() || self.acting.get()
                }
                MonitorPick => self
                    .page
                    .borrow()
                    .as_ref()
                    .is_none_or(|p| match &p.content {
                        Content::Ports(ports) => ports.selected.get().is_none(),
                        _ => true,
                    }),
                _ => false,
            };
            button.set_sensitive(
                !(locked || incomplete || primary && (v.monitor_busy || unavailable)),
            );
        }
        if let Some(Page {
            content: Content::Check { login, .. },
            ..
        }) = self.page.borrow().as_ref()
        {
            login.set_sensitive(!self.login_busy.get() && self.login_on.get().is_some());
        }
    }

    fn action(&self, primary: bool) -> Option<(&'static str, Ask)> {
        use Step::*;
        let v = self.view.borrow();
        let page = self.page.borrow();
        let page = page.as_ref()?;
        let t = |en, zh| self.w.t(en, zh);
        Some(match (v.step, primary) {
            (TvFound, true) => {
                let Content::Found(choices) = &page.content else {
                    return None;
                };
                (t("Continue", "继续"), choices.ask().unwrap_or(Ask::Look))
            }
            (MonitorAllow, true) => (t("Allow", "允许"), Ask::MonitorAllowed),
            (MonitorSilent, true) => (t("Try Again", "再试一次"), Ask::RetryMonitor),
            (MonitorPick, true) => {
                let Content::Ports(ports) = &page.content else {
                    return None;
                };
                (
                    t("Use This One", "就用这个"),
                    ports.selected.get().map_or(Ask::Look, Ask::UseMonitorInput),
                )
            }
            (TvNone, true) => {
                let Content::Address(address) = &page.content else {
                    return None;
                };
                let address = address.text().trim().to_owned();
                if address.is_empty() {
                    (t("Search Again", "再找一次"), Ask::FindTv)
                } else {
                    (t("Connect", "连接"), Ask::UseAddress(address))
                }
            }
            (Hdmi | MonitorInput, false) => {
                (t("No, let me choose", "不是，我来选"), Ask::PickInput)
            }
            (Hdmi | MonitorInput, true) => (t("Yes", "对"), Ask::ConfirmInput),
            (HdmiPick, true) => (
                t("Switch and See", "切过去试试"),
                Ask::TryInput(match &page.content {
                    Content::Ports(ports) => ports.selected.get().unwrap_or(1),
                    _ => 1,
                }),
            ),
            (HdmiTry, true) => (t("I See It", "看到了"), Ask::SawIt),
            (Learned, false) | (LearnNone, true) => (t("Press Again", "重新按一遍"), Ask::Learn),
            (Learned, true) => (t("Continue", "继续"), Ask::ShowDigits),
            (LearnTrace, true) => (t("Use It Anyway", "照样使用"), Ask::AcceptReplug),
            (Code, _) if primary == digits_over(&v) => {
                (t("New Digits", "换一组数字"), Ask::NewDigits)
            }
            (Join, true) => (t("Join", "加入"), Ask::Join(Digits(page.digits()))),
            (Check, true) => (t("Done", "完成"), Ask::Close),
            _ => return None,
        })
    }

    pub(crate) fn fixture_clear_choices(self: &Rc<Self>) {
        if let Some(Page {
            content: Content::Found(choices),
            ..
        }) = self.page.borrow().as_ref()
        {
            choices.clear();
        }
        self.render(false);
    }

    pub(crate) fn fixture_input(&self, address: &str, digits: &str) {
        if let Some(page) = self.page.borrow().as_ref() {
            match &page.content {
                Content::Address(entry) => entry.set_text(address),
                Content::Digits(entries) => {
                    for (entry, digit) in entries.iter().zip(digits.chars()) {
                        entry.set_text(&digit.to_string());
                    }
                }
                _ => {}
            }
        }
        self.controls();
    }
}

fn fit_height(window: &gtk::Window, monitor: &gdk::Monitor) {
    window.set_default_size(520, (monitor.geometry().height() - 32).clamp(330, 680));
}

fn drag_empty(window: &gtk::Window, surface: &gtk::Box) {
    let click = gtk::GestureClick::builder().button(1).build();
    let weak = window.downgrade();
    click.connect_pressed(move |click, _, x, y| {
        let Some(window) = weak.upgrade() else {
            return;
        };
        let Some(widget) = click.widget() else {
            return;
        };
        let mut picked = widget.pick(x, y, gtk::PickFlags::DEFAULT);
        while let Some(target) = picked {
            if target.is::<gtk::Button>()
                || target.is::<gtk::Entry>()
                || target.is::<gtk::Switch>()
                || target.is::<gtk::Range>()
            {
                return;
            }
            picked = target.parent();
        }
        let Some(device) = click.current_event_device() else {
            return;
        };
        let Some(pos) = widget.compute_point(&window, &graphene::Point::new(x as f32, y as f32))
        else {
            return;
        };
        if let Some(toplevel) = window.surface().and_downcast::<gdk::Toplevel>() {
            toplevel.begin_move(
                &device,
                1,
                pos.x().into(),
                pos.y().into(),
                click.current_event_time(),
            );
        }
    });
    surface.add_controller(click);
}

struct Page {
    step: Step,
    title: gtk::Label,
    body: gtk::Label,
    extra: gtk::Box,
    trouble: gtk::Label,
    first: Option<gtk::Widget>,
    busy: gtk::Box,
    content: Content,
}

enum Content {
    Plain,
    Found(Choices),
    Address(gtk::Entry),
    Ports(Ports),
    Countdown(gtk::Label),
    Taps([gtk::Label; 4]),
    Code {
        digits: gtk::Label,
        /// What holds only while the digits do.
        valid: [gtk::Widget; 2],
    },
    Digits([gtk::Entry; 6]),
    Check {
        rows: Box<[CheckRow; 4]>,
        screens: gtk::Box,
        screen_rows: RefCell<Vec<CheckRow>>,
        login: gtk::Switch,
        track: gtk::Overlay,
    },
}

struct CheckRow {
    line: gtk::Box,
    mark: gtk::DrawingArea,
    shown: Cell<Option<Mark>>,
    value: gtk::Label,
    title: gtk::Label,
    action: gtk::Button,
}

impl CheckRow {
    fn new(wizard: &Rc<Wizard>, caption: &str, item: Option<Item>) -> Self {
        let w = wizard.w;
        let line = row(12);
        line.set_height_request(42);
        let mark = check_mark(20, w);
        line.append(&mark);
        let title = label(caption, "value-name");
        ellipsize(&title);
        line.append(&title);
        let value = label("", "dim");
        value.add_css_class("value");
        ellipsize(&value);
        value.set_xalign(1.);
        value.set_hexpand(true);
        line.append(&value);
        let action = button(w.t("Set Up Now", "现在设置"), "set-up");
        action.set_visible(false);
        if let Some(item) = item {
            connect_ask(wizard, &action, Ask::Open(Some(item)));
            action.update_property(&[gtk::accessible::Property::Description(caption)]);
            line.append(&action);
        }
        Self {
            line,
            mark,
            shown: Cell::new(None),
            title,
            value,
            action,
        }
    }

    fn show(&self, w: Words, mark: Mark, value: &str, setup: bool) {
        if self.shown.replace(Some(mark)) != Some(mark) {
            set_mark(&self.mark, w, mark);
        }
        set_label(&self.value, value);
        self.action.set_visible(setup);
    }
}

impl Page {
    fn new(wizard: &Rc<Wizard>, step: Step) -> Self {
        use Step::*;
        let w = wizard.w;
        let title = label("", "heading");
        title.set_accessible_role(gtk::AccessibleRole::Heading);
        let body = label("", "body");
        let extra = column(8);
        let trouble = label("", "wizard-trouble");
        trouble.set_margin_top(8);
        trouble.set_accessible_role(gtk::AccessibleRole::Alert);
        let mut first = None;
        let busy = pulse(w.t("Asking the monitor", "正在问显示器"), 8, true);
        let content = match step {
            Welcome => {
                let cards = column(10);
                cards.set_margin_top(12);
                for (head, sub, ask, main) in [
                    (
                        w.t("Start here", "从这台开始"),
                        w.t("Neither computer is set up yet", "两台都还没设置过"),
                        Ask::FindTv,
                        true,
                    ),
                    (
                        w.t("Join the other computer", "加入另一台"),
                        w.t(
                            "It is set up and shows 6 digits",
                            "另一台已经设置好，正显示 6 位数字",
                        ),
                        Ask::GoJoin,
                        false,
                    ),
                ] {
                    let card = ask_button(wizard, "", "card", ask);
                    let words = column(2);
                    words.append(&label(head, "card-title"));
                    let sub = label(sub, "small");
                    css(&sub, "dim", !main);
                    words.append(&sub);
                    name(&card, head);
                    card.update_property(&[gtk::accessible::Property::Description(
                        sub.text().as_str(),
                    )]);
                    card.set_child(Some(&words));
                    css(&card, "main", main);
                    cards.append(&card);
                    if main {
                        first = Some(card.upcast());
                    }
                }
                extra.append(&cards);
                Content::Plain
            }
            TvFound => {
                let choices = Choices::new();
                extra.append(&choices.group);
                let other = ask_button(
                    wizard,
                    w.t("My screen isn't here", "没有我的屏幕"),
                    "quiet",
                    Ask::NotThisTv,
                );
                other.set_halign(gtk::Align::Start);
                other.set_margin_start(8);
                extra.append(&other);
                Content::Found(choices)
            }
            MonitorAllow => {
                extra.append(&label(
                    w.t(
                        "Uninstalling HubClip takes this permission away again.",
                        "卸载 HubClip 时，这项权限会一起撤掉。",
                    ),
                    "body",
                ));
                Content::Plain
            }
            TvAllow => {
                extra.append(&pulse(w.t("Waiting for the TV", "等电视回答"), 12, false));
                Content::Plain
            }
            TvNone => {
                extra.append(&list(w, step));
                let group = column(6);
                group.set_margin_top(10);
                let help = w.t(
                    "Or type the TV's address; its network settings show it",
                    "或者填写电视的地址，在电视的网络设置里能看到",
                );
                let hint = label(help, "address-help");
                hint.add_css_class("dim");
                group.append(&hint);
                let entry = gtk::Entry::new();
                entry.add_css_class("address");
                entry.set_placeholder_text(Some(w.t("For example 192.0.2.10", "例如 192.0.2.10")));
                name(&entry, help);
                let me = Rc::downgrade(wizard);
                entry.connect_changed(move |_| {
                    if let Some(me) = me.upgrade() {
                        me.controls();
                    }
                });
                group.append(&entry);
                extra.append(&group);
                first = Some(entry.clone().upcast());
                Content::Address(entry)
            }
            HdmiPick | MonitorPick => {
                let ports = Ports::new();
                extra.append(&ports.group);
                Content::Ports(ports)
            }
            HdmiTry => {
                let group = row(10);
                group.set_margin_top(14);
                let count = label("", "count");
                count.set_valign(gtk::Align::Baseline);
                let units = label(w.t("seconds until it switches back", "秒后切回"), "normal");
                units.set_wrap(false);
                units.set_valign(gtk::Align::Baseline);
                group.append(&count);
                group.append(&units);
                extra.append(&group);
                Content::Countdown(count)
            }
            Learn => {
                let group = grid(10);
                let taps = std::array::from_fn(|_| {
                    let tap = label("", "tap");
                    tap.set_xalign(0.5);
                    group.append(&tap);
                    tap
                });
                extra.append(&group);
                let note = label(
                    w.t(
                        "HubClip only watches which USB devices change. It sends the hub nothing.",
                        "HubClip 只看 USB 设备的变化，不向 Hub 发送任何指令。",
                    ),
                    "small",
                );
                note.add_css_class("dim");
                note.set_margin_top(8);
                extra.append(&note);
                Content::Taps(taps)
            }
            LearnNone | MonitorSilent => {
                extra.append(&list(w, step));
                Content::Plain
            }
            Code => {
                let group = row(12);
                // Keeps the place of the digits when the offer expires.
                group.set_height_request(60);
                let code = label("", "code");
                code.set_wrap(false);
                code.set_valign(gtk::Align::Baseline);
                group.append(&code);
                let expiry = label(
                    w.t("Good for 10 minutes, once", "10 分钟内有效，只能用一次"),
                    "small",
                );
                expiry.add_css_class("dim");
                expiry.set_xalign(1.);
                expiry.set_hexpand(true);
                expiry.set_valign(gtk::Align::Baseline);
                group.append(&expiry);
                extra.append(&group);
                let list = list(w, step);
                list.set_margin_top(4);
                extra.append(&list);
                let waiting = pulse(
                    w.t("Waiting for the other computer", "等另一台加入"),
                    6,
                    true,
                );
                extra.append(&waiting);
                Content::Code {
                    digits: code,
                    valid: [expiry.upcast(), waiting.upcast()],
                }
            }
            Join => {
                let group = grid(8);
                group.set_accessible_role(gtk::AccessibleRole::Group);
                name(&group, w.t("6 digits", "6 位数字"));
                let entries = digit_boxes(wizard, &group);
                first = Some(entries[0].clone().upcast());
                extra.append(&group);
                Content::Digits(entries)
            }
            Check => {
                let group = column(0);
                group.set_margin_top(6);
                let (login, track) = switch_track();
                let login_name = w.t("Open at login", "登录时打开");
                name(&login, login_name);
                let me = Rc::downgrade(wizard);
                login.connect_state_set(move |switch, on| {
                    if let Some(me) = me.upgrade()
                        && Some(on) != me.login_on.get()
                    {
                        switch.set_active(me.login_on.get().unwrap_or(false));
                        me.login_job(Some(on));
                        return glib::Propagation::Stop;
                    }
                    glib::Propagation::Proceed
                });
                let screens = column(0);
                group.append(&screens);
                let rows = Box::new([
                    CheckRow::new(wizard, w.t("Hub button", "Hub 按钮"), Some(Item::Hub)),
                    CheckRow::new(
                        wizard,
                        w.t("Other computer", "另一台电脑"),
                        Some(Item::Peer),
                    ),
                    CheckRow::new(wizard, w.t("Paste for you", "替你粘贴"), None),
                    CheckRow::new(wizard, login_name, None),
                ]);
                rows[3].line.append(&track);
                for row in rows.iter() {
                    group.append(&row.line);
                }
                extra.append(&group);
                Content::Check {
                    rows,
                    screens,
                    screen_rows: RefCell::new(Vec::new()),
                    login,
                    track,
                }
            }
            _ => Content::Plain,
        };
        for widget in [
            title.upcast_ref::<gtk::Widget>(),
            body.upcast_ref(),
            extra.upcast_ref(),
            busy.upcast_ref(),
            trouble.upcast_ref(),
        ] {
            wizard.text.append(widget);
        }
        Self {
            step,
            title,
            body,
            extra,
            trouble,
            first,
            busy,
            content,
        }
    }

    fn digits(&self) -> String {
        let Content::Digits(entries) = &self.content else {
            return String::new();
        };
        entries
            .iter()
            .filter_map(|entry| entry.text().chars().next())
            .collect()
    }

    fn update(&self, wizard: &Rc<Wizard>, v: &View) -> String {
        let w = wizard.w;
        let mut announce = Vec::new();
        let title = w.title(v);
        if set_label(&self.title, &title) {
            announce.push(title);
        }
        let body = w.body(v);
        if set_label(&self.body, &body) && !body.is_empty() {
            announce.push(body.clone());
        }
        self.body.set_visible(!body.is_empty());
        self.extra
            .set_visible(self.extra.first_child().is_some() && !digits_over(v));
        match &self.content {
            Content::Found(choices) => choices.update(wizard, v),
            Content::Ports(ports) => ports.update(wizard, v),
            Content::Countdown(label) => {
                set_label(label, &v.seconds_left.to_string());
            }
            Content::Taps(taps) => {
                for (i, tap) in taps.iter().enumerate() {
                    let n = i + 1;
                    let done = n <= usize::from(v.presses);
                    let text = if done {
                        if n % 2 == 1 {
                            w.t("Gone", "去了").into()
                        } else {
                            w.t("Back", "回来了").into()
                        }
                    } else {
                        n.to_string()
                    };
                    set_label(tap, &text);
                    css(tap, "selected", done);
                    css(tap, "ring", !v.settling && n == usize::from(v.presses) + 1);
                }
            }
            Content::Code {
                digits: label,
                valid,
            } => {
                for widget in valid {
                    widget.set_visible(v.digits.is_some());
                }
                let digits = v.digits.as_ref().map(|d| d.0.as_str()).unwrap_or("");
                let text = match (digits.get(..3), digits.get(3..)) {
                    (Some(a), Some(b)) if digits.len() == 6 => format!("{a} {b}"),
                    _ => String::new(),
                };
                set_label(label, &text);
            }
            Content::Digits(_) => {
                let status = w.t("Joining", "正在加入");
                if v.joining
                    && self
                        .extra
                        .last_child()
                        .is_some_and(|child| !child.has_css_class("pulse-line"))
                {
                    self.extra.append(&pulse(status, 8, true));
                    announce.push(status.into());
                } else if !v.joining
                    && let Some(child) = self
                        .extra
                        .last_child()
                        .filter(|child| child.has_css_class("pulse-line"))
                {
                    self.extra.remove(&child);
                }
            }
            Content::Check {
                rows,
                screens,
                screen_rows,
                login,
                track,
            } => {
                let skipped = w.t("Skipped", "已跳过");
                let legacy_tv = v.tv.as_deref().filter(|_| v.done.tv);
                let mut screen_rows = screen_rows.borrow_mut();
                let count = v.screens.len().max(1);
                while screen_rows.len() > count {
                    if let Some(row) = screen_rows.pop() {
                        screens.remove(&row.line);
                    }
                }
                while screen_rows.len() < count {
                    let row = CheckRow::new(wizard, w.t("Screens", "屏幕"), Some(Item::Screens));
                    screens.append(&row.line);
                    screen_rows.push(row);
                }
                if v.screens.is_empty() {
                    let row = &screen_rows[0];
                    set_label(&row.title, legacy_tv.unwrap_or(w.t("Screens", "屏幕")));
                    if legacy_tv.is_some() && v.done.input {
                        row.show(w, Mark::Ready, &hdmi(v), false);
                    } else {
                        row.show(w, Mark::Missing, skipped, true);
                    }
                } else {
                    for (row, screen) in screen_rows.iter().zip(&v.screens) {
                        set_label(&row.title, &screen.name);
                        row.show(
                            w,
                            if screen.enabled {
                                Mark::Ready
                            } else {
                                Mark::Off
                            },
                            &w.screen_input(screen),
                            false,
                        );
                    }
                }
                let hub = if v.replug {
                    w.t("Works; a replug may switch too", "可以用，插线时也可能切")
                } else {
                    w.t("Known", "已认识")
                };
                let peer = v.peer.as_deref().map(|name| {
                    w.t("{name}, shares the clipboard", "{name}，共用剪贴板")
                        .replace("{name}", name)
                });
                for (row, done, value) in [
                    (&rows[0], v.done.hub, hub),
                    (&rows[1], v.done.peer, peer.as_deref().unwrap_or("")),
                ] {
                    row.show(
                        w,
                        if done { Mark::Ready } else { Mark::Missing },
                        if done { value } else { skipped },
                        !done,
                    );
                }
                rows[2].show(
                    w,
                    Mark::Later,
                    w.t("The system asks at the first paste", "第一次粘贴时系统会问"),
                    false,
                );
                let login_on = wizard.login_on.get().unwrap_or(false);
                css(track, "on", login_on);
                rows[3].show(w, if login_on { Mark::Ready } else { Mark::Off }, "", false);
                rows[3].line.set_visible(!wizard.login_absent.get());
                if login.is_active() != login_on {
                    login.set_active(login_on);
                }
            }
            _ => {}
        }
        if self.busy.get_visible() != v.monitor_busy && v.monitor_busy {
            announce.push(w.t("Asking the monitor", "正在问显示器").into());
        }
        self.busy.set_visible(v.monitor_busy);
        let trouble = if wizard.gone.get() {
            w.t(
                "HubClip isn't answering. Trying again.",
                "HubClip 没有回应，正在重试。",
            )
            .into()
        } else if v.step == Step::MonitorAllow
            && (wizard.permission_error.get() == Some(true)
                || v.trouble == Some(Trouble::NotAllowed)
                    && wizard.permission_error.get().is_none())
        {
            w.t(
                "That isn't allowed yet. You can try again.",
                "还没有得到允许，可以再试一次。",
            )
            .into()
        } else if let Some(trouble) = v.trouble.filter(|t| {
            !digits_over(v) && !(v.step == Step::MonitorAllow && *t == Trouble::NotAllowed)
        }) {
            w.trouble(trouble)
        } else if v.step == Step::Check && wizard.login_error.get() {
            w.trouble(Trouble::CouldNotSave)
        } else {
            String::new()
        };
        if set_label(&self.trouble, &trouble) && !trouble.is_empty() {
            announce.push(trouble.clone());
        }
        self.trouble.set_visible(!trouble.is_empty());
        announce.join(" ")
    }
}

fn digit_boxes(wizard: &Rc<Wizard>, group: &gtk::Box) -> [gtk::Entry; 6] {
    let entries: [gtk::Entry; 6] = std::array::from_fn(|i| {
        let entry = gtk::Entry::builder()
            .width_chars(1)
            .max_width_chars(1)
            .input_purpose(gtk::InputPurpose::Digits)
            .hexpand(true)
            .build();
        gtk::prelude::EditableExt::set_alignment(&entry, 0.5);
        entry.add_css_class("digit");
        name(
            &entry,
            &wizard
                .w
                .t("Digit {n}", "第 {n} 位")
                .replace("{n}", &(i + 1).to_string()),
        );
        group.append(&entry);
        entry
    });
    let updating = Rc::new(Cell::new(false));
    for (i, entry) in entries.iter().enumerate() {
        let others = entries.each_ref().map(ObjectExt::downgrade);
        let updating = updating.clone();
        entry.connect_insert_text(move |entry, text, _| {
            if updating.get() {
                return;
            }
            entry.stop_signal_emission_by_name("insert-text");
            let digits = text
                .trim()
                .chars()
                .filter(|c| !c.is_ascii_whitespace())
                .collect::<Vec<_>>();
            if !digits.iter().all(char::is_ascii_digit) || !matches!(digits.len(), 1 | 6) {
                return;
            }
            updating.set(true);
            let start = if digits.len() == 6 { 0 } else { i };
            let end = start + digits.len();
            for (target, digit) in others[start..end].iter().zip(digits) {
                if let Some(target) = target.upgrade() {
                    target.set_text(&digit.to_string());
                }
            }
            updating.set(false);
            if let Some(next) = others[end.min(5)].upgrade() {
                next.grab_focus();
                next.set_position(-1);
            }
        });
        let others = entries.each_ref().map(ObjectExt::downgrade);
        let keys = gtk::EventControllerKey::new();
        keys.set_propagation_phase(gtk::PropagationPhase::Capture);
        keys.connect_key_pressed(move |_, key, _, _| {
            let next = match key {
                gdk::Key::BackSpace => {
                    if let Some(entry) = others[i].upgrade() {
                        let erase = if entry.text().is_empty() {
                            i.saturating_sub(1)
                        } else {
                            i
                        };
                        if let Some(target) = others[erase].upgrade() {
                            target.set_text("");
                        }
                    }
                    i.saturating_sub(1)
                }
                gdk::Key::Left => i.saturating_sub(1),
                gdk::Key::Right => (i + 1).min(5),
                _ => return glib::Propagation::Proceed,
            };
            if let Some(target) = others[next].upgrade() {
                target.grab_focus();
                target.set_position(-1);
            }
            glib::Propagation::Stop
        });
        entry.add_controller(keys);
        let me = Rc::downgrade(wizard);
        let others = entries.each_ref().map(ObjectExt::downgrade);
        entry.connect_changed(move |_| {
            let mut ring = true;
            for entry in others.iter().filter_map(glib::WeakRef::upgrade) {
                let next = ring && entry.text().is_empty();
                css(&entry, "ring", next);
                ring &= !next;
            }
            if let Some(me) = me.upgrade() {
                me.controls();
            }
        });
    }
    entries[0].add_css_class("ring");
    entries
}

fn column(gap: i32) -> gtk::Box {
    gtk::Box::new(gtk::Orientation::Vertical, gap)
}
fn row(gap: i32) -> gtk::Box {
    gtk::Box::new(gtk::Orientation::Horizontal, gap)
}
fn grid(gap: i32) -> gtk::Box {
    let group = row(gap);
    group.set_homogeneous(true);
    group.set_margin_top(14);
    group
}

fn label(text: &str, class: &str) -> gtk::Label {
    gtk::Label::builder()
        .label(text)
        .wrap(true)
        .wrap_mode(pango::WrapMode::WordChar)
        .xalign(0.)
        .css_classes([class])
        .build()
}

fn set_label(widget: &gtk::Label, text: &str) -> bool {
    if widget.text() == text {
        return false;
    }
    widget.set_text(text);
    true
}

fn ellipsize(label: &gtk::Label) {
    label.set_wrap(false);
    label.set_ellipsize(pango::EllipsizeMode::End);
    label.set_single_line_mode(true);
}

fn button(text: &str, class: &str) -> gtk::Button {
    let button = gtk::Button::with_label(text);
    button.add_css_class(class);
    button.set_valign(gtk::Align::Center);
    button
}

fn ask_button(wizard: &Rc<Wizard>, text: &str, class: &str, ask: Ask) -> gtk::Button {
    let button = button(text, class);
    connect_ask(wizard, &button, ask);
    button
}

fn connect_ask(wizard: &Rc<Wizard>, button: &gtk::Button, ask: Ask) {
    let me = Rc::downgrade(wizard);
    button.connect_clicked(move |_| {
        if let Some(me) = me.upgrade() {
            me.send(ask.clone());
        }
    });
}

pub(crate) fn switch_track() -> (gtk::Switch, gtk::Overlay) {
    let login = gtk::Switch::new();
    login.add_css_class("login");
    let track = gtk::Overlay::new();
    track.add_css_class("login-track");
    track.add_css_class("login-drawing");
    track.set_valign(gtk::Align::Center);
    track.set_child(Some(&login));
    let knob = row(0);
    knob.add_css_class("login-knob");
    knob.set_can_target(false);
    knob.set_size_request(20, 20);
    knob.set_halign(gtk::Align::Start);
    knob.set_valign(gtk::Align::Center);
    knob.set_margin_start(4);
    track.add_overlay(&knob);
    (login, track)
}

fn list(w: Words, step: Step) -> gtk::Box {
    let group = column(0);
    group.set_accessible_role(gtk::AccessibleRole::List);
    for (i, text) in w.list(step).into_iter().enumerate() {
        let numbered = step == Step::Code;
        let line = row(4);
        line.set_accessible_role(gtk::AccessibleRole::ListItem);
        if numbered {
            let marker = label(&format!("{}.", i + 1), "list");
            marker.set_xalign(1.);
            marker.set_width_request(18);
            marker.set_valign(gtk::Align::Start);
            line.append(&marker);
        } else {
            // Drawn, because the dot of a Chinese font is far smaller.
            let marker = row(0);
            marker.add_css_class("bullet");
            marker.set_valign(gtk::Align::Start);
            marker.set_margin_top(11);
            marker.set_margin_start(5);
            marker.set_margin_end(5);
            line.append(&marker);
        }
        let text = label(text, "list");
        text.set_hexpand(true);
        line.append(&text);
        css(&line, "dim", !numbered);
        group.append(&line);
    }
    group
}

fn pulse(text: &str, top: i32, dim: bool) -> gtk::Box {
    let line = row(10);
    line.add_css_class("pulse-line");
    line.set_margin_top(top);
    let dot = row(0);
    dot.set_size_request(10, 10);
    dot.set_valign(gtk::Align::Center);
    dot.add_css_class("pulse");
    line.append(&dot);
    let text = label(text, "normal");
    css(&text, "dim", dim);
    line.append(&text);
    line
}

fn name(widget: &impl IsA<gtk::Accessible>, text: &str) {
    widget.update_property(&[gtk::accessible::Property::Label(text)]);
}

fn css(widget: &impl IsA<gtk::Widget>, class: &str, on: bool) {
    if on {
        widget.add_css_class(class);
    } else {
        widget.remove_css_class(class);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Mutex, mpsc};

    struct NoLogin;

    impl Login for NoLogin {
        fn get(&self) -> Later<Option<bool>> {
            Box::pin(async { Some(false) })
        }
        fn set(&self, _: bool) -> Later<bool> {
            panic!("Join should not change login settings")
        }
    }

    #[test]
    #[ignore = "opens a GTK window, run in an isolated Xvfb"]
    fn a_poll_keeps_pasted_digits_and_a_close_waits_for_the_pending_join() {
        crate::window_test(check_join_and_close);
    }

    fn check_join_and_close() {
        let (asks, received) = mpsc::channel();
        let (answer, replies) = mpsc::channel();
        let replies = Mutex::new(replies);
        let view = View {
            step: Step::Join,
            ..View::default()
        };
        let (window, wizard) = Wizard::new(
            Words(false),
            view.clone(),
            move |ask| {
                asks.send(ask).unwrap();
                replies
                    .lock()
                    .unwrap()
                    .recv_timeout(Duration::from_secs(3))
                    .unwrap()
            },
            Rc::new(NoLogin),
            None,
        );
        window.present();
        assert!(!wizard.main.is_sensitive());
        let entries = match &wizard.page.borrow().as_ref().unwrap().content {
            Content::Digits(entries) => entries.clone(),
            _ => panic!("Join should show digit boxes"),
        };

        wizard.request(Ask::Look);
        expect_ask(&received, Ask::Look);
        // This is the same insert-text signal as a paste from the clipboard.
        entries[3].insert_text("482 916", &mut 0);
        assert_eq!(entries[0].text(), "4");
        assert_eq!(entries[5].text(), "6");
        assert!(wizard.main.is_sensitive());
        let focus = gtk::prelude::GtkWindowExt::focus(&window);
        answer
            .send(Ok(View {
                trouble: Some(Trouble::WrongDigits { tries_left: 2 }),
                ..view.clone()
            }))
            .unwrap();
        spin_until(|| !wizard.in_flight.get());
        assert_eq!(gtk::prelude::GtkWindowExt::focus(&window), focus);
        assert_eq!(entries[5].text(), "6");

        // The second click does nothing, and the focus stays.
        wizard.main.grab_focus();
        wizard.main.emit_clicked();
        wizard.main.emit_clicked();
        assert!(wizard.main.has_focus());
        expect_ask(&received, Ask::Join(Digits("482916".into())));
        window.close();
        assert!(!window.is_visible());
        assert!(received.try_recv().is_err());
        answer.send(Ok(view.clone())).unwrap();
        expect_ask(&received, Ask::Close);
        answer.send(Ok(view)).unwrap();
        spin_until(|| !wizard.in_flight.get());
    }

    #[test]
    #[ignore = "opens a GTK window, run in an isolated Xvfb"]
    fn completed_permission_waits_for_the_poll_and_checks_the_page() {
        crate::window_test(|| {
            for still_waiting in [true, false] {
                let (asks, received) = mpsc::channel();
                let (answer, replies) = mpsc::channel();
                let replies = Mutex::new(replies);
                let view = View {
                    step: Step::MonitorAllow,
                    monitor: Some("Example Screen".into()),
                    ..View::default()
                };
                let (window, wizard) = Wizard::new(
                    Words(false),
                    view.clone(),
                    move |ask| {
                        asks.send(ask).unwrap();
                        replies
                            .lock()
                            .unwrap()
                            .recv_timeout(Duration::from_secs(3))
                            .unwrap()
                    },
                    Rc::new(NoLogin),
                    None,
                );
                wizard.request(Ask::Look);
                expect_ask(&received, Ask::Look);
                // Model a successful password dialog, with no subprocess.
                wizard.permission_ready.set(true);
                assert!(!wizard.send_permission());
                assert!(received.try_recv().is_err());
                let next = View {
                    step: if still_waiting {
                        Step::MonitorAllow
                    } else {
                        Step::MonitorSilent
                    },
                    ..view
                };
                answer.send(Ok(next)).unwrap();
                if still_waiting {
                    expect_ask(&received, Ask::MonitorAllowed);
                    answer
                        .send(Ok(View {
                            step: Step::MonitorInput,
                            ..View::default()
                        }))
                        .unwrap();
                }
                spin_until(|| !wizard.in_flight.get());
                assert!(!wizard.permission_ready.get());
                assert!(received.try_recv().is_err());
                wizard.cancel_timer();
                window.destroy();
            }
        });
    }

    #[test]
    #[ignore = "opens a GTK window, run in an isolated Xvfb"]
    fn the_focus_starts_on_what_enter_should_press() {
        crate::window_test(|| {
            for step in [Step::Welcome, Step::TvFound, Step::Check] {
                let (window, wizard) = Wizard::new(
                    Words(false),
                    View {
                        step,
                        tvs: vec!["Example TV".into()],
                        ..View::default()
                    },
                    |_| panic!("Opening the window should not call the service"),
                    Rc::new(NoLogin),
                    Some(false),
                );
                let expected = match wizard.page.borrow().as_ref().unwrap().first.clone() {
                    Some(first) => first,
                    None => wizard.main.clone().upcast(),
                };
                assert_eq!(gtk::prelude::GtkWindowExt::focus(&window), Some(expected));
                window.destroy();
            }
        });
    }

    #[test]
    #[ignore = "opens a GTK window, run in an isolated Xvfb"]
    fn the_area_that_is_repainted_is_larger_than_the_letters() {
        crate::window_test(|| {
            let (window, wizard) = Wizard::new(
                Words(false),
                View::example(Step::Learn, false, "Den TV", "Mac"),
                |_| panic!("Drawing should not call the service"),
                Rc::new(NoLogin),
                None,
            );
            window.present();
            while wizard.skip.width() == 0 {
                glib::MainContext::default().iteration(true);
            }
            let page = wizard.page.borrow();
            let page = page.as_ref().unwrap();
            let skip = wizard.skip.child().and_downcast::<gtk::Label>().unwrap();
            for text in [&skip, &page.title, &page.body] {
                let shot = gtk::Snapshot::new();
                let (width, height) = (text.width().into(), text.height().into());
                gtk::WidgetPaintable::new(Some(text)).snapshot(&shot, width, height);
                // GTK draws each shadow as text of its own, and the letters last.
                let node = shot.to_node().unwrap();
                let all = match node.downcast::<gtk::gsk::ClipNode>() {
                    Ok(clip) => clip.child(),
                    Err(node) => node,
                };
                let all = all.downcast::<gtk::gsk::ContainerNode>();
                let all = all.expect("no room around the letters");
                let letters = all.child(all.n_children() - 1).bounds();
                let area = all.bounds();
                let (right, bottom) = (area.x() + area.width(), area.y() + area.height());
                assert!(
                    area.x() <= letters.x() - 1.
                        && area.y() <= letters.y() - 1.
                        && right >= letters.x() + letters.width() + 1.
                        && bottom >= letters.y() + letters.height() + 1.,
                    "{area:?} is too small for {letters:?}"
                );
            }
            window.destroy();
        });
    }

    #[test]
    #[ignore = "opens a GTK window, run in an isolated Xvfb"]
    fn digits_that_end_leave_only_the_way_to_new_ones() {
        crate::window_test(|| {
            let view = View {
                step: Step::Code,
                digits: Some(Digits("482916".into())),
                ..View::default()
            };
            let (window, wizard) = Wizard::new(
                Words(false),
                view.clone(),
                |_| panic!("Drawing should not call the service"),
                Rc::new(NoLogin),
                None,
            );
            let shown = |main: bool| {
                let page = wizard.page.borrow();
                let page = page.as_ref().unwrap();
                assert_eq!(wizard.main.get_visible(), main);
                assert_eq!(wizard.second.get_visible(), !main);
                assert_eq!(page.extra.get_visible(), !main);
                assert!(!page.trouble.get_visible());
                let button = if main { &wizard.main } else { &wizard.second };
                assert_eq!(
                    gtk::prelude::GtkWindowExt::focus(&window).as_ref(),
                    Some(button.upcast_ref())
                );
            };
            shown(false);
            wizard.view.replace(View {
                digits: None,
                trouble: Some(Trouble::DigitsOver),
                ..view.clone()
            });
            wizard.render(false);
            shown(true);
            wizard.view.replace(view);
            wizard.render(false);
            shown(false);
            window.destroy();
        });
    }

    #[test]
    #[ignore = "opens a GTK window, run in an isolated Xvfb"]
    fn the_picture_and_the_text_ask_for_the_same_face() {
        crate::window_test(|| {
            let (window, wizard) = Wizard::new(
                Words(true),
                View::default(),
                |_| panic!("Opening the window should not call the service"),
                Rc::new(NoLogin),
                None,
            );
            window.present();
            let face = |widget: &gtk::Widget| {
                let font = widget.pango_context().font_description().unwrap();
                font.family().unwrap().to_string()
            };
            let page = wizard.page.borrow();
            let title = &page.as_ref().unwrap().title;
            assert!(face(title.upcast_ref()).contains("Noto Sans CJK SC"));
            assert_eq!(face(title.upcast_ref()), face(wizard.picture.upcast_ref()));
            drop(page);
            window.destroy();
        });
    }

    #[test]
    #[ignore = "opens a GTK window, run in an isolated Xvfb"]
    fn a_long_check_list_scrolls_above_the_footer() {
        crate::window_test(|| {
            let (window, wizard) = Wizard::new(
                Words(false),
                View {
                    step: Step::Check,
                    screens: (1..=3)
                        .map(|input| hubclip_core::local::ScreenInfo {
                            screen: hubclip_core::local::ScreenId::Monitor(
                                hubclip_core::monitor::Identity {
                                    maker: "XYZ".into(),
                                    model: u16::from(input),
                                    serial: 0,
                                    serial_text: None,
                                    name: None,
                                },
                            ),
                            name: format!("Example Screen {input}"),
                            input,
                            enabled: true,
                        })
                        .collect(),
                    ..View::default()
                },
                |_| panic!("Checking layout should not call the service"),
                Rc::new(NoLogin),
                Some(false),
            );
            window.present();
            let adjustment = wizard.scroll.vadjustment();
            spin_until(|| adjustment.page_size() > 0. && wizard.main.height() > 0);
            assert!(adjustment.upper() > adjustment.page_size());
            let before = wizard.main.compute_bounds(&window).unwrap();
            adjustment.set_value(adjustment.upper() - adjustment.page_size());
            assert!(adjustment.value() > 0.);
            assert_eq!(wizard.main.compute_bounds(&window).unwrap(), before);
            assert!(before.y() + before.height() <= window.height() as f32);
            window.destroy();
        });
    }

    fn expect_ask(received: &mpsc::Receiver<Ask>, expected: Ask) {
        spin_until(|| {
            if let Ok(ask) = received.try_recv() {
                assert_eq!(ask, expected);
                true
            } else {
                false
            }
        });
    }

    fn spin_until(done: impl Fn() -> bool) {
        let context = glib::MainContext::default();
        let deadline = Instant::now() + Duration::from_secs(3);
        while !done() {
            assert!(Instant::now() < deadline, "GTK did not finish the request");
            context.iteration(false);
            std::thread::sleep(Duration::from_millis(1));
        }
    }
}
