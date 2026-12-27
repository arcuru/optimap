# Testing & Fuzzing

OptiMap uses unit and integration tests (including property-based differential tests), coverage-guided fuzzing, and Miri.

## Quick Reference

```bash
nix develop                             # Enter the development shell from the repo root
just test                               # nextest: unit and integration tests, no doctests
just test --test raw_entry              # Run one integration test target
just test-doc                           # Rustdoc doctests only
just test-all                           # nextest plus doctests
just ci                                 # Format check, lint, test-all, API docs, mdBook build
just doc-test                           # Rustdoc doctests plus mdBook code examples
# just ci builds the book but does not run its code examples.

# With cargo-fuzz installed separately
cargo fuzz list                         # List all fuzz targets
cargo fuzz run fuzz_btree               # Open-ended fuzz run (Ctrl-C to stop)
cargo fuzz run fuzz_btree -- -max_total_time=3600  # Time-bounded (1 hour)

# Miri (undefined behavior detection)
RUSTFLAGS="" MIRIFLAGS="-Zmiri-disable-isolation" cargo miri test
```

## Manual benchmark repeatability pilot

The `Benchmark repeatability pilot` workflow is separate from correctness CI and never gates merges.
Dispatch it once on a verified `main` SHA in public `arcuru/optimap` and confirm the run's actual head SHA.
It takes no inputs and runs three separate standard `ubuntu-latest` allocations, capped at 20 minutes each.
Do not rerun jobs or replace a failed allocation; save the full logs locally for every job, including failures, cancellations, or timeouts.
There are no Actions caches or artifact uploads.

Each allocation builds the locked `dispatch` benchmark with default features in a fresh target directory.
The pilot uses `scripts/bench-repeatability/Cargo.lock` so that all allocations resolve the same dependencies without changing the library's usual unlocked builds.
If a manifest change invalidates this lock, review and regenerate it before dispatch with `cargo generate-lockfile -Z lockfile-path --config 'resolver.lockfile-path="scripts/bench-repeatability/Cargo.lock"'` in the dev shell.
The dev shell uses `-C target-cpu=native`, so do not reuse the executable across hosts.
`A` and `A2` run `dispatch/lookup_hit/Ipo_raw/medium` in separate processes; `S` runs `dispatch/lookup_hit/FlatBTree_raw/medium` with the same fixed key stream.
This is a large sensitivity contrast, not a test of whether the runner can detect a small code change.
The three orders are `A A2 S`, `A2 S A`, and `S A A2`.
Each process has a fresh Criterion directory and runs exactly one benchmark with a 1-second warmup, a 3-second measurement target, 30 samples, and no plots.
The log records the allocation, SHA, CPU, toolchain, flags, trial order and timestamps, exit status, and the raw paired `iters` and `times` arrays for each trial.

To smoke-test one allocation locally from the repository root on Linux (requires `jq` and `lscpu`):

```bash
nix develop --command bash scripts/bench-repeatability.sh 1
```

**Criteria (set before dispatch):** Compute each process's median of `times[i] / iters[i]` (nanoseconds per Criterion iteration, one full pass over the keys).

- Within each allocation, `max(A, A2) / min(A, A2)` must be at most **1.05**.
- Across all three allocations, the largest arithmetic mean of an A/A2 pair divided by the smallest must be at most **1.10**.
- `S` must be at least **2×** both `A` and `A2` on every allocation.

Report each allocation's medians, within-allocation ratio and both sensitivity ratios, plus the range and max/min ratio of the three A/A2 means.
Do not pool samples or exclude any attempts.
A missing or failed allocation makes the pilot inconclusive; a complete run that misses any limit is a negative result.
Even if all limits are met, the result is descriptive for those allocations and that workload, not runner qualification for small regressions.

## Unit & Integration Tests

Unit tests live alongside the implementation in `src/`; integration tests live in `tests/`. List the tests available in your checkout and build configuration:

```bash
cargo nextest list
cargo nextest list --test raw_entry --test alloc_stress
```

- `tests/stress.rs` includes a fixed-seed comparison of `UnorderedFlatMap` against `std::HashMap`.
- `tests/map_trait.rs` and `tests/set_trait.rs` exercise the map and set traits.
- `tests/raw_entry.rs` covers raw-entry lookups (including custom equality), occupied and vacant mutations, and drop behavior.
- `tests/alloc_stress.rs` uses a counting allocator to check alignment and that map lifecycle and capacity scenarios release their allocations. It is excluded under Miri, which has its own memory checks.

