# Future Work

Ordered roughly by expected impact. Items in the "Closed" section have been thoroughly investigated and proven unproductive — see [Closed Investigations](optimization/closed.md) for details.

## Recently Completed

### June 2026

| Item | Scope |
| --- | --- |
| CHD build-path profiling — `ChdPhf::build_with_profile` + `examples/profile_chd.rs` | Precondition for any CHD build optimization landed. **API**: `ChdBuildProfile` struct (`total`, `duplicate_check`, `bucket_assign`, `counting_sort`, `order_sort`, `displacement_search` Durations summed across all seed retries that ran, plus `seed_retries`, `bucket_count`, `max_bucket_size`, `displacement_attempts`, `max_displacement_used` counters) returned from `ChdPhf::build_with_profile(hashes, m)`; the trait-level `PerfectHashFunction::build` is now a thin wrapper. Always-on (~10 `Instant::now` per build + one u64 increment per inner-loop attempt — sub-microsecond next to a multi-hundred-ms build). Re-exported at crate root. **Example**: `cargo run --release --example profile_chd [-- 10000,100000,1000000]` prints the per-phase split + diagnostic counters. **Findings (carbon, SFC64-mixed unique u64 hashes, default λ=5)**: at **N=1M** total 868.958 ms — `displacement_search` **97.3 %** (845.713 ms), `duplicate_check` 1.9 % (16.175 ms), `counting_sort` 0.4 % (3.064 ms), `bucket_assign` 0.3 % (3.020 ms), `order_sort` 0.1 % (0.982 ms), residual ~0 %. Counters: 200 000 buckets, `seed_retries = 1`, `max_bucket_size = 18`, `displacement_attempts = 212 953 274` (1064.77 avg per bucket), `max_displacement_used = 1 322 244`. At N=100K the split is the same shape (97.8 % displacement, 1.6 % dup-check), at N=10K still 97.9 % displacement. **Implications for the queue**: (1) the displacement search itself is *the* bottleneck — every scaffolding phase (assign / counting sort / order sort) is ≤0.4 %, so optimizing them is pure noise. (2) The `max_displacement_used = 1.32 M` outlier on a 1 M-key minimal build is a long-tail signal: one or two near-saturation buckets eat a disproportionate share of attempts at minimal load. (3) **Parallel multi-seed CHD (TODO-ca38c685)** is well-targeted at the cost: 213 M attempts inside a single seed's search is embarrassingly parallel across seeds; racing N seeds → keep first success would benefit from the high per-seed variance the long-tail counter exposes. (4) Per-attempt cost is small (`slot_of` mixer + bitset test + linear scan over the tentative `Vec`) — gains there are constant-factor at best; the win is reducing *attempt count*, which means either a smarter per-bucket displacement search (PTHash's pilot table), a non-minimal `m` (slack lowers attempt count steeply), or seed-racing. (5) Duplicate check at 1.9 % is real but small — the sort-based gate at 16 ms / 1 M keys could trivially become an N-pass hash-set, but the savings are bounded by what's already a 2 % slice. **Tests**: 599/599 lib (+2 new) + 20/20 doctests pass; clippy clean. **Deferred**: parallel multi-seed using the profile to decide thread count (TODO-ca38c685, now strongly motivated); PTHash impl (TODO-57d6676f) — the pilot-table approach attacks the inner-loop attempt count directly; λ sweep (TODO-3315659b) is still useful but the profile suggests the leverage is small at minimal m. |
| `PerfectMapMultilevelBucketed` / `PerfectSetMultilevelBucketed` — 2-level bucketed PHF | Fourth ship on `src/perfect/`. Sibling to single-level `PerfectMapBucketed` that lifts the Poisson-tail λ ceiling by *accepting* level-0 overflow as routine and routing the small fraction of overflowing keys into an independent level-1 fallback. **Algorithm** (`src/perfect/bucketed/multilevel.rs`): level 0 runs a modified single-shot placement at λ₀ = 8 (default) — buckets exceeding K = 16 are marked in a 1-bit-per-bucket overflow bitset rather than aborting the seed. Their keys are collected and fed to a regular `BucketedPhf::build` at λ₁ = 4 (its independent seed family + seed-retry budget handles the small tail). At λ₀ = 8 the Poisson math gives `P(Poisson(8) > 16) ≈ 0.003` so ~0.6 % of keys reach level 1. **Lookup**: `classify(hash) -> (level, bucket)` does the level-0 bucket projection + one bit-test in the overflow bitset; on the common no-overflow path, that bit-test is the only added cost vs single-level. **Storage**: per-level tag + entry arrays (level-1 boxes empty when no overflow). At λ₀ = 8, K = 16 the level-0 tag table is `8·K/λ₀ = 16` bits/key (halved vs single-level's 32 bits/key at λ = 4) plus a `1/λ₀ = 0.125` bits/key overflow bitset; level 1 contributes ~0.2 bits/key. Slot array is ~2n at level 0 + tiny at level 1, vs single-level's 4n — entries-side memory roughly halved at scale. **API**: `PerfectMapMultilevelBucketed<K, V, S>` / `PerfectSetMultilevelBucketed<K, S>` with `from_iter_perfect` / `from_entries` / `from_keys`. `MultilevelBucketedConfig { lambda_0, lambda_1 }` exposes both knobs; `MultilevelBucketedPhf` exposes the algorithm. `OptiMap::make_perfect_multilevel_bucketed{,_with}` + `OptiSet::make_perfect_multilevel_bucketed{,_with}` on the fluent surface. Re-exported at crate root. **Bench results (bench-2026-06-04 follow-up, u64/u64, carbon)**: Construction at 1M — map 48.9 ms (20.4 Melem/s) vs single-level bucketed map 62.6 ms (16.0 Melem/s), **28 % faster** (less slot-array allocation pressure with the halved slot count); set 19.9 ms (50.2 Melem/s), matches single-level set. CHD-MPH still 786 ms (1.3 Melem/s), ~16× slower. Hit lookup at 1M — **set: 9.5 ms / 105.2 Melem/s vs single-level set 18.8 ms / 53.2 Melem/s — 2× faster**, now 2nd-fastest set at 1M behind CHD-backed PerfectSet (5.6 ms / 178 Melem/s). Map: 21.6 ms / 46.2 Melem/s vs single-level map 25.1 ms / 39.8 Melem/s (16 % faster); CHD-MPH still leads at map hit (8.1 ms / 124 Melem/s for `PerfectMap`, 5.0 ms / 200.9 Melem/s for `PerfectMapUnchecked`). Miss lookup at 1M — map 257.9 Melem/s vs single-level 285.9 (−10 %); set 266.6 Melem/s vs single-level 316.5 (−16 %). The extra bit-test on the overflow bitset hurts miss slightly. Multi-level still beats `PerfectMap` / `PerfectSet` (CHD-MPH) by ~2.5× on miss because the SIMD tag scan rejects before the entries array. At smaller N (10K, 100K) multi-level runs 5–25 % slower than single-level on every operation because cache pressure isn't biting and the extra indirection is pure overhead; the wins materialize at 1M where the halved slot array helps cache residency. **Tests**: 22 new module tests in `multilevel.rs` (build/empty/single/small/medium round-trips, classify-matches-placements, forced overflow at λ₀ = 14, map+set round-trips at 256/50 K/5 K, string keys, drop counting across both levels, iter, duplicate-hash rejection, λ-out-of-range panic, bits/key sanity). +1 doctest. 597/597 lib + 19/19 doctests pass. **Verdict**: hit-lookup at 1M improves substantially (set nearly 2× faster), construction matches or beats single-level, miss-lookup loses ~10–15 %. CHD-MPH (`PerfectMapUnchecked` / `PerfectSet`) remains the hit-lookup champion at scale — multi-level closes the gap meaningfully but does not displace CHD on hit. Keeping both single- and multi-level shipped; user picks based on workload (multi-level for hit/memory at >100K, single-level for miss-dominant or smaller N). Roadmap targets (1)/(3)/(4) met; (2) `PerfectMapUnchecked` hit-lookup match not met (closed ~50 %); (5) memory-vs-Unchecked not yet measured. **Deferred**: λ tunability sweep across {6, 8, 10, 12, 14} × N to pin the default sweet spot more rigorously; BBHash / PTHash impls if a more compact MPH is wanted; bench memory footprint directly. |
| `PerfectMapBucketed` / `PerfectSetBucketed` — bucketed PHF prototype | Third ship on `src/perfect/`. New sibling family under `src/perfect/bucketed/` — separate algorithmic class from CHD-MPH. Each key is assigned to a bucket of K=16 slots via `bucket(h, seed) mod r`; construction succeeds the first time every bucket holds at most K keys, otherwise the seed is incremented for a fresh hash family. Lookup is one bucket index + one SIMD tag scan (`_mm_load_si128` + `_mm_cmpeq_epi8` + `_mm_movemask_epi8` on a 16-byte aligned tag slab via `repr(align(16))`) + key compare on hits. **DEFAULT_LAMBDA = 4** — the original λ=12 prediction in the roadmap was wrong: at K=16, P(Poisson(12) > 16) ≈ 13 % so any sizeable r overflows every seed. The Poisson tail makes single-shot seed-retry require λ ≪ K (λ=4 ⇒ P(overflow) ≈ 1e-6 ⇒ first seed almost always succeeds at 1M). Multi-level schemes (BBHash, PTHash) recover λ near K by overflowing into a secondary structure — that's a follow-up, see Open. **Storage**: tags `Box<[BucketTags]>` (one cache line per bucket), entries `Box<[MaybeUninit<(K,V)>]>` of length `r·K`, drop walks tags to find live slots. **Tag space**: reuses `crate::hash_tag` (255 distinct values via `reduced-hash-asm`); 0x00 = empty sentinel. Tag collisions inside a bucket are resolved by the key compare on hits — they don't break the build. No `Unchecked` variant — single-byte tag collisions ~1/255 inside a bucket of 16 would silently return wrong values. **Bench results (bench-2026-06-04, u64/u64)**: Construction at 1M — bucketed map 59.5 ms vs CHD-MPH 740 ms (**12.4× faster**); bucketed set 19.6 ms (**38× faster**, matches Byte7_128_Tomb). Still 4.5× / 1.5× slower than hashbrown. Miss lookup at 1M — bucketed map 270 M/s vs CHD-MPH 61 M/s (**4.4× faster**); bucketed set 339 M/s **matches/beats hashbrown (327 M/s)** — predicted SIMD-tag-rejection win confirmed. Hit lookup at 1M — bucketed map 43.5 M/s vs CHD-MPH 132 M/s (**3× slower** at scale); set 61 M/s vs hashbrown 80 M/s. The forced λ=4 → 4n slot entries array (~64 MB at 1M for `(u64,u64)`) is cache-hostile; the roadmap's prediction that bucketed would *win* hit-lookup at large N was wrong. **API**: `PerfectMapBucketed<K, V, S=DefaultHashBuilder>` and `PerfectSetBucketed<K, S>` with `from_iter_perfect` / `from_entries` / `from_keys`. `BucketedConfig { lambda }` exposes the λ knob; `BucketedPhf` exposes the algorithm. `Placements { bucket, slot }` returned alongside the PHF for map/set construction. Re-exported at crate root. **Tests**: 24 module tests pass (empty/single/small/medium/large round trips, string keys, drop counting, custom λ, set intern pattern, duplicate-hash rejection, λ-out-of-range panic, SIMD `match_tag_16` correctness, tag-slab alignment sanity). 568/568 lib + 17/17 doctests pass. Bench suite (`benches/perfect.rs`) extended with both variants across all three groups. **Verdict**: ship as the build-cost-sensitive / miss-heavy alternative; CHD-MPH (`PerfectMapUnchecked`) remains the hit-lookup leader. Multi-level extension shipped above — partial win on hit, ~10–15 % regression on miss. |
| Perfect-hash family: dense fast-path + `PerfectSet` | Second ship on `src/perfect/`. **(1) Dense `PerfectMap`.** Previous `PerfectMap` was `Box<[Option<(K, V)>]>` regardless of load factor — wastes the layout niche on small V (`Option<(u64, u64)>` is 24 B vs raw `(u64, u64)` 16 B, a 50 % per-slot overhead pinned in `dense_layout_skips_option_niche`). New `PerfectMap<K, V, P, S>` is dense `Box<[(K, V)]>`, minimal-only (m = n) — drops the `Option` wrapping and the `load_factor` knob since dense ⟺ minimal. Old configurable type renamed to `PerfectMapSparse<K, V, P, S>` and constrained to its actual use case (load factor > 1.0 for faster builds with slack slots). `PerfectMapConfig` stays on `PerfectMapSparse` only. **(2) `PerfectSet<K, P, S>`.** Exact membership without false positives — the niche probabilistic filters (Bloom / Xor / Binary Fuse / Ribbon) don't fit because they have FPR > 0. Storage is `Box<[K]>` of size n. `contains`, `get` (for the intern pattern: query by `&Q`, retrieve `&K`), `iter`, `len`. No `PerfectSetUnchecked` — a set without stored keys can't distinguish in-set from out-of-set queries (would always answer "true"), so it's degenerate. **OptiMap surface:** `make_perfect` returns dense (was sparse), new `make_perfect_sparse(config)` returns Sparse, `make_perfect_unchecked` unchanged. `OptiSet::make_perfect()` returns `PerfectSet`. **Re-exports:** `PerfectMapSparse`, `PerfectSet` added at the crate root alongside the existing perfect-hash names. **Tests**: 544/544 lib + 11/11 integration + 17/17 doctests pass (was 534/534 / 17/17). 9 new perfect-module tests: dense empty / single / small / medium / large / string / iter round-trips, sparse non-minimal + minimal-still-works + `load_factor < 1.0` panic, unchecked unchanged, plus 8 PerfectSet tests (empty, single, small, medium, large, intern pattern, iter, duplicate-key rejection) and the storage-size sanity assertion. Clippy clean. **Design rationale**: see the "Where composition breaks down" / "What's elegant vs what's expedient" discussion — PerfectMap's design axes (algorithm × key-representation × value-layout × build-strategy) are disjoint from the mutable-map axes (Tag × Overflow × GroupOps × indexing × load factor), so `src/perfect/` is grown as a parallel hierarchy with its own composition rules. **Deferred for follow-up**: PTHash / BBHash impls (algorithm axis, plug-in via `PerfectHashFunction` trait); a sibling `src/filter/` module with Binary Fuse / Xor8 filters that compose with `PerfectMapUnchecked` to give bounded-FPR miss-safe value lookup at minimum total bits; parallel multi-seed CHD build. Fingerprint-in-perfect variant explicitly rejected — strictly dominated by filter + Unchecked on space × CPU. |
| `PerfectMap` / `PerfectMapUnchecked` + `OptiMap::make_perfect`* | New read-only perfect-hash map flavors. **(1) `PerfectHashFunction` trait** in `src/perfect/phf.rs` — algorithm-agnostic interface: `build(hashes, m) -> Result<Self, BuildError>` + `index(hash) -> usize` + `capacity` + `bits_per_key`. Lets future algorithms (PTHash, BBHash) slot in as new impls without touching the user-facing `PerfectMap` type. **(2) `ChdPhf`** in `src/perfect/chd.rs` — CHD construction (Belazzougui-Botelho-Dietzfelbinger 2009). λ=5 buckets, splitmix64 mixer for the derived bucket/slot hash families, **displacement `d` mixed into the slot hash (not added)** so each `d` is an effectively independent hash family — the additive-`d` form fails minimal builds whenever two keys in the same bucket share a slot residue mod m. Counting-sort key→bucket layout (one flat `Vec<u32>`, no per-bucket allocations), dense bitset for occupied slots, up to 32 seed-family retries before reporting `BuildError::Exhausted`. Upfront `O(n log n)` duplicate-hash gate fail-fasts to `BuildError::DuplicateHash` — no PHF can resolve a true u64 collision. Empty-set special case returns 0 from `index` (callers guard their slot array). **(3) `PerfectMap<K, V, P = ChdPhf, S = DefaultHashBuilder>`** — stored keys, miss-safe. Slot array is `Box<[Option<(K, V)>]>` sized to `ceil(n * load_factor)`. `get`/`contains_key`/`iter`/`keys`/`values`/`len`/`capacity` + `phf_bits_per_key` diagnostic. **(4) `PerfectMapUnchecked<K, V, P, S>`** — unstored, minimal-only (m = n). Slot array is `Box<[V]>` of size n. `get_unchecked` returns `&V` directly with no key compare. Contract: caller guarantees membership; out-of-set keys return arbitrary in-set values (no UB — `get_unchecked` uses `slice::get_unchecked` on an always-fully-initialized array, soundness backstop is the minimal invariant). **(5) `PerfectMapConfig { load_factor }`** — default 1.0 (minimal). `OptiMap::make_perfect(self)` defaults; `make_perfect_with(self, hasher, config)` is fallible and configurable; `make_perfect_unchecked(self)` builds the unstored flavor. **Tests**: 17 in the `perfect::*` module pass — empty/single/small/medium/large stored round-trips (n ∈ {0, 1, 256, 10K, 100K}), unchecked round-trips (n ∈ {256, 10K}), non-minimal load_factor 1.5, string keys, iter coverage, duplicate-hash error path, `load_factor < 1.0` panic. 534/534 lib + 16/16 integration + 17/17 doctests pass overall. **Deferred**: PTHash / BBHash impls (trait is ready); dense `Box<[(K, V)]>` storage fast-path for `load_factor = 1.0` stored variant (currently uses `Option<(K, V)>` uniformly, wastes the niche on small V); criterion benches comparing `PerfectMap::get` vs hashbrown/Tomb at fixed key sets. |
| `Hint` retunes: `ReadHeavy`/`WriteHeavy` → `Tomb`; new `MissHeavy` → `Ipo`; new `LowLatency` → `FlatBTree` | Three coupled changes to `Policy::for_hint`, validated against the 2026-06-02 overnight sweep. **(1) `ReadHeavy`/`WriteHeavy` → `MapType::Tomb` (single-band).** Was: `Ipo` at cache-resident sizes, `Splitsies` past `TOMBSTONE_DRAM_CLIFF` (legacy 2-band shape). Sweep verification: Tomb matches TombWide on lookup_hit at 500K (5.49 vs 5.51 ns, tied), wins at 1M (6.75 vs 8.27 ns, 1.23×), 2M (6.79 vs 8.06, 1.19×), 5M (6.49 vs 6.89, 1.06×), 10M (12.60 vs 14.88, 1.18×). Tomb is also the `Auto` default — `ReadHeavy`/`WriteHeavy` now share its single-band shape. **(2) New `Hint::MissHeavy` → `MapType::Ipo`.** Wider `Byte7_254` tag cuts false-match rate 1/127 → 1/254. Sweep verification at lookup_miss: TombWide beats Tomb at 500K (2.33 vs 2.86 ns, 1.23×), 1M (2.51 vs 2.92, 1.16×), 2M (2.70 vs 3.32, 1.23×), 5M (3.37 vs 4.13, 1.23×), 10M (3.20 vs 4.77, 1.49× — also beats hashbrown's 5.58). Targets caches with low hit rate and hash-join probe sides. **(3) New `Hint::LowLatency` → `MapType::FlatBTree`.** Trade off median speed for predictable per-op latency. Sweep verification on insert across N∈[1K,1M]: max/p50 ratio is FlatBTree 14× vs Tomb 40× / hashbrown 72× / TombWide 80×. Caveat documented on the variant: ~3-10× slower median insert, log-N lookup. Requires `K: Ord + Clone` (same constraint as `Hint::Sorted`). **Cleanup**: `TOMBSTONE_DRAM_CLIFF` const removed — was only consulted by the legacy `ReadHeavy`/`WriteHeavy` 2-band shape, now dead. **Tests**: 517/517 lib pass. New: `hint_constructors` (both OptiMap and OptiSet, all 6 explicit hints), `read_write_heavy_pin_tomb_at_all_caps`, `miss_heavy_pins_ipo`, `low_latency_pins_flat_btree`. Doc-string updated on each `Hint` variant citing the sweep-2026-06-02 numbers. |

### May 2026

| Item | Scope |
| --- | --- |
| Tombstone-backend rehash specialization (small-N gap, partial) | First concrete cause found for the "hashbrown wins at small N" gap. `RawTable::rehash_with` (the `in_place_overflow` engine shared by Tomb/IPO/Tomb64) reused the general `insert_no_check` for every reinserted entry. On a freshly-allocated destination there are no tombstones, so `insert_no_check`'s per-group `match_byte(TOMBSTONE)` scan, its `first_tombstone` tracking, and its per-entry `len`/`growth_left` updates are all dead work. New `insert_after_resize(h, k, v)` does **one** SIMD op per probed group (`match_empty` only) and writes the slot; `rehash_with` bulk-applies `len`/`growth_left` once after the loop. `rehash_with` and `grow_or_rehash` marked `#[cold] #[inline(never)]` to keep resize code out of the hot insert path's I-footprint. Measured (criterion, full samples, clean pre/post baseline same machine state): `construction/grow_from_empty/Byte7_128_Tomb` **1K 21.1→18.6 µs (−12%)**, **10K 181→161 µs (−11%)**, both p<0.05; hashbrown unchanged (118 µs at 10K, noise); the Tomb-vs-hashbrown grow gap at 10K narrows 52%→36%. Steady-state insert into a warm cleared table unchanged (`throughput/insert` Tomb 90.8 µs vs hashbrown 91.7 µs — Tomb already slightly ahead). 515/515 lib tests pass. **Remaining gap is NOT closed and its cause is NOT initial-table size** (Tomb and hashbrown run near-identical resize cadence by N≈14; the original "smaller initial table" guess is wrong — that only diverges for N<14). A separate ~22% gap exists in _cold allocate-then-fill with zero resizes_ (`construction/with_capacity/10000`: Tomb 49 µs vs hashbrown 40 µs) — see Open for the still-unidentified residual. |
| OptiMap: `MapType::Tomb` + Shape-B transition-on-grow + user `Policy` | Three coupled changes addressing the sweep-2026-05-13 finding that the old `Hint::Auto` was "Splitsies-pinned forever" (organic-growth maps never re-evaluated the policy after the cap-0 initial pick). **(1) `Policy` struct.** New `pub struct Policy { bands: Vec<(usize, MapType)> }` with `band(min_cap, backend)` builder. `Policy::auto()`, `Policy::pinned`, `Policy::for_hint` factories. Replaces the old hardcoded `select_backend(hint, cap)` function. `Backend::Auto(Hint)` becomes `Backend::Auto(Policy)`. New `OptiMap::with_policy()` / `with_policy_and_capacity()` constructors. **(2) Transition-on-grow in `insert`.** `OptiMap::insert` now matches on `&self.backend`: pinned takes the bare `dispatch_mut!` path (compiler eliminates the match); auto goes through `insert_auto` which reads capacity before/after, and on grow with new-key inserts (`result.is_none()`) checks whether `Policy::backend_for(new_cap)` selects a different variant — if so, runs the existing `transition_to` (drain + reinsert into the new backend). Transition path is `#[cold] #[inline(never)]`; the per-insert cost for Auto is two capacity reads + a compare, zero for Pinned. **(3) `MapType::Tomb` variant.** Added `Tomb` (= `Byte7_128_TombMap` from `matrix_types`) as a 7th OptiMap backend alongside Ufm/Splitsies/Ipo/Gaps/Ipo64/FlatBTree. Plumbed through Inner, MapType, Iter/IterMut/IntoIter, Entry/OccupiedEntry/VacantEntry, `dispatch!`/`dispatch_mut!`/`entry_match!` macros, `build_inner`, `map_type`, `transition_to`, Debug/Clone/PartialEq impls, `OptiMap::tomb()` constructor. Local `tomb_types` alias module keeps the `GenericMap<…, RawTable<K, V, Byte7_128>>` type paths readable. **(4) New default policy.** `Policy::auto()` is now single-band `MapType::Tomb` (was 3-band Splitsies/Ipo/Splitsies). Per sweep-2026-05-13 across N = 100→10M and ops insert/hit/miss/remove/iterate, Tomb is the only design with no catastrophic regression — every other candidate has a specific N-window where it's ≥ 2× slower than Tomb on at least one op (OvSplit's 1M hit cliff at 10× slower than Tomb; OvInline's 5M hit cliff at 3× slower; TombWide's hit at 1M+ at 3-5× slower than Tomb on hit). Tomb wins lookup_hit + remove at all sizes ≥ ~10K; loses lookup_miss to overflow-bit family at small N by 50-80% relative (1-2 ns absolute) — judged not worth a band-switch for the unmarked-workload default. **Tests.** 637/637 pass. New: `auto_default_is_tomb_everywhere` (verifies single-band invariant), `auto_transition_on_organic_growth` + `custom_policy_drives_transitions` (Shape-B insert-time transition), `custom_policy_transition_on_reserve` (reserve-time transition), `policy_backend_for_lookup` + `policy_band_override` (Policy primitives). Retired: the 3-band-default-specific tests (`auto_transition_on_reserve`, `auto_transition_into_dram_band`, `auto_band_thresholds`) — replaced by the single-band assertion + custom-policy versions. `Hint::ReadHeavy`/`WriteHeavy` mappings still pin Ipo at cache-resident and switch to Splitsies past the tomb-DRAM cliff (legacy `for_hint` shape, deliberately not retuned in this change). |
| Entry API: lazy split propagation + single-map-ref VacantEntry | Two struct-shape cleanups that drop the `Entry` API stack footprint by ~5×. **(1) Lazy split prop on the Entry path.** `flat_btree::map::VacantEntry` used to carry a 264 B stack `PathBuf` (the root→leaf descent path) so that `propagate_split` could walk back up on a split cascade. Split into two variants: the eager `RawBTree::insert(k, v)` keeps record-on-descent (its PathBuf lives on the function stack frame, never crosses an API boundary), and the Entry path now uses `propagate_split_lazy` — chases parent pointers one level at a time, scanning each parent's children for the back-pointer, terminating as soon as a parent has room. Drops `flat_btree::map::VacantEntry` 296 → 32 B and `flat_btree::map::Entry` 296 → 32 B. **(2) Single map ref in hash backend VacantEntry.** `generic_map::VacantEntry` was storing `&'a mut R` + `&'a S` (table + hash_builder) — two refs to disjoint fields of the same `GenericMap`. Merged into a single `&'a mut GenericMap<K, V, S, R>` (mirrors what `RawVacantEntryMut` already does in `raw_entry.rs`). Drops `ufm::map::VacantEntry` 64 → 56 B and the 6-arm `optimap::VacantEntry` enum 72 → 64 B. **Combined size summary**: `optimap::Entry` 304 → 64 B (-79 %). **Perf**: criterion vs main, every FlatBTree delta within the std::BTreeMap noise floor on the same run (±5 %) — perf is statistically unchanged. The pre-existing record-on-descent was paying ~6 path pushes per insert that propagate_split mostly didn't consume; the lazy walk skips both the pushes and the wasted ancestor entries. **Side effect**: `clippy::large_enum_variant` warnings that were `#[allow]`-silenced on `optimap::Entry`/`VacantEntry` are no longer triggered — `#[allow]` attributes removed. 635 tests pass; 9 entry-specific miri tests pass including `entry_with_splits`. |
| Allocator stress test (`tests/alloc_stress.rs`) | Closes the only open "Testing / Quality" hash-map item. New `tests/alloc_stress.rs` installs a `#[global_allocator]` wrapper around `System` that (a) asserts every requested alignment is a power of two and that returned pointers honour it, (b) re-checks alignment on `dealloc` (would catch any bucket-layout math going off by a power-of-two on the way back to the allocator), (c) tracks live alloc count / live bytes via atomics. A single `#[test]` drives four scenarios — full insert / partial-remove / reserve / shrink lifecycle, oversized capacity hint with no inserts, oversized capacity hint with partial fill, 8-cycle insert/remove churn — across all five hash backends (UFM / Splitsies / IPO / IPO64 / Gaps). Each scenario asserts the live-alloc snapshot returns to baseline after drop. A fifth check confirms at least one allocation observes ≥ 8-byte alignment. Single `#[test]` rather than five — keeps the harness from running other test threads in parallel and perturbing the global counter. Gated `#[cfg(not(miri))]` since miri has its own UB / leak tracker. |
| `raw_entry()` / `raw_entry_mut()` on `GenericMap` | Closes the only open "API Completeness" hash-map item. Mirrors hashbrown's RawEntry API across every GenericMap-backed design (UFM, Splitsies, IPO, IPO64, Gaps, all SoA + matrix variants). New `src/raw_entry.rs` adds `RawEntryBuilder` (read) / `RawEntryBuilderMut` (mut) with three lookup forms: `from_key`, `from_key_hashed_nocheck`, `from_hash` (custom `Fn(&K) -> bool` eq closure). `RawEntryMut::Occupied` exposes `key`/`key_mut`/`into_key`, `get*`/`*_mut`/`into_*` for K and V plus the `(K, V)` joint variants, `insert(value)` / `insert_key(key)`, `remove`, `remove_entry`. `RawEntryMut::Vacant` exposes `insert(K, V)` (re-hashes) and `insert_hashed_nocheck(hash, K, V)` (reuses the builder's hash). Convenience: `RawEntryMut::or_insert` / `or_insert_with` / `and_modify`. Soundness note: a `&` reborrow inside IPO64's `key_ptr` (`&(*bucket).0`) narrowed provenance and blocked the `*const K → *mut K` cast `key_mut`/`insert_key` need; flipped to `&raw const (*bucket).0` so the resulting `*const K` retains the underlying `*mut (K, V)`'s mutability. Tests: 13 scenarios run across all five hash backends (65 total cases) — read forms, mut/vacant inserts, occupied replace/remove, `or_insert` / `and_modify` plumbing, `insert_key` in-place replace, interning pattern, drop-once verification. All pass under Miri (`cargo miri test --test raw_entry`, 13.4s). Deliberately scoped to GenericMap-only: `OptiMap` (multi-backend dispatch over an enum incl. FlatBTree) and `FlatBTree` (no hash) don't get `raw_entry`; the niche pattern that wants it (interning, hash-precomputed lookups) generally pins to a single hash backend anyway. |
| OptiSortedMap / OptiSortedSet retired (task 14, phase 2) | Closes the trait-family refactor's task 14. Deleted `src/opti_sorted.rs` (1587 lines) and the `pub use OptiSortedMap` / `pub use OptiSortedSet` re-exports from `lib.rs`. Sorted code now goes through `OptiMap::flat_btree()` / `OptiSet::flat_btree()` (or `Hint::Sorted`), which dispatch into the same `Inner::FlatBTree(FlatBTree)` enum arm task 14 phase 1 added. Constructor parity gaps closed on the wrapper side: added `OptiMap::from_sorted_iter`, `OptiSet::sorted_with_capacity`, `OptiSet::from_sorted_iter`. **Doc + test cascade**: crate-level lib.rs example rewritten to use `OptiMap::flat_btree()` / `OptiSet::from_sorted_iter`; three traits.rs docstrings stop mentioning the deleted types; AGENTS.md sorted-wrapper bullet rewritten; `tests/map_trait.rs` swaps the `OptiSortedMap` exercise for an inlined `OptiMap::flat_btree()` exercise (`Map::new()` would otherwise route through the auto-policy and pick a hash backend); `docs/src/testing.md` count drops 33 → 0 for OptiSortedMap. **Bench addition**: `dispatch.rs` gains a `FlatBTree_raw` / `FlatBTree_opti` row alongside the existing five hash pairs, so the sorted dispatch overhead is tracked alongside everything else. Spot-check: hot ops (lookup_hit / lookup_miss / insert / remove) within ≤5%, iter +25% (matches the per-`next()` overhead the hash rows already show). 513 lib tests pass (was 541 — lost 30 OptiSorted-only inline tests, gained 2 `from_sorted_iter` tests; the sorted-API tests on OptiMap/OptiSet from phase 1 already cover the rest). |
| OptiMap absorbs FlatBTree backend (task 14, phase 1) | First half of task 14 of the trait-family refactor. Added `Inner::FlatBTree` variant alongside the 5 existing hash variants — `MapType::FlatBTree`, `Hint::Sorted`, `OptiMap::flat_btree()` / `sorted_with_capacity()` constructors, plus `OptiSet::flat_btree()`. Auto policy still picks hash backends; `Hint::Sorted` opts in to FlatBTree. Updated dispatch macros (`dispatch!`, `dispatch_mut!`, `entry_match!`) and every explicit match site to handle the 6th arm. Iter/IterMut/IntoIter/Entry/OccupiedEntry/VacantEntry enums grew a FlatBTree variant. **Bound widening**: OptiMap's K tightened from `Hash + Eq` to `Hash + Eq + Ord + Clone` because FlatBTree's dispatch arm carries those bounds. Per-method Q bounds widened to `Hash + Eq + Ord + ?Sized`. **Trait impl removals (intentional)**: dropped `crate::HashedMap for OptiMap` and `crate::Set for OptiSet` — those traits' Q bounds (`Hash + Eq` only) can't accommodate the FlatBTree dispatch path. Generic code using OptiMap should use the new `Map` facade trait (task 10). Same for OptiSet — use inherent methods, or a backend-pinned set type when a `Set`-bound generic is needed. **Bench cascade**: `bench_helpers::OptiMapBenchBackend` switched from `HashedMap` to `Map`; `OptiSetBench` deleted (sets.rs no longer benches OptiSet — dispatch.rs already covers OptiMap dispatch overhead). Bench helpers (sweep.rs, distributions.rs, load_factor.rs) flipped from `M: HashedMap<u64, u64>` to `M: Map<u64, u64>`. New `flat_btree_backend` test in `optimap.rs` exercises the variant via `Hint::Sorted`, pinned constructor, and Entry API. **Phase 2 deferred** — see Open: `OptiSortedMap` retirement requires porting the sorted-only API (`first_key_value`, `pop_first`, `range`, …) to `OptiMap` first. Phase 1 lands the FlatBTree backend; sorted-only methods stay on `OptiSortedMap`/`FlatBTree` for now. |
| Universal `Map` facade trait | Task 10 of the trait-family refactor. New `pub trait Map<K: Hash + Eq + Ord, V>` mirrors the CRUD/iteration surface common to `HashedMap` and `SortedMap` (constructors, `insert`/`get*`/`remove*`/`contains_key`/`try_insert`, size/capacity, `iter`/`iter_mut`/`keys`/`values`/`values_mut`/`retain`/`drain`/`into_keys`/`into_values`). Sorted-only ops stay on `SortedMap`. The trait is intentionally not dyn-safe (generic `<Q>` methods + RPITIT block object safety) — for runtime polymorphism, callers should use `OptiMap`. The `Q` bound is the union `Hash + Eq + Ord + ?Sized`, which satisfies both flavors' per-method bounds. Implementation: extended the existing `impl_map_trait!` macro to emit `Map` alongside `HashedMap` (so all 18+ macro callsites — UFM, Splitsies, IPO, IPO64, Gaps, 12 SoA variants, 3 matrix variants — get `Map` for free). Manual `Map` impls added for `hashbrown::HashMap`, `std::HashMap`, `std::BTreeMap`, `FlatBTree`, `OptiMap`, `OptiSortedMap`. Dual-impl types (`FlatBTree`, `OptiSortedMap`) route `Map` through their cheap inherent path (Ord-based, O(log n)) — the `HashedMap` impls remain only for `GenericSet` compatibility. New `tests/map_trait.rs` exercises the facade across 11 backends. Doc comments updated across `traits.rs` module header, `HashedMap`/`SortedMap` trait docs, `FlatBTree::HashedMap` impl. |
| Sweep migration: `sweep_btree.rs` → `M: SortedMap<u64, u64>` | Task 12 of the trait-family refactor. Deleted the private `BTreeBench` shim trait + its two impls (`FlatBTree<u64,u64>`, `BTreeMap<u64,u64>`) and switched all four `sweep_*` generic bounds to the now-full `SortedMap`. Header doc updated to explain the dispatch choice (Ord vs Hash) without referencing the deleted shim. Build clean across `--benches --tests`; smoke run of `cargo bench --bench sweep_btree -- --max-n 1000 --trials 1` produces the expected CSV stream for both designs. ~50 lines deleted, no behavior change. Validates that task 9's `SortedMap` surface is actually load-bearing for generic code. |
| Trait extension: `SortedMap` full CRUD | Task 9 of the trait-family refactor. Extended `SortedMap<K: Ord, V>` (added the `K: Ord` trait bound, was on impls only) with the full CRUD/iteration/capacity surface that mirrors `HashedMap`: constructors (`new`/`with_capacity`), core ops (`insert`/`get`/`get_mut`/`remove`/`contains_key`/`get_key_value`/`remove_entry`/`try_insert`), size/capacity (`len`/`is_empty`/`capacity`/`clear`/`reserve`/`shrink_to_fit`), iteration (`iter`/`iter_mut`/`keys`/`values`/`values_mut`/`retain`/`drain`/`into_keys`/`into_values`). Sorted-only ops (`first/last_key_value`, `pop_first/last`, `iter_sorted`, `range`, `split_off`, `append`) unchanged. Implemented on `std::BTreeMap`, `FlatBTree`, and `OptiSortedMap`. `OccupiedError<K, V>` is shared with `HashedMap` (no `Hash` bound on the type). `SortedSet`'s blanket `T: Hash + Eq` bound widened to `T: Hash + Eq + Ord` to satisfy the new `SortedMap` constraint. New `sorted_map_trait_crud` test exercises the full surface generically across `FlatBTree` and `BTreeMap`. Unblocks task 12 (sweep_btree migration) and task 10 (Map facade). |
| Trait split: `Map` → `HashedMap` rename | First step of the trait-family refactor. Bulk-renamed the hash-dispatched `Map` trait to `HashedMap` (definition, all `impl` sites, all `M: Map<...>` bounds, public `pub use`). Also fixed a handful of spots tooling missed (macro bodies expanding `$crate::traits::Map`, `crate::Map` in `flat_btree/map.rs`, broken multi-line generic params in `generic_set.rs`'s bitwise op impls and `benches/sweep.rs` lookup_hit/remove/iterate signatures, `tests/proptest_hashmap.rs` import). All 500 lib tests pass. Doc/comment sweep across `src/`, `benches/`, `AGENTS.md`. Frees the name `Map` for the new universal facade trait (next item in Open). |
| `FlatBTree` insert: bulk `copy_nonoverlapping` in `leaf_split_and_insert` | The split path was issuing one 8-byte `copy_nonoverlapping(_, _, 1)` per element per array (keys + values) inside three element-by-element loops. Replaced with bulk `copy_nonoverlapping(_, _, n)` calls — one per array per range. LLVM emits a single SIMD memcpy per range instead of a tight 8-byte-mov loop. Splits move 7-8 elements at LEAF_CAP=15, dominating insert cost at small N where amortization is poor. **Insert wins**: 1K **−10%** (13.0 → 11.7 µs, now 45% faster than BTreeMap); 10K **−4.5%** (380 → 363 µs); 100K ~tied (5.13 → 5.08 ms). The same trick was tried on `leaf_insert_at`'s overlapping-range shift via `ptr::copy` (memmove) and regressed +2% — LLVM was already emitting good code for the small overlapping case; the explicit memmove call had more overhead than the inline loop. Kept the original element-loop there. |
| `FlatBTree` `PathBuf::new()`: MaybeUninit slots, no 256B stack zero-init | `PathBuf::new()` was zeroing all 16 `(NodeIdx, usize)` slots on every entry / insert / surgical-split call site — 256 B of zero-init that no caller observes. Switched the items array to `MaybeUninit`; `new()` is now a single 4-byte `len = 0` write. Marginal effect — ~1% improvement on lookup_hit/1K in 5-run median (7.94 vs 8.00 µs); noise-level on insert. |
| `FlatBTree::retain` / `drain` correctness fix (proptest-pinned) | Pre-existing bug: `retain` removed elements in-place but left empty leaves chained, with internal-node references still pointing to them. Subsequent `pop_first` / `first_key_value` / `pop_last` / `last_key_value` looked only at `first_leaf` / `last_leaf`'s slot 0 and returned `None` even when later leaves still held data; a follow-up `entry().or_insert()` would land in a non-first leaf, so `iter()` saw the new entry but `pop_first` did not. Two fixes: (1) `retain` and `drain`'s `Drop` now call `tree.clear()` when `len == 0` (matches std::BTreeMap drain contract); (2) `first_key_value`, `last_key_value`, `pop_first`, `pop_last` walk past empty leaves via new `first_nonempty_leaf` / `last_nonempty_leaf` helpers. Two proptest seeds (added to `tests/proptest_btree.proptest-regressions`) now pass; no regressions. The deeper structural cleanup of empty-but-referenced internal-node children after partial retain is deferred — workloads hitting it are exotic, and `shrink_to_fit` already provides a clean rebuild on demand. |
| `FlatBTree` insert: stack `PathBuf` replaces per-insert `Vec` allocation | Every `insert(k, v)` previously allocated a `Vec<(NodeIdx, usize)>` to record the descent path for split propagation, even when no split fired (the common case at <100% load). Replaced with a fixed-size stack-allocated `PathBuf` ([(NodeIdx, usize); 16] + len) that lives entirely on the stack — zero heap allocations on insert. Refactored `search_for_insert`, `path_to_node`, `propagate_split`, `entry_search`, and `insert_at_vacant` to take `&mut PathBuf`. `EntrySearch::Vacant` shrinks from `(NodeIdx, usize, Vec)` to `(NodeIdx, usize)` (caller owns the buffer). `VacantEntry` now embeds `PathBuf` directly (264 B, dwarfed by amortized savings). MAX*PATH_HEIGHT=16 covers any practical (K, V) pair where K+V ≤ 64 B up to `u32::MAX` entries. **Insert wins at u64/u64**: 1K **41% faster** (22.3 → 13.0 µs, now **39% faster than BTreeMap**); 10K **24% faster** (501 → 380 µs, **30% faster than BTreeMap**); 100K **19% faster** (6.51 → 5.29 ms, **28% faster than BTreeMap**). Sorted-insert sees minor wins (-1 to -4%) from the same change in the `path_to_node` fast paths. No regressions in lookup_hit, lookup_miss, remove, iteration, or range. The two surgical-split call sites (`split_off_surgical*\*`) were also migrated and use `PathBuf::as_slice().iter().rev()` to walk the spine bottom-up. |
| `FlatBTree::split_off` cutoff retuned 0.6 → 0.70 | The cost asymmetry between `surgical_left` and `surgical_right` (2-3× constant-factor on random-insert builds — `surgical_left` does per-spine-level array compaction shifts, an extra `mem::swap`, and "temp chain prepend" passes that `surgical_right` skips) means we should prefer `surgical_right` even when it copies somewhat more entries. Combined with the existing +0.10 estimator bias, the optimal biased-r cutoff sits at ~0.75; 0.70 leaves margin for noise. **At p045 / 1M random-build the dispatcher now picks `surgical_right` (5.7ms) instead of `surgical_left` (12.1ms) — 2.1× speedup**. p030 / 1M still routes correctly to `surgical_left` (estimator says ≈ 0.80). p050 and asymmetric pivots unchanged. New `DEFAULT_RIGHT_FRAC_LEFT_CUTOFF` const + `split_off_with_cutoff(at, cutoff)` benchmark hook exposed `#[doc(hidden)]`. Sequential-insert builds (the criterion bench) show the change is benign — at p050 the variants tie regardless of routing. |
| `FlatBTree::append` tree-surgery graft (disjoint adjacent) | Added `append_graft` (alongside `append_drain`, `append_concat`, `append_extend`) and routed the public `append` dispatcher through a O(1) disjointness check on `self.last_key` vs `other.first_key`. When ranges are disjoint adjacent (the common "split then re-merge" case), the graft path byte-copies other's nodes into self.arena, splices the leaf chain at self.last_leaf, and bridges the two roots — equal heights add a single new root, otherwise descend self's right spine to attach `other.root` as the new last child of an internal node at level `other.height + 1` (cap-cascade splits handled via the existing `propagate_split`). When `self.height < other.height`, falls back internally to drain. Bench wins on disjoint random keys (each in [0, 2^33) and [2^33, 2^34) so disjointness is guaranteed): **100K symmetric: 3.50ms vs drain 6.89ms (2.0×), vs std 8.16ms (2.3×)**; **1M symmetric: 79ms vs drain 142ms (1.8×), vs std 139ms (1.8×)**; **1M asymmetric (other=100): dispatch 17.5ms vs drain 69ms (3.9×), vs std 33ms (1.9×)**. The `append_extend` variant (drain other only, then per-key tail-insert) is competitive at small `m` but loses to graft at symmetric large-N. `append_concat` (chain drained sequences, skip merge step) saves ~10-30% over drain by avoiding the order-comparison merge but still rebuilds self's leaves. 13 new tests + cross-validation across all four variants. Bench helper bug fixed: prior `make_random_keys(...).wrapping_add(1<<33)` did NOT bound the key range — random u64 input wraps freely, so the "disjoint adjacent" benches were actually overlapping. Now bounded to half-u64 ranges. |
| `FlatBTree::split_off` bidirectional surgery (copy smaller side) | Added `split_off_surgical_left` mirror of `split_off_surgical_right`. The kept side stays in `self.arena` (mutated in-place); the smaller side is deep-copied to a fresh arena, then `mem::swap` flips them so `self` retains `< at` and the returned tree holds `>= at`. The dispatcher now picks direction by which side the estimator says is smaller (cutoff 0.6 to absorb the +0.10 estimator bias) and **drain is no longer routed to** — with both directions available, the side-of-min surgical always beats drain. Bench wins vs the prior drain-fallback dispatcher: **1K-p001 4.9×** (3.1µs → 622ns), **100K-p001 7.2×** (315µs → 44µs), **100K-p010 5.5×** (319µs → 58µs), **1M-p001/p010 2.3-2.4×** (13ms → 5.6ms). Mid/high pivots unchanged (already routed to surgical). 13 new copy-left tests + 3-way cross-validation against drain & surgical_right pass; copy-left small-N suite passes miri. `split_off_drain` retained as `#[doc(hidden)] pub` for benchmark comparison. |
| `FlatBTree::split_off` tree-surgery + spine-aware dispatch | Added `split_off_surgical_right` (O(log n + right_subtree_nodes)) alongside the v1 drain+bulk_load path. Public `split_off` dispatches based on a cheap O(log n) right-fraction estimate from the spine. **Wins**: at 100K, 1.8-2.2× faster across p050-p099 (266µs vs 485µs at half-split); at 1M-p090, 7.5ms vs drain's 15.6ms (2.1×, beats std). **Limit**: dispatch fell back to drain at very-low pivots on huge trees (1M-p001) where deep-copying ~99% of the tree was slower than O(n) drain — closed by the bidirectional follow-up above. All 12 surgical-path tests pass under miri (zero UB). |
| OptiMap policy: data-driven backend bands | Switch to Splitsies above the tombstone-DRAM cliff (~1M entries). IPO/IPO64 suffer 5-13× lookup_miss regression at ≥1M due to tombstone accumulation. New thresholds: `< 1024` Splitsies, `1024..1M` IPO, `≥1M` Splitsies. ReadHeavy / WriteHeavy hints fall back to Splitsies above the cliff. Boundary tests added. |
| `OptiSet` / `OptiSortedSet` operator parity | Added `BitOr`/`BitAnd`/`BitXor`/`Sub` operators on `&Set` (matching std::HashSet / std::BTreeSet). |
| `GenericSet::intersection` swap fix | Prior impl iterated `self` in _both_ branches — when `self` was larger we still iterated the larger set. Fixed to iterate the smaller. |
| `FlatBTree::range_mut()` | Mutable variant of `range()`. New `RawBTree::resolve_range_bounds` shared between `range` and `range_mut`. Iterator stores tree as `*mut` for non-aliasing 'a-tied yields. Closes the `range_mut()` roadmap item. |
| `FlatBTree::from_sorted_iter()` | Bulk-load for already-sorted input. Skips the sort+dedup pass `FromIterator` does. |
| `bulk_load` separator-key bug fix | For trees with height ≥ 2, the separator key promoted into an internal parent at position j was read from the right child's `internal_key_ptr(0)` (the child's _own_ first internal separator), not the leftmost leaf-key in the right subtree. Effect: `get` returned `None` for some keys on any `FromIterator` input ≳ 300 entries (u64/u64). The 100-entry `from_iterator` test produced only a single-level tree and couldn't catch it. Fix tracks parallel `min_keys: Vec<K>` across build levels. New 100K-entry `FromIterator` + `from_sorted_iter` multi-level tests pin down the regression. |
| `FlatBTree::shrink_to_fit` (was no-op) | Drains the tree in sorted order into a `Vec`, bulk-loads a fresh tree, swaps. Releases unused arena slots _and_ compacts leaves from ~50% utilization (split-on-insert legacy) up to `LEAF_CAP`. |
| Roadmap accuracy: rebalance entry was stale | "Remove rebalancing (steal/merge) — Currently lazy" was incorrect. `RawBTree::remove` already calls `rebalance_leaf` on underflow (`raw.rs:1217`), which steals from right/left siblings or merges; the cascade up through `rebalance_internal` / `merge_internals` keeps internal nodes within `INTERNAL_CAP/2..INTERNAL_CAP`. Entry moved out of "Open" — only arena compaction _across_ heavy churn remains, and `shrink_to_fit` already covers that on demand. |
| `Hash` impl + `IntoIterator for &mut FlatBTree` | std::BTreeMap parity; matches std hash semantics (len + sorted (k,v) pairs). Enables `for (k, v) in &mut tree`. |
| `FlatBTree::split_off(at)` + `append(&mut other)` | std::BTreeMap parity. v1 is drain → bulk_load (O(n)). At 100K, beats std `split_off` (800µs vs 1.38ms); at 1M loses to std's structural split (38ms vs 17ms). `append` ties std at 100K and 1M (both ~5% faster). Tree-surgery split_off filed as a follow-up. |
| `SortedMap` / `SortedSet` trait `split_off` + `append` | Lifted into trait so generic code can call them; default impls delegate to std on `BTreeMap`/`BTreeSet`; `OptiSortedMap`, `OptiSortedSet`, `GenericSet` mirror inherent + trait impls. |
| Hybrid binary/linear node search | `RawBTree::search` and `lower_bound` now switch on tree height: linear scan for `height < 3` (≤ ~1K entries, branch-prediction friendly), binary search for taller trees (cache-miss dominated). At 10K/100K: lookup_hit −14 to −22%, lookup_miss −15 to −24%. At 1K: small ~5–7% regression from the dispatch branch. Net win at the scale FlatBTree was designed for. |

