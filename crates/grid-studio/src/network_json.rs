//! Network JSON format `grid-network/1`.
//!
//! The mapping is explicit rather than reflection-based. Every field is
//! validated through the model builders, so a document that parses is still
//! rejected if it violates electrical or identifier invariants.

use std::fmt;

use grid_model::bus::{Bus, BusKind};
use grid_model::generator::{CostCurve, Generator};
use grid_model::line::{ElementStatus, Line};
use grid_model::load::Load;
use grid_model::network::Network;
use grid_model::transformer::Transformer;
use grid_model::{BusId, GeneratorId, LineId, LoadId, ModelError, TransformerId};

use crate::json::{self, JsonError, Value};

/// Format identifier written into and required from documents.
pub const FORMAT: &str = "grid-network/1";

/// Error from mapping JSON to a network.
#[derive(Clone, Debug, PartialEq)]
pub enum NetworkJsonError {
    /// Syntax error from the JSON parser.
    Json(JsonError),
    /// Semantic error at a document path.
    Invalid {
        /// Dot/bracket path such as `buses[2].kv`.
        path: String,
        /// Human-readable reason.
        message: String,
    },
}

impl NetworkJsonError {
    fn invalid(path: impl Into<String>, message: impl Into<String>) -> Self {
        Self::Invalid {
            path: path.into(),
            message: message.into(),
        }
    }
}

impl fmt::Display for NetworkJsonError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Json(error) => write!(f, "{error}"),
            Self::Invalid { path, message } => write!(f, "network JSON at {path}: {message}"),
        }
    }
}

impl std::error::Error for NetworkJsonError {}

impl From<JsonError> for NetworkJsonError {
    fn from(value: JsonError) -> Self {
        Self::Json(value)
    }
}

impl From<ModelError> for NetworkJsonError {
    fn from(value: ModelError) -> Self {
        Self::Invalid {
            path: "network".to_string(),
            message: value.to_string(),
        }
    }
}

/// Parse a document string into a validated network.
pub fn parse_str(input: &str) -> Result<Network, NetworkJsonError> {
    let value = json::parse(input)?;
    from_value(&value)
}

