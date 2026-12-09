//! Uniform-frequency simulation with inertia, damping and governor response.

use grid_model::{GeneratorId, Network};

use crate::error::DynamicsError;
use crate::governor::{build_units, GovernorUnit};
use grid_solver::{FlowResult, LoadFlow, SystemBase};

/// Hard limit on integration steps in one `advance` call.
pub const MAX_STEPS: usize = 200_000;
/// Hard limit on stored samples in one trace.
pub const MAX_SAMPLES: usize = 100_000;
/// Maximum simulated duration in seconds.
pub const MAX_DURATION_S: f64 = 3_600.0;

/// One recorded frequency sample.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FrequencySample {
    /// Simulation time in seconds.
    pub time_s: f64,
    /// Frequency in hertz.
    pub frequency_hz: f64,
    /// Per-unit frequency deviation from nominal.
    pub deviation_pu: f64,
    /// Total online mechanical power in MW.
    pub mechanical_mw: f64,
    /// Electrical demand including losses in MW.
    pub electrical_mw: f64,
    /// Total online inertia constant in seconds on the system base.
    pub inertia_h: f64,
    /// Stored kinetic energy in megajoules relative to standstill.
    pub kinetic_mj: f64,
}

/// Result of a frequency integration window.
#[derive(Clone, Debug)]
pub struct FrequencyTrace {
    /// Samples in time order.
    pub samples: Vec<FrequencySample>,
    /// Simulated duration in seconds.
    pub duration_s: f64,
    /// Integration step in seconds.
    pub dt_s: f64,
    /// Initial per-unit deviation.
    pub initial_deviation_pu: f64,
    /// Final per-unit deviation.
    pub final_deviation_pu: f64,
    /// Minimum frequency in hertz.
    pub min_hz: f64,
    /// Maximum frequency in hertz.
    pub max_hz: f64,
    /// Net energy from mechanical minus electrical power in MJ.
    pub net_energy_injected_mj: f64,
}

impl FrequencyTrace {
    /// Final frequency in hertz.
    pub fn final_hz(&self) -> f64 {
        self.samples
            .last()
            .map(|sample| sample.frequency_hz)
            .unwrap_or(0.0)
    }

    /// Largest absolute rate of change of frequency in Hz/s estimated from
    /// adjacent samples.
    pub fn max_rocof_hz_per_s(&self) -> f64 {
        let mut worst = 0.0_f64;
        for pair in self.samples.windows(2) {
            let dt = pair[1].time_s - pair[0].time_s;
            if dt > 0.0 {
                let rocof = (pair[1].frequency_hz - pair[0].frequency_hz) / dt;
                worst = worst.max(rocof.abs());
            }
        }
        worst
    }

    /// Kinetic-energy change over the window in MJ.
    pub fn kinetic_change_mj(&self) -> f64 {
        match (self.samples.first(), self.samples.last()) {
            (Some(first), Some(last)) => last.kinetic_mj - first.kinetic_mj,
            _ => 0.0,
        }
    }

    /// Integrate `(Pm - Pe) * omega` over the samples with the trapezoidal
    /// rule. With zero damping this equals the kinetic-energy change.
    pub fn mechanical_minus_electrical_work_mj(&self) -> f64 {
        let mut work = 0.0;
        for pair in self.samples.windows(2) {
            let dt = pair[1].time_s - pair[0].time_s;
            let power_a = pair[0].mechanical_mw - pair[0].electrical_mw;
            let power_b = pair[1].mechanical_mw - pair[1].electrical_mw;
            let omega_a = 1.0 + pair[0].deviation_pu;
            let omega_b = 1.0 + pair[1].deviation_pu;
            work += 0.5 * (power_a * omega_a + power_b * omega_b) * dt;
        }
        work
    }
}

/// Uniform-frequency model.
///
/// One global frequency is shared by all online generators. Each unit carries
/// its own inertia, governor droop and first-order lag. Load damping is
/// modelled as a power term proportional to frequency deviation.
#[derive(Clone, Debug)]
pub struct FrequencySimulator {
    nominal_hz: f64,
    base_mva: f64,
    damping_pu: f64,
    electrical_load_mw: f64,
    time_s: f64,
    deviation_pu: f64,
    units: Vec<GovernorUnit>,
    governor_enabled: bool,
}

