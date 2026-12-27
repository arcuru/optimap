use optimap::{FlatBTree, SortedMap};
use std::collections::BTreeMap;
use std::ops::Bound::{Excluded, Included};

#[test]
fn flat_btree_mixed_layout_splits() {
    fn check<K: Ord + Clone, V: Eq + std::fmt::Debug>(key: fn(u8) -> K, value: fn(u8) -> V) {
        let mut tree = FlatBTree::new();
        for i in (0..96).rev() {
            tree.insert(key(i), value(i));
            assert_eq!(tree.last_key_value().unwrap().1, &value(95));
        }
        for i in 0..96 {
            assert_eq!(tree.get(&key(i)), Some(&value(i)));
        }
        assert!(tree.into_values().eq((0..96).map(value)));
    }

    check(u8::from, u64::from);
    check(u64::from, u128::from);
    check(u128::from, u8::from);
    check(|i| [i; 3], u64::from);
}

fn assert_entries(map: &impl SortedMap<String, i32>, expected: &[(&str, i32)]) {
    assert_eq!(map.len(), expected.len());
    let entries: Vec<_> = map.iter_sorted().map(|(k, v)| (k.as_str(), *v)).collect();
    assert_eq!(entries, expected);
}

fn test_borrowed_range_split_and_append<M: SortedMap<String, i32>>() {
    let cases = [
        (
            "charlie",
            [("alpha", 1)].as_slice(),
            [("charlie", 3), ("golf", 7), ("india", 9)].as_slice(),
        ),
        (
            "delta",
            [("alpha", 1), ("charlie", 3)].as_slice(),
            [("golf", 7), ("india", 9)].as_slice(),
        ),
    ];

    for (pivot, expected_left, expected_right) in cases {
        let mut left = M::new();
        for (key, value) in [("golf", 7), ("alpha", 1), ("india", 9), ("charlie", 3)] {
            left.insert(key.to_owned(), value);
        }

        let range: Vec<_> = left
            .range::<str, _>((Included("charlie"), Excluded("india")))
            .map(|(k, v)| (k.as_str(), *v))
            .collect();
        assert_eq!(range, [("charlie", 3), ("golf", 7)]);
        let range: Vec<_> = left
            .range::<str, _>((Excluded("charlie"), Included("india")))
            .map(|(k, v)| (k.as_str(), *v))
            .collect();
        assert_eq!(range, [("golf", 7), ("india", 9)]);

        let mut right = left.split_off::<str>(pivot);
        assert_entries(&left, expected_left);
        assert_entries(&right, expected_right);

        right.insert("alpha".to_owned(), 10);
        right.insert("echo".to_owned(), 5);
        left.append(&mut right);
        assert_entries(
            &left,
            &[
                ("alpha", 10),
                ("charlie", 3),
                ("echo", 5),
                ("golf", 7),
                ("india", 9),
            ],
        );
        assert_entries(&right, &[]);
    }
}

#[test]
fn flat_btree_borrowed_range_split_and_append() {
    test_borrowed_range_split_and_append::<FlatBTree<String, i32>>();
}

#[test]
fn std_btree_borrowed_range_split_and_append() {
    test_borrowed_range_split_and_append::<BTreeMap<String, i32>>();
}

#[test]
fn flat_btree_split_and_append_after_sparse_retain() {
    const END: u64 = 1_200;
    const GAP_KEY: u64 = 360;

    let assert_matches =
        |actual: &FlatBTree<u64, u64>, expected: &BTreeMap<u64, u64>, pivot, stage| {
            assert_eq!(actual.len(), expected.len(), "pivot {pivot}: {stage} len");
            assert!(
                actual.iter().eq(expected.iter()),
                "pivot {pivot}: {stage} ordered contents"
            );
            assert_eq!(
                actual.first_key_value(),
                expected.first_key_value(),
                "pivot {pivot}: {stage} first"
            );
            assert_eq!(
                actual.last_key_value(),
                expected.last_key_value(),
                "pivot {pivot}: {stage} last"
            );
            for key in 0..END {
                assert_eq!(
                    actual.get(&key),
                    expected.get(&key),
                    "pivot {pivot}: {stage} lookup {key}"
                );
            }
        };

    for pivot in [
        75, 150, 209, 210, GAP_KEY, 539, 540, 600, 800, 990, 1049, 1050, 1125,
    ] {
        // Bulk loading 1,200 u64 pairs packs 80 leaves under multiple internal
        // nodes. Retain keeps three islands, emptying entire runs at both ends
        // and across internal-node boundaries.
        let pairs = (0..END).map(|key| (key, key * 7 + 1));
        let mut left = FlatBTree::from_sorted_iter(pairs.clone());
        let mut expected_left: BTreeMap<_, _> = pairs.collect();
        let keep = |key: &u64, _: &mut u64| {
            (150..210).contains(key) || (540..600).contains(key) || (990..1050).contains(key)
        };
        left.retain(keep);
        expected_left.retain(keep);
        assert_matches(&left, &expected_left, pivot, "after retain");

        let mut right = left.split_off(&pivot);
        let mut expected_right = expected_left.split_off(&pivot);
        assert_matches(&left, &expected_left, pivot, "split left");
        assert_matches(&right, &expected_right, pivot, "split right");

        left.append(&mut right);
        expected_left.append(&mut expected_right);
        assert_matches(&left, &expected_left, pivot, "rejoined");
        assert!(right.is_empty(), "pivot {pivot}: append donor not empty");

        assert_eq!(
            left.insert(GAP_KEY, END * 7 + 1),
            expected_left.insert(GAP_KEY, END * 7 + 1),
            "pivot {pivot}: gap insert"
        );
        assert_matches(&left, &expected_left, pivot, "after gap insert");
    }
}
