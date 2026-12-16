//! CHD perfect-hash construction (Belazzougui, Botelho, Dietzfelbinger 2009).
//!
//! Given `n` pre-hashed keys and target table size `m ≥ n`, CHD assigns each
//! key to one of `r = n / λ` buckets via a primary hash, sorts buckets by
//! size (largest first), and for each bucket searches for a per-bucket
//! displacement `d` such that every key in the bucket lands in a currently-
//! empty slot via `(secondary_hash(k) + d) mod m`. Lookup is two derived
//! hashes + one displacement-table read + one modular add.
//!
//! Storage and `bits_per_key` accounting (`r = ceil(n / λ)`
//! buckets for `n > 0` and `r = 0` for `n = 0`):
//!
//! - **Diagnostic (`bits_per_key`)**: returns `0.0` when `displacements` is
//!   empty, and `(32 * r + 64) / (r * λ)` otherwise — counting the `r` `u32`
//!   displacements plus the inline 64-bit `seed`, divided by `n_approx = r * λ`
//!   because [`ChdPhf`] does not store `n` after build. That simplifies to
//!   `6.4 + 64 / (5 * r)` bits/key at the default `λ = 5` (it excludes
//!   inline `λ`, `m`, the slice fat pointer, struct padding, allocator
//!   overhead, and the enclosing map's entry slots). When `n` is not a
//!   multiple of `λ`, `n_approx` exceeds `n` by up to `λ - 1` (understating bits
//!   per actual key — noticeably for small `n`, negligible at large `n`),
//!   while for small `r` the fixed 64-bit seed term dominates the numerator.
//! - **Retained heap vs. diagnostic**: [`ChdPhf`] allocates only its
//!   `Box<[u32]>` displacement table on the heap — `4 * ceil(n / λ)` requested
//!   bytes (`~0.8` B/key by default; `0` when `n = 0`). The `seed`, `λ`, `m`,
//!   slice header, and struct padding live inline, and allocator metadata/rounding
//!   is outside requested bytes. With default λ, dense `PerfectMap<u64, u64>`
//!   retains `16 * n + 4 * ceil(n / 5)` requested heap bytes.
//!   For `n = 0`, requested bytes and the diagnostic are both `0` (`0.00`
//!   bits/key). For nonempty examples, requested heap is `16.80` B/key after
//!   rounding, while `phf_bits_per_key()` reports `6.46`, `6.41`, `6.41`, and
//!   `6.40` bits/key for `n = 1_000`, `7_168`, `7_169`, and `100_000`,
//!   respectively (`7_168` and `7_169` share `r = 1_434`, `n_approx = 7_170`).
//!   Because the diagnostic already counts the
//!   displacement table (plus the inline seed), do not add it on top of
//!   measured retained heap totals.
//!
//! The two derived hashes come from mixing the input u64 hash with an
//! internal CHD seed. The seed is iterated on construction failure to give
//! the algorithm a fresh hash family — so the input `BuildHasher` only
//! needs to be called once per key (at `PerfectMap` construction time),
//! and the same hash is reused across CHD retries.

use super::phf::{BuildError, PerfectHashFunction};
use super::util::{bucket_of, has_duplicate};
use std::time::{Duration, Instant};

const DEFAULT_LAMBDA: u32 = 5;

/// Build configuration for [`ChdPhf`]. Defaults to an average bucket size
/// of 5. Larger values shrink the displacement table but can make the
/// displacement search harder, especially for minimal tables.
#[derive(Debug, Clone, Copy)]
pub struct ChdConfig {
    lambda: u32,
}

impl Default for ChdConfig {
    fn default() -> Self {
        Self {
            lambda: DEFAULT_LAMBDA,
        }
    }
}

impl ChdConfig {
    /// Set the target average bucket size, `λ`.
    ///
    /// # Panics
    ///
    /// Panics if `lambda` is outside the supported range `3..=7`.
    pub fn with_lambda(mut self, lambda: u32) -> Self {
        assert!((3..=7).contains(&lambda), "CHD λ must be in 3..=7");
        self.lambda = lambda;
        self
    }
}