### API Completeness (April 2025)

| Item | Scope |
| --- | --- |
| `try_insert()` | All 6 designs, OptiMap, OptiSortedMap, `Map` trait (default impl). Returns `Result<(), OccupiedError<K, V>>`. |
| `into_keys()` / `into_values()` | All 6 designs, OptiMap, OptiSortedMap, FlatBTree, `Map` trait |
| `get_key_value()` / `remove_entry()` | All maps, `Map` trait |
| `iter_mut()` / `keys()` / `values()` / `values_mut()` | All maps, `Map` trait (defaults for `keys`/`values`/`values_mut`) |
| `reserve()` / `shrink_to_fit()` | All hash maps + FlatBTree, `Map` trait |
| `drain()` iterator | All hash maps + FlatBTree, `Map` trait |
| `retain(&mut self, f)` | All hash maps + FlatBTree, `Map` trait |
| Entry: `and_modify()` / `or_insert_with_key()` / `into_key()` | All 6 map types |
| `pop_first()` / `pop_last()` | FlatBTree, `SortedMap` trait |
| `SortedMap` for `std::BTreeMap` | `pop_first` / `pop_last` added |
| Enum iterators for OptiMap | Replaced `Box<dyn Iterator>` — zero-cost dispatch for `Iter`, `IterMut`, `IntoIter` |
| OptiMap/OptiSet dispatch inlining | `#[inline(always)]` on hot inherent methods (get/insert/remove/contains_key/len/…) and `#[inline]` on `Map`/`Set` trait impls. Disassembly showed `<wrapper as Map>::get` was a 1.1 KB function called once per loop iteration: the 5-arm enum dispatch + inlined backend probe was too large for LLVM's heuristic to inline through a wrapping function-call boundary, so any layer above OptiMap (a user struct, the bench's `OptiMapBench`) forced a real `call` per lookup. Closes the gap vs raw IPO at 107 K entries: lookup_hit +70% → −1%, lookup_miss +116% → −6%, remove +19% → ~0%. Cost: +3 KB (+0.04%) in the throughput bench binary; `liboptimap.rlib` unchanged (inline is downstream-only metadata). Same caveat as hashbrown — callers wrapping OptiMap in their own struct should mark their accessors `#[inline]` too. |
| OptiSet / OptiSortedMap / OptiSortedSet | Smart wrappers with dynamic backend selection and sorted ops |
| Set benchmarks | Insert, contains, remove, iter, churn across all 8 set types |
| OptiMap Entry API | Enum `Entry`/`OccupiedEntry`/`VacantEntry` wrapping all 5 backends with `entry_match!` macro dispatch. Also added `OccupiedEntry::key()` to all backends. |
| FlatBTree VacantEntry direct return | `insert_at_vacant()` returns `(leaf_idx, slot_idx)` directly — no re-search needed. Entry counting workload now within ~2% of BTreeMap. |
| Miri testing (all designs) | Scalar SIMD fallbacks gated on `cfg(miri)`. 291 unit + 12 stress + 66 set_trait tests pass under Miri. Fixed 1 UB: group test helpers deallocating with wrong alignment. Zero UB in production code (841 unsafe blocks across 19 files). |
| Sweep benchmark harness | Ankerl-style N-sweep (100–10M, 362 points, median-of-5 trials) with CSV output + gnuplot visualization. Captures rehash sawtooth, cache boundary transitions, and load factor cycling. `./scripts/sweep-bench.sh` |
| Static empty sentinel | All 5 raw tables use a static SIMD-loadable sentinel instead of null metadata pointer, removing a branch from the find hot path. Measured ~0% impact (branch was already predicted). |
| find_bucket (direct pointer return) | All 5 raw tables expose `find_bucket()` returning `*mut (K,V)` directly, eliminating double `bucket_ptr` computation in `get/get_mut/get_key_value`. Measured ~0% impact (LLVM CSE already optimizing). |
| Large-value insert regression | Investigated and found non-reproducible — Splitsies beats hashbrown at all value sizes (0.84-0.93x). Original numbers were from a different machine. |
| Hash tag optimization (`hash_tag`) | Inline asm `cmp 0xFF; adc 0` (2 instructions, 255 values) replaces 3-instruction pure Rust. Feature-gated: `reduced-hash-asm` (default), `reduced-hash-128`, or pure Rust fallback. UFM sees -26% hit / -41% miss due to codegen scheduling effect. |
| Code deduplication (`GenericMap` + `RawTableApi`) | Unified 5 identical map.rs files into `GenericMap<K,V,S,R>` and 3 overflow-bit raw tables into generic `RawTable<K,V,L: GroupLayout>`. -4,500 lines (-72%). Zero performance cost (monomorphized). See [Architecture](architecture.md). |
| Design space matrix | Parameterized tag extraction (`TagStrategy`, `TombstoneTag`), overflow storage (`OverflowStrategy`), and group indexing (`AND_INDEX`). 16 design variants benchmarked. See [Architecture](architecture.md). |
| Mid-pointer memory layout | Both RawTable impls use hashbrown's mid-pointer trick: single `ctrl` pointer between buckets (backward) and metadata (forward). Eliminates a struct field and address computation. `Byte7_128_Tomb` (then named `Hi128_Tomb`) beats hashbrown: lookup hit 4.07 vs 4.25 ns, insert 503 vs 603 µs, remove 763 vs 1079 µs. |
| AND-based group indexing | `h & mask` (1 instruction) vs `h >> shift` (2 instructions). Applied to IPO tombstone and 1-bit overflow designs. Requires tags from top hash bits (57+) to avoid correlation. |
| Splitsies-1bit (BitSeparate) | Implemented as `OverflowStrategy` + `Layout16` composition. 1 bit per group instead of 1 byte. See Splitsies-1bit section below for design rationale. |
| Load factor as type parameter | `LOAD_FACTOR_NUM`/`LOAD_FACTOR_DEN` constants on `GroupLayout` (default 7/8). Overflow-bit designs derive growth thresholds from the layout. Custom layouts can override to tune memory/speed trade-off. |
| Mid-pointer for 15-slot designs | Already implemented — UFM and Gaps share `overflow_table::RawTable<K,V,L>` which uses mid-pointer layout. Embedded overflow at byte 15 means exactly 2 memory regions, same as tombstone designs. |
| Borrow indirection in insert/entry | Investigated: already eliminated. Insert hot path uses `bucket.0 == key` directly. Cold fallback closures produce identical codegen via `#[inline(always)]` monomorphization. Added `find_by_hash_eq` wrapper for clarity, no perf impact. |
| Key-value separation (SoA layout) | `SoaRawTable<K,V,L>` + `SoaGenericMap` with separate key/value arrays. 7 matrix variants. Mid-pointer for keys, values after metadata+overflow. At 10K entries: competitive with Splitsies (32µs vs 31µs hit, 142µs vs 133µs insert for 256B values). Key-only probing may show more benefit at larger table sizes. |
| 32-slot (AVX2) and 64-slot (AVX-512) overflow-bit groups | `Group32<u32>` (1× 256-bit cmpeq+movemask) and `Group64<u64>` (1× 512-bit cmpeq*mask) added with compile-time `cfg(target_feature)` tier selection (AVX-512 → AVX2 → SSE2 → scalar Miri). New named layouts: `Splitsies32/64`, `Splitsies{32,64}_1bit`, `Byte1_1bit{32,64}` (formerly `Hi8_1bit{32,64}`), `Byte7*{128,255}_{1bit,8bit}And{32,64}`(formerly`Top{128,255}_\*And{32,64}`). Required `META_STRIDE`/`META_ALIGN`parameterization on`GroupLayout`and`meta_stride`parameter on`OverflowStrategy::overflow_ptr`. Initial benches at 9.4K entries / 70% load: 32-slot variants match 16-slot on hit/insert and slightly improve miss (`Byte7_128_1bitAnd32`: 698 Mel/s miss vs 629 baseline, +11%); 64-slot underperforms 16-slot on hit/remove. No clear win at this size — wider groups may shine at higher load factors or for high-collision workloads, where home-group hit rate dominates. UFM/Gaps stay at 15-slot (embedded-overflow byte-15 trick is intrinsic to 16-byte metadata). |
| IPO tag/group-index collision fix + `ByteN_VVV` rename | IPO's default tombstone tag was `LowByte254` (bits 16-23). Once `num_groups > 2¹⁶`, the AND mask reaches into bits 16+, correlating tag bits with the group index and degrading SIMD discrimination — by 2²⁰ groups only ~16 distinct tags remain per group. Fix: switch IPO default to `Byte7_254` (bits 56-63, always decorrelated from AND mask). IPO64 keeps the bits-16-23 strategy under the new name `Byte2_254` (its shift indexing makes the middle of the hash safe). Strategy structs renamed to honest `ByteN_VVV` form; `HighByte128` and `TopByte128` consolidated into `Byte7_128`. |

