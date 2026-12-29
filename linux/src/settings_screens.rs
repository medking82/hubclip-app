use crate::{Window, wizard, wizard_words::Words, words::t};
use adw::prelude::*;
use gtk::{glib, pango};
use hubclip_core::{
    local::{Request, ScreenId, ScreenInfo},
    setup::Item,
};
use std::{
    cell::{Cell, RefCell},
    rc::{Rc, Weak},
    time::Duration,
};

pub(super) fn live(window: &Rc<Window>) -> adw::PreferencesGroup {
    let (group, list) = build(Rc::downgrade(window));
    let weak = group.downgrade();
    let refresh = move || {
        let (Some(_), Some(window)) = (weak.upgrade(), list.window.upgrade()) else {
            return glib::ControlFlow::Break;
        };
        if let Some(state) = window.state.borrow().as_ref() {
            list.show(&state.screens);
        }
        glib::ControlFlow::Continue
    };
    refresh();
    glib::timeout_add_local(Duration::from_millis(500), refresh);
    group
}

pub(super) fn snapshot(screens: &[ScreenInfo]) -> adw::PreferencesGroup {
    let (group, list) = build(Weak::new());
    list.show(screens);
    group
}

struct List {
    window: Weak<Window>,
    box_: gtk::Box,
    add: gtk::Box,
    rows: RefCell<Vec<ScreenRow>>,
    busy: Cell<bool>,
}

struct ScreenRow {
    info: ScreenInfo,
    line: gtk::Box,
    title: gtk::Label,
    subtitle: gtk::Label,
    remove: gtk::Button,
    switch: gtk::Switch,
    track: gtk::Overlay,
    updating: Rc<Cell<bool>>,
}

fn build(window: Weak<Window>) -> (adw::PreferencesGroup, Rc<List>) {
    let w = Words(crate::words::chinese());
    let group = adw::PreferencesGroup::builder()
        .title(w.t("Screens", "屏幕"))
        .build();
    group.add_css_class("screen-settings");
    if group.settings().is_gtk_enable_animations() {
        group.add_css_class("motion");
    }
    let css = gtk::CssProvider::new();
    css.load_from_string(concat!(
        include_str!("wizard.css"),
        include_str!("wizard-switch.css"),
        include_str!("settings-screens.css")
    ));
    let display = gtk::prelude::WidgetExt::display(&group);
    gtk::style_context_add_provider_for_display(
        &display,
        &css,
        gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
    );
    group.connect_destroy(move |_| gtk::style_context_remove_provider_for_display(&display, &css));
    let theme = adw::StyleManager::default();
    let weak = group.downgrade();
    let follow = move |theme: &adw::StyleManager| {
        if let Some(group) = weak.upgrade() {
            if theme.is_dark() {
                group.add_css_class("dark");
            } else {
                group.remove_css_class("dark");
            }
        }
    };
    follow(&theme);
    let handler = Cell::new(Some(theme.connect_dark_notify(follow)));
    group.connect_destroy(move |_| {
        if let Some(handler) = handler.take() {
            theme.disconnect(handler);
        }
    });

    let box_ = gtk::Box::new(gtk::Orientation::Vertical, 0);
    box_.add_css_class("screen-list");
    let add = line();
    add.append(&caption(w.t("Add a Screen", "添加屏幕"), "screen-title"));
    let search = gtk::Button::with_label(w.t("Search", "查找"));
    search.add_css_class("screen-search");
    search.set_valign(gtk::Align::Center);
    let owner = window.clone();
    search.connect_clicked(move |_| {
        if let Some(app) = owner
            .upgrade()
            .and_then(|w| w.window.application())
            .and_downcast::<adw::Application>()
        {
            wizard::open_at(&app, Some(Item::Screens));
        }
    });
    add.append(&search);
    box_.append(&add);
    group.add(&box_);
    let list = Rc::new(List {
        window,
        box_,
        add,
        rows: RefCell::new(Vec::new()),
        busy: Cell::new(false),
    });
    (group, list)
}

impl List {
    fn show(self: &Rc<Self>, screens: &[ScreenInfo]) {
        let mut rows = self.rows.borrow_mut();
        if rows.iter().map(|row| &row.info).eq(screens) {
            return;
        }
        let mut old: Vec<_> = rows.drain(..).map(Some).collect();
        for info in screens {
            let existing = old
                .iter_mut()
                .find(|row| {
                    row.as_ref()
                        .is_some_and(|row| row.info.screen == info.screen)
                })
                .and_then(Option::take);
            let previous = rows.last().map(|row| &row.line);
            let mut row = if let Some(row) = existing {
                if row.line.prev_sibling().as_ref() != previous.map(|line| line.upcast_ref()) {
                    self.box_.reorder_child_after(&row.line, previous);
                }
                row
            } else {
                let row = ScreenRow::new(self, info.clone());
                self.box_.insert_child_after(&row.line, previous);
                row
            };
            if row.info != *info {
                row.info = info.clone();
                row.update();
            }
            rows.push(row);
        }
        for row in old.into_iter().flatten() {
            self.box_.remove(&row.line);
        }
        if self.add.next_sibling().is_some() {
            self.box_
                .reorder_child_after(&self.add, rows.last().map(|row| &row.line));
        }
    }