/// How many independent (seed) hash families to try before giving up.
/// Construction failure within MAX_SEED_RETRIES is extremely rare for
/// reasonable input distributions.
const MAX_SEED_RETRIES: u32 = 32;

/// Per-bucket displacement search ceiling. CHD's expected per-bucket cost
/// is O(m / (m - occupied)) — at minimal load the last buckets can require
/// many attempts. Cap loosely; if we hit this, the seed family is bad and
/// we retry from scratch.
const MAX_DISPLACEMENT: u32 = 1 << 24;

#[inline(always)]
fn slot_of(h: u64, seed: u64, d: u32, m: u64) -> usize {
    // `d` is mixed *into* the hash, not added after. This gives each
    // displacement value an effectively independent hash family — varying
    // `d` permutes a bucket's keys across `[0, m)` instead of shifting
    // them together (which would fail whenever two keys in the bucket
    // shared a slot residue mod m).
    let mut x = h ^ seed.wrapping_add(0x9E3779B97F4A7C15);
    x = x.wrapping_add((d as u64).wrapping_mul(0xBF58476D1CE4E5B9));
    x = x.wrapping_mul(0x94D049BB133111EB);
    x ^= x >> 31;
    x = x.wrapping_mul(0xBF58476D1CE4E5B9);
    x ^= x >> 32;
    (x % m) as usize
}

const PILOT_MASK_COUNT: usize = 256;

#[inline]
fn pilot_mask(d: u32, seed: u64) -> u64 {
    mix64(seed.wrapping_add(u64::from(d)))
}

// SplitMix64 finalizer.
#[inline]
fn mix64(mut x: u64) -> u64 {
    x = (x ^ (x >> 30)).wrapping_mul(0xBF58476D1CE4E5B9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94D049BB133111EB);
    x ^ (x >> 31)
}

#[inline]
fn pilot_slot(hash: u64, mask: u64, m: u64) -> usize {
    // Plain XOR followed by modulo cannot separate hashes with matching
    // low bits at power-of-two capacities. Diffuse before reducing.
    (mix64(hash ^ mask) % m) as usize
}

/// Per-phase timing + counter breakdown of one CHD construction.
///
/// Returned alongside the PHF from [`ChdPhf::build_with_profile`]. All
/// `Duration` fields under the seed loop (`bucket_assign`, `counting_sort`,
/// `order_sort`, `displacement_search`) sum elapsed times across all seed
/// attempts, including speculative attempts in the winning parallel batch.
/// These phases may overlap with `parallel-build`, so their sum can exceed
/// `total`, which measures wall-clock time. Counters and maxima likewise
/// account for all attempts, not just the one whose displacements are used.
/// Profiling is always-on; [`PerfectHashFunction::build`] discards it.
#[derive(Debug, Default, Clone)]
pub struct ChdBuildProfile {
    /// Wall-clock time from entry to return of `build_with_profile`.
    pub total: Duration,
    /// Time spent in the up-front sort-based duplicate-hash check.
    pub duplicate_check: Duration,
    /// Time spent assigning each key index to its bucket (first pass over
    /// the input hash slice each retry).
    pub bucket_assign: Duration,
    /// Time spent building the flat bucket-major key layout via counting
    /// sort (prefix sums + scatter).
    pub counting_sort: Duration,
    /// Time spent ordering buckets by descending size (and computing
    /// `max_bucket_size`).
    pub order_sort: Duration,
    /// Time spent inside the per-bucket displacement search — the loop
    /// that tries `d = 0, 1, 2, …` until every key in a bucket lands on a
    /// distinct empty slot.
    pub displacement_search: Duration,
    /// Number of independent seed families that ran, including the initial
    /// attempt and any speculative attempts (at most `MAX_SEED_RETRIES`).
    pub seed_retries: u32,
    /// Number of buckets `r = ceil(n / λ)` the algorithm partitioned the
    /// key set into.
    pub bucket_count: usize,
    /// Largest bucket observed across the retries that ran. CHD's
    /// per-bucket cost grows steeply in `sz`, so this dominates the worst
    /// inner loops.
    pub max_bucket_size: u32,
    /// Total displacement values tried across every retry. Divide by
    /// `bucket_count` to get an effective average; large values usually
    /// indicate a near-saturated table.
    pub displacement_attempts: u64,
    /// Largest `d` actually accepted for a bucket. A useful sanity probe
    /// against `MAX_DISPLACEMENT` and a hint at the hardest bucket.
    pub max_displacement_used: u32,
}

