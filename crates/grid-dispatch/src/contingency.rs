//! N-1 contingency analysis.
//!
//! Each contingency clones the network, removes one element and solves the
//! case. Results are classified as secure, violating, islanded or
//! non-convergent. A failed solve is never reported as secure.

use grid_model::generator::Generator;
use grid_model::ids::{GeneratorId, LineId, TransformerId};
use grid_model::line::ElementStatus;
use grid_model::{BusId, BusKind, Network};

use grid_solver::{
    compute_flows, solve_load_flow, BranchRef, FlowResult, LoadFlow, LoadFlowOptions, SolverError,
    SystemBase,
};

use crate::error::DispatchError;

/// Hard cap on violations recorded per contingency.
pub const MAX_VIOLATIONS_PER_CASE: usize = 128;

/// One N-1 target.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ContingencyKind {
    /// Outage of a transmission line.
    Line(LineId),
    /// Outage of a transformer.
    Transformer(TransformerId),
    /// Outage of a generator.
    Generator(GeneratorId),
}

impl ContingencyKind {
    /// Stable kind tag.
    pub const fn kind(self) -> &'static str {
        match self {
            Self::Line(_) => "line",
            Self::Transformer(_) => "transformer",
            Self::Generator(_) => "generator",
        }
    }

    /// Raw identifier.
    pub const fn raw(self) -> u32 {
        match self {
            Self::Line(id) => id.raw(),
            Self::Transformer(id) => id.raw(),
            Self::Generator(id) => id.raw(),
        }
    }

    /// Human-readable label.
    pub fn label(self) -> String {
        format!("{}-{}", self.kind(), self.raw())
    }
}

/// Options controlling a contingency study.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ContingencyOptions {
    /// Branch loading limit in percent.
    pub loading_limit_percent: f64,
    /// Include generator outages.
    pub include_generators: bool,
    /// Maximum number of contingencies to evaluate.
    pub max_contingencies: usize,
    /// Load-flow options for each case.
    pub solve: LoadFlowOptions,
}

impl Default for ContingencyOptions {
    fn default() -> Self {
        Self {
            loading_limit_percent: 100.0,
            include_generators: true,
            max_contingencies: 500,
            solve: LoadFlowOptions::default(),
        }
    }
}

impl ContingencyOptions {
    /// Validate options.
    pub fn validate(&self) -> Result<(), DispatchError> {
        if !self.loading_limit_percent.is_finite()
            || !(1.0..=500.0).contains(&self.loading_limit_percent)
        {
            return Err(DispatchError::InvalidValue {
                field: "loading_limit_percent",
                value: self.loading_limit_percent,
            });
        }
        if self.max_contingencies == 0 || self.max_contingencies > 5_000 {
            return Err(DispatchError::InvalidValue {
                field: "max_contingencies",
                value: self.max_contingencies as f64,
            });
        }
        self.solve
            .validate()
            .map_err(|_| DispatchError::InvalidValue {
                field: "solve_options",
                value: f64::NAN,
            })?;
        Ok(())
    }
}

/// Violation category.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ViolationKind {
    /// Voltage below the bus minimum.
    VoltageLow,
    /// Voltage above the bus maximum.
    VoltageHigh,
    /// Branch loading above the study limit.
    Overload,
}

impl ViolationKind {
    /// Stable tag.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::VoltageLow => "voltage_low",
            Self::VoltageHigh => "voltage_high",
            Self::Overload => "overload",
        }
    }
}

/// Device associated with a violation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ViolationTarget {
    /// Bus voltage.
    Bus(BusId),
    /// Branch loading.
    Branch(BranchRef),
}

/// One limit violation.
#[derive(Clone, Debug, PartialEq)]
pub struct Violation {
    /// Category.
    pub kind: ViolationKind,
    /// Offending device.
    pub target: ViolationTarget,
    /// Measured value.
    pub value: f64,
    /// Limit that was exceeded.
    pub limit: f64,
}

impl Violation {
    /// Human-readable description.
    pub fn message(&self) -> String {
        match self.target {
            ViolationTarget::Bus(bus) => format!(
                "{} at {}: {:.4} pu (limit {:.4})",
                self.kind.as_str(),
                bus,
                self.value,
                self.limit
            ),
            ViolationTarget::Branch(branch) => format!(
                "{} at {} {}: {:.2}% (limit {:.2}%)",
                self.kind.as_str(),
                branch.kind(),
                branch.raw(),
                self.value,
                self.limit
            ),
        }
    }
}

