//! Protection relays and breaker logic.
//!
//! Relays are definite-time: a measured quantity must remain beyond its
//! threshold for the configured delay before the relay operates once. Missing
//! measurements never operate a relay. Breakers are the only component that
//! mutates network status, keeping protection decisions auditable.

use grid_model::ids::{BusId, GeneratorId, LineId, TransformerId};
use grid_model::line::ElementStatus;
use grid_model::Network;

use grid_solver::{BranchFlow, BranchRef, FlowResult, LoadFlow};

use crate::error::DynamicsError;

/// Hard cap on relays in one engine.
pub const MAX_RELAYS: usize = 1_024;

/// One terminal measurement used for protection decisions.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BranchMeasurement {
    /// Branch reference.
    pub branch: BranchRef,
    /// Current magnitude in kiloamperes.
    pub current_ka: f64,
    /// Thermal loading percentage.
    pub loading_percent: f64,
}

/// Snapshot of electrical measurements.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Measurements {
    /// Bus voltage magnitudes in per unit.
    pub bus_voltages: Vec<(BusId, f64)>,
    /// Branch current and loading measurements.
    pub branches: Vec<BranchMeasurement>,
    /// System frequency in hertz.
    pub frequency_hz: f64,
}

impl Measurements {
    /// Build a snapshot from a converged load flow and its flows.
    pub fn from_results(solution: &LoadFlow, flows: &FlowResult, frequency_hz: f64) -> Self {
        Self {
            bus_voltages: solution.buses.iter().map(|b| (b.bus, b.vm_pu)).collect(),
            branches: flows
                .branches
                .iter()
                .map(|flow| BranchMeasurement {
                    branch: flow.branch,
                    current_ka: flow.current_from_ka.max(flow.current_to_ka),
                    loading_percent: flow.loading_percent,
                })
                .collect(),
            frequency_hz,
        }
    }

    /// Bus voltage lookup.
    pub fn voltage(&self, bus: BusId) -> Option<f64> {
        self.bus_voltages
            .iter()
            .find(|(id, _)| *id == bus)
            .map(|(_, value)| *value)
    }

    /// Branch measurement lookup.
    pub fn branch(&self, branch: BranchRef) -> Option<BranchMeasurement> {
        self.branches.iter().copied().find(|b| b.branch == branch)
    }
}

/// Protection function.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RelayKind {
    /// Trip when voltage falls below the threshold.
    UnderVoltage,
    /// Trip when voltage rises above the threshold.
    OverVoltage,
    /// Trip when current exceeds the threshold in kA.
    OverCurrent,
    /// Trip when frequency falls below the threshold in Hz.
    UnderFrequency,
    /// Trip when frequency rises above the threshold in Hz.
    OverFrequency,
    /// Trip when branch loading exceeds the threshold in percent.
    Overload,
}

impl RelayKind {
    /// Stable lowercase tag.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::UnderVoltage => "under_voltage",
            Self::OverVoltage => "over_voltage",
            Self::OverCurrent => "over_current",
            Self::UnderFrequency => "under_frequency",
            Self::OverFrequency => "over_frequency",
            Self::Overload => "overload",
        }
    }

    /// Unit label.
    pub const fn unit(self) -> &'static str {
        match self {
            Self::UnderVoltage | Self::OverVoltage => "pu",
            Self::OverCurrent => "kA",
            Self::UnderFrequency | Self::OverFrequency => "Hz",
            Self::Overload => "%",
        }
    }

    /// True when the measured value violates the threshold.
    pub fn operates(self, threshold: f64, measured: f64) -> bool {
        match self {
            Self::UnderVoltage | Self::UnderFrequency => measured < threshold,
            Self::OverVoltage | Self::OverFrequency | Self::OverCurrent | Self::Overload => {
                measured > threshold
            }
        }
    }

    fn threshold_range(self) -> (f64, f64) {
        match self {
            Self::UnderVoltage => (0.1, 1.5),
            Self::OverVoltage => (0.5, 2.0),
            Self::OverCurrent => (0.001, 1_000.0),
            Self::UnderFrequency | Self::OverFrequency => (10.0, 100.0),
            Self::Overload => (1.0, 1_000.0),
        }
    }
}