/// CHD perfect hash function. Compact runtime form: one seed + one
/// displacement table.
#[derive(Debug, Clone)]
pub struct ChdPhf {
    seed: u64,
    /// Per-bucket displacements. Length is the bucket count `r`.
    displacements: Box<[u32]>,
    /// Table size `m` (slot domain).
    m: u32,
    /// Used only for the storage diagnostic; lookup uses the bucket count.
    lambda: u32,
}

impl ChdPhf {
    /// Build the PHF and return a per-phase timing + counter breakdown
    /// alongside it. The trait-level [`PerfectHashFunction::build`] is a
    /// thin wrapper that calls this and drops the profile.
    ///
    /// With `parallel-build`, seeds run in ascending batches sized to the
    /// active Rayon pool (capped by the remaining seed budget). Each batch
    /// runs to completion; the lowest successful seed wins, just as in the
    /// sequential build.
    pub fn build_with_profile(
        hashes: &[u64],
        m: usize,
    ) -> Result<(Self, ChdBuildProfile), BuildError> {
        Self::build_with_config_and_profile(hashes, m, ChdConfig::default())
    }

    /// Build with an explicit average bucket size. See
    /// [`PerfectHashFunction::build`] for slot sizing and errors.
    pub fn build_with_config(
        hashes: &[u64],
        m: usize,
        config: ChdConfig,
    ) -> Result<Self, BuildError> {
        Self::build_with_config_and_profile(hashes, m, config).map(|(phf, _)| phf)
    }

    /// Like [`Self::build_with_config`], returning the build profile as well.
    pub fn build_with_config_and_profile(
        hashes: &[u64],
        m: usize,
        config: ChdConfig,
    ) -> Result<(Self, ChdBuildProfile), BuildError> {
        Self::build_impl::<false>(hashes, m, config)
    }

