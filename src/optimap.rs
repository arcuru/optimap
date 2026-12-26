//! `OptiMap` — a smart wrapper that dynamically selects a hash map backend.
//!
//! Users can let the policy engine choose the best backend based on capacity
//! and key/value sizes, pin a specific backend, or provide workload hints.

use std::borrow::Borrow;
use std::fmt;
use std::hash::Hash;
use std::iter::FusedIterator;
use std::mem;

use crate::map::DefaultHashBuilder;
use crate::matrix_types::HighTag128_TombMap;
use crate::{FlatBTree, Gaps, IPO64, InPlaceOverflow, Splitsies, UnorderedFlatMap};

// ── Tomb backend type aliases ─────────────────────────────────────────────
//
// `Tomb` is the 16-slot tombstone design with the 128-value tag strategy
// (`HighTag128`) — same RawTable family as `InPlaceOverflow` but a different
// tag instantiation. We give it a peer variant in every enum below so users
// can target it directly, and so the Auto policy can pick it without
// requiring the IPO type itself to change tags.
mod tomb_types {
    use crate::generic_map;
    use crate::in_place_overflow::raw;
    use crate::raw::tag_strategy::HighTag128;
    pub type RawTable<K, V> = raw::RawTable<K, V, HighTag128>;
    pub type Iter<'a, K, V> = generic_map::Iter<'a, K, V, RawTable<K, V>>;
    pub type IterMut<'a, K, V> = generic_map::IterMut<'a, K, V, RawTable<K, V>>;
    pub type IntoIter<K, V> = raw::IntoIter<K, V, HighTag128>;
    pub type Entry<'a, K, V, S> = generic_map::Entry<'a, K, V, S, RawTable<K, V>>;
    pub type OccupiedEntry<'a, K, V> = generic_map::OccupiedEntry<'a, K, V>;
    pub type VacantEntry<'a, K, V, S> = generic_map::VacantEntry<'a, K, V, S, RawTable<K, V>>;
}

// ── Enum iterators (zero-cost dispatch, no Box<dyn>) ──────────────────────

