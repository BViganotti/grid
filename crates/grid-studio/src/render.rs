//! Rendering of runtime results to API JSON.
//!
//! Renderers never invent values. Non-converged solves are rendered with their
//! status and diagnostics; failed contingency cases carry their classification.

use grid_dispatch::{
    ContingencyReport, ContingencyResult, ContingencyStatus, DispatchResult, ReserveReport,
    Violation, ViolationKind, ViolationTarget,
};
use grid_dynamics::{BreakerState, EventLog, FrequencyTrace, ProtectionEngine, RelayTarget};
use grid_model::Network;
use grid_solver::{BranchFlow, BranchRef, FlowResult, LoadFlow, LoadFlowOptions, SolveStatus};

use crate::json::Value;
use crate::network_json;

/// Maximum frequency samples returned to the UI.
pub const MAX_UI_SAMPLES: usize = 600;

fn object(entries: Vec<(&str, Value)>) -> Value {
    Value::object(entries)
}

fn string(value: impl Into<String>) -> Value {
    Value::String(value.into())
}

fn number(value: f64) -> Value {
    Value::number(value)
}

fn int(value: usize) -> Value {
    Value::Number(value as f64)
}

/// Render a network document.
pub fn network(network: &Network) -> Value {
    network_json::to_value(network)
}

/// Render a network summary.
pub fn summary(network: &Network) -> Value {
    let summary = network.summary();
    object(vec![
        ("buses", int(summary.buses)),
        ("lines", int(summary.lines)),
        ("transformers", int(summary.transformers)),
        ("generators_online", int(summary.generators_online)),
        ("generators_total", int(summary.generators_total)),
        ("loads", int(summary.loads)),
        ("generation_mw", number(summary.generation_mw)),
        ("load_mw", number(summary.load_mw)),
        ("load_mvar", number(summary.load_mvar)),
        ("capacity_mw", number(summary.capacity_mw)),
        ("inertia_mva_s", number(summary.inertia_mva_s)),
    ])
}

/// Render solve options.
pub fn solve_options(options: &LoadFlowOptions) -> Value {
    object(vec![
        ("max_iterations", int(options.max_iterations)),
        ("tolerance", number(options.tolerance)),
        ("enforce_q_limits", Value::Bool(options.enforce_q_limits)),
        ("max_q_limit_switches", int(options.max_q_limit_switches)),
        ("damping", number(options.damping)),
    ])
}

/// Render a solved or attempted load flow.
pub fn solve(flow: &LoadFlow) -> Value {
    let buses: Vec<Value> = flow
        .buses
        .iter()
        .map(|bus| {
            object(vec![
                ("bus", int(bus.bus.raw() as usize)),
                ("kind", string(bus.kind.as_str())),
                ("vm_pu", number(bus.vm_pu)),
                ("va_rad", number(bus.va_rad)),
                ("va_deg", number(bus.va_deg())),
                ("p_injection_mw", number(bus.p_injection_mw)),
                ("q_injection_mvar", number(bus.q_injection_mvar)),
                ("p_generation_mw", number(bus.p_generation_mw)),
                ("q_generation_mvar", number(bus.q_generation_mvar)),
                ("load_mw", number(bus.load_mw)),
                ("load_mvar", number(bus.load_mvar)),
                ("voltage_ok", Value::Bool(bus.voltage_ok)),
                ("q_limited", Value::Bool(bus.q_limited)),
            ])
        })
        .collect();
    let residual: Vec<Value> = flow
        .residual_history
        .iter()
        .rev()
        .take(50)
        .rev()
        .map(|value| number(*value))
        .collect();
    object(vec![
        ("status", string(flow.status.as_str())),
        ("converged", Value::Bool(flow.status.is_converged())),
        ("iterations", int(flow.iterations)),
        ("restarts", int(flow.restarts)),
        ("mismatch", number(flow.max_mismatch())),
        ("worst_mismatch", number(flow.worst_mismatch())),
        ("residual_history", Value::Array(residual)),
        (
            "q_limited",
            Value::Array(
                flow.q_limited
                    .iter()
                    .map(|id| int(id.raw() as usize))
                    .collect(),
            ),
        ),
        ("buses", Value::Array(buses)),
    ])
}