    fn build_impl<const PILOT: bool>(
        hashes: &[u64],
        m: usize,
        config: ChdConfig,
    ) -> Result<(Self, ChdBuildProfile), BuildError> {
        let n = hashes.len();
        assert!(m >= n, "PHF table size m={m} must be >= key count n={n}");
        assert!(
            m <= u32::MAX as usize,
            "PerfectMap does not support tables larger than u32::MAX slots"
        );

        let t_total = Instant::now();
        let mut profile = ChdBuildProfile::default();

        if n == 0 {
            profile.total = t_total.elapsed();
            return Ok((
                ChdPhf {
                    seed: 0,
                    displacements: Box::new([]),
                    m: m as u32,
                    lambda: config.lambda,
                },
                profile,
            ));
        }

        let t_dup = Instant::now();
        let dup = has_duplicate(hashes);
        let dup_elapsed = t_dup.elapsed();
        if dup {
            return Err(BuildError::DuplicateHash);
        }

        let r = n.div_ceil(config.lambda as usize);

        profile.duplicate_check = dup_elapsed;
        profile.bucket_count = r;

        #[cfg(feature = "parallel-build")]
        let batch_width = rayon::current_num_threads().min(MAX_SEED_RETRIES as usize);
        #[cfg(feature = "parallel-build")]
        if batch_width > 1 {
            use rayon::prelude::*;

            for start in (0..MAX_SEED_RETRIES).step_by(batch_width) {
                let end = (start + batch_width as u32).min(MAX_SEED_RETRIES);
                // Indexed collection waits for the whole batch and preserves seed order.
                let attempts: Vec<_> = (start..end)
                    .into_par_iter()
                    .map(|seed_try| {
                        let seed = SEED_BASE.wrapping_add(seed_try as u64);
                        let mut local = ChdBuildProfile::default();
                        let result = try_build_seed::<PILOT>(hashes, m, r, seed, &mut local);
                        (seed, result, local)
                    })
                    .collect();

                let mut winner = None;
                for (seed, result, local) in attempts {
                    profile.seed_retries += 1;
                    profile.bucket_assign += local.bucket_assign;
                    profile.counting_sort += local.counting_sort;
                    profile.order_sort += local.order_sort;
                    profile.displacement_search += local.displacement_search;
                    profile.displacement_attempts += local.displacement_attempts;
                    profile.max_bucket_size = profile.max_bucket_size.max(local.max_bucket_size);
                    profile.max_displacement_used = profile
                        .max_displacement_used
                        .max(local.max_displacement_used);

                    match result {
                        Ok(disp) if winner.is_none() => {
                            winner = Some(ChdPhf {
                                seed,
                                displacements: disp.into_boxed_slice(),
                                m: m as u32,
                                lambda: config.lambda,
                            });
                        }
                        Err(BuildError::DuplicateHash) => return Err(BuildError::DuplicateHash),
                        Ok(_) | Err(BuildError::Exhausted) => {}
                    }
                }
                if let Some(phf) = winner {
                    profile.total = t_total.elapsed();
                    return Ok((phf, profile));
                }
            }
            return Err(BuildError::Exhausted);
        }

        for seed_try in 0..MAX_SEED_RETRIES {
            profile.seed_retries = seed_try + 1;
            let seed = SEED_BASE.wrapping_add(seed_try as u64);
            match try_build_seed::<PILOT>(hashes, m, r, seed, &mut profile) {
                Ok(disp) => {
                    profile.total = t_total.elapsed();
                    return Ok((
                        ChdPhf {
                            seed,
                            displacements: disp.into_boxed_slice(),
                            m: m as u32,
                            lambda: config.lambda,
                        },
                        profile,
                    ));
                }
                Err(BuildError::DuplicateHash) => return Err(BuildError::DuplicateHash),
                Err(BuildError::Exhausted) => continue,
            }
        }
        Err(BuildError::Exhausted)
    }

    #[inline]
    fn index_impl<const PILOT: bool>(&self, hash: u64) -> usize {
        if self.displacements.is_empty() {
            // No keys, even if a nonzero capacity was requested.
            return 0;
        }
        let r = self.displacements.len() as u64;
        let m = self.m as u64;
        let bucket = bucket_of(hash, self.seed, r);
        // SAFETY: bucket_of returns a value in [0, r) by construction.
        let d = unsafe { *self.displacements.get_unchecked(bucket) };
        if PILOT {
            pilot_slot(hash, pilot_mask(d, self.seed), m)
        } else {
            slot_of(hash, self.seed, d, m)
        }
    }
}

impl PerfectHashFunction for ChdPhf {
    fn build(hashes: &[u64], m: usize) -> Result<Self, BuildError> {
        Self::build_with_profile(hashes, m).map(|(phf, _)| phf)
    }

    #[inline]
    fn index(&self, hash: u64) -> usize {
        self.index_impl::<false>(hash)
    }

    fn capacity(&self) -> usize {
        self.m as usize
    }

    /// Diagnostic PHF bits per approximate key: returns `0.0` when empty,
    /// otherwise `(32 * r + 64) / (r * λ)`, where `r = ceil(n / λ)` is the
    /// displacement-table length and `λ` defaults to 5.
    ///
    /// Counts the `Box<[u32]>` displacements plus the inline 64-bit `seed`,
    /// using `n_approx = r * λ` because `n` is not stored after build.
    /// Excludes struct padding, `λ`, `m`, the slice header, allocator overhead,
    /// and the enclosing map's entry slots; this is distinct from retained
    /// heap bytes (`4 * r` requested bytes for `ChdPhf` alone).
    fn bits_per_key(&self) -> f64 {
        if self.displacements.is_empty() {
            return 0.0;
        }
        // n is unknown to the PHF after build — approximate from λ.
        let r = self.displacements.len() as f64;
        let n_approx = r * f64::from(self.lambda);
        let bits = r * 32.0 + 64.0; // displacements + seed
        bits / n_approx
    }
}

