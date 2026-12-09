//! Every shipped example must parse, solve and execute.

use std::path::PathBuf;

use grid_model::Network;
use grid_solver::{solve_load_flow, LoadFlowOptions, SystemBase};
use grid_studio::json;
use grid_studio::network_json::{self, parse_str};
use grid_studio::StudioState;

fn examples_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../examples")
}

#[test]
fn network_examples_parse_validate_and_converge() {
    let directory = examples_dir();
    for name in ["two_bus.json", "three_bus.json", "five_bus.json"] {
        let text = std::fs::read_to_string(directory.join(name)).expect("example file");
        let network: Network = parse_str(&text).unwrap_or_else(|error| panic!("{name}: {error}"));
        network
            .validate()
            .unwrap_or_else(|errors| panic!("{name}: {errors:?}"));
        let base = SystemBase::from_network(&network);
        let flow = solve_load_flow(&network, &base, &LoadFlowOptions::default())
            .unwrap_or_else(|error| panic!("{name}: {error}"));
        assert!(
            flow.converged(),
            "{name} did not converge: {:?}",
            flow.status
        );
    }
}

#[test]
fn scenario_examples_execute_through_session_api() {
    let directory = examples_dir();
    for name in ["scenario_trip_frequency.json", "scenario_islanding.json"] {
        let text = std::fs::read_to_string(directory.join(name)).expect("scenario file");
        let value = json::parse(&text).expect("scenario JSON");
        assert_eq!(
            value.get("format").and_then(|value| value.as_str()),
            Some("grid-scenario/1")
        );
        let network_value = value.get("network").expect("network");
        let network = network_json::parse_str(&json::to_string(network_value)).expect("network");
        let mut state = StudioState::new(network).expect("state");
        state.set_auto_protection(false);
        state.run_scenario_json(&value).expect("scenario");
        let report = state
            .state_value()
            .get("scenario")
            .cloned()
            .expect("report");
        assert_eq!(
            report.get("errors").and_then(|v| v.as_i64()),
            Some(0),
            "{name}"
        );
        assert!(!report
            .get("steps")
            .and_then(|v| v.as_array())
            .map(<[grid_studio::json::Value]>::is_empty)
            .unwrap_or(true));
    }
    // The islanding example intentionally leaves the network unsolved.
    let text = std::fs::read_to_string(directory.join("scenario_islanding.json")).expect("file");
    let network_value = json::parse(&text).expect("json");
    let network = network_json::parse_str(&json::to_string(
        network_value.get("network").expect("network"),
    ))
    .expect("network");
    let mut state = StudioState::new(network).expect("state");
    state.set_auto_protection(false);
    state.run_scenario_json(&network_value).expect("scenario");
    assert!(state.solution().is_none());
    assert!(state
        .state_value()
        .get("solve_error")
        .and_then(|v| v.as_str())
        .is_some());
}