/// Device a relay trips or observes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RelayTarget {
    /// A bus.
    Bus(BusId),
    /// A line.
    Line(LineId),
    /// A transformer.
    Transformer(TransformerId),
    /// A generator.
    Generator(GeneratorId),
    /// System-wide frequency.
    System,
}

impl RelayTarget {
    /// Stable kind name.
    pub const fn kind(self) -> &'static str {
        match self {
            Self::Bus(_) => "bus",
            Self::Line(_) => "line",
            Self::Transformer(_) => "transformer",
            Self::Generator(_) => "generator",
            Self::System => "system",
        }
    }

    /// Raw identifier, zero for system targets.
    pub const fn raw(self) -> u32 {
        match self {
            Self::Bus(id) => id.raw(),
            Self::Line(id) => id.raw(),
            Self::Transformer(id) => id.raw(),
            Self::Generator(id) => id.raw(),
            Self::System => 0,
        }
    }
}

/// A definite-time relay.
#[derive(Clone, Debug, PartialEq)]
pub struct Relay {
    /// Identifier.
    pub id: u32,
    /// Human-readable name.
    pub name: String,
    /// Protection function.
    pub kind: RelayKind,
    /// Device observed/tripped.
    pub target: RelayTarget,
    /// Threshold in the relay's unit.
    pub threshold: f64,
    /// Definite-time delay in seconds.
    pub delay_s: f64,
    /// Whether the relay is armed.
    pub enabled: bool,
}

impl Relay {
    /// Construct and validate a relay.
    pub fn new(
        id: u32,
        name: impl Into<String>,
        kind: RelayKind,
        target: RelayTarget,
        threshold: f64,
        delay_s: f64,
    ) -> Result<Self, DynamicsError> {
        let relay = Self {
            id,
            name: name.into(),
            kind,
            target,
            threshold,
            delay_s,
            enabled: true,
        };
        relay.validate()?;
        Ok(relay)
    }

    /// Validate threshold, delay and name.
    pub fn validate(&self) -> Result<(), DynamicsError> {
        let name = &self.name;
        if name.is_empty() || name.len() > 64 || name.chars().any(|c| c.is_control()) {
            return Err(DynamicsError::InvalidRelay {
                id: self.id,
                reason: "name",
            });
        }
        let (min, max) = self.kind.threshold_range();
        if !self.threshold.is_finite() || self.threshold < min || self.threshold > max {
            return Err(DynamicsError::InvalidRelay {
                id: self.id,
                reason: "threshold",
            });
        }
        if !self.delay_s.is_finite() || !(0.0..=300.0).contains(&self.delay_s) {
            return Err(DynamicsError::InvalidRelay {
                id: self.id,
                reason: "delay",
            });
        }
        Ok(())
    }

    /// Read the relay's measured value, if available.
    pub fn measure(&self, measurements: &Measurements) -> Option<f64> {
        match self.kind {
            RelayKind::UnderVoltage | RelayKind::OverVoltage => match self.target {
                RelayTarget::Bus(bus) => measurements.voltage(bus),
                _ => None,
            },
            RelayKind::OverCurrent => match self.target {
                RelayTarget::Line(line) => measurements
                    .branch(BranchRef::Line(line))
                    .map(|branch| branch.current_ka),
                RelayTarget::Transformer(transformer) => measurements
                    .branch(BranchRef::Transformer(transformer))
                    .map(|branch| branch.current_ka),
                _ => None,
            },
            RelayKind::Overload => match self.target {
                RelayTarget::Line(line) => measurements
                    .branch(BranchRef::Line(line))
                    .map(|branch| branch.loading_percent),
                RelayTarget::Transformer(transformer) => measurements
                    .branch(BranchRef::Transformer(transformer))
                    .map(|branch| branch.loading_percent),
                _ => None,
            },
            RelayKind::UnderFrequency | RelayKind::OverFrequency => Some(measurements.frequency_hz),
        }
    }

    /// True when the measurement violates this relay.
    pub fn picks_up(&self, measurements: &Measurements) -> bool {
        self.enabled
            && self
                .measure(measurements)
                .is_some_and(|value| self.kind.operates(self.threshold, value))
    }
}