## Property-Based Differential Tests (proptest)

Each suite generates operation sequences and applies them to OptiMap implementations and a standard library reference. It compares operation results and lengths along the way, then compares the final contents.

- `tests/proptest_hashmap.rs` compares hash-map operations against `std::collections::HashMap`.
- `tests/proptest_btree.rs` compares `FlatBTree` against `std::collections::BTreeMap`, including ordered operations such as range queries, `split_off`, and `append`.
- `tests/proptest_raw_entry.rs` mixes ordinary map operations with raw-entry reads, inserts, replacements, and removals, comparing against `std::collections::HashMap`.

### Configuration

The hash-map and FlatBTree suites set `with_cases(500)` per property; the raw-entry suite sets `with_cases(200)`. These explicit values take precedence over `PROPTEST_CASES`, which sets proptest's default. For a deeper local run, temporarily raise `with_cases` in the relevant suite. The sequence length is configured separately in each property's `vec` strategy.

```bash
# Inspect the configured case counts
grep -n 'ProptestConfig::with_cases' tests/proptest_*.rs

# List or run the differential test targets
cargo nextest list --test proptest_hashmap --test proptest_btree --test proptest_raw_entry
just test --test proptest_hashmap --test proptest_btree --test proptest_raw_entry
```

### Failure Behavior

When proptest finds a failing case, it:

1. **Shrinks** the failing input to a smaller example when possible.
2. **Persists** the seed for the failing case beside the suite, for example in `tests/proptest_btree.proptest-regressions`. The comment on the seed line shows the shrunk input.
3. **Replays** saved seeds before generating new cases when the property runs again.

```bash
# Re-run just the FlatBTree property, including its tracked regression seeds
cargo test --test proptest_btree flatbtree_vs_btreemap -- --exact
```

Commit new regression seeds with the fix so other checkouts can replay them. A missing file only means there are no saved seeds at that path.

## Coverage-Guided Fuzzing (cargo-fuzz)

**Directory:** `fuzz/`

**Idea:** Same differential approach as proptest, but driven by libFuzzer's coverage-guided engine. The fuzzer observes which code paths each input exercises and mutates inputs to explore new paths. This is much more effective at finding bugs than random testing, but requires longer runs.

### Fuzz Targets

| Target | Tests | Key Type |
| --- | --- | --- |
| `fuzz_hashmap_ufm` | UnorderedFlatMap vs HashMap | `u16` |
| `fuzz_hashmap_splitsies` | Splitsies vs HashMap | `u16` |
| `fuzz_hashmap_ipo` | InPlaceOverflow vs HashMap | `u16` |
| `fuzz_hashmap_ipo64` | IPO64 (`LowTomb`, default) vs HashMap | `u16` |
| `fuzz_hashmap_ipo64_byte7` | IPO64 (`HighTomb`, alternate) vs HashMap | `u16` |
| `fuzz_hashmap_gaps` | Gaps vs HashMap | `u16` |
| `fuzz_btree` | FlatBTree vs BTreeMap | `u8` |

The op enums use `#[derive(Arbitrary)]` so libFuzzer generates structured operation sequences directly from raw bytes.

### Running

```bash
# Open-ended (runs until crash or Ctrl-C)
cargo fuzz run fuzz_btree

# Time-bounded
cargo fuzz run fuzz_btree -- -max_total_time=3600    # 1 hour
cargo fuzz run fuzz_btree -- -max_total_time=86400   # 24 hours

# Iteration-bounded
cargo fuzz run fuzz_btree -- -runs=1000000

# Limit input size (default 4096 bytes ≈ ~800 ops)
cargo fuzz run fuzz_btree -- -max_len=8192
```

### Corpus

Each target accumulates a **corpus** of interesting inputs in `fuzz/corpus/<target>/`. The corpus persists across runs — each new run starts by replaying the existing corpus, then explores from there. Coverage only grows over time.

The corpus is gitignored (machine-specific, large). If you want to share corpus across machines, copy the directory manually.

### When a Crash Is Found

cargo-fuzz writes the failing input to `fuzz/artifacts/<target>/crash-<hash>`.

**Workflow:**

1. **Reproduce** the crash:

   ```bash
   cargo fuzz run fuzz_btree fuzz/artifacts/fuzz_btree/crash-abc123
   ```

