//! Newton–Raphson AC load flow.
//!
//! Formulation: polar voltages, active-power mismatches for every non-slack
//! bus and reactive-power mismatches for every PQ bus. The Jacobian is dense
//! but assembled from the sparse Y-bus. Numerical failure is reported with a
//! status and residual history; this module never claims convergence when the
//! mismatch is above tolerance.

use std::fmt;

use grid_model::{BusId, BusKind, Network};

use crate::admittance::YBus;
use crate::error::SolverError;
use crate::linear::{solve as solve_linear, LinearError, Matrix};
use crate::per_unit::{Injections, SystemBase};

/// Dense Jacobian limit (two equations per bus).
pub const MAX_SOLVER_BUSES: usize = 300;

/// Default mismatch tolerance in per unit.
pub const DEFAULT_TOLERANCE: f64 = 1.0e-8;

/// Options controlling the Newton iteration.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LoadFlowOptions {
    /// Maximum Newton iterations per solve attempt.
    pub max_iterations: usize,
    /// Convergence tolerance on the largest power mismatch in per unit.
    pub tolerance: f64,
    /// Whether PV reactive limits are enforced by switching to PQ.
    pub enforce_q_limits: bool,
    /// Maximum number of PV-to-PQ switches before declaring a cycle.
    pub max_q_limit_switches: usize,
    /// Newton damping factor in (0, 1].
    pub damping: f64,
    /// Maximum angle update per iteration in radians.
    pub max_angle_step_rad: f64,
    /// Maximum voltage magnitude update per iteration in per unit.
    pub max_voltage_step_pu: f64,
}

impl Default for LoadFlowOptions {
    fn default() -> Self {
        Self {
            max_iterations: 30,
            tolerance: DEFAULT_TOLERANCE,
            enforce_q_limits: true,
            max_q_limit_switches: 10,
            damping: 1.0,
            max_angle_step_rad: 0.5,
            max_voltage_step_pu: 0.2,
        }
    }
}

impl LoadFlowOptions {
    /// Validate option ranges.
    pub fn validate(&self) -> Result<(), SolverError> {
        let check = |name: &'static str, value: f64, min: f64, max: f64| {
            if !value.is_finite() || value < min || value > max {
                Err(SolverError::InvalidOption { name, value })
            } else {
                Ok(())
            }
        };
        if self.max_iterations == 0 || self.max_iterations > 200 {
            return Err(SolverError::InvalidOption {
                name: "max_iterations",
                value: self.max_iterations as f64,
            });
        }
        check("tolerance", self.tolerance, 1.0e-12, 1.0e-2)?;
        check("damping", self.damping, 0.05, 1.0)?;
        check("max_angle_step_rad", self.max_angle_step_rad, 1.0e-3, 2.0)?;
        check("max_voltage_step_pu", self.max_voltage_step_pu, 1.0e-4, 1.0)?;
        if self.max_q_limit_switches > 100 {
            return Err(SolverError::InvalidOption {
                name: "max_q_limit_switches",
                value: self.max_q_limit_switches as f64,
            });
        }
        Ok(())
    }
}

/// Outcome of a load-flow attempt.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SolveStatus {
    /// Largest mismatch is at or below tolerance.
    Converged,
    /// Iteration budget was exhausted.
    MaxIterations,
    /// The Jacobian was singular at a Newton step.
    SingularJacobian,
    /// A Newton update produced non-finite numbers or an extreme voltage.
    NumericalFailure,
    /// Reactive-limit switching exceeded its budget.
    QLimitCycle,
}

impl SolveStatus {
    /// True only for [`SolveStatus::Converged`].
    pub const fn is_converged(self) -> bool {
        matches!(self, Self::Converged)
    }

    /// Stable lowercase status used by JSON and the UI.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Converged => "converged",
            Self::MaxIterations => "max_iterations",
            Self::SingularJacobian => "singular_jacobian",
            Self::NumericalFailure => "numerical_failure",
            Self::QLimitCycle => "q_limit_cycle",
        }
    }
}

