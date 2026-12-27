use optimap::{HashedMap, SoaMap, Splitsies, matrix_types::HighTag128_TombMap};
use std::cell::Cell;
use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::panic::{AssertUnwindSafe, catch_unwind, panic_any};
use std::rc::Rc;

const ENTRIES: usize = 32;
const DELETED: [usize; 2] = [2, 20];

struct Owner {
    id: usize,
    drops: Rc<Cell<usize>>,
}

impl PartialEq for Owner {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
    }
}

impl Eq for Owner {}

impl Hash for Owner {
    fn hash<H: Hasher>(&self, state: &mut H) {
        // Identical hashes force entries beyond the 16-slot home group.
        state.write_u8(0);
    }
}

impl Drop for Owner {
    fn drop(&mut self) {
        self.drops.set(self.drops.get() + 1);
    }
}

struct ConsumerPanic;

fn check_abandoned_iter<M>(unwind: bool)
where
    M: HashedMap<Owner, Owner> + IntoIterator<Item = (Owner, Owner)>,
{
    let key_drops: [_; ENTRIES] = std::array::from_fn(|_| Rc::new(Cell::new(0)));
    let value_drops: [_; ENTRIES] = std::array::from_fn(|_| Rc::new(Cell::new(0)));
    let mut map = M::with_capacity(ENTRIES);
    for id in 0..ENTRIES {
        let key = Owner {
            id,
            drops: key_drops[id].clone(),
        };
        let value = Owner {
            id: id + ENTRIES,
            drops: value_drops[id].clone(),
        };
        assert!(map.insert(key, value).is_none());
    }

    // Lookup-only keys use a separate ledger, not the inserted owners' counters.
    let lookup_drops = Rc::new(Cell::new(0));
    let lookup = |id| Owner {
        id,
        drops: lookup_drops.clone(),
    };
    for id in DELETED {
        let (key, value) = map.remove_entry(&lookup(id)).unwrap();
        assert_eq!((key.id, value.id), (id, id + ENTRIES));
        drop((key, value));
    }
    assert_eq!(map.len(), ENTRIES - DELETED.len());
    for id in 0..ENTRIES {
        let deleted = DELETED.contains(&id);
        assert_eq!(
            map.get(&lookup(id)).map(|value| value.id),
            (!deleted).then_some(id + ENTRIES)
        );
        assert_eq!(key_drops[id].get(), usize::from(deleted), "key {id}");
        assert_eq!(value_drops[id].get(), usize::from(deleted), "value {id}");
    }

    let mut yielded = None;
    let result = catch_unwind(AssertUnwindSafe(|| {
        let mut iter = map.into_iter();
        yielded = iter.next();
        if unwind {
            panic_any(ConsumerPanic);
        }
        drop(iter);
    }));
    if unwind {
        assert!(result.unwrap_err().is::<ConsumerPanic>());
    } else {
        result.unwrap();
    }

    let (key, value) = yielded.expect("a survivor should have been yielded");
    assert!(key.id < ENTRIES && !DELETED.contains(&key.id));
    assert_eq!(value.id, key.id + ENTRIES);
    for id in 0..ENTRIES {
        let expected = usize::from(id != key.id);
        assert_eq!(
            key_drops[id].get(),
            expected,
            "key {id} after iterator drop"
        );
        assert_eq!(
            value_drops[id].get(),
            expected,
            "value {id} after iterator drop"
        );
    }
    let id = key.id;
    drop((key, value));
    assert_eq!(key_drops[id].get(), 1, "yielded key {id}");
    assert_eq!(value_drops[id].get(), 1, "yielded value {id}");
}

macro_rules! owned_iter_cases {
    ($($name:ident: $map:ty),+ $(,)?) => {$(
        #[test]
        fn $name() {
            check_abandoned_iter::<$map>(false);
            check_abandoned_iter::<$map>(true);
        }
    )+};
}

owned_iter_cases! {
    splitsies: Splitsies<Owner, Owner>,
    tomb: HighTag128_TombMap<Owner, Owner>,
    soa: SoaMap<Owner, Owner>,
    std_hash_map: HashMap<Owner, Owner>,
}
