//! mirin: hashes a node's slot with one multiplication. The slots come from the tree's own slot map, so no hash that
//! holds against chosen keys is needed.
use core::hash::{BuildHasherDefault, Hasher};

/// A sparse map by node, with the cheap hash
pub(crate) type SecondaryMap<K, V> = slotmap::SparseSecondaryMap<K, V, BuildHasherDefault<SlotHasher>>;

/// Spreads a slot's number over the high and the low bits
#[derive(Default)]
pub(crate) struct SlotHasher(u64);

impl Hasher for SlotHasher {
    fn finish(&self) -> u64 {
        self.0
    }

    fn write(&mut self, bytes: &[u8]) {
        for byte in bytes {
            self.write_u32(u32::from(*byte));
        }
    }

    fn write_u32(&mut self, slot: u32) {
        self.0 = (self.0.rotate_left(5) ^ u64::from(slot)).wrapping_mul(0x9E37_79B9_7F4A_7C15).rotate_left(26);
    }
}
