//! Shared test support. The reference solver here is deliberately independent
//! of the production Newton implementation: it assembles its own dense Y-bus
//! and iterates the Gauss–Seidel voltage update.

pub mod reference;

use grid_model::Network;

/// Generate a deterministic valid network for acceptance tests.
pub fn generated_network(seed: u64, index: usize) -> Network {
    let mut rng = grid_fuzz::Rng::new(seed.wrapping_add(index as u64));
    for _ in 0..64 {
        if let Some(network) = grid_fuzz::generate_network(&mut rng) {
            return network;
        }
    }
    panic!("fuzz generator failed to produce a network");
}
