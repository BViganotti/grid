//! Two-winding transformer model.

use crate::error::ModelError;
use crate::ids::{BusId, TransformerId};
use crate::line::ElementStatus;
use crate::validation;
use std::fmt;

/// A two-winding transformer represented by series impedance on its own MVA
/// base, an off-nominal tap on the from side and an optional phase shift.
///
/// `impedance_pu` and `resistance_pu` are fractions (0.1 means 10 %). The
/// solver converts them to the system base using the transformer rating.
#[derive(Clone, Debug, PartialEq)]
pub struct Transformer {
    /// Stable identifier.
    pub id: TransformerId,
    /// Human-readable name.
    pub name: String,
    /// Primary bus.
    pub from: BusId,
    /// Secondary bus.
    pub to: BusId,
    /// Rated three-phase power in MVA.
    pub rated_mva: f64,
    /// Series impedance magnitude in per unit on the rated base.
    pub impedance_pu: f64,
    /// Series resistance in per unit on the rated base.
    pub resistance_pu: f64,
    /// From-side tap ratio in per unit of nominal.
    pub tap_ratio: f64,
    /// Phase shift in degrees (positive advances the from side).
    pub phase_shift_deg: f64,
    /// Operating state.
    pub status: ElementStatus,
}

impl Transformer {
    /// Create a transformer with a nominal tap and no phase shift.
    pub fn new(
        id: TransformerId,
        name: impl Into<String>,
        from: BusId,
        to: BusId,
        rated_mva: f64,
        impedance_pu: f64,
        resistance_pu: f64,
    ) -> Result<Self, ModelError> {
        let transformer = Self {
            id,
            name: name.into(),
            from,
            to,
            rated_mva,
            impedance_pu,
            resistance_pu,
            tap_ratio: 1.0,
            phase_shift_deg: 0.0,
            status: ElementStatus::InService,
        };
        transformer.validate()?;
        Ok(transformer)
    }

    /// Set the tap ratio.
    pub fn with_tap(mut self, tap_ratio: f64) -> Result<Self, ModelError> {
        self.tap_ratio = tap_ratio;
        self.validate()?;
        Ok(self)
    }

    /// Set the phase shift in degrees.
    pub fn with_phase_shift(mut self, degrees: f64) -> Result<Self, ModelError> {
        self.phase_shift_deg = degrees;
        self.validate()?;
        Ok(self)
    }

    /// Set the operating state.
    pub fn with_status(mut self, status: ElementStatus) -> Self {
        self.status = status;
        self
    }

    /// Series reactance in per unit on the rated base.
    ///
    /// Returns a non-negative value; validation guarantees `r <= z`.
    pub fn reactance_pu(&self) -> f64 {
        (self.impedance_pu * self.impedance_pu - self.resistance_pu * self.resistance_pu)
            .max(0.0)
            .sqrt()
    }

    /// True when the transformer conducts.
    pub const fn is_closed(&self) -> bool {
        self.status.is_closed()
    }

    /// Validate numeric ranges and the self-loop invariant.
    pub fn validate(&self) -> Result<(), ModelError> {
        validation::name("transformer", &self.name)?;
        if self.from == self.to {
            return Err(ModelError::SelfLoop { id: self.id.raw() });
        }
        validation::positive("transformer.rated_mva", self.rated_mva)?;
        validation::range("transformer.impedance_pu", self.impedance_pu, 1.0e-5, 2.0)?;
        validation::range("transformer.resistance_pu", self.resistance_pu, 0.0, 2.0)?;
        if self.resistance_pu > self.impedance_pu {
            return Err(ModelError::OutOfRange {
                field: "transformer.resistance_pu",
                value: self.resistance_pu,
                min: 0.0,
                max: self.impedance_pu,
            });
        }
        validation::range("transformer.tap_ratio", self.tap_ratio, 0.5, 2.0)?;
        validation::range(
            "transformer.phase_shift_deg",
            self.phase_shift_deg,
            -60.0,
            60.0,
        )?;
        Ok(())
    }
}

impl fmt::Display for Transformer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{} {} {}->{} {:.1} MVA",
            self.id, self.name, self.from, self.to, self.rated_mva
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn transformer_round_trip() {
        let t = Transformer::new(
            TransformerId::from_raw(0),
            "T1",
            BusId::from_raw(0),
            BusId::from_raw(1),
            100.0,
            0.1,
            0.01,
        )
        .expect("valid")
        .with_tap(1.05)
        .expect("valid")
        .with_phase_shift(5.0)
        .expect("valid");
        assert!((t.reactance_pu() - (0.01f64 - 0.0001).sqrt()).abs() < 1e-12);
        assert!(t.validate().is_ok());
        assert!(t.is_closed());
        assert!(t.to_string().contains("T1"));
    }

    #[test]
    fn rejects_impossible_resistance() {
        let t = Transformer::new(
            TransformerId::from_raw(0),
            "T",
            BusId::from_raw(0),
            BusId::from_raw(1),
            100.0,
            0.1,
            0.2,
        );
        assert!(t.is_err());
    }

    #[test]
    fn rejects_bad_tap_and_shift() {
        let t = Transformer::new(
            TransformerId::from_raw(0),
            "T",
            BusId::from_raw(0),
            BusId::from_raw(1),
            100.0,
            0.1,
            0.01,
        )
        .expect("valid");
        assert!(t.clone().with_tap(0.1).is_err());
        assert!(t.with_phase_shift(90.0).is_err());
    }
}
