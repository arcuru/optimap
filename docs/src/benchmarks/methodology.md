# Benchmark Methodology

## Design Principles

1. **No allocation conflation**: Throughput benchmarks use pre-allocated, page-faulted tables. `clear()` + re-insert between iterations. Construction benchmarks intentionally include allocation overhead.
2. **Shared key counts**: Load-controlled cases size the input against a common reference geometry, at 70% nominal load by default. This holds key count constant across backends, not physical occupancy. Check occupancy before attributing miss differences to load.
3. **Multiple key distributions**: Random, sequential, byte-swapped. Not just random u64.
4. **Multiple value sizes**: 8B, 64B, 128B, 256B.
5. **hashbrown-only comparison**: std::HashMap and indexmap are not relevant competitors.

## Table Sizes

Two standard reference sizes, chosen for cache hierarchy alignment. The table describes the 15-slot reference geometry, not the allocation of every backend:

| Size   |   Slots | Groups |        Metadata |  Buckets (u64/u64) |
| ------ | ------: | -----: | --------------: | -----------------: |
| Medium |  15,360 |  1,024 |  16KB (fits L1) |    240KB (fits L2) |
| Large  | 122,880 |  8,192 | 128KB (fits L2) | 1.9MB (exceeds L2) |

At 70% nominal load: medium = 10,752 entries, large = 86,016 entries.

## Benchmark Suite

```text
benches/
  throughput.rs      — Core single-operation throughput (pre-allocated, nominal LF)
  construction.rs    — Allocation, growth, clone, drop costs
  distributions.rs   — Key distribution and value size sensitivity
  workloads.rs       — Realistic mixed-operation scenarios
  load_factor.rs     — Load factor sensitivity sweeps
  matrix.rs          — Full design-space matrix (all tag × overflow combinations)
  sets.rs            — Set throughput across all set types
  btree.rs           — FlatBTree vs std::BTreeMap
  tag_collision.rs   — Regression guard: IPO/IPO64 tag/group-index collision A/B
  dispatch.rs        — Regression guard: raw backends vs pinned OptiMap
  sweep.rs           — Continuous N-sweep (100–10M), CSV output, not criterion
```

### Reading OptiMap labels

Read the benchmark group as well as the label: `OptiMap` does not always select the same backend.

| Where | What runs |
| --- | --- |
| `OptiMapBench` call sites (including `construction/with_capacity/OptiMap/<n>`) | Pinned IPO (`InPlaceOverflow`), via `OptiIpo` and the `with_type` / `with_type_and_capacity` constructors in `benches/bench_helpers.rs`. |
| `construction/from_iter/OptiMap/<n>` and the `OptiMap` CSV row in `sweep.rs` | Default Auto policy. Construction collects into the library's `OptiMap`, whose `FromIterator` calls `with_capacity`; the sweep uses `OptiMapAuto`. See `Policy::auto()` in `src/optimap.rs`: one `Tomb` (`HighTag128_TombMap`) band at all capacities. |
| `dispatch/<op>/<backend>_raw/<size>` vs `dispatch/<op>/<backend>_opti/<size>` | Same backend raw and pinned, not Auto. `dispatch_pairs!` in `benches/dispatch.rs` defines the pairs, including FlatBTree but not Tomb. |

Check the source revision for older results; the label alone does not identify the policy.

### sweep.rs (ankerl-style)

Standalone binary (not criterion). Sweeps all 7 designs across 362 log-spaced N-points from 100 to 10M. Reports median ns/op per point over 5 trials by default. Outputs CSV to stdout.

In both `sweep.rs` and `sweep_btree.rs`, lookup hits, lookup misses, and iteration use a pilot measurement to choose how much work to repeat in each timed trial. Insert and remove time fixed work without calibration: insert times each incremental batch once per full sweep trial, and remove times one batch of up to 50,000 keys from a freshly built map per trial.

Operations: insert, lookup_hit, lookup_miss, remove, iterate.

Pipeline: `./scripts/sweep-bench.sh` runs the benchmark, saves timestamped CSV to `bench-results/`, and generates per-operation PNG graphs via gnuplot.

This captures what criterion benchmarks miss: rehash sawtooth, cache boundary transitions, and natural load factor cycling across the full N range.

### Hash tag variant sweep

`./scripts/sweep-hash-tag.sh` runs the sweep benchmark three times — once per `hash_tag` feature variant (`reduced-hash-asm`, `reduced-hash-128`, no features) — and merges results into a single CSV with suffixed design names (e.g. `OvInline/asm`, `OvInline/128`, `OvInline/pure`). Plots include only variants present for each supported operation and design. `--plot-only` also accepts historical sweep labels without merging them with current labels.