2. **Minimize** the input:

   ```bash
   cargo fuzz tmin fuzz_btree fuzz/artifacts/fuzz_btree/crash-abc123
   ```

3. **Debug** — the crash output includes a stack trace with the assertion that failed (e.g., `remove mismatch` or `iter_sorted order differs`). The minimized input is a raw byte blob; to see the op sequence, you can add a `eprintln!("{ops:?}")` to the harness and re-run.

4. **Fix** the bug and write a human-readable regression test (either in `tests/stress.rs` or as a standalone unit test with the minimal reproducing op sequence).

5. The crash artifact in `fuzz/artifacts/` is gitignored — the permanent record is the regression test you write.

### Architecture

```text
fuzz/
├── Cargo.toml                          # Separate crate (libfuzzer-sys dep)
└── fuzz_targets/
    ├── hashmap_harness.rs              # Shared: Op enum + differential runner
    ├── btree_harness.rs                # Shared: sorted-map Op enum + runner
    ├── fuzz_hashmap_ufm.rs             # One-liner targets that call the harness
    ├── fuzz_hashmap_splitsies.rs
    ├── fuzz_hashmap_ipo.rs
    ├── fuzz_hashmap_ipo64.rs
    ├── fuzz_hashmap_ipo64_byte7.rs
    ├── fuzz_hashmap_gaps.rs
    └── fuzz_btree.rs
```

## Miri (Undefined Behavior Detection)

[Miri](https://github.com/rust-lang/miri) is an interpreter for Rust's MIR that detects undefined behavior: out-of-bounds access, use-after-free, misaligned pointers, violation of aliasing rules, incorrect deallocation, and more. It is the gold standard for validating `unsafe` code.

Use Miri to check exercised `unsafe` paths, such as FlatBTree node manipulation and manually laid-out allocations. It does not prove that untested paths are sound.

### How It Works

All SIMD intrinsics (`_mm_*`, `_mm256_*`, `_mm512_*`) are gated on `#[cfg(all(target_arch = "x86_64", not(miri)))]`. Under Miri, scalar fallback implementations activate via `#[cfg(any(not(target_arch = "x86_64"), miri))]`. These scalar fallbacks are functionally identical — they produce the same bitmasks via byte loops instead of SSE2/AVX2/AVX-512 instructions.

This means Miri tests the same algorithms and memory access patterns as production, just with scalar group matching instead of SIMD.

### Bugs Found

One UB was found and fixed: group test helpers allocated memory with alignment 16 via `std::alloc::alloc_zeroed`, then wrapped it in `Vec::from_raw_parts` (alignment 1 for `u8`). On drop, the Vec deallocated with the wrong alignment — undefined behavior per the allocator contract. Fixed by replacing with a `#[repr(C, align(16))]` stack-allocated wrapper.

### Running

```bash
# Must clear RUSTFLAGS (target-cpu=native conflicts with Miri interpreter)
# Must disable isolation (proptest needs getcwd)
RUSTFLAGS="" MIRIFLAGS="-Zmiri-disable-isolation" cargo miri test

# List the tests built under Miri or run a specific suite
RUSTFLAGS="" MIRIFLAGS="-Zmiri-disable-isolation" cargo miri test -- --list
RUSTFLAGS="" MIRIFLAGS="-Zmiri-disable-isolation" cargo miri test --test stress
```

Note: `RUSTFLAGS=""` is needed because the flake sets `-C target-cpu=native`, which Miri (as an interpreter) cannot use.

## Strategy

The four testing layers complement each other:

| Layer | Finds | Speed | Reproducer |
| --- | --- | --- | --- |
| Unit/stress tests | Regressions, known edge cases | Milliseconds | Hardcoded |
| Proptest | Logic bugs, with minimal repro | Seconds | Auto-shrunk, persisted |
| cargo-fuzz | Deep bugs in rare code paths | Hours-days | Raw bytes, needs manual tmin |
| Miri | Undefined behavior on exercised paths | Slower than native tests | Interpreter diagnostic and stack trace |

**Recommended workflow:**

- `just test-all` on every change (includes proptest and doctests), and `just ci` before submitting
- Run the relevant tests under Miri after touching `unsafe` code
- Periodic long fuzz runs (overnight/weekend) on a beefy machine
- When adding a map operation, cover it in the relevant unit tests, proptest operation strategies, and fuzz harnesses
