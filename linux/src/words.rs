//! English, or Simplified Chinese where the desktop is in Chinese.
use hubclip_core::local::Language;
use std::sync::atomic::{AtomicBool, Ordering};

static CHINESE: AtomicBool = AtomicBool::new(false);

/// Set before a window is built; an open one keeps its language.
pub fn speak(language: Language) {
    let chinese = match language {
        Language::Chinese => true,
        Language::English => false,
        Language::System => gtk::glib::language_names()
            .first()
            .is_some_and(|l| l.starts_with("zh")),
    };
    CHINESE.store(chinese, Ordering::Relaxed);
}

pub fn chinese() -> bool {
    CHINESE.load(Ordering::Relaxed)
}

pub fn t(english: &'static str, chinese_text: &'static str) -> &'static str {
    if chinese() { chinese_text } else { english }
}

pub fn ago(seconds: u64) -> String {
    let (n, english, chinese_text) = match seconds {
        0..60 => return t("just now", "刚刚").into(),
        60..3600 => (seconds / 60, "min ago", "分钟前"),
        3600..86400 => (seconds / 3600, "h ago", "小时前"),
        _ => (seconds / 86400, "d ago", "天前"),
    };
    format!("{n} {}", t(english, chinese_text))
}
