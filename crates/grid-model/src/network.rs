//! Network container, builder and invariants.
//!
//! Element collections are vectors in insertion order. Lookup is linear, which
//! is entirely adequate for the bounded model sizes and keeps behaviour
//! deterministic. Identifiers are never reused after insertion and duplicate
//! identifiers are rejected.

use crate::bus::{Bus, BusKind};
use crate::error::ModelError;
use crate::generator::Generator;
use crate::ids::{BusId, GeneratorId, LineId, LoadId, TransformerId};
use crate::line::{ElementStatus, Line};
use crate::load::Load;
use crate::topology::Topology;
use crate::transformer::Transformer;
use crate::validation;
use crate::{
    MAX_BUSES, MAX_GENERATORS, MAX_LINES, MAX_LOADS, MAX_NETWORK_NAME_LEN, MAX_TRANSFORMERS,
};

/// Maximum number of individual validation errors returned in one call.
pub const MAX_REPORTED_ERRORS: usize = 64;

/// Compact network statistics used by the Studio and reports.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct NetworkSummary {
    /// Number of buses.
    pub buses: usize,
    /// Number of lines.
    pub lines: usize,
    /// Number of transformers.
    pub transformers: usize,
    /// Number of generators.
    pub generators_online: usize,
    /// Number of generators including offline units.
    pub generators_total: usize,
    /// Number of loads.
    pub loads: usize,
    /// Scheduled online generation in MW.
    pub generation_mw: f64,
    /// Online active demand in MW.
    pub load_mw: f64,
    /// Online reactive demand in MVAr.
    pub load_mvar: f64,
    /// Installed online active capacity in MW.
    pub capacity_mw: f64,
    /// Online inertia expressed as MVA·s.
    pub inertia_mva_s: f64,
}

/// A complete balanced power network.
#[derive(Clone, Debug)]
pub struct Network {
    pub(crate) name: String,
    pub(crate) base_mva: f64,
    pub(crate) frequency_hz: f64,
    pub(crate) buses: Vec<Bus>,
    pub(crate) lines: Vec<Line>,
    pub(crate) transformers: Vec<Transformer>,
    pub(crate) generators: Vec<Generator>,
    pub(crate) loads: Vec<Load>,
}

impl Network {
    /// Create an empty network with 100 MVA and 50 Hz defaults.
    pub fn new(name: impl Into<String>) -> Result<Self, ModelError> {
        let network = Self {
            name: name.into(),
            base_mva: 100.0,
            frequency_hz: 50.0,
            buses: Vec::new(),
            lines: Vec::new(),
            transformers: Vec::new(),
            generators: Vec::new(),
            loads: Vec::new(),
        };
        network.validate_identity()?;
        Ok(network)
    }

    /// Override the system MVA base.
    pub fn with_base_mva(mut self, base_mva: f64) -> Result<Self, ModelError> {
        validation::range("network.base_mva", base_mva, 0.1, 1.0e6)?;
        self.base_mva = base_mva;
        Ok(self)
    }

    /// Override the nominal frequency.
    pub fn with_frequency(mut self, frequency_hz: f64) -> Result<Self, ModelError> {
        validation::range("network.frequency_hz", frequency_hz, 10.0, 100.0)?;
        self.frequency_hz = frequency_hz;
        Ok(self)
    }

    /// Network name.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// System MVA base.
    pub fn base_mva(&self) -> f64 {
        self.base_mva
    }

    /// Nominal frequency in hertz.
    pub fn frequency_hz(&self) -> f64 {
        self.frequency_hz
    }

    /// Buses in insertion order.
    pub fn buses(&self) -> &[Bus] {
        &self.buses
    }

    /// Lines in insertion order.
    pub fn lines(&self) -> &[Line] {
        &self.lines
    }

    /// Transformers in insertion order.
    pub fn transformers(&self) -> &[Transformer] {
        &self.transformers
    }

    /// Generators in insertion order.
    pub fn generators(&self) -> &[Generator] {
        &self.generators
    }

    /// Loads in insertion order.
    pub fn loads(&self) -> &[Load] {
        &self.loads
    }

    /// Find a bus by identifier.
    pub fn bus(&self, id: BusId) -> Option<&Bus> {
        self.buses.iter().find(|b| b.id == id)
    }

