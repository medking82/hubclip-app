//! Small drawings the desktop's icon theme lacks or draws differently.
use gtk::prelude::*;
use gtk::{cairo, gsk};
use std::cell::Cell;
use std::rc::Rc;

/// In a square of 16 by 16.
const PIN: &str = "M5 1.6H11M6.1 1.6L5.6 6.4C4.2 7.1 3.4 8.3 3.4 9.6H12.6C12.6 8.3 11.8 7.1 10.4 6.4L9.9 1.6M8 9.8V14.4";
const CROSSED: &str = "M2.2 2.2L13.8 13.8";
const TRASH: &str = "M2.2 4H13.8M5.6 4V2.9C5.6 2.2 6.2 1.6 6.9 1.6H9.1C9.8 1.6 10.4 2.2 10.4 2.9V4M3.6 4L4.2 12.9C4.3 13.8 5 14.4 5.8 14.4H10.2C11.1 14.4 11.8 13.8 11.8 12.9L12.4 4M6.6 7V11.4M9.4 7V11.4";

#[derive(Clone, Copy, PartialEq)]
pub enum Icon {
    Pin,
    Unpin,
    Trash,
}

impl Icon {
    fn paths(self) -> &'static [&'static str] {
        match self {
            Icon::Pin => &[PIN],
            Icon::Unpin => &[PIN, CROSSED],
            Icon::Trash => &[TRASH],
        }
    }
}

/// An icon and a word, for inside a button.
#[derive(Clone)]
pub struct Labelled {
    button: gtk::Button,
    icon: Rc<Cell<Icon>>,
    area: gtk::DrawingArea,
    label: gtk::Label,
}

impl Labelled {
    pub fn new(icon: Icon, text: &str) -> Self {
        let icon = Rc::new(Cell::new(icon));
        let area = gtk::DrawingArea::builder()
            .content_width(16)
            .content_height(16)
            .valign(gtk::Align::Center)
            .accessible_role(gtk::AccessibleRole::Presentation)
            .build();
        let shown = icon.clone();
        area.set_draw_func(move |area, c, w, h| {
            draw(shown.get(), area, c, f64::from(w.min(h)) / 16.0);
        });
        let label = gtk::Label::new(Some(text));
        let both = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        both.set_halign(gtk::Align::Center);
        both.append(&area);
        both.append(&label);
        let button = gtk::Button::builder().child(&both).build();
        Labelled {
            button,
            icon,
            area,
            label,
        }
    }

    pub fn button(&self) -> &gtk::Button {
        &self.button
    }

    pub fn set(&self, icon: Icon, text: &str) {
        self.label.set_text(text);
        if self.icon.replace(icon) != icon {
            self.area.queue_draw();
        }
    }
}

fn draw(icon: Icon, area: &gtk::DrawingArea, c: &cairo::Context, scale: f64) {
    c.scale(scale, scale);
    c.set_source_color(&area.color());
    c.set_line_width(1.4);
    c.set_line_cap(cairo::LineCap::Round);
    c.set_line_join(cairo::LineJoin::Round);
    for path in icon.paths() {
        if let Ok(path) = gsk::Path::parse(path) {
            path.to_cairo(c);
        }
    }
    let _ = c.stroke();
}