fn branch_ref(branch: BranchRef) -> Value {
    object(vec![
        ("kind", string(branch.kind())),
        ("id", int(branch.raw() as usize)),
    ])
}

fn branch_flow(flow: &BranchFlow) -> Value {
    object(vec![
        ("branch", branch_ref(flow.branch)),
        ("name", string(flow.name.clone())),
        ("from", int(flow.from.raw() as usize)),
        ("to", int(flow.to.raw() as usize)),
        ("p_from_mw", number(flow.p_from_mw)),
        ("q_from_mvar", number(flow.q_from_mvar)),
        ("p_to_mw", number(flow.p_to_mw)),
        ("q_to_mvar", number(flow.q_to_mvar)),
        ("p_loss_mw", number(flow.p_loss_mw)),
        ("q_loss_mvar", number(flow.q_loss_mvar)),
        ("current_from_ka", number(flow.current_from_ka)),
        ("current_to_ka", number(flow.current_to_ka)),
        ("rating_mva", number(flow.rating_mva)),
        ("loading_percent", number(flow.loading_percent)),
        ("apparent_from_mva", number(flow.apparent_from_mva())),
    ])
}

/// Render branch flows and totals.
pub fn flows(result: &FlowResult) -> Value {
    let branches: Vec<Value> = result.branches.iter().map(branch_flow).collect();
    object(vec![
        ("branches", Value::Array(branches)),
        ("generation_mw", number(result.generation_mw)),
        ("generation_mvar", number(result.generation_mvar)),
        ("load_mw", number(result.load_mw)),
        ("load_mvar", number(result.load_mvar)),
        ("branch_loss_mw", number(result.branch_loss_mw)),
        ("branch_loss_mvar", number(result.branch_loss_mvar)),
        ("shunt_mw", number(result.shunt_mw)),
        ("shunt_mvar", number(result.shunt_mvar)),
        ("total_loss_mw", number(result.total_loss_mw)),
        ("total_loss_mvar", number(result.total_loss_mvar)),
        ("balance_residual_mw", number(result.balance_residual_mw())),
        (
            "balance_residual_mvar",
            number(result.balance_residual_mvar()),
        ),
        ("min_voltage_pu", number(result.min_voltage_pu)),
        ("max_voltage_pu", number(result.max_voltage_pu)),
        ("max_loading_percent", number(result.max_loading_percent)),
    ])
}

fn target(target: RelayTarget) -> Value {
    object(vec![
        ("kind", string(target.kind())),
        ("id", int(target.raw() as usize)),
    ])
}

/// Render relays and protection timing.
pub fn protection(engine: &ProtectionEngine) -> Value {
    let relays: Vec<Value> = engine
        .relays()
        .iter()
        .map(|relay| {
            object(vec![
                ("id", int(relay.id as usize)),
                ("name", string(relay.name.clone())),
                ("kind", string(relay.kind.as_str())),
                ("unit", string(relay.kind.unit())),
                ("target", target(relay.target)),
                ("threshold", number(relay.threshold)),
                ("delay_s", number(relay.delay_s)),
                ("enabled", Value::Bool(relay.enabled)),
            ])
        })
        .collect();
    object(vec![
        ("time_s", number(engine.time_s())),
        ("count", int(engine.len())),
        ("relays", Value::Array(relays)),
    ])
}

/// Render breaker positions in panel order.
pub fn breakers(panel: &grid_dynamics::BreakerPanel, network: &Network) -> Value {
    let mut entries = Vec::new();
    for line in network.lines() {
        entries.push((RelayTarget::Line(line.id), line.name.clone()));
    }
    for transformer in network.transformers() {
        entries.push((
            RelayTarget::Transformer(transformer.id),
            transformer.name.clone(),
        ));
    }
    for generator in network.generators() {
        entries.push((RelayTarget::Generator(generator.id), generator.name.clone()));
    }
    let rendered: Vec<Value> = entries
        .into_iter()
        .filter_map(|(target, name)| {
            panel.state(target).map(|state| {
                object(vec![
                    ("target", target_value(target)),
                    ("name", string(name)),
                    ("state", string(state.as_str())),
                    ("closed", Value::Bool(state == BreakerState::Closed)),
                ])
            })
        })
        .collect();
    object(vec![
        ("count", int(panel.len())),
        ("devices", Value::Array(rendered)),
    ])
}