/// Map a JSON value to a validated network.
pub fn from_value(value: &Value) -> Result<Network, NetworkJsonError> {
    if value.as_object().is_none() {
        return Err(NetworkJsonError::invalid("$", "expected object"));
    }
    let format = required_str(value, "$", "format")?;
    if format != FORMAT {
        return Err(NetworkJsonError::invalid(
            "$.format",
            format!("expected {FORMAT}, got {format}"),
        ));
    }
    let name = optional_str(value, "$", "name")?.unwrap_or("Untitled network");
    let base_mva = optional_f64(value, "$", "base_mva")?.unwrap_or(100.0);
    let frequency_hz = optional_f64(value, "$", "frequency_hz")?.unwrap_or(50.0);
    let mut network = Network::new(name)?
        .with_base_mva(base_mva)?
        .with_frequency(frequency_hz)?;

    let buses = required_array(value, "$", "buses")?;
    for (index, entry) in buses.iter().enumerate() {
        let path = format!("$.buses[{index}]");
        let id = required_u32(entry, &path, "id")?;
        let name = optional_str(entry, &path, "name")?
            .map(str::to_string)
            .unwrap_or_else(|| format!("Bus {id}"));
        let kv = required_f64(entry, &path, "kv")?;
        let kind_text = optional_str(entry, &path, "kind")?.unwrap_or("pq");
        let kind = BusKind::parse(kind_text)
            .ok_or_else(|| NetworkJsonError::invalid(format!("{path}.kind"), "unknown bus kind"))?;
        let mut bus = Bus::new(BusId::from_raw(id), name, kv, kind)?;
        bus.voltage_setpoint_pu = optional_f64(entry, &path, "vm_setpoint")?.unwrap_or(1.0);
        bus.voltage_min_pu = optional_f64(entry, &path, "vmin")?.unwrap_or(0.9);
        bus.voltage_max_pu = optional_f64(entry, &path, "vmax")?.unwrap_or(1.1);
        bus.shunt_conductance_mw = optional_f64(entry, &path, "shunt_mw")?.unwrap_or(0.0);
        bus.shunt_susceptance_mvar = optional_f64(entry, &path, "shunt_mvar")?.unwrap_or(0.0);
        if let (Some(x), Some(y)) = (
            optional_f64(entry, &path, "x")?,
            optional_f64(entry, &path, "y")?,
        ) {
            bus.layout = Some(grid_model::bus::Layout::new(x, y)?);
        }
        bus.validate()?;
        network.add_bus(bus)?;
    }

    if let Some(lines) = optional_array(value, "$", "lines")? {
        for (index, entry) in lines.iter().enumerate() {
            let path = format!("$.lines[{index}]");
            let id = required_u32(entry, &path, "id")?;
            let name = optional_str(entry, &path, "name")?
                .map(str::to_string)
                .unwrap_or_else(|| format!("Line {id}"));
            let from = required_u32(entry, &path, "from")?;
            let to = required_u32(entry, &path, "to")?;
            let r = required_f64(entry, &path, "r_ohm")?;
            let x = required_f64(entry, &path, "x_ohm")?;
            let mut line = Line::new(
                LineId::from_raw(id),
                name,
                BusId::from_raw(from),
                BusId::from_raw(to),
                r,
                x,
            )?;
            line.charging_siemens = optional_f64(entry, &path, "b_siemens")?.unwrap_or(0.0);
            line.rating_mva = optional_f64(entry, &path, "rating_mva")?.unwrap_or(100.0);
            line.status = parse_status(entry, &path)?;
            line.validate()?;
            network.add_line(line)?;
        }
    }

    if let Some(transformers) = optional_array(value, "$", "transformers")? {
        for (index, entry) in transformers.iter().enumerate() {
            let path = format!("$.transformers[{index}]");
            let id = required_u32(entry, &path, "id")?;
            let name = optional_str(entry, &path, "name")?
                .map(str::to_string)
                .unwrap_or_else(|| format!("Transformer {id}"));
            let from = required_u32(entry, &path, "from")?;
            let to = required_u32(entry, &path, "to")?;
            let rated_mva = required_f64(entry, &path, "rated_mva")?;
            let z = required_f64(entry, &path, "z_pu")?;
            let r = optional_f64(entry, &path, "r_pu")?.unwrap_or(z * 0.1);
            let mut transformer = Transformer::new(
                TransformerId::from_raw(id),
                name,
                BusId::from_raw(from),
                BusId::from_raw(to),
                rated_mva,
                z,
                r,
            )?;
            transformer.tap_ratio = optional_f64(entry, &path, "tap")?.unwrap_or(1.0);
            transformer.phase_shift_deg = optional_f64(entry, &path, "shift_deg")?.unwrap_or(0.0);
            transformer.status = parse_status(entry, &path)?;
            transformer.validate()?;
            network.add_transformer(transformer)?;
        }
    }

    if let Some(generators) = optional_array(value, "$", "generators")? {
        for (index, entry) in generators.iter().enumerate() {
            let path = format!("$.generators[{index}]");
            let id = required_u32(entry, &path, "id")?;
            let name = optional_str(entry, &path, "name")?
                .map(str::to_string)
                .unwrap_or_else(|| format!("Generator {id}"));
            let bus = required_u32(entry, &path, "bus")?;
            let p = required_f64(entry, &path, "p_mw")?;
            let p_max = required_f64(entry, &path, "pmax_mw")?;
            let mut generator = Generator::new(
                GeneratorId::from_raw(id),
                name,
                BusId::from_raw(bus),
                p,
                p_max,
            )?;
            generator.p_min_mw = optional_f64(entry, &path, "pmin_mw")?.unwrap_or(0.0);
            generator.q_min_mvar = optional_f64(entry, &path, "qmin_mvar")?.unwrap_or(-0.5 * p_max);
            generator.q_max_mvar = optional_f64(entry, &path, "qmax_mvar")?.unwrap_or(0.5 * p_max);
            generator.rated_mva =
                optional_f64(entry, &path, "rated_mva")?.unwrap_or(p_max.max(1.0));
            generator.inertia_h = optional_f64(entry, &path, "inertia_h")?.unwrap_or(4.0);
            generator.droop_percent = optional_f64(entry, &path, "droop_percent")?.unwrap_or(5.0);
            generator.governor_tau_s = optional_f64(entry, &path, "governor_tau_s")?.unwrap_or(2.0);
            generator.in_service = optional_bool(entry, &path, "in_service")?.unwrap_or(true);
            if let Some(cost) = entry.get("cost") {
                let cost_path = format!("{path}.cost");
                let a = optional_f64(cost, &cost_path, "a")?.unwrap_or(0.0);
                let b = optional_f64(cost, &cost_path, "b")?.unwrap_or(0.0);
                let c = optional_f64(cost, &cost_path, "c")?.unwrap_or(0.0);
                generator.cost = CostCurve::new(a, b, c)?;
            }
            generator.validate()?;
            network.add_generator(generator)?;
        }
    }

    if let Some(loads) = optional_array(value, "$", "loads")? {
        for (index, entry) in loads.iter().enumerate() {
            let path = format!("$.loads[{index}]");
            let id = required_u32(entry, &path, "id")?;
            let name = optional_str(entry, &path, "name")?
                .map(str::to_string)
                .unwrap_or_else(|| format!("Load {id}"));
            let bus = required_u32(entry, &path, "bus")?;
            let p = required_f64(entry, &path, "p_mw")?;
            let q = optional_f64(entry, &path, "q_mvar")?.unwrap_or(0.0);
            let mut load = Load::new(LoadId::from_raw(id), name, BusId::from_raw(bus), p, q)?;
            load.in_service = optional_bool(entry, &path, "in_service")?.unwrap_or(true);
            load.validate()?;
            network.add_load(load)?;
        }
    }

    network
        .validate()
        .map_err(|errors| NetworkJsonError::Invalid {
            path: "network".to_string(),
            message: errors
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
                .join("; "),
        })?;
    Ok(network)
}

