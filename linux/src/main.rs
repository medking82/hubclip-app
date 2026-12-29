//! HubClip's clipboard window for GNOME. The service holds the history; this
//! only shows it, so it can close or fail without stopping anything.
mod fit;
mod icons;
mod paste;
mod service;
mod settings;
mod wizard;
mod wizard_picture;
mod wizard_show;
mod wizard_words;
mod words;

use adw::prelude::*;
use anyhow::{Context, Result};
use gtk::{gdk, gio, glib};
use hubclip_core::clipboard::{Content, Entry};
use hubclip_core::detector::Side;
use hubclip_core::local::{Language, Preferences, Request, State};
use hubclip_core::socket;
use hubclip_core::update::Status;
use icons::{Icon, Labelled};
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::rc::{Rc, Weak};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use words::{ago, t};

const ID: &str = "com.medking82.HubClip";

thread_local!(static STARTED: Instant = Instant::now());

fn main() -> glib::ExitCode {
    if std::env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new("--wizard-snapshot")) {
        let result = std::env::args_os()
            .nth(2)
            .context("Give --wizard-snapshot a folder")
            .and_then(|folder| wizard_show::snapshots(Path::new(&folder)));
        if let Err(error) = result {
            eprintln!("{error:#}");
            return glib::ExitCode::FAILURE;
        }
        return glib::ExitCode::SUCCESS;
    }
    STARTED.with(|_| ());
    let app = adw::Application::builder()
        .application_id(ID)
        .flags(gio::ApplicationFlags::HANDLES_COMMAND_LINE)
        .build();
    app.connect_startup(|_| {
        draw_whole_letters();
        let css = gtk::CssProvider::new();
        css.load_from_string(include_str!("style.css"));
        add_css(&css);
    });
    // Starting the program again reaches this one, with what it was asked.
    app.connect_command_line(|app, line| {
        match line.arguments().get(1).and_then(|a| a.to_str()) {
            Some("--open") => open(app, false),
            Some("--settings") => open(app, true),
            Some("--wizard") => {
                let app = app.clone();
                let hold = app.hold();
                glib::spawn_future_local(async move {
                    let language = ask(Request::State)
                        .await
                        .ok()
                        .map(|state| state.preferences.language);
                    words::speak(language.unwrap_or(Language::System));
                    wizard::open(&app);
                    drop(hold);
                });
            }
            Some("--quit") => app.quit(),
            _ => app.activate(),
        }
        glib::ExitCode::SUCCESS
    });
    // The shortcut comes here, and closes the window in use.
    app.connect_activate(|app| match visible(app) {
        Some(window) if window.is_active() => window.close(),
        _ => open(app, false),
    });
    app.run()
}

/// A hidden window is only finishing a paste.
fn visible(app: &adw::Application) -> Option<gtk::Window> {
    app.windows()
        .into_iter()
        .find(|w| w.is_visible() && !w.has_css_class("hc"))
}

/// Brings the window to the front, or makes one.
fn open(app: &adw::Application, settings: bool) {
    let show_settings = move |window: &gtk::Window| {
        if settings {
            let _ = WidgetExt::activate_action(window, "win.settings", None);
        }
    };
    if let Some(window) = visible(app) {
        // GNOME starts the shortcut without the token that lets a program
        // raise its window, but it does put a newly shown one in front.
        if !window.is_active() {
            window.set_visible(false);
            window.present();
        }
        return show_settings(&window);
    }
    let app = app.clone();
    let hold = app.hold();
    glib::spawn_future_local(async move {
        let state = service::state().await;
        let language = state.as_ref().map(|s| s.preferences.language);
        words::speak(language.unwrap_or(Language::System));
        if state.as_ref().is_ok_and(|s| s.needs_setup) && !settings {
            wizard::open(&app);
        } else {
            Window::open(&app, state);
        }
        if let Some(window) = visible(&app) {
            show_settings(&window);
            // Opened only for the settings, so it goes with them.
            if let Some(dialog) = window
                .downcast_ref::<adw::ApplicationWindow>()
                .and_then(|w| w.visible_dialog())
            {
                dialog.connect_closed(move |_| {
                    // Until this is over, closing means the dialog.
                    let window = window.clone();
                    glib::idle_add_local_once(move || window.close());
                });
            }
        }
        drop(hold);
    });
}