    /// Find a line by identifier.
    pub fn line(&self, id: LineId) -> Option<&Line> {
        self.lines.iter().find(|l| l.id == id)
    }

    /// Find a transformer by identifier.
    pub fn transformer(&self, id: TransformerId) -> Option<&Transformer> {
        self.transformers.iter().find(|t| t.id == id)
    }

    /// Find a generator by identifier.
    pub fn generator(&self, id: GeneratorId) -> Option<&Generator> {
        self.generators.iter().find(|g| g.id == id)
    }

    /// Find a load by identifier.
    pub fn load(&self, id: LoadId) -> Option<&Load> {
        self.loads.iter().find(|l| l.id == id)
    }

    /// Zero-based index of a bus.
    pub fn bus_index(&self, id: BusId) -> Option<usize> {
        self.buses.iter().position(|b| b.id == id)
    }

    /// Add a fully specified bus.
    pub fn add_bus(&mut self, bus: Bus) -> Result<BusId, ModelError> {
        if self.buses.len() >= MAX_BUSES {
            return Err(ModelError::Capacity {
                kind: "bus",
                max: MAX_BUSES,
            });
        }
        if self.bus(bus.id).is_some() {
            return Err(ModelError::DuplicateId {
                kind: "bus",
                id: bus.id.raw(),
            });
        }
        bus.validate()?;
        let id = bus.id;
        self.buses.push(bus);
        Ok(id)
    }

    /// Add a bus with the next available identifier.
    pub fn add_bus_named(
        &mut self,
        name: impl Into<String>,
        nominal_kv: f64,
        kind: BusKind,
    ) -> Result<BusId, ModelError> {
        let id = self.next_bus_id()?;
        self.add_bus(Bus::new(id, name, nominal_kv, kind)?)
    }

    /// Add a line.
    pub fn add_line(&mut self, line: Line) -> Result<LineId, ModelError> {
        if self.lines.len() >= MAX_LINES {
            return Err(ModelError::Capacity {
                kind: "line",
                max: MAX_LINES,
            });
        }
        if self.line(line.id).is_some() {
            return Err(ModelError::DuplicateId {
                kind: "line",
                id: line.id.raw(),
            });
        }
        line.validate()?;
        let from = self.bus(line.from).ok_or(ModelError::UnknownBus {
            bus: line.from,
            owner: "line",
        })?;
        let to = self.bus(line.to).ok_or(ModelError::UnknownBus {
            bus: line.to,
            owner: "line",
        })?;
        let mismatch = (from.nominal_kv - to.nominal_kv).abs();
        if mismatch > 0.02 * from.nominal_kv.max(to.nominal_kv) {
            return Err(ModelError::VoltageMismatch {
                line: line.id,
                from_kv: from.nominal_kv,
                to_kv: to.nominal_kv,
            });
        }
        let id = line.id;
        self.lines.push(line);
        Ok(id)
    }

    /// Add a transformer.
    pub fn add_transformer(
        &mut self,
        transformer: Transformer,
    ) -> Result<TransformerId, ModelError> {
        if self.transformers.len() >= MAX_TRANSFORMERS {
            return Err(ModelError::Capacity {
                kind: "transformer",
                max: MAX_TRANSFORMERS,
            });
        }
        if self.transformer(transformer.id).is_some() {
            return Err(ModelError::DuplicateId {
                kind: "transformer",
                id: transformer.id.raw(),
            });
        }
        transformer.validate()?;
        if self.bus(transformer.from).is_none() {
            return Err(ModelError::UnknownBus {
                bus: transformer.from,
                owner: "transformer",
            });
        }
        if self.bus(transformer.to).is_none() {
            return Err(ModelError::UnknownBus {
                bus: transformer.to,
                owner: "transformer",
            });
        }
        let id = transformer.id;
        self.transformers.push(transformer);
        Ok(id)
    }

    /// Add a generator.
    pub fn add_generator(&mut self, generator: Generator) -> Result<GeneratorId, ModelError> {
        if self.generators.len() >= MAX_GENERATORS {
            return Err(ModelError::Capacity {
                kind: "generator",
                max: MAX_GENERATORS,
            });
        }
        if self.generator(generator.id).is_some() {
            return Err(ModelError::DuplicateId {
                kind: "generator",
                id: generator.id.raw(),
            });
        }
        generator.validate()?;
        if self.bus(generator.bus).is_none() {
            return Err(ModelError::UnknownBus {
                bus: generator.bus,
                owner: "generator",
            });
        }
        let id = generator.id;
        self.generators.push(generator);
        Ok(id)
    }

