//! Generic benchmark helpers using the HashedMap trait.
//!
//! Each helper takes a map type via generics and runs a standard benchmark.
//! Adding a new design = one line per benchmark function.

#![allow(dead_code)]

use std::borrow::Borrow;
use std::hash::Hash;

use criterion::{BenchmarkGroup, BenchmarkId, black_box, measurement::WallTime};
use optimap::Map;
use optimap::optimap::MapType;

// ── OptiMap wrappers pinned per backend for benchmarking ───────────────────

/// Marker trait identifying which OptiMap backend to pin.
///
/// Used to slot a specific `OptiMap` configuration into the generic
/// `M: HashedMap<K, V>` benchmark helpers while measuring a fixed backend
/// (so we see enum dispatch overhead, not policy variance).
pub trait OptiBackend: 'static {
    const MAP_TYPE: MapType;
    const NAME: &'static str;
}

pub struct OptiUfm;
pub struct OptiSplitsies;
pub struct OptiIpo;
pub struct OptiGaps;
pub struct OptiIpo64;
pub struct OptiFlatBTree;

impl OptiBackend for OptiUfm {
    const MAP_TYPE: MapType = MapType::Ufm;
    const NAME: &'static str = "OptiMap_Ufm";
}
impl OptiBackend for OptiSplitsies {
    const MAP_TYPE: MapType = MapType::Splitsies;
    const NAME: &'static str = "OptiMap_Splitsies";
}
impl OptiBackend for OptiIpo {
    const MAP_TYPE: MapType = MapType::Ipo;
    const NAME: &'static str = "OptiMap_Ipo";
}
impl OptiBackend for OptiGaps {
    const MAP_TYPE: MapType = MapType::Gaps;
    const NAME: &'static str = "OptiMap_Gaps";
}
impl OptiBackend for OptiIpo64 {
    const MAP_TYPE: MapType = MapType::Ipo64;
    const NAME: &'static str = "OptiMap_Ipo64";
}
impl OptiBackend for OptiFlatBTree {
    const MAP_TYPE: MapType = MapType::FlatBTree;
    const NAME: &'static str = "OptiMap_FlatBTree";
}

/// Thin wrapper around `OptiMap` pinned to a specific backend (`B`).
/// Forwards every hot op directly to `OptiMap` so dispatch overhead — and
/// only dispatch overhead — is what shows up vs the raw backend.
pub struct OptiMapBenchBackend<K: Hash + Eq, V, B: OptiBackend>(
    optimap::OptiMap<K, V>,
    std::marker::PhantomData<B>,
);

/// Default `OptiMapBench` is pinned to IPO (the historical default for the
/// OptiMap row in the existing all-design benches).
pub type OptiMapBench<K, V> = OptiMapBenchBackend<K, V, OptiIpo>;

