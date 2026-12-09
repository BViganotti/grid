//! First-order governor model with droop, deadband and output limits.
//!
//! The governor is intentionally a reduced-order model: one lag from frequency
//! error to mechanical power, with the generator's rated MVA converting
//! per-unit droop into MW. This is adequate for primary-response studies and
//! is documented as a limitation for full turbine-boiler dynamics.

use grid_model::generator::Generator;
use grid_model::GeneratorId;

use crate::error::DynamicsError;

/// Per-generator governor state.
#[derive(Clone, Debug, PartialEq)]
pub struct GovernorUnit {
    /// Generator identifier.
    pub generator: GeneratorId,
    /// Rated apparent power in MVA (droop base).
    pub rated_mva: f64,
    /// Inertia constant H in seconds on the rated base.
    pub inertia_h: f64,
    /// Droop in per unit of rated power per unit frequency deviation.
    pub droop_pu: f64,
    /// Governor time constant in seconds.
    pub tau_s: f64,
    /// Governor deadband in hertz.
    pub deadband_hz: f64,
    /// Minimum mechanical power in MW.
    pub p_min_mw: f64,
    /// Maximum mechanical power in MW.
    pub p_max_mw: f64,
    /// Reference mechanical power in MW (equilibrium at nominal frequency).
    pub reference_mw: f64,
    /// Current mechanical power in MW.
    pub mechanical_mw: f64,
    /// Whether the unit is synchronised.
    pub online: bool,
}

impl GovernorUnit {
    /// Build a governor from a generator and an initial mechanical output.
    pub fn from_generator(
        generator: &Generator,
        initial_mechanical_mw: f64,
    ) -> Result<Self, DynamicsError> {
        if !initial_mechanical_mw.is_finite() {
            return Err(DynamicsError::InvalidValue {
                field: "initial_mechanical_mw",
                value: initial_mechanical_mw,
            });
        }
        if !generator.inertia_h.is_finite() || generator.inertia_h < 0.0 {
            return Err(DynamicsError::InvalidValue {
                field: "inertia_h",
                value: generator.inertia_h,
            });
        }
        if !generator.rated_mva.is_finite() || generator.rated_mva <= 0.0 {
            return Err(DynamicsError::InvalidValue {
                field: "rated_mva",
                value: generator.rated_mva,
            });
        }
        if !generator.governor_tau_s.is_finite() || generator.governor_tau_s <= 0.0 {
            return Err(DynamicsError::InvalidValue {
                field: "governor_tau_s",
                value: generator.governor_tau_s,
            });
        }
        let clamped = initial_mechanical_mw.clamp(generator.p_min_mw, generator.p_max_mw);
        Ok(Self {
            generator: generator.id,
            rated_mva: generator.rated_mva,
            inertia_h: generator.inertia_h,
            droop_pu: generator.droop_pu(),
            tau_s: generator.governor_tau_s,
            deadband_hz: 0.0,
            p_min_mw: generator.p_min_mw,
            p_max_mw: generator.p_max_mw,
            reference_mw: clamped,
            mechanical_mw: clamped,
            online: generator.in_service,
        })
    }

    /// Set the governor deadband in hertz.
    pub fn with_deadband_hz(mut self, deadband_hz: f64) -> Result<Self, DynamicsError> {
        if !deadband_hz.is_finite() || !(0.0..=2.0).contains(&deadband_hz) {
            return Err(DynamicsError::InvalidValue {
                field: "deadband_hz",
                value: deadband_hz,
            });
        }
        self.deadband_hz = deadband_hz;
        Ok(self)
    }