    /// Add a load.
    pub fn add_load(&mut self, load: Load) -> Result<LoadId, ModelError> {
        if self.loads.len() >= MAX_LOADS {
            return Err(ModelError::Capacity {
                kind: "load",
                max: MAX_LOADS,
            });
        }
        if self.load(load.id).is_some() {
            return Err(ModelError::DuplicateId {
                kind: "load",
                id: load.id.raw(),
            });
        }
        load.validate()?;
        if self.bus(load.bus).is_none() {
            return Err(ModelError::UnknownBus {
                bus: load.bus,
                owner: "load",
            });
        }
        let id = load.id;
        self.loads.push(load);
        Ok(id)
    }

    /// Replace a line's operating state.
    pub fn set_line_status(&mut self, id: LineId, status: ElementStatus) -> Result<(), ModelError> {
        let line = self
            .lines
            .iter_mut()
            .find(|l| l.id == id)
            .ok_or(ModelError::NoSuchLine(id))?;
        line.status = status;
        Ok(())
    }

    /// Replace a transformer's operating state.
    pub fn set_transformer_status(
        &mut self,
        id: TransformerId,
        status: ElementStatus,
    ) -> Result<(), ModelError> {
        let transformer = self
            .transformers
            .iter_mut()
            .find(|t| t.id == id)
            .ok_or(ModelError::NoSuchTransformer(id))?;
        transformer.status = status;
        Ok(())
    }

    /// Replace a generator's service state.
    pub fn set_generator_service(
        &mut self,
        id: GeneratorId,
        in_service: bool,
    ) -> Result<(), ModelError> {
        let generator = self
            .generators
            .iter_mut()
            .find(|g| g.id == id)
            .ok_or(ModelError::NoSuchGenerator(id))?;
        generator.in_service = in_service;
        Ok(())
    }

    /// Replace a load's service state.
    pub fn set_load_service(&mut self, id: LoadId, in_service: bool) -> Result<(), ModelError> {
        let load = self
            .loads
            .iter_mut()
            .find(|l| l.id == id)
            .ok_or(ModelError::NoSuchLoad(id))?;
        load.in_service = in_service;
        Ok(())
    }

    /// Change a load's demand.
    pub fn set_load_demand(
        &mut self,
        id: LoadId,
        p_mw: f64,
        q_mvar: f64,
    ) -> Result<(), ModelError> {
        validation::range("load.p_mw", p_mw, 0.0, 1.0e7)?;
        validation::range("load.q_mvar", q_mvar, -1.0e7, 1.0e7)?;
        let load = self
            .loads
            .iter_mut()
            .find(|load| load.id == id)
            .ok_or(ModelError::NoSuchLoad(id))?;
        load.p_mw = p_mw;
        load.q_mvar = q_mvar;
        Ok(())
    }

    /// Change a generator's scheduled active power.
    pub fn set_generator_power(&mut self, id: GeneratorId, p_mw: f64) -> Result<(), ModelError> {
        let generator = self
            .generators
            .iter_mut()
            .find(|generator| generator.id == id)
            .ok_or(ModelError::NoSuchGenerator(id))?;
        validation::range(
            "generator.p_mw",
            p_mw,
            generator.p_min_mw,
            generator.p_max_mw,
        )?;
        generator.p_mw = p_mw;
        Ok(())
    }

    /// Change a bus's load-flow kind.
    pub fn set_bus_kind(&mut self, id: BusId, kind: BusKind) -> Result<(), ModelError> {
        let bus = self
            .buses
            .iter_mut()
            .find(|b| b.id == id)
            .ok_or(ModelError::UnknownElement {
                kind: "bus",
                id: id.raw(),
            })?;
        bus.kind = kind;
        Ok(())
    }

    /// Change a bus voltage setpoint.
    pub fn set_bus_voltage_setpoint(
        &mut self,
        id: BusId,
        setpoint_pu: f64,
    ) -> Result<(), ModelError> {
        validation::range("bus.voltage_setpoint_pu", setpoint_pu, 0.5, 1.5)?;
        let bus = self
            .buses
            .iter_mut()
            .find(|b| b.id == id)
            .ok_or(ModelError::UnknownElement {
                kind: "bus",
                id: id.raw(),
            })?;
        bus.voltage_setpoint_pu = setpoint_pu;
        Ok(())
    }