/// Serialize a network to the canonical object.
pub fn to_value(network: &Network) -> Value {
    let buses: Vec<Value> = network
        .buses()
        .iter()
        .map(|bus| {
            let mut entries = vec![
                ("id".to_string(), Value::int(bus.id.raw() as i64)),
                ("name".to_string(), Value::String(bus.name.clone())),
                ("kv".to_string(), Value::number(bus.nominal_kv)),
                (
                    "kind".to_string(),
                    Value::String(bus.kind.as_str().to_string()),
                ),
                (
                    "vm_setpoint".to_string(),
                    Value::number(bus.voltage_setpoint_pu),
                ),
                ("vmin".to_string(), Value::number(bus.voltage_min_pu)),
                ("vmax".to_string(), Value::number(bus.voltage_max_pu)),
                (
                    "shunt_mw".to_string(),
                    Value::number(bus.shunt_conductance_mw),
                ),
                (
                    "shunt_mvar".to_string(),
                    Value::number(bus.shunt_susceptance_mvar),
                ),
            ];
            if let Some(layout) = bus.layout {
                entries.push(("x".to_string(), Value::number(layout.x)));
                entries.push(("y".to_string(), Value::number(layout.y)));
            }
            Value::Object(entries)
        })
        .collect();
    let lines: Vec<Value> = network
        .lines()
        .iter()
        .map(|line| {
            Value::object([
                ("id", Value::int(line.id.raw() as i64)),
                ("name", Value::String(line.name.clone())),
                ("from", Value::int(line.from.raw() as i64)),
                ("to", Value::int(line.to.raw() as i64)),
                ("r_ohm", Value::number(line.resistance_ohm)),
                ("x_ohm", Value::number(line.reactance_ohm)),
                ("b_siemens", Value::number(line.charging_siemens)),
                ("rating_mva", Value::number(line.rating_mva)),
                ("status", Value::String(line.status.as_str().to_string())),
            ])
        })
        .collect();
    let transformers: Vec<Value> = network
        .transformers()
        .iter()
        .map(|transformer| {
            Value::object([
                ("id", Value::int(transformer.id.raw() as i64)),
                ("name", Value::String(transformer.name.clone())),
                ("from", Value::int(transformer.from.raw() as i64)),
                ("to", Value::int(transformer.to.raw() as i64)),
                ("rated_mva", Value::number(transformer.rated_mva)),
                ("z_pu", Value::number(transformer.impedance_pu)),
                ("r_pu", Value::number(transformer.resistance_pu)),
                ("tap", Value::number(transformer.tap_ratio)),
                ("shift_deg", Value::number(transformer.phase_shift_deg)),
                (
                    "status",
                    Value::String(transformer.status.as_str().to_string()),
                ),
            ])
        })
        .collect();
    let generators: Vec<Value> = network
        .generators()
        .iter()
        .map(|generator| {
            Value::object([
                ("id", Value::int(generator.id.raw() as i64)),
                ("name", Value::String(generator.name.clone())),
                ("bus", Value::int(generator.bus.raw() as i64)),
                ("p_mw", Value::number(generator.p_mw)),
                ("pmin_mw", Value::number(generator.p_min_mw)),
                ("pmax_mw", Value::number(generator.p_max_mw)),
                ("qmin_mvar", Value::number(generator.q_min_mvar)),
                ("qmax_mvar", Value::number(generator.q_max_mvar)),
                ("rated_mva", Value::number(generator.rated_mva)),
                ("in_service", Value::Bool(generator.in_service)),
                ("inertia_h", Value::number(generator.inertia_h)),
                ("droop_percent", Value::number(generator.droop_percent)),
                ("governor_tau_s", Value::number(generator.governor_tau_s)),
                (
                    "cost",
                    Value::object([
                        ("a", Value::number(generator.cost.a)),
                        ("b", Value::number(generator.cost.b)),
                        ("c", Value::number(generator.cost.c)),
                    ]),
                ),
            ])
        })
        .collect();
    let loads: Vec<Value> = network
        .loads()
        .iter()
        .map(|load| {
            Value::object([
                ("id", Value::int(load.id.raw() as i64)),
                ("name", Value::String(load.name.clone())),
                ("bus", Value::int(load.bus.raw() as i64)),
                ("p_mw", Value::number(load.p_mw)),
                ("q_mvar", Value::number(load.q_mvar)),
                ("in_service", Value::Bool(load.in_service)),
            ])
        })
        .collect();
    Value::object([
        ("format", Value::String(FORMAT.to_string())),
        ("name", Value::String(network.name().to_string())),
        ("base_mva", Value::number(network.base_mva())),
        ("frequency_hz", Value::number(network.frequency_hz())),
        ("buses", Value::Array(buses)),
        ("lines", Value::Array(lines)),
        ("transformers", Value::Array(transformers)),
        ("generators", Value::Array(generators)),
        ("loads", Value::Array(loads)),
    ])
}