impl fmt::Display for SolveStatus {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Solved or attempted voltage state for one bus.
#[derive(Clone, Debug, PartialEq)]
pub struct BusSolution {
    /// Bus identifier.
    pub bus: BusId,
    /// Original load-flow kind.
    pub kind: BusKind,
    /// Voltage magnitude in per unit.
    pub vm_pu: f64,
    /// Voltage angle in radians.
    pub va_rad: f64,
    /// Net active injection into the network in MW.
    pub p_injection_mw: f64,
    /// Net reactive injection into the network in MVAr.
    pub q_injection_mvar: f64,
    /// Generator active output in MW (slack and PV are solved; PQ is scheduled).
    pub p_generation_mw: f64,
    /// Generator reactive output in MVAr.
    pub q_generation_mvar: f64,
    /// Online load active power in MW.
    pub load_mw: f64,
    /// Online load reactive power in MVAr.
    pub load_mvar: f64,
    /// True when voltage lies within the bus operating limits.
    pub voltage_ok: bool,
    /// True when a reactive limit forced this bus to PQ.
    pub q_limited: bool,
}

impl BusSolution {
    /// Voltage angle in degrees.
    pub fn va_deg(&self) -> f64 {
        self.va_rad.to_degrees()
    }
}

/// Complete load-flow result, including failure diagnostics.
#[derive(Clone, Debug)]
pub struct LoadFlow {
    /// Terminal status.
    pub status: SolveStatus,
    /// Total Newton iterations across all Q-limit restarts.
    pub iterations: usize,
    /// Number of PV-to-PQ restarts.
    pub restarts: usize,
    /// Largest mismatch per iteration in the final attempt, in per unit.
    pub residual_history: Vec<f64>,
    /// Bus results in network order.
    pub buses: Vec<BusSolution>,
    /// Buses whose reactive limits were enforced.
    pub q_limited: Vec<BusId>,
}

impl LoadFlow {
    /// True only when converged.
    pub fn converged(&self) -> bool {
        self.status.is_converged()
    }

    /// Final mismatch of the final attempt in per unit.
    ///
    /// For a converged result this is at or below the configured tolerance.
    pub fn max_mismatch(&self) -> f64 {
        self.residual_history
            .last()
            .copied()
            .unwrap_or(f64::INFINITY)
    }

    /// Worst mismatch observed in the residual history.
    pub fn worst_mismatch(&self) -> f64 {
        self.residual_history
            .iter()
            .copied()
            .fold(0.0_f64, f64::max)
    }

    /// Find a bus result.
    pub fn bus(&self, id: BusId) -> Option<&BusSolution> {
        self.buses.iter().find(|b| b.bus == id)
    }

    /// Sum of solved generator active power in MW.
    pub fn total_generation_mw(&self) -> f64 {
        self.buses.iter().map(|b| b.p_generation_mw).sum()
    }

    /// Sum of solved generator reactive power in MVAr.
    pub fn total_generation_mvar(&self) -> f64 {
        self.buses.iter().map(|b| b.q_generation_mvar).sum()
    }

    /// Sum of online loads in MW.
    pub fn total_load_mw(&self) -> f64 {
        self.buses.iter().map(|b| b.load_mw).sum()
    }

