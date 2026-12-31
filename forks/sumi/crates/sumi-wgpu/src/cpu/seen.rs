//! mirin: primitives as their bytes, hashed once, for sets asked many times
//! (`moves::sort`).

use crate::wgpu_damage::bytes_of;
use collections::{FxHashSet, FxHasher};
use std::hash::{Hash, Hasher};

/// A primitive's bytes, hashed once for the sets `sort` asks.
#[derive(Clone, Copy)]
pub(super) struct Seen<'a> {
    hash: u64,
    bytes: &'a [u8],
}

impl<'a> Seen<'a> {
    pub(super) fn of<T>(primitive: &'a T) -> Self {
        let bytes = bytes_of(std::slice::from_ref(primitive));
        let mut hasher = FxHasher::default();
        hasher.write(bytes);
        Self {
            hash: hasher.finish(),
            bytes,
        }
    }
}

impl PartialEq for Seen<'_> {
    fn eq(&self, other: &Self) -> bool {
        self.hash == other.hash && self.bytes == other.bytes
    }
}

impl Eq for Seen<'_> {}

impl Hash for Seen<'_> {
    fn hash<H: Hasher>(&self, state: &mut H) {
        state.write_u64(self.hash);
    }
}

pub(super) fn set_of<'a>(seen: impl Iterator<Item = Seen<'a>>, most: usize) -> FxHashSet<Seen<'a>> {
    let mut set = FxHashSet::with_capacity_and_hasher(most, Default::default());
    set.extend(seen);
    set
}
