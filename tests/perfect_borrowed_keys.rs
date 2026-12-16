use std::collections::HashMap;
use std::hash::{BuildHasher, BuildHasherDefault, DefaultHasher};

use optimap::{PerfectHashFunction, PerfectMap, PerfectSet, PilotPhf};

type Key = [u8; 32];
type Entries = [(Key, i32); 4];

#[test]
fn fixed_width_keys_match_std_for_borrowed_slices() {
    let entries = fixed_width_entries();
    let map = PerfectMap::from_iter_perfect(entries).unwrap();
    let set = PerfectSet::from_iter_perfect(entries.map(|(key, _)| key)).unwrap();
    check_borrowed_slices(entries, &map, &set);
}

#[test]
fn pilot_fixed_width_keys_match_std_for_borrowed_slices() {
    let entries = fixed_width_entries();
    let hasher = BuildHasherDefault::<DefaultHasher>::default();
    let map = PerfectMap::<_, _, PilotPhf, _>::from_entries(entries, hasher.clone()).unwrap();
    let set = PerfectSet::<_, PilotPhf, _>::from_keys(entries.map(|(key, _)| key), hasher).unwrap();
    check_borrowed_slices(entries, &map, &set);
}

fn fixed_width_entries() -> Entries {
    [(1, 10), (2, 20), (3, 30), (4, 40)].map(|(suffix, value)| {
        let mut key = [b'x'; 32];
        key[8] = 0;
        key[16] = 0xff;
        key[31] = suffix;
        (key, value)
    })
}

fn check_borrowed_slices<P: PerfectHashFunction, S: BuildHasher>(
    entries: Entries,
    map: &PerfectMap<Key, i32, P, S>,
    set: &PerfectSet<Key, P, S>,
) {
    let std_map: HashMap<_, _> = entries.into_iter().collect();

    for (key, _) in &entries {
        let mut one_byte_miss = *key;
        one_byte_miss[31] ^= 0x80;
        let mut longer_miss = [0; 33];
        longer_miss[..32].copy_from_slice(key);

        for query in [key.as_slice(), &one_byte_miss, &key[..31], &longer_miss] {
            assert_eq!(map.get(query), std_map.get(query), "query={query:?}");
            assert_eq!(
                map.contains_key(query),
                std_map.contains_key(query),
                "query={query:?}"
            );
            assert_eq!(
                set.get(query),
                std_map.get_key_value(query).map(|(key, _)| key),
                "query={query:?}"
            );
            assert_eq!(
                set.contains(query),
                std_map.contains_key(query),
                "query={query:?}"
            );
        }
    }
}