impl<K: Hash + Eq + Ord + Clone, V, B: OptiBackend> Map<K, V> for OptiMapBenchBackend<K, V, B> {
    fn new() -> Self {
        OptiMapBenchBackend(
            optimap::OptiMap::with_type(B::MAP_TYPE),
            std::marker::PhantomData,
        )
    }
    fn with_capacity(capacity: usize) -> Self {
        OptiMapBenchBackend(
            optimap::OptiMap::with_type_and_capacity(B::MAP_TYPE, capacity),
            std::marker::PhantomData,
        )
    }
    #[inline(always)]
    fn insert(&mut self, key: K, value: V) -> Option<V> {
        self.0.insert(key, value)
    }
    #[inline(always)]
    fn get<Q>(&self, key: &Q) -> Option<&V>
    where
        K: Borrow<Q>,
        Q: Hash + Eq + Ord + ?Sized,
    {
        self.0.get(key)
    }
    #[inline(always)]
    fn get_key_value<Q>(&self, key: &Q) -> Option<(&K, &V)>
    where
        K: Borrow<Q>,
        Q: Hash + Eq + Ord + ?Sized,
    {
        self.0.get_key_value(key)
    }
    #[inline(always)]
    fn get_mut<Q>(&mut self, key: &Q) -> Option<&mut V>
    where
        K: Borrow<Q>,
        Q: Hash + Eq + Ord + ?Sized,
    {
        self.0.get_mut(key)
    }
    #[inline(always)]
    fn remove<Q>(&mut self, key: &Q) -> Option<V>
    where
        K: Borrow<Q>,
        Q: Hash + Eq + Ord + ?Sized,
    {
        self.0.remove(key)
    }
    #[inline(always)]
    fn remove_entry<Q>(&mut self, key: &Q) -> Option<(K, V)>
    where
        K: Borrow<Q>,
        Q: Hash + Eq + Ord + ?Sized,
    {
        self.0.remove_entry(key)
    }
    #[inline(always)]
    fn contains_key<Q>(&self, key: &Q) -> bool
    where
        K: Borrow<Q>,
        Q: Hash + Eq + Ord + ?Sized,
    {
        self.0.contains_key(key)
    }
    #[inline(always)]
    fn len(&self) -> usize {
        self.0.len()
    }
    fn capacity(&self) -> usize {
        self.0.capacity()
    }
    fn clear(&mut self) {
        self.0.clear()
    }
    fn reserve(&mut self, additional: usize) {
        self.0.reserve(additional)
    }
    fn shrink_to_fit(&mut self) {
        self.0.shrink_to_fit()
    }
    fn iter<'a>(&'a self) -> impl Iterator<Item = (&'a K, &'a V)>
    where
        K: 'a,
        V: 'a,
    {
        self.0.iter()
    }
    fn iter_mut<'a>(&'a mut self) -> impl Iterator<Item = (&'a K, &'a mut V)>
    where
        K: 'a,
        V: 'a,
    {
        self.0.iter_mut()
    }
    fn retain<F>(&mut self, f: F)
    where
        F: FnMut(&K, &mut V) -> bool,
    {
        self.0.retain(f)
    }
    fn drain(&mut self) -> impl Iterator<Item = (K, V)> {
        self.0.drain()
    }
    fn into_keys(self) -> impl Iterator<Item = K> {
        self.0.into_keys()
    }
    fn into_values(self) -> impl Iterator<Item = V> {
        self.0.into_values()
    }
}

impl<K: Hash + Eq + Ord + Clone, V: Clone, B: OptiBackend> Clone for OptiMapBenchBackend<K, V, B> {
    fn clone(&self) -> Self {
        OptiMapBenchBackend(self.0.clone(), std::marker::PhantomData)
    }
}

// ── OptiMap with default (Auto) policy ─────────────────────────────────────
//
// `OptiMapAuto` is the sweep counterpart to `OptiMapBenchBackend`: instead of
// pinning to a specific backend, it lets the policy engine pick. With
// `M::with_capacity(n)` it picks once at construction for the target N
// (Splitsies < 1024, IPO < 1M, Splitsies ≥ 1M per the current bands).
// This is the row in the sweep plots labelled "OptiMap".
pub struct OptiMapAuto<K: Hash + Eq + Ord + Clone, V>(optimap::OptiMap<K, V>);

