//! Exercise FlatBTree's hash-dispatched compatibility path without an ordered query.

use optimap::{FlatBTree, HashedMap};
use std::{borrow::Borrow, cmp::Ordering};

#[derive(Clone, Debug, Eq, Hash, PartialEq)]
struct Query(u32);

#[derive(Clone, Debug, Eq, Hash, PartialEq)]
struct Key {
    query: Query,
}

impl Ord for Key {
    fn cmp(&self, other: &Self) -> Ordering {
        self.query.0.cmp(&other.query.0)
    }
}

impl PartialOrd for Key {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Borrow<Query> for Key {
    fn borrow(&self) -> &Query {
        &self.query
    }
}

fn multi_leaf_map() -> FlatBTree<Key, u32> {
    let mut map = FlatBTree::new();
    // A leaf holds only 30 of these pairs. Insert in reverse sorted order.
    for id in (0..256).step_by(2).rev() {
        assert_eq!(
            HashedMap::insert(&mut map, Key { query: Query(id) }, id * 10),
            None
        );
    }
    assert_eq!(HashedMap::len(&map), 128);
    map
}

#[test]
fn borrowed_lookup_without_ord() {
    let map = multi_leaf_map();
    let late = Query(254);
    let missing = Query(253);

    assert_eq!(HashedMap::get(&map, &late), Some(&2540));
    let (stored_key, value) = HashedMap::get_key_value(&map, &late).unwrap();
    assert_eq!((&stored_key.query, *value), (&late, 2540));
    assert_eq!(HashedMap::get(&map, &missing), None);
    assert_eq!(HashedMap::get_key_value(&map, &missing), None);
}

#[test]
fn borrowed_mutation_and_removal_without_ord() {
    let mut map = multi_leaf_map();
    let kept = Query(254);
    let removed = Query(250);
    let removed_entry = Query(252);
    let missing = Query(253);

    assert_eq!(HashedMap::get_mut(&mut map, &missing), None);
    *HashedMap::get_mut(&mut map, &kept).unwrap() = 999;
    assert_eq!(HashedMap::get(&map, &kept), Some(&999));

    assert_eq!(HashedMap::remove(&mut map, &removed), Some(2500));
    assert_eq!(HashedMap::len(&map), 127);
    assert_eq!(
        HashedMap::remove_entry(&mut map, &removed_entry),
        Some((Key { query: Query(252) }, 2520))
    );
    for query in [&removed, &removed_entry, &missing] {
        assert_eq!(HashedMap::get(&map, query), None);
        assert_eq!(HashedMap::remove(&mut map, query), None);
        assert_eq!(HashedMap::remove_entry(&mut map, query), None);
    }
    assert_eq!(HashedMap::len(&map), 126);

    let expected = (0..250)
        .step_by(2)
        .map(|id| (id, id * 10))
        .chain([(254, 999)]);
    let actual: Vec<_> = HashedMap::iter(&map)
        .map(|(key, value)| (key.query.0, *value))
        .collect();
    assert_eq!(actual, expected.collect::<Vec<_>>());
}
