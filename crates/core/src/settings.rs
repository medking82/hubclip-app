//! Edits the settings people may also keep by hand.
use crate::{config, hub::Model, monitor::Identity};
use anyhow::{Context, Result};
use std::fs;
use std::io::ErrorKind;
use std::path::Path;
use std::sync::Mutex;
use toml_edit::{DocumentMut, Item, Table, TableLike, Value};

mod monitors;

pub enum MonitorChange<'a> {
    Save(&'a config::MonitorConfig),
    Replace(&'a Identity, &'a config::MonitorConfig),
    Enable(&'a Identity, bool),
    Remove(&'a Identity),
}

/// Omitted fields keep their current settings.
#[derive(Default)]
pub struct Changes<'a> {
    pub tv_host: Option<&'a str>,
    /// Without this another host loses the name of the earlier one.
    pub tv_name: Option<&'a str>,
    pub tv_hdmi: Option<u8>,
    pub tv_enabled: Option<bool>,
    pub remove_tv: bool,
    pub monitor: Option<MonitorChange<'a>>,
    pub hub: Option<&'a Model>,
    /// A learned default still needs a record that the user accepted it.
    pub record_hub: bool,
    /// Use `Some(None)` to wait for the peer to connect to this computer.
    pub clipboard_peer: Option<Option<&'a str>>,
    pub clipboard_sync: Option<bool>,
}

/// Applies a batch to the usual settings folder.
pub fn apply(changes: Changes<'_>) -> Result<()> {
    apply_in(&config::dir()?, changes)
}

/// Applies a batch to a given folder, validating both the old and new settings.
pub fn apply_in(dir: &Path, changes: Changes<'_>) -> Result<()> {
    // Two callers in this process must not edit the same old copy.
    static WRITE: Mutex<()> = Mutex::new(());
    let _guard = WRITE.lock().unwrap_or_else(|e| e.into_inner());
    let path = dir.join("config.toml");
    edit(&path, changes).with_context(|| format!("updating {}", path.display()))
}

fn edit(path: &Path, changes: Changes<'_>) -> Result<()> {
    let (target, original) = match fs::symlink_metadata(path) {
        Ok(info) => {
            // Replacing the named file directly would replace the link itself.
            let target = if info.is_symlink() {
                fs::canonicalize(path).context("finding the settings link target")?
            } else {
                path.to_owned()
            };
            let text = fs::read_to_string(&target).context("reading the current settings")?;
            (target, text)
        }
        Err(e) if e.kind() == ErrorKind::NotFound => (path.to_owned(), String::new()),
        Err(e) => return Err(e).context("finding the current settings"),
    };
    let current = config::parse(&original).context("the current settings are invalid")?;
    let mut doc: DocumentMut = original.parse()?;
    let before = doc.to_string();

    let host = changes.tv_host.unwrap_or(&current.tv.host);
    let hdmi = changes.tv_hdmi.unwrap_or(current.tv.hdmi);
    let enabled = changes.tv_enabled.unwrap_or(current.tv.enabled);
    let kept = current
        .tv
        .name
        .as_deref()
        .filter(|_| host == current.tv.host);
    let name = changes.tv_name.or(kept);
    if changes.remove_tv {
        doc.remove("tv");
    } else if host != current.tv.host
        || hdmi != current.tv.hdmi
        || enabled != current.tv.enabled
        || name != current.tv.name.as_deref()
    {
        let had_tv = doc.contains_key("tv");
        let tv = section(&mut doc, "tv");
        if !had_tv || host != current.tv.host {
            set(tv, "host", host.to_owned());
        }
        if !had_tv || hdmi != current.tv.hdmi {
            set(tv, "hdmi", i64::from(hdmi));
        }
        if !had_tv || enabled != current.tv.enabled {
            set(tv, "enabled", enabled);
        }
        if name != current.tv.name.as_deref() {
            if let Some(name) = name {
                set(tv, "name", name.to_owned());
            } else {
                tv.remove("name");
            }
        }
    }

    if let Some(hub) = changes.hub {
        edit_hub(&mut doc, &current.hub, hub, changes.record_hub);
    }

    let peer = changes
        .clipboard_peer
        .unwrap_or(current.clipboard.peer.as_deref());
    let sync = changes.clipboard_sync.unwrap_or(current.clipboard.sync);
    if peer != current.clipboard.peer.as_deref() || sync != current.clipboard.sync {
        let clipboard = section(&mut doc, "clipboard");
        if peer != current.clipboard.peer.as_deref() {
            if let Some(peer) = peer {
                set(clipboard, "peer", peer.to_owned());
            } else {
                clipboard.remove("peer");
            }
        }
        if sync != current.clipboard.sync {
            set(clipboard, "sync", sync);
        }
    }

    if let Some(change) = changes.monitor {
        monitors::edit(&mut doc, &current.monitors, change)?;
    }

    let mut updated = doc.to_string();
    if updated == before {
        return Ok(());
    }
    // toml_edit renders LF and gives the last entry a newline.
    if !original.is_empty() && !original.ends_with('\n') && updated.ends_with('\n') {
        updated.pop();
    }
    if original.contains("\r\n") && !original.replace("\r\n", "").contains('\n') {
        updated = updated.replace('\n', "\r\n");
    }
    config::parse(&updated).context("the new settings are invalid")?;
    config::private_dir(
        target
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new(".")),
    )?;
    config::write_private(&target, updated.as_bytes()).context("writing the settings")
}

