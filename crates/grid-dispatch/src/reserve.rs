//! Reserve assessment.
//!
//! Reserve is headroom above dispatched output (up) and footroom below it
//! (down). Assessment is separate from optimisation so it can be reported for
//! scheduled, dispatched or solved states.

use grid_model::{GeneratorId, Network};

use crate::dispatch::DispatchResult;
use crate::error::DispatchError;

/// Up/down reserve requirement.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ReserveRequirement {
    /// Required upward reserve in MW.
    pub up_mw: f64,
    /// Required downward reserve in MW.
    pub down_mw: f64,
}

impl ReserveRequirement {
    /// Validate a requirement.
    pub fn new(up_mw: f64, down_mw: f64) -> Result<Self, DispatchError> {
        for (field, value) in [("reserve_up_mw", up_mw), ("reserve_down_mw", down_mw)] {
            if !value.is_finite() || value < 0.0 || value > 1.0e7 {
                return Err(DispatchError::InvalidValue { field, value });
            }
        }
        Ok(Self { up_mw, down_mw })
    }

    /// No reserve requirement.
    pub const fn none() -> Self {
        Self {
            up_mw: 0.0,
            down_mw: 0.0,
        }
    }
}

/// One unit's reserve contribution.
#[derive(Clone, Debug, PartialEq)]
pub struct ReserveContribution {
    /// Generator identifier.
    pub generator: GeneratorId,
    /// Generator name.
    pub name: String,
    /// Dispatched or scheduled output in MW.
    pub output_mw: f64,
    /// Upward headroom in MW.
    pub up_mw: f64,
    /// Downward footroom in MW.
    pub down_mw: f64,
}

/// Reserve report with explicit shortfalls.
#[derive(Clone, Debug, PartialEq)]
pub struct ReserveReport {
    /// Requirement assessed.
    pub requirement: ReserveRequirement,
    /// Per-unit contributions in network order.
    pub contributions: Vec<ReserveContribution>,
    /// Sum of upward headroom in MW.
    pub up_available_mw: f64,
    /// Sum of downward footroom in MW.
    pub down_available_mw: f64,
    /// Upward shortfall in MW (zero when met).
    pub up_shortfall_mw: f64,
    /// Downward shortfall in MW (zero when met).
    pub down_shortfall_mw: f64,
    /// True when both requirements are met.
    pub meets_requirement: bool,
}

impl ReserveReport {
    /// Upward margin as a percentage of requirement (100 when no requirement).
    pub fn up_margin_percent(&self) -> f64 {
        if self.requirement.up_mw <= 0.0 {
            100.0
        } else {
            (self.up_available_mw / self.requirement.up_mw) * 100.0
        }
    }

    /// Downward margin as a percentage of requirement.
    pub fn down_margin_percent(&self) -> f64 {
        if self.requirement.down_mw <= 0.0 {
            100.0
        } else {
            (self.down_available_mw / self.requirement.down_mw) * 100.0
        }
    }
}

/// Assess reserve for scheduled generator outputs.
pub fn assess_network(network: &Network, requirement: ReserveRequirement) -> ReserveReport {
    let outputs: Vec<(GeneratorId, f64)> = network
        .generators()
        .iter()
        .filter(|generator| generator.in_service)
        .map(|generator| (generator.id, generator.p_mw))
        .collect();
    assess_outputs(network, &outputs, requirement)
}

/// Assess reserve for an economic-dispatch result.
pub fn assess_dispatch(
    network: &Network,
    dispatch: &DispatchResult,
    requirement: ReserveRequirement,
) -> ReserveReport {
    let outputs: Vec<(GeneratorId, f64)> = dispatch
        .generators
        .iter()
        .map(|unit| (unit.generator, unit.p_mw))
        .collect();
    assess_outputs(network, &outputs, requirement)
}