impl FrequencySimulator {
    /// Construct from a network and explicit initial mechanical outputs.
    ///
    /// `initial_mw` must have one entry per generator in model order. Offline
    /// generators are retained in the list but do not contribute inertia.
    pub fn new(
        network: &Network,
        base: SystemBase,
        initial_mw: &[f64],
        electrical_load_mw: f64,
        damping_pu: f64,
    ) -> Result<Self, DynamicsError> {
        network.validate()?;
        if !electrical_load_mw.is_finite() || electrical_load_mw < 0.0 {
            return Err(DynamicsError::InvalidValue {
                field: "electrical_load_mw",
                value: electrical_load_mw,
            });
        }
        if !damping_pu.is_finite() || !(0.0..=50.0).contains(&damping_pu) {
            return Err(DynamicsError::InvalidValue {
                field: "damping_pu",
                value: damping_pu,
            });
        }
        let units = build_units(network, initial_mw)?;
        if !units.iter().any(|unit| unit.online) {
            return Err(DynamicsError::NoGenerators);
        }
        let simulator = Self {
            nominal_hz: base.frequency_hz,
            base_mva: base.mva,
            damping_pu,
            electrical_load_mw,
            time_s: 0.0,
            deviation_pu: 0.0,
            units,
            governor_enabled: true,
        };
        if simulator.system_inertia_h() <= 0.0 {
            return Err(DynamicsError::ZeroInertia);
        }
        Ok(simulator)
    }

    /// Construct an equilibrium simulator from a solved power flow.
    ///
    /// Bus-level slack generation is distributed among generators at that bus
    /// in proportion to their scheduled output (equal shares if all schedules
    /// are zero). Electrical demand is load plus solved losses.
    pub fn from_load_flow(
        network: &Network,
        base: SystemBase,
        solution: &LoadFlow,
        flows: &FlowResult,
        damping_pu: f64,
    ) -> Result<Self, DynamicsError> {
        if !solution.converged() {
            return Err(DynamicsError::InvalidValue {
                field: "load_flow.converged",
                value: 0.0,
            });
        }
        let mut initial = vec![0.0; network.generators().len()];
        for bus in network.buses() {
            let indexes: Vec<usize> = network
                .generators()
                .iter()
                .enumerate()
                .filter(|(_, generator)| generator.in_service && generator.bus == bus.id)
                .map(|(index, _)| index)
                .collect();
            if indexes.is_empty() {
                continue;
            }
            let bus_generation = solution
                .bus(bus.id)
                .map(|result| result.p_generation_mw)
                .unwrap_or(0.0);
            let sum_weight: f64 = indexes
                .iter()
                .map(|index| network.generators()[*index].p_mw.max(0.0))
                .sum();
            if sum_weight > 0.0 {
                let mut assigned = 0.0;
                for (position, index) in indexes.iter().enumerate() {
                    let share = if position + 1 == indexes.len() {
                        bus_generation - assigned
                    } else {
                        bus_generation * network.generators()[*index].p_mw.max(0.0) / sum_weight
                    };
                    initial[*index] = share;
                    assigned += share;
                }
            } else {
                let share = bus_generation / indexes.len() as f64;
                for index in indexes {
                    initial[index] = share;
                }
            }
        }
        let electrical_load_mw = flows.load_mw + flows.total_loss_mw;
        Self::new(network, base, &initial, electrical_load_mw, damping_pu)
    }

    /// Nominal frequency in hertz.
    pub fn nominal_hz(&self) -> f64 {
        self.nominal_hz
    }

    /// Current frequency in hertz.
    pub fn frequency_hz(&self) -> f64 {
        self.nominal_hz * (1.0 + self.deviation_pu)
    }

    /// Current per-unit deviation.
    pub fn deviation_pu(&self) -> f64 {
        self.deviation_pu
    }

    /// Simulation time in seconds.
    pub fn time_s(&self) -> f64 {
        self.time_s
    }

    /// Electrical demand including losses in MW.
    pub fn electrical_load_mw(&self) -> f64 {
        self.electrical_load_mw
    }

    /// Governor units.
    pub fn units(&self) -> &[GovernorUnit] {
        &self.units
    }

    /// Enable or disable all governor droop response.
    pub fn set_governors_enabled(&mut self, enabled: bool) {
        self.governor_enabled = enabled;
    }

    /// Set load damping in per-unit power per per-unit deviation.
    pub fn set_damping_pu(&mut self, damping_pu: f64) -> Result<(), DynamicsError> {
        if !damping_pu.is_finite() || !(0.0..=50.0).contains(&damping_pu) {
            return Err(DynamicsError::InvalidValue {
                field: "damping_pu",
                value: damping_pu,
            });
        }
        self.damping_pu = damping_pu;
        Ok(())
    }

    /// Total online inertia constant on the system MVA base.
    pub fn system_inertia_h(&self) -> f64 {
        if self.base_mva <= 0.0 {
            return 0.0;
        }
        self.units
            .iter()
            .filter(|unit| unit.online)
            .map(|unit| unit.inertia_h * unit.rated_mva / self.base_mva)
            .sum()
    }

