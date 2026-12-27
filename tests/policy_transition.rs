use optimap::{MapType, OptiMap, Policy};
use std::cell::Cell;
use std::cmp::Ordering;
use std::hash::{Hash, Hasher};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::rc::Rc;

#[derive(Clone)]
struct Key {
    id: Rc<usize>,
    hashes_before_panic: Rc<Cell<Option<usize>>>,
}

impl PartialEq for Key {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
    }
}
impl Eq for Key {}
impl PartialOrd for Key {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for Key {
    fn cmp(&self, other: &Self) -> Ordering {
        self.id.cmp(&other.id)
    }
}
impl Hash for Key {
    fn hash<H: Hasher>(&self, state: &mut H) {
        if let Some(remaining) = self.hashes_before_panic.get() {
            assert!(remaining > 0, "injected destination hash panic");
            self.hashes_before_panic.set(Some(remaining - 1));
        }
        self.id.hash(state);
    }
}

fn assert_contents(
    map: &OptiMap<Key, Rc<usize>>,
    owners: &[(Rc<usize>, Rc<usize>)],
    expected_len: usize,
) {
    assert_eq!(map.len(), expected_len);
    let mut seen = vec![false; owners.len()];
    for (key, value) in map.iter() {
        let id = *key.id;
        assert!(!seen[id], "duplicate key {id}");
        seen[id] = true;
        assert!(Rc::ptr_eq(&key.id, &owners[id].0));
        assert!(Rc::ptr_eq(value, &owners[id].1));
    }
    assert_eq!(
        seen.iter().filter(|&&present| present).count(),
        expected_len
    );
    for ((key, value), present) in owners.iter().zip(seen) {
        let count = 1 + usize::from(present);
        assert_eq!(Rc::strong_count(value), count);
        if map.map_type() != MapType::FlatBTree {
            assert_eq!(Rc::strong_count(key), count);
        }
    }
}

fn exercise_crossings(unwind: bool) {
    let owners: Vec<_> = (0..64).map(|id| (Rc::new(id), Rc::new(id * 7))).collect();
    let hashes_before_panic = Rc::new(Cell::new(None));
    let policy = Policy::pinned(MapType::Splitsies)
        .band(256, MapType::FlatBTree)
        .band(2048, MapType::Tomb);
    let mut map = OptiMap::with_policy_and_capacity(policy, owners.len());
    for (id, value) in &owners {
        let key = Key {
            id: id.clone(),
            hashes_before_panic: hashes_before_panic.clone(),
        };
        assert!(map.insert(key, value.clone()).is_none());
    }
    assert_eq!(map.map_type(), MapType::Splitsies);
    assert_contents(&map, &owners, owners.len());

    map.reserve(512);
    assert_eq!(map.map_type(), MapType::FlatBTree);
    assert_contents(&map, &owners, owners.len());
    // The source must have internal separator keys for the ownership check.
    assert!(owners.iter().any(|(key, _)| Rc::strong_count(key) > 2));

    let expected_len = if unwind {
        hashes_before_panic.set(Some(7));
        let err = catch_unwind(AssertUnwindSafe(|| map.reserve(4096))).unwrap_err();
        assert_eq!(
            err.downcast_ref::<&str>(),
            Some(&"injected destination hash panic")
        );
        7
    } else {
        map.reserve(4096);
        owners.len()
    };
    assert_eq!(map.map_type(), MapType::Tomb);
    assert_contents(&map, &owners, expected_len);
    drop(map);
    for (key, value) in owners {
        assert_eq!(Rc::strong_count(&key), 1);
        assert_eq!(Rc::strong_count(&value), 1);
    }
}

#[test]
fn reserve_crossings_move_owned_entries() {
    exercise_crossings(false);
}

#[test]
fn reserve_crossing_cleans_up_after_insertion_panics() {
    exercise_crossings(true);
}