    /// The single slack bus, if the network has exactly one.
    pub fn slack_bus(&self) -> Option<&Bus> {
        let mut found = None;
        for bus in &self.buses {
            if bus.is_slack() {
                if found.is_some() {
                    return None;
                }
                found = Some(bus);
            }
        }
        found
    }

    /// Build the current topology.
    pub fn topology(&self) -> Topology {
        Topology::build(self)
    }

    /// Compact statistics.
    pub fn summary(&self) -> NetworkSummary {
        let mut summary = NetworkSummary {
            buses: self.buses.len(),
            lines: self.lines.len(),
            transformers: self.transformers.len(),
            generators_total: self.generators.len(),
            loads: self.loads.len(),
            ..NetworkSummary::default()
        };
        for generator in &self.generators {
            if generator.in_service {
                summary.generators_online += 1;
                summary.generation_mw += generator.p_mw;
                summary.capacity_mw += generator.p_max_mw;
                summary.inertia_mva_s += generator.inertia_h * generator.rated_mva;
            }
        }
        for load in &self.loads {
            if load.in_service {
                summary.load_mw += load.p_mw;
                summary.load_mvar += load.q_mvar;
            }
        }
        summary
    }

    /// Validate the network and return every discovered problem (bounded).
    pub fn validate(&self) -> Result<(), Vec<ModelError>> {
        let mut errors = Vec::new();
        if self.name.is_empty()
            || self.name.len() > MAX_NETWORK_NAME_LEN
            || self.name.chars().any(|c| c.is_control())
        {
            errors.push(ModelError::InvalidName { kind: "network" });
        }
        if !self.base_mva.is_finite() || self.base_mva <= 0.0 {
            errors.push(ModelError::NonFinite {
                field: "network.base_mva",
            });
        }
        if !self.frequency_hz.is_finite() || self.frequency_hz <= 0.0 {
            errors.push(ModelError::NonFinite {
                field: "network.frequency_hz",
            });
        }
        let mut seen_buses = Vec::new();
        for bus in &self.buses {
            if let Err(error) = bus.validate() {
                push_error(&mut errors, error);
            }
            if seen_buses.contains(&bus.id) {
                push_error(
                    &mut errors,
                    ModelError::DuplicateId {
                        kind: "bus",
                        id: bus.id.raw(),
                    },
                );
            } else {
                seen_buses.push(bus.id);
            }
        }
        let mut seen_lines = Vec::new();
        for line in &self.lines {
            if let Err(error) = line.validate() {
                push_error(&mut errors, error);
            }
            if seen_lines.contains(&line.id) {
                push_error(
                    &mut errors,
                    ModelError::DuplicateId {
                        kind: "line",
                        id: line.id.raw(),
                    },
                );
            } else {
                seen_lines.push(line.id);
            }
            match (self.bus(line.from), self.bus(line.to)) {
                (None, _) => push_error(
                    &mut errors,
                    ModelError::UnknownBus {
                        bus: line.from,
                        owner: "line",
                    },
                ),
                (_, None) => push_error(
                    &mut errors,
                    ModelError::UnknownBus {
                        bus: line.to,
                        owner: "line",
                    },
                ),
                (Some(from), Some(to)) => {
                    let mismatch = (from.nominal_kv - to.nominal_kv).abs();
                    if mismatch > 0.02 * from.nominal_kv.max(to.nominal_kv) {
                        push_error(
                            &mut errors,
                            ModelError::VoltageMismatch {
                                line: line.id,
                                from_kv: from.nominal_kv,
                                to_kv: to.nominal_kv,
                            },
                        );
                    }
                }
            }
        }
        let mut seen_transformers = Vec::new();
        for transformer in &self.transformers {
            if let Err(error) = transformer.validate() {
                push_error(&mut errors, error);
            }
            if seen_transformers.contains(&transformer.id) {
                push_error(
                    &mut errors,
                    ModelError::DuplicateId {
                        kind: "transformer",
                        id: transformer.id.raw(),
                    },
                );
            } else {
                seen_transformers.push(transformer.id);
            }
            for bus in [transformer.from, transformer.to] {
                if self.bus(bus).is_none() {
                    push_error(
                        &mut errors,
                        ModelError::UnknownBus {
                            bus,
                            owner: "transformer",
                        },
                    );
                }
            }
        }
        let mut seen_generators = Vec::new();
        for generator in &self.generators {
            if let Err(error) = generator.validate() {
                push_error(&mut errors, error);
            }
            if seen_generators.contains(&generator.id) {
                push_error(
                    &mut errors,
                    ModelError::DuplicateId {
                        kind: "generator",
                        id: generator.id.raw(),
                    },
                );
            } else {
                seen_generators.push(generator.id);
            }
            if self.bus(generator.bus).is_none() {
                push_error(
                    &mut errors,
                    ModelError::UnknownBus {
                        bus: generator.bus,
                        owner: "generator",
                    },
                );
            }
        }
        let mut seen_loads = Vec::new();
        for load in &self.loads {
            if let Err(error) = load.validate() {
                push_error(&mut errors, error);
            }
            if seen_loads.contains(&load.id) {
                push_error(
                    &mut errors,
                    ModelError::DuplicateId {
                        kind: "load",
                        id: load.id.raw(),
                    },
                );
            } else {
                seen_loads.push(load.id);
            }
            if self.bus(load.bus).is_none() {
                push_error(
                    &mut errors,
                    ModelError::UnknownBus {
                        bus: load.bus,
                        owner: "load",
                    },
                );
            }
        }
        let slack_count = self.buses.iter().filter(|b| b.is_slack()).count();
        match slack_count {
            0 => push_error(&mut errors, ModelError::MissingSlack),
            1 => {}
            count => push_error(&mut errors, ModelError::MultipleSlack { count }),
        }
        if errors.is_empty() {
            Ok(())
        } else {
            errors.truncate(MAX_REPORTED_ERRORS);
            Err(errors)
        }
    }