/// At 1.5 times GTK's automatic rendering leaves out the lowest line of some
/// letters, such as 豆. This is for this program only and keeps the desktop's
/// hinting.
pub(crate) fn draw_whole_letters() {
    // GTK 4.14 has neither the setting nor the automatic rendering.
    let name = "gtk-font-rendering";
    if let Some(settings) = gtk::Settings::default()
        && let Some(property) = settings.find_property(name)
        && let Some(kinds) = glib::EnumClass::with_type(property.value_type())
        && let Some(manual) = kinds.to_value_by_nick("manual")
    {
        settings.set_property_from_value(name, &manual);
    }
}

fn add_css(css: &gtk::CssProvider) {
    let display = gdk::Display::default().expect("GTK has started");
    gtk::style_context_add_provider_for_display(
        &display,
        css,
        gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
    );
}

/// Asks the service without holding up the window.
async fn ask(request: Request) -> Result<State> {
    gio::spawn_blocking(move || socket::ask(&socket::path()?, &request))
        .await
        .unwrap_or_else(|_| anyhow::bail!("HubClip failed"))
}

struct Window {
    me: Weak<Window>,
    window: adw::ApplicationWindow,
    toasts: adw::ToastOverlay,
    tv: gtk::Button,
    search: gtk::SearchEntry,
    list: gtk::ListBox,
    detail: gtk::Stack,
    picture: gtk::Picture,
    text: gtk::Label,
    title: gtk::Label,
    origin: gtk::Label,
    pin: Labelled,
    clear: gtk::Button,
    hub: gtk::DrawingArea,
    status: gtk::Label,
    tint: gtk::CssProvider,
    state: RefCell<Option<State>>,
    /// The entries in the list, in its order.
    shown: RefCell<Vec<Entry>>,
    /// Keeps the list from being drawn anew when nothing changed.
    busy: Cell<usize>,
    screen_change: Cell<u64>,
    /// Small pictures by entry, made as the list needs them.
    small: RefCell<HashMap<String, gdk::Texture>>,
    /// Those still to make, with where they go.
    wanted: RefCell<VecDeque<(String, gtk::Picture)>>,
    making: Cell<bool>,
    scroll: gtk::ScrolledWindow,
}

impl Window {
    fn open(app: &adw::Application, state: Result<State>) {
        let label = |class: &str| {
            let l = gtk::Label::builder().xalign(0.0).wrap(true).build();
            l.add_css_class(class);
            l
        };
        let pill = |text: &str| {
            let b = gtk::Button::with_label(text);
            b.add_css_class("pill");
            b
        };
        let icon = |name: &str, what: &str| {
            let b = gtk::Button::builder()
                .icon_name(name)
                .tooltip_text(what)
                .build();
            b.update_property(&[gtk::accessible::Property::Label(what)]);
            b.add_css_class("circular");
            b.add_css_class("flat");
            b
        };

        let search = gtk::SearchEntry::builder()
            .hexpand(true)
            .placeholder_text(t("Search", "搜索"))
            .build();
        let gear = icon("open-menu-symbolic", t("Settings", "设置"));
        let top = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        top.append(&search);
        top.append(&gear);
        let list = gtk::ListBox::builder()
            .selection_mode(gtk::SelectionMode::Browse)
            .build();
        list.set_activate_on_single_click(false);
        let empty = label("meta");
        empty.set_text(t("Nothing here yet.", "这里还没有内容。"));
        empty.set_xalign(0.5);
        empty.set_margin_top(48);
        list.set_placeholder(Some(&empty));
        let scroll = gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Never)
            .vexpand(true)
            .child(&list)
            .build();
        let hub = gtk::DrawingArea::builder()
            .content_width(30)
            .content_height(16)
            .valign(gtk::Align::Center)
            .css_classes(["hub"])
            .build();
        let status = label("meta");
        status.set_hexpand(true);
        let clear = Labelled::new(Icon::Trash, t("Clear", "清空"))
            .button()
            .clone();
        clear.set_valign(gtk::Align::Center);
        clear.set_tooltip_text(Some(t(
            "Clears the history and the clipboard, on the other computer too. Pinned items stay.",
            "清空历史和当前剪贴板，另一台也一起清。固定的会保留。",
        )));
        clear.add_css_class("flat");
        clear.add_css_class("clear");
        let foot = gtk::Box::new(gtk::Orientation::Horizontal, 10);
        foot.set_margin_start(12);
        foot.set_margin_bottom(2);
        foot.append(&hub);
        foot.append(&status);
        foot.append(&clear);
        let side = gtk::Box::new(gtk::Orientation::Vertical, 10);
        side.set_width_request(320);
        side.set_hexpand(false); // The search field in it would widen it.
        side.add_css_class("side");
        side.append(&top);
        side.append(&scroll);
        side.append(&foot);

