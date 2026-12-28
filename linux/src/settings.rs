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
    let solid = t(
        "100 is solid, 0 is clear. Without a blur extension, higher is easier to read.",
        "100 完全不透明，0 完全透明。没有模糊扩展时，建议调高。",
    );
    let opacity = number(
        t("Opacity (%)", "不透明度（%）"),
        solid,
        0.0,
        100.0,
        5.0,
        ((1.0 - now.transparency) * 100.0).round(),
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
    look.add(&opacity);
    look.add(&language);
    let clips = adw::PreferencesGroup::builder()
        .title(t("Clipboard", "剪贴板"))
        .build();
    clips.add(&limit);
    clips.add(&private);
    clips.add(&forget_row);
    let page = adw::PreferencesPage::new();
    page.add(&look);
    page.add(&clips);
    if window.update_words().is_some() {
        let updates = adw::PreferencesGroup::builder()
            .title(t("Updates", "更新"))
            .build();
        updates.add(&automatic);
        updates.add(&version);
        page.add(&updates);
    }
    let dialog = adw::PreferencesDialog::builder()
        .title(t("Settings", "设置"))
        .content_width(460)
        .build();
    dialog.add(&page);

    let me = window.clone();
    opacity.connect_value_notify(move |row| me.set_tint(1.0 - row.value() / 100.0));
    let me = window.clone();
    forget.connect_clicked(move |_| {
        me.send(Request::Clear);
        me.toast(t("Cleared", "已清空"));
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
            limit: limit.value() as usize,
            transparency: (100.0 - opacity.value()) / 100.0,
            skips_private: private.is_active(),
            updates: automatic.is_active(),
            language: LANGUAGES[language.selected() as usize % LANGUAGES.len()],
        };
        if wanted != me.preferences() {
            let me = me.clone();
            glib::spawn_future_local(async move { me.request(Request::Prefer(wanted)).await });
        }
    });
    dialog.present(Some(&window.window));
}
