use super::{MonitorChange, set};
use crate::config::MonitorConfig;
use anyhow::{Result, bail};
use toml_edit::{ArrayOfTables, DocumentMut, InlineTable, Item, Table, TableLike, Value};

pub(super) fn edit(
    doc: &mut DocumentMut,
    monitors: &[MonitorConfig],
    change: MonitorChange<'_>,
) -> Result<()> {
    let saved;
    let identity = match change {
        MonitorChange::Save(monitor) => {
            saved = monitor.identity();
            &saved
        }
        MonitorChange::Replace(identity, _)
        | MonitorChange::Enable(identity, _)
        | MonitorChange::Remove(identity) => identity,
    };
    let index = monitors.iter().position(|m| &m.identity() == identity);
    if index.is_none() && !matches!(change, MonitorChange::Save(_)) {
        bail!("no saved monitor has that identity");
    }

    let array = doc
        .entry("monitor")
        .or_insert_with(|| Item::ArrayOfTables(ArrayOfTables::new()));
    if let Some(index) = index {
        if matches!(change, MonitorChange::Remove(_)) {
            if monitors.len() == 1 {
                doc.remove("monitor");
            } else if let Some(tables) = array.as_array_of_tables_mut() {
                tables.remove(index);
            } else {
                array.as_array_mut().unwrap().remove(index);
            }
        } else {
            let entry: &mut dyn TableLike = match array {
                Item::ArrayOfTables(tables) => tables.get_mut(index).unwrap(),
                _ => array
                    .as_array_mut()
                    .and_then(|array| array.get_mut(index))
                    .and_then(Value::as_inline_table_mut)
                    .unwrap(),
            };
            let old = &monitors[index];
            let (enabled, input) = match change {
                MonitorChange::Save(monitor) => (monitor.enabled, monitor.input),
                MonitorChange::Replace(_, monitor) => {
                    if old.maker != monitor.maker {
                        set(entry, "maker", monitor.maker.clone());
                    }
                    if old.model != monitor.model {
                        set(entry, "model", i64::from(monitor.model));
                    }
                    if old.serial != monitor.serial {
                        set(entry, "serial", i64::from(monitor.serial));
                    }
                    for (key, before, after) in [
                        ("serial_text", &old.serial_text, &monitor.serial_text),
                        ("name", &old.name, &monitor.name),
                    ] {
                        if before != after {
                            if let Some(value) = after {
                                set(entry, key, value.clone());
                            } else {
                                entry.remove(key);
                            }
                        }
                    }
                    (monitor.enabled, monitor.input)
                }
                MonitorChange::Enable(_, enabled) => (enabled, old.input),
                MonitorChange::Remove(_) => unreachable!(),
            };
            if old.enabled != enabled {
                set(entry, "enabled", enabled);
            }
            if old.input != input {
                set(entry, "input", i64::from(input));
            }
        }
    } else if let MonitorChange::Save(monitor) = change {
        if let Some(tables) = array.as_array_of_tables_mut() {
            let mut table = Table::new();
            // Keep a new entry after the existing ones even if other sections intervene.
            table.set_position(tables.iter().last().and_then(Table::position));
            fill(&mut table, monitor);
            tables.push(table);
        } else {
            let mut table = InlineTable::new();
            fill(&mut table, monitor);
            array.as_array_mut().unwrap().push(table);
        }
    }
    Ok(())
}