        let picture = gtk::Picture::builder()
            .content_fit(gtk::ContentFit::ScaleDown)
            .halign(gtk::Align::Start)
            .valign(gtk::Align::Start)
            .build();
        picture.add_css_class("preview");
        picture.set_overflow(gtk::Overflow::Hidden);
        let text = label("body");
        text.set_wrap_mode(gtk::pango::WrapMode::WordChar);
        text.set_selectable(true);
        text.set_can_focus(false);
        text.set_valign(gtk::Align::Start);
        let text_scroll = gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Never)
            .vexpand(true)
            .child(&text)
            .build();
        let detail = gtk::Stack::builder().vexpand(true).build();
        detail.add_named(&gtk::Box::new(gtk::Orientation::Vertical, 0), Some("none"));
        detail.add_named(&picture, Some("image"));
        detail.add_named(&text_scroll, Some("text"));
        let title = label("title-4");
        let origin = label("meta");
        let tv = pill(t("Show on TV", "电视切到这台"));
        let pin = Labelled::new(Icon::Pin, "");
        pin.button().add_css_class("pill");
        let paste = pill(t("Paste", "粘贴"));
        paste.add_css_class("suggested-action");
        let actions = gtk::Box::new(gtk::Orientation::Horizontal, 10);
        let gap = gtk::Box::builder().hexpand(true).build();
        for w in [
            tv.upcast_ref::<gtk::Widget>(),
            gap.upcast_ref(),
            pin.button().upcast_ref(),
            paste.upcast_ref(),
        ] {
            actions.append(w);
        }
        let close = icon("window-close-symbolic", t("Close", "关闭"));
        close.set_halign(gtk::Align::End);
        let main = gtk::Box::new(gtk::Orientation::Vertical, 12);
        main.set_hexpand(true);
        main.add_css_class("detail");
        for w in [
            close.upcast_ref::<gtk::Widget>(),
            detail.upcast_ref(),
            title.upcast_ref(),
            origin.upcast_ref(),
            actions.upcast_ref(),
        ] {
            main.append(w);
        }

        let both = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        both.append(&side);
        both.append(&main);
        let toasts = adw::ToastOverlay::new();
        // Empty parts of the window move it, as a title bar would.
        toasts.set_child(Some(&gtk::WindowHandle::builder().child(&both).build()));
        let (width, height) = fit::window();
        let window = adw::ApplicationWindow::builder()
            .application(app)
            .title("HubClip")
            .default_width(width)
            .default_height(height)
            .content(&toasts)
            .build();
        window.add_css_class("hubclip");
        if !gtk::Settings::default().is_some_and(|s| s.is_gtk_enable_animations()) {
            window.add_css_class("still");
        }
        let tint = gtk::CssProvider::new();
        add_css(&tint);

        let me = Rc::new_cyclic(|me| Window {
            me: me.clone(),
            window,
            toasts,
            tv: tv.clone(),
            search,
            list,
            detail,
            picture,
            text,
            title,
            origin,
            pin,
            clear,
            hub,
            status,
            tint,
            state: RefCell::default(),
            shown: RefCell::default(),
            busy: Cell::default(),
            screen_change: Cell::default(),
            small: RefCell::default(),
            wanted: RefCell::default(),
            making: Cell::default(),
            scroll,
        });
        me.connect(&gear, &close, &tv, &paste);
        me.answered(state);
        let started = STARTED.with(|s| *s);
        me.window.connect_map(move |w| {
            w.add_tick_callback(move |_, _| {
                eprintln!("shown after {} ms", started.elapsed().as_millis());
                glib::ControlFlow::Break
            });
        });
        me.window.present();
        me.search.grab_focus();
    }

    fn connect(
        self: &Rc<Self>,
        gear: &gtk::Button,
        close: &gtk::Button,
        tv: &gtk::Button,
        paste: &gtk::Button,
    ) {
        let me = self.clone();
        close.connect_clicked(move |_| me.window.close());
        let me = self.clone();
        let show_settings = gio::SimpleAction::new("settings", None);
        show_settings.connect_activate(move |_, _| {
            if me.window.visible_dialog().is_none() {
                settings::show(&me);
            }
        });
        self.window.add_action(&show_settings);
        gear.set_action_name(Some("win.settings"));
        let me = self.clone();
        paste.connect_clicked(move |_| me.clone().paste());
        let me = self.clone();
        self.list
            .connect_row_activated(move |_, _| me.clone().paste());
        let me = self.clone();
        self.search.connect_activate(move |_| me.clone().paste());
        let me = self.clone();
        self.search.connect_search_changed(move |_| me.fill());
        let me = self.clone();
        self.list.connect_row_selected(move |_, _| me.show_chosen());
        let me = self.clone();
        self.pin.button().connect_clicked(move |_| {
            if let Some(e) = me.chosen() {
                me.send(Request::Pin(e.id, !e.pinned));
            }
        });
        let me = self.clone();
        self.clear.connect_clicked(move |_| me.forget());
        let me = self.clone();
        tv.connect_clicked(move |_| me.send(Request::ShowOnTv));
        let me = self.clone();
        self.hub.set_draw_func(move |area, c, w, h| {
            let side = me.state.borrow().as_ref().and_then(|s| s.side);
            draw_hub(side, area.color(), c, w.into(), h.into());
        });

        let keys = gtk::EventControllerKey::new();
        // Before the search field, which uses the arrow keys itself.
        keys.set_propagation_phase(gtk::PropagationPhase::Capture);
        let me = self.clone();
        keys.connect_key_pressed(move |_, key, _, held| me.key(key, held));
        self.window.add_controller(keys);

        // Follows copies and the hub while the window is open.
        let me = Rc::downgrade(self);
        glib::timeout_add_local(Duration::from_secs(1), move || match me.upgrade() {
            Some(me) if me.window.application().is_some() => {
                if me.busy.get() == 0 {
                    me.send(Request::State);
                }
                glib::ControlFlow::Continue
            }
            _ => glib::ControlFlow::Break,
        });
    }

    fn key(self: &Rc<Self>, key: gdk::Key, held: gdk::ModifierType) -> glib::Propagation {
        // A dialog over the window has its own keys.
        if self.window.visible_dialog().is_some() {
            return glib::Propagation::Proceed;
        }
        let ctrl = held.contains(gdk::ModifierType::CONTROL_MASK);
        match key {
            gdk::Key::Escape => self.window.close(),
            gdk::Key::Up => self.step(-1),
            gdk::Key::Down => self.step(1),
            gdk::Key::Delete if self.search.text().is_empty() => {
                if let Some(e) = self.chosen() {
                    self.send(Request::Remove(e.id));
                }
            }
            _ => match key.to_unicode().and_then(|c| c.to_digit(10)) {
                Some(n @ 1..) if ctrl => {
                    if let Some(row) = self.list.row_at_index(n as i32 - 1) {
                        self.list.select_row(Some(&row));
                        self.clone().paste();
                    }
                }
                _ => return glib::Propagation::Proceed,
            },
        }
        glib::Propagation::Stop
    }

    fn step(&self, by: i32) {
        let at = self.list.selected_row().map_or(-1, |r| r.index());
        if let Some(row) = self.list.row_at_index((at + by).max(0)) {
            self.list.select_row(Some(&row));
            // Focus scrolls to the row; typing still goes to the search field.
            row.grab_focus();
            self.search.grab_focus();
            if row.index() == 0 {
                self.scroll.vadjustment().set_value(0.0);
            }
        }
    }

    fn chosen(&self) -> Option<Entry> {
        let row = self.list.selected_row()?;
        self.shown.borrow().get(row.index() as usize).cloned()
    }

    fn send(self: &Rc<Self>, request: Request) {
        let me = self.clone();
        glib::spawn_future_local(async move { me.request(request).await });
    }

    /// Clears at once, without a question: that is what the button is for.
    pub fn forget(self: &Rc<Self>) {
        let me = self.clone();
        glib::spawn_future_local(async move {
            if !me.request(Request::Clear).await {
                return;
            }
            me.small.borrow_mut().clear();
            let state = me.state.borrow();
            let (apart, kept) = state.as_ref().map_or((false, false), |s| {
                (s.linked == Some(false), !s.entries.is_empty())
            });
            me.toast(match (apart, kept) {
                (true, _) => t(
                    "Cleared here. The other computer follows once it is connected.",
                    "这台已清空，另一台连上后也会清空",
                ),
                (_, true) => t("Cleared, pinned items stay", "已清空，固定的还在"),
                _ => t("Cleared", "已清空"),
            });
        });
    }

    /// Asks and shows the answer. False if it failed, which the user is told.
    async fn request(&self, request: Request) -> bool {
        let change = matches!(
            request,
            Request::EnableScreen(..) | Request::RemoveScreen(_)
        );
        if change {
            self.screen_change
                .set(self.screen_change.get().wrapping_add(1));
        }
        let before = self.screen_change.get();
        self.busy.set(self.busy.get() + 1);
        let mut answer = ask(request).await;
        self.busy.set(self.busy.get() - 1);
        if !change
            && before != self.screen_change.get()
            && let Ok(reply) = &mut answer
            && let Some(current) = self.state.borrow().as_ref()
        {
            // A request already in flight must not undo a screen change.
            reply.screens.clone_from(&current.screens);
            reply.follows = current.follows;
            reply.side = current.side;
            reply.tv_reachable = current.tv_reachable;
        }
        self.answered(answer)
    }

    fn answered(&self, answer: Result<State>) -> bool {
        match answer {
            Ok(state) => {
                self.update(state);
                true
            }
            Err(e) => {
                self.status.set_text(&format!("{e:#}"));
                false
            }
        }
    }

    /// The version and what the updater is doing, if there is one.
    /// None if no other computer is linked.
    pub fn linked(&self) -> Option<bool> {
        self.state.borrow().as_ref()?.linked
    }

    pub fn update_words(&self) -> Option<String> {
        let state = self.state.borrow();
        let state = state.as_ref()?;
        let doing = match state.update.as_ref()? {
            Status::Unknown => String::new(),
            Status::Looking => t("looking for a new one", "正在检查").into(),
            Status::Newest => t("the newest", "已是最新").into(),
            Status::Waiting(v) => match words::chinese() {
                true => format!("{v} 已下载，等你用完再安装"),
                false => format!("{v} is ready and waits until you are done"),
            },
            Status::Installing(v) => match words::chinese() {
                true => format!("正在安装 {v}"),
                false => format!("installing {v}"),
            },
            Status::Failed(why) => why.clone(),
        };
        Some(match doing.is_empty() {
            true => state.version.clone(),
            false => format!("{}{}{doing}", state.version, t(", ", "，")),
        })
    }

    pub fn preferences(&self) -> Preferences {
        self.state
            .borrow()
            .as_ref()
            .map(|s| s.preferences.clone())
            .unwrap_or_default()
    }

    fn update(&self, state: State) {
        self.tv.set_visible(state.follows);
        let follows = if state.screens.is_empty() {
            state.follows
        } else {
            state.screens.iter().any(|screen| screen.enabled)
        };
        self.status
            .set_text(match (state.side, state.tv_reachable) {
                _ if !follows && state.screens.is_empty() => t(
                    "Clipboard only, no screen set up",
                    "只用剪贴板，没有设置屏幕",
                ),
                _ if !follows => t(
                    "Clipboard only, screen switching is off",
                    "只用剪贴板，屏幕切换已关闭",
                ),
                (_, Some(false)) if state.follows => t("TV not reachable", "连不上电视"),
                (Some(Side::Here), _) => t("Keyboard and mouse are here", "键鼠在这台"),
                (Some(Side::Away), _) => t(
                    "Keyboard and mouse are on the other computer",
                    "键鼠在另一台",
                ),
                (Some(Side::Absent), _) => t("Hub is not connected", "没找到 Hub"),
                (None, _) => t("Looking for the hub", "正在查找 Hub"),
            });
        let old = self.state.replace(Some(state));
        self.hub.queue_draw();
        let same = {
            let new = self.state.borrow();
            let new = new.as_ref().unwrap();
            if old.as_ref().map(|o| o.preferences.transparency)
                != Some(new.preferences.transparency)
            {
                self.set_tint(new.preferences.transparency);
            }
            old.is_some_and(|o| o.entries == new.entries)
        };
        if !same {
            self.fill();
        }
    }

    pub fn set_tint(&self, transparency: f64) {
        let mut css = format!(
            "window.hubclip {{ background: alpha(@window_bg_color, {:.2}); }}",
            1.0 - transparency
        );
        // Little or no tint: what is read or pressed brings its own, so it
        // shows on anything.
        if transparency > 0.4 {
            let halo = format!("0 0 3px alpha(@window_bg_color, {transparency:.2})");
            let halo = [halo.as_str(); 4].join(", ");
            let back = transparency * 0.8;
            css += &format!(
                ".hubclip label, .hubclip text {{ text-shadow: {halo}; }}
                .hubclip image {{ -gtk-icon-shadow: {halo}; }}
                .hubclip .suggested-action label {{ text-shadow: none; }}
                .hubclip .hub {{ background: alpha(@window_bg_color, {back:.2}); border-radius: 8px; }}
                .hubclip entry.search, .hubclip .side row:selected,
                .hubclip button.pill:not(.suggested-action) {{
                    background: alpha(mix(@window_bg_color, @window_fg_color, 0.12), {back:.2});
                }}"
            );
        }
        self.tint.load_from_string(&css);
    }

    fn fill(&self) {
        let query = self.search.text().to_lowercase();
        let kept = self.chosen().map(|e| e.id);
        let found: Vec<Entry> = match &*self.state.borrow() {
            Some(s) => s
                .entries
                .iter()
                .filter(|e| matches(e, &query))
                .cloned()
                .collect(),
            None => vec![],
        };
        self.list.remove_all();
        self.wanted.borrow_mut().clear();
        for e in &found {
            self.list.append(&self.row(e));
        }
        let at = found
            .iter()
            .position(|e| Some(&e.id) == kept.as_ref())
            .unwrap_or(0);
        self.shown.replace(found);
        self.make_small();
        self.list
            .select_row(self.list.row_at_index(at as i32).as_ref());
        self.show_chosen();
    }

    fn row(&self, e: &Entry) -> gtk::ListBoxRow {
        let title = gtk::Label::builder()
            .label(heading(e))
            .xalign(0.0)
            .ellipsize(gtk::pango::EllipsizeMode::End)
            .build();
        let origin = gtk::Label::builder()
            .label(self.origin_of(e))
            .xalign(0.0)
            .build();
        origin.add_css_class("meta");
        let words = gtk::Box::new(gtk::Orientation::Vertical, 2);
        words.set_hexpand(true);
        words.append(&title);
        words.append(&origin);
        let line = gtk::Box::new(gtk::Orientation::Horizontal, 12);
        if let Content::Image { .. } = e.content {
            let small = gtk::Picture::builder()
                .content_fit(gtk::ContentFit::Cover)
                .width_request(72)
                .height_request(48)
                .build();
            match self.small.borrow().get(&e.id) {
                Some(done) => small.set_paintable(Some(done)),
                None => {
                    let mut wanted = self.wanted.borrow_mut();
                    wanted.push_back((e.id.clone(), small.clone()));
                }
            }
            // The picture's own size must not stretch the row.
            let frame = adw::Clamp::builder()
                .maximum_size(72)
                .tightening_threshold(72)
                .child(&small)
                .build();
            frame.set_size_request(72, 48);
            frame.add_css_class("small");
            frame.set_overflow(gtk::Overflow::Hidden);
            line.append(&frame);
        }
        line.append(&words);
        if e.pinned {
            line.append(&gtk::Image::from_icon_name("view-pin-symbolic"));
        }
        gtk::ListBoxRow::builder().child(&line).build()
    }

    /// One at a time, newest first, away from the window's own thread.
    fn make_small(&self) {
        let Some(me) = self.me.upgrade() else { return };
        if me.making.replace(true) {
            return;
        }
        glib::spawn_future_local(async move {
            loop {
                let next = me.wanted.borrow_mut().pop_front();
                let Some((id, place)) = next else { break };
                let Some(file) = me.image(&id) else { break };
                let made = gio::spawn_blocking(move || shrink(&file)).await;
                if let Ok(Some(texture)) = made {
                    place.set_paintable(Some(&texture));
                    me.small.borrow_mut().insert(id, texture);
                }
            }
            me.making.set(false);
        });
    }

    fn image(&self, id: &str) -> Option<PathBuf> {
        let state = self.state.borrow();
        Some(state.as_ref()?.folder.join(format!("{id}.png")))
    }

    fn origin_of(&self, e: &Entry) -> String {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default();
        let when = ago((now.as_millis() as u64).saturating_sub(e.copied) / 1000);
        let here = self
            .state
            .borrow()
            .as_ref()
            .is_some_and(|s| s.name == e.source);
        match here {
            true => when,
            false => format!("{}{}{when}", e.source, t(", ", "，")),
        }
    }

    fn show_chosen(&self) {
        let Some(e) = self.chosen() else {
            self.detail.set_visible_child_name("none");
            self.title.set_text("");
            self.origin.set_text("");
            self.pin.button().set_sensitive(false);
            return;
        };
        self.pin.button().set_sensitive(true);
        match e.pinned {
            true => self.pin.set(Icon::Unpin, t("Unpin", "取消固定")),
            false => self.pin.set(Icon::Pin, t("Pin", "固定")),
        }
        self.origin.set_text(&self.origin_of(&e));
        match &e.content {
            Content::Text(text) => {
                // A label with a whole log in it would stall the window.
                let end = text
                    .char_indices()
                    .nth(20_000)
                    .map_or(text.len(), |(i, _)| i);
                self.text.set_text(&text[..end]);
                self.title.set_text("");
                self.detail.set_visible_child_name("text");
            }
            Content::Image { .. } => {
                self.picture.set_filename(self.image(&e.id));
                self.title.set_text(&heading(&e));
                self.detail.set_visible_child_name("image");
            }
        }
        self.title.set_visible(!self.title.text().is_empty());
    }

    fn paste(self: Rc<Self>) {
        let Some(e) = self.chosen() else { return };
        glib::spawn_future_local(async move {
            if !self.request(Request::Copy(e.id)).await {
                return;
            }
            // Keeps the program alive until the key press is done.
            let hold = self.window.application().map(|a| a.hold());
            // The app behind has to be in front before the key press.
            self.window.set_visible(false);
            glib::timeout_future(Duration::from_millis(120)).await;
            let first = !paste::allowed();
            // Without an answer the program would stay, unseen, for good. The
            // first time the user has a question to read.
            let limit = Duration::from_secs(if first { 120 } else { 10 });
            let pressed = glib::future_with_timeout(limit, paste::press()).await;
            if let Err(e) = pressed.unwrap_or_else(|_| Err(anyhow::anyhow!("no answer"))) {
                eprintln!("paste: {e:#}");
                let what = t("Copied. Press Ctrl+V to paste.", "已复制，按 Ctrl+V 粘贴。");
                if first {
                    self.notify(what);
                }
            }
            self.window.close();
            drop(hold);
        });
    }

    fn notify(&self, what: &str) {
        if let Some(app) = self.window.application() {
            app.send_notification(Some("copied"), &gio::Notification::new(what));
        }
    }

    pub fn toast(&self, what: &str) {
        // The usual five seconds would cover the buttons below for too long.
        let toast = adw::Toast::builder().title(what).timeout(2).build();
        self.toasts.add_toast(toast);
    }
}

