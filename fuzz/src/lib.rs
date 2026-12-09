//! Deterministic fuzz harness for Grid.
//!
//! The harness generates valid networks, round-trips them through the JSON
//! format, solves them, checks conservation, and feeds deliberately malformed
//! documents to the bounded parser. It uses only the standard library and a
//! fixed-seed PRNG, so failures are reproducible.

use grid_model::bus::{Bus, BusKind};
use grid_model::generator::{CostCurve, Generator};
use grid_model::line::Line;
use grid_model::load::Load;
use grid_model::{BusId, GeneratorId, LineId, LoadId, Network};
use grid_solver::{compute_flows, solve_load_flow, LoadFlowOptions, SystemBase};
use grid_studio::network_json;

/// Default seed used by the CLI and tests.
pub const DEFAULT_SEED: u64 = 0x9e37_79b9_7f4a_7c15;

/// SplitMix64 PRNG with explicit, reproducible state.
#[derive(Clone, Debug)]
pub struct Rng {
    state: u64,
}

impl Rng {
    /// Construct from a seed. Zero is remapped to a non-zero constant.
    pub fn new(seed: u64) -> Self {
        Self {
            state: if seed == 0 { DEFAULT_SEED } else { seed },
        }
    }

    /// Next raw value.
    pub fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut value = self.state;
        value = (value ^ (value >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        value = (value ^ (value >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        value ^ (value >> 31)
    }

    /// Uniform `f64` in `[0, 1)`.
    pub fn unit(&mut self) -> f64 {
        (self.next_u64() >> 11) as f64 / (1u64 << 53) as f64
    }

    /// Uniform `f64` in `[low, high)`.
    pub fn range(&mut self, low: f64, high: f64) -> f64 {
        low + (high - low) * self.unit()
    }

    /// Uniform integer in `[low, high)`.
    pub fn index(&mut self, low: usize, high: usize) -> usize {
        if high <= low {
            return low;
        }
        low + (self.next_u64() as usize) % (high - low)
    }

    /// True with the given probability.
    pub fn chance(&mut self, probability: f64) -> bool {
        self.unit() < probability
    }
}

/// Generate one valid connected network.
///
/// The generator retries a bounded number of times; a malformed model is
/// never returned.
pub fn generate_network(rng: &mut Rng) -> Option<Network> {
    let count = rng.index(2, 10);
    let frequency_hz = if rng.chance(0.5) { 50.0 } else { 60.0 };
    let mut network = Network::new(format!("Fuzz grid {}", rng.next_u64() % 10_000))
        .ok()?
        .with_base_mva(100.0)
        .ok()?
        .with_frequency(frequency_hz)
        .ok()?;
    for index in 0..count {
        let kind = if index == 0 {
            BusKind::Slack
        } else if rng.chance(0.3) {
            BusKind::Pv
        } else {
            BusKind::Pq
        };
        let bus = Bus::new(
            BusId::from_raw(index as u32),
            format!("B{index}"),
            110.0,
            kind,
        )
        .ok()?
        .with_voltage_setpoint(if kind == BusKind::Pq {
            1.0
        } else {
            rng.range(0.98, 1.04)
        })
        .ok()?
        .with_limits(0.88, 1.12)
        .ok()?;
        network.add_bus(bus).ok()?;
    }
    // Radial backbone guarantees connectivity.
    let mut ids = 0u32;
    for to in 1..count {
        let from = rng.index(0, to.min(4));
        let line = Line::new(
            LineId::from_raw(ids),
            format!("L{ids}"),
            BusId::from_raw(from as u32),
            BusId::from_raw(to as u32),
            rng.range(0.2, 2.5),
            rng.range(4.0, 18.0),
        )
        .ok()?
        .with_rating(rng.range(80.0, 260.0))
        .ok()?
        .with_charging(rng.range(0.0, 0.0004))
        .ok()?;
        network.add_line(line).ok()?;
        ids += 1;
    }
    let extra = if count > 2 { rng.index(0, 3) } else { 0 };
    for _ in 0..extra {
        let from = rng.index(0, count);
        let to = rng.index(0, count);
        if from == to {
            continue;
        }
        let line = Line::new(
            LineId::from_raw(ids),
            format!("L{ids}"),
            BusId::from_raw(from as u32),
            BusId::from_raw(to as u32),
            rng.range(0.5, 3.0),
            rng.range(6.0, 22.0),
        )
        .ok()?
        .with_rating(rng.range(80.0, 240.0))
        .ok()?;
        network.add_line(line).ok()?;
        ids += 1;
    }
    let slack_gen = Generator::new(
        GeneratorId::from_raw(0),
        "Slack",
        BusId::from_raw(0),
        0.0,
        350.0,
    )
    .ok()?
    .with_p_limits(0.0, 350.0)
    .ok()?
    .with_q_limits(-250.0, 300.0)
    .ok()?
    .with_rating(380.0)
    .ok()?
    .with_dynamics(5.0, 5.0, 2.0)
    .ok()?
    .with_cost(CostCurve::new(100.0, 18.0, 0.005).ok()?)
    .ok()?;
    network.add_generator(slack_gen).ok()?;
    let mut generator_id = 1u32;
    for index in 1..count {
        if network.buses()[index].kind != BusKind::Pv {
            continue;
        }
        let p_max = rng.range(120.0, 280.0);
        let p = rng.range(0.0, p_max * 0.6);
        let generator = Generator::new(
            GeneratorId::from_raw(generator_id),
            format!("G{generator_id}"),
            BusId::from_raw(index as u32),
            p,
            p_max,
        )
        .ok()?
        .with_q_limits(-0.5 * p_max, 0.7 * p_max)
        .ok()?
        .with_rating(p_max * 1.1)
        .ok()?
        .with_dynamics(
            rng.range(2.0, 7.0),
            rng.range(3.0, 8.0),
            rng.range(1.0, 3.0),
        )
        .ok()?
        .with_cost(
            CostCurve::new(
                rng.range(0.0, 400.0),
                rng.range(10.0, 40.0),
                rng.range(0.001, 0.02),
            )
            .ok()?,
        )
        .ok()?;
        network.add_generator(generator).ok()?;
        generator_id += 1;
    }
    let mut load_id = 0u32;
    for index in 1..count {
        if !rng.chance(0.85) {
            continue;
        }
        let p = rng.range(5.0, 70.0);
        let load = Load::new(
            LoadId::from_raw(load_id),
            format!("D{load_id}"),
            BusId::from_raw(index as u32),
            p,
            p * rng.range(0.0, 0.45),
        )
        .ok()?;
        network.add_load(load).ok()?;
        load_id += 1;
    }
    network.validate().ok()?;
    Some(network)
}

/// Create deliberately malformed documents from a valid serialized network.
///
/// Every returned string must be rejected by `network_json::parse_str`.
pub fn malformed_documents(valid: &str) -> Vec<String> {
    let characters = valid.chars().count();
    let truncated: String = valid.chars().take(characters * 3 / 4).collect();
    let mut trailing = valid.to_string();
    trailing.push_str(" trailing");
    let mut wrong_format = valid.replace(
        "\"format\":\"grid-network/1\"",
        "\"format\":\"grid-network/2\"",
    );
    if wrong_format == valid {
        wrong_format = valid.replace("grid-network/1", "not-a-grid");
    }
    let mut bad_buses = valid.to_string();
    bad_buses.push_str("\n{\"buses\":");
    let mut bad_number = valid.replacen("\"base_mva\":100", "\"base_mva\":\"one hundred\"", 1);
    if bad_number == valid {
        bad_number = valid.replacen("\"frequency_hz\":50", "\"frequency_hz\":\"fifty\"", 1);
    }
    vec![
        truncated,
        trailing,
        wrong_format,
        bad_buses,
        bad_number,
        String::new(),
    ]
}

/// Aggregate invariants observed by a fuzz run.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FuzzSummary {
    /// Networks generated.
    pub grids: usize,
    /// Networks that generated invalid models and were skipped.
    pub generation_failures: usize,
    /// JSON round-trips parsed successfully.
    pub roundtrips: usize,
    /// Converged load flows.
    pub converged: usize,
    /// Explicit non-converged statuses.
    pub nonconverged: usize,
    /// Explicit solver/topology errors.
    pub rejected: usize,
    /// Islanding perturbations attempted.
    pub island_trials: usize,
    /// Malformed documents attempted.
    pub malformed_attempts: usize,
    /// Malformed documents correctly rejected.
    pub malformed_rejected: usize,
    /// Random garbage documents attempted.
    pub garbage_attempts: usize,
    /// Invariant violations (power balance, silent failure, accepted garbage).
    pub invariant_failures: usize,
}

/// Run the deterministic harness.
pub fn run(iterations: usize, seed: u64, verbose: bool) -> FuzzSummary {
    let mut rng = Rng::new(seed);
    let mut summary = FuzzSummary::default();
    let options = LoadFlowOptions::default();
    let mut serious_failures: Vec<String> = Vec::new();
    for iteration in 0..iterations {
        let network = match generate_network(&mut rng) {
            Some(network) => network,
            None => {
                summary.generation_failures += 1;
                continue;
            }
        };
        summary.grids += 1;
        let serialized = network_json::to_string(&network);
        match network_json::parse_str(&serialized) {
            Ok(parsed) => {
                if parsed.buses().len() != network.buses().len() {
                    summary.invariant_failures += 1;
                    if serious_failures.len() < 20 {
                        serious_failures
                            .push(format!("roundtrip bus count at iteration {iteration}"));
                    }
                } else {
                    summary.roundtrips += 1;
                }
            }
            Err(error) => {
                summary.invariant_failures += 1;
                if serious_failures.len() < 20 {
                    serious_failures.push(format!("valid network rejected: {error}"));
                }
            }
        }
        let base = SystemBase::from_network(&network);
        match solve_load_flow(&network, &base, &options) {
            Ok(flow) if flow.converged() => {
                summary.converged += 1;
                if flow.max_mismatch() > options.tolerance {
                    summary.invariant_failures += 1;
                    if serious_failures.len() < 20 {
                        serious_failures.push(format!(
                            "converged with residual {} at iteration {iteration}",
                            flow.max_mismatch()
                        ));
                    }
                }
                match compute_flows(&network, &base, &flow) {
                    Ok(flows) => {
                        if flows.balance_residual_mw().abs() > 1.0e-5 {
                            summary.invariant_failures += 1;
                            if serious_failures.len() < 20 {
                                serious_failures.push(format!(
                                    "power balance {} at iteration {iteration}",
                                    flows.balance_residual_mw()
                                ));
                            }
                        }
                    }
                    Err(error) => {
                        summary.invariant_failures += 1;
                        if serious_failures.len() < 20 {
                            serious_failures
                                .push(format!("flows failed after convergence: {error}"));
                        }
                    }
                }
            }
            Ok(flow) => {
                summary.nonconverged += 1;
                if flow.converged() || flow.residual_history.is_empty() {
                    summary.invariant_failures += 1;
                    if serious_failures.len() < 20 {
                        serious_failures.push("non-converged result mislabeled".to_string());
                    }
                }
            }
            Err(_) => summary.rejected += 1,
        }
        // Islanding / topology perturbation.
        if !network.lines().is_empty() {
            let mut perturbed = network.clone();
            let line_id = perturbed.lines()[rng.index(0, perturbed.lines().len())].id;
            if perturbed
                .set_line_status(line_id, grid_model::ElementStatus::Open)
                .is_ok()
            {
                summary.island_trials += 1;
                match solve_load_flow(&perturbed, &base, &options) {
                    Ok(flow) if flow.converged() => summary.converged += 1,
                    Ok(_) => summary.nonconverged += 1,
                    Err(_) => summary.rejected += 1,
                }
            }
        }
        for document in malformed_documents(&serialized) {
            summary.malformed_attempts += 1;
            if network_json::parse_str(&document).is_err() {
                summary.malformed_rejected += 1;
            } else {
                summary.invariant_failures += 1;
                if serious_failures.len() < 20 {
                    serious_failures.push("malformed document accepted".to_string());
                }
            }
        }
        for _ in 0..2 {
            let mut garbage = String::new();
            let alphabet = b"{}[],:\"\\ntf0123456789.eE+- xyz";
            let length = rng.index(1, 64);
            for _ in 0..length {
                garbage.push(alphabet[rng.index(0, alphabet.len())] as char);
            }
            summary.garbage_attempts += 1;
            if network_json::parse_str(&garbage).is_err() {
                summary.malformed_rejected += 1;
            } else {
                summary.invariant_failures += 1;
                if serious_failures.len() < 20 {
                    serious_failures.push("garbage accepted".to_string());
                }
            }
        }
        if verbose && (iteration + 1) % 100 == 0 {
            println!(
                "  fuzz {}/{}: grids={} converged={} malformed={}/{} failures={}",
                iteration + 1,
                iterations,
                summary.grids,
                summary.converged,
                summary.malformed_rejected,
                summary.malformed_attempts + summary.garbage_attempts,
                summary.invariant_failures
            );
        }
    }
    if verbose {
        for failure in serious_failures.iter().take(20) {
            println!("  invariant: {failure}");
        }
    }
    summary
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rng_is_deterministic_and_bounded() {
        let mut first = Rng::new(7);
        let mut second = Rng::new(7);
        for _ in 0..100 {
            assert_eq!(first.next_u64(), second.next_u64());
        }
        let mut rng = Rng::new(DEFAULT_SEED);
        for _ in 0..1_000 {
            let value = rng.range(-3.0, 7.0);
            assert!((-3.0..7.0).contains(&value));
            assert!(rng.unit() < 1.0);
        }
    }

    #[test]
    fn generated_networks_validate() {
        let mut rng = Rng::new(1234);
        let mut generated = 0;
        for _ in 0..50 {
            if let Some(network) = generate_network(&mut rng) {
                assert!(network.validate().is_ok());
                assert_eq!(
                    network.buses().iter().filter(|bus| bus.is_slack()).count(),
                    1
                );
                assert!(network.topology().is_connected());
                generated += 1;
            }
        }
        assert!(generated >= 45, "generated only {generated}/50");
    }

    #[test]
    fn malformed_corpus_is_rejected() {
        let mut rng = Rng::new(99);
        let network = generate_network(&mut rng).expect("network");
        let valid = network_json::to_string(&network);
        for document in malformed_documents(&valid) {
            assert!(
                network_json::parse_str(&document).is_err(),
                "accepted a malformed document"
            );
        }
    }

    #[test]
    fn small_run_has_no_invariant_failures() {
        let summary = run(40, DEFAULT_SEED, false);
        assert!(summary.grids > 0);
        assert_eq!(summary.invariant_failures, 0);
        assert_eq!(
            summary.malformed_rejected,
            summary.malformed_attempts + summary.garbage_attempts
        );
    }
}
