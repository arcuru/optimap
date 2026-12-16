use super::{BinaryFuse8, BuildError};
use proptest::prelude::*;

proptest! {
    #[test]
    fn no_false_negatives(hashes in prop::collection::btree_set(any::<u64>(), 0..2048)) {
        let hashes: Vec<_> = hashes.into_iter().collect();
        let filter = BinaryFuse8::build(&hashes).unwrap();
        for hash in hashes {
            prop_assert!(filter.contains(hash));
        }
    }
}

#[test]
fn tiny_sets_and_duplicates() {
    let empty = BinaryFuse8::build(&[]).unwrap();
    assert_eq!(empty.bits_per_key(), 0.0);
    assert!(!(0..256).any(|h| empty.contains(h)));
    let hashes = [0, u64::MAX, 1, 2, 3, 4, 5, 6];
    for n in 1..=hashes.len() {
        let filter = BinaryFuse8::build(&hashes[..n]).unwrap();
        assert!(hashes[..n].iter().all(|&h| filter.contains(h)));
    }
    assert_eq!(
        BinaryFuse8::build(&[0, 42, 0]).unwrap_err(),
        BuildError::DuplicateHash
    );
}

#[test]
fn retries_after_an_unpeelable_first_seed() {
    // Find a real collision rather than depending on a particular seed constant.
    let hashes = (0..1024)
        .map(|start| (start..start + 32).collect::<Vec<_>>())
        .find(|hashes| {
            matches!(
                BinaryFuse8::build_with_attempts(hashes, 1),
                Err(BuildError::Exhausted)
            )
        })
        .expect("expected at least one unpeelable graph");
    let filter = BinaryFuse8::build(&hashes).unwrap();
    assert!(hashes.iter().all(|&h| filter.contains(h)));
}

#[test]
fn fixed_seed_false_positive_rate() {
    // mix is bijective (odd multiplies, xor shifts), so these ranges stay disjoint.
    let hash = |i| crate::perfect::util::mix(i, 0xf05e_2022);
    let hashes: Vec<_> = (0..100_000).map(hash).collect();
    let filter = BinaryFuse8::build(&hashes).unwrap();
    assert!(hashes.iter().all(|&h| filter.contains(h)));
    let positives = (100_000..1_100_000)
        .map(hash)
        .filter(|&h| filter.contains(h))
        .count();
    let bits = filter.bits_per_key();
    println!("{positives}/1000000 false positives; {bits} payload bits/key");
    // Expected 3906 positives, standard deviation about 62 for independent trials.
    assert!((3500..=4300).contains(&positives), "{positives}");
    assert!((8.0..=10.0).contains(&bits), "{bits}");
}