fn section<'a>(doc: &'a mut DocumentMut, name: &str) -> &'a mut dyn TableLike {
    doc.entry(name)
        .or_insert(Item::Table(Table::new()))
        .as_table_like_mut()
        .expect("the settings parser has already checked the section type")
}

fn set(table: &mut dyn TableLike, key: &str, value: impl Into<Value>) {
    let mut value = value.into();
    if let Some(old) = table.get_mut(key).and_then(Item::as_value_mut) {
        *value.decor_mut() = old.decor().clone();
        *old = value;
    } else {
        table.insert(key, Item::Value(value));
    }
}

fn edit_hub(doc: &mut DocumentMut, current: &Model, hub: &Model, record: bool) {
    let had_hub = doc.contains_key("hub");
    if hub == current && (!record || had_hub) {
        return;
    }
    let table = section(doc, "hub");
    if !had_hub || hub.vendor != current.vendor {
        set(table, "vendor", i64::from(hub.vendor));
    }
    if !had_hub || hub.hub_products != current.hub_products {
        if let Some(products) = table.get_mut("hub_products").and_then(Item::as_array_mut) {
            while products.len() > hub.hub_products.len() {
                products.remove(products.len() - 1);
            }
            for (i, &product) in hub.hub_products.iter().enumerate() {
                let product = i64::from(product);
                match products.get(i) {
                    None => products.push(product),
                    Some(old) if old.as_integer() != Some(product) => {
                        products.replace(i, product);
                    }
                    _ => {}
                }
            }
        } else {
            let products: toml_edit::Array =
                hub.hub_products.iter().copied().map(i64::from).collect();
            set(table, "hub_products", products);
        }
    }
    if !had_hub || hub.hub_version != current.hub_version {
        set(table, "hub_version", i64::from(hub.hub_version));
    }
    for (key, old, new) in [
        ("link_product", current.link_product, hub.link_product),
        ("link_vendor", current.link_vendor, hub.link_vendor),
    ] {
        // An explicit same-vendor link agrees with the default.
        if key == "link_vendor" && new.is_none() && old == Some(hub.vendor) {
            continue;
        }
        if !had_hub || old != new {
            if let Some(new) = new {
                set(table, key, i64::from(new));
            } else {
                table.remove(key);
            }
        }
    }
    if hub.replug_counts != current.replug_counts || (!had_hub && hub.replug_counts) {
        set(table, "replug_counts", hub.replug_counts);
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_tvs_name_stays_with_its_address_and_is_optional() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        let old = "[tv]\nhost = \"192.0.2.10\"\nhdmi = 1\n";
        fs::write(&path, old).unwrap();
        let name = || {
            config::parse(&fs::read_to_string(&path).unwrap())
                .unwrap()
                .tv
                .name
        };
        let apply = |tv_host, tv_name, tv_hdmi| {
            let changes = Changes {
                tv_host,
                tv_name,
                tv_hdmi,
                ..Changes::default()
            };
            apply_in(dir.path(), changes).unwrap();
        };
        assert_eq!(name(), None);
        apply(Some("192.0.2.10"), None, Some(1));
        assert_eq!(fs::read_to_string(&path).unwrap(), old);
        apply(Some("192.0.2.10"), Some("Den \"TV\""), None);
        assert_eq!(name().as_deref(), Some("Den \"TV\""));
        apply(None, None, Some(2));
        assert_eq!(name().as_deref(), Some("Den \"TV\""));
        apply(Some("192.0.2.11"), None, None);
        assert_eq!(name(), None);
    }

    use super::*;

    #[test]
    fn edits_a_batch_and_keeps_section_order_comments_and_handwritten_values() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        let original = concat!(
            "# My settings\n[clipboard] # shared\npeer = 'desk.local' # keep this\n",
            "\n[hub]\nvendor = 0x05e3\nhub_products = [0x0610, 0x0625]\n",
            "hub_version = 0x6604\nlink_product = 0x0627\n",
            "\n[tv] # screen\n  hdmi  = 0x02 # input\nhost = '192.0.2.10'\n",
            "# End\n",
        );
        fs::write(&path, original).unwrap();
        apply_in(
            dir.path(),
            Changes {
                tv_hdmi: Some(3),
                hub: Some(&Model::default()),
                clipboard_sync: Some(false),
                ..Changes::default()
            },
        )
        .unwrap();
        assert_eq!(
            fs::read_to_string(path).unwrap(),
            original
                .replace("0x02 # input", "3 # input")
                .replace("# keep this\n", "# keep this\nsync = false\n")
        );
    }

    #[test]
    fn creates_a_missing_file_and_uses_the_default_hub_without_a_section() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("settings");
        let path = folder.join("config.toml");
        apply_in(
            &folder,
            Changes {
                hub: Some(&Model::default()),
                ..Changes::default()
            },
        )
        .unwrap();
        assert!(!path.exists());
        apply_in(
            &folder,
            Changes {
                tv_host: Some("192.0.2.11"),
                tv_hdmi: Some(2),
                tv_enabled: Some(true),
                clipboard_peer: Some(Some("desk.local")),
                hub: Some(&Model::default()),
                ..Changes::default()
            },
        )
        .unwrap();
        let text = fs::read_to_string(&path).unwrap();
        assert!(!text.contains("[hub]"));
        let c = config::parse(&text).unwrap();
        assert!(c.tv.enabled);
        assert_eq!((c.tv.host.as_str(), c.tv.hdmi), ("192.0.2.11", 2));
        assert_eq!(c.clipboard.peer.as_deref(), Some("desk.local"));
        assert_eq!(c.hub, Model::default());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(
                fs::metadata(path).unwrap().permissions().mode() & 0o777,
                0o600
            );
        }
    }

    #[test]
    fn a_bad_file_or_bad_update_leaves_the_original_bytes_alone() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        for original in ["[tv\n", "[tv]\nhost = '192.0.2.10'\nhdmi = 5\n"] {
            fs::write(&path, original).unwrap();
            let result = apply_in(
                dir.path(),
                Changes {
                    tv_hdmi: Some(2),
                    ..Changes::default()
                },
            );
            assert!(result.is_err());
            assert_eq!(fs::read_to_string(&path).unwrap(), original);
        }
        let original = "[clipboard]\nsync = true\n";
        fs::write(&path, original).unwrap();
        let result = apply_in(
            dir.path(),
            Changes {
                tv_hdmi: Some(5),
                clipboard_sync: Some(false),
                ..Changes::default()
            },
        );
        assert!(result.is_err());
        assert_eq!(fs::read_to_string(path).unwrap(), original);
    }

    #[test]
    fn writes_a_linkless_model_and_clears_the_peer_in_an_inline_table() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        fs::write(
            &path,
            "clipboard = { peer = 'desk.local', sync = false } # keep\n",
        )
        .unwrap();
        let hub = Model {
            link_product: None,
            replug_counts: true,
            ..Model::default()
        };
        apply_in(
            dir.path(),
            Changes {
                hub: Some(&hub),
                clipboard_peer: Some(None),
                ..Changes::default()
            },
        )
        .unwrap();
        let text = fs::read_to_string(path).unwrap();
        assert!(text.starts_with("clipboard = { sync = false } # keep\n"));
        let c = config::parse(&text).unwrap();
        assert_eq!(c.hub, hub);
        assert_eq!(c.clipboard.peer, None);
    }

    #[test]
    fn restores_the_default_hub_without_erasing_compatible_handwritten_entries() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        let original = concat!(
            "[hub] # by hand\n",
            "vendor = 0x05e3\n",
            "hub_products = [\n  0x0610, # first\n  0x1234, # second\n]\n",
            "hub_version = 0x6604\n",
            "link_vendor = 0x05e3 # same vendor\n",
            "replug_counts = true\n",
        );
        fs::write(&path, original).unwrap();
        apply_in(
            dir.path(),
            Changes {
                hub: Some(&Model::default()),
                ..Changes::default()
            },
        )
        .unwrap();
        let text = fs::read_to_string(&path).unwrap();
        assert_eq!(
            text,
            original.replace("0x1234", "1573").replace(
                "replug_counts = true\n",
                "replug_counts = false\nlink_product = 1575\n"
            )
        );
        let c = config::parse(&text).unwrap();
        assert_eq!(
            Model {
                link_vendor: None,
                ..c.hub
            },
            Model::default()
        );
    }

    #[cfg(unix)]
    #[test]
    fn writes_through_a_link_and_leaves_a_damaged_target_alone() {
        use std::os::unix::fs::symlink;

        let dir = tempfile::tempdir().unwrap();
        let link = dir.path().join("config.toml");
        let target = dir.path().join("settings.new");
        symlink("settings.new", &link).unwrap();
        let changes = || Changes {
            clipboard_sync: Some(false),
            ..Changes::default()
        };
        assert!(apply_in(dir.path(), changes()).is_err());
        assert!(!target.exists());
        fs::write(&target, "[clipboard\n").unwrap();
        assert!(apply_in(dir.path(), changes()).is_err());
        assert_eq!(fs::read_to_string(&target).unwrap(), "[clipboard\n");

        fs::write(&target, "[clipboard]\nsync = true\n").unwrap();
        apply_in(dir.path(), changes()).unwrap();
        assert_eq!(fs::read_link(link).unwrap(), Path::new("settings.new"));
        assert_eq!(
            fs::read_to_string(target).unwrap(),
            "[clipboard]\nsync = false\n"
        );
    }

    #[cfg(unix)]
    #[test]
    fn applying_the_same_settings_leaves_the_same_file_in_place() {
        use std::os::unix::fs::MetadataExt;

        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        let original = "[tv]\r\nhost = '192.0.2.10'\r\nhdmi = 0x02";
        fs::write(&path, original).unwrap();
        let inode = fs::metadata(&path).unwrap().ino();
        apply_in(
            dir.path(),
            Changes {
                tv_hdmi: Some(2),
                ..Changes::default()
            },
        )
        .unwrap();
        assert_eq!(fs::metadata(&path).unwrap().ino(), inode);
        assert_eq!(fs::read_to_string(&path).unwrap(), original);
        apply_in(
            dir.path(),
            Changes {
                tv_hdmi: Some(3),
                ..Changes::default()
            },
        )
        .unwrap();
        assert_eq!(
            fs::read_to_string(path).unwrap(),
            original.replace("0x02", "3")
        );
    }
}