```bash
./scripts/sweep-hash-tag.sh                     # full comparison
./scripts/sweep-hash-tag.sh --design OvInline   # OvInline only
./scripts/sweep-hash-tag.sh --op lookup_hit     # one operation
```

For criterion benchmarks, compare variants directly:

```bash
cargo bench --bench throughput                              # asm (default)
cargo bench --bench throughput --no-default-features --features reduced-hash-128
cargo bench --bench throughput --no-default-features        # pure Rust
```

### throughput.rs

Pre-warmed tables. Measures pure operation cost.

| Benchmark       | What it measures                       |
| --------------- | -------------------------------------- |
| insert          | Insert into pre-warmed table           |
| lookup_hit      | Successful lookup                      |
| lookup_miss     | Failed lookup                          |
| remove          | Remove all keys from full table        |
| insert_existing | Overwrite existing keys                |
| iteration       | Full table scan                        |
| entry_or_insert | `entry().or_insert()` on occupied keys |

### construction.rs

Includes allocation overhead. Measures costs that happen once per table lifetime.

| Benchmark            | What it measures                 |
| -------------------- | -------------------------------- |
| grow_from_empty      | Insert N into `::new()`          |
| insert_with_capacity | Insert N into `with_capacity(N)` |
| clone                | Clone a full table               |
| from_iter            | `collect()` from iterator        |

### distributions.rs

Pre-allocated at 70% nominal load. Tests key distribution and value size sensitivity.

### workloads.rs

Realistic mixed scenarios: equilibrium churn, read-heavy (95/5), write-heavy (50/30/20), counting/aggregation, post-delete lookup, miss ratio sweep.

### tag_collision.rs

Regression guard for the IPO/IPO64 tag/group-index collision fix (commit 8992137 + IPO64 default flip in 7815e8e). Two A/B comparisons:

- **IPO** (16-slot, AND-indexed): default `HighTomb` vs the always-collides `LowTomb` (full byte-0/AND-mask overlap at any size). Sized at 100K, 1M, and 4M to show the absolute gap widening with table size.
- **IPO64** (64-slot, shift-indexed): default `LowTomb` vs the collision-prone `HighTomb` (top byte = group index → immediate collision).

Expected signal at 4M for IPO: `LowTomb` ≈ 20x slower on miss. Validates that the tag bytes stay disjoint from the group-index bits.

### dispatch.rs

Each pair uses the same keys, capacity request, and benchmark helper. Use it to spot regressions in the wrapped path, not to assign a timing difference to a single enum match. The wrapped `iter` case uses the `OptiMap` iterator enum, not `Box<dyn Iterator>`.

The repeatability pilot (`scripts/bench-repeatability.sh`) is a separate control: A and A2 repeat `dispatch/lookup_hit/Ipo_raw/medium`, and S uses `dispatch/lookup_hit/FlatBTree_raw/medium` as a sensitivity contrast. Neither is a wrapper overhead estimate.

## Allocation Overhead at 1M

At 1M elements, `with_capacity` allocates ~32MB via `mmap`. The kernel lazily zero-fills ~7,680 pages on first write, at ~1.5µs per fault = **~11ms of page fault overhead per iteration**.

This affects both us and hashbrown equally. The `insert_prealloc` benchmark isolates true insert throughput:

| Config                         |       ours | hashbrown |   ratio   |
| ------------------------------ | ---------: | --------: | :-------: |
| insert_u64 1M (alloc per iter) |    20.8 ms |   25.3 ms |   0.82x   |
| insert_prealloc 1M (no alloc)  | **9.5 ms** |   12.0 ms | **0.79x** |

This also explains why "single allocation regression" tests showed +40-108% at 1M: the benchmark was measuring allocation strategy differences (glibc arena caching for smaller allocs vs mmap/munmap for one large alloc), not insert performance.

## RNG

All benchmarks use SFC64 RNG with checksummed outputs (Ankerl methodology).

## Load Factor Sensitivity

`load_factor.rs` uses a fixed capacity request at each scale and varies the starting key count. It rounds up to a power-of-two group count using a reference table with 15 slots per group and a 7/8 fill limit. The target percentage of those reference slots gives the key count, rounded down. Labels report that count as a rounded percentage of reference slots, not the effective occupancy of each backend.

For example, a request for 100,000 entries at `85pct` yields 104,448 keys. That fills 85% of UFM's 122,880 slots but about 79.69% of Splitsies' 131,072 slots (16 slots per group).

Historical findings (percentages are nominal):

- **Hit performance is flat** across load factors for both implementations
- **Miss crossover** at ~70-75% load (100K scale) and ~45% load (1M scale)
- At 85% load, overflow-bit designs are 1.8-3.6x faster on misses