/// Serialize to a compact JSON string.
pub fn to_string(network: &Network) -> String {
    json::to_string(&to_value(network))
}

fn required<'a>(value: &'a Value, path: &str, key: &str) -> Result<&'a Value, NetworkJsonError> {
    value
        .get(key)
        .ok_or_else(|| NetworkJsonError::invalid(format!("{path}.{key}"), "missing field"))
}

fn required_str<'a>(value: &'a Value, path: &str, key: &str) -> Result<&'a str, NetworkJsonError> {
    required(value, path, key)?
        .as_str()
        .ok_or_else(|| NetworkJsonError::invalid(format!("{path}.{key}"), "expected string"))
}

fn optional_str<'a>(
    value: &'a Value,
    path: &str,
    key: &str,
) -> Result<Option<&'a str>, NetworkJsonError> {
    match value.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(candidate) => candidate
            .as_str()
            .map(Some)
            .ok_or_else(|| NetworkJsonError::invalid(format!("{path}.{key}"), "expected string")),
    }
}

fn required_f64(value: &Value, path: &str, key: &str) -> Result<f64, NetworkJsonError> {
    required(value, path, key)?
        .as_f64()
        .ok_or_else(|| NetworkJsonError::invalid(format!("{path}.{key}"), "expected number"))
}

