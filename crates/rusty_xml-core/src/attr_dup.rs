//! Duplicate attributes, for both parsers (#21, #25, #71). A short tag is
//! checked by a pairwise scan of the attributes already accepted; a tag past
//! [`ATTR_SCAN_MAX`] goes through [`WideSeen`], so 100,000 attributes cost a
//! hash each instead of a scan each.

use std::hash::{BuildHasher, Hash, RandomState};

/// Up to this many accepted attributes the pairwise scan is cheaper than any
/// set; past it, it is quadratic. One value for both parsers.
pub const ATTR_SCAN_MAX: usize = 32;

/// Half of a key's hash, and the position of the attribute that had it, plus
/// one: 0 marks a free slot.
#[derive(Clone, Copy)]
struct Slot {
    hash: u32,
    at: u32,
}

/// The attribute keys seen on one wide tag: an open-addressed table of hashes
/// and positions. It holds no keys, so it borrows nothing from the attribute
/// list the caller keeps growing. Equal hashes are only a "maybe": the caller
/// confirms each against the one attribute at that position, so neither a
/// repeat nor a collision costs a scan of the list. Confirming by a scan made a
/// name repeated n times after n others quadratic: 2.3 s for a 549 KB HTML tag
/// (#112). Names are attacker-chosen, so the hash is the standard library's
/// keyed one.
///
/// Eight bytes a slot. A `HashMap<u64, usize>` took 17, which added 27 MiB to
/// the peak of an XML tag with a million attributes.
pub struct WideSeen {
    slots: Vec<Slot>,
    len: usize,
    keys: RandomState,
}

impl WideSeen {
    pub fn with_capacity(n: usize) -> Self {
        WideSeen {
            slots: vec![Slot { hash: 0, at: 0 }; Self::slots_for(n)],
            len: 0,
            keys: RandomState::new(),
        }
    }

    /// At most three quarters full, and a power of two.
    fn slots_for(n: usize) -> usize {
        (n + n / 3 + 1).next_power_of_two().max(8)
    }

    #[inline]
    fn hash<K: Hash>(&self, key: K) -> u32 {
        (self.keys.hash_one(key) >> 32) as u32
    }

    /// The first slot from `hash`'s own that is free or that `stop` accepts.
    #[inline]
    fn probe(&self, hash: u32, mut stop: impl FnMut(Slot) -> bool) -> usize {
        let mask = self.slots.len() - 1;
        // The top bits pick the slot, so a grown table needs no second hash.
        let mut i = ((u64::from(hash) * self.slots.len() as u64) >> 32) as usize;
        while self.slots[i].at != 0 && !stop(self.slots[i]) {
            i = (i + 1) & mask;
        }
        i
    }

    fn put(&mut self, slot: usize, hash: u32, at: usize) {
        // A list of 2^32 attributes would need hundreds of gigabytes.
        let at = u32::try_from(at + 1).unwrap_or(u32::MAX);
        self.slots[slot] = Slot { hash, at };
        self.len += 1;
        if self.len * 4 > self.slots.len() * 3 {
            let free = vec![Slot { hash: 0, at: 0 }; self.slots.len() * 2];
            for s in std::mem::replace(&mut self.slots, free) {
                if s.at != 0 {
                    let i = self.probe(s.hash, |_| false);
                    self.slots[i] = s;
                }
            }
        }
    }

    /// Record `key`; `false` when its hash was already present. Kept because
    /// the parser crates up to 0.11.3 call it and accept a newer core; new
    /// code uses [`WideSeen::add`] and [`WideSeen::repeats`].
    #[inline]
    pub fn insert<K: Hash>(&mut self, key: K) -> bool {
        let hash = self.hash(key);
        let i = self.probe(hash, |s| s.hash == hash);
        if self.slots[i].at != 0 {
            return false;
        }
        self.put(i, hash, 0);
        true
    }

    /// Record `key` for the attribute at `at`, without looking for a repeat.
    #[inline]
    pub fn add<K: Hash>(&mut self, key: K, at: usize) {
        let hash = self.hash(key);
        let i = self.probe(hash, |_| false);
        self.put(i, hash, at);
    }

    /// Is `key`, of the attribute at `at`, a repeat of an earlier attribute?
    /// Recorded when it is not. `is(i)` says whether the attribute at `i` has
    /// the key.
    #[inline]
    pub fn repeats<K: Hash>(&mut self, key: K, at: usize, is: impl Fn(usize) -> bool) -> bool {
        let hash = self.hash(key);
        let i = self.probe(hash, |s| s.hash == hash && is(s.at as usize - 1));
        if self.slots[i].at != 0 {
            return true;
        }
        self.put(i, hash, at);
        false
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
    /// nothing): each is still told apart, across growth of the table.
    #[test]
    fn a_collision_is_told_apart() {
        let keys: Vec<usize> = (0..40).chain(0..40).collect();
        let mut seen = WideSeen::with_capacity(0);
        for i in 0..keys.len() {
            assert_eq!(seen.repeats((), i, |j| keys[j] == keys[i]), i >= 40, "{i}");
        }
    }

    #[test]
    fn a_grown_table_keeps_every_key() {
        let mut seen = WideSeen::with_capacity(0);
        for i in 0..5000usize {
            assert!(!seen.repeats(i, i, |j| j == i));
        }
        for i in 0..5000usize {
            assert!(seen.repeats(i, 5000 + i, |j| j == i));
        }
    }

    #[test]
    fn insert_reports_a_hash_it_has() {
        let mut seen = WideSeen::with_capacity(4);
        assert!(seen.insert("a") && seen.insert("b"));
        assert!(!seen.insert("a"));
    }
}
