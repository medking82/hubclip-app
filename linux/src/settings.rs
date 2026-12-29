#[path = "settings_screens.rs"]
mod screens;

use crate::Window;
use crate::service;
use crate::words::t;
use adw::prelude::*;
use gtk::glib;
use hubclip_core::local::{Language, Preferences, Request};
use hubclip_core::setup::Item;
use std::cell::Cell;
use std::ops::RangeInclusive;
use std::rc::Rc;

const LANGUAGES: [Language; 3] = [Language::System, Language::Chinese, Language::English];

pub fn show(window: &Rc<Window>) {
    let now = window.preferences();
    let language = adw::ComboRow::builder()
        .title(t("Language", "语言"))
        .subtitle(t("From the next time you open it.", "下次打开时生效。"))
        .model(&gtk::StringList::new(&[
            t("As the system", "跟随系统"),
            "简体中文",
            "English",
        ]))
        .selected(
            LANGUAGES
                .iter()
                .position(|l| *l == now.language)
                .unwrap_or(0) as u32,
        )
        .build();
    let solid = t(
        "100 is solid, 0 is clear. Without a blur extension, higher is easier to read.",
        "100 完全不透明，0 完全透明。没有模糊扩展时，建议调高。",
    );
    let (opacity_row, opacity) = number(
        t("Opacity (%)", "不透明度（%）"),
        solid,
        0.0..=100.0,
        ((1.0 - now.transparency) * 100.0).round(),
    );
    // Applied on closing, so passing a low number deletes nothing.
    let (limit_row, limit) = number(
        t("Keep", "保留条数"),
        t("Pinned items always stay.", "固定的内容不会清掉。"),
        5.0..=200.0,
        now.limit as f64,
    );
    let private = adw::SwitchRow::builder()
        .title(t("Skip passwords", "跳过密码"))
        .subtitle(t(
            "What password managers mark as secret is not recorded.",
            "密码管理器标记的内容不记录。",
        ))
        .active(now.skips_private)
        .build();
    let at_login = adw::SwitchRow::builder()
        .title(t("Clear at Login", "登录时清空"))
        .subtitle(t(
            "After each login or restart the history starts empty. Pinned items stay.",
            "每次登录或重启电脑后，历史从零开始。固定的会保留。",
        ))
        .active(now.clears_at_login)
        .build();
    let forget = gtk::Button::builder()
        .label(t("Clear All but Pinned", "清空（保留固定的）"))
        .css_classes(["flat", "error", "forget"])
        .build();
    // libadwaita before 1.6 has no button row.
    let forget_row = adw::PreferencesRow::builder()
        .activatable(false)
        .child(&forget)
        .build();
    let automatic = adw::SwitchRow::builder()
        .title(t("Update Automatically", "自动更新"))
        .subtitle(t(
            "Installs new versions while you are not using HubClip.",
            "在你没有使用 HubClip 时安装新版本。",
        ))
        .active(now.updates)
        .build();
    let look_now = gtk::Button::builder()
        .label(t("Check Now", "立即检查"))
        .valign(gtk::Align::Center)
        .css_classes(["pill-button"])
        .build();
    let version = adw::ActionRow::builder()
        .title(t("Version", "版本"))
        .build();
    version.add_suffix(&look_now);

    let look = adw::PreferencesGroup::builder()
        .title(t("Appearance", "外观"))
        .build();
    look.add(&opacity_row);
    look.add(&language);
    let clips = adw::PreferencesGroup::builder()
        .title(t("Clipboard", "剪贴板"))
        .build();
    clips.add(&limit_row);
    clips.add(&private);
    clips.add(&at_login);
    clips.add(&other_computer(window));
    clips.add(&forget_row);
    let page = adw::PreferencesPage::new();
    page.add(&screens::live(window));
    page.add(&look);
    page.add(&clips);
    page.add(&login(window));
    if window.update_words().is_some() {
        let updates = adw::PreferencesGroup::builder()
            .title(t("Updates", "更新"))
            .build();
        updates.add(&automatic);
        updates.add(&version);
        page.add(&updates);
    }
    let setup = adw::PreferencesGroup::new();
    let setup_row = adw::ActionRow::builder()
        .title(t("Setup", "设置向导"))
        .build();
    let open = gtk::Button::builder()
        .label(t("Open", "打开"))
        .valign(gtk::Align::Center)
        .css_classes(["pill-button"])
        .build();
    let app = window
        .window
        .application()
        .and_downcast::<adw::Application>();
    open.connect_clicked(move |_| {
        if let Some(app) = &app {
            crate::wizard::open(app);
        }
    });
    setup_row.add_suffix(&open);
    setup_row.set_activatable_widget(Some(&open));
    setup.add(&setup_row);
    page.add(&setup);
    let dialog = dialog(&page);

    let me = window.clone();
    opacity.connect_value_changed(move |a| me.set_tint(1.0 - a.value() / 100.0));
    let me = window.clone();
    forget.connect_clicked(move |_| {
        me.forget();
    });
    let me = window.clone();
    look_now.connect_clicked(move |_| me.send(Request::Update));
    // Follows the service while the dialog is open.
    let me = window.clone();
    let row = version.downgrade();
    let show = move || {
        let (Some(row), Some(words)) = (row.upgrade(), me.update_words()) else {
            return glib::ControlFlow::Break;
        };
        row.set_subtitle(&words);
        glib::ControlFlow::Continue
    };
    show();
    glib::timeout_add_local(std::time::Duration::from_millis(500), show);
    // Saved once, on closing.
    let me = window.clone();
    dialog.connect_closed(move |_| {
        let wanted = Preferences {
            limit: limit.value().round() as usize,
            transparency: (100.0 - opacity.value().round()) / 100.0,
            skips_private: private.is_active(),
            clears_at_login: at_login.is_active(),
            updates: automatic.is_active(),
            language: LANGUAGES[language.selected() as usize % LANGUAGES.len()],
        };
        if wanted != me.preferences() {
            let me = me.clone();
            // The window may close with the settings; this still has to arrive.
            let hold = me.window.application().map(|a| a.hold());
            glib::spawn_future_local(async move {
                me.request(Request::Prefer(wanted)).await;
                drop(hold);
            });
        }
    });
    dialog.present(Some(&window.window));
}