impl<K: Hash + Eq + Ord + Clone, V> Map<K, V> for OptiMapAuto<K, V> {
    fn new() -> Self {
        OptiMapAuto(optimap::OptiMap::new())
    }
    fn with_capacity(capacity: usize) -> Self {
        OptiMapAuto(optimap::OptiMap::with_capacity(capacity))
    }
    #[inline(always)]
    fn insert(&mut self, key: K, value: V) -> Option<V> {
        self.0.insert(key, value)
    }
    #[inline(always)]
    fn get<Q>(&self, key: &Q) -> Option<&V>
    where
        K: Borrow<Q>,
        Q: Hash + Eq + Ord + ?Sized,
    {
        self.0.get(key)
    }
    #[inline(always)]
    fn get_key_value<Q>(&self, key: &Q) -> Option<(&K, &V)>
    where
        K: Borrow<Q>,
        Q: Hash + Eq + Ord + ?Sized,
    {
        self.0.get_key_value(key)
    }
    #[inline(always)]
    fn get_mut<Q>(&mut self, key: &Q) -> Option<&mut V>
    where
        K: Borrow<Q>,
        Q: Hash + Eq + Ord + ?Sized,
    {
        self.0.get_mut(key)
    }
    #[inline(always)]
    fn remove<Q>(&mut self, key: &Q) -> Option<V>
    where
        K: Borrow<Q>,
        Q: Hash + Eq + Ord + ?Sized,
    {
        self.0.remove(key)
    }
    #[inline(always)]
    fn remove_entry<Q>(&mut self, key: &Q) -> Option<(K, V)>
    where
        K: Borrow<Q>,
        Q: Hash + Eq + Ord + ?Sized,
    {
        self.0.remove_entry(key)
    }
    #[inline(always)]
    fn contains_key<Q>(&self, key: &Q) -> bool
    where
        K: Borrow<Q>,
        Q: Hash + Eq + Ord + ?Sized,
    {
        self.0.contains_key(key)
    }
    #[inline(always)]
    fn len(&self) -> usize {
        self.0.len()
    }
    fn capacity(&self) -> usize {
        self.0.capacity()
    }
    fn clear(&mut self) {
        self.0.clear()
    }
    fn reserve(&mut self, additional: usize) {
        self.0.reserve(additional)
    }
    fn shrink_to_fit(&mut self) {
        self.0.shrink_to_fit()
    }
    fn iter<'a>(&'a self) -> impl Iterator<Item = (&'a K, &'a V)>
    where
        K: 'a,
        V: 'a,
    {
        self.0.iter()
    }
    fn iter_mut<'a>(&'a mut self) -> impl Iterator<Item = (&'a K, &'a mut V)>
    where
        K: 'a,
        V: 'a,
    {
        self.0.iter_mut()
    }
    fn retain<F>(&mut self, f: F)
    where
        F: FnMut(&K, &mut V) -> bool,
    {
        self.0.retain(f)
    }
    fn drain(&mut self) -> impl Iterator<Item = (K, V)> {
        self.0.drain()
    }
    fn into_keys(self) -> impl Iterator<Item = K> {
        self.0.into_keys()
    }
    fn into_values(self) -> impl Iterator<Item = V> {
        self.0.into_values()
    }
}

impl<K: Hash + Eq + Ord + Clone, V: Clone> Clone for OptiMapAuto<K, V> {
    fn clone(&self) -> Self {
        OptiMapAuto(self.0.clone())
    }
}

// `OptiSetBench` (an OptiSet wrapper that impl'd `Set`) was removed when
// OptiSet absorbed the FlatBTree backend — `Set`'s `Q: Hash + Eq` bound
// can't accommodate the `Q: Ord` that FlatBTree dispatch needs. Backend-
// specific set types (`IpoSet`, `SplitsiesSet`, …) cover the same ground.

// ── Fast deterministic RNG (shared across all benchmark files) ──────────────

pub struct Sfc64 {
    a: u64,
    b: u64,
    c: u64,
    counter: u64,
}

impl Sfc64 {
    pub fn new(seed: u64) -> Self {
        let mut rng = Sfc64 {
            a: seed,
            b: seed,
            c: seed,
            counter: 1,
        };
        for _ in 0..12 {
            rng.next_u64();
        }
        rng
    }
    #[inline(always)]
    pub fn next_u64(&mut self) -> u64 {
        let tmp = self.a.wrapping_add(self.b).wrapping_add(self.counter);
        self.counter += 1;
        self.a = self.b ^ (self.b >> 11);
        self.b = self.c.wrapping_add(self.c << 3);
        self.c = self.c.rotate_left(24).wrapping_add(tmp);
        tmp
    }
}

pub fn make_random_keys(n: usize, seed: u64) -> Vec<u64> {
    let mut rng = Sfc64::new(seed);
    (0..n).map(|_| rng.next_u64()).collect()
}

pub fn make_miss_keys(n: usize) -> Vec<u64> {
    make_random_keys(n, 9999)
}

