//! Deterministic minimal PHF comparison, no timings.
//! Run `cargo run --release --example profile_pilot` with default features.

use optimap::{ChdPhf, PerfectHashFunction, PilotPhf};

#[path = "../benches/bench_helpers.rs"]
mod bench_helpers;
use bench_helpers::Sfc64;

fn main() {
    if cfg!(feature = "parallel-build") {
        panic!("profile_pilot requires sequential builds to compare per-seed work");
    }
    println!(
        "n,seed,chd_attempts,pilot_attempts,chd_max,pilot_max,chd_seeds,pilot_seeds,chd_bpk,pilot_bpk"
    );
    for n in [10_000, 100_000, 1_000_000] {
        for seed in [1, 2, 3] {
            let mut rng = Sfc64::new(seed);
            let hashes: Vec<_> = (0..n).map(|_| rng.next_u64()).collect();
            let (chd, c) = ChdPhf::build_with_profile(&hashes, n).unwrap();
            let (pilot, p) = PilotPhf::build_with_profile(&hashes, n).unwrap();
            let mut seen = vec![false; n];
            for h in hashes {
                let slot = pilot.index(h);
                assert!(!seen[slot]);
                seen[slot] = true;
            }
            println!(
                "{n},{seed},{},{},{},{},{},{},{:.6},{:.6}",
                c.displacement_attempts,
                p.displacement_attempts,
                c.max_displacement_used,
                p.max_displacement_used,
                c.seed_retries,
                p.seed_retries,
                chd.bits_per_key(),
                pilot.bits_per_key(),
            );
        }
    }
}