fn dialog(page: &adw::PreferencesPage) -> adw::PreferencesDialog {
    let dialog = adw::PreferencesDialog::builder()
        .title(t("Settings", "设置"))
        .content_width(460)
        .content_height(560)
        .build();
    dialog.add_css_class("hc-settings");
    dialog.add(page);
    dialog
}

pub(crate) fn snapshot(screens: &[hubclip_core::local::ScreenInfo]) -> adw::PreferencesDialog {
    let page = adw::PreferencesPage::new();
    page.add(&self::screens::snapshot(screens));
    let clips = adw::PreferencesGroup::builder()
        .title(t("Clipboard", "剪贴板"))
        .build();
    clips.add(&other_computer_row().0);
    page.add(&clips);
    for (group, title, subtitle) in [
        (
            t("System", "系统"),
            t("Open at Login", "登录时打开"),
            t(
                "When off, HubClip runs once you open it.",
                "关掉后，打开 HubClip 时它才运行。",
            ),
        ),
        (
            t("Updates", "更新"),
            t("Update Automatically", "自动更新"),
            t(
                "Installs new versions while you are not using HubClip.",
                "在你没有使用 HubClip 时安装新版本。",
            ),
        ),
    ] {
        let section = adw::PreferencesGroup::builder().title(group).build();
        section.add(
            &adw::SwitchRow::builder()
                .title(title)
                .subtitle(subtitle)
                .active(true)
                .build(),
        );
        page.add(&section);
    }
    dialog(&page)
}

/// Shown once another computer is linked. Another one can be linked beside it.
fn other_computer(window: &Rc<Window>) -> adw::ActionRow {
    let (row, add) = other_computer_row();
    let app = window
        .window
        .application()
        .and_downcast::<adw::Application>();
    add.connect_clicked(move |_| {
        if let Some(app) = &app {
            crate::wizard::open_at(app, Some(Item::Peer));
        }
    });
    let me = window.clone();
    let shown = row.downgrade();
    let show = move || {
        let Some(row) = shown.upgrade() else {
            return glib::ControlFlow::Break;
        };
        let linked = me.linked();
        row.set_visible(linked.is_some());
        row.set_subtitle(connection(linked == Some(true)));
        glib::ControlFlow::Continue
    };
    show();
    glib::timeout_add_local(std::time::Duration::from_millis(500), show);
    row
}

fn connection(linked: bool) -> &'static str {
    if linked {
        t("Connected", "已连接")
    } else {
        t("Not connected", "未连接")
    }
}

