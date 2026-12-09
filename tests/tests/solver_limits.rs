//! Solver boundary tests: bus cap, islanding before Newton, Q-limit switching
//! budget and flow refusal.

use grid_model::bus::{Bus, BusKind};
use grid_model::generator::Generator;
use grid_model::ids::{GeneratorId, LineId, LoadId};
use grid_model::line::Line;
use grid_model::load::Load;
use grid_model::{BusId, Network};
use grid_solver::newton::MAX_SOLVER_BUSES;
use grid_solver::{
    compute_flows, solve_load_flow, LoadFlowOptions, SolveStatus, SolverError, SystemBase,
};

fn empty_bus_network(count: usize) -> Network {
    let mut network = Network::new(format!("Bus count {count}")).expect("network");
    for index in 0..count {
        network
            .add_bus(
                Bus::new(
                    BusId::from_raw(index as u32),
                    format!("B{index}"),
                    110.0,
                    if index == 0 {
                        BusKind::Slack
                    } else {
                        BusKind::Pq
                    },
                )
                .expect("bus"),
            )
            .expect("bus");
    }
    network
}

#[test]
fn bus_cap_is_checked_before_topology() {
    let network = empty_bus_network(MAX_SOLVER_BUSES + 1);
    let base = SystemBase::from_network(&network);
    let error =
        solve_load_flow(&network, &base, &LoadFlowOptions::default()).expect_err("too many buses");
    assert!(matches!(error, SolverError::TooManyBuses { .. }));
}

#[test]
fn islands_without_slack_are_rejected_before_newton() {
    let network = empty_bus_network(3);
    let base = SystemBase::from_network(&network);
    let error = solve_load_flow(&network, &base, &LoadFlowOptions::default()).expect_err("island");
    assert!(matches!(error, SolverError::IslandWithoutReference { .. }));
}

#[test]
fn q_limit_switch_budget_is_explicit() {
    let mut network = Network::new("Q budget").expect("network");
    for (index, kind) in [(0u32, BusKind::Slack), (1, BusKind::Pv), (2, BusKind::Pq)] {
        network
            .add_bus(
                Bus::new(BusId::from_raw(index), format!("B{index}"), 110.0, kind).expect("bus"),
            )
            .expect("bus");
    }
    for (index, (from, to)) in [(0u32, 1u32), (1, 2), (2, 0)].into_iter().enumerate() {
        network
            .add_line(
                Line::new(
                    LineId::from_raw(index as u32),
                    format!("L{index}"),
                    BusId::from_raw(from),
                    BusId::from_raw(to),
                    1.0,
                    8.0,
                )
                .expect("line"),
            )
            .expect("line");
    }
    network
        .add_generator(
            Generator::new(
                GeneratorId::from_raw(0),
                "Slack",
                BusId::from_raw(0),
                20.0,
                200.0,
            )
            .expect("gen"),
        )
        .expect("gen");
    network
        .add_generator(
            Generator::new(
                GeneratorId::from_raw(1),
                "PV",
                BusId::from_raw(1),
                80.0,
                120.0,
            )
            .expect("gen")
            .with_q_limits(-1.0, 1.0)
            .expect("limits"),
        )
        .expect("gen");
    network
        .add_load(
            Load::new(LoadId::from_raw(0), "Load", BusId::from_raw(2), 90.0, 40.0).expect("load"),
        )
        .expect("load");
    let base = SystemBase::from_network(&network);
    let options = LoadFlowOptions {
        max_q_limit_switches: 0,
        ..LoadFlowOptions::default()
    };
    let flow = solve_load_flow(&network, &base, &options).expect("formulated");
    assert!(!flow.converged());
    assert_eq!(flow.status, SolveStatus::QLimitCycle);
    assert!(matches!(
        compute_flows(&network, &base, &flow),
        Err(SolverError::NotConverged)
    ));
}

#[test]
fn voltage_limits_are_reported_on_solution() {
    let network = grid_model::demo::two_bus().expect("demo");
    let base = SystemBase::from_network(&network);
    let flow = solve_load_flow(&network, &base, &LoadFlowOptions::default()).expect("solve");
    assert!(flow.converged());
    assert!(flow.buses.iter().all(|bus| bus.vm_pu.is_finite()));
    // The slack bus is exactly at its setpoint and within limits.
    let slack = flow.bus(BusId::from_raw(0)).expect("slack");
    assert!(slack.voltage_ok);
}
