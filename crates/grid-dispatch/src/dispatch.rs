//! Deterministic economic dispatch with box limits and reserves.
//!
//! Generators have convex quadratic costs. The unconstrained optimum equates
//! incremental costs; box constraints are handled by clamping each unit's
//! output at a trial lambda. Bisection finds the system lambda. Flat marginal
//! segments (zero quadratic coefficient) are resolved by a documented
//! deterministic tie-break, since their optimum is not unique.

use grid_model::{BusId, GeneratorId, Network};

use crate::error::DispatchError;
use crate::reserve::{assess_outputs, ReserveReport, ReserveRequirement};

/// Options for one dispatch run.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DispatchOptions {
    /// Active demand to serve in MW.
    pub demand_mw: f64,
    /// Reserve requirement checked after dispatch.
    pub reserve: ReserveRequirement,
    /// Acceptable demand residual in MW.
    pub tolerance_mw: f64,
    /// Bisection iteration cap.
    pub max_iterations: usize,
}

impl Default for DispatchOptions {
    fn default() -> Self {
        Self {
            demand_mw: 0.0,
            reserve: ReserveRequirement::none(),
            tolerance_mw: 1.0e-6,
            max_iterations: 200,
        }
    }
}

/// Dispatch outcome category.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DispatchStatus {
    /// Demand served and reserve met.
    Optimal,
    /// Demand served but reserve is short.
    ReserveShortfall,
    /// Demand exceeds installed online capacity.
    DemandAboveCapacity,
    /// Minimum generation exceeds demand.
    DemandBelowMinimum,
    /// Bisection failed to close the demand residual.
    NonConvergent,
}

impl DispatchStatus {
    /// Stable lowercase tag.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Optimal => "optimal",
            Self::ReserveShortfall => "reserve_shortfall",
            Self::DemandAboveCapacity => "demand_above_capacity",
            Self::DemandBelowMinimum => "demand_below_minimum",
            Self::NonConvergent => "non_convergent",
        }
    }

    /// True when demand was served exactly.
    pub const fn served(self) -> bool {
        matches!(self, Self::Optimal | Self::ReserveShortfall)
    }
}

/// Per-generator dispatch result.
#[derive(Clone, Debug, PartialEq)]
pub struct UnitDispatch {
    /// Generator identifier.
    pub generator: GeneratorId,
    /// Human-readable name.
    pub name: String,
    /// Connection bus.
    pub bus: BusId,
    /// Dispatched active power in MW.
    pub p_mw: f64,
    /// Minimum output in MW.
    pub p_min_mw: f64,
    /// Maximum output in MW.
    pub p_max_mw: f64,
    /// Incremental cost at the dispatched output.
    pub marginal_cost: f64,
    /// Quadratic production cost at the dispatched output.
    pub cost: f64,
    /// Upward headroom in MW.
    pub headroom_mw: f64,
    /// Downward footroom in MW.
    pub footroom_mw: f64,
}

/// Complete dispatch report.
#[derive(Clone, Debug)]
pub struct DispatchResult {
    /// Status.
    pub status: DispatchStatus,
    /// System lambda in currency per MWh, when an interior solution exists.
    pub lambda: f64,
    /// Per-unit results in network order.
    pub generators: Vec<UnitDispatch>,
    /// Total dispatched active power in MW.
    pub served_mw: f64,
    /// Requested demand in MW.
    pub demand_mw: f64,
    /// Unserved demand in MW (zero unless capacity-limited).
    pub unserved_mw: f64,
    /// Excess minimum generation in MW (zero unless demand is below minimum).
    pub overgeneration_mw: f64,
    /// Total production cost per hour.
    pub total_cost: f64,
    /// Reserve assessment.
    pub reserve: ReserveReport,
    /// Bisection iterations.
    pub iterations: usize,
}

impl DispatchResult {
    /// Dispatched output for a generator.
    pub fn unit(&self, id: GeneratorId) -> Option<&UnitDispatch> {
        self.generators.iter().find(|unit| unit.generator == id)
    }

    /// Highest incremental cost among dispatched units.
    pub fn max_marginal_cost(&self) -> f64 {
        self.generators
            .iter()
            .map(|unit| unit.marginal_cost)
            .fold(f64::NEG_INFINITY, f64::max)
    }
}

