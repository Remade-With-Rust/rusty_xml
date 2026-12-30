//! Duplicate attributes, for both parsers (#21, #25, #71). A short tag is
//! checked by a pairwise scan of the attributes already accepted; a tag past
//! [`ATTR_SCAN_MAX`] goes through [`WideSeen`], so 100,000 attributes cost a
//! hash each instead of a scan each.

use std::collections::hash_map::{Entry, HashMap};
use std::hash::{BuildHasher, Hash};

/// Up to this many accepted attributes the pairwise scan is cheaper than any
/// set; past it, it is quadratic. One value for both parsers.
pub const ATTR_SCAN_MAX: usize = 32;

/// Keyed hashes of the attribute keys seen on one wide tag, each with the
/// position of the first attribute that had it. It holds hashes, not keys, so
/// it borrows nothing from the attribute list the caller keeps growing; two
/// keys can share a hash, so a hit is only a "maybe". The caller confirms it
/// against the one attribute at that position, and scans the list only when
/// that attribute turns out to be a different key (a real collision).
/// Confirming every hit by a scan made a name repeated n times after n others
/// quadratic: 2.3 s for a 549 KB HTML tag (#112). Names are attacker-chosen,
/// so the map keeps the standard library's keyed hasher.
pub struct WideSeen(HashMap<u64, usize>);

impl WideSeen {
    pub fn with_capacity(n: usize) -> Self {
        WideSeen(HashMap::with_capacity(n))
    }

    /// Record `key`; `false` when its hash was already present. Kept because
    /// the parser crates up to 0.11.3 call it and accept a newer core; new
    /// code uses [`WideSeen::first_at`] or [`WideSeen::repeats`].
    #[inline]
    pub fn insert<K: Hash>(&mut self, key: K) -> bool {
        self.first_at(key, 0).is_none()
    }

    /// Record `key` for the attribute at `at`. `Some(first)` when its hash was
    /// already present, from the attribute at `first`.
    #[inline]
    pub fn first_at<K: Hash>(&mut self, key: K, at: usize) -> Option<usize> {
        let h = self.0.hasher().hash_one(key);
        match self.0.entry(h) {
            Entry::Occupied(e) => Some(*e.get()),
            Entry::Vacant(e) => {
                e.insert(at);
                None
            }
        }
    }

    /// Is `key`, recorded for the attribute at `at`, a repeat of an earlier
    /// attribute? `is(i)` says whether the attribute at `i` has the key.
    #[inline]
    pub fn repeats<K: Hash>(&mut self, key: K, at: usize, is: impl Fn(usize) -> bool) -> bool {
        match self.first_at(key, at) {
            None => false,
            Some(first) => is(first) || (0..at).any(is),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_repeat_is_confirmed_at_its_first_position() {
        let keys = ["a", "b", "a", "a"];
        let mut seen = WideSeen::with_capacity(4);
        let probes = std::cell::Cell::new(0);
        let got: Vec<bool> = (0..keys.len())
            .map(|i| {
                seen.repeats(keys[i], i, |j| {
                    probes.set(probes.get() + 1);
                    keys[j] == keys[i]
                })
            })
            .collect();
        assert_eq!(got, [false, false, true, true]);
        assert_eq!(probes.get(), 2, "one probe per repeat, no scan");
    }

    /// A hash shared by different keys (forced here by a key that hashes to
    /// nothing) falls back to the scan.
    #[test]
    fn a_collision_falls_back_to_the_scan() {
        let keys = ["a", "b", "b"];
        let mut seen = WideSeen::with_capacity(3);
        let got: Vec<bool> = (0..3)
            .map(|i| seen.repeats((), i, |j| keys[j] == keys[i]))
            .collect();
        assert_eq!(got, [false, false, true]);
    }
}
