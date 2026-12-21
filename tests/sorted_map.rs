use optimap::{FlatBTree, SortedMap};
use std::collections::BTreeMap;
use std::ops::Bound::{Excluded, Included};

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