/// Iterator over `(&K, &V)` pairs in an [`OptiMap`].
pub enum Iter<'a, K, V> {
    Ufm(crate::map::Iter<'a, K, V>),
    Splitsies(crate::split_overflow::map::Iter<'a, K, V>),
    Ipo(crate::in_place_overflow::map::Iter<'a, K, V>),
    Tomb(tomb_types::Iter<'a, K, V>),
    Gaps(crate::gaps::map::Iter<'a, K, V>),
    Ipo64(crate::ipo64::map::Iter<'a, K, V>),
    FlatBTree(crate::flat_btree::map::Iter<'a, K, V>),
}

impl<'a, K, V> Iterator for Iter<'a, K, V> {
    type Item = (&'a K, &'a V);
    #[inline]
    fn next(&mut self) -> Option<Self::Item> {
        match self {
            Iter::Ufm(i) => i.next(),
            Iter::Splitsies(i) => i.next(),
            Iter::Ipo(i) => i.next(),
            Iter::Tomb(i) => i.next(),
            Iter::Gaps(i) => i.next(),
            Iter::Ipo64(i) => i.next(),
            Iter::FlatBTree(i) => i.next(),
        }
    }
    #[inline]
    fn size_hint(&self) -> (usize, Option<usize>) {
        match self {
            Iter::Ufm(i) => i.size_hint(),
            Iter::Splitsies(i) => i.size_hint(),
            Iter::Ipo(i) => i.size_hint(),
            Iter::Tomb(i) => i.size_hint(),
            Iter::Gaps(i) => i.size_hint(),
            Iter::Ipo64(i) => i.size_hint(),
            Iter::FlatBTree(i) => i.size_hint(),
        }
    }
}
impl<K, V> FusedIterator for Iter<'_, K, V> {}

/// Mutable iterator over `(&K, &mut V)` pairs in an [`OptiMap`].
pub enum IterMut<'a, K, V> {
    Ufm(crate::map::IterMut<'a, K, V>),
    Splitsies(crate::split_overflow::map::IterMut<'a, K, V>),
    Ipo(crate::in_place_overflow::map::IterMut<'a, K, V>),
    Tomb(tomb_types::IterMut<'a, K, V>),
    Gaps(crate::gaps::map::IterMut<'a, K, V>),
    Ipo64(crate::ipo64::map::IterMut<'a, K, V>),
    FlatBTree(crate::flat_btree::map::IterMut<'a, K, V>),
}

impl<'a, K, V> Iterator for IterMut<'a, K, V> {
    type Item = (&'a K, &'a mut V);
    #[inline]
    fn next(&mut self) -> Option<Self::Item> {
        match self {
            IterMut::Ufm(i) => i.next(),
            IterMut::Splitsies(i) => i.next(),
            IterMut::Ipo(i) => i.next(),
            IterMut::Tomb(i) => i.next(),
            IterMut::Gaps(i) => i.next(),
            IterMut::Ipo64(i) => i.next(),
            IterMut::FlatBTree(i) => i.next(),
        }
    }
    #[inline]
    fn size_hint(&self) -> (usize, Option<usize>) {
        match self {
            IterMut::Ufm(i) => i.size_hint(),
            IterMut::Splitsies(i) => i.size_hint(),
            IterMut::Ipo(i) => i.size_hint(),
            IterMut::Tomb(i) => i.size_hint(),
            IterMut::Gaps(i) => i.size_hint(),
            IterMut::Ipo64(i) => i.size_hint(),
            IterMut::FlatBTree(i) => i.size_hint(),
        }
    }
}
impl<K, V> FusedIterator for IterMut<'_, K, V> {}

/// Owning iterator over `(K, V)` pairs from an [`OptiMap`].
pub enum IntoIter<K, V> {
    Ufm(crate::map::IntoIter<K, V>),
    Splitsies(crate::split_overflow::map::IntoIter<K, V>),
    Ipo(crate::in_place_overflow::map::IntoIter<K, V>),
    Tomb(tomb_types::IntoIter<K, V>),
    Gaps(crate::gaps::map::IntoIter<K, V>),
    Ipo64(crate::ipo64::map::IntoIter<K, V>),
    FlatBTree(crate::flat_btree::map::IntoIter<K, V>),
}

impl<K, V> Iterator for IntoIter<K, V> {
    type Item = (K, V);
    #[inline]
    fn next(&mut self) -> Option<Self::Item> {
        match self {
            IntoIter::Ufm(i) => i.next(),
            IntoIter::Splitsies(i) => i.next(),
            IntoIter::Ipo(i) => i.next(),
            IntoIter::Tomb(i) => i.next(),
            IntoIter::Gaps(i) => i.next(),
            IntoIter::Ipo64(i) => i.next(),
            IntoIter::FlatBTree(i) => i.next(),
        }
    }
    #[inline]
    fn size_hint(&self) -> (usize, Option<usize>) {
        match self {
            IntoIter::Ufm(i) => i.size_hint(),
            IntoIter::Splitsies(i) => i.size_hint(),
            IntoIter::Ipo(i) => i.size_hint(),
            IntoIter::Tomb(i) => i.size_hint(),
            IntoIter::Gaps(i) => i.size_hint(),
            IntoIter::Ipo64(i) => i.size_hint(),
            IntoIter::FlatBTree(i) => i.size_hint(),
        }
    }
}
impl<K, V> FusedIterator for IntoIter<K, V> {}

// ── Enum entry types (zero-cost dispatch, no Box<dyn>) ──────────────────────

type S = DefaultHashBuilder;

/// Dispatches to the backend entry variants, with an optional custom arm.
macro_rules! entry_match {
    ($self:expr, $method:ident $(, $arg:expr)* $(; $pattern:pat => $result:expr)?) => {
        match $self {
            $($pattern => $result,)?
            Self::Ufm(e) => e.$method($($arg),*),
            Self::Splitsies(e) => e.$method($($arg),*),
            Self::Ipo(e) => e.$method($($arg),*),
            Self::Tomb(e) => e.$method($($arg),*),
            Self::Gaps(e) => e.$method($($arg),*),
            Self::Ipo64(e) => e.$method($($arg),*),
            Self::FlatBTree(e) => e.$method($($arg),*),
        }
    };
}

/// A view into a single entry in an [`OptiMap`], which may either be vacant
/// or occupied.
pub enum Entry<'a, K, V> {
    Occupied(OccupiedEntry<'a, K, V>),
    Vacant(VacantEntry<'a, K, V>),
}

/// A view into an occupied entry in an [`OptiMap`].
pub enum OccupiedEntry<'a, K, V> {
    Ufm(crate::map::OccupiedEntry<'a, K, V>),
    Splitsies(crate::split_overflow::map::OccupiedEntry<'a, K, V>),
    Ipo(crate::in_place_overflow::map::OccupiedEntry<'a, K, V>),
    Tomb(tomb_types::OccupiedEntry<'a, K, V>),
    Gaps(crate::gaps::map::OccupiedEntry<'a, K, V>),
    Ipo64(crate::ipo64::map::OccupiedEntry<'a, K, V>),
    FlatBTree(crate::flat_btree::map::OccupiedEntry<'a, K, V>),
}

/// A view into a vacant entry in an [`OptiMap`].
///
/// Policy-driven maps return [`VacantEntry::Auto`] so insertion can switch
/// backends if the table grows. Code that previously matched every backend
/// variant must add a `VacantEntry::Auto(_)` arm or a catch-all. The entry
/// methods work with all variants.
pub enum VacantEntry<'a, K, V> {
    /// A vacancy that borrows the map itself, not its current backend.
    Auto(auto_entry::Vacant<'a, K, V>),
    Ufm(crate::map::VacantEntry<'a, K, V, S>),
    Splitsies(crate::split_overflow::map::VacantEntry<'a, K, V, S>),
    Ipo(crate::in_place_overflow::map::VacantEntry<'a, K, V, S>),
    Tomb(tomb_types::VacantEntry<'a, K, V, S>),
    Gaps(crate::gaps::map::VacantEntry<'a, K, V, S>),
    Ipo64(crate::ipo64::map::VacantEntry<'a, K, V, S>),
    FlatBTree(crate::flat_btree::map::VacantEntry<'a, K, V>),
}

mod auto_entry {
    use super::OptiMap;

    /// Opaque payload: only `OptiMap::entry` can establish a vacancy.
    pub struct Vacant<'a, K, V> {
        pub(super) map: &'a mut OptiMap<K, V>,
        pub(super) key: K,
    }
}

impl<'a, K: Hash + Eq + Ord + Clone, V> Entry<'a, K, V> {
    /// Ensures a value is in the entry by inserting the default if empty.
    pub fn or_insert(self, default: V) -> &'a mut V {
        match self {
            Entry::Occupied(e) => e.into_mut(),
            Entry::Vacant(e) => e.insert(default),
        }
    }

    /// Ensures a value is in the entry by inserting the result of the
    /// function if empty.
    pub fn or_insert_with<F: FnOnce() -> V>(self, default: F) -> &'a mut V {
        match self {
            Entry::Occupied(e) => e.into_mut(),
            Entry::Vacant(e) => e.insert(default()),
        }
    }

    /// Ensures a value is in the entry by inserting the default value if empty.
    pub fn or_default(self) -> &'a mut V
    where
        V: Default,
    {
        self.or_insert_with(V::default)
    }

    /// Ensures a value is in the entry by inserting the result of the
    /// function (which receives the key) if empty.
    pub fn or_insert_with_key<F: FnOnce(&K) -> V>(self, default: F) -> &'a mut V {
        match self {
            Entry::Occupied(e) => e.into_mut(),
            Entry::Vacant(e) => {
                let value = default(e.key());
                e.insert(value)
            }
        }
    }

    /// Returns a reference to this entry's key.
    pub fn key(&self) -> &K {
        match self {
            Entry::Occupied(e) => e.key(),
            Entry::Vacant(e) => e.key(),
        }
    }

    /// Provides in-place mutable access to an occupied entry before any
    /// potential inserts.
    pub fn and_modify<F: FnOnce(&mut V)>(self, f: F) -> Self {
        match self {
            Entry::Occupied(mut e) => {
                f(e.get_mut());
                Entry::Occupied(e)
            }
            Entry::Vacant(e) => Entry::Vacant(e),
        }
    }
}

impl<'a, K, V> OccupiedEntry<'a, K, V> {
    /// Gets a reference to the key.
    pub fn key(&self) -> &K {
        entry_match!(self, key)
    }

    /// Gets a reference to the value.
    pub fn get(&self) -> &V {
        entry_match!(self, get)
    }

    /// Gets a mutable reference to the value.
    pub fn get_mut(&mut self) -> &mut V {
        entry_match!(self, get_mut)
    }

    /// Sets the value and returns the old value.
    pub fn insert(&mut self, value: V) -> V {
        entry_match!(self, insert, value)
    }

    /// Converts to a mutable reference to the value.
    pub fn into_mut(self) -> &'a mut V {
        entry_match!(self, into_mut)
    }
}

impl<'a, K: Hash + Eq + Ord + Clone, V> VacantEntry<'a, K, V> {
    /// Insert a value and return a mutable reference.
    pub fn insert(self, value: V) -> &'a mut V {
        entry_match!(self, insert, value; Self::Auto(e) => {
            let lookup = e.key.clone();
            e.map.insert(e.key, value);
            // Borrow the value only after insert has finished any migration.
            e.map.get_mut(&lookup).expect("just inserted the entry")
        })
    }

    /// Gets a reference to the key.
    pub fn key(&self) -> &K {
        entry_match!(self, key; Self::Auto(e) => &e.key)
    }

    /// Takes ownership of the key.
    pub fn into_key(self) -> K {
        entry_match!(self, into_key; Self::Auto(e) => e.key)
    }
}

// ── Public types ───────────────────────────────────────────────────────────

/// Which concrete map backend to use.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MapType {
    Ufm,
    Splitsies,
    /// 16-slot tombstone backend with 254-value tag (`HighTomb`) —
    /// historical `InPlaceOverflow`. Wider tag, fewer false matches on miss.
    Ipo,
    /// 16-slot tombstone backend with 128-value tag (`HighTag128`) —
    /// hashbrown-equivalent tag layout. Default for `Policy::auto`; wins
    /// lookup_hit + remove at most sizes per sweep-2026-05-13 data.
    Tomb,
    Gaps,
    Ipo64,
    /// Sorted backend ([`FlatBTree`]). Selected by `Hint::Sorted` or pinned
    /// explicitly. Requires `K: Ord + Clone`.
    FlatBTree,
}

/// Workload hint for backend selection.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Hint {
    /// General purpose — the policy picks based on size.
    #[default]
    Auto,
    /// Read-heavy: optimise for lookup hit. Routes to [`MapType::Tomb`] —
    /// per sweep-2026-06-02, Tomb matches or beats TombWide on lookup_hit
    /// at every measured size (≤500K tied; 1M–10M wins by 1.06–1.23×).
    ReadHeavy,
    /// Write-heavy: optimise for insert throughput. Routes to
    /// [`MapType::Tomb`] — same backend as `ReadHeavy` since Tomb is the
    /// strongest single-backend choice across hot ops at large N.
    WriteHeavy,
    /// Miss-heavy: optimise for lookup miss (caches with low hit rate,
    /// hash-join probe sides). Routes to [`MapType::Ipo`] — the wider
    /// `HighTomb` tag cuts the false-match rate from 1/127 to 1/254, and
    /// per sweep-2026-06-02 wins lookup_miss at 500K–10M by 1.16–1.49× over
    /// Tomb.
    MissHeavy,
    /// Low-latency / tail-sensitive: predictable per-op latency. Routes to
    /// [`MapType::FlatBTree`] — hash inserts spike 40–80× at resize-doubling
    /// events, FlatBTree stays within ~14× max/p50. Trade-off: ~3–10× slower
    /// median insert and log-N lookup. Requires `K: Ord + Clone`.
    LowLatency,
    /// High churn: frequent insert + delete of the same keys.
    Churn,
    /// Iteration-heavy: optimise for sequential scan.
    Iteration,
    /// Sorted iteration / range queries — picks [`FlatBTree`].
    /// Requires `K: Ord + Clone`.
    Sorted,
}

/// Capacity-banded policy that maps "current capacity" → backend choice.
///
/// A `Policy` is a sorted list of `(min_capacity, backend)` bands. For a
/// given capacity, the active backend is the one whose `min_capacity` is
/// the largest value ≤ the capacity.
///
/// Construction and growing `reserve` requests use the requested total.
/// When insertion grows a hash table, the policy uses its new physical slot
/// count, not [`OptiMap::capacity`]. Recovering insertion budget without
/// changing the allocation size does not trigger a transition.
///
/// # Default
///
/// [`Policy::auto`] is single-band [`MapType::Tomb`] — the 16-slot tombstone
/// design with the 128-value tag (hashbrown-equivalent layout). Per
/// sweep-2026-05-13 data, Tomb is the only design with no catastrophic
/// regression across the full 100→10M range; competing designs each have
/// a specific N-window where they fall ≥2× behind on at least one op.
///
/// # Example
///
/// ```
/// use optimap::{MapType, OptiMap, Policy};
///
/// let policy = Policy::new()
///     .band(0, MapType::Splitsies)
///     .band(1024, MapType::Ipo);
/// let mut map = OptiMap::<u64, u64>::with_policy(policy);
/// map.insert(1, 1);
/// ```
#[derive(Debug, Clone)]
pub struct Policy {
    bands: Bands,
}

type Band = (usize, MapType);

// All built-in policies fit inline. Only a second distinct threshold needs a Vec.
#[derive(Clone)]
enum Bands {
    Inline(Option<Band>),
    Heap(Vec<Band>),
}

impl Bands {
    fn as_slice(&self) -> &[Band] {
        match self {
            Self::Inline(band) => band.as_slice(),
            Self::Heap(bands) => bands,
        }
    }
}

impl fmt::Debug for Bands {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.as_slice().fmt(f)
    }
}

impl Policy {
    /// Empty policy — no bands. Add at least one band (covering capacity 0)
    /// via [`Self::band`] before passing to [`OptiMap::with_policy`].
    pub fn new() -> Self {
        Self {
            bands: Bands::Inline(None),
        }
    }

    /// Single-band policy — fixed backend for any capacity.
    pub fn pinned(backend: MapType) -> Self {
        Self {
            bands: Bands::Inline(Some((0, backend))),
        }
    }

    /// Add or replace a band. Returns `self` for builder chaining.
    /// Bands are stored sorted by `min_capacity`; re-adding the same
    /// `min_capacity` overwrites that band's backend.
    pub fn band(mut self, min_capacity: usize, backend: MapType) -> Self {
        let band = (min_capacity, backend);
        match &mut self.bands {
            Bands::Inline(Some(old)) if old.0 != min_capacity => {
                self.bands = Bands::Heap(if old.0 < min_capacity {
                    vec![*old, band]
                } else {
                    vec![band, *old]
                });
            }
            Bands::Inline(slot) => *slot = Some(band),
            Bands::Heap(bands) => match bands.binary_search_by_key(&min_capacity, |&(c, _)| c) {
                Ok(i) => bands[i] = band,
                Err(i) => bands.insert(i, band),
            },
        }
        self
    }

    /// Resolve the backend for a given capacity — the band with the largest
    /// `min_capacity ≤ capacity`. If the policy has no band at or below
    /// `capacity` (or is empty), returns [`MapType::Splitsies`] as a safe
    /// default.
    pub fn backend_for(&self, capacity: usize) -> MapType {
        let bands = self.bands.as_slice();
        let eligible = bands.partition_point(|&(c, _)| c <= capacity);
        bands[..eligible]
            .last()
            .map_or(MapType::Splitsies, |&(_, backend)| backend)
    }

    /// Default policy used by [`Hint::Auto`] — single-band [`MapType::Tomb`].
    /// See the [`Policy`] type docs for the data backing this choice.
    pub fn auto() -> Self {
        Self::pinned(MapType::Tomb)
    }

    /// Translate a [`Hint`] into its default `Policy`. Existing callers
    /// using `Hint` (via `with_hint` / `with_capacity_and_hint`) route
    /// through this mapping.
    pub fn for_hint(hint: Hint) -> Self {
        match hint {
            Hint::Auto => Self::auto(),
            Hint::ReadHeavy | Hint::WriteHeavy => Self::pinned(MapType::Tomb),
            Hint::MissHeavy => Self::pinned(MapType::Ipo),
            Hint::LowLatency => Self::pinned(MapType::FlatBTree),
            Hint::Churn => Self::pinned(MapType::Splitsies),
            Hint::Iteration => Self::pinned(MapType::Gaps),
            Hint::Sorted => Self::pinned(MapType::FlatBTree),
        }
    }
}

impl Default for Policy {
    fn default() -> Self {
        Self::auto()
    }
}

/// Backend selection strategy.
#[derive(Debug, Clone)]
enum Backend {
    /// Policy decides and may transition on resize.
    Auto(Policy),
    /// User chose explicitly — never transitions.
    Pinned,
}

/// A smart hash map that dynamically selects its backend.
///
/// `OptiMap` wraps the five core hash map designs behind an enum and
/// delegates every operation to the active backend. When constructed
/// with [`OptiMap::new`] or [`OptiMap::with_hint`], the backend is
/// chosen by a policy engine and may transition at resize boundaries.
/// When constructed with an explicit backend (e.g. [`OptiMap::splitsies`]),
/// the choice is pinned for the lifetime of the map.
///
/// # Examples
///
/// ```
/// use optimap::OptiMap;
///
/// // Let the policy choose:
/// let mut map = OptiMap::<String, i32>::new();
/// map.insert("hello".into(), 42);
///
/// // Pin a specific backend:
/// let mut map = OptiMap::<u64, u64>::ipo();
/// map.insert(1, 2);
///
/// // Hint at workload:
/// use optimap::Hint;
/// let mut map = OptiMap::<u64, u64>::with_hint(Hint::Churn);
/// ```
pub struct OptiMap<K, V, S = DefaultHashBuilder> {
    inner: Inner<K, V, S>,
    backend: Backend,
}

// ── Inner enum ─────────────────────────────────────────────────────────────

enum Inner<K, V, S = DefaultHashBuilder> {
    Ufm(UnorderedFlatMap<K, V, S>),
    Splitsies(Splitsies<K, V, S>),
    Ipo(InPlaceOverflow<K, V, S>),
    Tomb(HighTag128_TombMap<K, V, S>),
    Gaps(Gaps<K, V, S>),
    Ipo64(IPO64<K, V, S>),
    FlatBTree(FlatBTree<K, V, S>),
}

// ── Dispatch macro ─────────────────────────────────────────────────────────

/// Dispatch a method call to whichever inner variant is active.
macro_rules! dispatch {
    ($self:expr, $method:ident $(, $arg:expr)*) => {
        match &$self.inner {
            Inner::Ufm(m) => m.$method($($arg),*),
            Inner::Splitsies(m) => m.$method($($arg),*),
            Inner::Ipo(m) => m.$method($($arg),*),
            Inner::Tomb(m) => m.$method($($arg),*),
            Inner::Gaps(m) => m.$method($($arg),*),
            Inner::Ipo64(m) => m.$method($($arg),*),
            Inner::FlatBTree(m) => m.$method($($arg),*),
        }
    };
}

macro_rules! dispatch_mut {
    ($self:expr, $method:ident $(, $arg:expr)*) => {
        match &mut $self.inner {
            Inner::Ufm(m) => m.$method($($arg),*),
            Inner::Splitsies(m) => m.$method($($arg),*),
            Inner::Ipo(m) => m.$method($($arg),*),
            Inner::Tomb(m) => m.$method($($arg),*),
            Inner::Gaps(m) => m.$method($($arg),*),
            Inner::Ipo64(m) => m.$method($($arg),*),
            Inner::FlatBTree(m) => m.$method($($arg),*),
        }
    };
}

// ── Constructors ───────────────────────────────────────────────────────────

impl<K: Hash + Eq + Ord + Clone, V> OptiMap<K, V> {
    /// Create an empty map, letting the policy engine choose the backend.
    pub fn new() -> Self {
        Self::with_capacity(0)
    }

    /// Create a map with at least the given capacity, backend chosen by policy.
    pub fn with_capacity(capacity: usize) -> Self {
        Self::with_capacity_and_hint(capacity, Hint::Auto)
    }

    /// Create a map with the given workload hint.
    pub fn with_hint(hint: Hint) -> Self {
        Self::with_capacity_and_hint(0, hint)
    }

    /// Create a map with both a capacity and a workload hint.
    pub fn with_capacity_and_hint(capacity: usize, hint: Hint) -> Self {
        Self::with_policy_and_capacity(Policy::for_hint(hint), capacity)
    }

    /// Create a map with a user-defined backend-selection [`Policy`]. The
    /// policy picks the initial backend (for the given capacity) and is
    /// re-evaluated on every grow; if the new capacity falls into a band
    /// with a different backend, the map transitions.
    pub fn with_policy(policy: Policy) -> Self {
        Self::with_policy_and_capacity(policy, 0)
    }

    /// Like [`Self::with_policy`] but pre-reserves room for `capacity` elements.
    pub fn with_policy_and_capacity(policy: Policy, capacity: usize) -> Self {
        let map_type = policy.backend_for(capacity);
        let inner = build_inner(map_type, capacity);
        OptiMap {
            inner,
            backend: Backend::Auto(policy),
        }
    }

    /// Create a map pinned to the `UnorderedFlatMap` backend.
    pub fn ufm() -> Self {
        Self::pinned(MapType::Ufm, 0)
    }

    /// Create a map pinned to the `Splitsies` backend.
    pub fn splitsies() -> Self {
        Self::pinned(MapType::Splitsies, 0)
    }

    /// Create a map pinned to the `InPlaceOverflow` backend (16-slot tomb,
    /// `HighTomb` tag — wider tag, lower miss false-match rate).
    pub fn ipo() -> Self {
        Self::pinned(MapType::Ipo, 0)
    }

    /// Create a map pinned to the `Tomb` backend (16-slot tomb,
    /// `HighTag128` tag — hashbrown-equivalent layout, the [`Policy::auto`]
    /// default). Wins lookup_hit + remove at most sizes per sweep data.
    pub fn tomb() -> Self {
        Self::pinned(MapType::Tomb, 0)
    }

    /// Create a map pinned to the `Gaps` backend.
    pub fn gaps() -> Self {
        Self::pinned(MapType::Gaps, 0)
    }

    /// Create a map pinned to the `IPO64` backend.
    pub fn ipo64() -> Self {
        Self::pinned(MapType::Ipo64, 0)
    }

    /// Create a map pinned to the `FlatBTree` backend (sorted iteration,
    /// range queries). Requires `K: Ord + Clone`.
    pub fn flat_btree() -> Self {
        Self::pinned(MapType::FlatBTree, 0)
    }

    /// Create a map pinned to `FlatBTree` with the given capacity.
    /// Equivalent to `with_capacity_and_hint(capacity, Hint::Sorted)` but
    /// pinned (no auto-transition on resize).
    pub fn sorted_with_capacity(capacity: usize) -> Self {
        Self::pinned(MapType::FlatBTree, capacity)
    }

    /// Build a sorted map from input already sorted by key with no
    /// duplicates. Pins the backend to `FlatBTree`. See
    /// [`FlatBTree::from_sorted_iter`] for details.
    pub fn from_sorted_iter<I: IntoIterator<Item = (K, V)>>(iter: I) -> Self {
        OptiMap {
            inner: Inner::FlatBTree(FlatBTree::from_sorted_iter(iter)),
            backend: Backend::Pinned,
        }
    }

    /// Create a map pinned to a specific backend type.
    pub fn with_type(map_type: MapType) -> Self {
        Self::pinned(map_type, 0)
    }

    /// Create a map pinned to a specific backend with the given capacity.
    pub fn with_type_and_capacity(map_type: MapType, capacity: usize) -> Self {
        Self::pinned(map_type, capacity)
    }

    fn pinned(map_type: MapType, capacity: usize) -> Self {
        OptiMap {
            inner: build_inner(map_type, capacity),
            backend: Backend::Pinned,
        }
    }
}

// ── Perfect-hash conversion ────────────────────────────────────────────────

impl<K: Hash + Eq + Ord + Clone, V> OptiMap<K, V> {
    /// Consume `self` and return a [`PerfectMap`](crate::PerfectMap) over
    /// the current key set — dense storage (`Box<[(K, V)]>`), minimal
    /// perfect hash, miss-safe via stored-key compare. The default choice.
    ///
    /// Panics if CHD can't fit the key set into a minimal table or two
    /// keys hash to the same u64. For non-minimal load factors, see
    /// [`Self::make_perfect_sparse`]. For zero key storage, see
    /// [`Self::make_perfect_unchecked`].
    pub fn make_perfect(self) -> crate::PerfectMap<K, V> {
        crate::PerfectMap::from_iter_perfect(self)
            .expect("make_perfect: CHD construction failed at minimal load")
    }

    /// Consume `self` and return a [`PerfectMapSparse`](crate::PerfectMapSparse)
    /// built with a load factor > 1.0 (sparse storage with empty slack
    /// slots). Fallible: returns [`BuildError`](crate::BuildError) on PHF
    /// construction failure rather than panicking.
    ///
    /// Use this when you want construction to finish faster at the cost of
    /// `(load_factor − 1) · n` extra slots. For minimal storage, use
    /// [`Self::make_perfect`].
    pub fn make_perfect_sparse(
        self,
        config: &crate::PerfectMapConfig,
    ) -> Result<crate::PerfectMapSparse<K, V>, crate::BuildError> {
        crate::PerfectMapSparse::from_entries_with(
            self,
            crate::map::DefaultHashBuilder::default(),
            config,
        )
    }

    /// Consume `self` and return a
    /// [`PerfectMapUnchecked`](crate::PerfectMapUnchecked) — minimal
    /// perfect hash, no stored keys, no key compare on lookup.
    ///
    /// `get_unchecked` returns `&V` directly; out-of-set queries return an
    /// arbitrary in-set value. Use only when membership is an invariant.
    /// Panics on PHF construction failure.
    pub fn make_perfect_unchecked(self) -> crate::PerfectMapUnchecked<K, V> {
        crate::PerfectMapUnchecked::from_iter_perfect(self)
            .expect("make_perfect_unchecked: CHD construction failed at minimal load")
    }

    /// Consume `self` and return a
    /// [`PerfectMapBucketed`](crate::PerfectMapBucketed) — Swiss-table-style
    /// bucketed perfect hash with SIMD tag scan. Construction is faster
    /// than CHD-MPH (no per-bucket displacement search) and the miss path
    /// rejects without touching the value array; the trade is `~K/λ`
    /// slot overhead and a one-byte tag per slot.
    ///
    /// Returns [`BuildError::DuplicateHash`](crate::BuildError) on a true
    /// hasher collision and [`BuildError::Exhausted`](crate::BuildError)
    /// if all seed families overflowed a bucket — extremely rare at the
    /// default λ. For a custom λ, see [`Self::make_perfect_bucketed_with`].
    pub fn make_perfect_bucketed(
        self,
    ) -> Result<crate::PerfectMapBucketed<K, V>, crate::BuildError> {
        crate::PerfectMapBucketed::from_iter_perfect(self)
    }

    /// Consume `self` and return a
    /// [`PerfectMapBucketed`](crate::PerfectMapBucketed) built with the
    /// given [`BucketedConfig`](crate::BucketedConfig). Use this to tune λ
    /// (average bucket load) — lower λ trades memory for build reliability,
    /// higher λ tightens memory at the cost of more seed-retry pressure.
    pub fn make_perfect_bucketed_with(
        self,
        config: &crate::BucketedConfig,
    ) -> Result<crate::PerfectMapBucketed<K, V>, crate::BuildError> {
        crate::PerfectMapBucketed::from_entries(
            self,
            crate::map::DefaultHashBuilder::default(),
            config,
        )
    }

    /// Consume `self` and return a
    /// [`PerfectMapMultilevelBucketed`](crate::PerfectMapMultilevelBucketed)
    /// — two-level bucketed perfect hash that pushes level-0 average load
    /// to ~K/2 to halve the slot-array memory cost, with an independent
    /// level-1 substructure for the small overflow tail.
    ///
    /// Sibling to [`Self::make_perfect_bucketed`] with a lower per-key
    /// tag/slot overhead at the same lookup performance in the common
    /// (no-overflow) path.
    pub fn make_perfect_multilevel_bucketed(
        self,
    ) -> Result<crate::PerfectMapMultilevelBucketed<K, V>, crate::BuildError> {
        crate::PerfectMapMultilevelBucketed::from_iter_perfect(self)
    }

    /// Consume `self` and return a
    /// [`PerfectMapMultilevelBucketed`](crate::PerfectMapMultilevelBucketed)
    /// built with the given
    /// [`MultilevelBucketedConfig`](crate::MultilevelBucketedConfig). Use
    /// this to tune `(λ₀, λ₁)`.
    pub fn make_perfect_multilevel_bucketed_with(
        self,
        config: &crate::MultilevelBucketedConfig,
    ) -> Result<crate::PerfectMapMultilevelBucketed<K, V>, crate::BuildError> {
        crate::PerfectMapMultilevelBucketed::from_entries(
            self,
            crate::map::DefaultHashBuilder::default(),
            config,
        )
    }
}

fn build_inner<K: Hash + Eq + Ord + Clone, V>(map_type: MapType, capacity: usize) -> Inner<K, V> {
    match map_type {
        MapType::Ufm => Inner::Ufm(UnorderedFlatMap::with_capacity(capacity)),
        MapType::Splitsies => Inner::Splitsies(Splitsies::with_capacity(capacity)),
        MapType::Ipo => Inner::Ipo(InPlaceOverflow::with_capacity(capacity)),
        MapType::Tomb => Inner::Tomb(HighTag128_TombMap::with_capacity(capacity)),
        MapType::Gaps => Inner::Gaps(Gaps::with_capacity(capacity)),
        MapType::Ipo64 => Inner::Ipo64(IPO64::with_capacity(capacity)),
        MapType::FlatBTree => Inner::FlatBTree(FlatBTree::with_capacity(capacity)),
    }
}

// ── Core map operations ────────────────────────────────────────────────────

impl<K: Hash + Eq + Ord + Clone, V> OptiMap<K, V> {
    /// Insert a key-value pair. Returns the previous value if the key existed.
    ///
    /// For policy-driven backends (constructed via [`Self::with_hint`] /
    /// [`Self::with_policy`]), `insert` also detects when the underlying
    /// table just resized into a different policy band and transitions to
    /// the new backend. The detection is one capacity read before + after
    /// for `Auto`; the transition path itself is `#[cold]` and runs at
    /// most `log2(N)` times per `N` inserts. For pinned backends, this
    /// reduces to the bare dispatch.
    #[inline(always)]
    pub fn insert(&mut self, key: K, value: V) -> Option<V> {
        match &self.backend {
            Backend::Pinned => dispatch_mut!(self, insert, key, value),
            Backend::Auto(_) => self.insert_auto(key, value),
        }
    }

    #[inline]
    fn insert_auto(&mut self, key: K, value: V) -> Option<V> {
        let cap_before = self.policy_capacity();
        let result = dispatch_mut!(self, insert, key, value);
        // Overwrites (Some result) never grow; skip the post-check.
        if result.is_none() {
            self.check_growth(cap_before);
        }
        result
    }

    // Keep insertion thresholds tied to allocated slots, independent of churn.
    #[inline]
    fn policy_capacity(&self) -> usize {
        match &self.inner {
            Inner::Ufm(m) => m.table.slot_count(),
            Inner::Splitsies(m) => m.table.slot_count(),
            Inner::Gaps(m) => m.table.slot_count(),
            Inner::Ipo(m) => m.table.slot_count(),
            Inner::Tomb(m) => m.table.slot_count(),
            Inner::Ipo64(m) => m.table.slot_count(),
            Inner::FlatBTree(m) => m.capacity(),
        }
    }

    #[inline]
    fn check_growth(&mut self, cap_before: usize) {
        let cap_after = self.policy_capacity();
        if cap_after != cap_before {
            self.maybe_transition_after_grow(cap_after);
        }
    }

    #[cold]
    #[inline(never)]
    fn maybe_transition_after_grow(&mut self, new_cap: usize) {
        let desired = match &self.backend {
            Backend::Auto(p) => p.backend_for(new_cap),
            Backend::Pinned => return,
        };
        if desired != self.map_type() {
            self.transition_to(desired, new_cap);
        }
    }

    /// Look up a value by key.
    #[inline(always)]
    pub fn get<Q>(&self, key: &Q) -> Option<&V>
    where
        K: Borrow<Q>,
        Q: Hash + Eq + Ord + ?Sized,
    {
        dispatch!(self, get, key)
    }

    /// Returns the key-value pair corresponding to the key.
    #[inline(always)]
    pub fn get_key_value<Q>(&self, key: &Q) -> Option<(&K, &V)>
    where
        K: Borrow<Q>,
        Q: Hash + Eq + Ord + ?Sized,
    {
        dispatch!(self, get_key_value, key)
    }

    /// Look up a value by key, returning a mutable reference.
    #[inline(always)]
    pub fn get_mut<Q>(&mut self, key: &Q) -> Option<&mut V>
    where
        K: Borrow<Q>,
        Q: Hash + Eq + Ord + ?Sized,
    {
        dispatch_mut!(self, get_mut, key)
    }

    /// Remove a key, returning its value if present.
    #[inline(always)]
    pub fn remove<Q>(&mut self, key: &Q) -> Option<V>
    where
        K: Borrow<Q>,
        Q: Hash + Eq + Ord + ?Sized,
    {
        dispatch_mut!(self, remove, key)
    }

    /// Removes a key, returning the key and value if present.
    #[inline(always)]
    pub fn remove_entry<Q>(&mut self, key: &Q) -> Option<(K, V)>
    where
        K: Borrow<Q>,
        Q: Hash + Eq + Ord + ?Sized,
    {
        dispatch_mut!(self, remove_entry, key)
    }

    /// Whether the map contains the given key.
    #[inline(always)]
    pub fn contains_key<Q>(&self, key: &Q) -> bool
    where
        K: Borrow<Q>,
        Q: Hash + Eq + Ord + ?Sized,
    {
        dispatch!(self, contains_key, key)
    }

    /// Number of elements in the map.
    #[inline]
    pub fn len(&self) -> usize {
        dispatch!(self, len)
    }

    /// Whether the map is empty.
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Number of elements the map can hold without rehashing.
    #[inline]
    pub fn capacity(&self) -> usize {
        dispatch!(self, capacity)
    }

    /// Remove all elements, keeping allocated memory.
    pub fn clear(&mut self) {
        dispatch_mut!(self, clear)
    }

    /// Which backend is currently active.
    pub fn map_type(&self) -> MapType {
        match &self.inner {
            Inner::Ufm(_) => MapType::Ufm,
            Inner::Splitsies(_) => MapType::Splitsies,
            Inner::Ipo(_) => MapType::Ipo,
            Inner::Tomb(_) => MapType::Tomb,
            Inner::Gaps(_) => MapType::Gaps,
            Inner::Ipo64(_) => MapType::Ipo64,
            Inner::FlatBTree(_) => MapType::FlatBTree,
        }
    }

    /// Reserves capacity for at least `additional` more elements.
    ///
    /// For `Auto` backends, this may transition to a different backend
    /// if the new capacity crosses a policy threshold.
    pub fn reserve(&mut self, additional: usize) {
        let needed = self
            .len()
            .checked_add(additional)
            .expect("capacity overflow");
        let Backend::Auto(policy) = &self.backend else {
            return dispatch_mut!(self, reserve, additional);
        };
        let capacity = self.policy_capacity();
        let reserve_first = needed <= capacity;
        if reserve_first {
            // A request within the physical slots may need cleanup or growth.
            dispatch_mut!(self, reserve, additional);
            if self.policy_capacity() <= capacity {
                return;
            }
        }

        // Use the requested total, not the backend's rounded allocation, as
        // before. Large requests can still migrate without growing twice.
        let desired = policy.backend_for(needed);
        if desired != self.map_type() {
            self.transition_to(desired, needed);
        } else if !reserve_first {
            dispatch_mut!(self, reserve, additional);
        }
    }

    /// Shrinks the capacity as much as possible.
    pub fn shrink_to_fit(&mut self) {
        dispatch_mut!(self, shrink_to_fit)
    }

    /// Iterate over key-value pairs.
    pub fn iter(&self) -> Iter<'_, K, V> {
        match &self.inner {
            Inner::Ufm(m) => Iter::Ufm(m.iter()),
            Inner::Splitsies(m) => Iter::Splitsies(m.iter()),
            Inner::Ipo(m) => Iter::Ipo(m.iter()),
            Inner::Tomb(m) => Iter::Tomb(m.iter()),
            Inner::Gaps(m) => Iter::Gaps(m.iter()),
            Inner::Ipo64(m) => Iter::Ipo64(m.iter()),
            Inner::FlatBTree(m) => Iter::FlatBTree(m.iter()),
        }
    }

    /// Iterate over key-value pairs with mutable values.
    pub fn iter_mut(&mut self) -> IterMut<'_, K, V> {
        match &mut self.inner {
            Inner::Ufm(m) => IterMut::Ufm(m.iter_mut()),
            Inner::Splitsies(m) => IterMut::Splitsies(m.iter_mut()),
            Inner::Ipo(m) => IterMut::Ipo(m.iter_mut()),
            Inner::Tomb(m) => IterMut::Tomb(m.iter_mut()),
            Inner::Gaps(m) => IterMut::Gaps(m.iter_mut()),
            Inner::Ipo64(m) => IterMut::Ipo64(m.iter_mut()),
            Inner::FlatBTree(m) => IterMut::FlatBTree(m.iter_mut()),
        }
    }

    /// Iterate over keys.
    pub fn keys(&self) -> impl Iterator<Item = &K> {
        self.iter().map(|(k, _)| k)
    }

    /// Iterate over values.
    pub fn values(&self) -> impl Iterator<Item = &V> {
        self.iter().map(|(_, v)| v)
    }

    /// Iterate over mutable values.
    pub fn values_mut(&mut self) -> impl Iterator<Item = &mut V> {
        self.iter_mut().map(|(_, v)| v)
    }

    /// Retains only the elements specified by the predicate.
    pub fn retain<F>(&mut self, f: F)
    where
        F: FnMut(&K, &mut V) -> bool,
    {
        dispatch_mut!(self, retain, f)
    }

    /// Tries to insert a key-value pair, failing if the key already exists.
    pub fn try_insert(
        &mut self,
        key: K,
        value: V,
    ) -> Result<(), crate::traits::OccupiedError<K, V>> {
        if matches!(self.backend, Backend::Pinned) {
            return dispatch_mut!(self, try_insert, key, value);
        }
        let cap_before = self.policy_capacity();
        dispatch_mut!(self, try_insert, key, value)?;
        self.check_growth(cap_before);
        Ok(())
    }

    /// Gets the given key's corresponding entry in the map for in-place
    /// manipulation. In a policy-driven map, obtaining a vacant entry does
    /// not grow the map. Inserting through it re-evaluates the policy if the
    /// table grows, just like [`Self::insert`].
    pub fn entry(&mut self, key: K) -> Entry<'_, K, V> {
        // A vacant entry must be able to replace the backend without holding
        // a borrow into it. Keep the existing dispatch for occupied and pinned entries.
        if matches!(self.backend, Backend::Auto(_)) && !self.contains_key(&key) {
            return Entry::Vacant(VacantEntry::Auto(auto_entry::Vacant { map: self, key }));
        }
        match &mut self.inner {
            Inner::Ufm(m) => match m.entry(key) {
                crate::map::Entry::Occupied(e) => Entry::Occupied(OccupiedEntry::Ufm(e)),
                crate::map::Entry::Vacant(e) => Entry::Vacant(VacantEntry::Ufm(e)),
            },
            Inner::Splitsies(m) => match m.entry(key) {
                crate::split_overflow::map::Entry::Occupied(e) => {
                    Entry::Occupied(OccupiedEntry::Splitsies(e))
                }
                crate::split_overflow::map::Entry::Vacant(e) => {
                    Entry::Vacant(VacantEntry::Splitsies(e))
                }
            },
            Inner::Ipo(m) => match m.entry(key) {
                crate::in_place_overflow::map::Entry::Occupied(e) => {
                    Entry::Occupied(OccupiedEntry::Ipo(e))
                }
                crate::in_place_overflow::map::Entry::Vacant(e) => {
                    Entry::Vacant(VacantEntry::Ipo(e))
                }
            },
            Inner::Tomb(m) => match m.entry(key) {
                crate::generic_map::Entry::Occupied(e) => Entry::Occupied(OccupiedEntry::Tomb(e)),
                crate::generic_map::Entry::Vacant(e) => Entry::Vacant(VacantEntry::Tomb(e)),
            },
            Inner::Gaps(m) => match m.entry(key) {
                crate::gaps::map::Entry::Occupied(e) => Entry::Occupied(OccupiedEntry::Gaps(e)),
                crate::gaps::map::Entry::Vacant(e) => Entry::Vacant(VacantEntry::Gaps(e)),
            },
            Inner::Ipo64(m) => match m.entry(key) {
                crate::ipo64::map::Entry::Occupied(e) => Entry::Occupied(OccupiedEntry::Ipo64(e)),
                crate::ipo64::map::Entry::Vacant(e) => Entry::Vacant(VacantEntry::Ipo64(e)),
            },
            Inner::FlatBTree(m) => match m.entry(key) {
                crate::flat_btree::map::Entry::Occupied(e) => {
                    Entry::Occupied(OccupiedEntry::FlatBTree(e))
                }
                crate::flat_btree::map::Entry::Vacant(e) => {
                    Entry::Vacant(VacantEntry::FlatBTree(e))
                }
            },
        }
    }

    /// Creates a consuming iterator over the keys.
    pub fn into_keys(self) -> impl Iterator<Item = K> {
        self.into_iter().map(|(k, _)| k)
    }

    /// Creates a consuming iterator over the values.
    pub fn into_values(self) -> impl Iterator<Item = V> {
        self.into_iter().map(|(_, v)| v)
    }

    /// Clears the map, returning all key-value pairs as an iterator.
    pub fn drain(&mut self) -> impl Iterator<Item = (K, V)> {
        let items: Vec<(K, V)> = match &mut self.inner {
            Inner::Ufm(m) => m.drain().collect(),
            Inner::Splitsies(m) => m.drain().collect(),
            Inner::Ipo(m) => m.drain().collect(),
            Inner::Tomb(m) => m.drain().collect(),
            Inner::Gaps(m) => m.drain().collect(),
            Inner::Ipo64(m) => m.drain().collect(),
            Inner::FlatBTree(m) => m.drain().collect(),
        };
        items.into_iter()
    }

    // ── Sorted operations (require FlatBTree backend) ──────────────────────

    /// Returns the first (minimum) key-value pair.
    ///
    /// # Panics
    ///
    /// Panics if the current backend is not [`FlatBTree`]. Use
    /// [`OptiMap::flat_btree`] or [`Hint::Sorted`] to guarantee a sorted backend.
    pub fn first_key_value(&self) -> Option<(&K, &V)> {
        match &self.inner {
            Inner::FlatBTree(m) => m.first_key_value(),
            _ => not_flat_btree("first_key_value"),
        }
    }

    /// Returns the last (maximum) key-value pair.
    ///
    /// # Panics
    ///
    /// Panics if the current backend is not [`FlatBTree`].
    pub fn last_key_value(&self) -> Option<(&K, &V)> {
        match &self.inner {
            Inner::FlatBTree(m) => m.last_key_value(),
            _ => not_flat_btree("last_key_value"),
        }
    }

    /// Removes and returns the first (minimum) key-value pair.
    ///
    /// # Panics
    ///
    /// Panics if the current backend is not [`FlatBTree`].
    pub fn pop_first(&mut self) -> Option<(K, V)> {
        match &mut self.inner {
            Inner::FlatBTree(m) => m.pop_first(),
            _ => not_flat_btree("pop_first"),
        }
    }

    /// Removes and returns the last (maximum) key-value pair.
    ///
    /// # Panics
    ///
    /// Panics if the current backend is not [`FlatBTree`].
    pub fn pop_last(&mut self) -> Option<(K, V)> {
        match &mut self.inner {
            Inner::FlatBTree(m) => m.pop_last(),
            _ => not_flat_btree("pop_last"),
        }
    }

    /// Iterate over all key-value pairs in sorted order.
    ///
    /// # Panics
    ///
    /// Panics if the current backend is not [`FlatBTree`].
    pub fn iter_sorted(&self) -> impl Iterator<Item = (&K, &V)> {
        match &self.inner {
            Inner::FlatBTree(m) => {
                let iter: crate::flat_btree::map::Iter<'_, K, V> = m.iter();
                iter
            }
            _ => not_flat_btree("iter_sorted"),
        }
    }

    /// Iterate over key-value pairs within the given range, in sorted order.
    ///
    /// # Panics
    ///
    /// Panics if the current backend is not [`FlatBTree`].
    pub fn range<'a, Q, R>(&'a self, range: R) -> impl Iterator<Item = (&'a K, &'a V)>
    where
        K: Borrow<Q> + 'a,
        Q: Ord + ?Sized,
        R: std::ops::RangeBounds<Q> + 'a,
    {
        match &self.inner {
            Inner::FlatBTree(m) => {
                let iter: crate::flat_btree::map::RangeIter<'_, K, V> = m.range(range);
                iter
            }
            _ => not_flat_btree("range"),
        }
    }

    /// Iterate over key-value pairs within the given range, yielding mutable
    /// values, in sorted order.
    ///
    /// # Panics
    ///
    /// Panics if the current backend is not [`FlatBTree`].
    pub fn range_mut<'a, Q, R>(&'a mut self, range: R) -> impl Iterator<Item = (&'a K, &'a mut V)>
    where
        K: Borrow<Q> + 'a,
        Q: Ord + ?Sized,
        R: std::ops::RangeBounds<Q> + 'a,
    {
        match &mut self.inner {
            Inner::FlatBTree(m) => {
                let iter: crate::flat_btree::map::RangeIterMut<'_, K, V> = m.range_mut(range);
                iter
            }
            _ => not_flat_btree("range_mut"),
        }
    }

    /// Splits the map at `at`, keeping keys `< at` in `self` and returning
    /// a new map with keys `>= at`.
    ///
    /// # Panics
    ///
    /// Panics if the current backend is not [`FlatBTree`].
    pub fn split_off<Q>(&mut self, at: &Q) -> Self
    where
        K: Borrow<Q>,
        Q: Ord + ?Sized,
    {
        match &mut self.inner {
            Inner::FlatBTree(m) => {
                let other = m.split_off(at);
                OptiMap {
                    inner: Inner::FlatBTree(other),
                    backend: Backend::Pinned,
                }
            }
            _ => not_flat_btree("split_off"),
        }
    }

    /// Moves all entries from `other` into `self`, leaving `other` empty.
    ///
    /// On key collision, `other`'s value wins (matching
    /// [`std::collections::BTreeMap::append`]).
    ///
    /// # Panics
    ///
    /// Panics if either `self` or `other` has a non-[`FlatBTree`] backend.
    pub fn append(&mut self, other: &mut Self) {
        match (&mut self.inner, &mut other.inner) {
            (Inner::FlatBTree(a), Inner::FlatBTree(b)) => a.append(b),
            _ => not_flat_btree("append"),
        }
    }

    // ── Private helpers ────────────────────────────────────────────────────

    /// Drain all entries from the current backend and re-insert into a new one.
    fn transition_to(&mut self, map_type: MapType, capacity: usize) {
        let old = mem::replace(&mut self.inner, build_inner::<K, V>(map_type, capacity));
        let entries: Vec<(K, V)> = match old {
            Inner::Ufm(mut m) => m.drain().collect(),
            Inner::Splitsies(mut m) => m.drain().collect(),
            Inner::Ipo(mut m) => m.drain().collect(),
            Inner::Tomb(mut m) => m.drain().collect(),
            Inner::Gaps(mut m) => m.drain().collect(),
            Inner::Ipo64(mut m) => m.drain().collect(),
            Inner::FlatBTree(mut m) => m.drain().collect(),
        };
        for (k, v) in entries {
            dispatch_mut!(self, insert, k, v);
        }
    }
}

// ── Default, Debug, Clone ──────────────────────────────────────────────────

impl<K: Hash + Eq + Ord + Clone, V> Default for OptiMap<K, V> {
    fn default() -> Self {
        Self::new()
    }
}

impl<K: Hash + Eq + Ord + Clone + fmt::Debug, V: fmt::Debug> fmt::Debug for OptiMap<K, V> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut map = f.debug_map();
        match &self.inner {
            Inner::Ufm(m) => {
                for (k, v) in m.iter() {
                    map.entry(k, v);
                }
            }
            Inner::Splitsies(m) => {
                for (k, v) in m.iter() {
                    map.entry(k, v);
                }
            }
            Inner::Ipo(m) => {
                for (k, v) in m.iter() {
                    map.entry(k, v);
                }
            }
            Inner::Tomb(m) => {
                for (k, v) in m.iter() {
                    map.entry(k, v);
                }
            }
            Inner::Gaps(m) => {
                for (k, v) in m.iter() {
                    map.entry(k, v);
                }
            }
            Inner::Ipo64(m) => {
                for (k, v) in m.iter() {
                    map.entry(k, v);
                }
            }
            Inner::FlatBTree(m) => {
                for (k, v) in m.iter() {
                    map.entry(k, v);
                }
            }
        }
        map.finish()
    }
}

impl<K: Hash + Eq + Ord + Clone, V: Clone> Clone for OptiMap<K, V> {
    fn clone(&self) -> Self {
        OptiMap {
            inner: match &self.inner {
                Inner::Ufm(m) => Inner::Ufm(m.clone()),
                Inner::Splitsies(m) => Inner::Splitsies(m.clone()),
                Inner::Ipo(m) => Inner::Ipo(m.clone()),
                Inner::Tomb(m) => Inner::Tomb(m.clone()),
                Inner::Gaps(m) => Inner::Gaps(m.clone()),
                Inner::Ipo64(m) => Inner::Ipo64(m.clone()),
                Inner::FlatBTree(m) => Inner::FlatBTree(m.clone()),
            },
            backend: self.backend.clone(),
        }
    }
}

impl<K: Hash + Eq + Ord + Clone, V: PartialEq> PartialEq for OptiMap<K, V> {
    fn eq(&self, other: &Self) -> bool {
        if self.len() != other.len() {
            return false;
        }
        // Compare by iterating self and looking up each key in other
        let mut eq = true;
        macro_rules! check_eq {
            ($m:expr) => {
                for (k, v) in $m.iter() {
                    match other.get(k) {
                        Some(v2) if v == v2 => {}
                        _ => {
                            eq = false;
                            break;
                        }
                    }
                }
            };
        }
        match &self.inner {
            Inner::Ufm(m) => check_eq!(m),
            Inner::Splitsies(m) => check_eq!(m),
            Inner::Ipo(m) => check_eq!(m),
            Inner::Tomb(m) => check_eq!(m),
            Inner::Gaps(m) => check_eq!(m),
            Inner::Ipo64(m) => check_eq!(m),
            Inner::FlatBTree(m) => check_eq!(m),
        }
        eq
    }
}

impl<K: Hash + Eq + Ord + Clone, V: Eq> Eq for OptiMap<K, V> {}

impl<K: Hash + Eq + Ord + Clone, V> FromIterator<(K, V)> for OptiMap<K, V> {
    fn from_iter<I: IntoIterator<Item = (K, V)>>(iter: I) -> Self {
        let iter = iter.into_iter();
        let (lower, _) = iter.size_hint();
        let mut map = Self::with_capacity(lower);
        for (k, v) in iter {
            map.insert(k, v);
        }
        map
    }
}

impl<K: Hash + Eq + Ord + Clone, V> Extend<(K, V)> for OptiMap<K, V> {
    fn extend<I: IntoIterator<Item = (K, V)>>(&mut self, iter: I) {
        for (k, v) in iter {
            self.insert(k, v);
        }
    }
}

impl<K: Hash + Eq + Ord + Clone, V> IntoIterator for OptiMap<K, V> {
    type Item = (K, V);
    type IntoIter = IntoIter<K, V>;

    fn into_iter(self) -> Self::IntoIter {
        match self.inner {
            Inner::Ufm(m) => IntoIter::Ufm(m.into_iter()),
            Inner::Splitsies(m) => IntoIter::Splitsies(m.into_iter()),
            Inner::Ipo(m) => IntoIter::Ipo(m.into_iter()),
            Inner::Tomb(m) => IntoIter::Tomb(m.into_iter()),
            Inner::Gaps(m) => IntoIter::Gaps(m.into_iter()),
            Inner::Ipo64(m) => IntoIter::Ipo64(m.into_iter()),
            Inner::FlatBTree(m) => IntoIter::FlatBTree(m.into_iter()),
        }
    }
}

impl<K, Q, V> std::ops::Index<&Q> for OptiMap<K, V>
where
    K: Hash + Eq + Ord + Clone + Borrow<Q>,
    Q: Hash + Eq + Ord + ?Sized,
{
    type Output = V;

    fn index(&self, key: &Q) -> &V {
        self.get(key).expect("no entry found for key")
    }
}

// ── Map facade trait impl ──────────────────────────────────────────────────
//
// `HashedMap` is intentionally NOT implemented for `OptiMap`. With FlatBTree
// in the variant set, dispatch into FlatBTree requires `K: Ord + Clone` and
// `Q: Ord` — bounds the `HashedMap` trait can't express. Generic code that
// wants a universal `<M: ...>` bound for OptiMap should use `Map` instead.

impl<K: Hash + Eq + Ord + Clone, V> crate::Map<K, V> for OptiMap<K, V> {
    fn new() -> Self {
        OptiMap::new()
    }
    fn with_capacity(capacity: usize) -> Self {
        OptiMap::with_capacity(capacity)
    }
    #[inline]
    fn insert(&mut self, key: K, value: V) -> Option<V> {
        OptiMap::insert(self, key, value)
    }
    #[inline]
    fn get<Q>(&self, key: &Q) -> Option<&V>
    where
        K: Borrow<Q>,
        Q: Hash + Eq + Ord + ?Sized,
    {
        OptiMap::get(self, key)
    }
    #[inline]
    fn get_key_value<Q>(&self, key: &Q) -> Option<(&K, &V)>
    where
        K: Borrow<Q>,
        Q: Hash + Eq + Ord + ?Sized,
    {
        OptiMap::get_key_value(self, key)
    }
    #[inline]
    fn get_mut<Q>(&mut self, key: &Q) -> Option<&mut V>
    where
        K: Borrow<Q>,
        Q: Hash + Eq + Ord + ?Sized,
    {
        OptiMap::get_mut(self, key)
    }
    #[inline]
    fn remove<Q>(&mut self, key: &Q) -> Option<V>
    where
        K: Borrow<Q>,
        Q: Hash + Eq + Ord + ?Sized,
    {
        OptiMap::remove(self, key)
    }
    #[inline]
    fn remove_entry<Q>(&mut self, key: &Q) -> Option<(K, V)>
    where
        K: Borrow<Q>,
        Q: Hash + Eq + Ord + ?Sized,
    {
        OptiMap::remove_entry(self, key)
    }
    #[inline]
    fn contains_key<Q>(&self, key: &Q) -> bool
    where
        K: Borrow<Q>,
        Q: Hash + Eq + Ord + ?Sized,
    {
        OptiMap::contains_key(self, key)
    }
    fn try_insert(&mut self, key: K, value: V) -> Result<(), crate::traits::OccupiedError<K, V>> {
        OptiMap::try_insert(self, key, value)
    }
    #[inline]
    fn len(&self) -> usize {
        OptiMap::len(self)
    }
    #[inline]
    fn capacity(&self) -> usize {
        OptiMap::capacity(self)
    }
    fn clear(&mut self) {
        OptiMap::clear(self)
    }
    fn reserve(&mut self, additional: usize) {
        OptiMap::reserve(self, additional)
    }
    fn shrink_to_fit(&mut self) {
        OptiMap::shrink_to_fit(self)
    }
    fn iter<'a>(&'a self) -> impl Iterator<Item = (&'a K, &'a V)>
    where
        K: 'a,
        V: 'a,
    {
        OptiMap::iter(self)
    }
    fn iter_mut<'a>(&'a mut self) -> impl Iterator<Item = (&'a K, &'a mut V)>
    where
        K: 'a,
        V: 'a,
    {
        OptiMap::iter_mut(self)
    }
    fn retain<F>(&mut self, f: F)
    where
        F: FnMut(&K, &mut V) -> bool,
    {
        OptiMap::retain(self, f)
    }
    fn drain(&mut self) -> impl Iterator<Item = (K, V)> {
        OptiMap::drain(self)
    }
    fn into_keys(self) -> impl Iterator<Item = K> {
        OptiMap::into_keys(self)
    }
    fn into_values(self) -> impl Iterator<Item = V> {
        OptiMap::into_values(self)
    }
}

// ── Private helpers ────────────────────────────────────────────────────────

/// Cold path: panics with a clear message when a sorted-only method is called
/// on a non-FlatBTree backend. The `!` return type coerces to any concrete
/// iterator or value type.
#[cold]
#[track_caller]
fn not_flat_btree(method: &str) -> ! {
    panic!(
        "{method} requires a FlatBTree backend. \
         Use OptiMap::flat_btree() or Hint::Sorted to guarantee a sorted backend."
    )
}

// ── Tests ──────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn basic_auto() {
        let mut map = OptiMap::new();
        map.insert("hello", 42);
        map.insert("world", 99);
        assert_eq!(map.get("hello"), Some(&42));
        assert_eq!(map.get("world"), Some(&99));
        assert_eq!(map.len(), 2);
        assert!(!map.is_empty());
    }

    #[test]
    fn make_perfect_bucketed_round_trip() {
        let mut map: OptiMap<u64, u64> = OptiMap::new();
        for i in 0..1000u64 {
            map.insert(i, i.wrapping_mul(31));
        }
        let perfect = map.make_perfect_bucketed().expect("default λ should build");
        assert_eq!(perfect.len(), 1000);
        for i in 0..1000u64 {
            assert_eq!(perfect.get(&i), Some(&i.wrapping_mul(31)));
        }
        assert_eq!(perfect.get(&9999), None);
    }

    #[test]
    fn make_perfect_bucketed_with_custom_lambda() {
        let mut map: OptiMap<u64, u64> = OptiMap::new();
        for i in 0..500u64 {
            map.insert(i, i);
        }
        let config = crate::BucketedConfig::default().with_lambda(8.0);
        let perfect = map
            .make_perfect_bucketed_with(&config)
            .expect("λ=8 should build for well-mixed input");
        for i in 0..500u64 {
            assert_eq!(perfect.get(&i), Some(&i));
        }
    }

    #[test]
    fn make_perfect_multilevel_bucketed_round_trip() {
        let mut map: OptiMap<u64, u64> = OptiMap::new();
        for i in 0..1000u64 {
            map.insert(i, i.wrapping_mul(31));
        }
        let perfect = map
            .make_perfect_multilevel_bucketed()
            .expect("default (λ₀=8, λ₁=4) should build");
        assert_eq!(perfect.len(), 1000);
        for i in 0..1000u64 {
            assert_eq!(perfect.get(&i), Some(&i.wrapping_mul(31)));
        }
        assert_eq!(perfect.get(&9999), None);
    }

    #[test]
    fn make_perfect_multilevel_bucketed_with_high_lambda_uses_level_1() {
        let mut map: OptiMap<u64, u64> = OptiMap::new();
        for i in 0..2000u64 {
            map.insert(i, i);
        }
        let config = crate::MultilevelBucketedConfig::default().with_lambda_0(14.0);
        let perfect = map
            .make_perfect_multilevel_bucketed_with(&config)
            .expect("λ₀=14 should build, with overflow into level 1");
        assert!(perfect.has_level_1(), "λ₀=14 at n=2000 should overflow");
        for i in 0..2000u64 {
            assert_eq!(perfect.get(&i), Some(&i));
        }
    }

    #[test]
    fn pinned_backends() {
        for mt in [
            MapType::Ufm,
            MapType::Splitsies,
            MapType::Ipo,
            MapType::Tomb,
            MapType::Gaps,
            MapType::Ipo64,
        ] {
            let mut map = OptiMap::<u64, u64>::with_type(mt);
            for i in 0..100 {
                map.insert(i, i * 2);
            }
            assert_eq!(map.len(), 100);
            assert_eq!(map.map_type(), mt);
            assert_eq!(map.get(&50), Some(&100));
        }
    }

    #[test]
    fn named_constructors() {
        assert_eq!(OptiMap::<u64, u64>::ufm().map_type(), MapType::Ufm);
        assert_eq!(
            OptiMap::<u64, u64>::splitsies().map_type(),
            MapType::Splitsies
        );
        assert_eq!(OptiMap::<u64, u64>::ipo().map_type(), MapType::Ipo);
        assert_eq!(OptiMap::<u64, u64>::tomb().map_type(), MapType::Tomb);
        assert_eq!(OptiMap::<u64, u64>::gaps().map_type(), MapType::Gaps);
        assert_eq!(OptiMap::<u64, u64>::ipo64().map_type(), MapType::Ipo64);
    }

    #[test]
    fn hint_constructors() {
        let m = OptiMap::<u64, u64>::with_hint(Hint::ReadHeavy);
        assert_eq!(m.map_type(), MapType::Tomb);

        let m = OptiMap::<u64, u64>::with_hint(Hint::WriteHeavy);
        assert_eq!(m.map_type(), MapType::Tomb);

        let m = OptiMap::<u64, u64>::with_hint(Hint::MissHeavy);
        assert_eq!(m.map_type(), MapType::Ipo);

        let m = OptiMap::<u64, u64>::with_hint(Hint::LowLatency);
        assert_eq!(m.map_type(), MapType::FlatBTree);

        let m = OptiMap::<u64, u64>::with_hint(Hint::Churn);
        assert_eq!(m.map_type(), MapType::Splitsies);

        let m = OptiMap::<u64, u64>::with_hint(Hint::Iteration);
        assert_eq!(m.map_type(), MapType::Gaps);
    }

    #[test]
    fn remove_and_contains() {
        let mut map = OptiMap::new();
        map.insert(1u64, 10u64);
        map.insert(2, 20);
        assert!(map.contains_key(&1));
        assert_eq!(map.remove(&1), Some(10));
        assert!(!map.contains_key(&1));
        assert_eq!(map.len(), 1);
    }

    #[test]
    fn clear_and_capacity() {
        let mut map = OptiMap::<u64, u64>::with_capacity(100);
        assert!(map.capacity() >= 100);
        for i in 0..50 {
            map.insert(i, i);
        }
        map.clear();
        assert!(map.is_empty());
        assert!(map.capacity() >= 100);
    }

    #[test]
    fn iter() {
        let mut map = OptiMap::new();
        for i in 0u64..100 {
            map.insert(i, i * 3);
        }
        let mut pairs: Vec<(u64, u64)> = map.iter().map(|(&k, &v)| (k, v)).collect();
        pairs.sort();
        assert_eq!(pairs.len(), 100);
        assert_eq!(pairs[0], (0, 0));
        assert_eq!(pairs[99], (99, 297));
    }

    #[test]
    fn iter_mut() {
        let mut map = OptiMap::new();
        for i in 0u64..10 {
            map.insert(i, i);
        }
        for (_, v) in map.iter_mut() {
            *v *= 10;
        }
        assert_eq!(map.get(&5), Some(&50));
    }

    #[test]
    fn retain() {
        let mut map: OptiMap<u64, u64> = (0..20).map(|i| (i, i)).collect();
        map.retain(|&k, _| k % 2 == 0);
        assert_eq!(map.len(), 10);
        assert!(map.contains_key(&0));
        assert!(!map.contains_key(&1));
    }

    #[test]
    fn drain() {
        let mut map: OptiMap<u64, u64> = (0..50).map(|i| (i, i)).collect();
        let mut drained: Vec<(u64, u64)> = map.drain().collect();
        drained.sort();
        assert_eq!(drained.len(), 50);
        assert!(map.is_empty());
    }

    #[test]
    fn from_iter_and_extend() {
        let mut map: OptiMap<u64, u64> = vec![(1, 10), (2, 20)].into_iter().collect();
        assert_eq!(map.len(), 2);
        map.extend(vec![(3, 30), (4, 40)]);
        assert_eq!(map.len(), 4);
        assert_eq!(map.get(&3), Some(&30));
    }

    #[test]
    fn clone_and_eq() {
        let map: OptiMap<u64, u64> = (0..100).map(|i| (i, i)).collect();
        let map2 = map.clone();
        assert_eq!(map, map2);
    }

    #[test]
    fn auto_default_is_tomb_everywhere() {
        // Auto is single-band Tomb per sweep-2026-05-13 — verify the default
        // does not band-switch with capacity. (Multi-band behavior is
        // exercised via custom policies in the tests below.)
        for cap in [0, 100, 10_000, 500_000, 2_000_000] {
            let m = OptiMap::<u64, u64>::with_capacity(cap);
            assert_eq!(
                m.map_type(),
                MapType::Tomb,
                "Auto default should pin Tomb at cap={cap}",
            );
        }
    }

    #[test]
    fn read_write_heavy_pin_tomb_at_all_caps() {
        // ReadHeavy / WriteHeavy are single-band Tomb per sweep-2026-06-02:
        // Tomb matches or beats TombWide on lookup_hit at every measured N,
        // and ties or beats hashbrown at 10M.
        for cap in [0, 10_000, 500_000, 5_000_000] {
            let m = OptiMap::<u64, u64>::with_capacity_and_hint(cap, Hint::ReadHeavy);
            assert_eq!(m.map_type(), MapType::Tomb, "ReadHeavy at cap={cap}");
            let m = OptiMap::<u64, u64>::with_capacity_and_hint(cap, Hint::WriteHeavy);
            assert_eq!(m.map_type(), MapType::Tomb, "WriteHeavy at cap={cap}");
        }
    }

    #[test]
    fn miss_heavy_pins_ipo() {
        // MissHeavy → Ipo (TombWide, HighTomb). Per sweep-2026-06-02, wins
        // lookup_miss vs Tomb at 500K–10M by 1.16–1.49×.
        for cap in [0, 10_000, 5_000_000] {
            let m = OptiMap::<u64, u64>::with_capacity_and_hint(cap, Hint::MissHeavy);
            assert_eq!(m.map_type(), MapType::Ipo, "MissHeavy at cap={cap}");
        }
    }

    #[test]
    fn low_latency_pins_flat_btree() {
        // LowLatency → FlatBTree for jitter-free per-op cost (no resize spikes).
        for cap in [0, 10_000, 5_000_000] {
            let m = OptiMap::<u64, u64>::with_capacity_and_hint(cap, Hint::LowLatency);
            assert_eq!(m.map_type(), MapType::FlatBTree, "LowLatency at cap={cap}");
        }
    }

    #[test]
    fn custom_policy_transition_on_reserve() {
        // Custom policy: Splitsies < 1024, Ipo above. `reserve(...)` past the
        // threshold must trigger a transition without losing data.
        let policy = Policy::new()
            .band(0, MapType::Splitsies)
            .band(1024, MapType::Ipo);
        let mut map = OptiMap::<u8, u8>::with_policy(policy);
        assert_eq!(map.map_type(), MapType::Splitsies);
        for i in 0..10u8 {
            map.insert(i, i);
        }
        let capacity = map.capacity();
        map.reserve(10_000);
        assert_eq!(map.map_type(), MapType::Ipo);
        assert!(map.capacity() > capacity);
        for i in 0..10u8 {
            assert_eq!(map.get(&i), Some(&i), "lost key {i} after transition");
        }
    }

    fn assert_sparse_reserve_keeps_backend(additional: usize) {
        use std::collections::HashMap;

        let policy = Policy::new()
            .band(0, MapType::Splitsies)
            .band(256, MapType::Tomb);
        let pinned = OptiMap::with_type_and_capacity(MapType::Tomb, 512);
        let map = OptiMap::with_policy_and_capacity(policy, 512);
        for mut map in [pinned, map] {
            let mut expected = HashMap::from([(10, 20)]);
            assert_eq!(map.insert(10, 20), None);
            expected.reserve(additional);
            let capacity = map.capacity();
            assert_eq!(map.map_type(), MapType::Tomb);
            crate::Map::reserve(&mut map, additional);
            assert_eq!(map.len(), expected.len());
            assert_eq!(map.get(&10), expected.get(&10));
            assert_eq!((map.map_type(), map.capacity()), (MapType::Tomb, capacity));

            assert_eq!(map.insert(11, 21), expected.insert(11, 21));
            assert_eq!(map.len(), expected.len());
            assert_eq!(map.get(&10), expected.get(&10));
            assert_eq!(map.get(&11), expected.get(&11));
            assert_eq!((map.map_type(), map.capacity()), (MapType::Tomb, capacity));
        }
    }

    #[test]
    fn custom_policy_reserve_zero_keeps_sparse_backend() {
        assert_sparse_reserve_keeps_backend(0);
    }

    #[test]
    fn custom_policy_reserve_one_keeps_sparse_backend() {
        assert_sparse_reserve_keeps_backend(1);
    }

    #[test]
    fn custom_policy_reserve_uses_backend_load_limit() {
        let capacity =
            OptiMap::<usize, usize>::with_type_and_capacity(MapType::Tomb, 256).policy_capacity();
        let policy = Policy::new()
            .band(0, MapType::Splitsies)
            .band(256, MapType::Tomb)
            .band(capacity + 1, MapType::Ipo);
        let mut map = OptiMap::with_policy_and_capacity(policy, 256);
        for key in 0..capacity / 2 {
            map.insert(key, key + 1);
        }
        assert_eq!(map.policy_capacity(), capacity);
        assert!(map.capacity() < capacity);
        // Filling every physical slot would exceed the Tomb load limit.
        map.reserve(capacity - map.len());
        assert!(map.capacity() > capacity);
        // The rounded allocation crossed the upper band, but the request did not.
        assert_eq!(map.map_type(), MapType::Tomb);
        assert_eq!(map.len(), capacity / 2);
        for key in 0..map.len() {
            assert_eq!(map.get(&key), Some(&(key + 1)));
        }
    }

    #[test]
    fn custom_policy_reserve_crosses_band_at_physical_capacity() {
        let capacity =
            OptiMap::<usize, usize>::with_type_and_capacity(MapType::Tomb, 8).policy_capacity();
        assert!(capacity > 8);
        let policy = Policy::new()
            .band(0, MapType::Tomb)
            .band(capacity, MapType::Ipo);
        let mut map = OptiMap::with_policy_and_capacity(policy, 8);
        map.insert(10, 20);
        assert_eq!(
            (map.map_type(), map.policy_capacity()),
            (MapType::Tomb, capacity)
        );
        map.reserve(1);
        assert_eq!(
            (map.map_type(), map.policy_capacity()),
            (MapType::Tomb, capacity)
        );

        map.reserve(capacity - map.len());
        assert_eq!(map.map_type(), MapType::Ipo);
        assert!(map.capacity() > capacity);
        assert_eq!(map.len(), 1);
        assert_eq!(map.get(&10), Some(&20));
    }

    #[test]
    fn custom_policy_reserve_rejects_size_overflow() {
        let policy = Policy::new()
            .band(0, MapType::Splitsies)
            .band(256, MapType::Tomb);
        let mut map = OptiMap::with_policy_and_capacity(policy, 512);
        map.insert(10, 20);
        let capacity = map.capacity();
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            map.reserve(usize::MAX);
        }));
        assert!(result.is_err(), "reserve accepted an overflowing total");
        assert_eq!((map.map_type(), map.capacity()), (MapType::Tomb, capacity));
        assert_eq!(map.len(), 1);
        assert_eq!(map.get(&10), Some(&20));
    }

    #[test]
    fn custom_policy_drives_transitions() {
        // User-defined policy: stay on Ipo64 until 500 entries, then UFM.
        let policy = Policy::new()
            .band(0, MapType::Ipo64)
            .band(500, MapType::Ufm);
        let mut map = OptiMap::<u64, u64>::with_policy(policy);
        assert_eq!(map.map_type(), MapType::Ipo64);
        for i in 0..1_000u64 {
            map.insert(i, i);
        }
        assert_eq!(
            map.map_type(),
            MapType::Ufm,
            "custom policy should drive transition at user-specified band"
        );
        for i in 0..1_000u64 {
            assert_eq!(map.get(&i), Some(&i));
        }
    }

    #[test]
    fn insertion_uses_physical_slots_at_first_growth() {
        let mut control = OptiMap::with_type_and_capacity(MapType::Splitsies, 1);
        let limit = control.capacity();
        for key in 0..=limit {
            control.insert(key, key);
        }
        let threshold = control.policy_capacity();
        assert!(control.capacity() < threshold);
        let policy = Policy::new()
            .band(0, MapType::Splitsies)
            .band(threshold, MapType::Ipo);
        let mut map = OptiMap::with_policy_and_capacity(policy, 1);
        for key in 0..limit {
            map.insert(key, key);
        }
        assert_eq!(map.map_type(), MapType::Splitsies);
        let mut via_try = map.clone();
        let mut via_entry = map.clone();
        map.insert(limit, limit);
        via_try.try_insert(limit, limit).unwrap();
        via_entry.entry(limit).or_insert(limit);
        for grown in [map, via_try, via_entry] {
            assert_eq!(grown.map_type(), MapType::Ipo);
            assert_eq!(grown.len(), limit + 1);
            for key in 0..=limit {
                assert_eq!(grown.get(&key), Some(&key));
            }
        }
    }

    #[test]
    fn try_insert_crosses_policy_band() {
        use std::collections::HashMap;

        const THRESHOLD: usize = 32;
        let policy = Policy::new()
            .band(0, MapType::Splitsies)
            .band(THRESHOLD, MapType::Ipo);
        let mut map = OptiMap::with_policy_and_capacity(policy, 1);
        let mut expected = HashMap::new();
        assert!((1..THRESHOLD).contains(&map.capacity()));

        for key in 0..=THRESHOLD {
            assert_eq!(map.map_type(), MapType::Splitsies);
            assert_eq!(map.try_insert(key, key + 1), Ok(()));
            expected.insert(key, key + 1);
            let capacity = map.capacity();
            let backend = map.map_type();

            let err = map.try_insert(key, 300).unwrap_err();
            assert_eq!((err.key, err.value), (key, 300));
            assert_eq!((map.capacity(), map.map_type()), (capacity, backend));
            assert_eq!(map.len(), expected.len());
            assert_eq!(
                map.iter().map(|(&k, &v)| (k, v)).collect::<HashMap<_, _>>(),
                expected
            );
            if capacity >= THRESHOLD {
                assert_eq!(backend, MapType::Ipo);
                return;
            }
        }
        panic!("vacant inserts never crossed the threshold");
    }

    #[test]
    fn mixed_operations_across_policy_transitions() {
        use std::collections::HashMap;

        let policy = Policy::new()
            .band(0, MapType::Splitsies)
            .band(64, MapType::Ipo)
            .band(1024, MapType::Tomb);
        let mut map = OptiMap::<u64, u64>::with_policy(policy);
        let mut expected = HashMap::new();
        let assert_contents = |map: &OptiMap<u64, u64>, expected: &HashMap<u64, u64>| {
            let backend = map.map_type();
            assert_eq!(map.len(), expected.len(), "length on {backend:?}");
            let mut actual: Vec<_> = map.iter().collect();
            let mut expected: Vec<_> = expected.iter().collect();
            actual.sort_unstable();
            expected.sort_unstable();
            assert_eq!(actual, expected, "contents on {backend:?}");
        };

        assert_eq!(map.map_type(), MapType::Splitsies);
        assert_eq!(map.insert(0, 0), expected.insert(0, 0));
        let mut fresh_keys = 2..=2048;
        for (round, before, next) in [
            (1, MapType::Splitsies, Some(MapType::Ipo)),
            (2, MapType::Ipo, Some(MapType::Tomb)),
            (3, MapType::Tomb, None),
        ] {
            assert_eq!(map.insert(0, round), expected.insert(0, round));
            assert_eq!(map.remove(&0), expected.remove(&0));
            assert_eq!(map.insert(0, round * 10), expected.insert(0, round * 10));

            // Leave a deleted key absent during migration as well as a reinserted key live.
            assert_eq!(map.insert(1, round), expected.insert(1, round));
            assert_eq!(map.remove(&1), expected.remove(&1));
            assert_eq!(map.map_type(), before);
            assert_contents(&map, &expected);

            let Some(next) = next else { break };
            // Follow actual backend changes rather than assuming a resize schedule.
            for key in fresh_keys.by_ref() {
                assert_eq!(map.insert(key, key * 7), expected.insert(key, key * 7));
                if map.map_type() != before {
                    break;
                }
            }
            assert_eq!(
                map.map_type(),
                next,
                "expected a transition from {before:?}"
            );
            assert_contents(&map, &expected);
        }
    }

    #[test]
    fn policy_backend_for_lookup() {
        // Policy::backend_for is the building block — exercise the band
        // lookup directly so transition logic relies on a tested primitive.
        let p = Policy::new()
            .band(0, MapType::Splitsies)
            .band(1024, MapType::Ipo)
            .band(1_000_000, MapType::Ufm);
        assert_eq!(p.backend_for(0), MapType::Splitsies);
        assert_eq!(p.backend_for(1023), MapType::Splitsies);
        assert_eq!(p.backend_for(1024), MapType::Ipo);
        assert_eq!(p.backend_for(999_999), MapType::Ipo);
        assert_eq!(p.backend_for(1_000_000), MapType::Ufm);
        assert_eq!(p.backend_for(usize::MAX), MapType::Ufm);
    }

    #[test]
    fn policy_backend_for_first_band_boundary() {
        let empty = Policy::new();
        assert_eq!(empty.backend_for(0), MapType::Splitsies);
        assert_eq!(empty.backend_for(8), MapType::Splitsies);

        let zero_first = Policy::new().band(0, MapType::Ufm);
        assert_eq!(zero_first.backend_for(0), MapType::Ufm);

        let policy = Policy::new().band(8, MapType::Ipo);
        for (capacity, expected) in [
            (0, MapType::Splitsies),
            (7, MapType::Splitsies),
            (8, MapType::Ipo),
            (9, MapType::Ipo),
        ] {
            assert_eq!(
                policy.backend_for(capacity),
                expected,
                "capacity {capacity}"
            );
        }
    }

    #[test]
    fn policy_constructor_uses_first_band_boundary() {
        let policy = Policy::new().band(8, MapType::Ipo);
        let empty = OptiMap::<u64, u64>::with_policy(policy.clone());
        let below = OptiMap::<u64, u64>::with_policy_and_capacity(policy.clone(), 7);
        let at = OptiMap::<u64, u64>::with_policy_and_capacity(policy, 8);
        assert_eq!(empty.map_type(), MapType::Splitsies);
        assert_eq!(below.map_type(), MapType::Splitsies);
        assert_eq!(at.map_type(), MapType::Ipo);
    }

    #[test]
    fn policy_band_override() {
        // Re-adding a band at the same min_capacity replaces it.
        let p = Policy::new()
            .band(0, MapType::Splitsies)
            .band(0, MapType::Ipo);
        assert_eq!(p.backend_for(0), MapType::Ipo);
        assert_eq!(p.backend_for(100), MapType::Ipo);
    }

    #[test]
    fn policy_replaces_only_band_at_nonzero_threshold() {
        let empty = Policy::new();
        assert_eq!(format!("{empty:?}"), "Policy { bands: [] }");

        let policy = empty.band(8, MapType::Ipo).band(8, MapType::Ufm);
        assert_eq!(policy.backend_for(7), MapType::Splitsies);
        assert_eq!(policy.backend_for(8), MapType::Ufm);
        assert_eq!(format!("{policy:?}"), "Policy { bands: [(8, Ufm)] }");
    }

    #[test]
    fn policy_adds_second_band_on_either_side() {
        let single = Policy::new().band(8, MapType::Ipo);

        let lower = single.clone().band(4, MapType::Ufm);
        assert_eq!(lower.backend_for(3), MapType::Splitsies);
        assert_eq!(lower.backend_for(4), MapType::Ufm);
        assert_eq!(lower.backend_for(7), MapType::Ufm);
        assert_eq!(lower.backend_for(8), MapType::Ipo);

        let higher = single.band(16, MapType::Tomb);
        assert_eq!(higher.backend_for(7), MapType::Splitsies);
        assert_eq!(higher.backend_for(8), MapType::Ipo);
        assert_eq!(higher.backend_for(15), MapType::Ipo);
        assert_eq!(higher.backend_for(16), MapType::Tomb);
    }

    #[test]
    fn policy_replacing_band_in_clone_preserves_original() {
        let original = Policy::new().band(16, MapType::Tomb).band(8, MapType::Ipo);
        let changed = original.clone().band(16, MapType::Ufm);

        assert_eq!(original.backend_for(16), MapType::Tomb);
        assert_eq!(changed.backend_for(16), MapType::Ufm);
        assert_eq!(
            format!("{original:?}"),
            "Policy { bands: [(8, Ipo), (16, Tomb)] }"
        );
        assert_eq!(
            format!("{changed:?}"),
            "Policy { bands: [(8, Ipo), (16, Ufm)] }"
        );
    }

    #[test]
    fn pinned_no_transition() {
        let mut map = OptiMap::<u8, u8>::splitsies();
        for i in 0..10u8 {
            map.insert(i, i);
        }
        map.reserve(10_000);
        // Pinned — must stay Splitsies
        assert_eq!(map.map_type(), MapType::Splitsies);
        for i in 0..10u8 {
            assert_eq!(map.get(&i), Some(&i));
        }
    }

    #[test]
    fn string_keys() {
        let mut map = OptiMap::new();
        map.insert("hello".to_string(), 1);
        map.insert("world".to_string(), 2);
        assert_eq!(map.get("hello"), Some(&1));
        assert_eq!(map.get("world"), Some(&2));
        assert!(!map.contains_key("foo"));
    }

    #[test]
    fn large_scale() {
        let mut map = OptiMap::new();
        for i in 0u64..5000 {
            map.insert(i, i * 7);
        }
        assert_eq!(map.len(), 5000);
        for i in 0..5000u64 {
            assert_eq!(map.get(&i), Some(&(i * 7)));
        }
        for i in 0..2500u64 {
            assert!(map.remove(&i).is_some());
        }
        assert_eq!(map.len(), 2500);
    }

    #[test]
    fn map_trait_usage() {
        use crate::Map;

        fn fill<M: Map<u64, u64>>(m: &mut M, n: u64) {
            for i in 0..n {
                m.insert(i, i);
            }
        }

        let mut map = OptiMap::new();
        fill(&mut map, 100);
        assert_eq!(map.len(), 100);
    }

    #[test]
    fn debug_display() {
        let mut map = OptiMap::new();
        map.insert(1, 2);
        let s = format!("{:?}", map);
        assert!(s.contains("1"));
        assert!(s.contains("2"));
    }

    #[test]
    fn flat_btree_backend() {
        // Sorted hint picks FlatBTree.
        let mut map: OptiMap<u32, u32> = OptiMap::with_hint(Hint::Sorted);
        assert_eq!(map.map_type(), MapType::FlatBTree);
        map.insert(3, 30);
        map.insert(1, 10);
        map.insert(2, 20);
        assert_eq!(map.get(&2), Some(&20));
        assert_eq!(map.len(), 3);
        // Iter on a FlatBTree yields sorted order.
        let pairs: Vec<_> = map.iter().map(|(&k, &v)| (k, v)).collect();
        assert_eq!(pairs, vec![(1, 10), (2, 20), (3, 30)]);

        // Pinned constructor.
        let pinned: OptiMap<u32, u32> = OptiMap::flat_btree();
        assert_eq!(pinned.map_type(), MapType::FlatBTree);

        // Entry API works through the FlatBTree variant.
        let mut m: OptiMap<u32, u32> = OptiMap::flat_btree();
        *m.entry(7).or_insert(0) += 1;
        *m.entry(7).or_insert(0) += 1;
        assert_eq!(m.get(&7), Some(&2));
    }

    #[test]
    fn from_sorted_iter_pins_flat_btree() {
        let map: OptiMap<u32, u32> = OptiMap::from_sorted_iter((0..100u32).map(|i| (i, i * 10)));
        assert_eq!(map.map_type(), MapType::FlatBTree);
        assert_eq!(map.len(), 100);
        assert_eq!(map.get(&0), Some(&0));
        assert_eq!(map.get(&99), Some(&990));
        // Sorted iteration in ascending order.
        let pairs: Vec<_> = map.iter_sorted().map(|(&k, &v)| (k, v)).collect();
        assert_eq!(pairs.len(), 100);
        assert_eq!(pairs[0], (0, 0));
        assert_eq!(pairs[99], (99, 990));
    }

    #[test]
    fn into_iterator() {
        let map: OptiMap<u64, u64> = (0..50).map(|i| (i, i * 3)).collect();
        let mut pairs: Vec<(u64, u64)> = map.into_iter().collect();
        pairs.sort();
        assert_eq!(pairs.len(), 50);
        assert_eq!(pairs[0], (0, 0));
        assert_eq!(pairs[49], (49, 147));
    }

    #[test]
    fn for_loop() {
        let map: OptiMap<u64, u64> = vec![(1, 10), (2, 20), (3, 30)].into_iter().collect();
        let mut sum = 0u64;
        for (k, v) in map {
            sum += k + v;
        }
        assert_eq!(sum, 1 + 10 + 2 + 20 + 3 + 30);
    }

    #[test]
    fn index() {
        let mut map = OptiMap::new();
        map.insert("a", 1);
        map.insert("b", 2);
        assert_eq!(map[&"a"], 1);
        assert_eq!(map[&"b"], 2);
    }

    #[test]
    #[should_panic(expected = "no entry found for key")]
    fn index_missing_panics() {
        let map = OptiMap::<u64, u64>::new();
        let _ = map[&42];
    }

    #[test]
    fn try_insert_success() {
        let mut map = OptiMap::new();
        assert_eq!(map.try_insert(1u64, 10u64), Ok(()));
        assert_eq!(map.get(&1), Some(&10));
    }

    #[test]
    fn try_insert_occupied() {
        let mut map = OptiMap::new();
        map.insert(1u64, 10u64);
        let err = map.try_insert(1, 20).unwrap_err();
        assert_eq!(err.key, 1);
        assert_eq!(err.value, 20);
        // Original value unchanged
        assert_eq!(map.get(&1), Some(&10));
    }

    #[test]
    fn into_keys_values() {
        let map: OptiMap<u64, u64> = vec![(1, 10), (2, 20), (3, 30)].into_iter().collect();
        let mut keys: Vec<u64> = map.clone().into_keys().collect();
        keys.sort();
        assert_eq!(keys, vec![1, 2, 3]);

        let mut values: Vec<u64> = map.into_values().collect();
        values.sort();
        assert_eq!(values, vec![10, 20, 30]);
    }

    #[test]
    fn entry_or_insert() {
        for mt in [
            MapType::Ufm,
            MapType::Splitsies,
            MapType::Ipo,
            MapType::Gaps,
            MapType::Ipo64,
        ] {
            let mut map = OptiMap::<u64, u64>::with_type(mt);
            map.entry(1).or_insert(10);
            assert_eq!(map.get(&1), Some(&10));
            map.entry(1).or_insert(20);
            assert_eq!(map.get(&1), Some(&10)); // not overwritten
        }
    }

    #[test]
    fn entry_or_insert_with() {
        let mut map = OptiMap::<u64, u64>::new();
        map.entry(1).or_insert_with(|| 42);
        assert_eq!(map.get(&1), Some(&42));
    }

    #[test]
    fn entry_or_default() {
        let mut map = OptiMap::<u64, u64>::new();
        map.entry(1).or_default();
        assert_eq!(map.get(&1), Some(&0));
    }

    #[test]
    fn entry_or_insert_with_key() {
        let mut map = OptiMap::<u64, u64>::new();
        map.entry(5).or_insert_with_key(|&k| k * 10);
        assert_eq!(map.get(&5), Some(&50));
    }

    #[test]
    fn entry_and_modify() {
        let mut map = OptiMap::<u64, u64>::new();
        map.insert(1, 10);
        map.entry(1).and_modify(|v| *v += 5).or_insert(0);
        assert_eq!(map.get(&1), Some(&15));
        map.entry(2).and_modify(|v| *v += 5).or_insert(0);
        assert_eq!(map.get(&2), Some(&0));
    }

    #[test]
    fn entry_key() {
        let mut map = OptiMap::<String, u64>::new();
        let e = map.entry("hello".to_string());
        assert_eq!(e.key(), "hello");
    }

    #[test]
    fn entry_occupied_get_insert() {
        let mut map = OptiMap::<u64, u64>::new();
        map.insert(1, 10);
        match map.entry(1) {
            Entry::Occupied(mut e) => {
                assert_eq!(*e.get(), 10);
                assert_eq!(e.key(), &1);
                let old = e.insert(20);
                assert_eq!(old, 10);
            }
            Entry::Vacant(_) => panic!("expected occupied"),
        }
        assert_eq!(map.get(&1), Some(&20));
    }

    #[test]
    fn entry_vacant_insert() {
        let mut map = OptiMap::<u64, u64>::new();
        match map.entry(1) {
            Entry::Occupied(_) => panic!("expected vacant"),
            Entry::Vacant(e) => {
                assert_eq!(e.key(), &1);
                e.insert(42);
            }
        }
        assert_eq!(map.get(&1), Some(&42));
    }

    #[test]
    fn entry_vacant_into_key() {
        let mut map = OptiMap::<String, u64>::new();
        match map.entry("hello".to_string()) {
            Entry::Vacant(e) => {
                let k = e.into_key();
                assert_eq!(k, "hello");
            }
            Entry::Occupied(_) => panic!("expected vacant"),
        }
    }

    #[test]
    fn entry_occupied_into_mut() {
        let mut map = OptiMap::<u64, u64>::new();
        map.insert(1, 10);
        match map.entry(1) {
            Entry::Occupied(e) => {
                let v = e.into_mut();
                *v = 99;
            }
            Entry::Vacant(_) => panic!("expected occupied"),
        }
        assert_eq!(map.get(&1), Some(&99));
    }

    #[test]
    fn entry_counting_all_backends() {
        for mt in [
            MapType::Ufm,
            MapType::Splitsies,
            MapType::Ipo,
            MapType::Gaps,
            MapType::Ipo64,
        ] {
            let mut map = OptiMap::<u64, u64>::with_type(mt);
            for &key in &[1, 2, 3, 1, 2, 1] {
                map.entry(key).and_modify(|c| *c += 1).or_insert(1);
            }
            assert_eq!(map.get(&1), Some(&3), "failed for {mt:?}");
            assert_eq!(map.get(&2), Some(&2), "failed for {mt:?}");
            assert_eq!(map.get(&3), Some(&1), "failed for {mt:?}");
        }
    }

    #[test]
    fn try_insert_all_backends() {
        for mt in [
            MapType::Ufm,
            MapType::Splitsies,
            MapType::Ipo,
            MapType::Gaps,
            MapType::Ipo64,
        ] {
            let mut map = OptiMap::<u64, u64>::with_type(mt);
            assert_eq!(map.try_insert(1, 10), Ok(()));
            assert_eq!(map.try_insert(2, 20), Ok(()));
            assert!(map.try_insert(1, 30).is_err());
            assert_eq!(map.get(&1), Some(&10)); // unchanged
            assert_eq!(map.len(), 2);
        }
    }

    mod sorted_ops {
        use super::*;

        fn sorted_map() -> OptiMap<i32, i32> {
            OptiMap::flat_btree()
        }

        fn sorted_map_str() -> OptiMap<i32, &'static str> {
            OptiMap::flat_btree()
        }

        #[test]
        fn first_last_key_value() {
            let mut map = sorted_map_str();
            map.insert(1, "a");
            map.insert(5, "e");
            map.insert(3, "c");
            assert_eq!(map.first_key_value(), Some((&1, &"a")));
            assert_eq!(map.last_key_value(), Some((&5, &"e")));
        }

        #[test]
        fn first_last_key_value_empty() {
            let map: OptiMap<i32, i32> = OptiMap::flat_btree();
            assert_eq!(map.first_key_value(), None);
            assert_eq!(map.last_key_value(), None);
        }

        #[test]
        fn pop_first_last() {
            let mut map = sorted_map();
            for i in 1..=5 {
                map.insert(i, i);
            }
            assert_eq!(map.pop_first(), Some((1, 1)));
            assert_eq!(map.pop_last(), Some((5, 5)));
            assert_eq!(map.len(), 3);
            // Remaining keys are 2,3,4 in sorted order
            assert_eq!(map.first_key_value(), Some((&2, &2)));
            assert_eq!(map.last_key_value(), Some((&4, &4)));
        }

        #[test]
        fn iter_sorted() {
            let mut map = OptiMap::flat_btree();
            for i in [5, 3, 1, 4, 2] {
                map.insert(i, i * 10);
            }
            let keys: Vec<_> = map.iter_sorted().map(|(k, _)| *k).collect();
            assert_eq!(keys, vec![1, 2, 3, 4, 5]);
        }

        #[test]
        fn iter_sorted_is_sorted_even_after_mutations() {
            let mut map = OptiMap::flat_btree();
            map.insert(100, ());
            map.insert(50, ());
            map.insert(75, ());
            map.remove(&50);
            map.insert(25, ());
            let keys: Vec<_> = map.iter_sorted().map(|(k, _)| *k).collect();
            assert_eq!(keys, vec![25, 75, 100]);
        }

        #[test]
        fn range_query() {
            let mut map = sorted_map();
            for i in 0..10 {
                map.insert(i, i * 10);
            }
            let range: Vec<_> = map.range(3..7).map(|(k, _)| *k).collect();
            assert_eq!(range, vec![3, 4, 5, 6]);
        }

        #[test]
        fn range_mut() {
            let mut map = sorted_map();
            for i in 0..30 {
                map.insert(i, i);
            }
            for (_, v) in map.range_mut(10..20) {
                *v += 1000;
            }
            for i in 0..30 {
                let want = if (10..20).contains(&i) { i + 1000 } else { i };
                assert_eq!(map.get(&i), Some(&want));
            }
        }

        #[test]
        #[should_panic(expected = "first_key_value requires a FlatBTree backend")]
        fn first_key_value_panics_on_hash_backend() {
            let map: OptiMap<u64, u64> = OptiMap::splitsies();
            let _ = map.first_key_value();
        }

        #[test]
        #[should_panic(expected = "pop_first requires a FlatBTree backend")]
        fn pop_first_panics_on_hash_backend() {
            let mut map: OptiMap<u64, u64> = OptiMap::ipo();
            let _ = map.pop_first();
        }

        #[test]
        #[should_panic(expected = "iter_sorted requires a FlatBTree backend")]
        fn iter_sorted_panics_on_hash_backend() {
            let map: OptiMap<u64, u64> = OptiMap::gaps();
            let _ = map.iter_sorted();
        }

        #[test]
        #[should_panic(expected = "range requires a FlatBTree backend")]
        fn range_panics_on_hash_backend() {
            let map: OptiMap<u64, u64> = OptiMap::ufm();
            let _ = map.range(..);
        }

        #[test]
        #[should_panic(expected = "range_mut requires a FlatBTree backend")]
        fn range_mut_panics_on_hash_backend() {
            let mut map: OptiMap<u64, u64> = OptiMap::ipo64();
            let _ = map.range_mut(..);
        }

        #[test]
        fn hint_sorted_works() {
            let mut map: OptiMap<u32, u32> = OptiMap::with_hint(Hint::Sorted);
            map.insert(3, 30);
            map.insert(1, 10);
            map.insert(2, 20);
            let keys: Vec<_> = map.iter_sorted().map(|(k, _)| *k).collect();
            assert_eq!(keys, vec![1, 2, 3]);
        }

        #[test]
        fn split_off() {
            let mut map = sorted_map();
            for i in 0..100 {
                map.insert(i, i);
            }
            let upper = map.split_off(&50);
            assert_eq!(map.len(), 50);
            assert_eq!(upper.len(), 50);
            assert_eq!(map.last_key_value(), Some((&49, &49)));
            assert_eq!(upper.first_key_value(), Some((&50, &50)));
            for i in 0..50 {
                assert_eq!(map.get(&i), Some(&i));
            }
            for i in 50..100 {
                assert!(map.get(&i).is_none());
                assert_eq!(upper.get(&i), Some(&i));
            }
        }

        #[test]
        fn split_off_empty_left() {
            let mut map = sorted_map();
            for i in 0..10 {
                map.insert(i, i);
            }
            let upper = map.split_off(&0);
            assert!(map.is_empty());
            assert_eq!(upper.len(), 10);
        }

        #[test]
        fn split_off_empty_right() {
            let mut map = sorted_map();
            for i in 0..10 {
                map.insert(i, i);
            }
            let upper = map.split_off(&100);
            assert!(upper.is_empty());
            assert_eq!(map.len(), 10);
        }

        #[test]
        fn append_disjoint() {
            let mut a = sorted_map();
            let mut b = sorted_map();
            for i in 0..50 {
                a.insert(i, i);
            }
            for i in 50..100 {
                b.insert(i, i);
            }
            a.append(&mut b);
            assert_eq!(a.len(), 100);
            assert!(b.is_empty());
            for i in 0..100 {
                assert_eq!(a.get(&i), Some(&i));
            }
        }

        #[test]
        fn append_collision_other_wins() {
            let mut a: OptiMap<i32, &str> = OptiMap::flat_btree();
            let mut b: OptiMap<i32, &str> = OptiMap::flat_btree();
            a.insert(1, "original");
            b.insert(1, "replacement");
            a.append(&mut b);
            assert_eq!(a.get(&1), Some(&"replacement"));
        }

        #[test]
        fn append_empty_self() {
            let mut a: OptiMap<i32, i32> = OptiMap::flat_btree();
            let mut b = sorted_map();
            b.insert(1, 10);
            b.insert(2, 20);
            a.append(&mut b);
            assert_eq!(a.len(), 2);
            assert!(b.is_empty());
            assert_eq!(a.get(&1), Some(&10));
        }

        #[test]
        fn append_empty_other() {
            let mut a = sorted_map();
            let mut b: OptiMap<i32, i32> = OptiMap::flat_btree();
            a.insert(1, 10);
            let len_before = a.len();
            a.append(&mut b);
            assert_eq!(a.len(), len_before);
            assert!(b.is_empty());
        }

        #[test]
        #[should_panic(expected = "split_off requires a FlatBTree backend")]
        fn split_off_panics_on_hash_backend() {
            let mut map: OptiMap<u64, u64> = OptiMap::splitsies();
            let _ = map.split_off(&42);
        }

        #[test]
        #[should_panic(expected = "append requires a FlatBTree backend")]
        fn append_panics_on_hash_backend() {
            let mut a: OptiMap<u64, u64> = OptiMap::splitsies();
            let mut b: OptiMap<u64, u64> = OptiMap::flat_btree();
            a.append(&mut b);
        }

        #[test]
        #[should_panic(expected = "append requires a FlatBTree backend")]
        fn append_panics_if_other_is_hash() {
            let mut a: OptiMap<u64, u64> = OptiMap::flat_btree();
            let mut b: OptiMap<u64, u64> = OptiMap::splitsies();
            a.append(&mut b);
        }

        #[test]
        fn split_off_then_append_roundtrip() {
            let mut map = sorted_map();
            for i in 0..200 {
                map.insert(i, i * 2);
            }
            let mut upper = map.split_off(&100);
            assert_eq!(map.len(), 100);
            assert_eq!(upper.len(), 100);
            map.append(&mut upper);
            assert_eq!(map.len(), 200);
            assert!(upper.is_empty());
            for i in 0..200 {
                assert_eq!(map.get(&i), Some(&(i * 2)));
            }
        }
    }
}