    /// Total online mechanical power in MW.
    pub fn total_mechanical_mw(&self) -> f64 {
        self.units
            .iter()
            .filter(|unit| unit.online)
            .map(|unit| unit.mechanical_mw)
            .sum()
    }

    /// Apply a load step in MW. A negative value is a load reduction.
    pub fn apply_load_step(&mut self, delta_mw: f64) -> Result<(), DynamicsError> {
        if !delta_mw.is_finite() {
            return Err(DynamicsError::InvalidValue {
                field: "load_step_mw",
                value: delta_mw,
            });
        }
        let updated = self.electrical_load_mw + delta_mw;
        if updated < 0.0 {
            return Err(DynamicsError::NegativeLoad);
        }
        self.electrical_load_mw = updated;
        Ok(())
    }

    /// Trip an online generator. Its inertia and mechanical power are removed.
    pub fn trip_generator(&mut self, id: GeneratorId) -> Result<(), DynamicsError> {
        let unit = self
            .units
            .iter_mut()
            .find(|unit| unit.generator == id)
            .ok_or(DynamicsError::UnknownGenerator { id: id.raw() })?;
        if !unit.online {
            return Err(DynamicsError::GeneratorOffline { id: id.raw() });
        }
        unit.online = false;
        unit.mechanical_mw = 0.0;
        // Tripping the final unit is a legal event; the next integration step
        // will return ZeroInertia because frequency is no longer defined.
        Ok(())
    }

    /// Integrate for a duration with a fixed step and record a trace.
    ///
    /// `sample_every` records every Nth step; the final state is always
    /// recorded. Both step and sample counts are hard bounded.
    pub fn advance(
        &mut self,
        duration_s: f64,
        dt_s: f64,
        sample_every: usize,
    ) -> Result<FrequencyTrace, DynamicsError> {
        if !duration_s.is_finite() || duration_s < 0.0 || duration_s > MAX_DURATION_S {
            return Err(DynamicsError::InvalidValue {
                field: "duration_s",
                value: duration_s,
            });
        }
        if !dt_s.is_finite() || !(1.0e-4..=1.0).contains(&dt_s) {
            return Err(DynamicsError::InvalidValue {
                field: "dt_s",
                value: dt_s,
            });
        }
        if sample_every == 0 {
            return Err(DynamicsError::InvalidValue {
                field: "sample_every",
                value: 0.0,
            });
        }
        let steps = if duration_s == 0.0 {
            0
        } else {
            (duration_s / dt_s).ceil() as usize
        };
        if steps > MAX_STEPS {
            return Err(DynamicsError::TooManySteps {
                requested: steps,
                max: MAX_STEPS,
            });
        }
        let sample_count = steps / sample_every + 2;
        if sample_count > MAX_SAMPLES {
            return Err(DynamicsError::TooManySteps {
                requested: sample_count,
                max: MAX_SAMPLES,
            });
        }
        let initial_deviation = self.deviation_pu;
        let mut samples = Vec::with_capacity(sample_count);
        samples.push(self.sample());
        let mut net_energy_injected_mj = 0.0;
        let mut simulated = 0.0;
        for step in 0..steps {
            let remaining = duration_s - simulated;
            let h = dt_s.min(remaining);
            if h <= 0.0 {
                break;
            }
            let before = self.sample();
            self.integrate_step(h)?;
            simulated += h;
            self.time_s += h;
            let after = self.sample();
            let omega_mid = 0.5 * ((1.0 + before.deviation_pu) + (1.0 + after.deviation_pu));
            let power_mid = 0.5
                * ((before.mechanical_mw - before.electrical_mw)
                    + (after.mechanical_mw - after.electrical_mw));
            net_energy_injected_mj += power_mid * omega_mid * h;
            if (step + 1) % sample_every == 0 || step + 1 == steps {
                samples.push(after);
            }
        }
        let min_hz = samples
            .iter()
            .map(|sample| sample.frequency_hz)
            .fold(f64::INFINITY, f64::min);
        let max_hz = samples
            .iter()
            .map(|sample| sample.frequency_hz)
            .fold(f64::NEG_INFINITY, f64::max);
        Ok(FrequencyTrace {
            samples,
            duration_s: simulated,
            dt_s,
            initial_deviation_pu: initial_deviation,
            final_deviation_pu: self.deviation_pu,
            min_hz,
            max_hz,
            net_energy_injected_mj,
        })
    }

