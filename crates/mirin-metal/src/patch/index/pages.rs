//! Entries by id. Drivers count their nodes, so a screen's ids follow each
//! other: neighbours share a page, and a tree that comes or goes is written
//! in order instead of all over a table of thousands.

use rustc_hash::FxHashMap;

use super::Entry;
use crate::tree::NodeId;

/// Few enough that ids far apart cost little memory.
const PAGE: usize = 16;

#[derive(Default)]
pub(in crate::patch) struct Index {
    pages: FxHashMap<u64, Page>,
    /// Ids that are not numbers as a driver writes them.
    named: FxHashMap<NodeId, Entry>,
    len: usize,
}

#[derive(Default)]
struct Page {
    entries: Box<[Option<Entry>; PAGE]>,
    used: usize,
}

/// The number an id is the decimal writing of, as its page and place in it.
fn place(id: &str) -> Option<(u64, usize)> {
    let digits = id.as_bytes();
    if digits.is_empty() || digits.len() > 18 || (digits[0] == b'0' && digits.len() > 1) {
        return None;
    }
    let number = digits.iter().try_fold(0_u64, |number, digit| {
        digit
            .is_ascii_digit()
            .then(|| number * 10 + u64::from(digit - b'0'))
    })?;
    Some((number / PAGE as u64, (number % PAGE as u64) as usize))
}

impl Index {
    pub(in crate::patch) fn len(&self) -> usize {
        self.len
    }

    pub(in crate::patch) fn get(&self, id: &str) -> Option<&Entry> {
        match place(id) {
            Some((page, at)) => self.pages.get(&page)?.entries[at].as_ref(),
            None => self.named.get(id),
        }
    }

    pub(in crate::patch) fn get_mut(&mut self, id: &str) -> Option<&mut Entry> {
        match place(id) {
            Some((page, at)) => self.pages.get_mut(&page)?.entries[at].as_mut(),
            None => self.named.get_mut(id),
        }
    }

    /// The entry the id had, if it was here.
    pub(in crate::patch) fn insert(&mut self, id: &NodeId, entry: Entry) -> Option<Entry> {
        let old = match place(id) {
            Some((page, at)) => {
                let page = self.pages.entry(page).or_default();
                let old = page.entries[at].replace(entry);
                page.used += usize::from(old.is_none());
                old
            }
            None => self.named.insert(id.clone(), entry),
        };
        self.len += usize::from(old.is_none());
        old
    }

    pub(in crate::patch) fn remove(&mut self, id: &str) {
        let gone = match place(id) {
            Some((number, at)) => {
                let Some(page) = self.pages.get_mut(&number) else {
                    return;
                };
                let gone = page.entries[at].take();
                page.used -= usize::from(gone.is_some());
                if page.used == 0 {
                    self.pages.remove(&number);
                }
                gone
            }
            None => self.named.remove(id),
        };
        self.len -= usize::from(gone.is_some());
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use super::*;

    fn entry(own: u64) -> Entry {
        Entry {
            parent: None,
            offset: Cell::new(0),
            own,
            subtree: own,
            memo: Cell::new(None),
        }
    }

    #[test]
    fn ids_that_read_as_one_number_are_not_one_id() {
        let ids = [
            "0",
            "00",
            "7",
            "07",
            "+7",
            " 7",
            "7 ",
            "",
            "r7",
            "-7",
            "16",
            "160",
            "999999999999999999",
            "9999999999999999999999999",
            "٧",
        ];
        let mut index = Index::default();
        for (own, id) in ids.iter().enumerate() {
            assert!(index
                .insert(&NodeId::from(*id), entry(own as u64))
                .is_none());
        }
        assert_eq!(index.len(), ids.len());
        for (own, id) in ids.iter().enumerate() {
            assert_eq!(index.get(id).map(|entry| entry.own), Some(own as u64));
            assert!(index.insert(&NodeId::from(*id), entry(0)).is_some(), "{id}");
        }
        for id in ids {
            index.remove(id);
            index.remove(id);
            assert!(index.get(id).is_none() && index.get_mut(id).is_none());
        }
        assert_eq!(index.len(), 0);
        assert!(index.pages.is_empty());
    }
}