    /// Voltage limit violations.
    pub fn voltage_violations(&self) -> Vec<&BusSolution> {
        self.buses.iter().filter(|b| !b.voltage_ok).collect()
    }
}

/// Solve the network's AC load flow.
pub fn solve(
    network: &Network,
    base: &SystemBase,
    options: &LoadFlowOptions,
) -> Result<LoadFlow, SolverError> {
    options.validate()?;
    network.validate().map_err(SolverError::Model)?;
    let count = network.buses().len();
    if count == 0 {
        return Err(SolverError::NoSlack);
    }
    if count > MAX_SOLVER_BUSES {
        return Err(SolverError::TooManyBuses {
            count,
            max: MAX_SOLVER_BUSES,
        });
    }
    let topology = network.topology();
    let unpowered: usize = topology
        .islands_without_reference()
        .iter()
        .map(|island| island.size())
        .sum();
    if unpowered > 0 {
        return Err(SolverError::IslandWithoutReference { buses: unpowered });
    }
    for bus in network.buses() {
        if bus.kind == BusKind::Pv {
            let has_generator = network
                .generators()
                .iter()
                .any(|g| g.in_service && g.bus == bus.id);
            if !has_generator {
                return Err(SolverError::PvWithoutGeneration { bus: bus.id });
            }
        }
    }
    let injections = Injections::from_network(network, base);
    let ybus = YBus::build(network, base)?;
    let mut kinds: Vec<BusKind> = network.buses().iter().map(|b| b.kind).collect();
    let mut q_overrides: Vec<Option<f64>> = vec![None; count];
    let mut q_limited = Vec::new();
    let mut total_iterations = 0usize;
    let mut restarts = 0usize;
    let mut warm_start: Option<(Vec<f64>, Vec<f64>)> = None;
    solve_with_q_limits(
        network,
        base,
        options,
        &injections,
        &ybus,
        &mut kinds,
        &mut q_overrides,
        &mut q_limited,
        &mut total_iterations,
        &mut restarts,
        &mut warm_start,
    )
}

#[allow(clippy::too_many_arguments)]
fn solve_with_q_limits(
    network: &Network,
    base: &SystemBase,
    options: &LoadFlowOptions,
    injections: &Injections,
    ybus: &YBus,
    kinds: &mut [BusKind],
    q_overrides: &mut [Option<f64>],
    q_limited: &mut Vec<BusId>,
    total_iterations: &mut usize,
    restarts: &mut usize,
    warm_start: &mut Option<(Vec<f64>, Vec<f64>)>,
) -> Result<LoadFlow, SolverError> {
    loop {
        let attempt = run_newton(
            network,
            options,
            injections,
            ybus,
            kinds,
            q_overrides,
            warm_start.as_ref(),
        )?;
        *total_iterations += attempt.iterations;
        if !attempt.status.is_converged() {
            return Ok(finalize(
                network,
                base,
                injections,
                ybus,
                q_limited,
                attempt,
                *total_iterations,
                *restarts,
            ));
        }
        if !options.enforce_q_limits {
            return Ok(finalize(
                network,
                base,
                injections,
                ybus,
                q_limited,
                attempt,
                *total_iterations,
                *restarts,
            ));
        }
        let (_, q_calc) = power_injections(ybus, &attempt.vm, &attempt.va);
        let mut violations = Vec::new();
        for (index, injection) in injections.buses.iter().enumerate() {
            if kinds[index] != BusKind::Pv {
                continue;
            }
            let q_gen_pu = q_calc[index] + injection.load_mvar / base.mva;
            let tolerance = 1.0e-7;
            if q_gen_pu > injection.q_max_pu + tolerance {
                violations.push((index, injection.q_max_pu));
            } else if q_gen_pu < injection.q_min_pu - tolerance {
                violations.push((index, injection.q_min_pu));
            }
        }
        if violations.is_empty() {
            return Ok(finalize(
                network,
                base,
                injections,
                ybus,
                q_limited,
                attempt,
                *total_iterations,
                *restarts,
            ));
        }
        if *restarts + violations.len() > options.max_q_limit_switches {
            let mut failed = attempt;
            failed.status = SolveStatus::QLimitCycle;
            return Ok(finalize(
                network,
                base,
                injections,
                ybus,
                q_limited,
                failed,
                *total_iterations,
                *restarts,
            ));
        }
        for (index, limit_pu) in violations {
            kinds[index] = BusKind::Pq;
            q_overrides[index] = Some(limit_pu - injections.buses[index].load_mvar / base.mva);
            q_limited.push(injections.buses[index].bus);
            *restarts += 1;
        }
        *warm_start = Some((attempt.vm.clone(), attempt.va.clone()));
    }
}

struct Attempt {
    status: SolveStatus,
    iterations: usize,
    residual_history: Vec<f64>,
    vm: Vec<f64>,
    va: Vec<f64>,
}

#[allow(clippy::too_many_arguments)]
fn run_newton(
    network: &Network,
    options: &LoadFlowOptions,
    injections: &Injections,
    ybus: &YBus,
    kinds: &[BusKind],
    q_overrides: &[Option<f64>],
    warm_start: Option<&(Vec<f64>, Vec<f64>)>,
) -> Result<Attempt, SolverError> {
    let n = ybus.dimension();
    let slack_index = network
        .buses()
        .iter()
        .position(|b| b.kind == BusKind::Slack)
        .ok_or(SolverError::NoSlack)?;
    let mut vm = vec![0.0; n];
    let mut va = vec![0.0; n];
    match warm_start {
        Some((warm_vm, warm_va)) if warm_vm.len() == n && warm_va.len() == n => {
            for index in 0..n {
                vm[index] = warm_vm[index].clamp(0.2, 2.5);
                va[index] = warm_va[index];
            }
        }
        _ => {
            for (index, bus) in network.buses().iter().enumerate() {
                vm[index] = if bus.has_fixed_voltage() {
                    bus.voltage_setpoint_pu
                } else {
                    1.0
                };
            }
        }
    }
    // The slack angle is the reference; warm starts may have drifted it.
    va[slack_index] = 0.0;

    let mut theta_index = vec![None; n];
    let mut voltage_index = vec![None; n];
    let mut p_rows = Vec::new();
    let mut q_rows = Vec::new();
    let mut next_theta = 0usize;
    for (index, slot) in theta_index.iter_mut().enumerate() {
        if index != slack_index {
            *slot = Some(next_theta);
            p_rows.push(index);
            next_theta += 1;
        }
    }
    for index in 0..n {
        if kinds[index] == BusKind::Pq {
            voltage_index[index] = Some(q_rows.len());
            q_rows.push(index);
        }
    }
    let m = p_rows.len() + q_rows.len();
    let mut residual_history = Vec::new();

    for iteration in 0..=options.max_iterations {
        let (p, q) = power_injections(ybus, &vm, &va);
        let mut mismatch = vec![0.0; m];
        for (row, &bus_index) in p_rows.iter().enumerate() {
            mismatch[row] = p[bus_index] - injections.buses[bus_index].p_pu;
        }
        for (offset, &bus_index) in q_rows.iter().enumerate() {
            let row = p_rows.len() + offset;
            let q_spec = q_overrides[bus_index].unwrap_or(injections.buses[bus_index].q_pu);
            mismatch[row] = q[bus_index] - q_spec;
        }
        let norm = mismatch
            .iter()
            .fold(0.0_f64, |acc, value| acc.max(value.abs()));
        residual_history.push(norm);
        if !norm.is_finite() {
            return Ok(Attempt {
                status: SolveStatus::NumericalFailure,
                iterations: iteration,
                residual_history,
                vm,
                va,
            });
        }
        if norm <= options.tolerance {
            return Ok(Attempt {
                status: SolveStatus::Converged,
                iterations: iteration,
                residual_history,
                vm,
                va,
            });
        }
        if iteration == options.max_iterations {
            return Ok(Attempt {
                status: SolveStatus::MaxIterations,
                iterations: iteration,
                residual_history,
                vm,
                va,
            });
        }
        let mut jacobian = Matrix::zeros(m, m)?;
        for (p_row, &i) in p_rows.iter().enumerate() {
            for (j, y) in ybus.row(i) {
                let j = *j;
                let (h, nn) = if j == i {
                    let h = -q[i] - y.im * vm[i] * vm[i];
                    let nn = p[i] / vm[i] + y.re * vm[i];
                    (h, nn)
                } else {
                    let angle = va[i] - va[j];
                    let sin = angle.sin();
                    let cos = angle.cos();
                    (
                        vm[i] * vm[j] * (y.re * sin - y.im * cos),
                        vm[i] * (y.re * cos + y.im * sin),
                    )
                };
                if let Some(column) = theta_index[j] {
                    jacobian.set(p_row, column, h)?;
                }
                if let Some(column) = voltage_index[j] {
                    jacobian.set(p_row, p_rows.len() + column, nn)?;
                }
            }
        }
        for (q_offset, &i) in q_rows.iter().enumerate() {
            let q_row = p_rows.len() + q_offset;
            for (j, y) in ybus.row(i) {
                let j = *j;
                let (mm, l) = if j == i {
                    let mm = p[i] - y.re * vm[i] * vm[i];
                    let l = q[i] / vm[i] - y.im * vm[i];
                    (mm, l)
                } else {
                    let angle = va[i] - va[j];
                    let sin = angle.sin();
                    let cos = angle.cos();
                    (
                        -vm[i] * vm[j] * (y.re * cos + y.im * sin),
                        vm[i] * (y.re * sin - y.im * cos),
                    )
                };
                if let Some(column) = theta_index[j] {
                    jacobian.set(q_row, column, mm)?;
                }
                if let Some(column) = voltage_index[j] {
                    jacobian.set(q_row, p_rows.len() + column, l)?;
                }
            }
        }
        let rhs: Vec<f64> = mismatch.iter().map(|value| -value).collect();
        let step = match solve_linear(&jacobian, &rhs) {
            Ok(step) => step,
            Err(LinearError::Singular { .. }) => {
                return Ok(Attempt {
                    status: SolveStatus::SingularJacobian,
                    iterations: iteration,
                    residual_history,
                    vm,
                    va,
                });
            }
            Err(error) => return Err(SolverError::Linear(error)),
        };
        let mut max_angle = 0.0_f64;
        let mut max_voltage = 0.0_f64;
        for (row, _) in p_rows.iter().enumerate() {
            max_angle = max_angle.max(step[row].abs());
        }
        for (offset, _) in q_rows.iter().enumerate() {
            max_voltage = max_voltage.max(step[p_rows.len() + offset].abs());
        }
        let angle_scale = if max_angle > options.max_angle_step_rad {
            options.damping * options.max_angle_step_rad / max_angle
        } else {
            options.damping
        };
        let voltage_scale = if max_voltage > options.max_voltage_step_pu {
            options.damping * options.max_voltage_step_pu / max_voltage
        } else {
            options.damping
        };
        for (row, &bus_index) in p_rows.iter().enumerate() {
            va[bus_index] += step[row] * angle_scale;
        }
        for (offset, &bus_index) in q_rows.iter().enumerate() {
            vm[bus_index] += step[p_rows.len() + offset] * voltage_scale;
        }
        if vm.iter().any(|v| !v.is_finite() || *v < 0.05 || *v > 3.0)
            || va.iter().any(|a| !a.is_finite())
        {
            return Ok(Attempt {
                status: SolveStatus::NumericalFailure,
                iterations: iteration + 1,
                residual_history,
                vm,
                va,
            });
        }
    }
    Ok(Attempt {
        status: SolveStatus::MaxIterations,
        iterations: options.max_iterations,
        residual_history,
        vm,
        va,
    })
}

#[allow(clippy::too_many_arguments)]
fn finalize(
    network: &Network,
    base: &SystemBase,
    injections: &Injections,
    ybus: &YBus,
    q_limited: &[BusId],
    attempt: Attempt,
    iterations: usize,
    restarts: usize,
) -> LoadFlow {
    let (p_calc, q_calc) = power_injections(ybus, &attempt.vm, &attempt.va);
    let mut buses = Vec::with_capacity(network.buses().len());
    for (index, bus) in network.buses().iter().enumerate() {
        let injection = &injections.buses[index];
        let p_mw = p_calc[index] * base.mva;
        let q_mvar = q_calc[index] * base.mva;
        let limited = q_limited.contains(&bus.id);
        buses.push(BusSolution {
            bus: bus.id,
            kind: bus.kind,
            vm_pu: attempt.vm[index],
            va_rad: attempt.va[index],
            p_injection_mw: p_mw,
            q_injection_mvar: q_mvar,
            p_generation_mw: p_mw + injection.load_mw,
            q_generation_mvar: q_mvar + injection.load_mvar,
            load_mw: injection.load_mw,
            load_mvar: injection.load_mvar,
            voltage_ok: attempt.vm[index] >= bus.voltage_min_pu
                && attempt.vm[index] <= bus.voltage_max_pu,
            q_limited: limited,
        });
    }
    LoadFlow {
        status: attempt.status,
        iterations,
        restarts,
        residual_history: attempt.residual_history,
        buses,
        q_limited: q_limited.to_vec(),
    }
}

fn power_injections(ybus: &YBus, vm: &[f64], va: &[f64]) -> (Vec<f64>, Vec<f64>) {
    let n = ybus.dimension();
    let mut p = vec![0.0; n];
    let mut q = vec![0.0; n];
    for i in 0..n {
        let mut p_sum = 0.0;
        let mut q_sum = 0.0;
        for (j, y) in ybus.row(i) {
            let angle = va[i] - va[*j];
            let sin = angle.sin();
            let cos = angle.cos();
            let vv = vm[i] * vm[*j];
            p_sum += vv * (y.re * cos + y.im * sin);
            q_sum += vv * (y.re * sin - y.im * cos);
        }
        p[i] = p_sum;
        q[i] = q_sum;
    }
    (p, q)
}

#[cfg(test)]
mod tests {
    use super::*;
    use grid_model::bus::Bus;
    use grid_model::demo;
    use grid_model::generator::Generator;
    use grid_model::ids::{GeneratorId, LineId, LoadId};
    use grid_model::line::Line;
    use grid_model::load::Load;
    use grid_model::{BusId, CostCurve};