## Open — Trait Family

`HashedMap` is the hash-dispatched trait. `SortedMap` uses key ordering and adds operations such as range queries. The `Map` facade has shipped: use it for generic code that needs common map operations across both families but does not need sorted operations. Its key bound is `Hash + Eq + Ord`.

Most types implement only one of `HashedMap` and `SortedMap`. `FlatBTree` implements both: its `HashedMap` impl exists for `GenericSet` compatibility. Lookups through that impl scan leaves in O(n) because the borrowed key need not implement `Ord`. Use `SortedMap` for ordered operations or `Map` for common operations; both use `FlatBTree`'s native ordered lookup.

| # | Item | Difficulty | Notes |
| --- | --- | --- | --- |
| 11 | Future: `HashedBTree<K, V>` — tree sorted by `hash(K)` instead of `K`. Implements `HashedMap`, _not_ `SortedMap`. | Future | Design sketch: [designs/hashed_btree.md](designs/hashed_btree.md). |

### Recently Completed (May 2026 — Ava)

| # | Item | Notes |
| --- | --- | --- |
| 14b-r | Retire `OptiSortedMap` / `OptiSortedSet` | Phase 2 of task 14 closed. Deleted `src/opti_sorted.rs` (1587 lines) plus the `pub use` re-exports. Sorted code now goes through `OptiMap::flat_btree()` / `OptiSet::flat_btree()` (or `Hint::Sorted`), which dispatch into the same `Inner::FlatBTree(FlatBTree)` enum arm. Added the missing constructors on the wrapper side: `OptiMap::from_sorted_iter`, `OptiSet::sorted_with_capacity`, `OptiSet::from_sorted_iter`. Updated `tests/map_trait.rs` to exercise the `Map` facade through `OptiMap::flat_btree()` instead of `OptiSortedMap`. Added a `FlatBTree_raw` / `FlatBTree_opti` row to `dispatch.rs` to keep dispatch overhead tracked on the sorted path: hot ops (lookup_hit, lookup_miss, insert, remove) within ≤5% — same target the hash backends meet — and iter at +25% which matches the per-`next()` enum match overhead the hash rows already show. No semantic change for callers. |
| 14b-q | Port sorted query API to OptiMap/OptiSet | `first_key_value`/`last_key_value`/`pop_first`/`pop_last`/`iter_sorted`/`range`/`range_mut` on OptiMap; `first`/`last`/`pop_first`/`pop_last`/`iter_sorted`/`range` on OptiSet. Panic on non-FlatBTree. 16 tests. |
| 14b-m | Port `split_off`/`append` to OptiMap/OptiSet | Returns/takes OptiMap/OptiSet wrappers. Panic on non-FlatBTree. 17 tests. |
| — | Pure Rust tag strategies | `Byte0_255Pure`, `Byte1_255Pure`, `Byte7_255Pure`, `Byte7_255ChPure` TagStrategy variants + 8 GroupLayout aliases + 8 matrix types. Per-backend hash reduction control independent of crate features. |