fn fill(table: &mut dyn TableLike, monitor: &MonitorConfig) {
    set(table, "maker", monitor.maker.clone());
    set(table, "model", i64::from(monitor.model));
    set(table, "serial", i64::from(monitor.serial));
    for (key, value) in [
        ("serial_text", &monitor.serial_text),
        ("name", &monitor.name),
    ] {
        if let Some(value) = value {
            set(table, key, value.clone());
        }
    }
    set(table, "input", i64::from(monitor.input));
    if !monitor.enabled {
        set(table, "enabled", false);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config;
    use crate::settings::{Changes, apply_in};
    use std::fs;

    const FIRST: &str = "[[monitor]] # first\nmaker = 'XYZ'\nmodel = 0x0003\nserial = 1_234\nserial_text = 'Unit one'\nname = 'Mock display'\ninput = 0x0_F # port\n";
    const SECOND: &str = "\n[[monitor]] # second\nmaker = 'ABC'\nmodel = 4\nserial = 0\ninput = 17";

    #[test]
    fn old_settings_keep_their_defaults_and_every_byte() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        let original = "# settings\r\n[tv]\r\nhost = 'screen.example'\r\nhdmi = 0x02";
        fs::write(&path, original).unwrap();
        let config = config::load_in(dir.path()).unwrap();
        assert!(config.monitors.is_empty());
        assert!(config.tv.enabled);
        assert_eq!(config.tv.hdmi, 2);
        apply_in(dir.path(), Changes::default()).unwrap();
        assert_eq!(fs::read_to_string(path).unwrap(), original);
    }

    #[test]
    fn saving_a_monitor_adds_or_updates_only_that_entry() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        let original = format!("{FIRST}{SECOND}").replace('\n', "\r\n");
        fs::write(&path, &original).unwrap();
        let apply = |change: MonitorChange<'_>| {
            apply_in(
                dir.path(),
                Changes {
                    monitor: Some(change),
                    ..Changes::default()
                },
            )
            .unwrap()
        };
        let initial = config::load_in(dir.path()).unwrap();
        let mut monitor = initial.monitors[0].clone();
        assert!(monitor.enabled);

        monitor.input = 0x1b;
        apply(MonitorChange::Save(&monitor));
        let changed = original.replace("0x0_F", "27");
        assert_eq!(fs::read_to_string(&path).unwrap(), changed);

        let identity = monitor.identity();
        apply(MonitorChange::Enable(&identity, false));
        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            changed.replace("# port\r\n", "# port\r\nenabled = false\r\n")
        );
        let config = config::load_in(dir.path()).unwrap();
        assert!(!config.monitors[0].enabled);
        assert_eq!(config.monitors[1], initial.monitors[1]);

        apply(MonitorChange::Enable(&identity, true));
        assert!(config::load_in(dir.path()).unwrap().monitors[0].enabled);
        apply(MonitorChange::Remove(&identity));
        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            SECOND.replace('\n', "\r\n")
        );
        apply(MonitorChange::Remove(&config.monitors[1].identity()));
        assert_eq!(fs::read_to_string(&path).unwrap(), "");
        assert!(
            apply_in(
                dir.path(),
                Changes {
                    monitor: Some(MonitorChange::Enable(&identity, true)),
                    ..Changes::default()
                }
            )
            .is_err()
        );
        assert!(
            apply_in(
                dir.path(),
                Changes {
                    monitor: Some(MonitorChange::Remove(&identity)),
                    ..Changes::default()
                }
            )
            .is_err()
        );

        apply(MonitorChange::Save(&monitor));
        assert!(
            fs::read_to_string(&path)
                .unwrap()
                .starts_with("[[monitor]]")
        );
        assert_eq!(config::load_in(dir.path()).unwrap().monitors, [monitor]);
    }

    #[test]
    fn hand_written_inline_monitor_arrays_can_be_updated_and_extended() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        let original = "monitor = [{ maker = 'XYZ', model = 0x03, serial = 123, input = 0x0f }] # keep\n\n[clipboard]\nsync = false\n";
        fs::write(&path, original).unwrap();
        let first = config::load_in(dir.path()).unwrap().monitors.remove(0);
        let apply = |change: MonitorChange<'_>| {
            apply_in(
                dir.path(),
                Changes {
                    monitor: Some(change),
                    ..Changes::default()
                },
            )
            .unwrap()
        };
        let changed = MonitorConfig {
            input: 0x11,
            ..first.clone()
        };
        apply(MonitorChange::Save(&changed));
        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            original.replace("0x0f", "17")
        );
        let second = MonitorConfig {
            serial: 456,
            ..first.clone()
        };
        apply(MonitorChange::Save(&second));
        assert_eq!(
            config::load_in(dir.path()).unwrap().monitors,
            [changed, second.clone()]
        );
        apply(MonitorChange::Remove(&first.identity()));
        assert_eq!(
            config::load_in(dir.path()).unwrap().monitors,
            std::slice::from_ref(&second)
        );
        apply(MonitorChange::Remove(&second.identity()));
        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            "\n[clipboard]\nsync = false\n"
        );
    }

    #[test]
    fn duplicate_identities_invalid_makers_unknown_keys_and_wide_inputs_are_refused() {
        let duplicate = format!("{FIRST}{}", FIRST.replace("0x0_F", "17"));
        let error = config::parse(&duplicate).err().unwrap();
        assert!(
            error
                .to_string()
                .contains("monitor entries 1 and 2 have the same identity")
        );
        for invalid in [
            FIRST.replace("XYZ", "XyZ"),
            FIRST.replace("XYZ", "ABCD"),
            FIRST.replace("0x0_F", "256"),
            format!("{FIRST}unknown = true\n"),
        ] {
            assert!(config::parse(&invalid).is_err());
        }
    }
}