/// At least twice the size it is shown at, for sharp screens.
fn shrink(file: &Path) -> Option<gdk::Texture> {
    let (_, width, height) = gtk::gdk_pixbuf::Pixbuf::file_info(file)?;
    let (width, height) = (f64::from(width), f64::from(height));
    // Fills 144 by 96 whatever the shape, though never as an endless strip.
    let scale = (144.0 / width).max(96.0 / height).min(1.0);
    let size = |n: f64| ((n * scale) as i32).clamp(1, 1500);
    let small = gtk::gdk_pixbuf::Pixbuf::from_file_at_scale(file, size(width), size(height), true);
    Some(gdk::Texture::for_pixbuf(&small.ok()?))
}

fn matches(e: &Entry, query: &str) -> bool {
    query.is_empty()
        || e.source.to_lowercase().contains(query)
        || match &e.content {
            Content::Text(t) => t.to_lowercase().contains(query),
            Content::Image { .. } => heading(e).to_lowercase().contains(query),
        }
}

/// One line for an entry.
fn heading(e: &Entry) -> String {
    match &e.content {
        Content::Text(t) => {
            let line = t.lines().map(str::trim).find(|l| !l.is_empty());
            line.unwrap_or("␣").chars().take(200).collect()
        }
        Content::Image { width, height } => format!("{} {width} × {height}", t("Image", "图片")),
    }
}