fn optional_f64(value: &Value, path: &str, key: &str) -> Result<Option<f64>, NetworkJsonError> {
    match value.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(candidate) => candidate
            .as_f64()
            .map(Some)
            .ok_or_else(|| NetworkJsonError::invalid(format!("{path}.{key}"), "expected number")),
    }
}

fn required_u32(value: &Value, path: &str, key: &str) -> Result<u32, NetworkJsonError> {
    required(value, path, key)?
        .as_u32()
        .ok_or_else(|| NetworkJsonError::invalid(format!("{path}.{key}"), "expected u32"))
}

fn required_array<'a>(
    value: &'a Value,
    path: &str,
    key: &str,
) -> Result<&'a [Value], NetworkJsonError> {
    required(value, path, key)?
        .as_array()
        .ok_or_else(|| NetworkJsonError::invalid(format!("{path}.{key}"), "expected array"))
}

fn optional_array<'a>(
    value: &'a Value,
    path: &str,
    key: &str,
) -> Result<Option<&'a [Value]>, NetworkJsonError> {
    match value.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(candidate) => candidate
            .as_array()
            .map(Some)
            .ok_or_else(|| NetworkJsonError::invalid(format!("{path}.{key}"), "expected array")),
    }
}

fn optional_bool(value: &Value, path: &str, key: &str) -> Result<Option<bool>, NetworkJsonError> {
    match value.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(candidate) => candidate
            .as_bool()
            .map(Some)
            .ok_or_else(|| NetworkJsonError::invalid(format!("{path}.{key}"), "expected boolean")),
    }
}

