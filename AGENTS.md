# OptiMap — Agent Context

## What This Is

A Rust library (`optimap`) providing multiple SIMD-accelerated hash map implementations with different performance trade-offs, benchmarked against hashbrown (Rust's std HashMap).

## Designs

| Design | Key Idea | Best At |
| --- | --- | --- |
| **UnorderedFlatMap** | 15-slot groups, overflow byte | High-load miss, churn |
| **Splitsies** | 16-slot, separate overflow array | Balanced (miss + insert), tombstone-free |
| **InPlaceOverflow** | 16-slot Swiss-table, 254-value tag (`HighTomb`) | Lookup hit, insert; miss at large N (wider tag) |
| **HighTag128_TombMap** (`MapType::Tomb`) | 16-slot Swiss-table, 128-value tag (hashbrown-equivalent) | `Policy::auto` default; wins hit + remove at most sizes (sweep-2026-05-13) |
| **IPO64** | 64-slot cache-line, AVX-512 | Specialty: high-load resilience |
| **Gaps** | 15-slot + power-of-2 buckets | Iteration |
| **SoaMap** | Separate key/value arrays (SoA) | Large-value workloads |
| **FlatBTree** | 256-byte B+ tree nodes | Sorted iteration, range queries; predictable insert latency (no resize spikes) |

## Build & Test

```bash
# Uses flake.nix devShell (direnv auto-activates)
cargo test
cargo bench

# Sweep benchmarks (continuous N-curve, CSV + PNG plots)
./scripts/sweep-bench.sh

# Miri (UB detection) — uses scalar SIMD fallbacks via cfg(miri)
RUSTFLAGS="" MIRIFLAGS="-Zmiri-disable-isolation" cargo miri test
```

Requires Rust nightly (for SIMD intrinsics) + miri component. The flake provides both.

## Architecture: Two Design Families

Hash map designs split into two families based on deletion strategy:

**Overflow-bit family** (tombstone-free): UFM, Splitsies, Gaps, matrix variants

- Overflow bits track displaced entries → O(1) miss termination
- Deletion clears the slot and adjusts max_load — no tombstones
- Generic `RawTable<K,V,L: GroupLayout>` in `src/raw/overflow_table.rs`

**Tombstone family**: InPlaceOverflow (IPO), IPO64, `LowTomb_TombMap`, `HighTag128_TombMap`, `HighTomb_Tomb64Map`

- Tombstones for deletion, EMPTY-based probe termination (like hashbrown)
- IPO's `RawTable<K,V,T: TombstoneTag>` in `src/in_place_overflow/raw/mod.rs`
- IPO64's `RawTable<K,V,T: TombstoneTag>` in `src/ipo64/raw/mod.rs`

Both families use the **mid-pointer memory layout**: a single `ctrl` pointer sits between buckets (backward) and metadata (forward). This eliminates a struct field and an address computation from the hot path — the same trick hashbrown uses. For overflow-bit designs, the overflow region sits after metadata (also forward from ctrl).

### Parameterization axes

The design space is parameterized by composable traits:

| Axis | Trait | Implementations |
| --- | --- | --- |
| **Tag extraction** | `TagStrategy` / `TombstoneTag` | `LowTag255`, `LowTag128`, `LowTomb`, `LowTag255ChSafe`, `HighTag128`, `HighTag255`, `HighTomb`, `HighTag128ChSafe`, `HighTag255ChSafe` (named `<Region><Kind><Width>[ChSafe]`: hash region + tag/tomb + value count; `ChSafe` = tag ⊥ channel ⊥ group index) |
| **Overflow storage** | `OverflowStrategy` | ByteSeparate (8-channel), BitSeparate (1-bit), UfmEmbedded (byte 15) |
| **Group indexing** | `GroupLayout::GROUP_INDEX_REGION` | `HashRegion::High` = shift-based (`h >> shift`, default) or `HashRegion::Low` = AND-based (`h & mask`) |
| **Group ops** | `GroupOps` / `Group<SLOT_MASK>` | 15-slot (0x7FFF) or 16-slot (0xFFFF) |
| **Load factor** | `GroupLayout::LOAD_FACTOR_NUM/DEN` | `GroupLayout` defaults to 7/8 (87.5%) for overflow-bit layouts; individual layouts can override it |

New design variants are ~30 lines: a type alias composing these traits. The `matrix_types` module in `src/lib.rs` has experimental combinations.

**AND-based indexing constraint**: uses low hash bits for group index, so tags must come from top bits (`HighTag*`). `LowTomb` is _not_ safe under AND indexing — bits 0–7 overlap with the AND mask. IPO uses `HighTomb` (top byte) as default; IPO64 (shift-indexed) uses `LowTomb` (bottom byte, the cheapest tombstone tag). For 8-bit overflow channels under AND indexing, use shifted channel strategies (`HighTag128ChSafe`, `HighTag255ChSafe`) that source channels from top bits too. Standard channel strategies (`1 << (h & 7)`) correlate with the AND group index.

## Project Structure

- `src/` — All implementations, including the `Map`/`HashedMap`/`SortedMap`/`Set`/`SortedSet` trait implementations
  - `raw/` — Shared infrastructure:
    - `table_api.rs` — `RawTableApi<K,V>` trait (internal contract for all raw table backends)
    - `group_layout.rs` — `GroupLayout` trait + `Layout16`/`Layout16And` + named layouts
    - `tag_strategy.rs` — `TagStrategy` trait (tag + overflow channel extraction)
    - `overflow_strategy.rs` — `OverflowStrategy` trait (ByteSeparate, BitSeparate)
    - `generic_group.rs` — Shared SIMD group ops parameterized by slot mask
    - `overflow_table.rs` — Generic overflow-bit `RawTable<K,V,L>` (mid-pointer layout)
    - `bitmask.rs`, `hash.rs`, `group.rs` — Bitmask, hash mixing, legacy UFM group ops
    - `mod.rs` — Legacy UFM RawTable (still used by `set.rs`)
  - `generic_map.rs` — `GenericMap<K,V,S,R>` (single map wrapper over any RawTableApi backend)
  - `raw_entry.rs` — `raw_entry()` / `raw_entry_mut()` builders on `GenericMap` (hash + custom-eq lookup, hashbrown shape)
  - `map.rs` — `UnorderedFlatMap` type alias (= `GenericMap` + `UfmLayout`)
  - `set.rs` — UnorderedFlatSet (hand-tuned set with SIMD fast-path)
  - `split_overflow/` — `Splitsies` type alias (= `GenericMap` + `SplitsiesLayout`)
  - `in_place_overflow/` — InPlaceOverflow (own RawTable + TombstoneTag, mid-pointer layout)
  - `ipo64/` — IPO64 (own RawTable + TombstoneTag + RawTableApi impl, GenericMap alias)
  - `gaps/` — `Gaps` type alias (= `GenericMap` + `GapsLayout`)
  - `soa/` — SoA layout: `SoaRawTable<K,V,L>` + `SoaGenericMap` (separate key/value arrays)
  - `flat_btree/` — FlatBTree (B+ tree, independent architecture)
  - `traits.rs` — `Map` facade and `HashedMap`/`SortedMap`/`Set`/`SortedSet` traits, plus impls for hashbrown/std
  - `generic_set.rs` — `GenericSet<T, M>` wrapper (set from any hash map via `HashedMap<T, ()>`)
  - `optimap.rs` — `OptiMap<K, V>` smart wrapper with dynamic backend selection (FlatBTree available via `OptiMap::flat_btree()` or `Hint::Sorted`)
  - `opti_set.rs` — `OptiSet<T>` smart set wrapper (wraps `OptiMap<T, ()>`; sorted via `OptiSet::flat_btree()` / `from_sorted_iter`)
- `benches/` — Criterion benchmarks (throughput, construction, distributions, workloads, load_factor, sets)
- `tests/` — Integration tests
- `docs/` — mdbook: designs, benchmarks, optimization logs, roadmap

## Key Design Decisions

- All designs use **foldhash** by default (avalanching, fast)
- Overflow-bit designs (UFM, Splitsies, Gaps) are **tombstone-free** with O(1) miss termination
- IPO/IPO64 use **tombstones** like hashbrown but with 254 hash values (vs hashbrown's 128)
- `HashedMap` (hash dispatch) lets benchmarks compare hash-map implementations with hashbrown. `SortedMap` uses key ordering and adds sorted operations such as range queries. The `Map` facade exposes common operations across both families, requires `K: Hash + Eq + Ord`, and leaves sorted operations on `SortedMap`.
- Most types implement only one of `HashedMap` and `SortedMap`. `FlatBTree` implements both: its `HashedMap` impl exists for `GenericSet` compatibility and scans leaves in O(n) for lookups because the borrowed key need not implement `Ord`. `SortedMap` and `Map` both use `FlatBTree`'s native ordered lookup.
- `HashedMap` trait covers full std::HashMap interface: get/insert/remove/entry + get_key_value, remove_entry, retain, drain, reserve, shrink_to_fit, iter_mut, keys, values, values_mut, try_insert, into_keys, into_values
- `GenericMap` also exposes `raw_entry()` / `raw_entry_mut()` (hashbrown shape) — `from_key` / `from_key_hashed_nocheck` / `from_hash` with a `Fn(&K) -> bool` eq closure. Lives outside the `HashedMap` trait (it's hash-dispatch-only and not offered by std/hashbrown via the trait surface).
- `Set` trait mirrors HashedMap for sets: insert/contains/get/remove/take/retain/drain/reserve/shrink_to_fit/iter
- `SortedMap` trait covers ordered ops: first/last_key_value, pop_first/pop_last, range, iter_sorted
- `SortedSet` trait mirrors SortedMap for sets: first/last, pop_first/pop_last, iter_sorted, range
- Entry API matches std: or_insert, or_insert_with, or_insert_with_key, or_default, and_modify, into_key
- OptiMap has full entry API via enum `Entry`/`OccupiedEntry`/`VacantEntry` types with `entry_match!` macro dispatch
- `OptiMap<K, V>` wraps seven backends (Ufm/Splitsies/Ipo/Tomb/Gaps/Ipo64/FlatBTree) behind an enum with policy-driven selection. `Policy` is a user-configurable list of `(min_capacity, backend)` bands; `Policy::auto()` is the default (single-band `MapType::Tomb`). Auto-transitions on resize: `OptiMap::insert` reads capacity before/after, and on grow consults the policy — if a different band applies, drains + reinserts into the new backend. Pinned backends (`OptiMap::with_type`/`tomb()`/`ipo()`/…) never transition.
- `OptiSet<T>` wraps `OptiMap<T, ()>` with set-specific API, inheriting all Hint/MapType/Backend selection
- Sorted containers go through `OptiMap` / `OptiSet` pinned to `MapType::FlatBTree` (constructors: `OptiMap::flat_btree()`, `OptiMap::sorted_with_capacity()`, `OptiMap::from_sorted_iter()`, plus the parallel `OptiSet` variants; `Hint::Sorted` selects FlatBTree through the auto policy). Sorted-only ops (`first/last_key_value`, `pop_first/last`, `iter_sorted`, `range`, `range_mut`, `split_off`, `append`) panic on hash backends.

## Working Practices

- **Long-term plans and future work go in `docs/src/roadmap.md`**, not in ephemeral plan files. The roadmap is checked into the repo and survives across sessions.
- Investigation results and design rationale belong in `docs/` (mdbook) alongside the code they describe, not in external notes.

## Optimization Status

All designs have been through extensive optimization passes. See `docs/src/optimization/` (mdbook) for detailed logs and `docs/src/roadmap.md` for current open/closed work.

Key results (107K entries, `HighTag128_Tomb` (formerly `Hi128_Tomb`) vs hashbrown):

- Lookup hit: 4.07 vs 4.25 ns (4% faster)
- Insert: 503 vs 603 µs (17% faster)
- Remove: 763 vs 1079 µs (29% faster)

Key optimizations applied:

- **Mid-pointer memory layout** — single `ctrl` pointer between buckets (backward) and metadata (forward), eliminating a struct field and address computation
- **AND-based group indexing** — `h & mask` (1 instruction) vs `h >> shift` (2 instructions), applied to IPO and 1-bit overflow designs
- **Tag-group decorrelation** — tags must use hash bits disjoint from group index bits; AND indexing requires tags from top bits (57+)

Future ideas (see plan file): AND indexing for 8-bit overflow with shifted channels, mid-pointer for 15-slot designs (UFM/Gaps embed overflow → only 2 regions).
