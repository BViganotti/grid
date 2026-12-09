//! Branch flows, losses and loading derived from solved voltages.
//!
//! Flow results are only produced for a converged solution. Every value is
//! computed from the complex voltage state; nothing is inferred from the
//! scheduled injections.

use grid_model::ids::{LineId, TransformerId};
use grid_model::{BusId, Network};

use crate::complex::Complex;
use crate::error::SolverError;
use crate::newton::LoadFlow;
use crate::per_unit::{line_parameters, transformer_parameters, SystemBase};

/// Reference to a branch in the network.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BranchRef {
    /// A transmission line.
    Line(LineId),
    /// A two-winding transformer.
    Transformer(TransformerId),
}

impl BranchRef {
    /// Stable kind name.
    pub const fn kind(self) -> &'static str {
        match self {
            Self::Line(_) => "line",
            Self::Transformer(_) => "transformer",
        }
    }

    /// Raw identifier value.
    pub const fn raw(self) -> u32 {
        match self {
            Self::Line(id) => id.raw(),
            Self::Transformer(id) => id.raw(),
        }
    }
}

/// Terminal flows and losses for one in-service branch.
#[derive(Clone, Debug, PartialEq)]
pub struct BranchFlow {
    /// Branch reference.
    pub branch: BranchRef,
    /// Human-readable name.
    pub name: String,
    /// Sending-end bus.
    pub from: BusId,
    /// Receiving-end bus.
    pub to: BusId,
    /// Active power leaving the from bus in MW.
    pub p_from_mw: f64,
    /// Reactive power leaving the from bus in MVAr.
    pub q_from_mvar: f64,
    /// Active power leaving the to bus in MW (normally negative).
    pub p_to_mw: f64,
    /// Reactive power leaving the to bus in MVAr.
    pub q_to_mvar: f64,
    /// Real loss in MW.
    pub p_loss_mw: f64,
    /// Reactive loss in MVAr.
    pub q_loss_mvar: f64,
    /// Current magnitude at the from terminal in kiloamperes.
    pub current_from_ka: f64,
    /// Current magnitude at the to terminal in kiloamperes.
    pub current_to_ka: f64,
    /// Thermal rating in MVA.
    pub rating_mva: f64,
    /// Maximum terminal apparent power as a percentage of rating.
    pub loading_percent: f64,
}

impl BranchFlow {
    /// Apparent power at the sending end in MVA.
    pub fn apparent_from_mva(&self) -> f64 {
        self.p_from_mw.hypot(self.q_from_mvar)
    }

    /// Apparent power at the receiving end in MVA.
    pub fn apparent_to_mva(&self) -> f64 {
        self.p_to_mw.hypot(self.q_to_mvar)
    }

    /// True when loading exceeds a percentage threshold.
    pub fn is_overloaded(&self, threshold_percent: f64) -> bool {
        self.loading_percent > threshold_percent
    }
}

/// Complete flow and loss summary for a solved network.
#[derive(Clone, Debug)]
pub struct FlowResult {
    /// In-service branch flows in network order (lines then transformers).
    pub branches: Vec<BranchFlow>,
    /// Net generator active power in MW.
    pub generation_mw: f64,
    /// Net generator reactive power in MVAr.
    pub generation_mvar: f64,
    /// Online load active power in MW.
    pub load_mw: f64,
    /// Online load reactive power in MVAr.
    pub load_mvar: f64,
    /// Sum of branch series and charging losses in MW.
    pub branch_loss_mw: f64,
    /// Sum of branch series and charging reactive losses in MVAr.
    pub branch_loss_mvar: f64,
    /// Active power consumed by bus shunts in MW.
    pub shunt_mw: f64,
    /// Reactive power consumed by bus shunts in MVAr (negative for capacitive).
    pub shunt_mvar: f64,
    /// Total active loss in MW, including shunts.
    pub total_loss_mw: f64,
    /// Total reactive loss in MVAr, including shunts.
    pub total_loss_mvar: f64,
    /// Lowest solved bus voltage in per unit.
    pub min_voltage_pu: f64,
    /// Highest solved bus voltage in per unit.
    pub max_voltage_pu: f64,
    /// Maximum branch loading percentage.
    pub max_loading_percent: f64,
}

impl FlowResult {
    /// Branches above a loading threshold.
    pub fn overloaded(&self, threshold_percent: f64) -> Vec<&BranchFlow> {
        self.branches
            .iter()
            .filter(|flow| flow.is_overloaded(threshold_percent))
            .collect()
    }

    /// Power-balance residual `generation - load - loss` in MW.
    pub fn balance_residual_mw(&self) -> f64 {
        self.generation_mw - self.load_mw - self.total_loss_mw
    }