// ── Reference table geometry ───────────────────────────────────────────────

const REFERENCE_GROUP_SLOTS: usize = 15;

/// Return the shared key count at a nominal load, not a backend's actual occupancy.
pub fn entries_for_load(capacity: usize, load_pct: usize) -> usize {
    entries_and_reference_slots(capacity, load_pct).0
}

/// Size a UFM-style reference table with power-of-two groups and a 7/8 fill limit.
/// Return the key count and reference slot count for that capacity request.
pub fn entries_and_reference_slots(capacity: usize, load_pct: usize) -> (usize, usize) {
    let min_slots = (capacity * 8).div_ceil(7);
    let min_groups = min_slots.div_ceil(REFERENCE_GROUP_SLOTS);
    let reference_slots = min_groups.next_power_of_two() * REFERENCE_GROUP_SLOTS;
    (reference_slots * load_pct / 100, reference_slots)
}

// ── Generic benchmark functions ─────────────────────────────────────────────

/// Benchmark insert: clear + re-insert into a pre-warmed map.
pub fn bench_insert_for<M: Map<u64, u64>>(
    group: &mut BenchmarkGroup<WallTime>,
    name: &str,
    label: &str,
    keys: &[u64],
    capacity: usize,
) {
    let mut map = M::with_capacity(capacity);
    for (i, &k) in keys.iter().enumerate() {
        map.insert(k, i as u64);
    }

    group.bench_with_input(BenchmarkId::new(name, label), keys, |b, keys| {
        b.iter(|| {
            map.clear();
            for (i, &k) in keys.iter().enumerate() {
                map.insert(k, i as u64);
            }
            black_box(map.len());
        });
    });
}

/// Benchmark lookup hit on a pre-built map.
pub fn bench_lookup_hit_for<M: Map<u64, u64>>(
    group: &mut BenchmarkGroup<WallTime>,
    name: &str,
    label: &str,
    keys: &[u64],
    capacity: usize,
) {
    let mut map = M::with_capacity(capacity);
    for (i, &k) in keys.iter().enumerate() {
        map.insert(k, i as u64);
    }

    group.bench_with_input(BenchmarkId::new(name, label), keys, |b, keys| {
        b.iter(|| {
            let mut sum = 0u64;
            for &k in keys {
                sum = sum.wrapping_add(*map.get(&k).unwrap_or(&0));
            }
            black_box(sum);
        });
    });
}

/// Benchmark lookup miss on a pre-built map.
pub fn bench_lookup_miss_for<M: Map<u64, u64>>(
    group: &mut BenchmarkGroup<WallTime>,
    name: &str,
    label: &str,
    keys: &[u64],
    miss_keys: &[u64],
    capacity: usize,
) {
    let mut map = M::with_capacity(capacity);
    for (i, &k) in keys.iter().enumerate() {
        map.insert(k, i as u64);
    }

    group.bench_with_input(BenchmarkId::new(name, label), miss_keys, |b, miss_keys| {
        b.iter(|| {
            let mut count = 0u64;
            for &k in miss_keys {
                if map.get(&k).is_some() {
                    count += 1;
                }
            }
            black_box(count);
        });
    });
}

/// Benchmark remove: fill then remove all keys.
pub fn bench_remove_for<M: Map<u64, u64>>(
    group: &mut BenchmarkGroup<WallTime>,
    name: &str,
    label: &str,
    keys: &[u64],
    capacity: usize,
) {
    let mut map = M::with_capacity(capacity);
    for (i, &k) in keys.iter().enumerate() {
        map.insert(k, i as u64);
    }

    group.bench_with_input(BenchmarkId::new(name, label), keys, |b, keys| {
        b.iter(|| {
            map.clear();
            for (i, &k) in keys.iter().enumerate() {
                map.insert(k, i as u64);
            }
            for &k in keys {
                black_box(map.remove(&k));
            }
        });
    });
}