fn other_computer_row() -> (adw::ActionRow, gtk::Button) {
    let add = gtk::Button::builder()
        .label(t("Add Another", "再加一台"))
        .valign(gtk::Align::Center)
        .css_classes(["pill-button"])
        .build();
    let row = adw::ActionRow::builder()
        .title(t("Other Computer", "另一台电脑"))
        .subtitle(connection(true))
        .build();
    row.add_suffix(&add);
    row.set_activatable_widget(Some(&add));
    (row, add)
}

/// Shown once systemd has said how things are. Works at once, not on closing.
fn login(window: &Rc<Window>) -> adw::PreferencesGroup {
    let row = adw::SwitchRow::builder()
        .title(t("Open at Login", "登录时打开"))
        .subtitle(t(
            "When off, HubClip runs once you open it.",
            "关掉后，打开 HubClip 时它才运行。",
        ))
        .build();
    let group = adw::PreferencesGroup::builder()
        .title(t("System", "系统"))
        .visible(false)
        .build();
    group.add(&row);
    let me = window.clone();
    let shown = group.clone();
    glib::spawn_future_local(async move {
        let Some(now) = service::opens_at_login().await else {
            return;
        };
        row.set_active(now);
        shown.set_visible(true);
        // What systemd was last told, and whether it is being told.
        let done = Rc::new(Cell::new(now));
        let busy = Rc::new(Cell::new(false));
        row.connect_active_notify(move |row| {
            if busy.replace(true) {
                return;
            }
            let (row, me) = (row.clone(), me.clone());
            let (done, busy) = (done.clone(), busy.clone());
            let hold = me.window.application().map(|a| a.hold());
            glib::spawn_future_local(async move {
                // Someone may switch again while systemd is at work.
                while row.is_active() != done.get() {
                    let wanted = row.is_active();
                    if let Err(e) = service::open_at_login(wanted).await {
                        eprintln!("login: {e}");
                        me.toast(t("That did not work.", "没有改成。"));
                        row.set_active(done.get());
                        break;
                    }
                    done.set(wanted);
                }
                busy.set(false);
                drop(hold);
            });
        });
    });
    group
}

/// A number to drag or type; both change the one value returned.
fn number(
    title: &str,
    subtitle: &str,
    range: RangeInclusive<f64>,
    value: f64,
) -> (adw::PreferencesRow, gtk::Adjustment) {
    let adjustment = gtk::Adjustment::new(value, *range.start(), *range.end(), 5.0, 10.0, 0.0);
    let typed = gtk::SpinButton::builder()
        .adjustment(&adjustment)
        .numeric(true)
        .update_policy(gtk::SpinButtonUpdatePolicy::IfValid)
        .valign(gtk::Align::Center)
        .css_classes(["typed"])
        .build();
    let label = |text: &str| {
        let label = gtk::Label::builder().label(text).xalign(0.0).wrap(true);
        label.build()
    };
    let small = label(subtitle);
    small.add_css_class("subtitle");
    let words = gtk::Box::new(gtk::Orientation::Vertical, 3);
    words.set_hexpand(true);
    words.set_valign(gtk::Align::Center);
    words.append(&label(title));
    words.append(&small);
    let top = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    top.add_css_class("words");
    top.append(&words);
    top.append(&typed);
    let dragged = gtk::Scale::new(gtk::Orientation::Horizontal, Some(&adjustment));
    dragged.set_round_digits(0);
    dragged.add_css_class("number");
    for (widget, name) in [
        (typed.upcast_ref::<gtk::Widget>(), title),
        (dragged.upcast_ref(), title),
    ] {
        widget.update_property(&[gtk::accessible::Property::Label(name)]);
        // The wheel scrolls the page, and changes nothing on its way.
        let scrolling: Vec<_> = widget
            .observe_controllers()
            .iter::<glib::Object>()
            .filter_map(|c| c.ok()?.downcast::<gtk::EventControllerScroll>().ok())
            .collect();
        for controller in scrolling {
            widget.remove_controller(&controller);
        }
    }
    let both = gtk::Box::new(gtk::Orientation::Vertical, 0);
    both.append(&top);
    both.append(&dragged);
    let row = adw::PreferencesRow::builder()
        .title(title)
        .activatable(false)
        .focusable(false)
        .child(&both)
        .build();
    (row, adjustment)
}