    /// Target mechanical power for a frequency deviation in per unit.
    ///
    /// Positive `deviation_pu` means over-frequency, which reduces output.
    /// Output is clamped to the generator limits.
    pub fn target_mw(&self, deviation_pu: f64, nominal_hz: f64, damping: bool) -> f64 {
        if !damping || !deviation_pu.is_finite() || self.droop_pu <= 0.0 {
            return self.reference_mw.clamp(self.p_min_mw, self.p_max_mw);
        }
        let frequency_error_hz = deviation_pu.abs() * nominal_hz;
        if frequency_error_hz < self.deadband_hz {
            return self.reference_mw.clamp(self.p_min_mw, self.p_max_mw);
        }
        let response_mw = -deviation_pu / self.droop_pu * self.rated_mva;
        (self.reference_mw + response_mw).clamp(self.p_min_mw, self.p_max_mw)
    }

    /// Time derivative of mechanical power in MW/s.
    pub fn derivative_mw_per_s(
        &self,
        deviation_pu: f64,
        nominal_hz: f64,
        damping: bool,
    ) -> f64 {
        if !self.online {
            return 0.0;
        }
        (self.target_mw(deviation_pu, nominal_hz, damping) - self.mechanical_mw) / self.tau_s
    }
}

/// Build governor units from generators and initial mechanical outputs.
pub fn build_units(
    network: &grid_model::Network,
    initial_mw: &[f64],
) -> Result<Vec<GovernorUnit>, DynamicsError> {
    if initial_mw.len() != network.generators().len() {
        return Err(DynamicsError::InvalidValue {
            field: "initial_mw length",
            value: initial_mw.len() as f64,
        });
    }
    let mut units = Vec::with_capacity(initial_mw.len());
    for (generator, initial) in network.generators().iter().zip(initial_mw) {
        units.push(GovernorUnit::from_generator(generator, *initial)?);
    }
    Ok(units)
}

#[cfg(test)]
mod tests {
    use super::*;
    use grid_model::{BusId, CostCurve};

    fn generator() -> Generator {
        Generator::new(GeneratorId::from_raw(0), "G", BusId::from_raw(0), 50.0, 100.0)
            .expect("gen")
            .with_p_limits(10.0, 100.0)
            .expect("limits")
            .with_rating(120.0)
            .expect("rating")
            .with_dynamics(5.0, 5.0, 2.0)
            .expect("dynamics")
            .with_cost(CostCurve::zero())
            .expect("cost")
    }

    #[test]
    fn equilibrium_has_zero_derivative() {
        let unit = GovernorUnit::from_generator(&generator(), 50.0).expect("unit");
        assert_eq!(unit.target_mw(0.0, 50.0, true), 50.0);
        assert!(unit.derivative_mw_per_s(0.0, 50.0, true).abs() < 1e-12);
    }

    #[test]
    fn droop_response_is_negative_for_overfrequency() {
        let unit = GovernorUnit::from_generator(&generator(), 50.0).expect("unit");
        // 0.01 pu over-frequency at 5 % droop: -0.01/0.05*120 = -24 MW.
        let target = unit.target_mw(0.01, 50.0, true);
        assert!((target - 26.0).abs() < 1e-9);
        assert!(unit.derivative_mw_per_s(0.01, 50.0, true) < 0.0);
    }

    #[test]
    fn deadband_suppresses_small_errors() {
        let unit = GovernorUnit::from_generator(&generator(), 50.0)
            .expect("unit")
            .with_deadband_hz(0.05)
            .expect("deadband");
        // 0.0005 pu * 50 Hz = 0.025 Hz, inside deadband.
        assert_eq!(unit.target_mw(0.0005, 50.0, true), 50.0);
        // 0.002 pu = 0.1 Hz, outside.
        assert!(unit.target_mw(0.002, 50.0, true) < 50.0);
    }

    #[test]
    fn limits_clamp_response() {
        let unit = GovernorUnit::from_generator(&generator(), 95.0).expect("unit");
        let target = unit.target_mw(0.1, 50.0, true);
        assert_eq!(target, 10.0);
    }

    #[test]
    fn rejects_invalid_initial_values() {
        assert!(GovernorUnit::from_generator(&generator(), f64::NAN).is_err());
        let unit = GovernorUnit::from_generator(&generator(), 50.0).expect("unit");
        assert!(unit.with_deadband_hz(-1.0).is_err());
    }
}
