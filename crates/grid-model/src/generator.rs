//! Generator model, including cost and governor parameters.

use crate::error::ModelError;
use crate::ids::{BusId, GeneratorId};
use crate::validation;
use std::fmt;

/// Quadratic production cost `a + b*p + c*p^2` in currency units per hour.
///
/// Coefficients are non-negative so the dispatch problem is convex.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CostCurve {
    /// No-load cost per hour.
    pub a: f64,
    /// Linear cost per MWh.
    pub b: f64,
    /// Quadratic cost per MWh squared.
    pub c: f64,
}

impl CostCurve {
    /// Construct and validate a cost curve.
    pub fn new(a: f64, b: f64, c: f64) -> Result<Self, ModelError> {
        let curve = Self { a, b, c };
        curve.validate()?;
        Ok(curve)
    }

    /// A flat zero cost, useful for tests and must-run units.
    pub const fn zero() -> Self {
        Self {
            a: 0.0,
            b: 0.0,
            c: 0.0,
        }
    }

    /// Validate coefficients.
    pub fn validate(&self) -> Result<(), ModelError> {
        validation::range("cost.a", self.a, 0.0, 1.0e9)?;
        validation::range("cost.b", self.b, 0.0, 1.0e7)?;
        validation::range("cost.c", self.c, 0.0, 1.0e5)?;
        Ok(())
    }

    /// Total cost at an active-power output in MW.
    pub fn cost_at(&self, p_mw: f64) -> f64 {
        self.a + self.b * p_mw + self.c * p_mw * p_mw
    }

    /// Incremental cost `dC/dP` at an output in MW.
    pub fn incremental_cost(&self, p_mw: f64) -> f64 {
        self.b + 2.0 * self.c * p_mw
    }
}

/// A synchronous generator connected to one bus.
#[derive(Clone, Debug, PartialEq)]
pub struct Generator {
    /// Stable identifier.
    pub id: GeneratorId,
    /// Human-readable name.
    pub name: String,
    /// Connection bus.
    pub bus: BusId,
    /// Scheduled active power in MW (ignored for the slack generator).
    pub p_mw: f64,
    /// Minimum stable active power in MW.
    pub p_min_mw: f64,
    /// Maximum active power in MW.
    pub p_max_mw: f64,
    /// Minimum reactive power in MVAr.
    pub q_min_mvar: f64,
    /// Maximum reactive power in MVAr.
    pub q_max_mvar: f64,
    /// Rated three-phase apparent power in MVA.
    pub rated_mva: f64,
    /// In-service state.
    pub in_service: bool,
    /// Inertia constant H in seconds on the generator MVA base.
    pub inertia_h: f64,
    /// Governor droop in percent (5.0 means 5 %).
    pub droop_percent: f64,
    /// Governor time constant in seconds.
    pub governor_tau_s: f64,
    /// Quadratic production cost.
    pub cost: CostCurve,
}

impl Generator {
    /// Create an in-service generator with sensible dynamic defaults.
    pub fn new(
        id: GeneratorId,
        name: impl Into<String>,
        bus: BusId,
        p_mw: f64,
        p_max_mw: f64,
    ) -> Result<Self, ModelError> {
        let generator = Self {
            id,
            name: name.into(),
            bus,
            p_mw,
            p_min_mw: 0.0,
            p_max_mw,
            q_min_mvar: -0.5 * p_max_mw,
            q_max_mvar: 0.5 * p_max_mw,
            rated_mva: p_max_mw.max(1.0),
            in_service: true,
            inertia_h: 4.0,
            droop_percent: 5.0,
            governor_tau_s: 2.0,
            cost: CostCurve::zero(),
        };
        generator.validate()?;
        Ok(generator)
    }

    /// Set active-power limits.
    pub fn with_p_limits(mut self, min_mw: f64, max_mw: f64) -> Result<Self, ModelError> {
        self.p_min_mw = min_mw;
        self.p_max_mw = max_mw;
        self.validate()?;
        Ok(self)
    }

    /// Set reactive-power limits.
    pub fn with_q_limits(mut self, min_mvar: f64, max_mvar: f64) -> Result<Self, ModelError> {
        self.q_min_mvar = min_mvar;
        self.q_max_mvar = max_mvar;
        self.validate()?;
        Ok(self)
    }

    /// Set scheduled active power.
    pub fn with_power(mut self, p_mw: f64) -> Result<Self, ModelError> {
        self.p_mw = p_mw;
        self.validate()?;
        Ok(self)
    }

    /// Set inertia, droop and governor time constant.
    pub fn with_dynamics(
        mut self,
        inertia_h: f64,
        droop_percent: f64,
        governor_tau_s: f64,
    ) -> Result<Self, ModelError> {
        self.inertia_h = inertia_h;
        self.droop_percent = droop_percent;
        self.governor_tau_s = governor_tau_s;
        self.validate()?;
        Ok(self)
    }

    /// Set the production cost curve.
    pub fn with_cost(mut self, cost: CostCurve) -> Result<Self, ModelError> {
        cost.validate()?;
        self.cost = cost;
        Ok(self)
    }

