use crate::Window;
use crate::words::t;
use adw::prelude::*;
use gtk::glib;
use hubclip_core::local::{Language, Preferences, Request};
use std::rc::Rc;

const LANGUAGES: [Language; 3] = [Language::System, Language::Chinese, Language::English];

pub fn show(window: &Rc<Window>) {
    let now = window.preferences();
    let number = |title, subtitle: &str, low, high, step, value| {
        let row = adw::SpinRow::with_range(low, high, step);
        row.set_title(title);
        row.set_subtitle(subtitle);
        row.set_value(value);
        // Applied when done, so passing a low number deletes nothing.
        row.set_update_policy(gtk::SpinButtonUpdatePolicy::IfValid);
        row
    };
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
    let clear = t(
        "Little shows through without a blur extension.",
        "没有模糊扩展时，建议调低。",
    );
    let transparency = number(
        t("Transparency (%)", "透明度（%）"),
        clear,
        0.0,
        100.0,
        5.0,
        (now.transparency * 100.0).round(),
    );
    let limit = number(
        t("Keep", "保留条数"),
        t("Pinned items always stay.", "固定的内容不会清掉。"),
        5.0,
        200.0,
        5.0,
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
    let forget = adw::ButtonRow::builder()
        .title(t("Clear All but Pinned", "清空（保留固定的）"))
        .build();
    forget.add_css_class("destructive-action");

    let look = adw::PreferencesGroup::builder()
        .title(t("Appearance", "外观"))
        .build();
    look.add(&transparency);
    look.add(&language);
    let clips = adw::PreferencesGroup::builder()
        .title(t("Clipboard", "剪贴板"))
        .build();
    clips.add(&limit);
    clips.add(&private);
    clips.add(&forget);
    let page = adw::PreferencesPage::new();
    page.add(&look);
    page.add(&clips);
    let dialog = adw::PreferencesDialog::builder()
        .title(t("Settings", "设置"))
        .content_width(460)
        .build();
    dialog.add(&page);

    let me = window.clone();
    transparency.connect_value_notify(move |row| me.set_tint(row.value() / 100.0));
    let me = window.clone();
    forget.connect_activated(move |_| {
        me.send(Request::Clear);
        me.toast(t("Cleared", "已清空"));
    });
    // Saved once, on closing.
    let me = window.clone();
    dialog.connect_closed(move |_| {
        let wanted = Preferences {
            limit: limit.value() as usize,
            transparency: transparency.value() / 100.0,
            skips_private: private.is_active(),
            language: LANGUAGES[language.selected() as usize % LANGUAGES.len()],
        };
        if wanted != me.preferences() {
            let me = me.clone();
            glib::spawn_future_local(async move { me.request(Request::Prefer(wanted)).await });
        }
    });
    dialog.present(Some(&window.window));
}
