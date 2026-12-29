//! The computers this one shares its clipboard with.
//!
//! `clipboard-key` and `peer` in the settings are the one linked last, as in
//! versions that knew no other. `other-links` keeps those from before, such as
//! the other system of a computer that starts either of two.
use crate::config;
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs;
use std::io::ErrorKind;
use std::net::IpAddr;
use std::path::Path;
use zeroize::Zeroizing;

pub(crate) const FILE: &str = "other-links";
/// Besides the one linked last.
pub(crate) const MOST: usize = 3;

/// Tells links apart in the history without giving away the key.
pub(crate) type Id = String;

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Link {
    /// What the other computer calls itself. Links from older versions lack it.
    #[serde(default)]
    pub(crate) name: Option<String>,
    /// Where to call it. Without this it calls.
    #[serde(default)]
    pub(crate) peer: Option<String>,
    pub(crate) key: [u8; 32],
}

impl Link {
    pub(crate) fn id(&self) -> Id {
        id(&self.key)
    }

    /// An address says little: two systems of one computer share it.
    fn same_computer(&self, other: &Self) -> bool {
        match (&self.name, &other.name) {
            (Some(name), Some(other)) => name == other,
            _ => self.peer.as_ref().is_some_and(|peer| {
                peer.parse::<IpAddr>().is_err() && Some(peer) == other.peer.as_ref()
            }),
        }
    }
}

pub(crate) fn id(key: &[u8; 32]) -> Id {
    let hash = Sha256::new()
        .chain_update(b"hubclip link")
        .chain_update(key)
        .finalize();
    hash[..8].iter().map(|b| format!("{b:02x}")).collect()
}

#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Links {
    /// The name of the one linked last, and the key it belongs to: another
    /// version may have linked again without writing here.
    last: Option<(String, Id)>,
    pub(crate) others: Vec<Link>,
}

impl Links {
    pub(crate) fn load(dir: &Path) -> Result<Self> {
        let text = match fs::read(dir.join(FILE)) {
            Ok(text) => Zeroizing::new(text),
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(Self::default()),
            Err(e) => return Err(e.into()),
        };
        // The error of the parser could show a part of a key.
        serde_json::from_slice(&text)
            .ok()
            .context("the list of other linked computers is damaged")
    }

    pub(crate) fn save(&self, path: &Path) -> Result<()> {
        config::write_private(path, &Zeroizing::new(serde_json::to_vec(self)?))
    }

    /// Makes room for a `new` link and keeps `old`, the last one until now,
    /// unless both are to the same computer.
    pub(crate) fn add(&mut self, old: Option<Link>, new: &Link) {
        if let Some(mut old) = old {
            old.name = self
                .last
                .take()
                .and_then(|(name, id)| (id == old.id()).then_some(name));
            self.others.insert(0, old);
        }
        self.others
            .retain(|link| link.key != new.key && !link.same_computer(new));
        self.others.truncate(MOST);
        self.last = new.name.clone().map(|name| (name, new.id()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn link(name: Option<&str>, peer: Option<&str>, key: u8) -> Link {
        Link {
            name: name.map(Into::into),
            peer: peer.map(Into::into),
            key: [key; 32],
        }
    }

    fn keys(links: &Links) -> Vec<u8> {
        links.others.iter().map(|link| link.key[0]).collect()
    }

    #[test]
    fn a_second_computer_is_added_and_the_same_one_replaced() {
        let mut links = Links::default();
        // Linked by an older version, which wrote no name.
        let ubuntu = link(None, Some("cedar.local"), 1);
        let windows = link(Some("PINE"), Some("pine.local"), 2);
        links.add(Some(ubuntu), &windows);
        assert_eq!(keys(&links), [1]);

        let again = link(Some("PINE"), None, 3);
        links.add(Some(windows), &again);
        assert_eq!(keys(&links), [1]);

        let ubuntu = link(Some("cedar"), Some("cedar.local"), 4);
        links.add(Some(again), &ubuntu);
        assert_eq!(keys(&links), [3]);
        assert_eq!(links.others[0].name.as_deref(), Some("PINE"));
    }

    #[test]
    fn two_systems_at_one_address_are_two_computers() {
        let mut links = Links::default();
        let address = Some("192.0.2.7");
        links.add(
            Some(link(None, address, 1)),
            &link(Some("PINE"), address, 2),
        );
        assert_eq!(keys(&links), [1]);
    }

    #[test]
    fn keeps_only_the_latest() {
        let mut links = Links::default();
        for key in 1..9 {
            let named = |key: u8| link(Some(&format!("PC {key}")), None, key);
            links.add(Some(named(key)), &named(key + 1));
        }
        assert_eq!(keys(&links), [8, 7, 6]);
    }

    #[test]
    fn a_name_is_not_given_to_a_key_it_does_not_belong_to() {
        let mut links = Links::default();
        links.add(None, &link(Some("PINE"), None, 1));
        links.add(Some(link(None, None, 5)), &link(Some("CEDAR"), None, 2));
        assert_eq!(links.others[0].name, None);
    }

    #[test]
    fn is_read_back_and_damage_shows_no_key() {
        let dir = tempfile::tempdir().unwrap();
        assert!(Links::load(dir.path()).unwrap().others.is_empty());
        let mut links = Links::default();
        links.add(
            Some(link(None, Some("cedar.local"), 1)),
            &link(Some("PINE"), None, 2),
        );
        links.save(&dir.path().join(FILE)).unwrap();
        assert!(Links::load(dir.path()).unwrap() == links);
        fs::write(dir.path().join(FILE), "{\"others\": [\"secret\"]}").unwrap();
        let error = Links::load(dir.path()).err().unwrap();
        assert!(!format!("{error:#}").contains("secret"));
    }
}
