//! Per-unit conversion and bus injection specification.
//!
//! The solver chooses each bus's nominal voltage as its voltage base. Lines
//! therefore convert with the sending bus base; transformers convert their
//! rated per-unit impedance to the system MVA base. This is the standard
//! positive-sequence assumption documented in `docs/MODEL.md`.

use grid_model::bus::BusKind;
use grid_model::line::Line;
use grid_model::network::Network;
use grid_model::transformer::Transformer;
use grid_model::units;

use crate::complex::Complex;

/// System-wide per-unit base.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SystemBase {
    /// Three-phase power base in MVA.
    pub mva: f64,
    /// Nominal frequency in hertz.
    pub frequency_hz: f64,
}

impl SystemBase {
    /// Construct a finite, positive base.
    pub fn new(mva: f64, frequency_hz: f64) -> Option<Self> {
        if mva.is_finite()
            && mva > 0.0
            && frequency_hz.is_finite()
            && frequency_hz > 0.0
        {
            Some(Self { mva, frequency_hz })
        } else {
            None
        }
    }

    /// Derive the base from a validated network.
    pub fn from_network(network: &Network) -> Self {
        Self {
            mva: network.base_mva(),
            frequency_hz: network.frequency_hz(),
        }
    }

    /// Per-unit voltage change to hertz.
    pub fn deviation_to_hertz(&self, deviation_pu: f64) -> f64 {
        self.frequency_hz * (1.0 + deviation_pu)
    }

    /// Hertz deviation from nominal to per unit.
    pub fn hertz_to_deviation(&self, hertz: f64) -> f64 {
        if self.frequency_hz > 0.0 {
            (hertz - self.frequency_hz) / self.frequency_hz
        } else {
            0.0
        }
    }
}

/// One bus's specified injection and voltage constraints.
#[derive(Clone, Debug, PartialEq)]
pub struct BusInjection {
    /// Bus identifier.
    pub bus: grid_model::BusId,
    /// Original load-flow kind.
    pub kind: BusKind,
    /// Specified net active injection in per unit (positive into network).
    pub p_pu: f64,
    /// Specified net reactive injection in per unit (positive into network).
    pub q_pu: f64,
    /// Voltage magnitude setpoint for slack/PV buses.
    pub voltage_setpoint_pu: f64,
    /// Aggregate minimum generator reactive power in per unit.
    pub q_min_pu: f64,
    /// Aggregate maximum generator reactive power in per unit.
    pub q_max_pu: f64,
    /// Online load active power at the bus in MW.
    pub load_mw: f64,
    /// Online load reactive power at the bus in MVAr.
    pub load_mvar: f64,
    /// Online generation at the bus.
    pub has_generation: bool,
}

/// Per-bus injection table in model order.
#[derive(Clone, Debug)]
pub struct Injections {
    /// One entry per bus.
    pub buses: Vec<BusInjection>,
    /// Total online load in MW.
    pub total_load_mw: f64,
    /// Total online load in MVAr.
    pub total_load_mvar: f64,
    /// Total scheduled online generation in MW.
    pub scheduled_generation_mw: f64,
}

impl Injections {
    /// Build the table from a validated network.
    pub fn from_network(network: &Network, base: &SystemBase) -> Self {
        let mut buses = Vec::with_capacity(network.buses().len());
        let mut total_load_mw = 0.0;
        let mut total_load_mvar = 0.0;
        let mut scheduled_generation_mw = 0.0;
        for bus in network.buses() {
            let mut generation_mw = 0.0;
            let mut q_min = 0.0;
            let mut q_max = 0.0;
            let mut has_generation = false;
            for generator in network.generators() {
                if generator.in_service && generator.bus == bus.id {
                    generation_mw += generator.p_mw;
                    q_min += generator.q_min_mvar;
                    q_max += generator.q_max_mvar;
                    has_generation = true;
                    scheduled_generation_mw += generator.p_mw;
                }
            }
            let mut load_mw = 0.0;
            let mut load_mvar = 0.0;
            for load in network.loads() {
                if load.in_service && load.bus == bus.id {
                    load_mw += load.p_mw;
                    load_mvar += load.q_mvar;
                }
            }
            total_load_mw += load_mw;
            total_load_mvar += load_mvar;
            buses.push(BusInjection {
                bus: bus.id,
                kind: bus.kind,
                p_pu: (generation_mw - load_mw) / base.mva,
                q_pu: -load_mvar / base.mva,
                voltage_setpoint_pu: bus.voltage_setpoint_pu,
                q_min_pu: q_min / base.mva,
                q_max_pu: q_max / base.mva,
                load_mw,
                load_mvar,
                has_generation,
            });
        }
        Self {
            buses,
            total_load_mw,
            total_load_mvar,
            scheduled_generation_mw,
        }
    }
}