    fn change(self: Rc<Self>, request: Request) {
        let Some(window) = self.window.upgrade() else {
            return;
        };
        if self.busy.replace(true) {
            return;
        }
        self.box_.set_sensitive(false);
        let hold = window.window.application().map(|app| app.hold());
        glib::spawn_future_local(async move {
            if !window.request(request).await {
                let what = t("That did not work.", "没有改成。");
                if let Some(dialog) = self
                    .box_
                    .ancestor(adw::PreferencesDialog::static_type())
                    .and_downcast::<adw::PreferencesDialog>()
                {
                    dialog.add_toast(adw::Toast::new(what));
                } else {
                    window.toast(what);
                }
            }
            if let Some(state) = window.state.borrow().as_ref() {
                self.show(&state.screens);
            }
            self.box_.set_sensitive(true);
            self.busy.set(false);
            drop(hold);
        });
    }
}

impl ScreenRow {
    fn new(list: &Rc<List>, info: ScreenInfo) -> Self {
        let line = line();
        line.add_css_class("saved-screen");
        let words = gtk::Box::new(gtk::Orientation::Vertical, 0);
        words.set_hexpand(true);
        let title = caption("", "screen-title");
        let subtitle = caption("", "screen-subtitle");
        words.append(&title);
        words.append(&subtitle);
        line.append(&words);

        let remove = gtk::Button::new();
        remove.add_css_class("screen-remove");
        remove.set_valign(gtk::Align::Center);
        let bin = gtk::DrawingArea::builder()
            .content_width(18)
            .content_height(18)
            .halign(gtk::Align::Center)
            .valign(gtk::Align::Center)
            .build();
        bin.set_draw_func(|widget, cr, _, _| {
            let color = widget.color();
            cr.set_source_rgba(
                color.red().into(),
                color.green().into(),
                color.blue().into(),
                color.alpha().into(),
            );
            cr.set_line_width(1.6);
            cr.set_line_cap(gtk::cairo::LineCap::Round);
            cr.set_line_join(gtk::cairo::LineJoin::Round);
            cr.move_to(3., 5.);
            cr.line_to(15., 5.);
            cr.move_to(7., 5.);
            cr.line_to(7., 3.);
            cr.line_to(11., 3.);
            cr.line_to(11., 5.);
            cr.move_to(4.5, 5.);
            cr.line_to(5.2, 15.);
            cr.line_to(12.8, 15.);
            cr.line_to(13.5, 5.);
            let _ = cr.stroke();
        });
        remove.set_child(Some(&bin));
        let owner = Rc::downgrade(list);
        let id = info.screen.clone();
        remove.connect_clicked(move |_| {
            if let Some(list) = owner.upgrade() {
                list.change(Request::RemoveScreen(id.clone()));
            }
        });
        line.append(&remove);

        let (switch, track) = wizard::switch_track();
        line.append(&track);
        let updating = Rc::new(Cell::new(false));
        let guard = updating.clone();
        let owner = Rc::downgrade(list);
        let id = info.screen.clone();
        switch.connect_state_set(move |switch, on| {
            if guard.get() || switch.state() == on {
                return glib::Propagation::Proceed;
            }
            // The service owns the switch state, including after an error.
            guard.set(true);
            switch.set_active(switch.state());
            guard.set(false);
            if let Some(list) = owner.upgrade() {
                list.change(Request::EnableScreen(id.clone(), on));
            }
            glib::Propagation::Stop
        });
        let row = Self {
            info,
            line,
            title,
            subtitle,
            remove,
            switch,
            track,
            updating,
        };
        row.update();
        row
    }

    fn update(&self) {
        let w = Words(crate::words::chinese());
        let screen = &self.info;
        self.title.set_text(&screen.name);
        let input = w.screen_input(screen);
        let text = match screen.screen {
            ScreenId::Tv => format!("{} · {input}", w.t("LG TV", "LG 电视")),
            ScreenId::Monitor(_) => format!(
                "{} · {input} · {}",
                w.t("Monitor", "显示器"),
                w.t("experimental", "实验功能")
            ),
        };
        self.subtitle.set_text(&text);
        let remove = format!("{} {}", w.t("Remove", "移除"), screen.name);
        self.remove.set_tooltip_text(Some(&remove));
        self.remove
            .update_property(&[gtk::accessible::Property::Label(&remove)]);
        let follows = w
            .t(
                "Let {name} follow the hub's button",
                "{name} 跟着 Hub 按钮切",
            )
            .replace("{name}", &screen.name);
        self.switch
            .update_property(&[gtk::accessible::Property::Label(&follows)]);
        self.updating.set(true);
        self.switch.set_active(screen.enabled);
        self.switch.set_state(screen.enabled);
        self.updating.set(false);
        if screen.enabled {
            self.track.add_css_class("on");
        } else {
            self.track.remove_css_class("on");
        }
    }
}

fn line() -> gtk::Box {
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 10);
    row.add_css_class("screen-line");
    row
}

fn caption(text: &str, class: &str) -> gtk::Label {
    gtk::Label::builder()
        .label(text)
        .xalign(0.)
        .hexpand(true)
        .valign(gtk::Align::Center)
        .ellipsize(pango::EllipsizeMode::End)
        .css_classes([class])
        .build()
}
