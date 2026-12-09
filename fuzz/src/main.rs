//! Grid fuzz runner. Not part of the product UI; used for hardening.

use grid_fuzz::{run, DEFAULT_SEED};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let iterations = args
        .first()
        .and_then(|value| value.parse::<usize>().ok())
        .unwrap_or(1_000)
        .clamp(1, 100_000);
    let seed = args
        .get(1)
        .and_then(|value| value.parse::<u64>().ok())
        .unwrap_or(DEFAULT_SEED);
    println!(
        "Grid fuzz: {} iterations, seed 0x{:016x}, {} {}",
        iterations,
        seed,
        std::env::consts::OS,
        std::env::consts::ARCH
    );
    let summary = run(iterations, seed, true);
    println!(
        "grids={} generation_failures={} roundtrips={} converged={} nonconverged={} rejected={}",
        summary.grids,
        summary.generation_failures,
        summary.roundtrips,
        summary.converged,
        summary.nonconverged,
        summary.rejected
    );
    println!(
        "island_trials={} malformed_rejected={}/{} garbage={} invariant_failures={}",
        summary.island_trials,
        summary.malformed_rejected,
        summary.malformed_attempts + summary.garbage_attempts,
        summary.garbage_attempts,
        summary.invariant_failures
    );
    let all_malformed_rejected =
        summary.malformed_rejected == summary.malformed_attempts + summary.garbage_attempts;
    if summary.invariant_failures > 0 || !all_malformed_rejected {
        println!("FUZZ FAILED");
        std::process::exit(1);
    }
    println!("FUZZ OK");
}
