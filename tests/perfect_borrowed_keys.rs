use std::collections::{HashMap, HashSet};

use optimap::{PerfectMap, PerfectSet};

#[test]
fn fixed_width_keys_match_std_for_borrowed_slices() {
    let keys = [1, 2, 3, 4].map(|suffix| {
        let mut key = [b'x'; 32];
        key[8] = 0;
        key[16] = 0xff;
        key[31] = suffix;
        key
    });
    let entries = keys.into_iter().zip([10, 20, 30, 40]);
    let map = PerfectMap::from_iter_perfect(entries.clone()).unwrap();
    let set = PerfectSet::from_iter_perfect(keys).unwrap();
    let std_map: HashMap<_, _> = entries.collect();
    let std_set: HashSet<_> = keys.into_iter().collect();

    for key in &keys {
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
            assert_eq!(set.get(query), std_set.get(query), "query={query:?}");
            assert_eq!(
                set.contains(query),
                std_set.contains(query),
                "query={query:?}"
            );
        }
    }
}