/// Contingency classification.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ContingencyStatus {
    /// Converged with no limit violations.
    Secure,
    /// Converged with at least one limit violation.
    Violation,
    /// Outage split the network into an island without a slack reference.
    Islanded,
    /// Newton or the flow calculation failed to converge.
    NotConverged,
    /// The case could not be formulated (for example invalid parameters).
    Invalid,
}

impl ContingencyStatus {
    /// Stable tag.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Secure => "secure",
            Self::Violation => "violation",
            Self::Islanded => "islanded",
            Self::NotConverged => "not_converged",
            Self::Invalid => "invalid",
        }
    }
}

/// Result for one contingency.
#[derive(Clone, Debug)]
pub struct ContingencyResult {
    /// Outaged element.
    pub kind: ContingencyKind,
    /// Label such as `line-1`.
    pub label: String,
    /// Classification.
    pub status: ContingencyStatus,
    /// Violations in deterministic order (voltage then loading, network order).
    pub violations: Vec<Violation>,
    /// Lowest voltage in the post-contingency case.
    pub min_voltage_pu: f64,
    /// Highest voltage in the post-contingency case.
    pub max_voltage_pu: f64,
    /// Maximum branch loading in percent.
    pub max_loading_percent: f64,
    /// Number of electrical islands after the outage.
    pub islands: usize,
    /// Buses in islands without a slack, summed.
    pub unpowered_buses: usize,
}

/// Base-case summary and full set of contingency results.
#[derive(Clone, Debug)]
pub struct ContingencyReport {
    /// Base-case voltage minimum.
    pub base_min_voltage_pu: f64,
    /// Base-case voltage maximum.
    pub base_max_voltage_pu: f64,
    /// Base-case maximum loading in percent.
    pub base_max_loading_percent: f64,
    /// Base-case violations.
    pub base_violations: Vec<Violation>,
    /// True when the base case itself is within limits.
    pub base_secure: bool,
    /// Results in deterministic enumeration order.
    pub results: Vec<ContingencyResult>,
    /// Number secure.
    pub secure: usize,
    /// Number with violations.
    pub violating: usize,
    /// Number islanded.
    pub islanded: usize,
    /// Number non-convergent.
    pub not_converged: usize,
    /// Number invalid.
    pub invalid: usize,
    /// True when no contingency is unsafe.
    pub n1_secure: bool,
}

impl ContingencyReport {
    /// Results with any non-secure classification.
    pub fn unsafe_results(&self) -> Vec<&ContingencyResult> {
        self.results
            .iter()
            .filter(|result| result.status != ContingencyStatus::Secure)
            .collect()
    }
}

/// Enumerate N-1 targets in deterministic order.
pub fn enumerate(network: &Network, include_generators: bool) -> Vec<ContingencyKind> {
    let mut targets = Vec::new();
    for line in network.lines() {
        if line.is_closed() {
            targets.push(ContingencyKind::Line(line.id));
        }
    }
    for transformer in network.transformers() {
        if transformer.is_closed() {
            targets.push(ContingencyKind::Transformer(transformer.id));
        }
    }
    if include_generators {
        for generator in network.generators() {
            if generator.in_service {
                targets.push(ContingencyKind::Generator(generator.id));
            }
        }
    }
    targets
}

/// Run a full N-1 study.
pub fn analyse(
    network: &Network,
    base: &SystemBase,
    options: &ContingencyOptions,
) -> Result<ContingencyReport, DispatchError> {
    options.validate()?;
    network.validate().map_err(DispatchError::Model)?;
    let targets = enumerate(network, options.include_generators);
    if targets.len() > options.max_contingencies {
        return Err(DispatchError::TooManyContingencies {
            requested: targets.len(),
            max: options.max_contingencies,
        });
    }
    let (base_flow, base_flows) = base_case(network, base, options)?;
    let mut base_violations = Vec::new();
    collect_violations(
        network,
        &base_flow,
        &base_flows,
        options,
        &mut base_violations,
    );
    let mut report = ContingencyReport {
        base_min_voltage_pu: base_flows.min_voltage_pu,
        base_max_voltage_pu: base_flows.max_voltage_pu,
        base_max_loading_percent: base_flows.max_loading_percent,
        base_secure: base_violations.is_empty(),
        base_violations,
        results: Vec::with_capacity(targets.len()),
        secure: 0,
        violating: 0,
        islanded: 0,
        not_converged: 0,
        invalid: 0,
        n1_secure: true,
    };
    for target in targets {
        let result = evaluate(network, base, target, options)?;
        match result.status {
            ContingencyStatus::Secure => {
                report.secure += 1;
            }
            ContingencyStatus::Violation => {
                report.violating += 1;
                report.n1_secure = false;
            }
            ContingencyStatus::Islanded => {
                report.islanded += 1;
                report.n1_secure = false;
            }
            ContingencyStatus::NotConverged => {
                report.not_converged += 1;
                report.n1_secure = false;
            }
            ContingencyStatus::Invalid => {
                report.invalid += 1;
                report.n1_secure = false;
            }
        }
        report.results.push(result);
    }
    Ok(report)
}

