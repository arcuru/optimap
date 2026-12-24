use optimap::{Entry, MapType, OptiMap, Policy, VacantEntry};
use std::collections::HashMap;

#[test]
fn entry_insertion_matches_insert_at_policy_growth() {
    const THRESHOLD: usize = 32;
    let policy = Policy::new()
        .band(0, MapType::Splitsies)
        .band(THRESHOLD, MapType::Ipo);

    #[derive(Debug)]
    enum Mode {
        Direct,
        OrInsert,
        OrInsertWith,
        OrInsertWithKey,
        OrDefault,
    }

    use Mode::*;
    for mode in [Direct, OrInsert, OrInsertWith, OrInsertWithKey, OrDefault] {
        let mut map = OptiMap::with_policy_and_capacity(policy.clone(), 1);
        let mut control = OptiMap::with_policy_and_capacity(policy.clone(), 1);
        let mut expected = HashMap::new();
        assert!((1..THRESHOLD).contains(&map.capacity()));

        for key in 0..=THRESHOLD {
            let value = match mode {
                Direct => {
                    let Entry::Vacant(entry) = map.entry(key) else {
                        panic!("expected a vacant entry");
                    };
                    assert_eq!(entry.key(), &key);
                    entry.insert(key)
                }
                OrInsert => map.entry(key).or_insert(key),
                OrInsertWith => map.entry(key).or_insert_with(|| key),
                OrInsertWithKey => map.entry(key).or_insert_with_key(|k| *k),
                OrDefault => map.entry(key).or_default(),
            };
            assert_eq!(*value, if matches!(mode, OrDefault) { 0 } else { key });
            *value = key + 1;
            expected.insert(key, key + 1);

            let before = control.capacity();
            assert_eq!(control.insert(key, key + 1), None);
            assert_eq!(map.map_type(), control.map_type(), "{mode:?} at key {key}");
            assert_eq!(map.capacity(), control.capacity(), "{mode:?} at key {key}");
            assert_eq!(
                map.iter().map(|(&k, &v)| (k, v)).collect::<HashMap<_, _>>(),
                expected,
                "{mode:?} at key {key}"
            );
            if before < THRESHOLD && control.capacity() >= THRESHOLD {
                assert_eq!(map.map_type(), MapType::Ipo);
                break;
            }
        }
        assert_eq!(
            control.map_type(),
            MapType::Ipo,
            "{mode:?} never crossed the threshold"
        );
    }
}

#[test]
fn entry_without_insertion_does_not_grow() {
    const THRESHOLD: usize = 32;
    let policy = Policy::new()
        .band(0, MapType::Splitsies)
        .band(THRESHOLD, MapType::Ipo);
    let mut map = OptiMap::with_policy(policy);
    assert!(map.capacity() < THRESHOLD);
    // Probe without inserting, from the empty map through the band-crossing vacancy.
    for key in 0..=THRESHOLD {
        let before = (map.capacity(), map.map_type());
        {
            let entry = map.entry(key);
            assert_eq!(entry.key(), &key);
        }
        let Entry::Vacant(entry) = map.entry(key) else {
            panic!("expected a vacant entry");
        };
        assert_eq!(entry.into_key(), key);
        assert_eq!(map.len(), key);
        assert_eq!((map.capacity(), map.map_type()), before);

        if key != 0 {
            let value = map
                .entry(0)
                .and_modify(|v| *v += 1)
                .or_insert_with(|| panic!("occupied entry evaluated its default"));
            assert_eq!(*value, key);
            assert_eq!(
                *map.entry(0)
                    .or_insert_with_key(|_| panic!("occupied entry evaluated its keyed default")),
                key
            );
            assert_eq!((map.capacity(), map.map_type()), before);
        }

        assert_eq!(map.insert(key, key), None);
        if map.capacity() >= THRESHOLD {
            assert_eq!(map.map_type(), MapType::Ipo);
            return;
        }
    }
    panic!("insert never crossed the threshold");
}

#[test]
fn pinned_entry_stays_backend_backed_when_it_grows() {
    let mut map = OptiMap::splitsies();
    map.insert(0, 0);
    let capacity = map.capacity();
    for key in 1..=64 {
        let Entry::Vacant(entry @ VacantEntry::Splitsies(_)) = map.entry(key) else {
            panic!("expected a backend-backed pinned vacancy");
        };
        *entry.insert(key) += 1;
        assert_eq!(map.get(&key), Some(&(key + 1)));
        if map.capacity() > capacity {
            assert_eq!(map.map_type(), MapType::Splitsies);
            return;
        }
    }
    panic!("pinned entry insertion never grew");
}
