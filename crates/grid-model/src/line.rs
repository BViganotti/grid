//! AC transmission line model.

use crate::error::ModelError;
use crate::ids::{BusId, LineId};
use crate::validation;
use std::fmt;

/// In-service / open state shared by branch-like elements.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ElementStatus {
    /// Element participates in the network.
    InService,
    /// Element is disconnected but retains its settings.
    Open,
}

impl ElementStatus {
    /// Stable lowercase name used by JSON and the UI.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::InService => "in_service",
            Self::Open => "open",
        }
    }

    /// Parse a status string.
    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "in_service" | "in-service" | "closed" | "online" => Some(Self::InService),
            "open" | "offline" | "tripped" => Some(Self::Open),
            _ => None,
        }
    }

    /// True for an in-service element.
    pub const fn is_closed(self) -> bool {
        matches!(self, Self::InService)
    }
}

impl fmt::Display for ElementStatus {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Default maximum current rating used when a scenario omits one.
pub const DEFAULT_RATING_MVA: f64 = 100.0;

/// A series branch with total charging susceptance.
///
/// Impedance is stored in ohms on the network's nominal voltage base and the
/// total line-charging susceptance in siemens. The solver converts both to per
/// unit and splits the charging susceptance equally between the terminals.
#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    /// Stable identifier.
    pub id: LineId,
    /// Human-readable name.
    pub name: String,
    /// Sending-end bus.
    pub from: BusId,
    /// Receiving-end bus.
    pub to: BusId,
    /// Series resistance in ohms.
    pub resistance_ohm: f64,
    /// Series reactance in ohms.
    pub reactance_ohm: f64,
    /// Total charging susceptance in siemens.
    pub charging_siemens: f64,
    /// Thermal rating in MVA (three-phase).
    pub rating_mva: f64,
    /// Operating state.
    pub status: ElementStatus,
}

impl Line {
    /// Create a line with no charging and a 100 MVA rating.
    pub fn new(
        id: LineId,
        name: impl Into<String>,
        from: BusId,
        to: BusId,
        resistance_ohm: f64,
        reactance_ohm: f64,
    ) -> Result<Self, ModelError> {
        let line = Self {
            id,
            name: name.into(),
            from,
            to,
            resistance_ohm,
            reactance_ohm,
            charging_siemens: 0.0,
            rating_mva: DEFAULT_RATING_MVA,
            status: ElementStatus::InService,
        };
        line.validate()?;
        Ok(line)
    }

    /// Set total charging susceptance in siemens.
    pub fn with_charging(mut self, siemens: f64) -> Result<Self, ModelError> {
        self.charging_siemens = siemens;
        self.validate()?;
        Ok(self)
    }

    /// Set the thermal rating in MVA.
    pub fn with_rating(mut self, rating_mva: f64) -> Result<Self, ModelError> {
        self.rating_mva = rating_mva;
        self.validate()?;
        Ok(self)
    }

    /// Set the operating state.
    pub fn with_status(mut self, status: ElementStatus) -> Self {
        self.status = status;
        self
    }

    /// Complex series impedance in ohms.
    pub fn impedance_ohm(&self) -> (f64, f64) {
        (self.resistance_ohm, self.reactance_ohm)
    }

    /// True when the line conducts.
    pub const fn is_closed(&self) -> bool {
        self.status.is_closed()
    }

    /// Validate numeric ranges and the self-loop invariant.
    pub fn validate(&self) -> Result<(), ModelError> {
        validation::name("line", &self.name)?;
        if self.from == self.to {
            return Err(ModelError::SelfLoop { id: self.id.raw() });
        }
        validation::range("line.resistance_ohm", self.resistance_ohm, 0.0, 1.0e7)?;
        validation::range("line.reactance_ohm", self.reactance_ohm, -1.0e7, 1.0e7)?;
        let magnitude = self.resistance_ohm.hypot(self.reactance_ohm);
        if magnitude < 1.0e-9 {
            return Err(ModelError::OutOfRange {
                field: "line.impedance_magnitude",
                value: magnitude,
                min: 1.0e-9,
                max: 1.0e7,
            });
        }
        validation::range("line.charging_siemens", self.charging_siemens, 0.0, 10.0)?;
        validation::range("line.rating_mva", self.rating_mva, 0.001, 1.0e6)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids() -> (BusId, BusId) {
        (BusId::from_raw(0), BusId::from_raw(1))
    }

    #[test]
    fn line_round_trip() {
        let (a, b) = ids();
        let line = Line::new(LineId::from_raw(0), "L1", a, b, 1.0, 10.0)
            .expect("valid")
            .with_charging(0.0002)
            .expect("valid")
            .with_rating(150.0)
            .expect("valid");
        assert_eq!(line.impedance_ohm(), (1.0, 10.0));
        assert!(line.is_closed());
        assert!(line.validate().is_ok());
        assert_eq!(ElementStatus::parse("tripped"), Some(ElementStatus::Open));
    }

    #[test]
    fn rejects_self_loop_and_zero_impedance() {
        let (a, _) = ids();
        assert!(Line::new(LineId::from_raw(0), "L", a, a, 1.0, 2.0).is_err());
        assert!(Line::new(LineId::from_raw(0), "L", a, BusId::from_raw(1), 0.0, 0.0).is_err());
        assert!(Line::new(LineId::from_raw(0), "L", a, BusId::from_raw(1), -1.0, 2.0).is_err());
    }

    #[test]
    fn status_parsing_is_strict() {
        assert!(ElementStatus::parse("CLOSED").is_some());
        assert!(ElementStatus::parse("maybe").is_none());
    }
}