fn target_value(target: RelayTarget) -> Value {
    crate::render::target(target)
}

/// Render recent events, oldest first.
pub fn events(log: &EventLog, maximum: usize) -> Value {
    let events: Vec<Value> = log
        .recent(maximum.min(500))
        .into_iter()
        .map(|event| {
            object(vec![
                ("time_s", number(event.time_s)),
                ("kind", string(event.kind.as_str())),
                ("message", string(event.message.clone())),
            ])
        })
        .collect();
    Value::Array(events)
}

fn reserve(report: &ReserveReport) -> Value {
    object(vec![
        (
            "requirement",
            object(vec![
                ("up_mw", number(report.requirement.up_mw)),
                ("down_mw", number(report.requirement.down_mw)),
            ]),
        ),
        ("up_available_mw", number(report.up_available_mw)),
        ("down_available_mw", number(report.down_available_mw)),
        ("up_shortfall_mw", number(report.up_shortfall_mw)),
        ("down_shortfall_mw", number(report.down_shortfall_mw)),
        ("meets_requirement", Value::Bool(report.meets_requirement)),
    ])
}

/// Render an economic dispatch result.
pub fn dispatch(result: &DispatchResult) -> Value {
    let units: Vec<Value> = result
        .generators
        .iter()
        .map(|unit| {
            object(vec![
                ("generator", int(unit.generator.raw() as usize)),
                ("name", string(unit.name.clone())),
                ("bus", int(unit.bus.raw() as usize)),
                ("p_mw", number(unit.p_mw)),
                ("pmin_mw", number(unit.p_min_mw)),
                ("pmax_mw", number(unit.p_max_mw)),
                ("marginal_cost", number(unit.marginal_cost)),
                ("cost", number(unit.cost)),
                ("headroom_mw", number(unit.headroom_mw)),
                ("footroom_mw", number(unit.footroom_mw)),
            ])
        })
        .collect();
    object(vec![
        ("status", string(result.status.as_str())),
        ("lambda", number(result.lambda)),
        ("served_mw", number(result.served_mw)),
        ("demand_mw", number(result.demand_mw)),
        ("unserved_mw", number(result.unserved_mw)),
        ("overgeneration_mw", number(result.overgeneration_mw)),
        ("total_cost", number(result.total_cost)),
        ("iterations", int(result.iterations)),
        ("reserve", reserve(&result.reserve)),
        ("generators", Value::Array(units)),
    ])
}

fn violation_kind(kind: ViolationKind) -> Value {
    string(kind.as_str())
}

fn violation_target(target: ViolationTarget) -> Value {
    match target {
        ViolationTarget::Bus(bus) => object(vec![
            ("kind", string("bus")),
            ("id", int(bus.raw() as usize)),
        ]),
        ViolationTarget::Branch(branch) => branch_ref(branch),
    }
}

fn violation(value: &Violation) -> Value {
    object(vec![
        ("kind", violation_kind(value.kind)),
        ("target", violation_target(value.target)),
        ("value", number(value.value)),
        ("limit", number(value.limit)),
        ("message", string(value.message())),
    ])
}

fn contingency_one(result: &ContingencyResult) -> Value {
    object(vec![
        ("kind", string(result.kind.kind())),
        ("id", int(result.kind.raw() as usize)),
        ("label", string(result.label.clone())),
        ("status", string(result.status.as_str())),
        (
            "violations",
            Value::Array(result.violations.iter().map(violation).collect()),
        ),
        ("min_voltage_pu", number(result.min_voltage_pu)),
        ("max_voltage_pu", number(result.max_voltage_pu)),
        ("max_loading_percent", number(result.max_loading_percent)),
        ("islands", int(result.islands)),
        ("unpowered_buses", int(result.unpowered_buses)),
    ])
}