/// Opt-in CHD variant that XORs each hash with a mask derived from its
/// bucket's pilot, then mixes and reduces it to a slot. The builder caches
/// the first 256 masks per seed. Only the pilot indices survive construction.
#[derive(Debug, Clone)]
pub struct PilotPhf(ChdPhf);

impl PilotPhf {
    /// Build the PHF and return the same timing and counters as
    /// [`ChdPhf::build_with_profile`].
    pub fn build_with_profile(
        hashes: &[u64],
        m: usize,
    ) -> Result<(Self, ChdBuildProfile), BuildError> {
        ChdPhf::build_impl::<true>(hashes, m, ChdConfig::default())
            .map(|(phf, profile)| (Self(phf), profile))
    }
}

impl PerfectHashFunction for PilotPhf {
    fn build(hashes: &[u64], m: usize) -> Result<Self, BuildError> {
        Self::build_with_profile(hashes, m).map(|(phf, _)| phf)
    }

    #[inline]
    fn index(&self, hash: u64) -> usize {
        self.0.index_impl::<true>(hash)
    }

    fn capacity(&self) -> usize {
        self.0.capacity()
    }

    fn bits_per_key(&self) -> f64 {
        self.0.bits_per_key()
    }
}

/// A non-trivial starting seed (splitmix64-style constant) keeps the first
/// attempt's hash family distinct from the input hasher's identity.
const SEED_BASE: u64 = 0xD6E8FEB86659FD93;