/// Evaluate one contingency.
pub fn evaluate(
    network: &Network,
    base: &SystemBase,
    target: ContingencyKind,
    options: &ContingencyOptions,
) -> Result<ContingencyResult, DispatchError> {
    options.validate()?;
    let mut case = network.clone();
    match target {
        ContingencyKind::Line(id) => {
            case.set_line_status(id, ElementStatus::Open)
                .map_err(|_| DispatchError::TargetOutOfService { target: "line" })?;
        }
        ContingencyKind::Transformer(id) => {
            case.set_transformer_status(id, ElementStatus::Open)
                .map_err(|_| DispatchError::TargetOutOfService {
                    target: "transformer",
                })?;
        }
        ContingencyKind::Generator(id) => {
            let generator = case
                .generator(id)
                .ok_or(DispatchError::TargetOutOfService {
                    target: "generator",
                })?
                .clone();
            case.set_generator_service(id, false).map_err(|_| {
                DispatchError::TargetOutOfService {
                    target: "generator",
                }
            })?;
            // A PV bus with no remaining generator cannot hold voltage and is
            // solved as constant power. A slack bus keeps its external-grid
            // reference convention.
            if let Some(bus) = case.bus(generator.bus) {
                if bus.kind == BusKind::Pv
                    && !case
                        .generators()
                        .iter()
                        .any(|other| other.in_service && other.bus == generator.bus)
                {
                    case.set_bus_kind(generator.bus, BusKind::Pq).map_err(|_| {
                        DispatchError::TargetOutOfService {
                            target: "generator bus",
                        }
                    })?;
                }
            }
        }
    }
    let topology = case.topology();
    let unpowered_buses = topology
        .islands_without_reference()
        .iter()
        .map(|island| island.size())
        .sum();
    if unpowered_buses > 0 {
        return Ok(ContingencyResult {
            kind: target,
            label: target.label(),
            status: ContingencyStatus::Islanded,
            violations: Vec::new(),
            min_voltage_pu: 0.0,
            max_voltage_pu: 0.0,
            max_loading_percent: 0.0,
            islands: topology.island_count(),
            unpowered_buses,
        });
    }
    let flow = match solve_load_flow(&case, base, &options.solve) {
        Ok(flow) if flow.converged() => flow,
        Ok(_) => {
            return Ok(failure_result(
                target,
                ContingencyStatus::NotConverged,
                topology.island_count(),
                0.0,
                0.0,
                0.0,
            ))
        }
        Err(SolverError::Model(_)) | Err(SolverError::BranchParameter { .. }) => {
            return Ok(failure_result(
                target,
                ContingencyStatus::Invalid,
                topology.island_count(),
                0.0,
                0.0,
                0.0,
            ))
        }
        Err(_) => {
            return Ok(failure_result(
                target,
                ContingencyStatus::NotConverged,
                topology.island_count(),
                0.0,
                0.0,
                0.0,
            ))
        }
    };
    let flows = match compute_flows(&case, base, &flow) {
        Ok(flows) => flows,
        Err(_) => {
            return Ok(failure_result(
                target,
                ContingencyStatus::NotConverged,
                topology.island_count(),
                0.0,
                0.0,
                0.0,
            ))
        }
    };
    let mut violations = Vec::new();
    collect_violations(&case, &flow, &flows, options, &mut violations);
    let status = if violations.is_empty() {
        ContingencyStatus::Secure
    } else {
        ContingencyStatus::Violation
    };
    Ok(ContingencyResult {
        kind: target,
        label: target.label(),
        status,
        violations,
        min_voltage_pu: flows.min_voltage_pu,
        max_voltage_pu: flows.max_voltage_pu,
        max_loading_percent: flows.max_loading_percent,
        islands: topology.island_count(),
        unpowered_buses,
    })
}

