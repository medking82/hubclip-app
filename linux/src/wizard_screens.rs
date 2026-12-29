use super::{Wizard, check_mark, column, css, ellipsize, label, name, row};
use gtk::{gdk, glib, prelude::*};
use hubclip_core::setup::{Ask, Step, View};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

pub(super) struct Choices {
    pub group: gtk::Box,
    cards: RefCell<Vec<Card>>,
}

struct Card {
    tv: bool,
    name: String,
    button: gtk::ToggleButton,
    mark: gtk::DrawingArea,
}

impl Card {
    fn choose(&self, chosen: bool) {
        self.button.set_active(chosen);
        // Reserve the mark's space even when it is gone.
        self.mark.set_opacity(f64::from(u8::from(chosen)));
    }
}

impl Choices {
    pub fn new() -> Self {
        let group = column(10);
        group.set_margin_top(8);
        Self {
            group,
            cards: RefCell::new(Vec::new()),
        }
    }

    pub fn update(&self, wizard: &Rc<Wizard>, view: &View) {
        let mut cards = self.cards.borrow_mut();
        let found = view
            .tvs
            .iter()
            .map(|n| (true, n.as_str()))
            .chain(view.monitors.iter().map(|n| (false, n.as_str())));
        if cards.len() == view.tvs.len() + view.monitors.len()
            && cards
                .iter()
                .zip(found.clone())
                .all(|(card, (tv, name))| card.tv == tv && card.name == name)
        {
            return;
        }
        let had_tv = cards.iter().any(|card| card.tv);
        // The service gives names and indexes. Match repeated names in list order.
        let mut before: Vec<_> = cards.drain(..).map(Some).collect();
        for (tv, screen) in found {
            let previous = before
                .iter_mut()
                .find(|card| {
                    card.as_ref()
                        .is_some_and(|card| card.tv == tv && card.name == screen)
                })
                .and_then(Option::take);
            let card = previous.unwrap_or_else(|| {
                let w = wizard.w;
                let kind = if tv {
                    w.t("LG TV", "LG 电视")
                } else {
                    w.t("Monitor, experimental", "显示器，实验功能")
                };
                let caption = label(screen, "card-title");
                ellipsize(&caption);
                let sub = label(kind, "small");
                sub.add_css_class("dim");
                let words = column(0);
                words.set_hexpand(true);
                words.append(&caption);
                words.append(&sub);
                let mark = check_mark(24, w);
                mark.update_state(&[gtk::accessible::State::Hidden(true)]);
                let line = row(12);
                line.append(&words);
                line.append(&mark);
                let button = gtk::ToggleButton::new();
                button.add_css_class("card");
                button.add_css_class("screen-choice");
                button.set_child(Some(&line));
                name(&button, screen);
                button.update_property(&[gtk::accessible::Property::Description(kind)]);
                let weak = Rc::downgrade(wizard);
                button.connect_clicked(move |clicked| {
                    if let Some(wizard) = weak.upgrade() {
                        let page = wizard.page.borrow();
                        if let Some(super::Page {
                            content: super::Content::Found(choices),
                            ..
                        }) = page.as_ref()
                        {
                            choices.clicked(clicked);
                        }
                        drop(page);
                        wizard.update_picture(&wizard.view.borrow());
                        wizard.controls();
                    }
                });
                let card = Card {
                    tv,
                    name: screen.to_owned(),
                    button,
                    mark,
                };
                card.choose(!tv || (!had_tv && cards.is_empty()));
                card
            });
            let last = cards.last().map(|card| &card.button);
            if card.button.parent().is_none() {
                self.group.insert_child_after(&card.button, last);
            } else if card.button.prev_sibling().as_ref() != last.map(|button| button.upcast_ref())
            {
                self.group.reorder_child_after(&card.button, last);
            }
            cards.push(card);
        }
        for card in before.into_iter().flatten() {
            self.group.remove(&card.button);
        }
    }

    fn clicked(&self, clicked: &gtk::ToggleButton) {
        let cards = self.cards.borrow();
        let Some(card) = cards.iter().find(|card| &card.button == clicked) else {
            return;
        };
        let chosen = clicked.is_active();
        card.choose(chosen);
        if card.tv && chosen {
            for other in cards
                .iter()
                .filter(|other| other.tv && &other.button != clicked)
            {
                other.choose(false);
            }
        }
    }

    pub fn ask(&self) -> Option<Ask> {
        let cards = self.cards.borrow();
        let tv = cards
            .iter()
            .take_while(|card| card.tv)
            .position(|card| card.button.is_active());
        let mut all_monitors = cards.iter().filter(|card| !card.tv).peekable();
        if all_monitors.peek().is_none() {
            return tv.map(Ask::UseTv);
        }
        let monitors: Vec<_> = all_monitors
            .enumerate()
            .filter_map(|(i, card)| card.button.is_active().then_some(i))
            .collect();
        (tv.is_some() || !monitors.is_empty()).then_some(Ask::UseScreens { tv, monitors })
    }