    /// Set the rated apparent power.
    pub fn with_rating(mut self, rated_mva: f64) -> Result<Self, ModelError> {
        self.rated_mva = rated_mva;
        self.validate()?;
        Ok(self)
    }

    /// Set the service state.
    pub fn with_service(mut self, in_service: bool) -> Self {
        self.in_service = in_service;
        self
    }

    /// Fractional droop in per unit (5 % becomes 0.05).
    pub fn droop_pu(&self) -> f64 {
        self.droop_percent / 100.0
    }

    /// Available headroom in MW.
    pub fn headroom_mw(&self) -> f64 {
        if self.in_service {
            (self.p_max_mw - self.p_mw).max(0.0)
        } else {
            0.0
        }
    }

    /// Available downward reserve in MW.
    pub fn footroom_mw(&self) -> f64 {
        if self.in_service {
            (self.p_mw - self.p_min_mw).max(0.0)
        } else {
            0.0
        }
    }

    /// Validate every field.
    pub fn validate(&self) -> Result<(), ModelError> {
        validation::name("generator", &self.name)?;
        validation::range("generator.p_mw", self.p_mw, -1.0e6, 1.0e6)?;
        validation::range("generator.p_min_mw", self.p_min_mw, -1.0e6, 1.0e6)?;
        validation::range("generator.p_max_mw", self.p_max_mw, -1.0e6, 1.0e6)?;
        if self.p_min_mw > self.p_max_mw {
            return Err(ModelError::OutOfRange {
                field: "generator.p_min_mw",
                value: self.p_min_mw,
                min: -1.0e6,
                max: self.p_max_mw,
            });
        }
        if self.p_mw < self.p_min_mw || self.p_mw > self.p_max_mw {
            return Err(ModelError::OutOfRange {
                field: "generator.p_mw",
                value: self.p_mw,
                min: self.p_min_mw,
                max: self.p_max_mw,
            });
        }
        validation::range("generator.q_min_mvar", self.q_min_mvar, -1.0e6, 1.0e6)?;
        validation::range("generator.q_max_mvar", self.q_max_mvar, -1.0e6, 1.0e6)?;
        if self.q_min_mvar > self.q_max_mvar {
            return Err(ModelError::OutOfRange {
                field: "generator.q_min_mvar",
                value: self.q_min_mvar,
                min: -1.0e6,
                max: self.q_max_mvar,
            });
        }
        validation::positive("generator.rated_mva", self.rated_mva)?;
        validation::range("generator.inertia_h", self.inertia_h, 0.0, 30.0)?;
        validation::range("generator.droop_percent", self.droop_percent, 0.0, 50.0)?;
        validation::range("generator.governor_tau_s", self.governor_tau_s, 0.05, 120.0)?;
        self.cost.validate()?;
        Ok(())
    }
}

impl fmt::Display for Generator {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{} {} at {} [{:.0}, {:.0}] MW",
            self.id, self.name, self.bus, self.p_min_mw, self.p_max_mw
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gen() -> Generator {
        Generator::new(
            GeneratorId::from_raw(0),
            "G1",
            BusId::from_raw(0),
            50.0,
            120.0,
        )
        .expect("valid")
    }

    #[test]
    fn generator_round_trip() {
        let g = gen()
            .with_p_limits(20.0, 100.0)
            .expect("valid")
            .with_q_limits(-30.0, 40.0)
            .expect("valid")
            .with_power(60.0)
            .expect("valid")
            .with_dynamics(5.0, 4.0, 1.5)
            .expect("valid")
            .with_rating(120.0)
            .expect("valid")
            .with_cost(CostCurve::new(10.0, 20.0, 0.01).expect("valid"))
            .expect("valid");
        assert!((g.droop_pu() - 0.04).abs() < 1e-12);
        assert!((g.headroom_mw() - 40.0).abs() < 1e-12);
        assert!((g.rated_mva - 120.0).abs() < 1e-12);
        assert!((g.footroom_mw() - 40.0).abs() < 1e-12);
        assert!(g.validate().is_ok());
        assert!(g.to_string().contains("G1"));
    }

    #[test]
    fn rejects_out_of_limit_dispatch() {
        let g = gen().with_p_limits(10.0, 100.0).expect("valid");
        assert!(g.clone().with_power(5.0).is_err());
        assert!(g.with_power(101.0).is_err());
    }

    #[test]
    fn cost_curve_is_convex_and_finite() {
        let c = CostCurve::new(1.0, 2.0, 0.5).expect("valid");
        assert!((c.cost_at(10.0) - (1.0 + 20.0 + 50.0)).abs() < 1e-12);
        assert!((c.incremental_cost(10.0) - 12.0).abs() < 1e-12);
        assert!(CostCurve::new(0.0, -1.0, 0.0).is_err());
        assert!(CostCurve::new(f64::NAN, 0.0, 0.0).is_err());
    }

    #[test]
    fn offline_units_have_no_reserve() {
        let g = gen().with_service(false);
        assert_eq!(g.headroom_mw(), 0.0);
        assert_eq!(g.footroom_mw(), 0.0);
    }
}
