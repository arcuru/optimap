//! Perfect-hash family benchmarks vs hashbrown and `HighTag128_TombMap`.
//!
//! Measures:
//!
//! 1. **Construction cost** — building the map/set from N entries. The
//!    perfect-hash side pays an O(N · λ) displacement search up front;
//!    mutable hash maps pay incremental insert + resize.
//! 2. **Hit-lookup cost** — looking up keys that are in the set. The
//!    perfect side does one PHF computation + one indirect (+ one key
//!    compare for `PerfectMap` / `PerfectSet`); the mutable side does a
//!    probe loop.
//! 3. **Miss-lookup cost** — looking up keys NOT in the set. Skipped for
//!    `PerfectMapUnchecked`: its contract returns garbage on miss, so
//!    "miss" isn't a measurable distinct path.
//!
//! Variants:
//!
//! - `PerfectMap` — CHD-MPH, dense, stored keys, miss-safe
//! - `PerfectMapSparse` — CHD with `load_factor = 1.10` (default), sparse `Option`-wrapped storage, miss-safe
//! - `PerfectMapUnchecked` — CHD-MPH, no key compare, hit-only
//! - `PerfectSet` — CHD-MPH exact membership
//! - `PerfectMapBucketed` — bucketed PHF, SIMD tag scan, miss-safe
//! - `PerfectSetBucketed` — bucketed PHF exact membership
//! - `PerfectMapMultilevelBucketed` — two-level bucketed, λ₀=8 + λ₁=4
//! - `PerfectSetMultilevelBucketed` — two-level bucketed set
//! - `hashbrown::HashMap` — the reference incumbent
//! - `HighTag128_TombMap` — `MapType::Tomb`, OptiMap's `Auto` default
//!
//! All u64 → u64 (or u64-only for `PerfectSet`), at 10K, 100K, and 1M.
//! Checked `PerfectMap`, hashbrown, and Tomb also cover intermediate and
//! larger sizes for the hit-lookup crossover comparison.

mod bench_helpers;

use bench_helpers::{make_miss_keys, make_random_keys};
use criterion::measurement::WallTime;
use criterion::{
    Bencher, BenchmarkGroup, BenchmarkId, Criterion, Throughput, black_box, criterion_group,
    criterion_main,
};
use std::cell::OnceCell;

use optimap::matrix_types::HighTag128_TombMap;
use optimap::{
    PerfectMap, PerfectMapBucketed, PerfectMapMultilevelBucketed, PerfectMapSparse,
    PerfectMapUnchecked, PerfectSet, PerfectSetBucketed, PerfectSetMultilevelBucketed,
};

const SIZES: &[usize] = &[10_000, 100_000, 1_000_000];
const SIZES_HIT: &[usize] = &[
    10_000, 100_000, 200_000, 300_000, 500_000, 700_000, 1_000_000, 1_500_000, 2_000_000, 5_000_000,
];

fn sample_size_for(n: usize) -> usize {
    if n >= 1_000_000 {
        10
    } else if n >= 100_000 {
        20
    } else {
        30
    }
}

// ── Construction ──────────────────────────────────────────────────────────