## Open — Hash Maps

### API Completeness

(none — `raw_entry()` shipped May 2026; see Recently Completed)

### Testing / Quality

(none — allocator stress testing shipped May 2026; see Recently Completed)

### Performance Investigations

#### Hashbrown wins at small N — residual cold allocate+fill gap

**Difficulty**: Medium \
**Status**: One cause found and fixed (rehash specialization — see Recently Completed). A second, larger gap remains and its cause is **not yet identified**. Two hypotheses tested and rejected.

**What's established (criterion, fixed-N, not the noisy sweep small-batch):**

- `construction/grow_from_empty/10000` (cold alloc + grow through all resizes): post-fix Tomb 161 µs vs hashbrown 118 µs — **36% slower** (was 52% pre-fix).
- `construction/with_capacity/10000` (cold alloc, pre-sized so **zero resizes**, then fill): Tomb 49 µs vs hashbrown 40 µs — **~22% slower**.
- `throughput/insert/.../medium` (warm table, `clear()` + refill, no alloc, no resize): Tomb 90.8 µs vs hashbrown 91.7 µs — Tomb **faster**.

So the gap is specific to **cold allocate-then-fill**. It is _not_ the steady-state insert hot path (warm refill ties/wins), _not_ resize cadence (Tomb does fewer, not more, resizes than hashbrown to reach 10K — they share every boundary from N≈14 up), and _not_ initial-table size (that only diverges for N<14; irrelevant at 10K). The ~22% zero-resize gap is the core mystery: same final load (61%), same bucket count (16384), same tag width.

**Rejected hypotheses (do not re-try without new evidence):**

1. _Smaller initial-table strategy_ — hashbrown's 4/8/16-bucket micro-tables only matter for N<14; benches at N≥1K are past that. Cannot explain a 10K gap.
2. _Double-probe in the plain insert path_ — `insert_or_replace`'s overflow fallback did `find_by_hash` then `insert_no_check` (two probes) where the entry path uses the fused `find_or_locate`. Rewriting the fallback to use `find_or_locate` + `insert_at` **regressed** `with_capacity/10000` by ~12% (49→55 µs). `find_or_locate` re-probes the home group (already done in the fast path) and crosses an `#[inline(never)]` boundary to `find_or_locate_overflow`; net worse than the redundant simple probe. Reverted.

**Next steps (need a profiler, not more code-reading):**

1. `perf stat` / `perf record` on a single-design micro-bench that does only `with_capacity(10000)` + fill, Tomb vs hashbrown. Compare cycles, branch-misses, LLC-misses, page-faults. The zero-resize variant isolates the question cleanly.
2. Split allocate cost from fill cost: time `with_capacity(10000)` alone (drop without filling) vs fill-only on a warm allocation. Determines whether the gap is in `allocate` (layout math, the memset of metadata, first-touch faulting pattern) or in the per-insert codegen at rising load.
3. Only after a profiled hotspot is identified: disassembly diff of the identified region vs hashbrown's equivalent.