    fn solve_demo(network: &Network) -> LoadFlow {
        let base = SystemBase::from_network(network);
        solve(network, &base, &LoadFlowOptions::default()).expect("formulated")
    }

    #[test]
    fn two_bus_converges_and_balances_power() {
        let network = demo::two_bus().expect("demo");
        let flow = solve_demo(&network);
        assert!(flow.converged(), "status {:?}", flow.status);
        assert!(flow.max_mismatch() <= DEFAULT_TOLERANCE);
        let slack = flow.bus(BusId::from_raw(0)).expect("slack");
        let load = flow.bus(BusId::from_raw(1)).expect("load");
        assert!((slack.vm_pu - 1.0).abs() < 1e-12);
        assert!(load.vm_pu < 1.0);
        // Solved generation exceeds load by the real loss.
        assert!(flow.total_generation_mw() > flow.total_load_mw());
        assert!(
            flow.bus(BusId::from_raw(1))
                .expect("load")
                .p_generation_mw
                .abs()
                < 1e-6
        );
    }

    #[test]
    fn three_bus_respects_pv_setpoint() {
        let network = demo::three_bus().expect("demo");
        let flow = solve_demo(&network);
        assert!(flow.converged(), "status {:?}", flow.status);
        let slack = flow.bus(BusId::from_raw(0)).expect("slack");
        let pv = flow.bus(BusId::from_raw(1)).expect("pv");
        assert!((slack.vm_pu - 1.02).abs() < 1e-12);
        assert!((pv.vm_pu - 1.01).abs() < 1e-10);
        assert!(pv.va_deg() < 0.0);
        assert!(pv.p_generation_mw > 0.0);
    }