    /// Reactive-power-balance residual in MVAr.
    pub fn balance_residual_mvar(&self) -> f64 {
        self.generation_mvar - self.load_mvar - self.total_loss_mvar
    }
}

/// Compute branch flows for a converged solution.
pub fn compute_flows(
    network: &Network,
    base: &SystemBase,
    solution: &LoadFlow,
) -> Result<FlowResult, SolverError> {
    if !solution.converged() {
        return Err(SolverError::NotConverged);
    }
    let buses = network.buses();
    if solution.buses.len() != buses.len() {
        return Err(SolverError::NotConverged);
    }
    let mut voltage = Vec::with_capacity(buses.len());
    let mut bus_index = Vec::with_capacity(buses.len());
    for bus in buses {
        let result = solution
            .bus(bus.id)
            .ok_or(SolverError::NotConverged)?;
        voltage.push(Complex::from_polar(result.vm_pu, result.va_rad));
        bus_index.push(bus.id);
    }
    let find = |id: BusId| bus_index.iter().position(|bus| *bus == id);
    let mut branches = Vec::new();
    let mut branch_loss_mw = 0.0;
    let mut branch_loss_mvar = 0.0;
    for line in network.lines() {
        if !line.is_closed() {
            continue;
        }
        let from = find(line.from).ok_or(SolverError::NotConverged)?;
        let to = find(line.to).ok_or(SolverError::NotConverged)?;
        let from_kv = buses[from].nominal_kv;
        let (series, charging) =
            line_parameters(line, from_kv, base).ok_or(SolverError::BranchParameter {
                kind: "line",
                id: line.id.raw(),
            })?;
        let vf = voltage[from];
        let vt = voltage[to];
        let half = Complex::new(0.0, charging * 0.5);
        let current_from = (vf - vt) * series + vf * half;
        let current_to = (vt - vf) * series + vt * half;
        let s_from = vf * current_from.conj() * base.mva;
        let s_to = vt * current_to.conj() * base.mva;
        let current_base = grid_model::units::base_current_ka(from_kv, base.mva)
            .ok_or(SolverError::BranchParameter {
                kind: "line",
                id: line.id.raw(),
            })?;
        let loading = (s_from.abs().max(s_to.abs()) / line.rating_mva) * 100.0;
        let flow = BranchFlow {
            branch: BranchRef::Line(line.id),
            name: line.name.clone(),
            from: line.from,
            to: line.to,
            p_from_mw: s_from.re,
            q_from_mvar: s_from.im,
            p_to_mw: s_to.re,
            q_to_mvar: s_to.im,
            p_loss_mw: s_from.re + s_to.re,
            q_loss_mvar: s_from.im + s_to.im,
            current_from_ka: current_from.abs() * current_base,
            current_to_ka: current_to.abs() * current_base,
            rating_mva: line.rating_mva,
            loading_percent: loading,
        };
        branch_loss_mw += flow.p_loss_mw;
        branch_loss_mvar += flow.q_loss_mvar;
        branches.push(flow);
    }
    for transformer in network.transformers() {
        if !transformer.is_closed() {
            continue;
        }
        let from = find(transformer.from).ok_or(SolverError::NotConverged)?;
        let to = find(transformer.to).ok_or(SolverError::NotConverged)?;
        let (series, tap) =
            transformer_parameters(transformer, base).ok_or(SolverError::BranchParameter {
                kind: "transformer",
                id: transformer.id.raw(),
            })?;
        let vf = voltage[from];
        let vt = voltage[to];
        let tap_sqr = tap.norm_sqr();
        let current_from = vf.scale(1.0 / tap_sqr) * series - (vt * (series / tap.conj()));
        let current_to = -(vf * (series / tap)) + vt * series;
        let s_from = vf * current_from.conj() * base.mva;
        let s_to = vt * current_to.conj() * base.mva;
        let current_base = grid_model::units::base_current_ka(buses[from].nominal_kv, base.mva)
            .ok_or(SolverError::BranchParameter {
                kind: "transformer",
                id: transformer.id.raw(),
            })?;
        let loading = (s_from.abs().max(s_to.abs()) / transformer.rated_mva) * 100.0;
        let flow = BranchFlow {
            branch: BranchRef::Transformer(transformer.id),
            name: transformer.name.clone(),
            from: transformer.from,
            to: transformer.to,
            p_from_mw: s_from.re,
            q_from_mvar: s_from.im,
            p_to_mw: s_to.re,
            q_to_mvar: s_to.im,
            p_loss_mw: s_from.re + s_to.re,
            q_loss_mvar: s_from.im + s_to.im,
            current_from_ka: current_from.abs() * current_base,
            current_to_ka: current_to.abs() * current_base,
            rating_mva: transformer.rated_mva,
            loading_percent: loading,
        };
        branch_loss_mw += flow.p_loss_mw;
        branch_loss_mvar += flow.q_loss_mvar;
        branches.push(flow);
    }
    let mut shunt_mw = 0.0;
    let mut shunt_mvar = 0.0;
    for (index, bus) in buses.iter().enumerate() {
        let vm = voltage[index].abs();
        let vm_sqr = vm * vm;
        shunt_mw += vm_sqr * bus.shunt_conductance_mw;
        // Positive model susceptance is capacitive, so it consumes negative
        // reactive power (injects vars).
        shunt_mvar -= vm_sqr * bus.shunt_susceptance_mvar;
    }
    let total_loss_mw = branch_loss_mw + shunt_mw;
    let total_loss_mvar = branch_loss_mvar + shunt_mvar;
    let generation_mw = solution.total_generation_mw();
    let generation_mvar = solution.total_generation_mvar();
    let load_mw = solution.total_load_mw();
    let load_mvar: f64 = solution.buses.iter().map(|b| b.load_mvar).sum();
    let min_voltage_pu = solution
        .buses
        .iter()
        .map(|b| b.vm_pu)
        .fold(f64::INFINITY, f64::min);
    let max_voltage_pu = solution
        .buses
        .iter()
        .map(|b| b.vm_pu)
        .fold(f64::NEG_INFINITY, f64::max);
    let max_loading_percent = branches
        .iter()
        .map(|b| b.loading_percent)
        .fold(0.0_f64, f64::max);
    Ok(FlowResult {
        branches,
        generation_mw,
        generation_mvar,
        load_mw,
        load_mvar,
        branch_loss_mw,
        branch_loss_mvar,
        shunt_mw,
        shunt_mvar,
        total_loss_mw,
        total_loss_mvar,
        min_voltage_pu,
        max_voltage_pu,
        max_loading_percent,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::newton::{solve, LoadFlowOptions};
    use grid_model::demo;

    fn flows(network: &Network) -> FlowResult {
        let base = SystemBase::from_network(network);
        let solution = solve(network, &base, &LoadFlowOptions::default()).expect("solve");
        assert!(solution.converged());
        compute_flows(network, &base, &solution).expect("flows")
    }

    #[test]
    fn two_bus_flow_and_losses_balance() {
        let network = demo::two_bus().expect("demo");
        let result = flows(&network);
        assert_eq!(result.branches.len(), 1);
        let branch = &result.branches[0];
        assert!(branch.p_loss_mw > 0.0);
        assert!(branch.q_loss_mvar > 0.0);
        assert!(branch.loading_percent > 0.0);
        assert!(branch.current_from_ka > 0.0);
        assert!((branch.p_from_mw + branch.p_to_mw - branch.p_loss_mw).abs() < 1e-9);
        assert!(result.balance_residual_mw().abs() < 1e-7);
        assert!(result.generation_mw > result.load_mw);
    }

    #[test]
    fn three_bus_shunt_is_accounted_for() {
        let network = demo::three_bus().expect("demo");
        let result = flows(&network);
        assert_eq!(result.branches.len(), 3);
        assert!(result.shunt_mvar < 0.0, "capacitive shunt injects vars");
        assert!(result.balance_residual_mw().abs() < 1e-7);
        assert!(result.balance_residual_mvar().abs() < 1e-6);
    }

    #[test]
    fn transformer_flows_are_reported() {
        let network = demo::five_bus().expect("demo");
        let result = flows(&network);
        let transformer = result
            .branches
            .iter()
            .find(|b| matches!(b.branch, BranchRef::Transformer(_)))
            .expect("transformer flow");
        assert!(transformer.apparent_from_mva() > 1.0);
        assert!((transformer.p_from_mw + transformer.p_to_mw - transformer.p_loss_mw).abs() < 1e-9);
        assert!(result.max_loading_percent > 0.0);
    }

    #[test]
    fn non_converged_solution_cannot_produce_flows() {
        let network = demo::five_bus().expect("demo");
        let base = SystemBase::from_network(&network);
        let options = LoadFlowOptions {
            max_iterations: 1,
            tolerance: 1e-12,
            ..LoadFlowOptions::default()
        };
        let solution = solve(&network, &base, &options).expect("formulated");
        assert!(!solution.converged());
        assert!(matches!(
            compute_flows(&network, &base, &solution),
            Err(SolverError::NotConverged)
        ));
    }

    #[test]
    fn balance_residual_trait_for_reactive() {
        let network = demo::three_bus().expect("demo");
        let result = flows(&network);
        let residual = result.generation_mvar - result.load_mvar - result.total_loss_mvar;
        assert!(residual.abs() < 1e-6);
    }
}