Methodology note: the original sweep `keys[prev_n..n]` small-batch numbers are noise-heavy and resize-spike-dominated; ignore them for this — use the `construction` criterion benches above, which are stable and isolate alloc/resize/fill.

#### Hashbrown wins at large N on lookup_hit — diagnosis complete, implementation pending

**Difficulty**: Medium \
**Status (2026-05-22):** Diagnosis complete. Root cause identified mechanistically: Tomb's probe loop emits 11 instructions per probe step vs hashbrown's 3, consuming 3 load-port slots per probe vs 1, with duplicate `gi → gi * 16` computation across two registers. IPC at the resize transient is 0.88 vs hashbrown's 1.23. Full write-up: **[Tomb lookup_hit IPC Gap](optimization/tomb-lookup-ipc-gap.md)** — includes the disassembly comparison, hardware-counter evidence, five rejected hypotheses with reasons, the fix design (byte-offset probe refactor), and a reproduction harness.

The summary below is preserved as a historical record of the experiment loop. New work should reference the dedicated investigation document.

**The headline that triggered this investigation** — "hashbrown is ~40% faster than `Tomb` on lookup_hit at N=5M, with CV 10% vs Tomb's 55%" — was a single-sample artifact. Three back-to-back foldhash sweeps on the same machine show hashbrown's CV at **10%, 33%, 34%** and Tomb's mean at **10.5, 9.0, 9.5 ns** — both quantities are noisy enough at single-sample granularity that any conclusion needs multi-run averaging. CV across N is dominated by where the sawtooth peaks happen to land within sweep sample points, and the resize-spike-adjacent points are themselves resize-affected (the bench measures `keys[prev_n..n]` and an adjacent resize lands inside or outside the timed batch depending on cadence). **For consistency claims, multi-run aggregation is required.**

Tomb's CV alone is stable at **54%** across three runs — that part of the original finding holds. The hashbrown-vs-OptiMap CV gap exists but is narrower than the first table suggested and varies sample-to-sample.

**Experiment 1 — Hasher swap to ahash (rejected as a fix):**

Behind a `hasher-ahash` cargo feature (`Cargo.toml`, swaps `DefaultHashBuilder` in `src/generic_map.rs`, `src/set.rs`, `src/flat_btree/map.rs`). Sweep run sweep-ahash-2026-05-21-165553 vs sweep-foldhash-rebase-2026-05-21-172816 (back-to-back, same machine):

- **Tomb mean +5.6%, CV −0.2pp** (no consistency improvement, slight slowdown — within drift)
- **Overflow-bit family hurt badly:** OvSplit +103%, OvInlineGaps +85%, TombWide +80%, Tomb64 +72%, OvInline +21%. Hash function is in the per-lookup hot path; ahash's per-hash cost exceeds foldhash's by enough to dominate at large N. Most striking on the overflow-bit designs because their probe walks more groups under tombstone pressure.
- **OptiMap (Auto) +179% — the wrapper is paying ahash cost without any consistency benefit.**

**Conclusion:** hash distribution is not the source of OptiMap's sawtooth-amplitude / consistency gap. Tomb's CV is unchanged with a different hasher. Suspect #1 rejected.

**Experiment 2 — Drop probe-loop prefetch (rejected as a fix):**

Behind a `no-probe-prefetch` cargo feature (`Cargo.toml`). Gates the body of every `Group::prefetch_read` impl (`src/raw/group.rs`, `group32.rs`, `group64.rs`, `generic_group.rs`, `in_place_overflow/raw/group.rs`, `ipo64/raw/group.rs`) — wrappers become no-ops; all ~20 probe-loop call sites in `find_by_hash`, `find_bucket`, `find_or_locate`, `remove_by_hash` (across `src/raw/mod.rs`, `src/raw/overflow_table.rs`, `src/in_place_overflow/raw/mod.rs`, `src/ipo64/raw/mod.rs`) compile down to nothing. **Motivation:** the original "missing prefetch" suspicion was inverted — hashbrown 0.15.5 ships zero `_mm_prefetch` calls in `src/raw/`, while OptiMap is already prefetch-aggressive. Hypothesis tested: optimap's per-iteration prefetch is hurting at large N.

Sweep sweep-noprefetch-2026-05-21-175838 vs sweep-foldhash-rebase-2026-05-21-172816 (back-to-back, same machine):

- **Tomb lookup_hit mean +39.7%, CV +46.5pp (54.6% → 101.2%).** Dropping the prefetch nearly *doubles* Tomb's sawtooth amplitude on lookup_hit at N=1M–10M. The prefetch is doing real work.
- OvInline +8.8% mean, +27pp CV — also clearly worse.
- TombWide +13.7% mean, ≈0 CV change.
- Most others within drift, but **none improved.**
- insert / remove / lookup_miss: essentially unchanged across all 12 designs (deltas under 3% mean, CV deltas under 8pp), confirming the prefetch's value is concentrated in the hit path.

**Conclusion:** the probe-loop prefetch is load-bearing for the tomb engine. Hashbrown can ship without it because of other engineering choices (more aggressive `#[inline]`-pruning, `likely(match_empty)` branch hints, mid-pointer layout) that optimap doesn't yet match in the *probe-walk* path. Suspect #2 rejected — direction was wrong-signed.

**Experiment 3 — Branch hints on Tomb's `find_by_hash` (rejected as a fix):**

Behind a `tomb-branch-hints` cargo feature (`Cargo.toml`, with `#![cfg_attr(feature = "tomb-branch-hints", feature(likely_unlikely))]` in `src/lib.rs`). Wraps the `eq(key)` hit branch and the `match_empty.any_set()` terminator in `std::hint::likely(...)` (`src/in_place_overflow/raw/mod.rs:281-304`). Hashbrown wraps both in `likely(...)`; OptiMap didn't.

Multi-run criterion median (3 runs, `bench_load_factor_1m`, pinned 1M capacity, foldhash):

| design | baseline 85% (ns) | +hints 85% (ns) | Δ% raw | Δ% drift-corrected |
|---|---:|---:|---:|---:|
| Tomb | 15.09 | 14.00 | −7.2% | **+2.5%** (noise floor) |
| IPO | 16.41 | 16.30 | −0.7% | +9.0% |
| UFM | 9.43 | 9.02 | −4.3% | +5.4% |
| hashbrown | 13.54 | 12.23 | −9.7% | (drift reference, 0%) |

hashbrown's mean drifted by ≈10% between the two run sets (it's a foreign crate, my feature flag doesn't touch it — pure environmental drift between bench invocations). After subtracting that drift from the OptiMap rows, the branch-hint effect is within noise. Modern branch predictors learn the steady-state hit pattern in microseconds; a static `likely()` hint doesn't add measurable value on top.

**Conclusion:** branch hints aren't the missing piece either. Suspect rejected.

**Side finding — UFM is faster than hashbrown at this load point:**

While instrumenting `load_factor_1m`, three-run-median data at 1M cap shows:

| design | 45% (ns) | 65% (ns) | 85% (ns) | vs hashbrown @85% |
|---|---:|---:|---:|---:|
| UFM (UnorderedFlatMap) | 10.08 | 9.88 | **9.43** | **−30%** |
| Tomb | 15.32 | 14.80 | 15.09 | +11.5% |
| hashbrown | 14.18 | 13.88 | 13.54 | (baseline) |
| IPO (TombWide) | 16.52 | 16.73 | 16.41 | +21.2% |
| OptiMap (Auto, IPO-wrapped) | 18.52 | 18.60 | 18.39 | +35.8% |

The original "hashbrown beats every OptiMap design at large N" framing missed that **UFM consistently wins at this load point by ≈30%.** UFM uses an 8-channel embedded overflow byte (`OverflowStrategy::UfmEmbedded`, `src/raw/group_layout.rs:336-377`); the probe loop terminates when the *specific hash's* overflow channel was never set in the current group, vs Tomb/hashbrown's "any-empty-slot" termination. At 85% load this cuts false-continuation probes by ≈8×. The wrapper's `Policy::auto()` picks Tomb as the single-band default precisely because Tomb wins the *averaged* sweep, but at the high-load lookup-hit point that prompted this investigation, UFM is strictly better. A follow-up worth running: re-evaluate whether `Policy::auto()` should split bands so DRAM-scale (≥1M) lookup-hit-heavy workloads pin to UFM instead of Tomb (would interact with the existing tombstone-DRAM-cliff logic; needs miss/insert data at the same point before recommending).

**Experiment 4 — perf stat at the resize transient (N=920K):**

`examples/perf_isolate.rs` + `examples/spike_repro.rs` isolate the spike that produces the sweep's sawtooth-shaped lookup_hit curve. Direct measurement of 5 back-to-back 50K-lookup passes after pre-seeding to N=920K (just past Tomb's resize):

```
                       Tomb      hashbrown
  Cycles                187.8M    144.7M     Tomb +30%
  Instructions          135.7M    159.0M     Tomb -15%
  IPC                   0.72      1.10       Tomb 35% lower
  L1d misses              5.5M      5.8M     ~equal
  L1i misses              2.2K      3.7K     both negligible
  dTLB misses             514K      501K     ~equal
  iTLB misses             279       349      both negligible
  Branch mispredicts      435K      352K     Tomb +23%

  Per-pass ns/op (Tomb):    25.4 → 20.5 → 19.3 → 16.5 → 15.1
  Per-pass ns/op (hashbrown): 22.9 →  4.3 →  4.1 →  4.0 →  4.4
```

**The actual diagnosis:** at the resize transient, both maps see P1≈24ns (allocator/TLB/scheduler-induced shared cost). Hashbrown recovers in one pass; Tomb takes 25+ passes to fully warm up. The cause is **pipeline efficiency**, not memory:

1. **IPC 0.72 vs 1.10.** Tomb executes *fewer* instructions per lookup but takes *more* cycles to retire them. Load-use stalls and dependency-chain serialization in `find_by_hash` (`src/in_place_overflow/raw/mod.rs:272-305`). Hashbrown's equivalent `find_inner` (hashbrown-0.15.5/src/raw/mod.rs:1894) schedules its instructions to extract more parallelism.
2. **Branch mispredicts +23%.** Hashbrown's `likely()` hints on the hit branch and the empty-terminator help the BPU stay hot. Tomb has neither.
3. **Probe-loop prefetch interaction.** Tomb's two `_mm_prefetch` calls per probe step (rejected by experiment 2 as a fix — they help steady state) appear to slow the transient recovery by polluting L1d with next-iteration cache lines while the bench is still touching this-iteration ones. Confirmed: dropping prefetch made steady-state worse, but its effect on the transient was never measured separately.

The "consistency gap" between Tomb and hashbrown in the sweep CSV's lookup_hit graph is **the bench's single-batch timing window catching Tomb mid-recovery from a resize**, and aliasing against hashbrown's 1-pass recovery. At fully-warmed steady state (large N, many passes), Tomb reaches ≈4 ns/op matching hashbrown. The sweep's `calibrate_repeats` actively amplifies this by giving slow operations *fewer* repeats — less averaging across the recovery curve.

**Experiment 3.5 — branch hints in the spike (also rejected):**

Re-ran `examples/perf_isolate.rs --features tomb-branch-hints` at N=920K. Tomb pass 1 went from 25.4 ns → 30.3 ns (worse), instruction count rose from 135.7M → 169.5M, branch-mispredict count fell only modestly (435K → 417K, -4%). LLVM appears to bloat the loop layout when `likely()` is annotated here, and the BPU isn't undertrained enough at 50K iterations/pass for the hint to pay back. Suspect rejected for this scenario too.

**Remaining open lines** (concrete and tractable):

1. **Tomb's `find_by_hash` IPC improvement.** Annotate the µop chain (`perf annotate` on `find_by_hash` at the symbol level, or read disassembly of `target/release/examples/perf_isolate`). Candidates: `Storage::key_ptr` trait dispatch adding indirection, `meta_ptr` vs hashbrown's `ctrl()` address-mode differences, `loaded_match_byte`'s aligned load + post-match BitMask iterator vs hashbrown's `match_tag` + direct bucket pointer.

2. **Targeted prefetch policy.** Drop the per-probe prefetch (rejected for steady state) but add a single home-group K/V prefetch from the entry to `find_by_hash` — narrower than "prefetch every step", may help the transient without hurting steady state. Behind a new feature flag, ~30 min to test.

3. **Bench methodology fix.** Have `sweep.rs` run K warmup passes per N before the timed window so the measured number reflects steady state, not the recovery curve. Mechanical, sweep CSV will visibly stabilize without changing Tomb at all. Separate from the underlying engineering question but cheap to ship.

4. **Tomb-vs-UFM revisit.** UFM beat hashbrown by 30% at pinned 1M-cap. Run `examples/perf_isolate.rs --features hasher-foldhash` on UFM at the same N=920K transient — if UFM's IPC is closer to 1.0, that's an existence proof that an OptiMap design *can* hit hashbrown's pipeline efficiency. UFM's smaller hot path (single SIMD op terminator) is the likely reason.

**Open methodology improvements:**

1. **Multi-run CV.** Run the sweep N times, compute per-(design, n) median first, then CV across N. Single-sample CV is too noisy to draw consistency conclusions from.
2. **Resize-aligned timing windows.** Hold off measurement for the first M post-resize inserts so the timed window doesn't straddle a resize boundary. Use the `load_factor.rs` scaffolding to pin load points.
3. **`perf record` on a lookup-only micro-bench pinned to a sawtooth peak** (N ≈ 900K at 87% load). Compare cycle stalls, branch mispredicts, L1d miss rate, `Tomb` vs `hashbrown`. Targeted hand-tuning only after data points at a region.

**Methodology note:** for consistency-style claims, work from CV / peak-floor across a sawtooth band averaged over multiple runs — never a single-sample CV; the single-sample swings 3× from run to run (hashbrown 10%/33%/34%; OvInline32 17%/147%/11%).

### Design Space Exploration

These explore new axes in the parameterized design matrix. Each is a new composition of existing traits or a small trait extension.

#### ~~Sweep benchmarks for 32/64-slot variants~~ **CLOSED — full investigation completed**

See [32/64-Slot Investigation](optimization/32-64-slot-investigation.md) for the complete analysis. Headline findings:

- **32-slot is not a net win for general use.** Slight insert advantage (5-15% at 1M+ entries) is offset by a permanent ~10% lookup_miss penalty from wider false-positive group checks. Lookup_hit is statistically tied (±3%).
- **64-slot is structurally slower** across all ops up to 2M entries (10-20% hit/insert, 40-60% miss). AVX-512 pays for itself only with pathological load factors outside realistic ranges.
- **Top255 is critical for wider groups**, confirming the hypothesis: base false-match rate of 1/255 vs 1/127 cuts spurious cache misses on miss paths by ~50% when probing 32-64 slots per step.
- **Embedded-overflow works well** at 32-slot: `Ufm32` (embedded, compact stride, low-byte 255-tag) is the best insert engine across all designs.
- **Full sweep harness updated**: the `for_each_design!` macro in `benches/sweep.rs` now includes all 32/64-slot separate, embedded, and AND-indexed variants (27 new designs). These will be available for future benchmark sweeps.
- **Data preserved**: raw CSV and gnuplot PNGs in `bench-results/`.
- **The shadow SIMD load (#6 below) remains open** but likely not worth fixing — both loads hit L1 (same cache line), saving one µOP would be invisible outside microbenchmarks.

#### Hot-path optimizations for 32/64-slot designs

**Difficulty**: Low-Medium \
**Expected impact**: Unknown per item — needs targeted benches

Candidates identified during the Group32/Group64 landing:

1. ~~**`bucket_index` shortcuts for 32/64 stride**~~ **Applied, inverse direction.** The existing 16-slot shortcut `(gi << 4) | si` was **worse** than the naïve `gi * 16 + si`: LEA can fuse `shift + add` into a single µop (`shlq`+`leaq` = 2 µops) but not `shift + or` (`mov`+`shlq`+`orq` = 3 µops). Simplified `bucket_index` to just `gi * BUCKET_STRIDE + si` and trusted LLVM to fold the multiply; same change applied to `ipo64::bucket_ptr`. Bench signal was lost in machine noise at this granularity, but codegen is strictly better (1 µop saved per call).

2. ~~**Non-pow2 stride cost (Ufm32/Ufm64 compact stride)**~~ **Tiny, keep the design.** LLVM compiles Ufm32's `gi * 31` as `gi * 32 - gi` but reuses the `gi * 32` already computed for the meta_ptr, so the only actual cost is a single `sub %gi, %r9` (1 µop) per bucket access vs Gaps32's pow-2 stride. Saves 1/32 bucket of memory per group. Net trade is worth keeping both compact-stride (Ufm) and pow-2-stride (Gaps) variants at each width.
3. ~~**AVX-512 mask-register fusion**~~ **Verified optimal, no action.** Inspection of the matrix bench disassembly shows LLVM emits:
   - `vpcmpeqb (mem), %zmm0, %k0` — load fused with compare
   - `vptestmb` / `vptestnmb` for match_non_empty / match_empty (direct test against zero, no need for a broadcast zero register)
   - `kortestq` on k-registers for "any match" tests (no kmovq round-trip)
   - Single `kmovq` to GP only when iteration (`tzcnt`/`blsr`) is needed
   - `& SLOT_MASK` elided for full-width (all-ones) SLOT_MASK
   - **`match_byte_and_empty` reuses the load**: one `vmovdqa64 %zmm0`, then `vpcmpeqb` + `vptestnmb` both on `%zmm0` producing `%k0` and `%k1`. Zero spurious reloads. LLVM was already smarter than our source. Nothing to hand-optimize.
4. ~~**Inline propagation audit**~~ **Verified clean.** `objdump` of the matrix bench binary shows zero `call` instructions targeting `match_byte`/`match_empty`/`Group32`/`Group64` symbols. The raw SIMD ops appear directly at call sites: 68 × `vpcmpeqb %zmm` (AVX-512 Group64), 83 × `vpcmpeqb %ymm` (AVX2 Group32), 359 × `vpcmpeqb %xmm` (SSE2 Group<>, VEX-encoded). Trait dispatch through `GroupOps` fully monomorphizes and inlines.
5. ~~**Embedded-overflow byte read adds a shadow SIMD load**~~ \
   **CLOSED — not worth fixing.** The 32/64-slot sweep investigation confirmed that even if we saved this one load-port µop, 32-slot designs still carry a structural ~10% lookup_miss penalty over 16-slot. The load-duplication is a symptom, not the cause. See [32/64-Slot Investigation](optimization/32-64-slot-investigation.md).

6. ~~**Top255 insert regression at 32/64-slot**~~ **Closed — not reproducible.** The initial `--quick` numbers showed Top255*1bitAnd{32,64} regressing vs Top128 on insert (−6%/−15%). A full-sample (100 samples) rerun flipped the sign: Top255 was +5%/+7% \_faster*. Codegen analysis does show Top255 uses 1 more µop (`shr+cmp+adc` vs `shr+or`) and the inline-asm acts as a scheduling barrier — but the actual perf difference sits well inside measurement noise at medium size. Tag choice should be driven by false-match rate (255 strictly better at 1/254 vs 128's 1/127), not per-op cost.

### Structural (Speculative)

| Item | Difficulty | Risk | Notes |
| --- | --- | --- | --- |
| Concurrent / lock-free variant | Very High | Research | Overflow bits are suited to lock-free reads. |

#### Splitsies-1bit: design rationale (implemented)

Implemented as `BitSeparate` overflow strategy composed via `Layout16`. Replaces per-group overflow byte with a single overflow bit. The overflow array becomes a compact bitfield: 1 byte per 8 groups instead of 1 byte per group.

**Memory savings** (1-bit vs 8-bit overflow):

| Table size | Groups |  8-bit | 1-bit |
| ---------- | -----: | -----: | ----: |
| 100K       |  ~6.4K | 6.4 KB | 800 B |
| 1M         |   ~64K |  64 KB |  8 KB |
| 10M        |  ~640K | 640 KB | 80 KB |

**Trade-off**: miss false-continuation rate rises from ~0.9% (8-channel) to ~7% (binary). But the bitfield is always L1-hot, and at typical load (<70%) overflow is rare enough that 1-bit vs 8-bit makes almost no difference — the memory savings are pure upside.

## Open — FlatBTree

### Performance

| Item | Difficulty | Notes |
| --- | --- | --- |
| ~~Tree-surgery `append` (graft instead of drain+rebuild)~~ | ~~Medium~~ | **Done (May 2026).** See "FlatBTree::append tree-surgery graft" in Recently Completed. Outstanding: when `self.height < other.height` the graft falls back to drain — symmetric work, deferred until a workload demonstrates it's needed. |
| ~~Estimator bias correction~~ | ~~Low-Medium~~ | **Done (May 2026)** — but in a different shape than originally proposed. Investigation revealed two compounding biases: (1) the +0.10 estimator over-count from uniform-subtree-weighting; (2) a previously-unnoticed 2-3× cost asymmetry between `surgical_left` and `surgical_right` for the same workload (random-insert builds). Together they shift the optimal biased-r cutoff from ~0.6 to ~0.70. Retuned the cutoff in place of structural metadata tracking (no extra per-internal-node field). Win: 2.1× speedup at p045/1M random-build. Tracking actual rightmost-subtree count on insert/remove was deferred — the constant-factor asymmetry is the dominant signal, not the +0.10 count bias. |
| ~~Investigate std::BTreeMap split_off win at 1M-p050~~ | ~~Low~~ | **Closed (May 2026).** Hypothesis confirmed: std's structural split (Box pointer relinking) avoids deep-copy entirely. Our arena layout requires copy-on-split. Skip-`free_node` micro-optimization saves only 2–6%. Closing the remaining gap requires refcounted/shared arena or pointer-based node refs — both would tax every other operation. See [Closed Investigations](optimization/closed.md). |
| ~~Adaptive split direction (copy smaller side)~~ | ~~Medium~~ | **Done (May 2026).** See "FlatBTree::split_off bidirectional surgery" in Recently Completed. |
| ~~Remove rebalancing (steal/merge)~~ | ~~Medium~~ | **Already implemented** — `RawBTree::remove` triggers `rebalance_leaf` on underflow (`< LEAF_CAP/2`), which steals from a sibling or merges and cascades through `rebalance_internal`/`merge_internals`. Roadmap entry was stale. |
| ~~Child node prefetching~~ | ~~Low~~ | **Closed (May 2026).** No useful work between reading the child pointer and reading the next node — nothing to overlap. Speculative prefetch during the linear scan would mis-predict roughly half its prefetches for u64 keys (random access). HW prefetcher already covers the 4-cache-line node walk. |

### API Completeness

| Item | Difficulty | Notes |
| --- | --- | --- |
| ~~`range_mut()`~~ | ~~Low-Medium~~ | **Done (May 2026).** |
| ~~Arena `shrink_to_fit()`~~ | ~~Medium~~ | **Done (May 2026)** via drain + bulk_load rebuild. |

## Open — Perfect-hash Maps

A parallel hierarchy under `src/perfect/`. Composition axes are disjoint
from the mutable hash-map side (no probe loop, no tombstones, no resize),
so we grow this on its own axes: algorithm × key-representation × value-
layout × build-strategy. See the design discussion in the June 2026
"Recently Completed" rows for the motivation behind keeping it separate.

### Algorithm variants

The `PerfectHashFunction` trait is the slot — each algorithm is a new
`impl` selected via the `P` type parameter on `PerfectMap` /
`PerfectMapSparse` / `PerfectMapUnchecked` / `PerfectSet`.

#### PTHash impl of `PerfectHashFunction`

**Difficulty**: Medium \
**Expected impact**: ~30 % smaller than CHD per bits/key (1.5–2 vs 2–3),
modest query-time win in published benchmarks.

PTHash (Pibiri-Trani 2021) partitions the key set, runs a CHD-like
displacement search per partition, then Elias-Fano-encodes the
displacement table. The encoding is the work — the CHD core inside each
partition reuses most of the existing `ChdPhf` machinery. Worth doing
once we have a criterion bench harness in place so the bits/key win can
be validated against the build-time cost.

#### BBHash impl of `PerfectHashFunction`

**Difficulty**: Medium \
**Expected impact**: ~3 bits/key, but very fast build at scale —
specifically targets the billion-key regime where CHD's per-bucket
displacement search becomes the bottleneck.

Multi-level bit-vector scheme (Limasset-Rizk-Chikhi-Peterlongo 2017).
Recursive: hash keys into a level-0 bitvector, "promote" collisions to a
smaller level-1 vector, repeat. Lookup is a few hashes plus bit-rank
queries (popcount). Different shape from CHD, but the trait keeps the
user-facing types unchanged.

### Bucketed perfect-hash family — extensions

The single-shot seed-retry prototype shipped (see Recently Completed
**bench-2026-06-04 results inline**). It confirmed the build-cost win
(12.4× vs CHD-MPH at 1M) and miss-lookup win (matches hashbrown), but
revealed that single-shot construction forces λ ≪ K (default λ = 4)
because the Poisson tail blows out the seed at K = 16, λ ≥ 8. That
forced sparsity (4n slot entries array) makes hit-lookup at large N
**lose** to CHD-MPH — opposite of what the original prediction said.
The follow-ups below are what's needed to actually beat CHD-MPH on hit
lookup *and* maintain the build/miss wins.

#### Multi-level bucketed PHF — partial win, see Recently Completed

The 2-level prototype (`PerfectMapMultilevelBucketed`,
`PerfectSetMultilevelBucketed`) **shipped** at λ₀ = 8 + λ₁ = 4.
Outcome vs the original verification targets (see the
`PerfectMapMultilevelBucketed` Recently Completed entry for full
numbers):

1. **Drive λ from 4 toward K=16**: ✅ partial — λ₀ = 8 (slot array
   halved, 4n → 2n). Going further (λ → 12) needs a richer
   overflow scheme like BBHash/PTHash.
2. **Hit lookup ≥ `PerfectMapUnchecked` (≈ 200 Melem/s at 1M)**: ❌
   — map peaks at 46 Melem/s (single-level 40), set at 105 Melem/s
   (single-level 53 — **2× win** but still behind CHD-PerfectSet's
   178).
3. **Miss path matches/beats hashbrown**: partial — single-level
   already beat hashbrown (set 316 vs 329 Melem/s, ~tie); multi-
   level loses 10–16 % vs single-level (the overflow-bitset bit-
   test adds a memory dependency) so misses hashbrown by ~20 %.
   Still ~2.5× faster than CHD-MPH on miss.
4. **Build ≥ 5× faster than CHD-MPH**: ✅ ~16–40× faster (well
   within margin).
5. **Memory < CHD-MPH `Unchecked`**: not yet measured; needs a
   memory-footprint bench harness.

What's still open for a deeper multi-level run:

- **BBHash / PTHash impls** — λ → K (12–14) would compress the slot
  array further toward 1.3n. The 2-level prototype was the minimum
  viable shape; BBHash adds a bitvector + popcount-rank per level,
  PTHash adds a displacement table per level. Worth attempting only
  if the 2× hit-lookup gap vs CHD-MPH actually matters for a real
  workload.
- **λ tunability sweep** — `MultilevelBucketedConfig` already exposes
  `(λ₀, λ₁)`. Bench at λ₀ ∈ {6, 8, 10, 12, 14} × N ∈ {100K, 1M, 10M}
  to pin the default sweet spot empirically rather than by Poisson
  math alone.

#### Unchecked-variant exploration for bucketed

Single-byte tag collisions break the unchecked contract (one tag-twin
inside a bucket of 16 silently returns the wrong value at ~1/255
per-pair). Two paths if a bucketed `Unchecked` is wanted:

- **Wider tag (2 bytes)** — drops collision rate to 1/65k inside a
  bucket. Tag slab becomes 32 bytes per bucket; SIMD scan needs two
  cache lines or a wider load (`_mm256_*`). 16 bits/key tag overhead.
- **Drop the variant** — the tag-scanning checked map at λ=4 already
  runs the entry-data array hot anyway; the `Unchecked` win there is
  smaller than CHD-MPH's. Probably not worth the complexity.

Multi-level shipped at λ₀ = 8 (single-level stayed at λ = 4), so the
average bucket load that the tag scan inspects is unchanged from the
single-level case — tag-collision pressure didn't get worse. The
"is `Unchecked` worth it for bucketed?" question stays open: the
existing CHD-MPH `PerfectMapUnchecked` is still 4× faster on map hit
than either bucketed variant at 1M, so a wider-tag bucketed
`Unchecked` would have to substantially close that gap to justify
the complexity.

#### Bucketed λ comparison

The checked CHD `PerfectMap` crossover below does not compare bucketed
λ choices. For `u64 → u64` maps, start with a bounded 100K/1M pilot:
compare single-level λ = 4 (default), 4.5, 5, and 6, and multi-level
(λ₀, λ₁) = (8, 4) (default), (10, 4), (12, 4), and (12, 5).
The last pair isolates secondary-table packing at a fixed primary load.
Both families can exhaust the build retry budget; even multi-level has
to fit the overflow keys into the single-level fallback.

```sh
nix develop --command cargo build --release --example perfect_lambda
timeout 2m target/release/examples/perfect_lambda --smoke > lambda-smoke.csv
# On a quiet host, pick an idle physical core with an idle SMT sibling:
timeout 3m taskset -c "$cpu" target/release/examples/perfect_lambda --measure > lambda.csv
```

Smoke attempts all 16 cells at their actual sizes and checks every hit
and miss on successful builds. The pilot uses 12 deterministic key
sets and foldhash seeds per size. Each trial pairs variants against
its own family's default on the same inputs, rotating the config
order across trials. Build time includes the constructor but not input
preparation or map drop. For successful builds, hit and miss times
are medians of three full passes after warmup. The CSV retains failed
attempts and their elapsed times; exclude them from lookup and storage
comparisons, not from the success-rate denominator. Storage adds PHF
metadata, tags, and allocated key/value slots, not allocator overhead,
peak construction memory, or RSS. The pilot cannot establish rare
failure rates, cross-machine timings, or behavior for sets and other
key/value shapes.

**Smoke result (one input per size):** Both defaults built at both
sizes. Single-level λ = 6 built at 100K but exhausted at 1M, so
higher load is not a free storage saving. At 1M, multi-level
(10, 4) used 30.54 bytes/key versus 34.58 for (8, 4); (12, 4) used
33.25 bytes/key because of its larger fallback. At the same primary
load, (12, 5) reduced that to 31.14 bytes/key on this input. These
are shallow storage counts, not build-rate or timing estimates.
The host did not pass the quiet check for the timed pilot. Retain
both defaults; do not use the smoke timings to rank configs or
choose a downstream design.

### Adjacent

#### `src/filter/` — Binary Fuse8 implemented; Xor8 deferred

`BinaryFuse8` (Graf–Lemire 2022) builds a read-only filter from distinct
`u64` hashes. A duplicate fails immediately. If the graph cannot be peeled,
the builder changes seeds, returning `filter::BuildError::Exhausted` after
32 failed attempts. The `filter` module doctest pairs it with
`PerfectMapUnchecked`: negatives skip the value lookup, but a false positive
returns an arbitrary stored value. Use `PerfectMap` for exact lookups.

On 100,000 fixed-seed hashes the fingerprint array used **9.50272 bits/key**
(excluding metadata and build scratch). All members matched. Of 1,000,000
disjoint queries, **3,897** matched (0.3897%, expected 1/256 ≈ 0.3906%).
The test accepts 0.35–0.43% on this sample, not as a worst-case guarantee.
Reproduce with `cargo test --lib filter::tests::fixed_seed_false_positive_rate -- --nocapture`.

### Build performance

The bench-2026-06-04 data made this the single highest-value area
in the perfect-hash queue: a 1M-key `PerfectMap` build is ~30× the
cost of a hashbrown `from_iter` of the same data (750 ms vs 25 ms).
Three angles to attack it, roughly independent.

#### ~~Build-path profiling (precondition)~~ **SHIPPED**

`ChdPhf::build_with_profile(hashes, m)` returns a `ChdBuildProfile`
with per-phase `Duration`s + attempt counters; the existing trait
`build` is a thin wrapper that discards the profile.
`cargo run --release --example profile_chd` prints the breakdown at
N ∈ {10K, 100K, 1M} (override sizes as the first arg). Per-phase
results from the first run (carbon, default λ=5, SFC64-mixed input):

| N    | total     | dup-check | bucket-assign | counting-sort | order-sort | displacement | attempts    | avg/bucket | max d     |
| ---- | --------- | --------- | ------------- | ------------- | ---------- | ------------ | ----------- | ---------- | --------- |
| 10K  |   6.54 ms |  78 µs    |  20 µs        |  14 µs        |  20 µs     |   6.40 ms (97.9 %) |   1 844 199 |     922.10 |    57 915 |
| 100K |  79.06 ms |   1.29 ms | 212 µs        | 157 µs        |  78 µs     |  77.32 ms (97.8 %) |  19 940 154 |     997.01 |    90 727 |
| 1M   | 868.96 ms |  16.18 ms |   3.02 ms     |   3.06 ms     | 982 µs     | 845.71 ms (97.3 %) | 212 953 274 |    1064.77 | 1 322 244 |

The displacement search is the cost at every size. Every scaffolding
phase combined is ≤ 1 %.

The `max_displacement_used = 1.32 M` outlier on a 1 M-key minimal
build is the textbook CHD-at-minimal-load tail. At m = n, the last
size-1 bucket placed has only one free slot in m, so its expected
displacement count under a fresh hash family is ≈ m. The follow-up
sweep at N = 1 M (same input, varying m / n) confirms the math:

| m / n | total     | total attempts | avg / bucket | max d   |
| ----- | --------- | -------------- | ------------ | ------- |
| 1.00  | 878.24 ms | 212 953 274    |     1064.77  | 1322244 |
| 1.05  | 310.38 ms |  43 525 364    |      217.63  |  14 372 |
| 1.10  | 216.61 ms |  21 412 082    |      107.06  |   5 105 |
| 1.15  | 162.48 ms |  13 019 843    |       65.10  |   3 097 |
| 1.23  | 137.80 ms |   7 365 363    |       36.83  |   1 041 |
| 1.50  |  68.85 ms |   2 506 367    |       12.53  |     273 |

Adding 5 % slack alone collapses the worst bucket by 92× and the
total build by 2.8×; the literature default α = n/m ≈ 0.81 (m/n =
1.23) takes max-d from 1.3 M to ~1 000. The pathology is the
minimal-perfect constraint, not the implementation. `PerfectMap`
(dense, m = n) eats this by design — it forces α = 1 to keep the
slot array niche-free; `PerfectMapSparse` already exposes
`load_factor` so callers who care about build cost can pay 23 %
extra slots and get the slack. The data also confirms parallel
multi-seed is the right next move for the dense path: at α = 1 the
inner work is dominated by long-tail attempts that race well across
seeds, not by uniformly-hard buckets. Re-run the sweep via
`cargo run --release --example profile_chd -- <N> <m/n>` —
the harness takes both arguments.

Decision points unblocked: see "Parallel multi-seed CHD build" and
the PTHash note immediately below.

#### Parallel multi-seed CHD build

**Difficulty**: Low (add rayon dep behind a feature) \
**Expected impact**: 4–8× wall-clock build speedup at large N — the
profile data confirms this as the queue's highest-value perf item.

CHD's outer loop tries seeds sequentially until one finds a valid
displacement assignment. With rayon, try `min(threads, MAX_SEED_RETRIES)`
seeds in parallel and keep the first success (or the smallest
displacement table). Behind a `parallel-build` feature to keep the
default dep set minimal. The 869 ms / 1M number measured by the
profile run above puts this in the "real user-visible latency"
regime, and the profile's `max_displacement_used = 1.32 M` on a
1 M-key minimal build shows the long-tail variance — racing N seeds
and keeping the median-fast one cuts much more than `1/threads`
because the slow runs have outsized attempt counts.

#### Smarter per-bucket displacement search (PTHash pilot table)

**Negative result: keep CHD as the default.** At 1M keys the pilot took
more attempts on two of three streams, and its worst accepted pilot exceeded
2.5 million. Changing the candidate sequence does not change how few free
slots remain near saturation. The predicted drop to 25 attempts per bucket
did not materialize: both variants still averaged over 1,000 at 1M.

`PilotPhf` keeps CHD's bucket assignment, largest-first order and 32-bit
per-bucket table. Pilot `d` selects a SplitMix64 mask derived from `seed + d`;
the builder precomputes the first 256 masks and computes later ones on demand.
It XORs the mask into each hash and mixes again before reduction so matching
low bits do not force collisions at power-of-two capacities. This isolates
pilot search, not full PTHash partitioning or compression.

Run `cargo run --release --example profile_pilot` with default features.
Each pair uses the same SFC64 stream, λ = 5 and `m = n`. Max is the largest
accepted zero-based displacement. The last two columns apply to **both**
variants: `seed_retries` includes the first seed, and bits/key counts the
retained table and seed, not build scratch. No wall-clock comparison.

| n | Stream seed | CHD attempts | Pilot attempts | CHD max | Pilot max | seed_retries | Bits/key |
|--:|--:|--:|--:|--:|--:|--:|--:|
| 10000 | 1 | 1846867 | 1779488 | 59672 | 37851 | 1 | 6.406400 |
| 10000 | 2 | 2146999 | 2300863 | 77195 | 55629 | 1 | 6.406400 |
| 10000 | 3 | 2748837 | 2395418 | 120774 | 77492 | 1 | 6.406400 |
| 100000 | 1 | 21191781 | 20922878 | 168144 | 108840 | 1 | 6.400640 |
| 100000 | 2 | 20056042 | 20529983 | 220013 | 100868 | 1 | 6.400640 |
| 100000 | 3 | 22265059 | 22103546 | 290864 | 104558 | 1 | 6.400640 |
| 1000000 | 1 | 211788238 | 208191513 | 838321 | 558505 | 1 | 6.400064 |
| 1000000 | 2 | 212039029 | 215067919 | 1237992 | 2501556 | 1 | 6.400064 |
| 1000000 | 3 | 210626565 | 212197155 | 2359326 | 1660431 | 1 | 6.400064 |

#### Tunable `λ` (avg bucket size)

**Implemented.** For the single-table CHD family, pass `ChdConfig::default().with_lambda(λ)` to
`PerfectMap::from_entries_with_chd_config` (checked dense map) or `ChdPhf::build_with_config`
(prehashed input). Supported integer values are 3 through 7. Existing constructors still use 5.

Reproduce the counter grid with `cargo run --release --example profile_chd -- --lambda-grid`
in the Nix devshell using default features (sequential CHD build). Each row uses the same
SFC64 input hashes across λ for a given size and input seed (1, 2, or 3), with `m = n`.
The recorded output used `rustc 1.96.0-nightly (a25435bcf 2026-03-29)`; ordering among equal-size
buckets uses Rust's unstable sort, so attempt counts can change with the toolchain.
Bits/key is the PHF diagnostic `(32 * r + 64) / (r * λ)`, where `r = ceil(n / λ)`;
it excludes the map's entries and is the same for all three seeds at each `(n, λ)`.
`seed_retries` counts seed families tried, including the successful first try.

| Keys | λ | PHF bits/key | `displacement_attempts` seed 1 | Seed 2 | Seed 3 | `seed_retries` (1 / 2 / 3) |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 100,000 | 3 | 10.667307 | 1,956,603 | 2,543,153 | 2,070,624 | 1 / 1 / 1 |
| 100,000 | 4 | 8.000640 | 5,210,711 | 5,128,541 | 5,479,032 | 1 / 1 / 1 |
| 100,000 | 5 | 6.400640 | 21,191,781 | 20,056,042 | 22,265,059 | 1 / 1 / 1 |
| 100,000 | 6 | 5.333973 | 110,595,308 | 110,213,440 | 112,980,871 | 1 / 1 / 1 |
| 100,000 | 7 | 4.572069 | 721,797,486 | 886,837,228 | 741,338,277 | 1 / 1 / 1 |
| 1,000,000 | 3 | 10.666731 | 22,362,834 | 25,186,015 | 23,483,690 | 1 / 1 / 1 |
| 1,000,000 | 4 | 8.000064 | 54,918,774 | 55,447,956 | 56,546,336 | 1 / 1 / 1 |
| 1,000,000 | 5 | 6.400064 | 211,788,238 | 212,039,029 | 210,626,565 | 1 / 1 / 1 |
| 1,000,000 | 6 | 5.333397 | 1,111,109,932 | 1,163,253,353 | 1,111,367,568 | 1 / 1 / 1 |
| 1,000,000 | 7 | 4.571493 | 8,108,350,036 | 7,432,114,072 | 7,781,249,050 | 1 / 1 / 1 |

At 1M, λ = 4 uses about 1.60 more PHF bits/key than λ = 5 but only about a quarter of the
attempts. λ = 7 saves about 1.83 bits/key and requires 35–38× as many attempts. Every sampled
build succeeded on its first CHD seed. This is a search-work comparison, not a latency result
or a success-rate estimate. Keep λ = 5 as the default pending paired timings on a quiet host.

### Hot-path optimization

#### Reduce key-compare cost in `PerfectMap`

**Difficulty**: Medium \
**Expected impact**: unmeasured; separate hit and miss effects.

The June 4, 2026 quick run reported 204 M/s for `PerfectMapUnchecked`
versus 115 M/s for checked `PerfectMap` on `u64` hits at N=1M (see
[Benchmarks](#benchmarks)). That is an end-to-end comparison, not a
measurement of equality cost. The current checked map stores dense
`(K, V)` pairs and compares the candidate key; the unchecked map stores
only `V` and assumes membership. Slot size and cache footprint differ
along with the equality check.

1. **Inline tag byte (miss hypothesis).** Compare a stored hash tag
   before key equality. A true hit always matches a consistent tag and
   still needs equality for exact lookup: a tag match alone does not prove
   membership. Only misses with a different tag skip equality; the
   rejection rate depends on the tag distribution among misses and their
   selected slots. Measure whether those savings outweigh the extra tag
   check on every nonempty lookup and any footprint increase.
2. **Prefetch across independent lookups (latency hypothesis).** The CHD
   slot address depends on the displacement-table read, so it is not
   available before that read completes. Test whether overlapping
   independent lookups hides that latency.
3. **Faster equality for fixed-size keys (hit and miss hypothesis).**
   Test specialized comparisons where they preserve the key's equality
   semantics. Compare against compiler-generated equality with the same
   slot layout to isolate the comparison cost.

### Benchmarks

#### ~~Criterion suite: PerfectMap / PerfectSet / Unchecked vs hashbrown / Tomb~~ **SHIPPED**

`benches/perfect.rs` covers construction + hit-lookup + miss-lookup
across `PerfectMap` / `PerfectMapUnchecked` / `PerfectSet` /
`hashbrown::HashMap` / `HighTag128_TombMap` at N ∈ {10K, 100K, 1M}.
Run via `cargo bench --bench perfect`; output lands under
`target/criterion/` for ad-hoc runs or
`bench-results/runs/<date>-<sha>-perfect/` when invoked through the
overnight orchestrator.

**Headline findings from the first run** (Zen4, native target,
`--quick` sampling; numbers are M-elements/s throughput):

| N    | op              | PerfectMap | Unchecked | PerfectSet | hashbrown | Tomb  |
| ---- | --------------- | ---------- | --------- | ---------- | --------- | ----- |
| 100K | lookup_hit      |     —      |    —      |     256    |    412    |  408  |
| 1M   | lookup_hit      |    115     |  **204**  |     190    |     83    |   66  |
| 10K  | lookup_miss     |    309     |    n/a    |     312    |  **982**  |  967  |
| 100K | lookup_miss     |    237     |    n/a    |     259    |    242    |  205  |
| 1M   | lookup_miss     |    149     |    n/a    |     189    |  **339**  |  307  |
| 100K | construction    |   ~1.5     |   ~1.5    |   ~1.45    |    226    |  172  |
| 1M   | construction    |   1.33     |   1.35    |    1.34    |     39    |   33  |

Observations from this exploratory run:

1. **PerfectMap led on hits at 1M in this run.** At that size,
   `PerfectMapUnchecked` runs ~2.45× hashbrown and `PerfectMap` (with
   stored-key compare) runs ~1.4×. The quick run did not report checked
   `PerfectMap` hits at 100K, so it does not establish a crossover bracket.
2. **Miss-lookup is hashbrown's win.** 10K: 3× faster; 1M: ~2× faster.
   Confirms the design rationale for the deferred filter module — the
   composition `if filter.contains(k) { unchecked.get_unchecked(k) }
   else { None }` is what closes the negative-path gap.
3. **Build cost is real.** 750 ms to build a 1M-key `PerfectMap` vs
   ~25 ms for hashbrown — a 30× gap. Validates "parallel multi-seed
   CHD build" as the highest-value perf item in the queue.

#### ~~Pin the hashbrown crossover~~ **MEASURED**

The expanded `u64` hit grid adds 200K, 300K, 500K, 700K, 1.5M, 2M, and
5M for checked `PerfectMap`, `hashbrown::HashMap`, and
`HighTag128_TombMap`. Other variants, construction, and misses still use
the original three sizes.

**Measurement protocol (December 2026):** three sequential passes (pilot
plus two repeats) on an AMD Ryzen 9 7900 (Zen 4, 2 × 32 MiB L3 — one
32 MiB L3 per 6-core CCD), default features with
`RUSTFLAGS="-C target-cpu=native"` (`rustc 1.96.0-nightly`,
`a25435bcf`). Each pass ran in a fresh `CRITERION_HOME`, pinned to one
logical CPU with an idle SMT sibling (`< 0.4 %` sibling busy across all
three passes; host busy `6.7–6.9 %`, CPU PSI `some avg60 ≤ 0.36 %`).
Each selected map is built once per benchmark ID outside timing, and
each timed iteration looks up all `N` seeded keys (dividing iteration
time by `N` for `ns/lookup`). Criterion used linear-regression `slope`
estimates for `10K–2M` (`sample_size` 30 at 10K, 20 at 100K–700K, 10 at
1M–2M) and flat-sampling `mean` at `5M` (`sample_size` 10); `mean` and
`median` agree with `slope` on every ranking below.

Reproduce on a quiet host from the Nix devshell:

```sh
run_dir=$(mktemp -d)
CRITERION_HOME="$run_dir" \
timeout -k 5s 10m cargo bench --bench perfect -- \
  '^perfect/lookup_hit/(PerfectMap|hashbrown|HighTag128_Tomb)/(10000|100000|200000|300000|500000|700000|1000000|1500000|2000000|5000000)$' \
  --warm-up-time 0.5 --measurement-time 2 --nresamples 5000 --noplot
```

**Results (`u64 → u64` hit lookup, 3 paired passes):** per-lookup times
show `min–max` point estimates across the three runs followed by the
outer envelope `[min_lo, max_hi]` of Criterion's within-run 95 %
confidence intervals. Paired ratios are computed within each run as
`control_time / PerfectMap_time` (equivalently
`PerfectMap_thrpt / control_thrpt`, so `> 1.0×` favors `PerfectMap` and
`< 1.0×` favors the control), followed by the conservative cross-run CI
envelope `[min(ctrl_lo / pm_hi), max(ctrl_hi / pm_lo)]`:

| N | PerfectMap (ns/lookup) | hashbrown (ns/lookup) | HighTag128_Tomb (ns/lookup) | vs hashbrown (ctrl / PM) | vs Tomb (ctrl / PM) | Direction (3 runs) |
| --- | --- | --- | --- | --- | --- | --- |
| 10K | 3.30–3.36 [3.29, 3.37] | 1.78–1.78 [1.78, 1.79] | 1.67–1.68 [1.67, 1.68] | 0.53–0.54× [0.53, 0.54] | 0.50–0.51× [0.49, 0.51] | Both controls faster (3/3) |
| 100K | 4.33–4.38 [4.33, 4.39] | 2.57–2.67 [2.56, 2.68] | 2.48–2.52 [2.47, 2.53] | 0.59–0.62× [0.58, 0.62] | 0.57–0.58× [0.57, 0.58] | Both controls faster (3/3) |
| 200K | 4.70–4.81 [4.67, 4.86] | 2.84–2.97 [2.83, 3.01] | 3.01–3.07 [3.00, 3.09] | 0.59–0.63× [0.58, 0.64] | 0.62–0.65× [0.62, 0.66] | Both controls faster (3/3) |
| 300K | 4.92–4.98 [4.92, 4.99] | 3.17–3.33 [3.16, 3.34] | 3.26–3.31 [3.26, 3.41] | 0.64–0.67× [0.64, 0.67] | 0.65–0.67× [0.65, 0.69] | Both controls faster (3/3) |
| 500K | 5.27–5.37 [5.24, 5.39] | 3.85–4.02 [3.82, 4.12] | 3.83–4.02 [3.80, 4.05] | 0.72–0.76× [0.71, 0.79] | 0.71–0.76× [0.71, 0.77] | Both controls faster (3/3) |
| 700K | 5.45–5.69 [5.43, 5.77] | 4.20–4.49 [4.13, 4.62] | 4.28–4.42 [4.23, 4.49] | 0.75–0.80× [0.74, 0.84] | 0.77–0.78× [0.75, 0.81] | Both controls faster (3/3) |
| 1M | 6.24–6.46 [6.06, 6.63] | 11.01–11.74 [10.87, 12.33] | 11.19–11.99 [11.03, 12.48] | **1.72–1.88×** [1.64, 2.03] | **1.75–1.86×** [1.67, 1.96] | **PerfectMap faster (3/3)** |
| 1.5M | 10.33–11.13 [10.11, 11.29] | 11.90–12.09 [11.81, 12.39] | 12.25–12.42 [12.05, 12.55] | **1.09–1.15×** [1.05, 1.18] | **1.12–1.19×** [1.08, 1.23] | **PerfectMap faster (3/3)** |
| 2M | 16.48–16.64 [16.20, 16.87] | 15.44–15.60 [15.40, 15.82] | 15.84–16.01 [15.68, 16.23] | 0.93–0.94× [0.91, 0.96] | 0.95–0.97× [0.93, 1.002] | hb faster (3/3); Tomb faster (2/3, 1 CI edge overlap) |
| 5M | 23.65–24.24 [23.55, 24.56] | 17.40–17.58 [17.33, 17.66] | 18.12–18.23 [18.02, 18.36] | 0.72–0.74× [0.71, 0.75] | 0.75–0.77× [0.74, 0.78] | Both controls faster (3/3) |

**Crossover findings and uncertainty:**

1. **There is no single monotonic crossover threshold.** Checked
   `PerfectMap` outperforms mutable hash maps only inside a bounded
   intermediate window (`1M` and `1.5M` on this host), then loses again
   at larger sizes (`2M` and `5M`).
2. **Lower reversal bracket: `(700K, 1M]` against both controls.** From
   `10K` through `700K`, both `hashbrown` and `HighTag128_Tomb` beat
   `PerfectMap` in 3/3 runs with wide non-overlapping 95 % intervals. At
   `1M`, `PerfectMap` jumps to `1.72–1.88×` vs `hashbrown` and
   `1.75–1.86×` vs `Tomb` (3/3 runs, all intervals well above `1.0×`),
   narrowing at `1.5M` to `1.09–1.15×` vs `hashbrown` and `1.12–1.19×`
   vs `Tomb` (3/3 runs, non-overlapping).
3. **Upper reversal bracket: `(1.5M, 2M]` vs `hashbrown` and
   `(1.5M, 5M]` (likely `(1.5M, 2M]`) vs `HighTag128_Tomb`.** At `2M`,
   `hashbrown` cleanly leads in 3/3 runs (`0.93–0.94×`, conservative CI
   `[0.91, 0.96]`). Against `HighTag128_Tomb` at `2M`, all three run
   point estimates favor `Tomb` (`0.95–0.97×`); two repeats have
   strictly separated within-run 95 % intervals (`[0.937, 0.968]` and
   `[0.956, 0.986]`), while the pilot overlaps by `0.03 ns` at the
   interval boundary (`Tomb` upper `16.233 ns` vs `PerfectMap` lower
   `16.202 ns`, conservative ratio CI `[0.929, 1.002]`). By `5M`, both
   controls cleanly lead in 3/3 runs (`0.72–0.74×` vs `hashbrown`,
   `0.75–0.77×` vs `Tomb`).
4. **Likely cause (table-sizing and L3-capacity hypothesis, not
   counter-measured):** Both `hashbrown` and `HighTag128_Tomb` use
   power-of-2 bucket arrays with `7/8` max load (`17 B/slot` for
   `(u64, u64)` plus control byte). Between `700K` and `1M`, their
   allocations double from `2^20` slots (`~17 MiB`) to `2^21` slots
   (`~34 MiB`), crossing this CPU's `32 MiB` per-CCD L3 cache right
   where their per-lookup times jump from `~4.3 ns` to `~11–12 ns`.
   Dense `PerfectMap` (`16 B/entry` slots + `0.8 B/entry` CHD
   displacements, no power-of-2 rounding) stays around `~16 MiB` at `1M`
   and `~24 MiB` at `1.5M`, then reaches `~32 MiB` (plus `15.3 MiB` of
   lookup keys) at `2M`. Once both tables spill into DRAM, CHD's two
   dependent random accesses (displacement table → slot) appear to lose
   to Swiss-table's compact control-byte probe plus single KV fetch.
5. **Guidance and limits:** Do not select checked `PerfectMap` for `u64`
   keys via a fixed "use above `N`" rule. Its hit win is a
   cache-residency window tied to L3 size, `sizeof((K, V))`, and
   power-of-2 resize steps — not a permanent large-`N` advantage. For
   small L3-resident maps (`≤ 700K` here) or DRAM-resident maps
   (`≥ 2M` here), `hashbrown` and `HighTag128_Tomb` are faster on `u64`
   hits without CHD's build cost. This comparison covers checked `u64`
   hits only; it does not measure misses (where mutable maps win),
   `PerfectMapUnchecked`, larger keys (`String`), or whether read
   savings amortize construction time. Benchmark the actual key type,
   working set, and target CPU before choosing `PerfectMap`.

#### Larger key types

**Difficulty**: Low \
**Expected impact**: measure how key type affects lookup, rather than
extrapolating from the `u64` results.

For a nonempty checked `PerfectMap`, each lookup compares one candidate
key. Hashbrown and Tomb use tags to screen candidates before equality;
not every probe step compares keys. With `String`, `[u8; 32]`, or a
struct, hashing, equality, and memory access costs can all change. For
example, unequal strings may differ in length or near the start, so
comparison cost does not simply scale with `size_of::<K>()`.
`PerfectMapUnchecked` still hashes the query but avoids both the stored
key and equality; a hit advantage would not isolate either effect.

`benches/perfect.rs` currently uses `u64` keys. Add matched `String`
cases at shared sizes, with hits and misses measured separately and key
lengths and miss distributions recorded. Compare unchecked on hits only,
where its membership precondition holds.

#### DenseSlack: keep `PerfectMapSparse` as is

A separate occupancy bitmap saves **8,662,496 bytes** at 1M `u64 → u64`
entries versus the current `Option` slots. It does not buy a cheaper CHD
search than `PerfectMapSparse`: both use exactly the same slack. Neither a
blanket replacement nor a third public type is justified by this pilot.

The checked minimal map's hit advantage above was confined to 1M and
1.5M on the measured grid. Here are the same two sizes and their neighbors,
with **shallow heap bytes including CHD** (hashbrown uses `allocation_size()`).

| N | Minimal | Sparse | Bitmap proxy | hashbrown |
| ---: | ---: | ---: | ---: | ---: |
| 700,000 | 11,760,000 | 19,040,024 | 12,976,272 | 17,825,808 |
| 1,000,000 | 16,800,000 | 27,200,000 | 18,537,504 | 35,651,600 |
| 1,500,000 | 25,200,000 | 40,800,024 | 27,806,272 | 35,651,600 |
| 2,000,000 | 33,600,000 | 54,400,000 | 37,075,000 | 71,303,184 |

At 1.5M the bitmap brings the slack map below the host's 32 MiB per-CCD
L3 size, unlike Sparse. That makes it a candidate for a timing experiment,
not proof that it inherits the minimal map's crossover. At 1M the bitmap
rejected only 90,613–90,789 of a million misses before the slot read;
all hits still needed both arrays. For `(u64, NonZeroU64)` the `Option`
already fits in 16 bytes, so switching would **add** 137,504 bytes at 1M.

Reproduce with `nix develop --command cargo run --release --example perfect_slack`
(default features, x86-64). Each size pairs three fixed foldhash seeds with
the same keys across designs. At 1M, serial CHD took 210.2–212.8 million
displacement attempts at minimal capacity versus 21.4–21.5 million at the
actual Sparse capacity (`load_factor = 1.10`). These are counters, not
build times.
The CSV separates the `4 * ceil(n/5)` displacement bytes from the slots:
`16n` minimal, `24m` Sparse, `16m + 8 * ceil(m/64)` bitmap. `m` comes from
Sparse itself (1,650,001 at 1.5M due to floating-point rounding). Totals
exclude temporary buffers, inline fields and allocator overhead.

The proxy uses initialized pairs, checks all hits and misses against Sparse,
and counts live slots in slot order. No custom drop is needed.

For timing, build with `nix develop --command cargo build --release --example perfect_slack`
and leave the default features enabled.
Run `target/release/examples/perfect_slack --smoke` first; it checks every
hit value and every miss for both value types and the checked minimal
control without reporting times. Run `--measure` pinned to a qualified
quiet core (including its SMT sibling) for three paired passes. Each pass
uses the same keys, query order and three seeds for the three designs at
each size; the design order rotates across seeds. Each lookup cell reports
the median of three full batches after an untimed exact check. Divide by
`n` for ns/query. The minimal control reports hits only. Compare ratios
within the same size, value type, seed and pass; retain the range as a
description of spread, not a population confidence interval.

Build time includes collecting the entries, hashing, CHD search, and
allocating and populating the final arrays, but not generating query
keys or dropping the map. The `bitmap_initialized` proxy pays for writing
a valid pair to every slot before placement. A `MaybeUninit` design need
not do that, and may also compile different lookup bounds checks; these
timings cannot establish its exact cost.

The smoke run covered all 72 cases and reproduced the original counter CSV
in a separate default-mode run. The host passed quiet qualification, but the
local timing wrapper failed to launch the benchmark. There are no timed
samples and no measured bitmap crossover. Keep `PerfectMapSparse` unchanged.

Revisit an internal replacement only if paired hit, miss and build timings support it,
including niche-bearing values. A generic `MaybeUninit` implementation must
check placement bounds and uniqueness, publish bits only after initialization,
and visit only marked slots for lookup, iteration and drop, including cleanup
of partial builds on unwind. Require drop-count tests and Miri before shipping.

#### Memory footprint comparison

**Checked `PerfectMap<u64, u64>` retained 16.80 heap bytes/key** across
these sizes. The mutable maps ranged from 19.43 to 38.85 B/key. The
7,168 and 7,169 rows show why the choice of N matters: one more entry
crosses the 7/8 load limit for 8,192 slots, doubling both mutable tables.
These are fresh builds, not measurements of growth or churn.

Each map cell gives **retained bytes (B/key)**. Dense `PerfectMap` has
N slots. The last two columns report `capacity()` as exposed by each
map: physical slots for `HighTag128_TombMap` (Tomb), usable entries
before growth for hashbrown. The capacity numbers are not interchangeable.

| N | PerfectMap | Tomb | hashbrown | Tomb capacity | hashbrown capacity |
| ---: | ---: | ---: | ---: | ---: | ---: |
| 0 | 0 (—) | 0 (—) | 0 (—) | 0 | 0 |
| 1,000 | 16,800 (16.80) | 34,816 (34.82) | 34,832 (34.83) | 2,048 | 1,792 |
| 7,168 | 120,424 (16.80) | 139,264 (19.43) | 139,280 (19.43) | 8,192 | 7,168 |
| 7,169 | 120,440 (16.80) | 278,528 (38.85) | 278,544 (38.85) | 16,384 | 14,336 |
| 100,000 | 1,680,000 (16.80) | 2,228,224 (22.28) | 2,228,240 (22.28) | 131,072 | 114,688 |

The dense totals match `16*N` bytes of keys and values plus
`4*ceil(N/5)` bytes of CHD displacements. The separate `phf_bits_per_key()`
diagnostic (6.40–6.46 **bits**/key here for nonempty maps) counts the
inline seed and uses an approximate key count. It excludes the entries;
do not add it to the measured total.

Reproduce in the Nix devshell (default features, x86-64 Linux,
hashbrown 0.15.5). Three separate processes produced identical rows:

```sh
for i in 1 2 3; do
    OPTIMAP_RETAINED=1 cargo test --test alloc_stress -- --nocapture --test-threads=1 || exit 1
done
```

`tests/alloc_stress.rs` builds one map at a time from the same prebuilt
pairs, using `from_iter_perfect` or `with_capacity(N)` followed by inserts.
It subtracts live requested bytes before construction from those still
live after construction, checks lookups, then verifies that both bytes
and allocation count return to baseline on drop. The empty control retains
nothing. The process-wide counters require isolation; the probe skips
`parallel-build` because Rayon can retain unrelated allocations.

This excludes the input vector, inline map headers, allocator overhead
and rounding. It measures neither construction peak nor RSS. Other
perfect-hash variants and key/value types remain open.

### Speculative (no clear scope yet)

| Item | Notes |
| --- | --- |
| Narrow `Lookup<K, V>` trait | `get` + `contains_key` + `iter` + `len` only. Implemented by both `PerfectMap*` and the mutable maps (hashbrown, `Tomb`, etc.). Specifically **not** a `ReadMap` super-trait that `Map` extends — collection-level read/write trait splits have essentially no precedent in Rust: `std` exposes no `Map` trait; `hashbrown`/`indexmap`/`dashmap`/`im` are all concrete types or parallel hierarchies; `AsyncRead`/`AsyncWrite` are byte streams, not collections; `Index`/`IndexMut`/`Borrow`/`BorrowMut` are single-method primitives. The honest shape is a peer trait purpose-built for lookup-only consumers, not a generalization of `Map`. Returning `Err` from mutator methods on a unified `Map` impl was also considered and rejected — most `Map` methods don't return `Result` today (`insert -> Option<V>`, `clear() -> ()`, `iter_mut`, `drain`), so it would require breaking every existing impl, and the pattern itself is Java-style runtime refusal rather than Rust-style type-system separation. Ship when the criterion bench above wants one generic body across map types; until then, the bench harness can use macros over a type list (the same pattern `for_each_design!` already uses for sweep benches). |
| Pure PHF wrapper | Just the function, no value storage at all. Useful as a primitive for callers building their own value-layout (e.g. column-stores, parallel-array layouts). The `PerfectHashFunction` trait already exposes this — question is whether a thin `PhfOnly<P, S>` wrapper that pairs the PHF with its hash builder is worth shipping. |
| Frozen-compressed values | Entropy-code or dictionary-code the value array for low-cardinality `V` (e.g. enum-shaped). Real wins only for specific shapes; probably belongs as a separate type (`PerfectMapCompressed<K, V, ...>`) rather than a value-layout knob on `PerfectMap`. Wait for a workload that asks for it. |
| Sorted-key range queries on a frozen map | A frozen `BTreeMap`-shape (sorted `Box<[(K, V)]>` + binary search) doesn't need PHF at all — it's just an immutable sorted array. Adjacent enough to mention; would live alongside `src/perfect/` if shipped. |

## Closed

These have been extensively tested and proven structural. See [Closed Investigations](optimization/closed.md) for full documentation.

| Item | Why Closed |
| --- | --- |
| Lookup hit gap (1.11-1.25x) | Per-probe instruction count is inherent to overflow-bit design. 7 attempts across 2 designs, all failed or traded hit for miss. |
| Selective prefetch policy | No universal policy exists. Design selection (IPO vs Splitsies vs UFM) is the prefetch policy. |
| AVX2/AVX-512 for 16-slot groups | 93%+ of probes resolve in home group (one SSE2 load). AVX2 targets the wrong bottleneck. Implemented for IPO64 only. |
| Dense iteration fast path | `tzcnt` + `blsr` is already ~2 cycles/element. Extra branch per `next()` caused +33% regression. |
| Custom Iterator::fold | Nested closure chain generates worse code than default `next()`-based fold. +5-18% regression. |
| #[inline] on entry API | Helps hit-heavy (-7%), hurts insert-heavy (+31%). Compiler heuristics are correct. |
| Inline find_by_hash + cold continuation | Register pressure at `#[inline(never)]` boundary. +10-14% regression on 2 designs. |
| FlatBTree split_off symmetric-pivot gap vs std | Arena memory layout requires copy-on-split (NodeIdx is arena-scoped); std's Box-based design relinks pointers without copy. At p050/1M dispatcher beats drain (5ms vs 13ms) and is within 1.1× of std's 4.7ms. Closing the gap would require refcounted shared arena or pointer-based node refs — taxes every other operation. |