    #[test]
    fn five_bus_with_transformer_converges() {
        let network = demo::five_bus().expect("demo");
        let base = SystemBase::from_network(&network);
        let flow = solve(&network, &base, &LoadFlowOptions::default()).expect("formulated");
        assert!(
            flow.converged(),
            "status {:?} residual {:?}",
            flow.status,
            flow.residual_history
        );
        assert!(flow.max_mismatch() <= DEFAULT_TOLERANCE);
        assert!(flow.buses.iter().all(|b| b.vm_pu > 0.8 && b.vm_pu < 1.2));
    }

    #[test]
    fn single_slack_bus_converges_immediately() {
        let mut network = Network::new("Single").expect("network");
        network
            .add_bus(Bus::new(BusId::from_raw(0), "Only", 110.0, BusKind::Slack).expect("bus"))
            .expect("bus");
        let flow = solve_demo(&network);
        assert!(flow.converged());
        assert_eq!(flow.iterations, 0);
        assert_eq!(flow.buses.len(), 1);
    }

    #[test]
    fn island_without_slack_is_rejected_before_newton() {
        let mut network = demo::two_bus().expect("demo");
        network
            .set_line_status(LineId::from_raw(0), grid_model::ElementStatus::Open)
            .expect("status");
        let base = SystemBase::from_network(&network);
        let error = solve(&network, &base, &LoadFlowOptions::default()).expect_err("island");
        assert!(matches!(error, SolverError::IslandWithoutReference { .. }));
    }