/// A protection operation.
#[derive(Clone, Debug, PartialEq)]
pub struct TripCommand {
    /// Relay identifier.
    pub relay_id: u32,
    /// Relay name.
    pub relay_name: String,
    /// Protection function.
    pub kind: RelayKind,
    /// Target device.
    pub target: RelayTarget,
    /// Measured value at operation.
    pub measured: f64,
    /// Configured threshold.
    pub threshold: f64,
    /// Time at which the relay operated.
    pub time_s: f64,
}

impl TripCommand {
    /// Human-readable event message.
    pub fn message(&self) -> String {
        format!(
            "{} {} operated: {:.3} {} beyond {:.3} for {:.2}s",
            self.relay_name,
            self.kind.as_str(),
            self.measured,
            self.kind.unit(),
            self.threshold,
            self.time_s
        )
    }
}

/// Relay engine with per-relay definite-time timers.
#[derive(Clone, Debug)]
pub struct ProtectionEngine {
    relays: Vec<Relay>,
    timers: Vec<f64>,
    operated: Vec<bool>,
    time_s: f64,
}

impl ProtectionEngine {
    /// Empty engine.
    pub fn new() -> Self {
        Self {
            relays: Vec::new(),
            timers: Vec::new(),
            operated: Vec::new(),
            time_s: 0.0,
        }
    }

    /// Add a relay. Identifiers must be unique.
    pub fn add(&mut self, relay: Relay) -> Result<(), DynamicsError> {
        if self.relays.len() >= MAX_RELAYS {
            return Err(DynamicsError::TooManySteps {
                requested: self.relays.len() + 1,
                max: MAX_RELAYS,
            });
        }
        relay.validate()?;
        if self.relays.iter().any(|existing| existing.id == relay.id) {
            return Err(DynamicsError::InvalidRelay {
                id: relay.id,
                reason: "duplicate id",
            });
        }
        self.relays.push(relay);
        self.timers.push(0.0);
        self.operated.push(false);
        Ok(())
    }

    /// Relays in insertion order.
    pub fn relays(&self) -> &[Relay] {
        &self.relays
    }

    /// Engine time in seconds.
    pub fn time_s(&self) -> f64 {
        self.time_s
    }

    /// Number of relays.
    pub fn len(&self) -> usize {
        self.relays.len()
    }

    /// True when no relays are configured.
    pub fn is_empty(&self) -> bool {
        self.relays.is_empty()
    }

    /// Arm or disarm a relay by identifier.
    pub fn set_enabled(&mut self, id: u32, enabled: bool) -> Result<(), DynamicsError> {
        let relay = self
            .relays
            .iter_mut()
            .find(|relay| relay.id == id)
            .ok_or(DynamicsError::UnknownRelay { id })?;
        relay.enabled = enabled;
        Ok(())
    }

    /// Reset timers and operated flags, leaving relays configured.
    pub fn reset(&mut self) {
        self.timers.fill(0.0);
        self.operated.fill(false);
        self.time_s = 0.0;
    }

    /// Advance protection time and evaluate all armed relays.
    ///
    /// A relay operates at most once until [`ProtectionEngine::reset`].
    pub fn evaluate(
        &mut self,
        measurements: &Measurements,
        dt_s: f64,
    ) -> Result<Vec<TripCommand>, DynamicsError> {
        if !dt_s.is_finite() || !(0.0..=300.0).contains(&dt_s) {
            return Err(DynamicsError::InvalidValue {
                field: "protection_dt_s",
                value: dt_s,
            });
        }
        self.time_s += dt_s;
        let mut commands = Vec::new();
        for index in 0..self.relays.len() {
            if self.operated[index] || !self.relays[index].enabled {
                continue;
            }
            let measured = self.relays[index].measure(measurements);
            let picked_up = measured.is_some_and(|value| {
                self.relays[index]
                    .kind
                    .operates(self.relays[index].threshold, value)
            });
            if !picked_up {
                self.timers[index] = 0.0;
                continue;
            }
            self.timers[index] += dt_s;
            if self.timers[index] + 1e-12 >= self.relays[index].delay_s {
                self.operated[index] = true;
                commands.push(TripCommand {
                    relay_id: self.relays[index].id,
                    relay_name: self.relays[index].name.clone(),
                    kind: self.relays[index].kind,
                    target: self.relays[index].target,
                    measured: measured.unwrap_or(f64::NAN),
                    threshold: self.relays[index].threshold,
                    time_s: self.time_s,
                });
            }
        }
        Ok(commands)
    }

