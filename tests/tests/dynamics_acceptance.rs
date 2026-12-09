//! Frequency, governor and protection acceptance tests.

use grid_dynamics::{
    BreakerPanel, FrequencySimulator, Measurements, ProtectionEngine, RelayKind, RelayTarget,
};
use grid_model::{demo, GeneratorId, LineId};
use grid_solver::{compute_flows, solve_load_flow, LoadFlowOptions, SystemBase};

fn solved(
    network: &grid_model::Network,
) -> (SystemBase, grid_solver::LoadFlow, grid_solver::FlowResult) {
    let base = SystemBase::from_network(network);
    let flow = solve_load_flow(network, &base, &LoadFlowOptions::default()).expect("solve");
    assert!(flow.converged(), "status {:?}", flow.status);
    let flows = compute_flows(network, &base, &flow).expect("flows");
    (base, flow, flows)
}

#[test]
fn balanced_frequency_is_stationary_from_solved_equilibrium() {
    let network = demo::three_bus().expect("demo");
    let (base, flow, flows) = solved(&network);
    let mut simulator =
        FrequencySimulator::from_load_flow(&network, base, &flow, &flows, 1.5).expect("sim");
    let trace = simulator.advance(20.0, 0.01, 5).expect("trace");
    assert!((trace.final_hz() - 50.0).abs() < 1e-8);
    assert!(trace.max_rocof_hz_per_s() < 1e-8);
    assert!(trace.kinetic_change_mj().abs() < 1e-6);
}

#[test]
fn load_step_response_is_physical_and_energy_consistent() {
    let network = demo::five_bus().expect("demo");
    let (base, flow, flows) = solved(&network);
    let mut simulator =
        FrequencySimulator::from_load_flow(&network, base, &flow, &flows, 1.0).expect("sim");
    simulator.apply_load_step(30.0).expect("step");
    let trace = simulator.advance(25.0, 0.02, 5).expect("trace");
    assert!(trace.min_hz < 60.0);
    assert!(trace.min_hz > 59.0);
    assert!(trace.final_hz() > trace.min_hz);
    assert!(trace.final_hz() <= 60.0 + 1e-9);
    // Mechanical power rises to arrest the frequency fall.
    assert!(
        simulator
            .units()
            .iter()
            .filter(|u| u.online)
            .map(|u| u.mechanical_mw)
            .sum::<f64>()
            > flows.generation_mw * 0.9
    );
    assert!(trace.duration_s > 24.9);
    assert!(!trace.samples.is_empty());
}

#[test]
fn generator_trip_changes_inertia_and_frequency() {
    let network = demo::five_bus().expect("demo");
    let (base, flow, flows) = solved(&network);
    let mut simulator =
        FrequencySimulator::from_load_flow(&network, base, &flow, &flows, 1.0).expect("sim");
    let before = simulator.system_inertia_h();
    simulator
        .trip_generator(GeneratorId::from_raw(1))
        .expect("trip");
    assert!(simulator.system_inertia_h() < before);
    let trace = simulator.advance(15.0, 0.02, 10).expect("trace");
    assert!(trace.min_hz < 59.5);
    assert!(trace.max_rocof_hz_per_s() > 0.0);
}

#[test]
fn standard_protection_is_quiet_normally_and_picks_up_on_fault() {
    let network = demo::three_bus().expect("demo");
    let (_, flow, flows) = solved(&network);
    let mut engine = ProtectionEngine::standard(&network).expect("relays");
    let normal = Measurements::from_results(&flow, &flows, 50.0);
    let quiet = engine.evaluate(&normal, 1.0).expect("evaluate");
    assert!(quiet.is_empty(), "unexpected trips: {quiet:?}");
    let mut fault = normal.clone();
    fault.frequency_hz = 48.0;
    for entry in &mut fault.bus_voltages {
        entry.1 = 0.80;
    }
    let trips = engine.evaluate(&fault, 1.0).expect("evaluate");
    assert!(!trips.is_empty());
    assert!(trips.iter().any(|trip| matches!(
        trip.kind,
        RelayKind::UnderVoltage | RelayKind::UnderFrequency
    )));
}

#[test]
fn breaker_trip_can_island_a_radial_network_explicitly() {
    let mut network = demo::two_bus().expect("demo");
    let base = SystemBase::from_network(&network);
    let mut panel = BreakerPanel::from_network(&network);
    panel
        .trip(
            &mut network,
            RelayTarget::Line(LineId::from_raw(0)),
            "test",
            1.0,
        )
        .expect("trip");
    let topology = network.topology();
    assert_eq!(topology.island_count(), 2);
    assert_eq!(topology.islands_without_reference().len(), 1);
    let options = LoadFlowOptions::default();
    let error = solve_load_flow(&network, &base, &options).expect_err("islanded");
    assert!(matches!(
        error,
        grid_solver::SolverError::IslandWithoutReference { .. }
    ));
}