    #[test]
    fn invalid_options_are_rejected() {
        let network = demo::two_bus().expect("demo");
        let base = SystemBase::from_network(&network);
        let options = LoadFlowOptions {
            tolerance: 0.0,
            ..LoadFlowOptions::default()
        };
        assert!(matches!(
            solve(&network, &base, &options),
            Err(SolverError::InvalidOption { .. })
        ));
        let options = LoadFlowOptions {
            max_iterations: 0,
            ..LoadFlowOptions::default()
        };
        assert!(solve(&network, &base, &options).is_err());
    }

    #[test]
    fn non_convergence_is_explicit_and_bounded() {
        let network = demo::five_bus().expect("demo");
        let base = SystemBase::from_network(&network);
        let options = LoadFlowOptions {
            max_iterations: 1,
            tolerance: 1e-12,
            ..LoadFlowOptions::default()
        };
        let flow = solve(&network, &base, &options).expect("formulated");
        assert!(!flow.converged());
        assert_eq!(flow.status, SolveStatus::MaxIterations);
        assert!(!flow.residual_history.is_empty());
        assert!(flow.max_mismatch() > options.tolerance);
    }

    #[test]
    fn reactive_limit_switches_bus_to_pq() {
        // Slack + PV generator with tight Q limits + load through a reactive line.
        let mut network = Network::new("Q-limit").expect("network");
        for (index, kind, kv) in [
            (0u32, BusKind::Slack, 110.0),
            (1, BusKind::Pv, 110.0),
            (2, BusKind::Pq, 110.0),
        ] {
            network
                .add_bus(
                    Bus::new(BusId::from_raw(index), format!("B{index}"), kv, kind)
                        .expect("bus")
                        .with_voltage_setpoint(1.0)
                        .expect("setpoint"),
                )
                .expect("bus");
        }
        for (index, from, to) in [(0u32, 0u32, 1u32), (1, 1, 2), (2, 0, 2)] {
            network
                .add_line(
                    Line::new(
                        LineId::from_raw(index),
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
                .expect("limits")
                .with_cost(CostCurve::zero())
                .expect("cost"),
            )
            .expect("gen");
        network
            .add_load(
                Load::new(LoadId::from_raw(0), "Load", BusId::from_raw(2), 90.0, 40.0)
                    .expect("load"),
            )
            .expect("load");
        let base = SystemBase::from_network(&network);
        let flow = solve(&network, &base, &LoadFlowOptions::default()).expect("formulated");
        assert!(flow.converged(), "status {:?}", flow.status);
        assert_eq!(flow.q_limited, vec![BusId::from_raw(1)]);
        let pv = flow.bus(BusId::from_raw(1)).expect("pv");
        assert!(pv.q_limited);
        assert!((pv.q_generation_mvar - 1.0).abs() < 1e-4);
        assert!(pv.vm_pu < 1.0);
    }

    #[test]
    fn disabled_q_limits_leave_voltage_at_setpoint() {
        let network = demo::three_bus().expect("demo");
        let base = SystemBase::from_network(&network);
        let options = LoadFlowOptions {
            enforce_q_limits: false,
            ..LoadFlowOptions::default()
        };
        let flow = solve(&network, &base, &options).expect("formulated");
        assert!(flow.converged());
        assert!(flow.q_limited.is_empty());
    }
}