    /// Build a standard protection set for the first buses and lines of a
    /// network, plus system frequency relays.
    ///
    /// This is a starting point for operations studies, not a coordination
    /// study. Limits keep the relay count bounded on large networks.
    pub fn standard(network: &Network) -> Result<Self, DynamicsError> {
        let mut engine = Self::new();
        let mut id = 1u32;
        for bus in network.buses().iter().take(128) {
            engine.add(Relay::new(
                id,
                format!("UV {}", bus.name),
                RelayKind::UnderVoltage,
                RelayTarget::Bus(bus.id),
                bus.voltage_min_pu,
                0.5,
            )?)?;
            id += 1;
            engine.add(Relay::new(
                id,
                format!("OV {}", bus.name),
                RelayKind::OverVoltage,
                RelayTarget::Bus(bus.id),
                bus.voltage_max_pu,
                0.5,
            )?)?;
            id += 1;
        }
        for line in network.lines().iter().take(64) {
            engine.add(Relay::new(
                id,
                format!("OL {}", line.name),
                RelayKind::Overload,
                RelayTarget::Line(line.id),
                100.0,
                3.0,
            )?)?;
            id += 1;
            let from_kv = network
                .bus(line.from)
                .map(|bus| bus.nominal_kv)
                .unwrap_or(110.0);
            let rated_current = line.rating_mva / (grid_model::units::SQRT3 * from_kv);
            engine.add(Relay::new(
                id,
                format!("OC {}", line.name),
                RelayKind::OverCurrent,
                RelayTarget::Line(line.id),
                (rated_current * 1.2).max(0.001),
                2.0,
            )?)?;
            id += 1;
        }
        let nominal = network.frequency_hz();
        engine.add(Relay::new(
            id,
            "System under-frequency",
            RelayKind::UnderFrequency,
            RelayTarget::System,
            nominal - 1.0,
            0.5,
        )?)?;
        id += 1;
        engine.add(Relay::new(
            id,
            "System over-frequency",
            RelayKind::OverFrequency,
            RelayTarget::System,
            nominal + 1.0,
            0.5,
        )?)?;
        Ok(engine)
    }
}

impl Default for ProtectionEngine {
    fn default() -> Self {
        Self::new()
    }
}

/// Breaker position.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BreakerState {
    /// Conducting.
    Closed,
    /// Disconnected.
    Open,
}

impl BreakerState {
    /// Stable lowercase tag.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Closed => "closed",
            Self::Open => "open",
        }
    }
}

/// Breaker panel tracking one breaker per branch or generator.
#[derive(Clone, Debug)]
pub struct BreakerPanel {
    breakers: Vec<(RelayTarget, BreakerState)>,
}

impl BreakerPanel {
    /// Build a panel from the current network status.
    pub fn from_network(network: &Network) -> Self {
        let mut breakers = Vec::new();
        for line in network.lines() {
            breakers.push((
                RelayTarget::Line(line.id),
                if line.is_closed() {
                    BreakerState::Closed
                } else {
                    BreakerState::Open
                },
            ));
        }
        for transformer in network.transformers() {
            breakers.push((
                RelayTarget::Transformer(transformer.id),
                if transformer.is_closed() {
                    BreakerState::Closed
                } else {
                    BreakerState::Open
                },
            ));
        }
        for generator in network.generators() {
            breakers.push((
                RelayTarget::Generator(generator.id),
                if generator.in_service {
                    BreakerState::Closed
                } else {
                    BreakerState::Open
                },
            ));
        }
        Self { breakers }
    }

    /// Number of breakers.
    pub fn len(&self) -> usize {
        self.breakers.len()
    }

    /// True when the panel has no breakers.
    pub fn is_empty(&self) -> bool {
        self.breakers.is_empty()
    }

    /// Position of a target, if it has a breaker.
    pub fn state(&self, target: RelayTarget) -> Option<BreakerState> {
        self.breakers
            .iter()
            .find(|(candidate, _)| *candidate == target)
            .map(|(_, state)| *state)
    }

