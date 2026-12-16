//! Static approximate membership over caller-supplied `u64` hashes.
//!
//! The Graf–Lemire 3-wise binary fuse layout places each hash in three
//! consecutive segments. Construction peels the resulting hypergraph and
//! assigns one byte per vertex so that the three bytes XOR to the hash's
//! fingerprint.
//!
//! # Filtering queries to a keyless map
//!
//! A negative skips the map lookup. A false positive returns an arbitrary
//! stored value, so use [`crate::PerfectMap`] instead if misses must be exact.
//!
//! ```
//! use optimap::{BinaryFuse8, PerfectMapUnchecked};
//!
//! // The keys here are already u64 hashes. For other keys, use the same
//! // hash builder for filter construction and every filter query.
//! let entries = [(17_u64, "red"), (29, "blue")];
//! let filter = BinaryFuse8::build(&entries.map(|(hash, _)| hash)).unwrap();
//! let map = PerfectMapUnchecked::<u64, &str>::from_iter_perfect(entries).unwrap();
//! let lookup = |hash| filter.contains(hash).then(|| *map.get_unchecked(&hash));
//! assert_eq!(lookup(29), Some("blue"));
//! ```

#[cfg(test)]
mod tests;

use crate::perfect::util::{has_duplicate, mix};
use std::fmt;

const BUILD_ATTEMPTS: usize = 32;
const MIN_SLOTS: usize = 32;
const MAX_SEGMENT_SHIFT: u32 = 18;

/// Failure to construct a [`BinaryFuse8`].
#[derive(Debug, Eq, PartialEq)]
pub enum BuildError {
    /// The input contains the same hash more than once.
    DuplicateHash,
    /// No seed in the attempt budget yielded a fully peelable layout.
    Exhausted,
}

impl fmt::Display for BuildError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::DuplicateHash => "duplicate input hash",
            Self::Exhausted => "binary fuse filter exhausted its construction attempts",
        })
    }
}

impl std::error::Error for BuildError {}

/// A static binary fuse filter with eight-bit fingerprints.
///
/// Every hash passed to a successful build is reported present. Other hashes
/// may be reported present too (approximately one in 256 for random queries).
#[derive(Debug)]
pub struct BinaryFuse8 {
    seed: u64,
    key_count: usize,
    segment_len: usize,
    start_len: usize,
    fingerprints: Box<[u8]>,
}

impl BinaryFuse8 {
    /// Build from distinct hashes, using up to 32 deterministic seed attempts.
    /// An empty input builds a filter that always reports absence.
    pub fn build(hashes: &[u64]) -> Result<Self, BuildError> {
        Self::build_with_attempts(hashes, BUILD_ATTEMPTS)
    }

    fn build_with_attempts(hashes: &[u64], attempts: usize) -> Result<Self, BuildError> {
        let mut filter = Self {
            seed: 0,
            key_count: hashes.len(),
            segment_len: 0,
            start_len: 0,
            fingerprints: Box::default(),
        };
        if hashes.is_empty() {
            return Ok(filter);
        }
        if has_duplicate(hashes) {
            return Err(BuildError::DuplicateHash);
        }

        // Reference 3-wise sizing. Use a larger minimum payload for tiny
        // sets, where rounding otherwise leaves very few distinct triples.
        let n = hashes.len() as f64;
        let log_n = n.ln();
        let segment_shift = (log_n / 3.33_f64.ln() + 2.25) as u32;
        filter.segment_len = 1 << segment_shift.min(MAX_SEGMENT_SHIFT);
        let size_factor = (0.875 + 0.25 * 1e6_f64.ln() / log_n.max(2.0_f64.ln())).max(1.125);
        let capacity = ((n * size_factor).round() as usize).max(MIN_SLOTS);
        let segments = capacity.div_ceil(filter.segment_len).max(3);
        filter.start_len = (segments - 2) * filter.segment_len;

        for attempt in 0..attempts {
            filter.seed = (attempt as u64 + 1).wrapping_mul(0x9e37_79b9_7f4a_7c15);
            if let Some(fingerprints) = filter.try_build(hashes) {
                filter.fingerprints = fingerprints;
                return Ok(filter);
            }
        }
        Err(BuildError::Exhausted)
    }

    /// Check whether `hash` may be present. A negative result is definitive.
    #[inline]
    pub fn contains(&self, hash: u64) -> bool {
        if self.fingerprints.is_empty() {
            return false;
        }
        let hash = mix(hash, self.seed);
        let [a, b, c] = self.positions(hash);
        self.fingerprints[a] ^ self.fingerprints[b] ^ self.fingerprints[c] == fingerprint(hash)
    }

    /// Fingerprint payload bits per input key, excluding metadata. Returns
    /// zero for an empty filter.
    pub fn bits_per_key(&self) -> f64 {
        if self.key_count == 0 {
            0.0
        } else {
            8.0 * self.fingerprints.len() as f64 / self.key_count as f64
        }
    }

    #[inline]
    fn positions(&self, hash: u64) -> [usize; 3] {
        // Multiply-high maps the hash into the start region, which excludes
        // the last two segments. XOR changes only the in-segment offsets.
        let base = ((u128::from(hash) * self.start_len as u128) >> 64) as usize;
        let mask = self.segment_len - 1;
        [
            base,
            (base + self.segment_len) ^ ((hash >> MAX_SEGMENT_SHIFT) as usize & mask),
            (base + 2 * self.segment_len) ^ (hash as usize & mask),
        ]
    }

    fn try_build(&self, hashes: &[u64]) -> Option<Box<[u8]>> {
        let slots = self.start_len + 2 * self.segment_len;
        let mut degrees = vec![0_usize; slots];
        let mut hashes_xor = vec![0_u64; slots];
        for &hash in hashes {
            let hash = mix(hash, self.seed);
            for slot in self.positions(hash) {
                degrees[slot] += 1;
                hashes_xor[slot] ^= hash;
            }
        }

        let mut pending = Vec::new();
        for (slot, &degree) in degrees.iter().enumerate() {
            if degree == 1 {
                pending.push(slot);
            }
        }
        let mut peeled = Vec::with_capacity(hashes.len());
        while let Some(slot) = pending.pop() {
            // Another vertex may already have removed this edge. At degree
            // one, the XOR still holds exactly the remaining edge's hash.
            if degrees[slot] != 1 {
                continue;
            }
            let hash = hashes_xor[slot];
            peeled.push((slot, hash));
            for neighbor in self.positions(hash) {
                degrees[neighbor] -= 1;
                hashes_xor[neighbor] ^= hash;
                if degrees[neighbor] == 1 {
                    pending.push(neighbor);
                }
            }
        }
        if peeled.len() != hashes.len() {
            return None;
        }

        let mut fingerprints = vec![0; slots].into_boxed_slice();
        for (slot, hash) in peeled.into_iter().rev() {
            // The peel vertex was absent from all later-peeled edges, so its
            // byte is still zero and assigning it cannot disturb those edges.
            let [a, b, c] = self.positions(hash);
            fingerprints[slot] =
                fingerprint(hash) ^ fingerprints[a] ^ fingerprints[b] ^ fingerprints[c];
        }
        Some(fingerprints)
    }
}

#[inline]
fn fingerprint(hash: u64) -> u8 {
    (hash ^ (hash >> 32)) as u8
}