/// Assess reserve for explicit generator outputs.
pub fn assess_outputs(
    network: &Network,
    outputs: &[(GeneratorId, f64)],
    requirement: ReserveRequirement,
) -> ReserveReport {
    let mut contributions = Vec::new();
    for generator in network.generators() {
        if !generator.in_service {
            continue;
        }
        let output = outputs
            .iter()
            .find(|(id, _)| *id == generator.id)
            .map(|(_, value)| *value)
            .unwrap_or(generator.p_mw);
        contributions.push(ReserveContribution {
            generator: generator.id,
            name: generator.name.clone(),
            output_mw: output,
            up_mw: (generator.p_max_mw - output).max(0.0),
            down_mw: (output - generator.p_min_mw).max(0.0),
        });
    }
    let up_available_mw: f64 = contributions.iter().map(|c| c.up_mw).sum();
    let down_available_mw: f64 = contributions.iter().map(|c| c.down_mw).sum();
    let up_shortfall_mw: f64 = (requirement.up_mw - up_available_mw).max(0.0);
    let down_shortfall_mw: f64 = (requirement.down_mw - down_available_mw).max(0.0);
    ReserveReport {
        requirement,
        contributions,
        up_available_mw,
        down_available_mw,
        up_shortfall_mw,
        down_shortfall_mw,
        meets_requirement: up_shortfall_mw <= 1e-9 && down_shortfall_mw <= 1e-9,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use grid_model::generator::Generator;
    use grid_model::ids::{GeneratorId, LoadId};
    use grid_model::{BusId, CostCurve, Load};
    use grid_model::{BusKind, Network};

    fn network() -> Network {
        let mut network = Network::new("Reserve").expect("network");
        network
            .add_bus(
                grid_model::Bus::new(BusId::from_raw(0), "A", 110.0, BusKind::Slack).expect("bus"),
            )
            .expect("bus");
        network
            .add_generator(
                Generator::new(
                    GeneratorId::from_raw(0),
                    "G0",
                    BusId::from_raw(0),
                    60.0,
                    100.0,
                )
                .expect("gen")
                .with_p_limits(20.0, 100.0)
                .expect("limits")
                .with_cost(CostCurve::new(100.0, 20.0, 0.01).expect("cost"))
                .expect("cost"),
            )
            .expect("gen");
        network
            .add_generator(
                Generator::new(
                    GeneratorId::from_raw(1),
                    "G1",
                    BusId::from_raw(0),
                    40.0,
                    120.0,
                )
                .expect("gen")
                .with_p_limits(10.0, 120.0)
                .expect("limits")
                .with_cost(CostCurve::new(80.0, 30.0, 0.02).expect("cost"))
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
    fn scheduled_reserve_counts_headroom_and_footroom() {
        let report = assess_network(
            &network(),
            ReserveRequirement::new(80.0, 50.0).expect("req"),
        );
        assert_eq!(report.contributions.len(), 2);
        assert!((report.up_available_mw - 120.0).abs() < 1e-12);
        assert!((report.down_available_mw - 70.0).abs() < 1e-12);
        assert!(report.meets_requirement);
        assert!((report.up_margin_percent() - 150.0).abs() < 1e-12);
    }

    #[test]
    fn shortfall_is_explicit() {
        let report = assess_network(
            &network(),
            ReserveRequirement::new(500.0, 500.0).expect("req"),
        );
        assert!(!report.meets_requirement);
        assert!((report.up_shortfall_mw - 380.0).abs() < 1e-12);
        assert!((report.down_shortfall_mw - 430.0).abs() < 1e-12);
    }

    #[test]
    fn offline_units_do_not_contribute() {
        let mut network = network();
        network
            .set_generator_service(GeneratorId::from_raw(1), false)
            .expect("status");
        let report = assess_network(&network, ReserveRequirement::new(0.0, 0.0).expect("req"));
        assert_eq!(report.contributions.len(), 1);
        assert!((report.up_available_mw - 40.0).abs() < 1e-12);
    }

    #[test]
    fn dispatch_reserve_matches_outputs() {
        use crate::dispatch::{dispatch, DispatchOptions};
        let network = network();
        let result = dispatch(
            &network,
            &DispatchOptions {
                demand_mw: 120.0,
                ..DispatchOptions::default()
            },
        )
        .expect("dispatch");
        let report = assess_dispatch(
            &network,
            &result,
            ReserveRequirement::new(50.0, 50.0).expect("req"),
        );
        assert!(report.meets_requirement);
        let dispatched: f64 = result.generators.iter().map(|g| g.p_mw).sum();
        let available: f64 = report.contributions.iter().map(|c| c.output_mw).sum();
        assert!((dispatched - available).abs() < 1e-9);
    }

    #[test]
    fn invalid_requirement_rejected() {
        assert!(ReserveRequirement::new(-1.0, 0.0).is_err());
        assert!(ReserveRequirement::new(0.0, f64::NAN).is_err());
    }
}