fn bench_construction(c: &mut Criterion) {
    let mut group = c.benchmark_group("perfect/construction");

    for &n in SIZES {
        let keys = make_random_keys(n, 42);
        let entries: Vec<(u64, u64)> = keys.iter().map(|&k| (k, k.wrapping_mul(31))).collect();

        group.throughput(Throughput::Elements(n as u64));
        group.sample_size(sample_size_for(n));

        group.bench_with_input(BenchmarkId::new("PerfectMap", n), &entries, |b, e| {
            b.iter(|| {
                let m = PerfectMap::<u64, u64>::from_iter_perfect(e.iter().copied()).unwrap();
                black_box(m);
            });
        });

        group.bench_with_input(BenchmarkId::new("PerfectMapSparse", n), &entries, |b, e| {
            b.iter(|| {
                let m = PerfectMapSparse::<u64, u64>::from_iter_perfect(e.iter().copied()).unwrap();
                black_box(m);
            });
        });

        group.bench_with_input(
            BenchmarkId::new("PerfectMapUnchecked", n),
            &entries,
            |b, e| {
                b.iter(|| {
                    let m = PerfectMapUnchecked::<u64, u64>::from_iter_perfect(e.iter().copied())
                        .unwrap();
                    black_box(m);
                });
            },
        );

        group.bench_with_input(BenchmarkId::new("PerfectSet", n), &keys, |b, k| {
            b.iter(|| {
                let s = PerfectSet::<u64>::from_iter_perfect(k.iter().copied()).unwrap();
                black_box(s);
            });
        });

        group.bench_with_input(
            BenchmarkId::new("PerfectMapBucketed", n),
            &entries,
            |b, e| {
                b.iter(|| {
                    let m = PerfectMapBucketed::<u64, u64>::from_iter_perfect(e.iter().copied())
                        .unwrap();
                    black_box(m);
                });
            },
        );

        group.bench_with_input(BenchmarkId::new("PerfectSetBucketed", n), &keys, |b, k| {
            b.iter(|| {
                let s = PerfectSetBucketed::<u64>::from_iter_perfect(k.iter().copied()).unwrap();
                black_box(s);
            });
        });

        group.bench_with_input(
            BenchmarkId::new("PerfectMapMultilevelBucketed", n),
            &entries,
            |b, e| {
                b.iter(|| {
                    let m = PerfectMapMultilevelBucketed::<u64, u64>::from_iter_perfect(
                        e.iter().copied(),
                    )
                    .unwrap();
                    black_box(m);
                });
            },
        );

        group.bench_with_input(
            BenchmarkId::new("PerfectSetMultilevelBucketed", n),
            &keys,
            |b, k| {
                b.iter(|| {
                    let s =
                        PerfectSetMultilevelBucketed::<u64>::from_iter_perfect(k.iter().copied())
                            .unwrap();
                    black_box(s);
                });
            },
        );

        group.bench_with_input(BenchmarkId::new("hashbrown", n), &entries, |b, e| {
            b.iter(|| {
                let m: hashbrown::HashMap<u64, u64> = e.iter().copied().collect();
                black_box(m);
            });
        });

        group.bench_with_input(BenchmarkId::new("HighTag128_Tomb", n), &entries, |b, e| {
            b.iter(|| {
                let mut m = HighTag128_TombMap::<u64, u64>::with_capacity(e.len());
                for &(k, v) in e {
                    m.insert(k, v);
                }
                black_box(m);
            });
        });
    }

    group.finish();
}