    fn validate_identity(&self) -> Result<(), ModelError> {
        validation::name("network", &self.name)?;
        if self.name.len() > MAX_NETWORK_NAME_LEN {
            return Err(ModelError::NameTooLong {
                kind: "network",
                max: MAX_NETWORK_NAME_LEN,
            });
        }
        validation::range("network.base_mva", self.base_mva, 0.1, 1.0e6)?;
        validation::range("network.frequency_hz", self.frequency_hz, 10.0, 100.0)?;
        Ok(())
    }

    fn next_bus_id(&self) -> Result<BusId, ModelError> {
        let max = self.buses.iter().map(|b| b.id.raw()).max().unwrap_or(0);
        let value = if self.buses.is_empty() { 0 } else { max + 1 };
        BusId::from_index(value as usize).ok_or(ModelError::Capacity {
            kind: "bus",
            max: u32::MAX as usize,
        })
    }
}

fn push_error(errors: &mut Vec<ModelError>, error: ModelError) {
    if errors.len() < MAX_REPORTED_ERRORS {
        errors.push(error);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    pub(crate) fn tiny_network() -> Network {
        let mut network = Network::new("Tiny").expect("valid");
        network
            .add_bus_named("Slack", 230.0, BusKind::Slack)
            .expect("bus");
        network
            .add_bus_named("Load", 230.0, BusKind::Pq)
            .expect("bus");
        network
            .add_line(
                Line::new(
                    LineId::from_raw(0),
                    "L0",
                    BusId::from_raw(0),
                    BusId::from_raw(1),
                    2.0,
                    20.0,
                )
                .expect("line"),
            )
            .expect("line");
        network
            .add_generator(
                Generator::new(
                    GeneratorId::from_raw(0),
                    "G0",
                    BusId::from_raw(0),
                    50.0,
                    100.0,
                )
                .expect("gen"),
            )
            .expect("gen");
        network
            .add_load(
                Load::new(LoadId::from_raw(0), "D0", BusId::from_raw(1), 40.0, 10.0).expect("load"),
            )
            .expect("load");
        network
    }

    #[test]
    fn builds_and_summarises() {
        let network = tiny_network();
        assert!(network.validate().is_ok());
        let summary = network.summary();
        assert_eq!(summary.buses, 2);
        assert_eq!(summary.lines, 1);
        assert_eq!(summary.generators_online, 1);
        assert!((summary.generation_mw - 50.0).abs() < 1e-12);
        assert!((summary.load_mw - 40.0).abs() < 1e-12);
        assert_eq!(network.slack_bus().map(|b| b.id), Some(BusId::from_raw(0)));
    }

    #[test]
    fn rejects_duplicate_ids() {
        let mut network = Network::new("Dup").expect("valid");
        let bus = Bus::new(BusId::from_raw(0), "A", 110.0, BusKind::Slack).expect("bus");
        network.add_bus(bus.clone()).expect("first");
        assert!(matches!(
            network.add_bus(bus),
            Err(ModelError::DuplicateId { kind: "bus", .. })
        ));
    }

    #[test]
    fn rejects_unknown_bus_references() {
        let mut network = Network::new("Ref").expect("valid");
        let line = Line::new(
            LineId::from_raw(0),
            "L",
            BusId::from_raw(0),
            BusId::from_raw(1),
            1.0,
            1.0,
        )
        .expect("line");
        assert!(matches!(
            network.add_line(line),
            Err(ModelError::UnknownBus { .. })
        ));
    }

    #[test]
    fn rejects_lines_between_voltage_levels() {
        let mut network = Network::new("KV").expect("valid");
        network
            .add_bus_named("A", 230.0, BusKind::Slack)
            .expect("bus");
        network.add_bus_named("B", 110.0, BusKind::Pq).expect("bus");
        let line = Line::new(
            LineId::from_raw(0),
            "L",
            BusId::from_raw(0),
            BusId::from_raw(1),
            1.0,
            1.0,
        )
        .expect("line");
        assert!(matches!(
            network.add_line(line),
            Err(ModelError::VoltageMismatch { .. })
        ));
    }

    #[test]
    fn validation_reports_slack_problems() {
        let mut network = Network::new("Slackless").expect("valid");
        network.add_bus_named("A", 110.0, BusKind::Pq).expect("bus");
        let errors = network.validate().expect_err("no slack");
        assert!(errors.iter().any(|e| matches!(e, ModelError::MissingSlack)));
        network
            .add_bus_named("B", 110.0, BusKind::Slack)
            .expect("bus");
        network
            .add_bus_named("C", 110.0, BusKind::Slack)
            .expect("bus");
        let errors = network.validate().expect_err("two slacks");
        assert!(errors
            .iter()
            .any(|e| matches!(e, ModelError::MultipleSlack { count: 2 })));
    }

    #[test]
    fn status_mutators_are_checked() {
        let mut network = tiny_network();
        assert!(network
            .set_line_status(LineId::from_raw(0), ElementStatus::Open)
            .is_ok());
        assert!(!network.lines()[0].is_closed());
        assert!(network
            .set_line_status(LineId::from_raw(9), ElementStatus::Open)
            .is_err());
        assert!(network
            .set_generator_service(GeneratorId::from_raw(0), false)
            .is_ok());
        assert!(network
            .set_load_service(LoadId::from_raw(9), false)
            .is_err());
        assert!(network
            .set_bus_voltage_setpoint(BusId::from_raw(0), 1.02)
            .is_ok());
        assert!(network
            .set_bus_voltage_setpoint(BusId::from_raw(0), 9.0)
            .is_err());
        assert!(network
            .set_load_demand(LoadId::from_raw(0), 42.0, 5.0)
            .is_ok());
        assert!((network.loads()[0].p_mw - 42.0).abs() < 1e-12);
        assert!(network
            .set_load_demand(LoadId::from_raw(0), -1.0, 0.0)
            .is_err());
        assert!(network
            .set_generator_power(GeneratorId::from_raw(0), 60.0)
            .is_ok());
        assert!((network.generators()[0].p_mw - 60.0).abs() < 1e-12);
        assert!(network
            .set_generator_power(GeneratorId::from_raw(0), 1.0e9)
            .is_err());
    }

    #[test]
    fn topology_finds_islands() {
        let mut network = tiny_network();
        network
            .add_bus_named("Island", 230.0, BusKind::Pq)
            .expect("bus");
        let topology = network.topology();
        assert_eq!(topology.island_count(), 2);
        assert!(topology.has_reference());
        network
            .set_line_status(LineId::from_raw(0), ElementStatus::Open)
            .expect("status");
        let topology = network.topology();
        assert_eq!(topology.island_count(), 3);
    }
}