/// Benchmark grow from empty (no pre-allocation).
pub fn bench_grow_for<M: Map<u64, u64>>(
    group: &mut BenchmarkGroup<WallTime>,
    name: &str,
    keys: &[u64],
    n: usize,
) {
    group.bench_with_input(BenchmarkId::new(name, n), keys, |b, keys| {
        b.iter(|| {
            let mut map = M::new();
            for (i, &k) in keys.iter().enumerate() {
                map.insert(k, i as u64);
            }
            black_box(map.len());
        });
    });
}

/// Benchmark with_capacity + fill.
pub fn bench_with_capacity_for<M: Map<u64, u64>>(
    group: &mut BenchmarkGroup<WallTime>,
    name: &str,
    keys: &[u64],
    n: usize,
) {
    group.bench_with_input(BenchmarkId::new(name, n), keys, |b, keys| {
        b.iter(|| {
            let mut map = M::with_capacity(n);
            for (i, &k) in keys.iter().enumerate() {
                map.insert(k, i as u64);
            }
            black_box(map.len());
        });
    });
}

/// Benchmark clone on a pre-built map.
pub fn bench_clone_for<M: Map<u64, u64> + Clone>(
    group: &mut BenchmarkGroup<WallTime>,
    name: &str,
    keys: &[u64],
    n: usize,
) {
    let mut map = M::with_capacity(n);
    for (i, &k) in keys.iter().enumerate() {
        map.insert(k, i as u64);
    }
    group.bench_with_input(BenchmarkId::new(name, n), &(), |b, _| {
        b.iter(|| black_box(map.clone()));
    });
}

/// Build a map with the given capacity request and key count, returning (map, keys).
pub fn build_map_at_load<M: Map<u64, u64>>(
    target_capacity: usize,
    num_entries: usize,
    seed: u64,
) -> (M, Vec<u64>) {
    let mut rng = Sfc64::new(seed);
    let mut map = M::with_capacity(target_capacity);
    let mut keys = Vec::with_capacity(num_entries);
    for _ in 0..num_entries {
        let k = rng.next_u64();
        map.insert(k, k);
        keys.push(k);
    }
    (map, keys)
}

/// Benchmark lookup hit at a specific load level (fixed ops count, cycling keys).
pub fn bench_load_hit_for<M: Map<u64, u64>>(
    group: &mut BenchmarkGroup<WallTime>,
    name: &str,
    capacity: usize,
    num_entries: usize,
    ops: u64,
    seed: u64,
) {
    let (map, keys) = build_map_at_load::<M>(capacity, num_entries, seed);
    group.bench_with_input(BenchmarkId::new(name, num_entries), &keys, |b, keys| {
        b.iter(|| {
            let mut sum = 0u64;
            for i in 0..ops as usize {
                sum = sum.wrapping_add(*map.get(&keys[i % keys.len()]).unwrap_or(&0));
            }
            black_box(sum);
        });
    });
}

/// Benchmark lookup miss at a specific load level.
pub fn bench_load_miss_for<M: Map<u64, u64>>(
    group: &mut BenchmarkGroup<WallTime>,
    name: &str,
    capacity: usize,
    num_entries: usize,
    miss_keys: &[u64],
    seed: u64,
) {
    let (map, _) = build_map_at_load::<M>(capacity, num_entries, seed);
    group.bench_with_input(
        BenchmarkId::new(name, num_entries),
        miss_keys,
        |b, miss_keys| {
            b.iter(|| {
                let mut count = 0u64;
                for k in miss_keys {
                    if map.get(k).is_some() {
                        count += 1;
                    }
                }
                black_box(count);
            });
        },
    );
}

/// Benchmark mixed ops (50% insert, 30% lookup, 20% remove) at a specific load.
pub fn bench_load_mixed_for<M: Map<u64, u64>>(
    group: &mut BenchmarkGroup<WallTime>,
    name: &str,
    capacity: usize,
    num_entries: usize,
    op_keys: &[(u8, u64)],
    seed: u64,
) {
    let (mut map, _) = build_map_at_load::<M>(capacity, num_entries, seed);
    group.bench_with_input(BenchmarkId::new(name, num_entries), op_keys, |b, ops| {
        b.iter(|| {
            let mut checksum = 0u64;
            for &(op, key) in ops {
                match op {
                    0..=4 => {
                        map.insert(key, key);
                    }
                    5..=7 => {
                        if let Some(&v) = map.get(&key) {
                            checksum = checksum.wrapping_add(v);
                        }
                    }
                    _ => {
                        map.remove(&key);
                    }
                }
            }
            black_box(checksum);
        });
    });
}