/// Render an N-1 report.
pub fn contingency(report: &ContingencyReport) -> Value {
    let results: Vec<Value> = report.results.iter().map(contingency_one).collect();
    object(vec![
        (
            "base",
            object(vec![
                ("min_voltage_pu", number(report.base_min_voltage_pu)),
                ("max_voltage_pu", number(report.base_max_voltage_pu)),
                (
                    "max_loading_percent",
                    number(report.base_max_loading_percent),
                ),
                ("secure", Value::Bool(report.base_secure)),
                (
                    "violations",
                    Value::Array(report.base_violations.iter().map(violation).collect()),
                ),
            ]),
        ),
        ("results", Value::Array(results)),
        ("secure", int(report.secure)),
        ("violating", int(report.violating)),
        ("islanded", int(report.islanded)),
        ("not_converged", int(report.not_converged)),
        ("invalid", int(report.invalid)),
        ("n1_secure", Value::Bool(report.n1_secure)),
        (
            "status_counts",
            object(vec![
                ("secure", int(report.secure)),
                ("violation", int(report.violating)),
                ("islanded", int(report.islanded)),
                ("not_converged", int(report.not_converged)),
                ("invalid", int(report.invalid)),
            ]),
        ),
        (
            "all_secure",
            Value::Bool(
                report
                    .results
                    .iter()
                    .all(|r| r.status == ContingencyStatus::Secure),
            ),
        ),
    ])
}

/// Render a frequency trace, decimating to a bounded number of samples.
pub fn frequency(trace: &FrequencyTrace) -> Value {
    let stride = trace.samples.len().div_ceil(MAX_UI_SAMPLES).max(1);
    let mut samples: Vec<Value> = trace
        .samples
        .iter()
        .step_by(stride)
        .map(|sample| {
            object(vec![
                ("time_s", number(sample.time_s)),
                ("frequency_hz", number(sample.frequency_hz)),
                ("deviation_pu", number(sample.deviation_pu)),
                ("mechanical_mw", number(sample.mechanical_mw)),
                ("electrical_mw", number(sample.electrical_mw)),
                ("inertia_h", number(sample.inertia_h)),
                ("kinetic_mj", number(sample.kinetic_mj)),
            ])
        })
        .collect();
    if let Some(last) = trace.samples.last() {
        let included = samples.len();
        if included == 0 || stride > 1 {
            samples.push(object(vec![
                ("time_s", number(last.time_s)),
                ("frequency_hz", number(last.frequency_hz)),
                ("deviation_pu", number(last.deviation_pu)),
                ("mechanical_mw", number(last.mechanical_mw)),
                ("electrical_mw", number(last.electrical_mw)),
                ("inertia_h", number(last.inertia_h)),
                ("kinetic_mj", number(last.kinetic_mj)),
            ]));
        }
    }
    object(vec![
        ("duration_s", number(trace.duration_s)),
        ("dt_s", number(trace.dt_s)),
        ("initial_deviation_pu", number(trace.initial_deviation_pu)),
        ("final_deviation_pu", number(trace.final_deviation_pu)),
        ("final_hz", number(trace.final_hz())),
        ("min_hz", number(trace.min_hz)),
        ("max_hz", number(trace.max_hz)),
        ("max_rocof_hz_per_s", number(trace.max_rocof_hz_per_s())),
        ("kinetic_change_mj", number(trace.kinetic_change_mj())),
        (
            "net_energy_injected_mj",
            number(trace.net_energy_injected_mj),
        ),
        (
            "work_mechanical_minus_electrical_mj",
            number(trace.mechanical_minus_electrical_work_mj()),
        ),
        ("samples", Value::Array(samples)),
    ])
}

/// Render a status name for an arbitrary status enum.
pub fn solve_status(status: SolveStatus) -> Value {
    string(status.as_str())
}

#[cfg(test)]
mod tests {
    use super::*;
    use grid_dispatch::ContingencyOptions;
    use grid_dynamics::{BreakerPanel, FrequencySimulator, ProtectionEngine};
    use grid_model::demo;
    use grid_solver::{compute_flows, solve_load_flow, SystemBase};