/// The hub and its two lights: this computer on the left, the other on the right.
fn draw_hub(side: Option<Side>, line: gdk::RGBA, c: &gtk::cairo::Context, w: f64, h: f64) {
    use std::f64::consts::PI;
    let ink = |alpha: f32| c.set_source_color(&line.with_alpha(line.alpha() * alpha));
    let r = h / 2.0 - 0.75;
    c.set_line_width(1.3);
    ink(1.0);
    c.arc(h / 2.0, h / 2.0, r, PI / 2.0, PI * 1.5);
    c.arc(w - h / 2.0, h / 2.0, r, PI * 1.5, PI / 2.0);
    c.close_path();
    let _ = c.stroke();
    for (at, owner) in [(w / 3.0, Side::Here), (w * 2.0 / 3.0, Side::Away)] {
        let on = side == Some(owner);
        c.arc(at, h / 2.0, if on { 2.6 } else { 2.1 }, 0.0, 2.0 * PI);
        if on {
            c.set_source_color(&gdk::RGBA::new(0.18, 0.76, 0.49, 1.0));
            let _ = c.fill();
        } else {
            ink(0.7);
            c.set_line_width(1.2);
            let _ = c.stroke();
        }
    }
}

/// Window tests start as the program does, whichever of them comes first.
#[cfg(test)]
pub(crate) fn window_test(test: impl FnOnce() + Send + std::panic::UnwindSafe + 'static) {
    gtk::test_synced(|| {
        draw_whole_letters();
        test();
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIDE: usize = 100;

    /// How wide each inked line of the picture is, from the top.
    fn lines(pixels: &[u8]) -> Vec<usize> {
        let ink = |line: &[u8]| line.chunks(4).filter(|pixel| pixel[3] > 40).count();
        let lines = pixels.chunks(SIDE * 4).map(ink);
        lines.filter(|ink| *ink > 0).collect()
    }

    #[test]
    #[ignore = "opens a GTK window, run in an isolated Xvfb"]
    fn letters_keep_their_lowest_line() {
        window_test(|| {
            let window = gtk::Window::new();
            window.present();
            let renderer = window.renderer().unwrap();
            let area = gtk::graphene::Rect::new(0., 0., SIDE as f32, SIDE as f32);
            for family in ["Noto Sans CJK SC", "Noto Serif CJK SC"] {
                for scale in [1., 1.5] {
                    // Its lowest line is as wide as the letter.
                    let layout = window.create_pango_layout(Some("豆"));
                    let font = format!("{family} 11");
                    let font = gtk::pango::FontDescription::from_string(&font);
                    layout.set_font_description(Some(&font));
                    let shot = gtk::Snapshot::new();
                    shot.scale(scale, scale);
                    shot.translate(&gtk::graphene::Point::new(8., 8.));
                    shot.append_layout(&layout, &gtk::gdk::RGBA::BLACK);
                    let texture = renderer.render_texture(shot.to_node().unwrap(), Some(&area));
                    let mut pixels = vec![0; SIDE * SIDE * 4];
                    texture.download(&mut pixels, SIDE * 4);
                    let lines = lines(&pixels);
                    let widest = lines.iter().max().unwrap();
                    let lowest = lines.iter().rev().take(2).max().unwrap();
                    assert!(lowest * 4 >= widest * 3, "{family} at {scale}: {lines:?}");
                }
            }
            window.destroy();
        });
    }
}
