//! Bus model.
//!
//! A bus is a balanced three-phase node with a nominal voltage, a voltage
//! setpoint (used by slack and PV buses), voltage limits, an optional
//! shunt and an optional one-line diagram position.

use crate::error::ModelError;
use crate::ids::BusId;
use crate::validation;
use std::fmt;

/// Role of a bus in the load-flow problem.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BusKind {
    /// Voltage magnitude and angle are fixed (the angle reference).
    Slack,
    /// Active power and voltage magnitude are fixed; reactive power floats.
    Pv,
    /// Active and reactive power are fixed; voltage floats.
    Pq,
}

impl BusKind {
    /// Stable lowercase name used by JSON and the UI.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Slack => "slack",
            Self::Pv => "pv",
            Self::Pq => "pq",
        }
    }

    /// Parse a case-insensitive bus kind.
    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "slack" => Some(Self::Slack),
            "pv" => Some(Self::Pv),
            "pq" => Some(Self::Pq),
            _ => None,
        }
    }
}

impl fmt::Display for BusKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Optional one-line diagram position in normalised coordinates.
///
/// Both coordinates lie in `[0, 1]`. Missing positions are laid out by the UI.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Layout {
    /// Horizontal position.
    pub x: f64,
    /// Vertical position.
    pub y: f64,
}

impl Layout {
    /// Construct a validated layout.
    pub fn new(x: f64, y: f64) -> Result<Self, ModelError> {
        validation::range("layout.x", x, 0.0, 1.0)?;
        validation::range("layout.y", y, 0.0, 1.0)?;
        Ok(Self { x, y })
    }
}

/// A balanced network bus.
#[derive(Clone, Debug, PartialEq)]
pub struct Bus {
    /// Stable identifier.
    pub id: BusId,
    /// Human-readable name.
    pub name: String,
    /// Nominal line-to-line voltage in kV.
    pub nominal_kv: f64,
    /// Load-flow role.
    pub kind: BusKind,
    /// Voltage magnitude setpoint in per unit (slack/PV).
    pub voltage_setpoint_pu: f64,
    /// Lower acceptable operating voltage in per unit.
    pub voltage_min_pu: f64,
    /// Upper acceptable operating voltage in per unit.
    pub voltage_max_pu: f64,
    /// Shunt conductance in MW at 1.0 pu (positive is load).
    pub shunt_conductance_mw: f64,
    /// Shunt susceptance in MVAr at 1.0 pu (positive is capacitive).
    pub shunt_susceptance_mvar: f64,
    /// Optional diagram position.
    pub layout: Option<Layout>,
}

impl Bus {
    /// Create a bus with conservative operating limits (0.90–1.10 pu).
    pub fn new(
        id: BusId,
        name: impl Into<String>,
        nominal_kv: f64,
        kind: BusKind,
    ) -> Result<Self, ModelError> {
        let bus = Self {
            id,
            name: name.into(),
            nominal_kv,
            kind,
            voltage_setpoint_pu: 1.0,
            voltage_min_pu: 0.9,
            voltage_max_pu: 1.1,
            shunt_conductance_mw: 0.0,
            shunt_susceptance_mvar: 0.0,
            layout: None,
        };
        bus.validate()?;
        Ok(bus)
    }

    /// Set the voltage magnitude setpoint.
    pub fn with_voltage_setpoint(mut self, value: f64) -> Result<Self, ModelError> {
        self.voltage_setpoint_pu = value;
        self.validate()?;
        Ok(self)
    }

    /// Set voltage operating limits.
    pub fn with_limits(mut self, min_pu: f64, max_pu: f64) -> Result<Self, ModelError> {
        self.voltage_min_pu = min_pu;
        self.voltage_max_pu = max_pu;
        self.validate()?;
        Ok(self)
    }

    /// Set shunt admittance (MW and MVAr at nominal voltage).
    pub fn with_shunt(
        mut self,
        conductance_mw: f64,
        susceptance_mvar: f64,
    ) -> Result<Self, ModelError> {
        self.shunt_conductance_mw = conductance_mw;
        self.shunt_susceptance_mvar = susceptance_mvar;
        self.validate()?;
        Ok(self)
    }

    /// Set the diagram position.
    pub fn with_layout(mut self, x: f64, y: f64) -> Result<Self, ModelError> {
        self.layout = Some(Layout::new(x, y)?);
        Ok(self)
    }

    /// Validate every field of the bus.
    pub fn validate(&self) -> Result<(), ModelError> {
        validation::name("bus", &self.name)?;
        validation::range("bus.nominal_kv", self.nominal_kv, 0.1, 1_200.0)?;
        validation::range(
            "bus.voltage_setpoint_pu",
            self.voltage_setpoint_pu,
            0.5,
            1.5,
        )?;
        validation::range("bus.voltage_min_pu", self.voltage_min_pu, 0.5, 1.5)?;
        validation::range("bus.voltage_max_pu", self.voltage_max_pu, 0.5, 1.5)?;
        if self.voltage_min_pu > self.voltage_max_pu {
            return Err(ModelError::OutOfRange {
                field: "bus.voltage_min_pu",
                value: self.voltage_min_pu,
                min: 0.5,
                max: self.voltage_max_pu,
            });
        }
        validation::range(
            "bus.shunt_conductance_mw",
            self.shunt_conductance_mw,
            -1.0e5,
            1.0e5,
        )?;
        validation::range(
            "bus.shunt_susceptance_mvar",
            self.shunt_susceptance_mvar,
            -1.0e5,
            1.0e5,
        )?;
        if let Some(layout) = self.layout {
            validation::range("layout.x", layout.x, 0.0, 1.0)?;
            validation::range("layout.y", layout.y, 0.0, 1.0)?;
        }
        Ok(())
    }

    /// True when the bus is the angle reference.
    pub const fn is_slack(&self) -> bool {
        matches!(self.kind, BusKind::Slack)
    }

    /// True when the bus has a fixed voltage magnitude.
    pub const fn has_fixed_voltage(&self) -> bool {
        matches!(self.kind, BusKind::Slack | BusKind::Pv)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn valid_bus_round_trips() {
        let bus = Bus::new(BusId::from_raw(0), "North", 230.0, BusKind::Slack)
            .expect("valid")
            .with_layout(0.2, 0.5)
            .expect("valid layout");
        assert!(bus.validate().is_ok());
        assert!(bus.is_slack());
        assert!(bus.has_fixed_voltage());
        assert_eq!(BusKind::parse("PV"), Some(BusKind::Pv));
        assert_eq!(BusKind::parse("wat"), None);
    }

    #[test]
    fn rejects_bad_voltage() {
        assert!(Bus::new(BusId::from_raw(0), "X", 0.0, BusKind::Pq).is_err());
        let mut bus = Bus::new(BusId::from_raw(0), "X", 110.0, BusKind::Pq).expect("valid");
        bus.voltage_min_pu = 1.2;
        bus.voltage_max_pu = 0.8;
        assert!(bus.validate().is_err());
    }

    #[test]
    fn rejects_long_and_control_names() {
        assert!(Bus::new(BusId::from_raw(0), "", 110.0, BusKind::Pq).is_err());
        assert!(Bus::new(BusId::from_raw(0), "a\u{0}b", 110.0, BusKind::Pq).is_err());
        assert!(Bus::new(BusId::from_raw(0), "x".repeat(200), 110.0, BusKind::Pq).is_err());
    }
}