    fn solved(network: &Network) -> (SystemBase, LoadFlow, FlowResult) {
        let base = SystemBase::from_network(network);
        let flow = solve_load_flow(network, &base, &LoadFlowOptions::default()).expect("solve");
        let flows = compute_flows(network, &base, &flow).expect("flows");
        (base, flow, flows)
    }

    #[test]
    fn state_renderers_are_well_formed() {
        let network = demo::three_bus().expect("demo");
        let (base, flow, flows) = solved(&network);
        let summary = summary(&network);
        assert_eq!(summary.get("buses").and_then(Value::as_i64), Some(3));
        let solve_value = solve(&flow);
        assert_eq!(
            solve_value.get("status").and_then(Value::as_str),
            Some("converged")
        );
        assert_eq!(
            solve_value
                .get("buses")
                .and_then(Value::as_array)
                .map(<[Value]>::len),
            Some(3)
        );
        let flow_value = super::flows(&flows);
        assert!(flow_value
            .get("branches")
            .and_then(Value::as_array)
            .is_some());
        assert!(flow_value
            .get("balance_residual_mw")
            .and_then(Value::as_f64)
            .is_some());
        assert!(
            network_json::parse_str(&crate::json::to_string(&super::network(&network))).is_ok()
        );
        assert!(solve_options(&LoadFlowOptions::default())
            .get("tolerance")
            .and_then(Value::as_f64)
            .is_some());
        let _ = base;
    }

    #[test]
    fn protection_and_breakers_render() {
        let network = demo::three_bus().expect("demo");
        let engine = ProtectionEngine::standard(&network).expect("relays");
        let panel = BreakerPanel::from_network(&network);
        let protection_value = protection(&engine);
        assert!(protection_value
            .get("count")
            .and_then(Value::as_i64)
            .is_some_and(|count| count > 0));
        let breaker_value = breakers(&panel, &network);
        assert!(breaker_value
            .get("devices")
            .and_then(Value::as_array)
            .is_some_and(|devices| !devices.is_empty()));
    }

    #[test]
    fn dispatch_and_contingency_render() {
        let network = demo::three_bus().expect("demo");
        let result = grid_dispatch::dispatch(
            &network,
            &grid_dispatch::DispatchOptions {
                demand_mw: 150.0,
                ..Default::default()
            },
        )
        .expect("dispatch");
        let value = dispatch(&result);
        assert_eq!(value.get("status").and_then(Value::as_str), Some("optimal"));
        let base = SystemBase::from_network(&network);
        let report = grid_dispatch::analyse(
            &network,
            &base,
            &ContingencyOptions {
                include_generators: false,
                ..Default::default()
            },
        )
        .expect("study");
        let value = contingency(&report);
        assert_eq!(
            value
                .get("results")
                .and_then(Value::as_array)
                .map(<[Value]>::len),
            Some(3)
        );
        assert!(value.get("base").is_some());
    }

    #[test]
    fn frequency_renderer_decimates() {
        let network = demo::three_bus().expect("demo");
        let (base, flow, flows) = solved(&network);
        let mut simulator =
            FrequencySimulator::from_load_flow(&network, base, &flow, &flows, 1.0).expect("sim");
        simulator.apply_load_step(10.0).expect("step");
        let trace = simulator.advance(10.0, 0.01, 1).expect("trace");
        let value = frequency(&trace);
        let samples = value
            .get("samples")
            .and_then(Value::as_array)
            .expect("samples");
        assert!(samples.len() <= MAX_UI_SAMPLES + 1);
        assert!(value.get("min_hz").and_then(Value::as_f64).is_some());
        assert!(value
            .get("max_rocof_hz_per_s")
            .and_then(Value::as_f64)
            .is_some());
    }

    #[test]
    fn events_are_bounded() {
        use grid_dynamics::EventKind;
        let mut log = EventLog::new(10);
        for index in 0..30 {
            log.record(index as f64, EventKind::Info, format!("event {index}"));
        }
        let value = events(&log, 5);
        assert_eq!(value.as_array().map(<[Value]>::len), Some(5));
    }
}