/// Convert a line to per-unit series admittance and total charging
/// susceptance, using the sending bus voltage base.
pub fn line_parameters(
    line: &Line,
    from_kv: f64,
    base: &SystemBase,
) -> Option<(Complex, f64)> {
    let zbase = units::base_impedance(from_kv, base.mva)?;
    let z_pu = Complex::new(line.resistance_ohm / zbase, line.reactance_ohm / zbase);
    let y = z_pu.inv()?;
    let b_pu = line.charging_siemens * zbase;
    if b_pu.is_finite() {
        Some((y, b_pu))
    } else {
        None
    }
}

/// Convert a transformer to per-unit series admittance and complex tap.
///
/// The impedance is moved from the transformer's own MVA base to the system
/// base. Complex tap convention follows the standard MATPOWER formulation:
/// the tap is on the from side and a positive phase shift advances it.
pub fn transformer_parameters(
    transformer: &Transformer,
    base: &SystemBase,
) -> Option<(Complex, Complex)> {
    let scale = base.mva / transformer.rated_mva;
    let z_pu = Complex::new(
        transformer.resistance_pu * scale,
        transformer.reactance_pu() * scale,
    );
    let y = z_pu.inv()?;
    let shift = transformer.phase_shift_deg.to_radians();
    let tap = Complex::from_polar(transformer.tap_ratio, shift);
    if y.is_finite() && tap.is_finite() {
        Some((y, tap))
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use grid_model::demo;

    #[test]
    fn base_derives_from_network() {
        let network = demo::three_bus().expect("demo");
        let base = SystemBase::from_network(&network);
        assert!((base.mva - 100.0).abs() < 1e-12);
        assert!((base.frequency_hz - 50.0).abs() < 1e-12);
        assert!((base.deviation_to_hertz(-0.02) - 49.0).abs() < 1e-12);
        assert!(SystemBase::new(0.0, 50.0).is_none());
    }

    #[test]
    fn line_per_unit_matches_base_conversion() {
        let network = demo::three_bus().expect("demo");
        let base = SystemBase::from_network(&network);
        let line = &network.lines()[0];
        let (y, b) = line_parameters(line, network.buses()[0].nominal_kv, &base).expect("params");
        // 230 kV, 100 MVA: Zbase 529 ohm; z = 2 + j20 ohm.
        let zbase = 529.0;
        let expected = Complex::new(2.0 / zbase, 20.0 / zbase).inv().expect("inverse");
        assert!((y - expected).abs() < 1e-15);
        assert!((b - line.charging_siemens * zbase).abs() < 1e-15);
    }

    #[test]
    fn transformer_tap_and_base_change() {
        let network = demo::five_bus().expect("demo");
        let base = SystemBase::from_network(&network);
        let transformer = &network.transformers()[0];
        let (y, tap) = transformer_parameters(transformer, &base).expect("params");
        assert!((tap.abs() - transformer.tap_ratio).abs() < 1e-12);
        let z_pu_sys = Complex::new(
            transformer.resistance_pu * base.mva / transformer.rated_mva,
            transformer.reactance_pu() * base.mva / transformer.rated_mva,
        );
        assert!((y * z_pu_sys - Complex::ONE).abs() < 1e-12);
    }

    #[test]
    fn injections_aggregate_generation_and_load() {
        let network = demo::three_bus().expect("demo");
        let base = SystemBase::from_network(&network);
        let injections = Injections::from_network(&network, &base);
        assert_eq!(injections.buses.len(), 3);
        assert!((injections.total_load_mw - 150.0).abs() < 1e-12);
        assert!((injections.scheduled_generation_mw - 180.0).abs() < 1e-12);
        let load_bus = &injections.buses[2];
        assert!((load_bus.p_pu + 1.5).abs() < 1e-12);
        assert!((load_bus.q_pu + 0.45).abs() < 1e-12);
        assert!(!load_bus.has_generation);
        assert!(injections.buses[1].has_generation);
    }
}