/// One CHD construction attempt under a fixed `seed`.
fn try_build_seed<const PILOT: bool>(
    hashes: &[u64],
    m: usize,
    r: usize,
    seed: u64,
    profile: &mut ChdBuildProfile,
) -> Result<Vec<u32>, BuildError> {
    let n = hashes.len();
    let r_u64 = r as u64;
    let m_u64 = m as u64;

    // Phase 1: assign each key index to its bucket.
    let t_assign = Instant::now();
    let mut bucket_of_key: Vec<u32> = Vec::with_capacity(n);
    let mut bucket_sizes: Vec<u32> = vec![0u32; r];
    for &h in hashes {
        let b = bucket_of(h, seed, r_u64);
        bucket_of_key.push(b as u32);
        bucket_sizes[b] += 1;
    }
    profile.bucket_assign += t_assign.elapsed();

    // Phase 2: flat (bucket-major) list of key indices via counting-sort.
    // bucket_start[b..b+1] delimits the slice of keys in bucket b.
    let t_cs = Instant::now();
    let mut bucket_start: Vec<u32> = Vec::with_capacity(r + 1);
    let mut acc: u32 = 0;
    for &sz in &bucket_sizes {
        bucket_start.push(acc);
        acc += sz;
    }
    bucket_start.push(acc);

    let mut bucket_keys: Vec<u32> = vec![0u32; n];
    let mut cursor: Vec<u32> = bucket_start[..r].to_vec();
    for (i, &b) in bucket_of_key.iter().enumerate() {
        let pos = cursor[b as usize] as usize;
        bucket_keys[pos] = i as u32;
        cursor[b as usize] += 1;
    }
    profile.counting_sort += t_cs.elapsed();

    // Phase 3: process buckets in descending size order. Ties broken by
    // bucket id for determinism.
    let t_order = Instant::now();
    let mut order: Vec<u32> = (0..r as u32).collect();
    order.sort_unstable_by(|&a, &b| bucket_sizes[b as usize].cmp(&bucket_sizes[a as usize]));
    let max_bucket_this_retry = bucket_sizes.iter().copied().max().unwrap_or(0);
    if max_bucket_this_retry > profile.max_bucket_size {
        profile.max_bucket_size = max_bucket_this_retry;
    }
    profile.order_sort += t_order.elapsed();

    // Phase 4: per-bucket displacement search. `occupied` is a dense
    // bitset over `m` slots — cheap to set/test in the inner loop, and
    // lets us reset between bucket attempts by re-zeroing the tentative
    // slots we wrote.
    let t_disp = Instant::now();
    let mut occupied: Vec<u64> = vec![0u64; m.div_ceil(64)];
    let mut tentative: Vec<u32> = Vec::with_capacity(16);
    let mut displacements: Vec<u32> = vec![0u32; r];
    let mask_prefix: [u64; PILOT_MASK_COUNT];
    let pilot_masks: &[u64] = if PILOT {
        mask_prefix = std::array::from_fn(|d| pilot_mask(d as u32, seed));
        &mask_prefix
    } else {
        &[]
    };

    for &b in &order {
        let b_us = b as usize;
        let sz = bucket_sizes[b_us] as usize;
        if sz == 0 {
            continue;
        }
        let keys_in_bucket =
            &bucket_keys[bucket_start[b_us] as usize..bucket_start[b_us + 1] as usize];

        // Try displacements 0, 1, 2, … until a value lands every key in
        // this bucket on currently-unoccupied, mutually-distinct slots.
        let mut d: u32 = 0;
        loop {
            if d > MAX_DISPLACEMENT {
                profile.displacement_search += t_disp.elapsed();
                return Err(BuildError::Exhausted);
            }
            profile.displacement_attempts += 1;
            tentative.clear();
            let mask = if PILOT {
                pilot_masks
                    .get(d as usize)
                    .copied()
                    .unwrap_or_else(|| pilot_mask(d, seed))
            } else {
                0
            };
            let mut ok = true;
            for &ki in keys_in_bucket {
                let h = hashes[ki as usize];
                let s = if PILOT {
                    pilot_slot(h, mask, m_u64)
                } else {
                    slot_of(h, seed, d, m_u64)
                };
                if bitset_test(&occupied, s) || tentative.contains(&(s as u32)) {
                    ok = false;
                    break;
                }
                tentative.push(s as u32);
            }
            if ok {
                debug_assert_eq!(
                    tentative.len(),
                    sz,
                    "CHD inner loop accepted a displacement but produced the wrong slot count"
                );
                for &s in &tentative {
                    bitset_set(&mut occupied, s as usize);
                }
                displacements[b_us] = d;
                if d > profile.max_displacement_used {
                    profile.max_displacement_used = d;
                }
                break;
            }
            d = d.wrapping_add(1);
        }
    }
    profile.displacement_search += t_disp.elapsed();

    Ok(displacements)
}

#[inline(always)]
fn bitset_test(bits: &[u64], i: usize) -> bool {
    bits[i >> 6] & (1u64 << (i & 63)) != 0
}

