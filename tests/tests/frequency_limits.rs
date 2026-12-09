//! Frequency model boundary conditions and explicit failures.

use grid_dynamics::{DynamicsError, FrequencySimulator, MAX_DURATION_S};
use grid_model::bus::{Bus, BusKind};
use grid_model::generator::{CostCurve, Generator};
use grid_model::ids::GeneratorId;
use grid_model::{BusId, Network};
use grid_solver::SystemBase;

fn one_machine(h: f64, in_service: bool) -> (Network, SystemBase) {
    let mut network = Network::new("Frequency limits").expect("network");
    network
        .add_bus(Bus::new(BusId::from_raw(0), "Bus", 110.0, BusKind::Slack).expect("bus"))
        .expect("bus");
    network
        .add_generator(
            Generator::new(
                GeneratorId::from_raw(0),
                "G",
                BusId::from_raw(0),
                50.0,
                100.0,
            )
            .expect("gen")
            .with_rating(100.0)
            .expect("rating")
            .with_dynamics(h, 5.0, 2.0)
            .expect("dynamics")
            .with_cost(CostCurve::zero())
            .expect("cost")
            .with_service(in_service),
        )
        .expect("gen");
    let base = SystemBase::from_network(&network);
    (network, base)
}

#[test]
fn zero_inertia_and_offline_fleets_are_rejected() {
    let (network, base) = one_machine(0.0, true);
    assert!(matches!(
        FrequencySimulator::new(&network, base, &[50.0], 50.0, 1.0),
        Err(DynamicsError::ZeroInertia)
    ));
    let (network, base) = one_machine(4.0, false);
    assert!(matches!(
        FrequencySimulator::new(&network, base, &[50.0], 50.0, 1.0),
        Err(DynamicsError::NoGenerators)
    ));
}

#[test]
fn argument_and_step_bounds_are_enforced() {
    let (network, base) = one_machine(4.0, true);
    let mut simulator =
        FrequencySimulator::new(&network, base, &[50.0], 50.0, 0.0).expect("simulator");
    assert!(simulator.advance(MAX_DURATION_S + 1.0, 0.01, 1).is_err());
    assert!(simulator.advance(1.0, 0.0, 1).is_err());
    assert!(simulator.advance(1.0, 2.0, 1).is_err());
    assert!(simulator.advance(1.0, 0.01, 0).is_err());
    assert!(simulator.apply_load_step(-1.0e12).is_err());
    assert!(simulator.trip_generator(GeneratorId::from_raw(42)).is_err());
    assert!(simulator.set_damping_pu(-1.0).is_err());
    assert!(simulator.set_damping_pu(100.0).is_err());
}

#[test]
fn load_step_and_generator_trip_are_explicit_and_bounded() {
    let (network, base) = one_machine(4.0, true);
    let mut simulator =
        FrequencySimulator::new(&network, base, &[50.0], 50.0, 1.0).expect("simulator");
    simulator.apply_load_step(10.0).expect("step");
    let trace = simulator.advance(2.0, 0.01, 1).expect("trace");
    assert!(trace.min_hz < 50.0);
    assert!(trace.samples.len() > 2);
    assert!(trace.max_rocof_hz_per_s() > 0.0);
    assert!(trace.final_hz() > 1.0);
    simulator
        .trip_generator(GeneratorId::from_raw(0))
        .expect("trip");
    assert!(matches!(
        simulator.advance(1.0, 0.01, 1),
        Err(DynamicsError::ZeroInertia)
    ));
}

#[test]
fn sample_and_step_budgets_return_errors_not_panics() {
    let (network, base) = one_machine(4.0, true);
    let mut simulator =
        FrequencySimulator::new(&network, base, &[50.0], 50.0, 0.0).expect("simulator");
    // 3600 s at 0.001 s needs 3.6M steps, over the 200k hard cap.
    assert!(matches!(
        simulator.advance(3600.0, 0.001, 1),
        Err(DynamicsError::TooManySteps { .. })
    ));
}
