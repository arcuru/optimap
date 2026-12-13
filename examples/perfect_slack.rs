//! DenseSlack feasibility pilot. Measure storage and algorithm counters, not time.
//! Run with default features for serial, deterministic CHD construction.

#![forbid(unsafe_code)]

use std::hash::BuildHasher;
use std::mem::size_of_val;
use std::num::NonZeroU64;

use foldhash::fast::FixedState;
use optimap::{ChdPhf, PerfectHashFunction, PerfectMapConfig, PerfectMapSparse};

// As in perfect_lambda, the SplitMix64 finalizer permutes u64, so [n, 2n)
// supplies guaranteed misses for the keys generated from [0, n).
fn key(i: u64) -> u64 {
    let z = (i ^ (i >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
    let z = (z ^ (z >> 27)).wrapping_mul(0x94d049bb133111eb);
    z ^ (z >> 31)
}

fn measure(n: usize, seed: u64) {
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

    // Initialized pairs have the same stride as MaybeUninit pairs without
    // requiring unsafe reads or a custom destructor in this experiment.
    let mut slots = vec![(0, 0); m].into_boxed_slice();
    let mut occupied = vec![0u64; m.div_ceil(64)].into_boxed_slice();
    for (pair, hash) in entries.clone().zip(hashes) {
        let slot = phf.index(hash);
        let word = &mut occupied[slot / 64];
        let bit = 1 << (slot % 64);
        assert_eq!(*word & bit, 0);
        slots[slot] = pair;
        *word |= bit;
    }
    let live = |slot: usize| occupied[slot / 64] & (1 << (slot % 64)) != 0;
    assert_eq!((0..m).filter(|&slot| live(slot)).count(), n);
    let mut rejected = 0;
    for i in 0..2 * n as u64 {
        let k = key(i);
        let slot = phf.index(hasher.hash_one(k));
        let found = if live(slot) {
            let (stored, value) = slots[slot];
            (stored == k).then_some(value)
        } else {
            rejected += 1;
            None
        };
        assert_eq!(found, (i < n as u64).then_some(i));
        assert_eq!(found, sparse.get(&k).copied());
    }

    let mut control = hashbrown::HashMap::with_capacity_and_hasher(n, hasher);
    control.extend(entries);
    let dense = n * size_of::<(u64, u64)>();
    let option = m * size_of::<Option<(u64, u64)>>();
    let bitmap = size_of_val(&*occupied);
    let proxy = size_of_val(&*slots) + bitmap;
    println!(
        "{n},{seed},{m},{chd},{dense},{option},{bitmap},{proxy},{},{},{},{rejected}",
        control.allocation_size(),
        minimal.displacement_attempts,
        slack.displacement_attempts
    );
}

fn main() {
    // Check both a padded discriminant and a free niche on this target.
    assert_eq!(size_of::<Option<(u64, u64)>>(), 24);
    assert_eq!(
        size_of::<Option<(u64, NonZeroU64)>>(),
        size_of::<(u64, NonZeroU64)>()
    );
    println!(
        "n,seed,m,chd_bytes,dense_slots,option_slots,bitmap_bytes,slots_plus_bitmap,hashbrown_bytes,minimal_attempts,slack_attempts,empty_misses"
    );
    for n in [0, 1, 58, 59, 700_000, 1_000_000, 1_500_000, 2_000_000] {
        for seed in 0..3 {
            measure(n, seed);
        }
    }
}