fn base_case(
    network: &Network,
    base: &SystemBase,
    options: &ContingencyOptions,
) -> Result<(LoadFlow, FlowResult), DispatchError> {
    let flow = solve_load_flow(network, base, &options.solve)
        .map_err(|_| DispatchError::BaseCaseNotConverged)?;
    if !flow.converged() {
        return Err(DispatchError::BaseCaseNotConverged);
    }
    let flows =
        compute_flows(network, base, &flow).map_err(|_| DispatchError::BaseCaseNotConverged)?;
    Ok((flow, flows))
}

fn failure_result(
    target: ContingencyKind,
    status: ContingencyStatus,
    islands: usize,
    min_voltage_pu: f64,
    max_voltage_pu: f64,
    max_loading_percent: f64,
) -> ContingencyResult {
    ContingencyResult {
        kind: target,
        label: target.label(),
        status,
        violations: Vec::new(),
        min_voltage_pu,
        max_voltage_pu,
        max_loading_percent,
        islands,
        unpowered_buses: 0,
    }
}

fn collect_violations(
    network: &Network,
    solution: &LoadFlow,
    flows: &FlowResult,
    options: &ContingencyOptions,
    violations: &mut Vec<Violation>,
) {
    for bus in network.buses() {
        let Some(result) = solution.bus(bus.id) else {
            continue;
        };
        if violations.len() >= MAX_VIOLATIONS_PER_CASE {
            return;
        }
        if result.vm_pu < bus.voltage_min_pu {
            violations.push(Violation {
                kind: ViolationKind::VoltageLow,
                target: ViolationTarget::Bus(bus.id),
                value: result.vm_pu,
                limit: bus.voltage_min_pu,
            });
        } else if result.vm_pu > bus.voltage_max_pu {
            violations.push(Violation {
                kind: ViolationKind::VoltageHigh,
                target: ViolationTarget::Bus(bus.id),
                value: result.vm_pu,
                limit: bus.voltage_max_pu,
            });
        }
    }
    for branch in &flows.branches {
        if violations.len() >= MAX_VIOLATIONS_PER_CASE {
            return;
        }
        if branch.loading_percent > options.loading_limit_percent {
            violations.push(Violation {
                kind: ViolationKind::Overload,
                target: ViolationTarget::Branch(branch.branch),
                value: branch.loading_percent,
                limit: options.loading_limit_percent,
            });
        }
    }
}

