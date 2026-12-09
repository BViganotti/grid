//! Constant-power load model.

use crate::error::ModelError;
use crate::ids::{BusId, LoadId};
use crate::validation;
use std::fmt;

/// A balanced constant-power load.
///
/// The model intentionally supports only constant P/Q in v1. Voltage-dependent
/// ZIP behaviour is listed as a limitation rather than approximated silently.
#[derive(Clone, Debug, PartialEq)]
pub struct Load {
    /// Stable identifier.
    pub id: LoadId,
    /// Human-readable name.
    pub name: String,
    /// Connection bus.
    pub bus: BusId,
    /// Active power demand in MW (non-negative).
    pub p_mw: f64,
    /// Reactive power demand in MVAr (positive is inductive).
    pub q_mvar: f64,
    /// Service state.
    pub in_service: bool,
}

impl Load {
    /// Create an in-service load.
    pub fn new(
        id: LoadId,
        name: impl Into<String>,
        bus: BusId,
        p_mw: f64,
        q_mvar: f64,
    ) -> Result<Self, ModelError> {
        let load = Self {
            id,
            name: name.into(),
            bus,
            p_mw,
            q_mvar,
            in_service: true,
        };
        load.validate()?;
        Ok(load)
    }

    /// Set the demand.
    pub fn with_demand(mut self, p_mw: f64, q_mvar: f64) -> Result<Self, ModelError> {
        self.p_mw = p_mw;
        self.q_mvar = q_mvar;
        self.validate()?;
        Ok(self)
    }

    /// Set the service state.
    pub fn with_service(mut self, in_service: bool) -> Self {
        self.in_service = in_service;
        self
    }

    /// Validate fields.
    pub fn validate(&self) -> Result<(), ModelError> {
        validation::name("load", &self.name)?;
        validation::range("load.p_mw", self.p_mw, 0.0, 1.0e7)?;
        validation::range("load.q_mvar", self.q_mvar, -1.0e7, 1.0e7)?;
        Ok(())
    }
}

impl fmt::Display for Load {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{} {} at {} ({:.1} MW, {:.1} MVAr)",
            self.id, self.name, self.bus, self.p_mw, self.q_mvar
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn load_round_trip() {
        let load = Load::new(
            LoadId::from_raw(0),
            "Town",
            BusId::from_raw(2),
            80.0,
            20.0,
        )
        .expect("valid");
        assert!(load.in_service);
        assert!(load.to_string().contains("Town"));
        assert!(load.validate().is_ok());
    }

    #[test]
    fn rejects_negative_active_demand() {
        assert!(Load::new(
            LoadId::from_raw(0),
            "Bad",
            BusId::from_raw(0),
            -1.0,
            0.0
        )
        .is_err());
    }

    #[test]
    fn service_can_be_changed() {
        let load = Load::new(
            LoadId::from_raw(0),
            "Town",
            BusId::from_raw(0),
            1.0,
            0.0,
        )
        .expect("valid")
        .with_service(false);
        assert!(!load.in_service);
    }
}
