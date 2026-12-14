//! DenseSlack feasibility pilot: deterministic counters by default, or --smoke / --measure.
//! Run with default features for serial, deterministic CHD construction.

#![forbid(unsafe_code)]

use std::hash::BuildHasher;
use std::hint::black_box;
use std::mem::size_of_val;
use std::num::NonZeroU64;
use std::time::Instant;

use foldhash::fast::FixedState;
use optimap::{ChdPhf, PerfectHashFunction, PerfectMap, PerfectMapConfig, PerfectMapSparse};

const CROSSOVER_SIZES: [usize; 4] = [700_000, 1_000_000, 1_500_000, 2_000_000];

// As in perfect_lambda, the SplitMix64 finalizer permutes u64, so [n, 2n)
// supplies guaranteed misses for the keys generated from [0, n).
fn key(i: u64) -> u64 {
    let z = (i ^ (i >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
    let z = (z ^ (z >> 27)).wrapping_mul(0x94d049bb133111eb);
    z ^ (z >> 31)
}

struct BitmapProxy<V> {
    slots: Box<[(u64, V)]>,
    occupied: Box<[u64]>,
    phf: ChdPhf,
    hasher: FixedState,
}

impl<V: Copy> BitmapProxy<V> {
    fn place(
        phf: ChdPhf,
        hasher: FixedState,
        pairs: impl IntoIterator<Item = ((u64, V), u64)>,
        filler: V,
    ) -> Self {
        let m = phf.capacity();
        // Initialized pairs have the stride of MaybeUninit pairs, but the
        // safe proxy must initialize every slot, even the unoccupied ones.
        let mut slots = vec![(0, filler); m].into_boxed_slice();
        let mut occupied = vec![0u64; m.div_ceil(64)].into_boxed_slice();
        for (pair, hash) in pairs {
            let slot = phf.index(hash);
            let word = &mut occupied[slot / 64];
            let bit = 1 << (slot % 64);
            debug_assert_eq!(*word & bit, 0);
            slots[slot] = pair;
            *word |= bit;
        }
        Self {
            slots,
            occupied,
            phf,
            hasher,
        }
    }

    fn live(&self, slot: usize) -> bool {
        self.occupied[slot / 64] & (1 << (slot % 64)) != 0
    }

    fn get(&self, k: &u64) -> Option<&V> {
        if self.slots.is_empty() {
            return None;
        }
        let slot = self.phf.index(self.hasher.hash_one(k));
        if !self.live(slot) {
            return None;
        }
        let (stored, value) = &self.slots[slot];
        (stored == k).then_some(value)
    }
}

fn counters(n: usize, seed: u64) {
    let hasher = FixedState::with_seed(seed);
    let entries = (0..n as u64).map(|i| (key(i), i));
    let hashes: Vec<_> = entries.clone().map(|(k, _)| hasher.hash_one(k)).collect();
    let sparse = PerfectMapSparse::<_, _, ChdPhf, _>::from_entries_with(
        entries.clone(),
        hasher,
        &PerfectMapConfig::default(),
    )
    .unwrap();
    // Use the actual capacity, including any floating-point ceil rounding.
    let m = sparse.capacity();
    let (_, minimal) = ChdPhf::build_with_profile(&hashes, n).unwrap();
    let (phf, slack) = ChdPhf::build_with_profile(&hashes, m).unwrap();
    assert_eq!(minimal.bucket_count, slack.bucket_count);
    let chd = slack.bucket_count * size_of::<u32>();

    let bitmap = BitmapProxy::place(phf, hasher, entries.clone().zip(hashes), 0);
    assert_eq!((0..m).filter(|&slot| bitmap.live(slot)).count(), n);
    let mut rejected = 0;
    for i in 0..2 * n as u64 {
        let k = key(i);
        if !bitmap.live(bitmap.phf.index(hasher.hash_one(k))) {
            rejected += 1;
        }
        let found = bitmap.get(&k).copied();
        assert_eq!(found, (i < n as u64).then_some(i));
        assert_eq!(found, sparse.get(&k).copied());
    }

    let mut control = hashbrown::HashMap::with_capacity_and_hasher(n, hasher);
    control.extend(entries);
    let dense = n * size_of::<(u64, u64)>();
    let option = m * size_of::<Option<(u64, u64)>>();
    let bitmap_bytes = size_of_val(&*bitmap.occupied);
    let proxy = size_of_val(&*bitmap.slots) + bitmap_bytes;
    println!(
        "{n},{seed},{m},{chd},{dense},{option},{bitmap_bytes},{proxy},{},{},{},{rejected}",
        control.allocation_size(),
        minimal.displacement_attempts,
        slack.displacement_attempts
    );
}

fn median_lookup(keys: &[u64], get: &impl Fn(&u64) -> Option<u64>, expected: u64) -> u128 {
    let mut samples = [0; 3];
    for ns in &mut samples {
        let start = Instant::now();
        let sum = black_box(keys)
            .iter()
            .fold(0u64, |sum, k| sum.wrapping_add(get(k).unwrap_or(0)));
        black_box(sum);
        *ns = start.elapsed().as_nanos();
        assert_eq!(sum, expected);
    }
    samples.sort_unstable();
    samples[1]
}

fn run_case<M>(
    build: impl FnOnce() -> M,
    get: impl Fn(&M, &u64) -> Option<u64>,
    hits: &[u64],
    misses: &[u64],
    timed: bool,
    minimal: bool,
) -> (String, String, String) {
    let start = timed.then(Instant::now);
    let map = build();
    let build_ns = start.map(|t| t.elapsed().as_nanos());
    let get = |k: &u64| get(&map, k);
    // Exact checks also warm up each lookup stream outside the timed region.
    let mut checksum = 0u64;
    for (i, k) in hits.iter().enumerate() {
        let v = i as u64 + 1;
        assert_eq!(get(k), Some(v));
        checksum = checksum.wrapping_add(v);
    }
    let hit_ns = timed.then(|| median_lookup(hits, &get, checksum));
    for k in misses {
        assert_eq!(get(k), None);
    }
    let miss_ns = (timed && !minimal).then(|| median_lookup(misses, &get, 0));
    let csv = |ns: Option<u128>| ns.map(|ns| ns.to_string()).unwrap_or_default();
    (
        csv(build_ns.filter(|_| !minimal)),
        csv(hit_ns),
        csv(miss_ns),
    )
}

fn compare<V: Copy + Into<u64>>(
    size_index: usize,
    seed: u64,
    value_kind: &str,
    value: impl Fn(u64) -> V,
    timed: bool,
) {
    let n = CROSSOVER_SIZES[size_index];
    let hits: Vec<_> = (0..n as u64).map(key).collect();
    let misses: Vec<_> = (n as u64..2 * n as u64).map(key).collect();
    let entries = || {
        hits.iter()
            .enumerate()
            .map(|(i, &k)| (k, value(i as u64 + 1)))
    };
    let hasher = FixedState::with_seed(seed);
    let config = PerfectMapConfig::default();
    // Mirror Sparse's capacity calculation, and check it against the actual map.
    let m = (n as f64 * config.load_factor).ceil() as usize;
    let rotate = (size_index + seed as usize) % 3;
    for design in (0..3).map(|i| (i + rotate) % 3) {
        let (name, capacity, bytes, (build_ns, hit_ns, miss_ns)) = match design {
            0 => (
                "sparse",
                m,
                m * size_of::<Option<(u64, V)>>(),
                run_case(
                    || {
                        let map = PerfectMapSparse::<_, _, ChdPhf, _>::from_entries_with(
                            entries(),
                            hasher,
                            &config,
                        )
                        .unwrap();
                        assert_eq!(map.capacity(), m);
                        map
                    },
                    |map, k| map.get(k).copied().map(Into::into),
                    &hits,
                    &misses,
                    timed,
                    false,
                ),
            ),
            1 => (
                "bitmap_initialized",
                m,
                m * size_of::<(u64, V)>() + m.div_ceil(64) * size_of::<u64>(),
                run_case(
                    || {
                        let entries: Vec<_> = entries().collect();
                        let hashes: Vec<_> =
                            entries.iter().map(|(k, _)| hasher.hash_one(k)).collect();
                        let phf = ChdPhf::build(&hashes, m).unwrap();
                        BitmapProxy::place(phf, hasher, entries.into_iter().zip(hashes), value(1))
                    },
                    |map, k| map.get(k).copied().map(Into::into),
                    &hits,
                    &misses,
                    timed,
                    false,
                ),
            ),
            _ => (
                "minimal_checked",
                n,
                n * size_of::<(u64, V)>(),
                run_case(
                    || PerfectMap::<_, _, ChdPhf, _>::from_entries(entries(), hasher).unwrap(),
                    |map, k| map.get(k).copied().map(Into::into),
                    &hits,
                    &misses,
                    timed,
                    true,
                ),
            ),
        };
        println!("{n},{seed},{value_kind},{name},{capacity},{bytes},{build_ns},{hit_ns},{miss_ns}");
    }
}

fn main() {
    // Check both a padded discriminant and a free niche on this target.
    assert_eq!(size_of::<Option<(u64, u64)>>(), 24);
    assert_eq!(
        size_of::<Option<(u64, NonZeroU64)>>(),
        size_of::<(u64, NonZeroU64)>()
    );
    match std::env::args().skip(1).collect::<Vec<_>>().as_slice() {
        [] => {}
        [flag] if flag == "--smoke" || flag == "--measure" => {
            let timed = flag == "--measure";
            println!("n,seed,value,design,capacity,slot_bytes,build_ns,hit_batch_ns,miss_batch_ns");
            for size_index in 0..CROSSOVER_SIZES.len() {
                for seed in 0..3 {
                    compare(size_index, seed, "u64", |i| i, timed);
                    compare(
                        size_index,
                        seed,
                        "NonZeroU64",
                        |i| NonZeroU64::new(i).unwrap(),
                        timed,
                    );
                }
            }
            return;
        }
        _ => panic!("usage: perfect_slack [--smoke | --measure]"),
    }
    println!(
        "n,seed,m,chd_bytes,dense_slots,option_slots,bitmap_bytes,slots_plus_bitmap,hashbrown_bytes,minimal_attempts,slack_attempts,empty_misses"
    );
    for n in [0, 1, 58, 59].into_iter().chain(CROSSOVER_SIZES) {
        for seed in 0..3 {
            counters(n, seed);
        }
    }
}