/// Generator outage helper used by scenario code.
pub fn generator_targets(network: &Network) -> Vec<ContingencyKind> {
    network
        .generators()
        .iter()
        .filter(|generator: &&Generator| generator.in_service)
        .map(|generator| ContingencyKind::Generator(generator.id))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use grid_model::bus::Bus;
    use grid_model::demo;
    use grid_model::generator::Generator;
    use grid_model::ids::GeneratorId;
    use grid_model::line::Line;
    use grid_model::load::Load;
    use grid_model::BusKind;

    fn parallel_network(rating_mva: f64) -> Network {
        let mut network = Network::new("Parallel").expect("network");
        network
            .add_bus(Bus::new(BusId::from_raw(0), "Source", 110.0, BusKind::Slack).expect("bus"))
            .expect("bus");
        network
            .add_bus(Bus::new(BusId::from_raw(1), "Load", 110.0, BusKind::Pq).expect("bus"))
            .expect("bus");
        for id in 0..2 {
            network
                .add_line(
                    Line::new(
                        grid_model::LineId::from_raw(id),
                        format!("P{id}"),
                        BusId::from_raw(0),
                        BusId::from_raw(1),
                        0.5,
                        8.0,
                    )
                    .expect("line")
                    .with_rating(rating_mva)
                    .expect("rating"),
                )
                .expect("line");
        }
        network
            .add_generator(
                Generator::new(
                    GeneratorId::from_raw(0),
                    "G",
                    BusId::from_raw(0),
                    120.0,
                    200.0,
                )
                .expect("gen"),
            )
            .expect("gen");
        network
            .add_load(
                Load::new(
                    grid_model::ids::LoadId::from_raw(0),
                    "L",
                    BusId::from_raw(1),
                    120.0,
                    20.0,
                )
                .expect("load"),
            )
            .expect("load");
        network
    }

    #[test]
    fn radial_line_outage_is_islanding() {
        let network = demo::two_bus().expect("demo");
        let base = SystemBase::from_network(&network);
        let options = ContingencyOptions {
            include_generators: false,
            ..ContingencyOptions::default()
        };
        let report = analyse(&network, &base, &options).expect("study");
        assert_eq!(report.results.len(), 1);
        assert_eq!(report.results[0].status, ContingencyStatus::Islanded);
        assert_eq!(report.islanded, 1);
        assert!(!report.n1_secure);
    }

    #[test]
    fn parallel_line_outage_overloads_the_remaining_line() {
        let network = parallel_network(100.0);
        let base = SystemBase::from_network(&network);
        let options = ContingencyOptions {
            include_generators: false,
            ..ContingencyOptions::default()
        };
        let report = analyse(&network, &base, &options).expect("study");
        assert!(report.base_secure);
        assert_eq!(report.results.len(), 2);
        assert!(report
            .results
            .iter()
            .all(|r| r.status == ContingencyStatus::Violation));
        assert!(report.results.iter().any(|r| r
            .violations
            .iter()
            .any(|v| v.kind == ViolationKind::Overload)));
        assert_eq!(report.violating, 2);
        assert!(report.results[0].max_loading_percent > 100.0);
    }

    #[test]
    fn three_bus_study_classifies_every_case() {
        let network = demo::three_bus().expect("demo");
        let base = SystemBase::from_network(&network);
        let report = analyse(&network, &base, &ContingencyOptions::default()).expect("study");
        assert_eq!(report.results.len(), 5);
        let total = report.secure
            + report.violating
            + report.islanded
            + report.not_converged
            + report.invalid;
        assert_eq!(total, 5);
        assert!(report.secure >= 1);
        for result in &report.results {
            if result.status == ContingencyStatus::Secure {
                assert!(result.violations.is_empty());
            }
            if result.status == ContingencyStatus::Violation {
                assert!(!result.violations.is_empty());
            }
        }
    }

    #[test]
    fn generator_outage_secures_voltage_hold_gracefully() {
        let network = demo::three_bus().expect("demo");
        let base = SystemBase::from_network(&network);
        let result = evaluate(
            &network,
            &base,
            ContingencyKind::Generator(GeneratorId::from_raw(1)),
            &ContingencyOptions::default(),
        )
        .expect("case");
        assert!(matches!(
            result.status,
            ContingencyStatus::Secure
                | ContingencyStatus::Violation
                | ContingencyStatus::Islanded
                | ContingencyStatus::NotConverged
        ));
        assert_ne!(result.status, ContingencyStatus::Invalid);
    }

    #[test]
    fn enumeration_order_is_deterministic() {
        let network = demo::three_bus().expect("demo");
        let first = enumerate(&network, true);
        let second = enumerate(&network, true);
        assert_eq!(first, second);
        assert_eq!(first.len(), 5);
        let no_generators = enumerate(&network, false);
        assert_eq!(no_generators.len(), 3);
    }

    #[test]
    fn study_size_limit_is_enforced() {
        let network = demo::three_bus().expect("demo");
        let base = SystemBase::from_network(&network);
        let options = ContingencyOptions {
            max_contingencies: 2,
            ..ContingencyOptions::default()
        };
        assert!(matches!(
            analyse(&network, &base, &options),
            Err(DispatchError::TooManyContingencies { .. })
        ));
    }

    #[test]
    fn base_case_must_converge() {
        let mut network = demo::two_bus().expect("demo");
        network
            .set_line_status(grid_model::LineId::from_raw(0), ElementStatus::Open)
            .expect("status");
        let base = SystemBase::from_network(&network);
        let options = ContingencyOptions {
            include_generators: false,
            ..ContingencyOptions::default()
        };
        assert!(analyse(&network, &base, &options).is_err());
    }

    #[test]
    fn invalid_options_rejected() {
        let network = demo::two_bus().expect("demo");
        let base = SystemBase::from_network(&network);
        let options = ContingencyOptions {
            loading_limit_percent: 0.0,
            ..ContingencyOptions::default()
        };
        assert!(analyse(&network, &base, &options).is_err());
    }
}