/// Benchmark post-delete lookup: build, remove half, measure lookup of all keys.
pub fn bench_post_delete_for<M: Map<u64, u64>>(
    group: &mut BenchmarkGroup<WallTime>,
    name: &str,
    label: &str,
    keys: &[u64],
    capacity: usize,
) {
    let half = keys.len() / 2;
    let mut map = M::with_capacity(capacity);
    for (i, &k) in keys.iter().enumerate() {
        map.insert(k, i as u64);
    }
    for &k in &keys[..half] {
        map.remove(&k);
    }

    group.bench_with_input(BenchmarkId::new(name, label), keys, |b, keys| {
        b.iter(|| {
            let mut sum = 0u64;
            for &k in keys {
                if let Some(&v) = map.get(&k) {
                    sum = sum.wrapping_add(v);
                }
            }
            black_box(sum);
        });
    });
}

/// Benchmark remove+reinsert pattern on a pre-built map.
pub fn bench_remove_reinsert_for<M: Map<u64, u64>>(
    group: &mut BenchmarkGroup<WallTime>,
    name: &str,
    label: &str,
    keys: &[u64],
    op_keys: &[u64],
    capacity: usize,
) {
    let mut map = M::with_capacity(capacity);
    for (i, &k) in keys.iter().enumerate() {
        map.insert(k, i as u64);
    }

    group.bench_with_input(BenchmarkId::new(name, label), op_keys, |b, op_keys| {
        b.iter(|| {
            let mut checksum = 0u64;
            for &k in op_keys {
                if let Some(v) = map.remove(&k) {
                    checksum = checksum.wrapping_add(v);
                }
                map.insert(k, checksum);
            }
            black_box(checksum);
        });
    });
}

/// Benchmark miss ratio sweep: lookup with a mix of hit/miss keys.
pub fn bench_miss_ratio_for<M: Map<u64, u64>>(
    group: &mut BenchmarkGroup<WallTime>,
    name: &str,
    keys: &[u64],
    lookup_keys: &[u64],
    capacity: usize,
) {
    let mut map = M::with_capacity(capacity);
    for (i, &k) in keys.iter().enumerate() {
        map.insert(k, i as u64);
    }

    group.bench_with_input(
        BenchmarkId::new(name, keys.len()),
        lookup_keys,
        |b, keys| {
            b.iter(|| {
                let mut sum = 0u64;
                for &k in keys {
                    if let Some(&v) = map.get(&k) {
                        sum = sum.wrapping_add(v);
                    }
                }
                black_box(sum);
            });
        },
    );
}

/// Benchmark equilibrium churn: insert + remove in a loop.
pub fn bench_churn_for<M: Map<u64, u64>>(
    group: &mut BenchmarkGroup<WallTime>,
    name: &str,
    label: &str,
    ops: u64,
    mask: u64,
) {
    group.bench_function(BenchmarkId::new(name, label), |b| {
        b.iter(|| {
            let mut map = M::new();
            let mut rng = Sfc64::new(42);
            let mut checksum = 0u64;
            for _ in 0..ops {
                let k = rng.next_u64() & mask;
                map.insert(k, k);
                let k2 = rng.next_u64() & mask;
                if let Some(v) = map.remove(&k2) {
                    checksum = checksum.wrapping_add(v);
                }
            }
            black_box(checksum);
        });
    });
}