fn parse_status(value: &Value, path: &str) -> Result<ElementStatus, NetworkJsonError> {
    let status = optional_str(value, path, "status")?.unwrap_or("in_service");
    ElementStatus::parse(status).ok_or_else(|| {
        NetworkJsonError::invalid(format!("{path}.status"), "unknown element status")
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use grid_model::demo;

    #[test]
    fn demos_round_trip() {
        for original in [
            demo::two_bus().expect("demo"),
            demo::three_bus().expect("demo"),
            demo::five_bus().expect("demo"),
        ] {
            let text = to_string(&original);
            let parsed = parse_str(&text).expect("parse");
            assert_eq!(parsed.name(), original.name());
            assert_eq!(parsed.base_mva(), original.base_mva());
            assert_eq!(parsed.frequency_hz(), original.frequency_hz());
            assert_eq!(parsed.buses().len(), original.buses().len());
            assert_eq!(parsed.lines().len(), original.lines().len());
            assert_eq!(parsed.transformers().len(), original.transformers().len());
            assert_eq!(parsed.generators().len(), original.generators().len());
            assert_eq!(parsed.loads().len(), original.loads().len());
            assert_eq!(to_string(&parsed), text);
            assert_eq!(parsed.summary(), original.summary());
        }
    }

    #[test]
    fn minimal_document_uses_defaults() {
        let text = r#"{
            "format":"grid-network/1",
            "buses":[{"id":0,"kv":110,"kind":"slack"},{"id":1,"kv":110,"kind":"pq"}],
            "lines":[{"id":0,"from":0,"to":1,"r_ohm":1,"x_ohm":10}],
            "generators":[{"id":0,"bus":0,"p_mw":10,"pmax_mw":50}],
            "loads":[{"id":0,"bus":1,"p_mw":10}]
        }"#;
        let network = parse_str(text).expect("parse");
        assert_eq!(network.base_mva(), 100.0);
        assert_eq!(network.frequency_hz(), 50.0);
        assert_eq!(network.loads()[0].q_mvar, 0.0);
        assert_eq!(network.generators()[0].rated_mva, 50.0);
        assert_eq!(network.generators()[0].droop_percent, 5.0);
    }

    #[test]
    fn rejects_wrong_format_and_missing_arrays() {
        assert!(parse_str("{}").is_err());
        assert!(parse_str(r#"{"format":"other","buses":[]}"#).is_err());
        assert!(parse_str(r#"{"format":"grid-network/1"}"#).is_err());
    }

    #[test]
    fn rejects_bad_references_and_values() {
        let bad_bus = r#"{"format":"grid-network/1","buses":[{"id":0,"kv":110,"kind":"slack"}],
            "lines":[{"id":0,"from":0,"to":9,"r_ohm":1,"x_ohm":10}]}"#;
        assert!(parse_str(bad_bus).is_err());
        let bad_kv = r#"{"format":"grid-network/1","buses":[{"id":0,"kv":0,"kind":"slack"}]}"#;
        assert!(parse_str(bad_kv).is_err());
        let bad_status = r#"{"format":"grid-network/1","buses":[{"id":0,"kv":110,"kind":"slack"}],
            "lines":[{"id":0,"from":0,"to":1,"r_ohm":1,"x_ohm":10,"status":"maybe"}]}"#;
        assert!(parse_str(bad_status).is_err());
        let no_slack = r#"{"format":"grid-network/1","buses":[{"id":0,"kv":110,"kind":"pq"}]}"#;
        assert!(parse_str(no_slack).is_err());
    }

    #[test]
    fn rejects_wrong_typed_optional_fields_instead_of_defaulting() {
        let base = r#"{"format":"grid-network/1","buses":[{"id":0,"kv":110,"kind":"slack"}]"#;
        assert!(parse_str(&format!("{base},\"base_mva\":\"100\"}}")).is_err());
        assert!(parse_str(&format!("{base},\"frequency_hz\":null}}")).is_ok());
        assert!(parse_str(&format!("{base},\"lines\":{{}}}}")).is_err());
        assert!(parse_str(&format!("{base},\"loads\":\"none\"}}")).is_err());
        let bus = r#"{"format":"grid-network/1","buses":[{"id":0,"kv":110,"kind":"slack","vm_setpoint":"high"}]}"#;
        assert!(parse_str(bus).is_err());
        let service = r#"{"format":"grid-network/1","buses":[{"id":0,"kv":110,"kind":"slack"}],
            "generators":[{"id":0,"bus":0,"p_mw":1,"pmax_mw":10,"in_service":"yes"}]}"#;
        assert!(parse_str(service).is_err());
    }

    #[test]
    fn rejects_fractional_ids() {
        let text = r#"{"format":"grid-network/1","buses":[{"id":1.5,"kv":110,"kind":"slack"}]}"#;
        assert!(parse_str(text).is_err());
    }

    #[test]
    fn serialized_output_is_validated_json() {
        let network = demo::five_bus().expect("demo");
        let text = to_string(&network);
        let value = json::parse(&text).expect("valid JSON");
        assert_eq!(value.get("format").and_then(Value::as_str), Some(FORMAT));
        assert_eq!(
            value
                .get("buses")
                .and_then(Value::as_array)
                .map(<[Value]>::len),
            Some(5)
        );
    }

    #[test]
    fn deterministically_malformed_documents_fail_cleanly() {
        let valid = to_string(&demo::three_bus().expect("demo"));
        for index in 0..1_000usize {
            let characters = valid.chars().count();
            let take = if characters == 0 {
                0
            } else {
                index % characters
            };
            let mut broken: String = valid.chars().take(take).collect();
            broken.push_str("{{");
            let _ = parse_str(&broken);
        }
    }
}