    pub fn chosen_names(&self) -> Vec<(bool, String)> {
        self.cards
            .borrow()
            .iter()
            .filter(|card| card.button.is_active())
            .take(2)
            .map(|card| (card.tv, card.name.clone()))
            .collect()
    }

    pub fn clear(&self) {
        for card in self.cards.borrow().iter() {
            card.choose(false);
        }
    }
}

pub(super) struct Ports {
    pub group: gtk::Grid,
    pub selected: Cell<Option<u8>>,
    monitor: RefCell<Option<String>>,
    buttons: RefCell<Vec<(u8, gtk::ToggleButton)>>,
    spacer: gtk::Box,
}

impl Ports {
    pub fn new() -> Self {
        let group = gtk::Grid::builder()
            .row_spacing(10)
            .column_spacing(10)
            .column_homogeneous(true)
            .margin_top(14)
            .build();
        Self {
            group,
            selected: Cell::new(None),
            monitor: RefCell::new(None),
            buttons: RefCell::new(Vec::new()),
            spacer: row(0),
        }
    }

    pub fn selected_button(&self) -> Option<gtk::ToggleButton> {
        self.buttons
            .borrow()
            .iter()
            .find(|(port, _)| Some(*port) == self.selected.get())
            .map(|(_, button)| button.clone())
    }

    pub fn update(&self, wizard: &Rc<Wizard>, view: &View) {
        let monitor = view.step == Step::MonitorPick;
        let codes = if monitor {
            &view.monitor_inputs[..]
        } else {
            &[1, 2, 3, 4]
        };
        let mut buttons = self.buttons.borrow_mut();
        let changed_monitor = *self.monitor.borrow() != view.monitor;
        if changed_monitor {
            self.monitor.replace(view.monitor.clone());
            self.selected.set(None);
        }
        if !changed_monitor
            && buttons
                .iter()
                .map(|(code, _)| *code)
                .eq(codes.iter().copied())
        {
            return;
        }
        for (_, button) in buttons.drain(..) {
            self.group.remove(&button);
        }
        if self.spacer.parent().is_some() {
            self.group.remove(&self.spacer);
        }
        if monitor && codes.len() == 1 {
            self.group.attach(&self.spacer, 1, 0, 1, 1);
        }
        let reported = if monitor {
            view.monitor_input
        } else {
            Some(view.input.unwrap_or(1).clamp(1, 4))
        };
        let selected = self
            .selected
            .get()
            .filter(|port| codes.contains(port))
            .or_else(|| reported.filter(|port| codes.contains(port)))
            .or_else(|| codes.first().copied());
        for (i, &code) in codes.iter().enumerate() {
            let title = if monitor {
                wizard.w.monitor_input(code, false)
            } else {
                format!("HDMI {code}")
            };
            let button = gtk::ToggleButton::with_label(&title);
            button.add_css_class("port");
            button.set_hexpand(true);
            if monitor {
                button.add_css_class("monitor-port");
            }
            let columns = if monitor { 2 } else { 4 };
            self.group
                .attach(&button, (i % columns) as i32, (i / columns) as i32, 1, 1);
            let weak = Rc::downgrade(wizard);
            button.connect_clicked(move |_| {
                if let Some(wizard) = weak.upgrade()
                    && let Some(super::Page {
                        content: super::Content::Ports(ports),
                        ..
                    }) = wizard.page.borrow().as_ref()
                {
                    ports.select(Some(code), false);
                }
            });
            let keys = gtk::EventControllerKey::new();
            keys.set_propagation_phase(gtk::PropagationPhase::Capture);
            let weak = Rc::downgrade(wizard);
            let count = codes.len();
            keys.connect_key_pressed(move |_, key, _, _| {
                let next = match key {
                    gdk::Key::Left | gdk::Key::Up => (i + count - 1) % count,
                    gdk::Key::Right | gdk::Key::Down => (i + 1) % count,
                    _ => return glib::Propagation::Proceed,
                };
                if let Some(wizard) = weak.upgrade()
                    && let Some(super::Page {
                        content: super::Content::Ports(ports),
                        ..
                    }) = wizard.page.borrow().as_ref()
                {
                    let code = ports.buttons.borrow()[next].0;
                    ports.select(Some(code), true);
                }
                glib::Propagation::Stop
            });
            button.add_controller(keys);
            buttons.push((code, button));
        }
        drop(buttons);
        self.select(selected, false);
    }

    fn select(&self, selected: Option<u8>, focus: bool) {
        self.selected.set(selected);
        for (code, button) in self.buttons.borrow().iter() {
            let on = Some(*code) == selected;
            button.set_active(on);
            css(button, "selected", on);
            if on && focus {
                button.grab_focus();
            }
        }
    }
}