    fn sample(&self) -> FrequencySample {
        let inertia_h = self.system_inertia_h();
        FrequencySample {
            time_s: self.time_s,
            frequency_hz: self.frequency_hz(),
            deviation_pu: self.deviation_pu,
            mechanical_mw: self.total_mechanical_mw(),
            electrical_mw: self.electrical_load_mw,
            inertia_h,
            kinetic_mj: inertia_h * self.base_mva * (1.0 + self.deviation_pu).powi(2),
        }
    }

    fn integrate_step(&mut self, h: f64) -> Result<(), DynamicsError> {
        let state = {
            let mut values = Vec::with_capacity(self.units.len() + 1);
            values.push(self.deviation_pu);
            for unit in &self.units {
                values.push(unit.mechanical_mw);
            }
            values
        };
        let k1 = self.derivatives(&state)?;
        let s2 = add_scaled(&state, &k1, h * 0.5);
        let k2 = self.derivatives(&s2)?;
        let s3 = add_scaled(&state, &k2, h * 0.5);
        let k3 = self.derivatives(&s3)?;
        let s4 = add_scaled(&state, &k3, h);
        let k4 = self.derivatives(&s4)?;
        let mut next = state.clone();
        for index in 0..next.len() {
            next[index] += h / 6.0 * (k1[index] + 2.0 * k2[index] + 2.0 * k3[index] + k4[index]);
            if !next[index].is_finite() {
                return Err(DynamicsError::NonFinite {
                    context: "frequency integration",
                });
            }
        }
        self.deviation_pu = next[0];
        if self.frequency_hz() <= 1.0 {
            return Err(DynamicsError::NonFinite {
                context: "frequency below 1 Hz",
            });
        }
        for (index, unit) in self.units.iter_mut().enumerate() {
            unit.mechanical_mw = next[index + 1].clamp(unit.p_min_mw, unit.p_max_mw);
        }
        Ok(())
    }

    fn derivatives(&self, state: &[f64]) -> Result<Vec<f64>, DynamicsError> {
        if state.len() != self.units.len() + 1 {
            return Err(DynamicsError::NonFinite {
                context: "frequency state length",
            });
        }
        let deviation = state[0];
        let inertia_h = self.system_inertia_h();
        if inertia_h <= 0.0 {
            return Err(DynamicsError::ZeroInertia);
        }
        let mechanical: f64 = self
            .units
            .iter()
            .enumerate()
            .filter(|(_, unit)| unit.online)
            .map(|(index, _)| state[index + 1])
            .sum();
        let damping_mw = self.damping_pu * deviation * self.base_mva;
        let acceleration =
            (mechanical - self.electrical_load_mw - damping_mw) / (2.0 * inertia_h * self.base_mva);
        let mut derivatives = Vec::with_capacity(state.len());
        derivatives.push(acceleration);
        for (index, unit) in self.units.iter().enumerate() {
            if unit.online {
                let target = unit.target_mw(deviation, self.nominal_hz, self.governor_enabled);
                derivatives.push((target - state[index + 1]) / unit.tau_s);
            } else {
                derivatives.push(0.0);
            }
        }
        if derivatives.iter().any(|value| !value.is_finite()) {
            return Err(DynamicsError::NonFinite {
                context: "frequency derivative",
            });
        }
        Ok(derivatives)
    }
}