/// Benchmark read-heavy workload: mixed ops on a pre-built map.
pub fn bench_mixed_workload_for<M: Map<u64, u64>>(
    group: &mut BenchmarkGroup<WallTime>,
    name: &str,
    label: &str,
    keys: &[u64],
    op_seq: &[(u8, u64)],
    capacity: usize,
) {
    let mut map = M::with_capacity(capacity);
    for (i, &k) in keys.iter().enumerate() {
        map.insert(k, i as u64);
    }

    group.bench_with_input(BenchmarkId::new(name, label), op_seq, |b, ops| {
        b.iter(|| {
            let mut checksum = 0u64;
            for &(op, key) in ops {
                match op {
                    0..=94 => {
                        if let Some(&v) = map.get(&key) {
                            checksum = checksum.wrapping_add(v);
                        }
                    }
                    95..=97 => {
                        map.insert(key, key);
                    }
                    _ => {
                        map.remove(&key);
                    }
                }
            }
            black_box(checksum);
        });
    });
}

/// Benchmark write-heavy workload: 50% read, 30% insert, 20% remove.
pub fn bench_write_heavy_for<M: Map<u64, u64>>(
    group: &mut BenchmarkGroup<WallTime>,
    name: &str,
    label: &str,
    keys: &[u64],
    op_seq: &[(u8, u64)],
    capacity: usize,
) {
    let mut map = M::with_capacity(capacity);
    for (i, &k) in keys.iter().enumerate() {
        map.insert(k, i as u64);
    }

    group.bench_with_input(BenchmarkId::new(name, label), op_seq, |b, ops| {
        b.iter(|| {
            let mut checksum = 0u64;
            for &(op, key) in ops {
                match op {
                    0..=4 => {
                        if let Some(&v) = map.get(&key) {
                            checksum = checksum.wrapping_add(v);
                        }
                    }
                    5..=7 => {
                        map.insert(key, key);
                    }
                    _ => {
                        map.remove(&key);
                    }
                }
            }
            black_box(checksum);
        });
    });
}

/// Benchmark high-load hit: lookup on a pre-built map (fixed ops, cycling).
pub fn bench_high_load_hit_for<M: Map<u64, u64>>(
    group: &mut BenchmarkGroup<WallTime>,
    name: &str,
    keys: &[u64],
    capacity: usize,
    ops: u64,
) {
    let mut map = M::with_capacity(capacity);
    for (i, &k) in keys.iter().enumerate() {
        map.insert(k, i as u64);
    }

    group.bench_with_input(BenchmarkId::new(name, keys.len()), keys, |b, keys| {
        b.iter(|| {
            let mut sum = 0u64;
            for i in 0..ops as usize {
                sum = sum.wrapping_add(*map.get(&keys[i % keys.len()]).unwrap_or(&0));
            }
            black_box(sum);
        });
    });
}

/// Benchmark high-load miss.
pub fn bench_high_load_miss_for<M: Map<u64, u64>>(
    group: &mut BenchmarkGroup<WallTime>,
    name: &str,
    num_entries: usize,
    miss_keys: &[u64],
    keys: &[u64],
    capacity: usize,
) {
    let mut map = M::with_capacity(capacity);
    for (i, &k) in keys.iter().enumerate() {
        map.insert(k, i as u64);
    }

    group.bench_with_input(
        BenchmarkId::new(name, num_entries),
        miss_keys,
        |b, mkeys| {
            b.iter(|| {
                let mut count = 0u64;
                for &k in mkeys {
                    if map.get(&k).is_some() {
                        count += 1;
                    }
                }
                black_box(count);
            });
        },
    );
}

/// Benchmark iteration over a pre-built map.
pub fn bench_iteration_for<M: Map<u64, u64>>(
    group: &mut BenchmarkGroup<WallTime>,
    name: &str,
    label: &str,
    keys: &[u64],
    capacity: usize,
) {
    let mut map = M::with_capacity(capacity);
    for (i, &k) in keys.iter().enumerate() {
        map.insert(k, i as u64);
    }

    group.bench_with_input(BenchmarkId::new(name, label), &(), |b, _| {
        b.iter(|| {
            let mut sum = 0u64;
            for (_, &v) in map.iter() {
                sum = sum.wrapping_add(v);
            }
            black_box(sum);
        });
    });
}
