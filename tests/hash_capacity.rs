use optimap::{
    GenericSet, MapType, OptiMap, OptiSet, SplitsiesSet, matrix_types::HighTag128_TombMap,
};
use std::cell::Cell;
use std::hash::{Hash, Hasher};
use std::ops::Range;

// Request enough room for colliding keys to spill past their home group.
const REQUESTED: usize = 32;
const DELETIONS: usize = 2;

thread_local! {
    static SURVIVOR_HASHES: Cell<usize> = const { Cell::new(0) };
}

#[derive(Clone, Eq, Ord, PartialEq, PartialOrd)]
struct Key(usize);

impl Hash for Key {
    fn hash<H: Hasher>(&self, state: &mut H) {
        if self.0 == 0 {
            SURVIVOR_HASHES.with(|count| count.set(count.get() + 1));
        }
        // Force displacement in the overflow table once the home group fills.
        state.write_u8(0);
    }
}

#[test]
fn same_size_cleanup_does_not_cross_a_policy_band() {
    for backend in [MapType::Tomb, MapType::Splitsies] {
        let policy = optimap::Policy::new()
            .band(0, backend)
            .band(REQUESTED + 1, MapType::Ipo);
        let mut map = OptiMap::with_policy_and_capacity(policy, REQUESTED);
        let limit = map.capacity();
        assert!(limit > REQUESTED);
        for id in 0..limit {
            map.insert(Key(id), id);
        }
        for id in 1..=DELETIONS {
            assert_eq!(map.remove(&Key(id)), Some(id));
        }
        assert_eq!(map.capacity(), map.len());
        if backend == MapType::Tomb {
            // The first new key can itself compact tombstones without growing.
            let mut insert = map.clone();
            insert.insert(Key(limit), limit);
            assert_eq!(insert.capacity(), limit);
            assert_eq!(insert.map_type(), backend);
        }
        map.reserve(DELETIONS);
        assert_eq!(map.capacity(), limit);
        assert_eq!(map.map_type(), backend);
        assert_eq!(map.get(&Key(0)), Some(&0));
    }
}

#[test]
fn exhausted_overflow_budget_keeps_the_allocation() {
    let mut map = optimap::SoaMap::with_capacity(REQUESTED);
    let mut set = optimap::UnorderedFlatSet::with_capacity(REQUESTED);
    let map_limit = map.capacity();
    let set_limit = set.capacity();
    for id in 0..map_limit {
        map.insert(Key(id), id);
    }
    for id in 0..set_limit {
        set.insert(Key(id));
    }
    map.retain(|_, _| false);
    set.retain(|_| false);
    assert_eq!((map.capacity(), set.capacity()), (0, 0));
    map.reserve(1);
    set.reserve(1);
    assert_eq!((map.capacity(), set.capacity()), (map_limit, set_limit));
}

macro_rules! capacity_cases {
    ($name:ident, $collection:ty, $new:expr, |$c:ident, $id:ident, $present:ident|
        $insert:expr, $remove:expr, $check:expr $(,)?) => {
        mod $name {
            use super::*;

            fn insert($c: &mut $collection, $id: usize) -> usize {
                SURVIVOR_HASHES.with(|count| count.set(0));
                assert!($insert);
                SURVIVOR_HASHES.with(Cell::get)
            }

            fn fill(c: &mut $collection, ids: Range<usize>) {
                for id in ids {
                    assert_eq!(insert(c, id), 0, "inserting key {id} rehashed the survivor");
                }
            }

            fn check_contents($c: &$collection, end: usize, deleted: usize) {
                assert_eq!($c.len(), end - deleted);
                for $id in 0..end {
                    let $present = !(1..=deleted).contains(&$id);
                    $check;
                }
            }

            fn churned() -> ($collection, usize) {
                // Calibrate on a separate table without trusting capacity().
                let mut probe = $new;
                insert(&mut probe, 0);
                let load = (1..=8 * REQUESTED)
                    .find(|&id| insert(&mut probe, id) != 0)
                    .expect("no rebuild observed in the calibration table");

                let mut $c = $new;
                insert(&mut $c, 0);
                fill(&mut $c, 1..load);
                for $id in 1..=DELETIONS {
                    assert!($remove);
                }
                ($c, load)
            }

            #[test]
            fn fresh_capacity() {
                let mut c = $new;
                let capacity = c.capacity();
                assert!(capacity >= REQUESTED);
                insert(&mut c, 0);
                fill(&mut c, 1..capacity);
                check_contents(&c, capacity, 0);
            }

            #[test]
            fn churned_capacity() {
                let (mut c, load) = churned();
                let headroom = c
                    .capacity()
                    .checked_sub(c.len())
                    .expect("capacity below len");
                fill(&mut c, load..load + headroom);
                check_contents(&c, load + headroom, DELETIONS);
            }

            #[test]
            fn fresh_reserve() {
                let mut c = $new;
                insert(&mut c, 0);
                let additional = c.capacity();
                let target = c.len() + additional;
                c.reserve(additional);
                assert!(c.capacity() >= target);
                fill(&mut c, 1..target);
                check_contents(&c, target, 0);
            }

            #[test]
            fn churned_reserve() {
                let (mut c, load) = churned();
                c.reserve(DELETIONS);
                assert!(c.capacity() >= load);
                fill(&mut c, load..load + DELETIONS);
                check_contents(&c, load + DELETIONS, DELETIONS);
            }
        }
    };
}

macro_rules! map_cases {
    ($name:ident, $backend:ident) => {
        capacity_cases!(
            $name,
            OptiMap<Key, usize>,
            OptiMap::with_type_and_capacity(MapType::$backend, REQUESTED),
            |c, id, present| c.insert(Key(id), id).is_none(),
            c.remove(&Key(id)) == Some(id),
            assert_eq!(c.get(&Key(id)), present.then_some(&id)),
        );
    };
}

macro_rules! set_cases {
    ($name:ident, $set:ty, $new:expr) => {
        capacity_cases!(
            $name,
            $set,
            $new,
            |c, id, present| c.insert(Key(id)),
            c.remove(&Key(id)),
            assert_eq!(c.contains(&Key(id)), present),
        );
    };
}

map_cases!(tomb_map, Tomb);
map_cases!(overflow_map, Splitsies);
map_cases!(ipo64_map, Ipo64);
set_cases!(
    legacy_set,
    optimap::UnorderedFlatSet<Key>,
    optimap::UnorderedFlatSet::with_capacity(REQUESTED)
);
set_cases!(
    tomb_opti_set,
    OptiSet<Key>,
    OptiSet::with_type_and_capacity(MapType::Tomb, REQUESTED)
);
set_cases!(
    overflow_opti_set,
    OptiSet<Key>,
    OptiSet::with_type_and_capacity(MapType::Splitsies, REQUESTED)
);

type TombSet = GenericSet<Key, HighTag128_TombMap<Key, ()>>;
set_cases!(tomb_generic_set, TombSet, TombSet::with_capacity(REQUESTED));
set_cases!(
    overflow_generic_set,
    SplitsiesSet<Key>,
    SplitsiesSet::with_capacity(REQUESTED)
);
