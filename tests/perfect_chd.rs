use optimap::{ChdPhf, PerfectMap};
use std::collections::HashMap;
use std::hash::{BuildHasherDefault, DefaultHasher};

#[test]
fn chd_matches_std_and_preserves_slot_order() {
    let entries = (0..1024u64).map(|i| (2 * i, i + 1));
    let reference: HashMap<_, _> = entries.clone().collect();
    let build = || {
        let map = PerfectMap::<_, _, ChdPhf, BuildHasherDefault<DefaultHasher>>::from_entries(
            entries.clone(),
            BuildHasherDefault::default(),
        )
        .unwrap();
        for key in 0..2048 {
            assert_eq!(map.get(&key), reference.get(&key));
        }
        map.iter().map(|(k, v)| (*k, *v)).collect::<Vec<_>>()
    };

    #[cfg(feature = "parallel-build")]
    {
        let in_pool = |threads| {
            rayon::ThreadPoolBuilder::new()
                .num_threads(threads)
                .build()
                .unwrap()
                .install(build)
        };
        assert_eq!(in_pool(1), in_pool(4));
    }
    #[cfg(not(feature = "parallel-build"))]
    assert_eq!(build(), build());
}
