//! Acceptance tests: Newton–Raphson against an independent Gauss–Seidel
//! reference and against analytic loss identities.

use grid_model::demo;
use grid_model::{BusId, Network};
use grid_solver::{
    compute_flows, solve_load_flow, FlowResult, LoadFlow, LoadFlowOptions, SystemBase,
};
use grid_tests::reference::gauss_seidel;

fn compare(network: &Network, tolerance: f64) {
    let base = SystemBase::from_network(network);
    let flow: LoadFlow =
        solve_load_flow(network, &base, &LoadFlowOptions::default()).expect("newton formulated");
    assert!(flow.converged(), "newton status {:?}", flow.status);
    let reference = gauss_seidel(network, base.mva, 1e-10, 20_000).expect("reference converged");
    assert_eq!(flow.buses.len(), reference.vm.len());
    for (index, bus) in flow.buses.iter().enumerate() {
        assert!(
            (bus.vm_pu - reference.vm[index]).abs() < tolerance,
            "bus {} magnitude newton={} reference={}",
            bus.bus,
            bus.vm_pu,
            reference.vm[index]
        );
        let angle_difference = grid_model::wrap_angle(bus.va_rad - reference.va[index]).abs();
        assert!(
            angle_difference < tolerance,
            "bus {} angle newton={} reference={}",
            bus.bus,
            bus.va_deg(),
            reference.va[index].to_degrees()
        );
    }
}

#[test]
fn two_bus_matches_reference() {
    compare(&demo::two_bus().expect("demo"), 1e-7);
}

#[test]
fn three_bus_matches_reference_with_pv_bus() {
    compare(&demo::three_bus().expect("demo"), 1e-6);
}

#[test]
fn five_bus_matches_reference_with_transformer() {
    compare(&demo::five_bus().expect("demo"), 1e-6);
}

#[test]
fn analytic_reactive_loss_identity_for_radial_line() {
    let network = demo::two_bus().expect("demo");
    let base = SystemBase::from_network(&network);
    let solution = solve_load_flow(&network, &base, &LoadFlowOptions::default()).expect("solve");
    let flows: FlowResult = compute_flows(&network, &base, &solution).expect("flows");
    let load_bus = solution.bus(BusId::from_raw(1)).expect("load bus");
    let load = &network.loads()[0];
    let apparent = load.p_mw.hypot(load.q_mvar);
    // Per-unit current magnitude for a constant-power load: |S| / |V|.
    let current_pu = apparent / base.mva / load_bus.vm_pu;
    let zbase = 110.0 * 110.0 / base.mva;
    let expected_loss_mw =
        current_pu * current_pu * (network.lines()[0].resistance_ohm / zbase) * base.mva;
    let branch = &flows.branches[0];
    assert!((branch.p_loss_mw - expected_loss_mw).abs() < 1e-6);
    let expected_current_ka =
        current_pu * grid_model::units::base_current_ka(110.0, base.mva).expect("base");
    assert!((branch.current_from_ka - expected_current_ka).abs() < 1e-6);
    assert!(flows.balance_residual_mw().abs() < 1e-7);
}

#[test]
fn flow_balance_holds_on_all_demos() {
    for network in [
        demo::two_bus().expect("demo"),
        demo::three_bus().expect("demo"),
        demo::five_bus().expect("demo"),
    ] {
        let base = SystemBase::from_network(&network);
        let solution =
            solve_load_flow(&network, &base, &LoadFlowOptions::default()).expect("solve");
        let flows = compute_flows(&network, &base, &solution).expect("flows");
        assert!(flows.balance_residual_mw().abs() < 1e-6);
        assert!(flows.balance_residual_mvar().abs() < 1e-5);
        assert!(flows.total_loss_mw > 0.0);
    }
}