/// Run economic dispatch for a network and demand.
pub fn dispatch(
    network: &Network,
    options: &DispatchOptions,
) -> Result<DispatchResult, DispatchError> {
    network.validate().map_err(DispatchError::Model)?;
    let demand = options.demand_mw;
    if !demand.is_finite() || !(0.0..=1.0e9).contains(&demand) {
        return Err(DispatchError::InvalidValue {
            field: "demand_mw",
            value: demand,
        });
    }
    if !options.tolerance_mw.is_finite() || !(1.0e-9..=1.0).contains(&options.tolerance_mw) {
        return Err(DispatchError::InvalidValue {
            field: "tolerance_mw",
            value: options.tolerance_mw,
        });
    }
    if options.max_iterations == 0 || options.max_iterations > 1_000 {
        return Err(DispatchError::InvalidValue {
            field: "max_iterations",
            value: options.max_iterations as f64,
        });
    }
    let online: Vec<&grid_model::Generator> = network
        .generators()
        .iter()
        .filter(|generator| generator.in_service)
        .collect();
    if online.is_empty() {
        return Err(DispatchError::NoGenerators);
    }
    let total_min: f64 = online.iter().map(|generator| generator.p_min_mw).sum();
    let total_max: f64 = online.iter().map(|generator| generator.p_max_mw).sum();
    let mut status = DispatchStatus::Optimal;
    let lambda;
    let mut iterations = 0usize;
    let outputs: Vec<f64>;
    if demand > total_max + options.tolerance_mw {
        outputs = online.iter().map(|generator| generator.p_max_mw).collect();
        status = DispatchStatus::DemandAboveCapacity;
        lambda = online
            .iter()
            .map(|generator| generator.cost.incremental_cost(generator.p_max_mw))
            .fold(f64::NEG_INFINITY, f64::max);
    } else if demand < total_min - options.tolerance_mw {
        outputs = online.iter().map(|generator| generator.p_min_mw).collect();
        status = DispatchStatus::DemandBelowMinimum;
        lambda = online
            .iter()
            .map(|generator| generator.cost.incremental_cost(generator.p_min_mw))
            .fold(f64::INFINITY, f64::min);
    } else {
        let mut lower = online
            .iter()
            .map(|generator| generator.cost.incremental_cost(generator.p_min_mw))
            .fold(f64::INFINITY, f64::min);
        let mut upper = online
            .iter()
            .map(|generator| generator.cost.incremental_cost(generator.p_max_mw))
            .fold(f64::NEG_INFINITY, f64::max);
        if !lower.is_finite() || !upper.is_finite() {
            return Err(DispatchError::NonConvergent {
                residual_mw: demand,
            });
        }
        if (upper - lower).abs() < 1e-12 {
            upper = lower + 1.0;
        }
        let mut allocation = Vec::new();
        let mut total = 0.0;
        for _ in 0..options.max_iterations {
            iterations += 1;
            let mid = 0.5 * (lower + upper);
            allocation = allocate(&online, mid);
            total = allocation.iter().sum();
            let residual = total - demand;
            if residual.abs() <= options.tolerance_mw || (upper - lower) < 1.0e-12 {
                break;
            }
            if residual > 0.0 {
                upper = mid;
            } else {
                lower = mid;
            }
        }
        lambda = 0.5 * (lower + upper);
        // Deterministic flat-segment adjustment: move zero-curvature units
        // toward the residual without violating limits. Their optimal price is
        // flat, so any position within limits is optimal at that price.
        let residual = demand - total;
        if residual.abs() > options.tolerance_mw {
            let mut remaining = residual;
            let mut order: Vec<usize> = (0..online.len())
                .filter(|index| online[*index].cost.c <= 0.0)
                .collect();
            if remaining > 0.0 {
                order.sort_by(|a, b| {
                    online[*a]
                        .cost
                        .b
                        .partial_cmp(&online[*b].cost.b)
                        .unwrap_or(std::cmp::Ordering::Equal)
                });
            } else {
                order.sort_by(|a, b| {
                    online[*b]
                        .cost
                        .b
                        .partial_cmp(&online[*a].cost.b)
                        .unwrap_or(std::cmp::Ordering::Equal)
                });
            }
            for index in order {
                if remaining.abs() <= options.tolerance_mw {
                    break;
                }
                let current = allocation[index];
                let target = if remaining > 0.0 {
                    (current + remaining).min(online[index].p_max_mw)
                } else {
                    (current + remaining).max(online[index].p_min_mw)
                };
                let delta = target - current;
                allocation[index] = target;
                remaining -= delta;
            }
            total = allocation.iter().sum();
            if (total - demand).abs() > options.tolerance_mw * 10.0 {
                status = DispatchStatus::NonConvergent;
            }
        }
        outputs = allocation;
    }
    let outputs_pairs: Vec<(GeneratorId, f64)> = online
        .iter()
        .zip(&outputs)
        .map(|(generator, output)| (generator.id, *output))
        .collect();
    let reserve = assess_outputs(network, &outputs_pairs, options.reserve);
    if status == DispatchStatus::Optimal && !reserve.meets_requirement {
        status = DispatchStatus::ReserveShortfall;
    }
    let mut generators = Vec::with_capacity(online.len());
    let mut total_cost = 0.0;
    let mut served_mw = 0.0;
    for (generator, output) in online.iter().zip(&outputs) {
        let output = output.clamp(generator.p_min_mw, generator.p_max_mw);
        let cost = generator.cost.cost_at(output);
        total_cost += cost;
        served_mw += output;
        generators.push(UnitDispatch {
            generator: generator.id,
            name: generator.name.clone(),
            bus: generator.bus,
            p_mw: output,
            p_min_mw: generator.p_min_mw,
            p_max_mw: generator.p_max_mw,
            marginal_cost: generator.cost.incremental_cost(output),
            cost,
            headroom_mw: (generator.p_max_mw - output).max(0.0),
            footroom_mw: (output - generator.p_min_mw).max(0.0),
        });
    }
    let unserved_mw = (demand - served_mw).max(0.0);
    let overgeneration_mw = (served_mw - demand).max(0.0);
    Ok(DispatchResult {
        status,
        lambda,
        generators,
        served_mw,
        demand_mw: demand,
        unserved_mw,
        overgeneration_mw,
        total_cost,
        reserve,
        iterations,
    })
}

