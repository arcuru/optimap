//! Bounded λ pilot for the bucketed u64→u64 maps, with paired default controls.
//! See the roadmap for the protocol. CSV contains every build attempt, including failures.

use std::hint::black_box;
use std::time::Instant;

use foldhash::fast::FixedState;
use optimap::perfect::bucketed::{DEFAULT_LAMBDA, DEFAULT_LAMBDA_0, DEFAULT_LAMBDA_1};
use optimap::{
    BucketedConfig, BuildError, MultilevelBucketedConfig, PerfectMapBucketed,
    PerfectMapMultilevelBucketed,
};

const SIZES: [usize; 2] = [100_000, 1_000_000];
const CONFIGS: [(f64, Option<f64>); 8] = [
    (DEFAULT_LAMBDA, None),
    (4.5, None),
    (5.0, None),
    (6.0, None),
    (DEFAULT_LAMBDA_0, Some(DEFAULT_LAMBDA_1)),
    (10.0, Some(DEFAULT_LAMBDA_1)),
    (12.0, Some(DEFAULT_LAMBDA_1)),
    (12.0, Some(5.0)),
];

// SplitMix64 finalizer is a bijection, so the disjoint input ranges yield
// unique build keys and guaranteed misses without a filter or dedup step.
fn key(i: u64) -> u64 {
    let z = (i ^ (i >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
    let z = (z ^ (z >> 27)).wrapping_mul(0x94d049bb133111eb);
    z ^ (z >> 31)
}

fn lookup(keys: &[u64], get: &impl Fn(&u64) -> Option<u64>) -> (u128, u64) {
    let start = Instant::now();
    let sum = black_box(keys)
        .iter()
        .fold(0u64, |s, k| s.wrapping_add(get(k).unwrap_or(0)));
    (start.elapsed().as_nanos(), black_box(sum))
}

fn measure<M>(
    build: impl FnOnce() -> Result<M, BuildError>,
    get: impl Fn(&M, &u64) -> Option<u64>,
    storage_bits_per_key: impl FnOnce(&M) -> f64,
    hits: &[u64],
    misses: &[u64],
    smoke: bool,
) {
    let start = Instant::now();
    let result = build();
    let build_ns = start.elapsed().as_nanos();
    let map = match result {
        Ok(map) => map,
        Err(BuildError::Exhausted) => {
            println!("exhausted,{build_ns},,,");
            return;
        }
        Err(BuildError::DuplicateHash) => {
            println!("duplicate_hash,{build_ns},,,");
            return;
        }
    };
    let storage = storage_bits_per_key(&map);
    let get = |k: &u64| get(&map, k);
    if smoke {
        for &k in hits {
            assert_eq!(get(&k), Some(k | 1));
        }
        for k in misses {
            assert_eq!(get(k), None);
        }
    }
    let expected = hits.iter().fold(0u64, |s, k| s.wrapping_add(k | 1));
    let mut hit_ns = [0; 3];
    let mut miss_ns = [0; 3];
    assert_eq!(lookup(hits, &get).1, expected);
    assert_eq!(lookup(misses, &get).1, 0);
    for (h, m) in hit_ns.iter_mut().zip(&mut miss_ns) {
        let (ns, sum) = lookup(hits, &get);
        assert_eq!(sum, expected);
        *h = ns;
        let (ns, sum) = lookup(misses, &get);
        assert_eq!(sum, 0);
        *m = ns;
    }
    hit_ns.sort_unstable();
    miss_ns.sort_unstable();
    println!("ok,{build_ns},{},{},{storage:.6}", hit_ns[1], miss_ns[1]);
}

fn main() {
    let rounds = match std::env::args().skip(1).collect::<Vec<_>>().as_slice() {
        [flag] if flag == "--smoke" => 1,
        [flag] if flag == "--measure" => 12,
        _ => panic!("usage: perfect_lambda --smoke | --measure"),
    };
    let smoke = rounds == 1;
    println!("n,trial,lambda_0,lambda_1,status,build_ns,hit_ns,miss_ns,storage_bits_per_key");
    for n in SIZES {
        for trial in 0..rounds {
            let start = (trial * 2 * n) as u64;
            let mut hits: Vec<_> = (start..start + n as u64).map(key).collect();
            let misses: Vec<_> = (start + n as u64..start + 2 * n as u64).map(key).collect();
            let entries: Vec<_> = hits.iter().map(|&k| (k, k | 1)).collect();
            // Don't query in insertion order. The rotation also changes the starting key per trial.
            hits.reverse();
            hits.rotate_left(n / 3 + trial);
            let hasher = FixedState::with_seed(trial as u64);
            // Rotate config order across trials to avoid a fixed first/last position.
            for step in 0..CONFIGS.len() {
                let (l0, l1) = CONFIGS[(trial + step) % CONFIGS.len()];
                print!("{n},{trial},{l0},");
                match l1 {
                    None => {
                        print!(",");
                        measure(
                            || {
                                PerfectMapBucketed::from_entries(
                                    entries.iter().copied(),
                                    hasher,
                                    &BucketedConfig::default().with_lambda(l0),
                                )
                            },
                            |map, k| map.get(k).copied(),
                            |map| map.phf_bits_per_key() + 17.0 * map.tag_bits_per_key(),
                            &hits,
                            &misses,
                            smoke,
                        );
                    }
                    Some(l1) => {
                        print!("{l1},");
                        measure(
                            || {
                                PerfectMapMultilevelBucketed::from_entries(
                                    entries.iter().copied(),
                                    hasher,
                                    &MultilevelBucketedConfig::default()
                                        .with_lambda_0(l0)
                                        .with_lambda_1(l1),
                                )
                            },
                            |map, k| map.get(k).copied(),
                            |map| map.phf_bits_per_key() + 17.0 * map.tag_bits_per_key(),
                            &hits,
                            &misses,
                            smoke,
                        );
                    }
                }
            }
        }
    }
}