fn add_scaled(state: &[f64], derivative: &[f64], scale: f64) -> Vec<f64> {
    state
        .iter()
        .zip(derivative)
        .map(|(value, slope)| value + slope * scale)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use grid_model::bus::Bus;
    use grid_model::demo;
    use grid_model::generator::{CostCurve, Generator};
    use grid_model::ids::GeneratorId;
    use grid_model::load::Load;
    use grid_model::BusId;
    use grid_model::BusKind;
    use grid_solver::{compute_flows, solve_load_flow, LoadFlowOptions, SystemBase};

    fn balanced_simulator() -> (FrequencySimulator, SystemBase) {
        let network = demo::three_bus().expect("demo");
        let base = SystemBase::from_network(&network);
        let solution =
            solve_load_flow(&network, &base, &LoadFlowOptions::default()).expect("solve");
        let flows = compute_flows(&network, &base, &solution).expect("flows");
        let simulator = FrequencySimulator::from_load_flow(&network, base, &solution, &flows, 2.0)
            .expect("sim");
        (simulator, base)
    }

    fn one_machine(h: f64) -> (FrequencySimulator, SystemBase) {
        let mut network = Network::new("One machine").expect("network");
        network
            .add_bus(Bus::new(BusId::from_raw(0), "Slack", 110.0, BusKind::Slack).expect("bus"))
            .expect("bus");
        network
            .add_generator(
                Generator::new(
                    GeneratorId::from_raw(0),
                    "G0",
                    BusId::from_raw(0),
                    50.0,
                    100.0,
                )
                .expect("gen")
                .with_rating(100.0)
                .expect("rating")
                .with_dynamics(h, 5.0, 2.0)
                .expect("dynamics")
                .with_cost(CostCurve::zero())
                .expect("cost"),
            )
            .expect("gen");
        network
            .add_load(
                Load::new(
                    grid_model::ids::LoadId::from_raw(0),
                    "L",
                    BusId::from_raw(0),
                    50.0,
                    0.0,
                )
                .expect("load"),
            )
            .expect("load");
        let base = SystemBase::from_network(&network);
        let simulator = FrequencySimulator::new(&network, base, &[50.0], 50.0, 0.0).expect("sim");
        (simulator, base)
    }

    #[test]
    fn balanced_initial_state_is_stationary() {
        let (mut simulator, _) = balanced_simulator();
        let trace = simulator.advance(5.0, 0.01, 10).expect("advance");
        assert!((trace.final_hz() - 50.0).abs() < 1e-9);
        assert!(trace.max_rocof_hz_per_s() < 1e-9);
        assert!((trace.kinetic_change_mj()).abs() < 1e-7);
    }

    #[test]
    fn load_step_drops_frequency_and_governor_responds() {
        let (mut simulator, _) = balanced_simulator();
        simulator.apply_load_step(25.0).expect("step");
        let trace = simulator.advance(30.0, 0.02, 10).expect("advance");
        assert!(trace.min_hz < 49.99);
        assert!(trace.min_hz > 49.0);
        assert!(trace.final_hz() > trace.min_hz);
        assert!(trace.final_hz() < 50.0);
        let mechanical_after = simulator.total_mechanical_mw();
        assert!(mechanical_after > simulator.electrical_load_mw() - 30.0);
    }

    #[test]
    fn generator_trip_causes_a_deficit() {
        let (mut simulator, _) = balanced_simulator();
        simulator
            .trip_generator(GeneratorId::from_raw(1))
            .expect("trip");
        assert!(simulator.system_inertia_h() > 0.0);
        let trace = simulator.advance(20.0, 0.02, 10).expect("advance");
        assert!(trace.min_hz < 49.9);
    }

    #[test]
    fn more_inertia_reduces_frequency_drop() {
        let (mut low, _) = one_machine(2.0);
        let (mut high, _) = one_machine(8.0);
        low.apply_load_step(20.0).expect("step");
        high.apply_load_step(20.0).expect("step");
        low.set_governors_enabled(false);
        high.set_governors_enabled(false);
        let low_trace = low.advance(1.0, 0.001, 10).expect("advance");
        let high_trace = high.advance(1.0, 0.001, 10).expect("advance");
        assert!(low_trace.final_hz() < high_trace.final_hz());
        assert!(high_trace.final_hz() < 50.0);
    }

    #[test]
    fn energy_conservation_with_no_damping_or_governor() {
        let (mut simulator, _) = one_machine(4.0);
        simulator.set_damping_pu(0.0).expect("damping");
        simulator.set_governors_enabled(false);
        simulator.apply_load_step(10.0).expect("step");
        let trace = simulator.advance(3.0, 0.001, 1).expect("advance");
        let kinetic_change = trace.kinetic_change_mj();
        let work = trace.mechanical_minus_electrical_work_mj();
        assert!(
            (kinetic_change - work).abs() < 1e-6,
            "kinetic {kinetic_change} work {work}"
        );
        assert!(kinetic_change < 0.0);
    }

    #[test]
    fn invalid_arguments_are_rejected() {
        let (mut simulator, _) = balanced_simulator();
        assert!(simulator.advance(-1.0, 0.01, 1).is_err());
        assert!(simulator.advance(1.0, 0.0, 1).is_err());
        assert!(simulator.advance(1.0, 0.01, 0).is_err());
        assert!(simulator.apply_load_step(-1.0e9).is_err());
        assert!(simulator
            .trip_generator(GeneratorId::from_raw(999))
            .is_err());
    }

    #[test]
    fn zero_load_and_zero_generation_rejected_by_validation() {
        let mut network = Network::new("Empty source").expect("network");
        network
            .add_bus(Bus::new(BusId::from_raw(0), "B", 110.0, BusKind::Slack).expect("bus"))
            .expect("bus");
        let base = SystemBase::from_network(&network);
        assert!(matches!(
            FrequencySimulator::new(&network, base, &[], 0.0, 1.0),
            Err(DynamicsError::NoGenerators)
        ));
    }
}