fn bench_lookup<T>(
    group: &mut BenchmarkGroup<'_, WallTime>,
    id: BenchmarkId,
    keys: &[u64],
    build: impl Fn() -> T,
    mut lookup: impl FnMut(&mut Bencher<'_>, &[u64], &T),
) {
    // Criterion calls back repeatedly during warmup and sampling. Build once
    // per selected ID, outside timing, and drop before the next ID runs.
    let container = OnceCell::new();
    group.bench_with_input(id, &keys, |b, &ks| {
        lookup(b, ks, container.get_or_init(&build));
    });
}

// ── Hit lookup ────────────────────────────────────────────────────────────

fn bench_lookup_hit(c: &mut Criterion) {
    let mut group = c.benchmark_group("perfect/lookup_hit");

    for &n in SIZES_HIT {
        let keys = make_random_keys(n, 42);
        let entries: Vec<(u64, u64)> = keys.iter().map(|&k| (k, k.wrapping_mul(31))).collect();

        group.throughput(Throughput::Elements(n as u64));
        group.sample_size(sample_size_for(n));

        // Construct only selected maps, outside the timed lookup loops.
        bench_lookup(
            &mut group,
            BenchmarkId::new("PerfectMap", n),
            &keys,
            || PerfectMap::<u64, u64>::from_iter_perfect(entries.iter().copied()).unwrap(),
            |b, ks, pm| {
                b.iter(|| {
                    let mut sum = 0u64;
                    for &k in ks {
                        sum = sum.wrapping_add(*pm.get(&k).unwrap_or(&0));
                    }
                    black_box(sum);
                });
            },
        );

        bench_lookup(
            &mut group,
            BenchmarkId::new("hashbrown", n),
            &keys,
            || {
                let map: hashbrown::HashMap<u64, u64> = entries.iter().copied().collect();
                map
            },
            |b, ks, hb| {
                b.iter(|| {
                    let mut sum = 0u64;
                    for &k in ks {
                        sum = sum.wrapping_add(*hb.get(&k).unwrap_or(&0));
                    }
                    black_box(sum);
                });
            },
        );

        bench_lookup(
            &mut group,
            BenchmarkId::new("HighTag128_Tomb", n),
            &keys,
            || {
                let mut tomb = HighTag128_TombMap::<u64, u64>::with_capacity(n);
                for &(k, v) in &entries {
                    tomb.insert(k, v);
                }
                tomb
            },
            |b, ks, tomb| {
                b.iter(|| {
                    let mut sum = 0u64;
                    for &k in ks {
                        sum = sum.wrapping_add(*tomb.get(&k).unwrap_or(&0));
                    }
                    black_box(sum);
                });
            },
        );

        if !SIZES.contains(&n) {
            continue;
        }

        bench_lookup(
            &mut group,
            BenchmarkId::new("PerfectMapSparse", n),
            &keys,
            || PerfectMapSparse::<u64, u64>::from_iter_perfect(entries.iter().copied()).unwrap(),
            |b, ks, pms| {
                b.iter(|| {
                    let mut sum = 0u64;
                    for &k in ks {
                        sum = sum.wrapping_add(*pms.get(&k).unwrap_or(&0));
                    }
                    black_box(sum);
                });
            },
        );

        bench_lookup(
            &mut group,
            BenchmarkId::new("PerfectMapUnchecked", n),
            &keys,
            || PerfectMapUnchecked::<u64, u64>::from_iter_perfect(entries.iter().copied()).unwrap(),
            |b, ks, pmu| {
                b.iter(|| {
                    let mut sum = 0u64;
                    for &k in ks {
                        sum = sum.wrapping_add(*pmu.get_unchecked(&k));
                    }
                    black_box(sum);
                });
            },
        );

        bench_lookup(
            &mut group,
            BenchmarkId::new("PerfectSet", n),
            &keys,
            || PerfectSet::<u64>::from_iter_perfect(keys.iter().copied()).unwrap(),
            |b, ks, ps| {
                b.iter(|| {
                    let mut count = 0u64;
                    for &k in ks {
                        if ps.contains(&k) {
                            count += 1;
                        }
                    }
                    black_box(count);
                });
            },
        );

        bench_lookup(
            &mut group,
            BenchmarkId::new("PerfectMapBucketed", n),
            &keys,
            || PerfectMapBucketed::<u64, u64>::from_iter_perfect(entries.iter().copied()).unwrap(),
            |b, ks, pmb| {
                b.iter(|| {
                    let mut sum = 0u64;
                    for &k in ks {
                        sum = sum.wrapping_add(*pmb.get(&k).unwrap_or(&0));
                    }
                    black_box(sum);
                });
            },
        );

        bench_lookup(
            &mut group,
            BenchmarkId::new("PerfectSetBucketed", n),
            &keys,
            || PerfectSetBucketed::<u64>::from_iter_perfect(keys.iter().copied()).unwrap(),
            |b, ks, psb| {
                b.iter(|| {
                    let mut count = 0u64;
                    for &k in ks {
                        if psb.contains(&k) {
                            count += 1;
                        }
                    }
                    black_box(count);
                });
            },
        );

        bench_lookup(
            &mut group,
            BenchmarkId::new("PerfectMapMultilevelBucketed", n),
            &keys,
            || {
                PerfectMapMultilevelBucketed::<u64, u64>::from_iter_perfect(entries.iter().copied())
                    .unwrap()
            },
            |b, ks, pmml| {
                b.iter(|| {
                    let mut sum = 0u64;
                    for &k in ks {
                        sum = sum.wrapping_add(*pmml.get(&k).unwrap_or(&0));
                    }
                    black_box(sum);
                });
            },
        );

        bench_lookup(
            &mut group,
            BenchmarkId::new("PerfectSetMultilevelBucketed", n),
            &keys,
            || {
                PerfectSetMultilevelBucketed::<u64>::from_iter_perfect(keys.iter().copied())
                    .unwrap()
            },
            |b, ks, psml| {
                b.iter(|| {
                    let mut count = 0u64;
                    for &k in ks {
                        if psml.contains(&k) {
                            count += 1;
                        }
                    }
                    black_box(count);
                });
            },
        );
    }

    group.finish();
}

// ── Miss lookup ───────────────────────────────────────────────────────────

fn bench_lookup_miss(c: &mut Criterion) {
    let mut group = c.benchmark_group("perfect/lookup_miss");

    for &n in SIZES {
        let keys = make_random_keys(n, 42);
        let miss_keys = make_miss_keys(n);
        let entries: Vec<(u64, u64)> = keys.iter().map(|&k| (k, k.wrapping_mul(31))).collect();

        group.throughput(Throughput::Elements(n as u64));
        group.sample_size(sample_size_for(n));

        bench_lookup(
            &mut group,
            BenchmarkId::new("PerfectMap", n),
            &miss_keys,
            || PerfectMap::<u64, u64>::from_iter_perfect(entries.iter().copied()).unwrap(),
            |b, ks, pm| {
                b.iter(|| {
                    let mut count = 0u64;
                    for &k in ks {
                        if pm.get(&k).is_none() {
                            count += 1;
                        }
                    }
                    black_box(count);
                });
            },
        );

        bench_lookup(
            &mut group,
            BenchmarkId::new("PerfectMapSparse", n),
            &miss_keys,
            || PerfectMapSparse::<u64, u64>::from_iter_perfect(entries.iter().copied()).unwrap(),
            |b, ks, pms| {
                b.iter(|| {
                    let mut count = 0u64;
                    for &k in ks {
                        if pms.get(&k).is_none() {
                            count += 1;
                        }
                    }
                    black_box(count);
                });
            },
        );

        bench_lookup(
            &mut group,
            BenchmarkId::new("PerfectSet", n),
            &miss_keys,
            || PerfectSet::<u64>::from_iter_perfect(keys.iter().copied()).unwrap(),
            |b, ks, ps| {
                b.iter(|| {
                    let mut count = 0u64;
                    for &k in ks {
                        if !ps.contains(&k) {
                            count += 1;
                        }
                    }
                    black_box(count);
                });
            },
        );

        bench_lookup(
            &mut group,
            BenchmarkId::new("PerfectMapBucketed", n),
            &miss_keys,
            || PerfectMapBucketed::<u64, u64>::from_iter_perfect(entries.iter().copied()).unwrap(),
            |b, ks, pmb| {
                b.iter(|| {
                    let mut count = 0u64;
                    for &k in ks {
                        if pmb.get(&k).is_none() {
                            count += 1;
                        }
                    }
                    black_box(count);
                });
            },
        );

        bench_lookup(
            &mut group,
            BenchmarkId::new("PerfectSetBucketed", n),
            &miss_keys,
            || PerfectSetBucketed::<u64>::from_iter_perfect(keys.iter().copied()).unwrap(),
            |b, ks, psb| {
                b.iter(|| {
                    let mut count = 0u64;
                    for &k in ks {
                        if !psb.contains(&k) {
                            count += 1;
                        }
                    }
                    black_box(count);
                });
            },
        );

        bench_lookup(
            &mut group,
            BenchmarkId::new("PerfectMapMultilevelBucketed", n),
            &miss_keys,
            || {
                PerfectMapMultilevelBucketed::<u64, u64>::from_iter_perfect(entries.iter().copied())
                    .unwrap()
            },
            |b, ks, pmml| {
                b.iter(|| {
                    let mut count = 0u64;
                    for &k in ks {
                        if pmml.get(&k).is_none() {
                            count += 1;
                        }
                    }
                    black_box(count);
                });
            },
        );

        bench_lookup(
            &mut group,
            BenchmarkId::new("PerfectSetMultilevelBucketed", n),
            &miss_keys,
            || {
                PerfectSetMultilevelBucketed::<u64>::from_iter_perfect(keys.iter().copied())
                    .unwrap()
            },
            |b, ks, psml| {
                b.iter(|| {
                    let mut count = 0u64;
                    for &k in ks {
                        if !psml.contains(&k) {
                            count += 1;
                        }
                    }
                    black_box(count);
                });
            },
        );

        bench_lookup(
            &mut group,
            BenchmarkId::new("hashbrown", n),
            &miss_keys,
            || {
                let map: hashbrown::HashMap<u64, u64> = entries.iter().copied().collect();
                map
            },
            |b, ks, hb| {
                b.iter(|| {
                    let mut count = 0u64;
                    for &k in ks {
                        if hb.get(&k).is_none() {
                            count += 1;
                        }
                    }
                    black_box(count);
                });
            },
        );

        bench_lookup(
            &mut group,
            BenchmarkId::new("HighTag128_Tomb", n),
            &miss_keys,
            || {
                let mut tomb = HighTag128_TombMap::<u64, u64>::with_capacity(n);
                for &(k, v) in &entries {
                    tomb.insert(k, v);
                }
                tomb
            },
            |b, ks, tomb| {
                b.iter(|| {
                    let mut count = 0u64;
                    for &k in ks {
                        if tomb.get(&k).is_none() {
                            count += 1;
                        }
                    }
                    black_box(count);
                });
            },
        );
    }

    group.finish();
}

criterion_group!(
    benches,
    bench_construction,
    bench_lookup_hit,
    bench_lookup_miss
);
criterion_main!(benches);
