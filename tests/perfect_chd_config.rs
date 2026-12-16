use foldhash::fast::FixedState;
use optimap::{ChdConfig, PerfectMap};
use std::collections::HashMap;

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