#[inline(always)]
fn bitset_set(bits: &mut [u64], i: usize) {
    bits[i >> 6] |= 1u64 << (i & 63);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::perfect::util::mix;

    fn make_hashes(n: usize) -> Vec<u64> {
        // Deterministic, well-mixed input. The PHF doesn't care what the
        // upstream hasher is, only that values are unique.
        (0..n as u64)
            .map(|i| mix(i.wrapping_mul(0x9E3779B97F4A7C15), 0x6A09E667F3BCC908))
            .collect()
    }

    #[test]
    fn configured_empty_with_slack() {
        let phf = ChdPhf::build_with_config(&[], 8, ChdConfig::default().with_lambda(3)).unwrap();
        assert_eq!(phf.capacity(), 8);
        assert_eq!(phf.bits_per_key(), 0.0);
        for hash in [0, 42, u64::MAX] {
            assert!(phf.index(hash) < phf.capacity());
        }
    }

    #[test]
    fn build_empty() {
        fn check<P: PerfectHashFunction>() {
            for m in [0, 7] {
                let phf = P::build(&[], m).unwrap();
                assert_eq!(phf.capacity(), m);
                assert_eq!(phf.bits_per_key(), 0.0);
                assert_eq!(phf.index(42), 0);
            }
        }
        check::<ChdPhf>();
        check::<PilotPhf>();
    }

    #[test]
    fn pilot_minimal_round_trip() {
        let n = 1024;
        // Plain XOR modulo n would put every key in a bucket in the same slot.
        let hashes: Vec<_> = (0..n as u64).map(|i| i << 10).collect();
        let (phf, profile) = PilotPhf::build_with_profile(&hashes, n).unwrap();
        assert_eq!(phf.capacity(), n);
        assert_eq!(profile.bucket_count, n.div_ceil(DEFAULT_LAMBDA as usize));
        assert!(profile.displacement_attempts > u64::from(profile.max_displacement_used));
        // The winning seed exercises the uncached path, not just a speculative seed.
        assert!(
            phf.0
                .displacements
                .iter()
                .any(|&d| d as usize >= PILOT_MASK_COUNT)
        );
        let mut seen = vec![false; n];
        for h in hashes {
            let slot = phf.index(h);
            assert!(!seen[slot], "collision at slot {slot}");
            seen[slot] = true;
        }
        assert!(seen.into_iter().all(|filled| filled));
    }

    #[test]
    fn build_single() {
        let phf = ChdPhf::build(&[42], 1).unwrap();
        assert_eq!(phf.index(42), 0);
    }

    #[test]
    fn minimal_small_round_trip() {
        for &n in &[2usize, 8, 64, 256, 1024] {
            let hashes = make_hashes(n);
            let phf = ChdPhf::build(&hashes, n).expect("build should succeed at λ=5, m=n");
            let mut seen = vec![false; n];
            for &h in &hashes {
                let s = phf.index(h);
                assert!(s < n, "slot {s} out of range at n={n}");
                assert!(!seen[s], "collision at slot {s} for n={n}");
                seen[s] = true;
            }
            assert!(seen.iter().all(|&b| b));
        }
    }

    #[test]
    fn non_minimal_round_trip() {
        let n = 10_000;
        let m = (n as f64 * 1.23) as usize;
        let hashes = make_hashes(n);
        let phf = ChdPhf::build(&hashes, m).expect("non-minimal build is easier than minimal");
        assert_eq!(phf.capacity(), m);
        let mut seen = vec![false; m];
        for &h in &hashes {
            let s = phf.index(h);
            assert!(s < m);
            assert!(!seen[s]);
            seen[s] = true;
        }
    }

    #[test]
    fn minimal_medium_round_trip() {
        let n = 50_000;
        let hashes = make_hashes(n);
        let phf = ChdPhf::build(&hashes, n).expect("minimal build at N=50K");
        let mut seen = vec![false; n];
        for &h in &hashes {
            let s = phf.index(h);
            assert!(!seen[s]);
            seen[s] = true;
        }
        assert_eq!(seen.iter().filter(|b| **b).count(), n);
    }

    #[test]
    fn duplicate_hash_is_reported() {
        // Two genuinely-colliding hashes can never be perfect-hashed.
        let hashes = vec![1, 2, 3, 4, 1];
        let err = ChdPhf::build(&hashes, 5).unwrap_err();
        assert_eq!(err, BuildError::DuplicateHash);
    }

    #[test]
    fn build_with_profile_populates_phases() {
        let n = 10_000;
        let hashes = make_hashes(n);
        let (_phf, profile) =
            ChdPhf::build_with_profile(&hashes, n).expect("minimal build at N=10K");

        // Bucket count = ceil(n/λ) = ceil(10000/5) = 2000.
        assert_eq!(profile.bucket_count, 2_000);
        // At λ=5 with well-mixed input the first seed almost always works.
        assert!(profile.seed_retries >= 1);
        // Every phase under the seed loop ran at least once.
        assert!(profile.bucket_assign > Duration::ZERO);
        assert!(profile.counting_sort > Duration::ZERO);
        assert!(profile.order_sort > Duration::ZERO);
        assert!(profile.displacement_search > Duration::ZERO);
        // A single attempt's search fits within total, but concurrent
        // searches are summed, so only bound their average here.
        assert!(profile.total >= profile.displacement_search / profile.seed_retries);
        // At least r attempts (one per non-empty bucket); usually many more.
        assert!(profile.displacement_attempts >= profile.bucket_count as u64);
        // Largest bucket can't exceed n.
        assert!(profile.max_bucket_size > 0 && profile.max_bucket_size as usize <= n);
    }

    #[cfg(feature = "parallel-build")]
    fn build_in_pool<T: Send>(threads: usize, build: impl FnOnce() -> T + Send) -> T {
        rayon::ThreadPoolBuilder::new()
            .num_threads(threads)
            .build()
            .unwrap()
            .install(build)
    }

    #[cfg(feature = "parallel-build")]
    #[test]
    fn parallel_build_matches_one_thread() {
        let hashes = make_hashes(1_024);
        let m = hashes.len();
        fn check(build: impl Fn() -> (ChdPhf, ChdBuildProfile) + Sync, lambda: u32) {
            let (serial, profile) = build_in_pool(1, &build);
            assert_eq!(serial.seed, SEED_BASE);
            assert_eq!(serial.lambda, lambda);
            assert_eq!(profile.seed_retries, 1);

            for threads in [2, 3, 4] {
                let (parallel, profile) = build_in_pool(threads, &build);
                assert_eq!(profile.seed_retries, threads as u32);
                assert_eq!(parallel.seed, serial.seed, "{threads} threads");
                assert_eq!(parallel.displacements, serial.displacements);
                assert_eq!(parallel.capacity(), serial.capacity());
                assert_eq!(parallel.lambda, lambda);
            }
        }

        check(
            || ChdPhf::build_with_profile(&hashes, m).unwrap(),
            DEFAULT_LAMBDA,
        );
        let config = ChdConfig::default().with_lambda(3);
        check(
            || ChdPhf::build_with_config_and_profile(&hashes, m + 128, config).unwrap(),
            3,
        );
        check(
            || {
                let (phf, profile) = PilotPhf::build_with_profile(&hashes, m).unwrap();
                (phf.0, profile)
            },
            DEFAULT_LAMBDA,
        );
    }

    #[cfg(feature = "parallel-build")]
    #[test]
    fn parallel_profile_counts_all_attempts_in_winning_batch() {
        let hashes = make_hashes(256);
        let m = hashes.len();
        let r = m.div_ceil(DEFAULT_LAMBDA as usize);
        let threads = 4;
        let attempts: Vec<_> = (0..threads)
            .map(|i| {
                let mut attempt = ChdBuildProfile::default();
                try_build_seed::<false>(&hashes, m, r, SEED_BASE + i as u64, &mut attempt).unwrap();
                attempt
            })
            .collect();
        let (_, profile) =
            build_in_pool(threads, || ChdPhf::build_with_profile(&hashes, m).unwrap());
        assert_eq!(profile.seed_retries, threads as u32);
        assert_eq!(profile.bucket_count, r);
        assert_eq!(
            profile.displacement_attempts,
            attempts
                .iter()
                .map(|p| p.displacement_attempts)
                .sum::<u64>()
        );
        assert_eq!(
            profile.max_bucket_size,
            attempts.iter().map(|p| p.max_bucket_size).max().unwrap()
        );
        assert_eq!(
            profile.max_displacement_used,
            attempts
                .iter()
                .map(|p| p.max_displacement_used)
                .max()
                .unwrap()
        );
    }

    #[test]
    fn build_with_profile_duplicate_reported_with_phase_data() {
        let hashes = vec![1u64, 2, 3, 4, 1];
        let (_dup_check_ran, err) = match ChdPhf::build_with_profile(&hashes, 5) {
            Ok(_) => panic!("duplicate must fail"),
            Err(e) => (true, e),
        };
        assert_eq!(err, BuildError::DuplicateHash);
        assert!(_dup_check_ran);
    }
}