fn allocate(online: &[&grid_model::Generator], lambda: f64) -> Vec<f64> {
    online
        .iter()
        .map(|generator| {
            let curve = generator.cost;
            let output = if curve.c > 0.0 {
                (lambda - curve.b) / (2.0 * curve.c)
            } else if lambda > curve.b {
                generator.p_max_mw
            } else if lambda < curve.b {
                generator.p_min_mw
            } else {
                0.5 * (generator.p_min_mw + generator.p_max_mw)
            };
            output.clamp(generator.p_min_mw, generator.p_max_mw)
        })
        .collect()
}

/// Dispatch to a demand with no reserve requirement.
pub fn dispatch_to_demand(
    network: &Network,
    demand_mw: f64,
) -> Result<DispatchResult, DispatchError> {
    dispatch(
        network,
        &DispatchOptions {
            demand_mw,
            ..DispatchOptions::default()
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::DispatchError as ErrorAlias;
    use grid_model::bus::Bus;
    use grid_model::generator::{CostCurve, Generator};
    use grid_model::ids::{GeneratorId, LoadId};
    use grid_model::load::Load;
    use grid_model::{BusKind, Network};

    fn two_unit_network() -> Network {
        let mut network = Network::new("Two units").expect("network");
        network
            .add_bus(Bus::new(BusId::from_raw(0), "A", 110.0, BusKind::Slack).expect("bus"))
            .expect("bus");
        network
            .add_generator(
                Generator::new(
                    GeneratorId::from_raw(0),
                    "Cheap",
                    BusId::from_raw(0),
                    50.0,
                    100.0,
                )
                .expect("gen")
                .with_cost(CostCurve::new(100.0, 10.0, 0.01).expect("cost"))
                .expect("cost"),
            )
            .expect("gen");
        network
            .add_generator(
                Generator::new(
                    GeneratorId::from_raw(1),
                    "Dear",
                    BusId::from_raw(0),
                    50.0,
                    100.0,
                )
                .expect("gen")
                .with_cost(CostCurve::new(200.0, 11.0, 0.02).expect("cost"))
                .expect("cost"),
            )
            .expect("gen");
        network
            .add_load(
                Load::new(LoadId::from_raw(0), "L", BusId::from_raw(0), 100.0, 0.0).expect("load"),
            )
            .expect("load");
        network
    }

    #[test]
    fn interior_solution_equates_incremental_cost() {
        let network = two_unit_network();
        let result = dispatch_to_demand(&network, 100.0).expect("dispatch");
        assert_eq!(result.status, DispatchStatus::Optimal);
        assert!((result.served_mw - 100.0).abs() < 1e-6);
        let cheap = result.unit(GeneratorId::from_raw(0)).expect("unit");
        let dear = result.unit(GeneratorId::from_raw(1)).expect("unit");
        assert!((cheap.marginal_cost - dear.marginal_cost).abs() < 1e-6);
        assert!(cheap.p_mw > dear.p_mw);
        assert!((cheap.p_mw - 83.333_333).abs() < 1e-3);
        assert!((dear.p_mw - 16.666_667).abs() < 1e-3);
        assert!(result.total_cost > 0.0);
    }

    #[test]
    fn expensive_unit_stays_at_minimum_when_demand_is_low() {
        // Dispatch cannot mutate cost curves; use a fresh network with a
        // higher minimum on the expensive unit.
        let mut network = Network::new("Limited").expect("network");
        network
            .add_bus(Bus::new(BusId::from_raw(0), "A", 110.0, BusKind::Slack).expect("bus"))
            .expect("bus");
        network
            .add_generator(
                Generator::new(
                    GeneratorId::from_raw(0),
                    "Cheap",
                    BusId::from_raw(0),
                    50.0,
                    200.0,
                )
                .expect("gen")
                .with_p_limits(0.0, 150.0)
                .expect("limits")
                .with_cost(CostCurve::new(0.0, 10.0, 0.001).expect("cost"))
                .expect("cost"),
            )
            .expect("gen");
        network
            .add_generator(
                Generator::new(
                    GeneratorId::from_raw(1),
                    "Dear",
                    BusId::from_raw(0),
                    80.0,
                    200.0,
                )
                .expect("gen")
                .with_p_limits(80.0, 200.0)
                .expect("limits")
                .with_cost(CostCurve::new(0.0, 30.0, 0.001).expect("cost"))
                .expect("cost"),
            )
            .expect("gen");
        let result = dispatch_to_demand(&network, 50.0).expect("dispatch");
        assert_eq!(result.status, DispatchStatus::DemandBelowMinimum);
        assert!((result.served_mw - 80.0).abs() < 1e-9);
        assert!((result.overgeneration_mw - 30.0).abs() < 1e-9);
    }

    #[test]
    fn capacity_limit_is_explicit() {
        let network = two_unit_network();
        let result = dispatch_to_demand(&network, 500.0).expect("dispatch");
        assert_eq!(result.status, DispatchStatus::DemandAboveCapacity);
        assert!((result.served_mw - 200.0).abs() < 1e-9);
        assert!((result.unserved_mw - 300.0).abs() < 1e-9);
        assert!(result
            .generators
            .iter()
            .all(|unit| (unit.p_mw - 100.0).abs() < 1e-9));
    }

    #[test]
    fn reserve_shortfall_is_reported_after_dispatch() {
        let network = two_unit_network();
        let result = dispatch(
            &network,
            &DispatchOptions {
                demand_mw: 100.0,
                reserve: ReserveRequirement::new(500.0, 0.0).expect("req"),
                ..DispatchOptions::default()
            },
        )
        .expect("dispatch");
        assert_eq!(result.status, DispatchStatus::ReserveShortfall);
        assert!(!result.reserve.meets_requirement);
        assert!(result.reserve.up_shortfall_mw > 0.0);
    }

    #[test]
    fn flat_cost_units_are_adjusted_deterministically() {
        let mut network = Network::new("Flat").expect("network");
        network
            .add_bus(Bus::new(BusId::from_raw(0), "A", 110.0, BusKind::Slack).expect("bus"))
            .expect("bus");
        for (id, cost, max) in [(0u32, 5.0, 100.0), (1, 15.0, 100.0)] {
            network
                .add_generator(
                    Generator::new(
                        GeneratorId::from_raw(id),
                        format!("G{id}"),
                        BusId::from_raw(0),
                        0.0,
                        max,
                    )
                    .expect("gen")
                    .with_cost(CostCurve::new(0.0, cost, 0.0).expect("cost"))
                    .expect("cost"),
                )
                .expect("gen");
        }
        let first = dispatch_to_demand(&network, 50.0).expect("dispatch");
        let second = dispatch_to_demand(&network, 50.0).expect("dispatch");
        assert!((first.served_mw - 50.0).abs() < 1e-6);
        assert_eq!(first.generators[0].p_mw, second.generators[0].p_mw);
        assert!(first.generators[0].p_mw > 0.0);
    }

    #[test]
    fn dispatched_costs_match_curve_evaluation() {
        let network = two_unit_network();
        let result = dispatch_to_demand(&network, 120.0).expect("dispatch");
        for unit in &result.generators {
            let generator = network.generator(unit.generator).expect("gen");
            assert!((unit.cost - generator.cost.cost_at(unit.p_mw)).abs() < 1e-9);
            assert!((unit.marginal_cost - generator.cost.incremental_cost(unit.p_mw)).abs() < 1e-9);
        }
        let expected: f64 = result.generators.iter().map(|unit| unit.cost).sum();
        assert!((result.total_cost - expected).abs() < 1e-9);
    }

    #[test]
    fn rejects_invalid_options_and_empty_fleet() {
        let network = two_unit_network();
        assert!(dispatch_to_demand(&network, -1.0).is_err());
        assert!(dispatch_to_demand(&network, f64::NAN).is_err());
        let mut empty = Network::new("Empty").expect("network");
        empty
            .add_bus(Bus::new(BusId::from_raw(0), "A", 110.0, BusKind::Slack).expect("bus"))
            .expect("bus");
        assert!(matches!(
            dispatch_to_demand(&empty, 10.0),
            Err(ErrorAlias::NoGenerators)
        ));
    }
}
