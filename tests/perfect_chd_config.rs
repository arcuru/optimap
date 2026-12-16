use foldhash::fast::FixedState;
use optimap::{BuildError, ChdConfig, PerfectMap};
use std::collections::HashMap;
use std::hash::{BuildHasherDefault, Hasher};

#[test]
fn configured_chd_map_matches_std() {
    // Not divisible by any supported λ: exercise the bucket-count rounding.
    let n = 1027usize;
    let entries: Vec<_> = (0..n as u64)
        .map(|key| (key, key.wrapping_mul(31)))
        .collect();
    let expected: HashMap<_, _> = entries.iter().copied().collect();

    for lambda in 3..=7 {
        let map = PerfectMap::from_entries_with_chd_config(
            entries.iter().copied(),
            FixedState::with_seed(1),
            ChdConfig::default().with_lambda(lambda),
        )
        .unwrap_or_else(|err| panic!("λ={lambda}: {err}"));
        assert_eq!(map.len(), expected.len());
        for key in 0..(2 * n) as u64 {
            assert_eq!(map.get(&key), expected.get(&key), "λ={lambda}, key={key}");
        }
        assert_eq!(
            map.iter().map(|(&k, &v)| (k, v)).collect::<HashMap<_, _>>(),
            expected
        );
        let r = n.div_ceil(lambda as usize);
        assert_eq!(
            map.phf_bits_per_key(),
            (32 * r + 64) as f64 / (r * lambda as usize) as f64,
            "λ={lambda}"
        );
    }
}

#[test]
fn configured_chd_map_matches_std_for_borrowed_strings() {
    let entries: Vec<_> = [
        "alpha", "alphabet", "bravo", "café", "caféine", "delta", "echo", "",
    ]
    .into_iter()
    .enumerate()
    .map(|(value, key)| (key.to_owned(), value))
    .collect();
    let expected: HashMap<_, _> = entries.iter().cloned().collect();
    // Include same-length near misses ("alphb" and "cafè"), not just prefixes.
    let misses = ["alphb", "cafè", "alph", "alphabets", "missing"];

    for lambda in 3..=7 {
        let map = PerfectMap::from_entries_with_chd_config(
            entries.iter().cloned(),
            FixedState::with_seed(1),
            ChdConfig::default().with_lambda(lambda),
        )
        .unwrap_or_else(|err| panic!("λ={lambda}: {err}"));
        assert_eq!(map.len(), expected.len(), "λ={lambda}");
        for key in entries.iter().map(|(key, _)| key.as_str()).chain(misses) {
            assert_eq!(map.get(key), expected.get(key), "λ={lambda}, key={key:?}");
        }
    }
}

#[derive(Default)]
struct ConstantHasher;

impl Hasher for ConstantHasher {
    fn finish(&self) -> u64 {
        0
    }

    fn write(&mut self, _bytes: &[u8]) {}
}

#[test]
fn configured_chd_map_rejects_distinct_keys_with_equal_hashes() {
    let result = PerfectMap::from_entries_with_chd_config(
        [("alpha", 1), ("beta", 2)],
        BuildHasherDefault::<ConstantHasher>::default(),
        ChdConfig::default().with_lambda(3),
    );
    assert_eq!(result.err(), Some(BuildError::DuplicateHash));
}

#[test]
fn configured_chd_map_rejects_repeated_keys() {
    let result = PerfectMap::from_entries_with_chd_config(
        [("alpha", 1), ("alpha", 2)],
        FixedState::with_seed(1),
        ChdConfig::default().with_lambda(3),
    );
    assert_eq!(result.err(), Some(BuildError::DuplicateHash));
}