    /// Open a breaker and update the network.
    pub fn trip(
        &mut self,
        network: &mut Network,
        target: RelayTarget,
        _reason: &str,
        _time_s: f64,
    ) -> Result<(), DynamicsError> {
        self.check_open(network, target)?;
        let entry = self
            .breakers
            .iter_mut()
            .find(|(candidate, _)| *candidate == target)
            .ok_or(DynamicsError::UnknownBreaker {
                kind: target.kind(),
                id: target.raw(),
            })?;
        if entry.1 == BreakerState::Open {
            return Err(DynamicsError::BreakerAlreadyOpen {
                kind: target.kind(),
                id: target.raw(),
            });
        }
        entry.1 = BreakerState::Open;
        Ok(())
    }

    /// Close a breaker and update the network.
    pub fn close(
        &mut self,
        network: &mut Network,
        target: RelayTarget,
    ) -> Result<(), DynamicsError> {
        self.check_close(network, target)?;
        let entry = self
            .breakers
            .iter_mut()
            .find(|(candidate, _)| *candidate == target)
            .ok_or(DynamicsError::UnknownBreaker {
                kind: target.kind(),
                id: target.raw(),
            })?;
        if entry.1 == BreakerState::Closed {
            return Err(DynamicsError::BreakerAlreadyClosed {
                kind: target.kind(),
                id: target.raw(),
            });
        }
        entry.1 = BreakerState::Closed;
        Ok(())
    }

    /// Re-read positions from network status.
    pub fn sync_from_network(&mut self, network: &Network) {
        for (target, state) in &mut self.breakers {
            let closed = match *target {
                RelayTarget::Line(id) => network.line(id).is_some_and(|line| line.is_closed()),
                RelayTarget::Transformer(id) => network
                    .transformer(id)
                    .is_some_and(|transformer| transformer.is_closed()),
                RelayTarget::Generator(id) => network
                    .generator(id)
                    .is_some_and(|generator| generator.in_service),
                RelayTarget::Bus(_) | RelayTarget::System => true,
            };
            *state = if closed {
                BreakerState::Closed
            } else {
                BreakerState::Open
            };
        }
    }

    fn check_open(
        &mut self,
        network: &mut Network,
        target: RelayTarget,
    ) -> Result<(), DynamicsError> {
        match target {
            RelayTarget::Line(id) => {
                network
                    .set_line_status(id, ElementStatus::Open)
                    .map_err(|_| DynamicsError::UnknownBreaker {
                        kind: "line",
                        id: id.raw(),
                    })
            }
            RelayTarget::Transformer(id) => network
                .set_transformer_status(id, ElementStatus::Open)
                .map_err(|_| DynamicsError::UnknownBreaker {
                    kind: "transformer",
                    id: id.raw(),
                }),
            RelayTarget::Generator(id) => network.set_generator_service(id, false).map_err(|_| {
                DynamicsError::UnknownBreaker {
                    kind: "generator",
                    id: id.raw(),
                }
            }),
            RelayTarget::Bus(_) | RelayTarget::System => Err(DynamicsError::UnknownBreaker {
                kind: target.kind(),
                id: target.raw(),
            }),
        }
    }

    fn check_close(
        &mut self,
        network: &mut Network,
        target: RelayTarget,
    ) -> Result<(), DynamicsError> {
        match target {
            RelayTarget::Line(id) => network
                .set_line_status(id, ElementStatus::InService)
                .map_err(|_| DynamicsError::UnknownBreaker {
                    kind: "line",
                    id: id.raw(),
                }),
            RelayTarget::Transformer(id) => network
                .set_transformer_status(id, ElementStatus::InService)
                .map_err(|_| DynamicsError::UnknownBreaker {
                    kind: "transformer",
                    id: id.raw(),
                }),
            RelayTarget::Generator(id) => {
                network
                    .set_generator_service(id, true)
                    .map_err(|_| DynamicsError::UnknownBreaker {
                        kind: "generator",
                        id: id.raw(),
                    })
            }
            RelayTarget::Bus(_) | RelayTarget::System => Err(DynamicsError::UnknownBreaker {
                kind: target.kind(),
                id: target.raw(),
            }),
        }
    }
}

/// Standard relay list also available as a free function.
pub fn standard_relays(network: &Network) -> Result<ProtectionEngine, DynamicsError> {
    ProtectionEngine::standard(network)
}

/// A branch flow's current/loading as a protection measurement.
pub fn branch_measurement(flow: &BranchFlow) -> BranchMeasurement {
    BranchMeasurement {
        branch: flow.branch,
        current_ka: flow.current_from_ka.max(flow.current_to_ka),
        loading_percent: flow.loading_percent,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use grid_model::demo;

    fn measurements(voltage: f64, frequency: f64) -> Measurements {
        Measurements {
            bus_voltages: vec![(BusId::from_raw(0), voltage)],
            branches: vec![BranchMeasurement {
                branch: BranchRef::Line(LineId::from_raw(0)),
                current_ka: 0.5,
                loading_percent: 80.0,
            }],
            frequency_hz: frequency,
        }
    }

    #[test]
    fn under_voltage_respects_definite_time() {
        let mut engine = ProtectionEngine::new();
        engine
            .add(
                Relay::new(
                    1,
                    "UV",
                    RelayKind::UnderVoltage,
                    RelayTarget::Bus(BusId::from_raw(0)),
                    0.9,
                    0.1,
                )
                .expect("relay"),
            )
            .expect("add");
        let low = measurements(0.88, 50.0);
        assert!(engine.evaluate(&low, 0.05).expect("eval").is_empty());
        let trips = engine.evaluate(&low, 0.06).expect("eval");
        assert_eq!(trips.len(), 1);
        assert_eq!(trips[0].relay_id, 1);
        assert!(engine.evaluate(&low, 1.0).expect("eval").is_empty());
    }

    #[test]
    fn timer_resets_when_measurement_recovers() {
        let mut engine = ProtectionEngine::new();
        engine
            .add(
                Relay::new(
                    1,
                    "UV",
                    RelayKind::UnderVoltage,
                    RelayTarget::Bus(BusId::from_raw(0)),
                    0.9,
                    0.1,
                )
                .expect("relay"),
            )
            .expect("add");
        assert!(engine
            .evaluate(&measurements(0.88, 50.0), 0.06)
            .expect("eval")
            .is_empty());
        assert!(engine
            .evaluate(&measurements(0.95, 50.0), 0.06)
            .expect("eval")
            .is_empty());
        assert!(engine
            .evaluate(&measurements(0.88, 50.0), 0.06)
            .expect("eval")
            .is_empty());
        assert_eq!(
            engine
                .evaluate(&measurements(0.88, 50.0), 0.05)
                .expect("eval")
                .len(),
            1
        );
    }

    #[test]
    fn overcurrent_and_overload_use_branch_data() {
        let mut engine = ProtectionEngine::new();
        engine
            .add(
                Relay::new(
                    1,
                    "OC",
                    RelayKind::OverCurrent,
                    RelayTarget::Line(LineId::from_raw(0)),
                    0.4,
                    0.0,
                )
                .expect("relay"),
            )
            .expect("add");
        engine
            .add(
                Relay::new(
                    2,
                    "OL",
                    RelayKind::Overload,
                    RelayTarget::Line(LineId::from_raw(0)),
                    75.0,
                    0.0,
                )
                .expect("relay"),
            )
            .expect("add");
        let trips = engine
            .evaluate(&measurements(1.0, 50.0), 0.01)
            .expect("eval");
        assert_eq!(trips.len(), 2);
        assert_eq!(trips[0].kind, RelayKind::OverCurrent);
        assert_eq!(trips[1].kind, RelayKind::Overload);
    }

    #[test]
    fn frequency_relay_ignores_target() {
        let mut engine = ProtectionEngine::new();
        engine
            .add(
                Relay::new(
                    1,
                    "UF",
                    RelayKind::UnderFrequency,
                    RelayTarget::System,
                    49.0,
                    0.2,
                )
                .expect("relay"),
            )
            .expect("add");
        assert!(engine
            .evaluate(&measurements(1.0, 49.2), 0.1)
            .expect("eval")
            .is_empty());
        let trips = engine
            .evaluate(&measurements(1.0, 48.9), 0.2)
            .expect("eval");
        assert_eq!(trips.len(), 1);
        assert!(trips[0].message().contains("under_frequency"));
    }

    #[test]
    fn missing_measurements_never_trip() {
        let mut engine = ProtectionEngine::new();
        engine
            .add(
                Relay::new(
                    1,
                    "UV",
                    RelayKind::UnderVoltage,
                    RelayTarget::Bus(BusId::from_raw(99)),
                    0.9,
                    0.0,
                )
                .expect("relay"),
            )
            .expect("add");
        assert!(engine
            .evaluate(&measurements(0.5, 50.0), 1.0)
            .expect("eval")
            .is_empty());
    }

    #[test]
    fn invalid_relays_are_rejected() {
        assert!(Relay::new(
            1,
            "bad",
            RelayKind::UnderVoltage,
            RelayTarget::Bus(BusId::from_raw(0)),
            2.0,
            0.0
        )
        .is_err());
        assert!(Relay::new(
            1,
            "bad",
            RelayKind::OverVoltage,
            RelayTarget::Bus(BusId::from_raw(0)),
            1.1,
            -1.0
        )
        .is_err());
        assert!(Relay::new(
            1,
            "",
            RelayKind::OverVoltage,
            RelayTarget::Bus(BusId::from_raw(0)),
            1.1,
            0.0
        )
        .is_err());
    }

    #[test]
    fn standard_engine_covers_demo() {
        let network = demo::three_bus().expect("demo");
        let engine = ProtectionEngine::standard(&network).expect("standard");
        assert!(engine.len() > 10);
        assert!(engine
            .relays()
            .iter()
            .any(|r| r.kind == RelayKind::UnderVoltage));
        assert!(engine
            .relays()
            .iter()
            .any(|r| r.kind == RelayKind::UnderFrequency));
    }

    #[test]
    fn breaker_trip_and_close_mutate_network() {
        let mut network = demo::three_bus().expect("demo");
        let mut panel = BreakerPanel::from_network(&network);
        let target = RelayTarget::Line(LineId::from_raw(0));
        assert_eq!(panel.state(target), Some(BreakerState::Closed));
        panel.trip(&mut network, target, "test", 1.0).expect("trip");
        assert!(!network.line(LineId::from_raw(0)).expect("line").is_closed());
        assert!(matches!(
            panel.trip(&mut network, target, "again", 2.0),
            Err(DynamicsError::BreakerAlreadyOpen { .. })
        ));
        panel.close(&mut network, target).expect("close");
        assert!(network.line(LineId::from_raw(0)).expect("line").is_closed());
        assert!(matches!(
            panel.close(&mut network, target),
            Err(DynamicsError::BreakerAlreadyClosed { .. })
        ));
        assert!(panel.state(RelayTarget::System).is_none());
    }

    #[test]
    fn breaker_supports_generators_and_rejects_system() {
        let mut network = demo::three_bus().expect("demo");
        let mut panel = BreakerPanel::from_network(&network);
        let generator = RelayTarget::Generator(GeneratorId::from_raw(0));
        panel
            .trip(&mut network, generator, "test", 1.0)
            .expect("trip");
        assert!(
            !network
                .generator(GeneratorId::from_raw(0))
                .expect("gen")
                .in_service
        );
        assert!(panel
            .trip(&mut network, RelayTarget::System, "n/a", 1.0)
            .is_err());
        panel.sync_from_network(&network);
        assert_eq!(panel.state(generator), Some(BreakerState::Open));
    }

    #[test]
    fn measurements_can_be_built_from_results() {
        use grid_solver::{compute_flows, solve_load_flow, LoadFlowOptions, SystemBase};
        let network = demo::three_bus().expect("demo");
        let base = SystemBase::from_network(&network);
        let solution =
            solve_load_flow(&network, &base, &LoadFlowOptions::default()).expect("solve");
        let flows = compute_flows(&network, &base, &solution).expect("flows");
        let measurements = Measurements::from_results(&solution, &flows, 50.0);
        assert_eq!(measurements.frequency_hz, 50.0);
        assert_eq!(measurements.bus_voltages.len(), 3);
        assert!(measurements
            .branch(BranchRef::Line(LineId::from_raw(0)))
            .is_some());
        assert!(measurements.voltage(BusId::from_raw(0)).is_some());
        assert!(measurements.voltage(BusId::from_raw(99)).is_none());
        let first = &flows.branches[0];
        let converted = branch_measurement(first);
        assert_eq!(converted.branch, first.branch);
    }
}
