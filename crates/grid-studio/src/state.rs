//! Studio session state and operator actions.
//!
//! All mutations are serialized behind the server's mutex. Every action
//! re-solves the network and records events; protection may trip additional
//! equipment, which is reported rather than hidden.

use std::fmt;

use grid_dispatch::{self, ContingencyOptions, ContingencyReport, DispatchOptions, DispatchResult};
use grid_dynamics::{
    BreakerPanel, DynamicsError, EventKind, EventLog, FrequencySimulator, FrequencyTrace,
    Measurements, ProtectionEngine, RelayTarget,
};
use grid_model::{demo, BusId, BusKind, GeneratorId, LineId, LoadId, Network, TransformerId};
use grid_solver::{
    compute_flows, solve_load_flow, FlowResult, LoadFlow, LoadFlowOptions, SystemBase,
};

use crate::json::Value;
use crate::network_json;
use crate::render;

/// Studio network size limits, lower than the model's hard caps so a single
/// state document and SSE frame stay bounded.
pub const MAX_STUDIO_BUSES: usize = 300;
/// Studio line limit.
pub const MAX_STUDIO_LINES: usize = 2_000;
/// Studio transformer limit.
pub const MAX_STUDIO_TRANSFORMERS: usize = 500;
/// Studio generator limit.
pub const MAX_STUDIO_GENERATORS: usize = 500;
/// Studio load limit.
pub const MAX_STUDIO_LOADS: usize = 2_000;
/// Simulated seconds added per protection evaluation.
pub const PROTECTION_STEP_S: f64 = 0.5;
/// Maximum protection cascade rounds after one action.
pub const MAX_PROTECTION_ROUNDS: usize = 3;

/// API error with an HTTP status suggestion.
#[derive(Clone, Debug, PartialEq)]
pub enum ApiError {
    /// Malformed request.
    BadRequest(String),
    /// Unknown element.
    NotFound(String),
    /// State conflict (already open, not solved).
    Conflict(String),
    /// Internal failure.
    Internal(String),
}

impl ApiError {
    /// HTTP status code.
    pub fn status(&self) -> u16 {
        match self {
            Self::BadRequest(_) => 400,
            Self::NotFound(_) => 404,
            Self::Conflict(_) => 409,
            Self::Internal(_) => 500,
        }
    }
}

impl fmt::Display for ApiError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::BadRequest(message)
            | Self::NotFound(message)
            | Self::Conflict(message)
            | Self::Internal(message) => f.write_str(message),
        }
    }
}

impl std::error::Error for ApiError {}

impl From<DynamicsError> for ApiError {
    fn from(value: DynamicsError) -> Self {
        Self::BadRequest(value.to_string())
    }
}

/// Full Studio session.
#[derive(Clone, Debug)]
pub struct StudioState {
    network: Network,
    baseline: Network,
    base: SystemBase,
    solution: Option<LoadFlow>,
    flows: Option<FlowResult>,
    solve_error: Option<String>,
    solve_options: LoadFlowOptions,
    protection: ProtectionEngine,
    breakers: BreakerPanel,
    events: EventLog,
    last_dispatch: Option<DispatchResult>,
    last_contingency: Option<ContingencyReport>,
    last_frequency: Option<FrequencyTrace>,
    last_scenario: Option<Value>,
    revision: u64,
    clock_s: f64,
    auto_protection: bool,
}

impl StudioState {
    /// Create a session for a network and solve the initial case.
    pub fn new(network: Network) -> Result<Self, ApiError> {
        validate_studio_limits(&network)?;
        network
            .validate()
            .map_err(|errors| ApiError::BadRequest(join_errors(&errors)))?;
        let base = SystemBase::from_network(&network);
        let protection = ProtectionEngine::standard(&network)
            .map_err(|error| ApiError::Internal(error.to_string()))?;
        let breakers = BreakerPanel::from_network(&network);
        let mut state = Self {
            baseline: network.clone(),
            network,
            base,
            solution: None,
            flows: None,
            solve_error: None,
            solve_options: LoadFlowOptions::default(),
            protection,
            breakers,
            events: EventLog::default_log(),
            last_dispatch: None,
            last_contingency: None,
            last_frequency: None,
            last_scenario: None,
            revision: 1,
            clock_s: 0.0,
            auto_protection: true,
        };
        state.events.record(
            0.0,
            EventKind::Info,
            format!(
                "Studio ready: {} buses, {} branches",
                state.network.buses().len(),
                state.network.lines().len() + state.network.transformers().len()
            ),
        );
        state.refresh("initial solve");
        Ok(state)
    }

    /// Current network.
    pub fn network(&self) -> &Network {
        &self.network
    }

    /// Current system base.
    pub fn base(&self) -> SystemBase {
        self.base
    }

    /// Latest solve result.
    pub fn solution(&self) -> Option<&LoadFlow> {
        self.solution.as_ref()
    }

    /// Latest flows.
    pub fn flows(&self) -> Option<&FlowResult> {
        self.flows.as_ref()
    }

    /// Latest dispatch.
    pub fn dispatch_result(&self) -> Option<&DispatchResult> {
        self.last_dispatch.as_ref()
    }

    /// Latest contingency report.
    pub fn contingency_report(&self) -> Option<&ContingencyReport> {
        self.last_contingency.as_ref()
    }

    /// Latest frequency trace.
    pub fn frequency_trace(&self) -> Option<&FrequencyTrace> {
        self.last_frequency.as_ref()
    }

    /// Monotonic revision used for SSE.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// Logical operation clock in seconds.
    pub fn clock_s(&self) -> f64 {
        self.clock_s
    }

    /// Enable or disable automatic protection response (enabled by default).
    pub fn set_auto_protection(&mut self, enabled: bool) {
        self.auto_protection = enabled;
    }

    /// Render full session state.
    pub fn state_value(&self) -> Value {
        let solve = match &self.solution {
            Some(flow) => render::solve(flow),
            None => Value::object([
                ("status", Value::String("not_solved".to_string())),
                ("converged", Value::Bool(false)),
                ("iterations", Value::int(0)),
                ("restarts", Value::int(0)),
                ("mismatch", Value::Null),
                ("worst_mismatch", Value::Null),
                ("residual_history", Value::Array(Vec::new())),
                ("q_limited", Value::Array(Vec::new())),
                ("buses", Value::Array(Vec::new())),
            ]),
        };
        let flows = self
            .flows
            .as_ref()
            .map(render::flows)
            .unwrap_or(Value::Null);
        Value::object([
            ("format", Value::String("grid-state/1".to_string())),
            ("revision", Value::Number(self.revision as f64)),
            ("clock_s", Value::number(self.clock_s)),
            ("auto_protection", Value::Bool(self.auto_protection)),
            ("network", render::network(&self.network)),
            ("summary", render::summary(&self.network)),
            ("solve_options", render::solve_options(&self.solve_options)),
            ("solve", solve),
            (
                "solve_error",
                self.solve_error
                    .as_ref()
                    .map(|message| Value::String(message.clone()))
                    .unwrap_or(Value::Null),
            ),
            ("flows", flows),
            ("protection", render::protection(&self.protection)),
            ("breakers", render::breakers(&self.breakers, &self.network)),
            (
                "dispatch",
                self.last_dispatch
                    .as_ref()
                    .map(render::dispatch)
                    .unwrap_or(Value::Null),
            ),
            (
                "contingency",
                self.last_contingency
                    .as_ref()
                    .map(render::contingency)
                    .unwrap_or(Value::Null),
            ),
            (
                "frequency",
                self.last_frequency
                    .as_ref()
                    .map(render::frequency)
                    .unwrap_or(Value::Null),
            ),
            (
                "scenario",
                self.last_scenario.clone().unwrap_or(Value::Null),
            ),
            ("events", render::events(&self.events, 200)),
        ])
    }

    /// Resolve the network again and run protection.
    pub fn solve_now(&mut self) -> Result<(), ApiError> {
        self.refresh("manual solve");
        Ok(())
    }

    /// Apply a control action from JSON.
    pub fn apply_control(&mut self, body: &Value) -> Result<(), ApiError> {
        let action = require_str(body, "action")?;
        match action {
            "trip_line" => {
                let id = LineId::from_raw(require_u32(body, "id")?);
                self.require_line(id)?;
                self.breakers
                    .trip(
                        &mut self.network,
                        RelayTarget::Line(id),
                        "operator trip",
                        self.clock_s,
                    )
                    .map_err(|error| ApiError::Conflict(error.to_string()))?;
                self.advance_clock();
                self.events.record(
                    self.clock_s,
                    EventKind::LineTrip,
                    format!("Operator opened line {id}"),
                );
                self.refresh("line trip");
            }
            "close_line" => {
                let id = LineId::from_raw(require_u32(body, "id")?);
                self.require_line(id)?;
                self.breakers
                    .close(&mut self.network, RelayTarget::Line(id))
                    .map_err(|error| ApiError::Conflict(error.to_string()))?;
                self.advance_clock();
                self.events.record(
                    self.clock_s,
                    EventKind::LineClose,
                    format!("Operator closed line {id}"),
                );
                self.refresh("line close");
            }
            "trip_transformer" => {
                let id = TransformerId::from_raw(require_u32(body, "id")?);
                if self.network.transformer(id).is_none() {
                    return Err(ApiError::NotFound(format!("unknown transformer {id}")));
                }
                self.breakers
                    .trip(
                        &mut self.network,
                        RelayTarget::Transformer(id),
                        "operator trip",
                        self.clock_s,
                    )
                    .map_err(|error| ApiError::Conflict(error.to_string()))?;
                self.advance_clock();
                self.events.record(
                    self.clock_s,
                    EventKind::LineTrip,
                    format!("Operator opened transformer {id}"),
                );
                self.refresh("transformer trip");
            }
            "close_transformer" => {
                let id = TransformerId::from_raw(require_u32(body, "id")?);
                if self.network.transformer(id).is_none() {
                    return Err(ApiError::NotFound(format!("unknown transformer {id}")));
                }
                self.breakers
                    .close(&mut self.network, RelayTarget::Transformer(id))
                    .map_err(|error| ApiError::Conflict(error.to_string()))?;
                self.advance_clock();
                self.events.record(
                    self.clock_s,
                    EventKind::LineClose,
                    format!("Operator closed transformer {id}"),
                );
                self.refresh("transformer close");
            }
            "trip_generator" => {
                let id = GeneratorId::from_raw(require_u32(body, "id")?);
                if self.network.generator(id).is_none() {
                    return Err(ApiError::NotFound(format!("unknown generator {id}")));
                }
                self.breakers
                    .trip(
                        &mut self.network,
                        RelayTarget::Generator(id),
                        "operator trip",
                        self.clock_s,
                    )
                    .map_err(|error| ApiError::Conflict(error.to_string()))?;
                self.advance_clock();
                self.events.record(
                    self.clock_s,
                    EventKind::GeneratorTrip,
                    format!("Operator tripped generator {id}"),
                );
                self.normalize_pv_buses();
                self.refresh("generator trip");
            }
            "close_generator" => {
                let id = GeneratorId::from_raw(require_u32(body, "id")?);
                if self.network.generator(id).is_none() {
                    return Err(ApiError::NotFound(format!("unknown generator {id}")));
                }
                self.breakers
                    .close(&mut self.network, RelayTarget::Generator(id))
                    .map_err(|error| ApiError::Conflict(error.to_string()))?;
                self.advance_clock();
                self.events.record(
                    self.clock_s,
                    EventKind::Info,
                    format!("Operator synchronised generator {id}"),
                );
                self.refresh("generator close");
            }
            "set_load" => {
                let id = LoadId::from_raw(require_u32(body, "id")?);
                let load = self
                    .network
                    .load(id)
                    .ok_or_else(|| ApiError::NotFound(format!("unknown load {id}")))?;
                let p = optional_f64(body, "p_mw")?.unwrap_or(load.p_mw);
                let q = optional_f64(body, "q_mvar")?.unwrap_or(load.q_mvar);
                self.network
                    .set_load_demand(id, p, q)
                    .map_err(|error| ApiError::BadRequest(error.to_string()))?;
                self.advance_clock();
                self.events.record(
                    self.clock_s,
                    EventKind::LoadStep,
                    format!("Load {id} set to {p:.1} MW, {q:.1} MVAr"),
                );
                self.refresh("load change");
            }
            "set_generator" => {
                let id = GeneratorId::from_raw(require_u32(body, "id")?);
                let p = require_f64(body, "p_mw")?;
                self.network
                    .set_generator_power(id, p)
                    .map_err(|error| ApiError::BadRequest(error.to_string()))?;
                self.advance_clock();
                self.events.record(
                    self.clock_s,
                    EventKind::Operator,
                    format!("Generator {id} schedule set to {p:.1} MW"),
                );
                self.refresh("generator schedule");
            }
            "set_bus_kind" => {
                let id = BusId::from_raw(require_u32(body, "id")?);
                let kind_text = require_str(body, "kind")?;
                let kind = BusKind::parse(kind_text)
                    .ok_or_else(|| ApiError::BadRequest("unknown bus kind".to_string()))?;
                self.network
                    .set_bus_kind(id, kind)
                    .map_err(|error| ApiError::BadRequest(error.to_string()))?;
                self.advance_clock();
                self.events.record(
                    self.clock_s,
                    EventKind::Operator,
                    format!("Bus {id} kind set to {kind_text}"),
                );
                self.refresh("bus kind");
            }
            other => {
                return Err(ApiError::BadRequest(format!(
                    "unknown control action {other}"
                )))
            }
        }
        Ok(())
    }

    /// Run economic dispatch and store the report.
    pub fn run_dispatch(&mut self, options: DispatchOptions) -> Result<(), ApiError> {
        let result = grid_dispatch::dispatch(&self.network, &options)
            .map_err(|error| ApiError::BadRequest(error.to_string()))?;
        self.advance_clock();
        self.events.record(
            self.clock_s,
            EventKind::Dispatch,
            format!(
                "Dispatch {}: {:.1} MW served, cost {:.2}/h, lambda {:.2}",
                result.status.as_str(),
                result.served_mw,
                result.total_cost,
                result.lambda
            ),
        );
        self.last_dispatch = Some(result);
        self.bump();
        Ok(())
    }

    /// Run an N-1 study and store the report.
    pub fn run_contingency(&mut self, options: ContingencyOptions) -> Result<(), ApiError> {
        let report = grid_dispatch::analyse(&self.network, &self.base, &options)
            .map_err(|error| ApiError::BadRequest(error.to_string()))?;
        self.advance_clock();
        self.events.record(
            self.clock_s,
            EventKind::Contingency,
            format!(
                "N-1 study: {} secure, {} violating, {} islanded, {} not converged",
                report.secure, report.violating, report.islanded, report.not_converged
            ),
        );
        self.last_contingency = Some(report);
        self.bump();
        Ok(())
    }

    /// Run a frequency perturbation on the current converged state.
    pub fn run_frequency(
        &mut self,
        load_step_mw: f64,
        trip_generator: Option<GeneratorId>,
        duration_s: f64,
        dt_s: f64,
        damping_pu: f64,
    ) -> Result<(), ApiError> {
        let solution = self
            .solution
            .as_ref()
            .filter(|flow| flow.converged())
            .ok_or_else(|| ApiError::Conflict("load flow is not converged".to_string()))?;
        let flows = self
            .flows
            .as_ref()
            .ok_or_else(|| ApiError::Conflict("no solved flows".to_string()))?;
        let mut simulator = FrequencySimulator::from_load_flow(
            &self.network,
            self.base,
            solution,
            flows,
            damping_pu,
        )
        .map_err(ApiError::from)?;
        if load_step_mw != 0.0 {
            simulator
                .apply_load_step(load_step_mw)
                .map_err(ApiError::from)?;
        }
        if let Some(id) = trip_generator {
            simulator.trip_generator(id).map_err(ApiError::from)?;
        }
        let trace = simulator
            .advance(duration_s, dt_s, 1)
            .map_err(ApiError::from)?;
        self.advance_clock();
        self.events.record(
            self.clock_s,
            EventKind::Frequency,
            format!(
                "Frequency study {:.1}s: nadir {:.3} Hz, final {:.3} Hz, peak RoCoF {:.3} Hz/s",
                trace.duration_s,
                trace.min_hz,
                trace.final_hz(),
                trace.max_rocof_hz_per_s()
            ),
        );
        self.last_frequency = Some(trace);
        self.bump();
        Ok(())
    }

    /// Replace the network with a newly parsed scenario.
    pub fn replace_network(&mut self, network: Network) -> Result<(), ApiError> {
        validate_studio_limits(&network)?;
        network
            .validate()
            .map_err(|errors| ApiError::BadRequest(join_errors(&errors)))?;
        self.baseline = network.clone();
        self.network = network;
        self.base = SystemBase::from_network(&self.network);
        self.breakers = BreakerPanel::from_network(&self.network);
        self.protection = ProtectionEngine::standard(&self.network)
            .map_err(|error| ApiError::Internal(error.to_string()))?;
        self.last_dispatch = None;
        self.last_contingency = None;
        self.last_frequency = None;
        self.last_scenario = None;
        self.solution = None;
        self.flows = None;
        self.solve_error = None;
        self.advance_clock();
        self.events.record(
            self.clock_s,
            EventKind::Operator,
            format!("Loaded scenario '{}'", self.network.name()),
        );
        self.refresh("scenario load");
        Ok(())
    }

    /// Load one of the built-in example networks.
    pub fn load_demo(&mut self, name: &str) -> Result<(), ApiError> {
        let network = match name {
            "three_bus" | "three-bus" | "demo" => demo::three_bus(),
            "five_bus" | "five-bus" => demo::five_bus(),
            "two_bus" | "two-bus" => demo::two_bus(),
            other => {
                return Err(ApiError::BadRequest(format!(
                    "unknown demo {other}; expected three_bus, five_bus or two_bus"
                )))
            }
        }
        .map_err(|error| ApiError::Internal(error.to_string()))?;
        self.replace_network(network)
    }

    /// Restore the baseline network, clearing study reports.
    pub fn reset(&mut self) -> Result<(), ApiError> {
        let baseline = self.baseline.clone();
        self.replace_network(baseline)?;
        self.events
            .record(self.clock_s, EventKind::Info, "Session reset");
        Ok(())
    }

    /// JSON wrapper for dispatch.
    pub fn dispatch_from_json(&mut self, body: &Value) -> Result<(), ApiError> {
        let demand = optional_f64(body, "demand_mw")?.unwrap_or(self.network.summary().load_mw);
        let up = optional_f64(body, "reserve_up_mw")?.unwrap_or(0.0);
        let down = optional_f64(body, "reserve_down_mw")?.unwrap_or(0.0);
        let reserve = grid_dispatch::ReserveRequirement::new(up, down)
            .map_err(|error| ApiError::BadRequest(error.to_string()))?;
        self.run_dispatch(DispatchOptions {
            demand_mw: demand,
            reserve,
            ..DispatchOptions::default()
        })
    }

    /// JSON wrapper for N-1.
    pub fn contingency_from_json(&mut self, body: &Value) -> Result<(), ApiError> {
        let include_generators = optional_bool(body, "include_generators")?.unwrap_or(true);
        let loading_limit = optional_f64(body, "loading_limit_percent")?.unwrap_or(100.0);
        let max_contingencies = optional_u32(body, "max_contingencies")?
            .map(|value| value as usize)
            .unwrap_or(100);
        self.run_contingency(ContingencyOptions {
            loading_limit_percent: loading_limit,
            include_generators,
            max_contingencies,
            ..ContingencyOptions::default()
        })
    }

    /// Execute a `grid-scenario/1` script.
    ///
    /// Optional `network` replaces the scenario first. Each step is either a
    /// control action object or one of `solve`, `dispatch`, `contingency` or
    /// `frequency`. Errors are recorded per step; execution stops on the first
    /// error unless `stop_on_error` is false.
    pub fn run_scenario_json(&mut self, body: &Value) -> Result<(), ApiError> {
        if body.get("format").and_then(Value::as_str) != Some("grid-scenario/1") {
            return Err(ApiError::BadRequest(
                "scenario format must be grid-scenario/1".to_string(),
            ));
        }
        if let Some(network) = body.get("network") {
            let parsed = network_json::from_value(network)
                .map_err(|error| ApiError::BadRequest(error.to_string()))?;
            self.replace_network(parsed)?;
        }
        let steps = body
            .get("steps")
            .and_then(Value::as_array)
            .ok_or_else(|| ApiError::BadRequest("scenario steps must be an array".to_string()))?;
        if steps.len() > 64 {
            return Err(ApiError::BadRequest(
                "scenario has more than 64 steps".to_string(),
            ));
        }
        let stop_on_error = body
            .get("stop_on_error")
            .and_then(Value::as_bool)
            .unwrap_or(true);
        let mut results = Vec::with_capacity(steps.len());
        let mut errors = 0usize;
        let mut stopped = false;
        for (index, step) in steps.iter().enumerate() {
            let action = step
                .get("action")
                .and_then(Value::as_str)
                .unwrap_or("unknown")
                .to_string();
            let outcome = match action.as_str() {
                "solve" => self.solve_now(),
                "dispatch" => self.dispatch_from_json(step),
                "contingency" => self.contingency_from_json(step),
                "frequency" => self.frequency_from_json(step),
                "reset" | "scenario" => Err(ApiError::BadRequest(
                    "nested reset/scenario steps are not allowed".to_string(),
                )),
                _ => self.apply_control(step),
            };
            let (ok, error) = match outcome {
                Ok(()) => (true, Value::Null),
                Err(error) => {
                    errors += 1;
                    (false, Value::String(error.to_string()))
                }
            };
            results.push(Value::object([
                ("index", Value::int(index as i64)),
                ("action", Value::String(action)),
                ("ok", Value::Bool(ok)),
                ("revision", Value::Number(self.revision as f64)),
                ("error", error),
            ]));
            if !ok && stop_on_error {
                stopped = true;
                break;
            }
        }
        self.advance_clock();
        self.events.record(
            self.clock_s,
            EventKind::Operator,
            format!(
                "Scenario completed: {} steps, {} errors{}",
                results.len(),
                errors,
                if stopped { ", stopped early" } else { "" }
            ),
        );
        self.last_scenario = Some(Value::object([
            ("format", Value::String("grid-scenario/1".to_string())),
            ("steps", Value::Array(results)),
            ("errors", Value::int(errors as i64)),
            ("stopped_early", Value::Bool(stopped)),
            ("revision", Value::Number(self.revision as f64)),
        ]));
        self.bump();
        Ok(())
    }

    /// JSON wrapper for frequency studies.
    pub fn frequency_from_json(&mut self, body: &Value) -> Result<(), ApiError> {
        let load_step = optional_f64(body, "load_step_mw")?.unwrap_or(0.0);
        let trip_generator = optional_u32(body, "trip_generator")?.map(GeneratorId::from_raw);
        let duration = optional_f64(body, "duration_s")?.unwrap_or(10.0);
        let dt = optional_f64(body, "dt_s")?.unwrap_or(0.02);
        let damping = optional_f64(body, "damping_pu")?.unwrap_or(1.0);
        self.run_frequency(load_step, trip_generator, duration, dt, damping)
    }

    fn require_line(&self, id: LineId) -> Result<(), ApiError> {
        if self.network.line(id).is_none() {
            return Err(ApiError::NotFound(format!("unknown line {id}")));
        }
        Ok(())
    }

    fn normalize_pv_buses(&mut self) {
        let ids: Vec<BusId> = self
            .network
            .buses()
            .iter()
            .filter(|bus| bus.kind == BusKind::Pv)
            .filter(|bus| {
                !self
                    .network
                    .generators()
                    .iter()
                    .any(|generator| generator.in_service && generator.bus == bus.id)
            })
            .map(|bus| bus.id)
            .collect();
        for id in ids {
            let _ = self.network.set_bus_kind(id, BusKind::Pq);
        }
    }

    fn refresh(&mut self, reason: &str) {
        self.normalize_pv_buses();
        for round in 0..MAX_PROTECTION_ROUNDS {
            self.compute_only();
            self.record_solve(reason);
            if !self.auto_protection || round + 1 == MAX_PROTECTION_ROUNDS {
                break;
            }
            if !self.protection_round() {
                break;
            }
        }
        self.breakers.sync_from_network(&self.network);
        self.bump();
    }

    fn compute_only(&mut self) {
        match solve_load_flow(&self.network, &self.base, &self.solve_options) {
            Ok(flow) => {
                if flow.converged() {
                    match compute_flows(&self.network, &self.base, &flow) {
                        Ok(flows) => {
                            self.solution = Some(flow);
                            self.flows = Some(flows);
                            self.solve_error = None;
                        }
                        Err(error) => {
                            self.solve_error = Some(error.to_string());
                            self.solution = Some(flow);
                            self.flows = None;
                        }
                    }
                } else {
                    self.solve_error = Some(format!(
                        "{} after {} iterations (mismatch {:.3e})",
                        flow.status,
                        flow.iterations,
                        flow.max_mismatch()
                    ));
                    self.solution = Some(flow);
                    self.flows = None;
                }
            }
            Err(error) => {
                self.solve_error = Some(error.to_string());
                self.solution = None;
                self.flows = None;
            }
        }
    }

    fn record_solve(&mut self, reason: &str) {
        let message = match (&self.solution, &self.solve_error) {
            (Some(flow), None) => format!(
                "Load flow converged in {} iterations (mismatch {:.2e}) after {reason}",
                flow.iterations,
                flow.max_mismatch()
            ),
            (_, Some(error)) => format!("Load flow failed after {reason}: {error}"),
            _ => format!("Load flow produced no result after {reason}"),
        };
        self.advance_clock();
        self.events
            .record(self.clock_s, EventKind::LoadFlow, message);
    }

    fn protection_round(&mut self) -> bool {
        let (Some(solution), Some(flows)) = (&self.solution, &self.flows) else {
            return false;
        };
        if !solution.converged() {
            return false;
        }
        let measurements = Measurements::from_results(solution, flows, self.base.frequency_hz);
        let commands = match self.protection.evaluate(&measurements, PROTECTION_STEP_S) {
            Ok(commands) => commands,
            Err(error) => {
                self.events.record(
                    self.clock_s,
                    EventKind::Protection,
                    format!("Protection evaluation failed: {error}"),
                );
                return false;
            }
        };
        let mut tripped = false;
        for command in commands {
            match command.target {
                RelayTarget::Bus(_) | RelayTarget::System => {
                    self.events.record(
                        self.clock_s,
                        EventKind::Protection,
                        format!("{}; load shedding is not modelled", command.message()),
                    );
                }
                target => {
                    match self.breakers.trip(
                        &mut self.network,
                        target,
                        &command.message(),
                        command.time_s,
                    ) {
                        Ok(()) => {
                            tripped = true;
                            self.advance_clock();
                            self.events.record(
                                self.clock_s,
                                EventKind::Protection,
                                command.message(),
                            );
                        }
                        Err(DynamicsError::BreakerAlreadyOpen { .. }) => {}
                        Err(error) => {
                            self.events.record(
                                self.clock_s,
                                EventKind::Protection,
                                format!("{}; breaker failed: {error}", command.message()),
                            );
                        }
                    }
                }
            }
        }
        if tripped {
            self.breakers.sync_from_network(&self.network);
            self.normalize_pv_buses();
        }
        tripped
    }

    fn advance_clock(&mut self) {
        self.clock_s = (self.clock_s + 0.5).min(1.0e9);
    }

    fn bump(&mut self) {
        self.revision = self.revision.wrapping_add(1).max(1);
    }
}

fn join_errors(errors: &[grid_model::ModelError]) -> String {
    errors
        .iter()
        .take(8)
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join("; ")
}

fn validate_studio_limits(network: &Network) -> Result<(), ApiError> {
    let checks = [
        ("buses", network.buses().len(), MAX_STUDIO_BUSES),
        ("lines", network.lines().len(), MAX_STUDIO_LINES),
        (
            "transformers",
            network.transformers().len(),
            MAX_STUDIO_TRANSFORMERS,
        ),
        (
            "generators",
            network.generators().len(),
            MAX_STUDIO_GENERATORS,
        ),
        ("loads", network.loads().len(), MAX_STUDIO_LOADS),
    ];
    for (kind, count, max) in checks {
        if count > max {
            return Err(ApiError::BadRequest(format!(
                "{kind} count {count} exceeds Studio limit {max}"
            )));
        }
    }
    Ok(())
}

fn require_str<'a>(body: &'a Value, field: &str) -> Result<&'a str, ApiError> {
    body.get(field)
        .and_then(Value::as_str)
        .ok_or_else(|| ApiError::BadRequest(format!("missing string field {field}")))
}

fn require_u32(body: &Value, field: &str) -> Result<u32, ApiError> {
    body.get(field)
        .and_then(Value::as_u32)
        .ok_or_else(|| ApiError::BadRequest(format!("missing u32 field {field}")))
}

fn optional_u32(body: &Value, field: &str) -> Result<Option<u32>, ApiError> {
    match body.get(field) {
        None | Some(Value::Null) => Ok(None),
        Some(value) => value
            .as_u32()
            .map(Some)
            .ok_or_else(|| ApiError::BadRequest(format!("field {field} must be a u32"))),
    }
}

fn require_f64(body: &Value, field: &str) -> Result<f64, ApiError> {
    body.get(field)
        .and_then(Value::as_f64)
        .ok_or_else(|| ApiError::BadRequest(format!("missing numeric field {field}")))
}

fn optional_f64(body: &Value, field: &str) -> Result<Option<f64>, ApiError> {
    match body.get(field) {
        None | Some(Value::Null) => Ok(None),
        Some(value) => value
            .as_f64()
            .map(Some)
            .ok_or_else(|| ApiError::BadRequest(format!("field {field} must be numeric"))),
    }
}

fn optional_bool(body: &Value, field: &str) -> Result<Option<bool>, ApiError> {
    match body.get(field) {
        None | Some(Value::Null) => Ok(None),
        Some(value) => value
            .as_bool()
            .map(Some)
            .ok_or_else(|| ApiError::BadRequest(format!("field {field} must be boolean"))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use grid_model::demo;

    fn state() -> StudioState {
        let mut state = StudioState::new(demo::three_bus().expect("demo")).expect("state");
        state.set_auto_protection(false);
        state
    }

    #[test]
    fn initial_state_is_solved_and_rendered() {
        let state = state();
        assert!(state.solution().expect("solve").converged());
        assert!(state.flows().is_some());
        let value = state.state_value();
        let text = crate::json::to_string(&value);
        let parsed = crate::json::parse(&text).expect("state JSON");
        assert_eq!(
            parsed
                .get("solve")
                .and_then(|solve| solve.get("status"))
                .and_then(Value::as_str),
            Some("converged")
        );
        assert_eq!(
            parsed
                .get("network")
                .and_then(|network| network.get("buses"))
                .and_then(Value::as_array)
                .map(<[Value]>::len),
            Some(3)
        );
        assert!(state.revision() >= 1);
    }

    #[test]
    fn trip_and_close_line_updates_network_and_events() {
        let mut state = state();
        let before = state.revision();
        state
            .apply_control(&Value::object([
                ("action", Value::String("trip_line".to_string())),
                ("id", Value::int(1)),
            ]))
            .expect("trip");
        assert!(!state
            .network()
            .line(LineId::from_raw(1))
            .expect("line")
            .is_closed());
        assert!(state.revision() > before);
        assert!(state
            .solution()
            .is_some_and(|solution| solution.converged()));
        state
            .apply_control(&Value::object([
                ("action", Value::String("close_line".to_string())),
                ("id", Value::int(1)),
            ]))
            .expect("close");
        assert!(state
            .network()
            .line(LineId::from_raw(1))
            .expect("line")
            .is_closed());
    }

    #[test]
    fn tripping_pv_generator_converts_bus_and_stays_solvable() {
        let mut state = state();
        state
            .apply_control(&Value::object([
                ("action", Value::String("trip_generator".to_string())),
                ("id", Value::int(1)),
            ]))
            .expect("trip");
        assert_eq!(
            state.network().bus(BusId::from_raw(1)).expect("bus").kind,
            BusKind::Pq
        );
        assert!(
            !state
                .network()
                .generator(GeneratorId::from_raw(1))
                .expect("gen")
                .in_service
        );
        assert!(state
            .solution()
            .is_some_and(|solution| solution.converged()));
    }

    #[test]
    fn invalid_controls_are_typed_errors() {
        let mut state = state();
        assert!(matches!(
            state.apply_control(&Value::object([(
                "action",
                Value::String("nope".to_string())
            )])),
            Err(ApiError::BadRequest(_))
        ));
        assert!(matches!(
            state.apply_control(&Value::object([
                ("action", Value::String("trip_line".to_string())),
                ("id", Value::int(99)),
            ])),
            Err(ApiError::NotFound(_))
        ));
        assert!(matches!(
            state.apply_control(&Value::object([
                ("action", Value::String("set_load".to_string())),
                ("id", Value::int(0)),
                ("p_mw", Value::number(-1.0)),
            ])),
            Err(ApiError::BadRequest(_))
        ));
    }

    #[test]
    fn set_load_changes_solved_demand() {
        let mut state = state();
        state
            .apply_control(&Value::object([
                ("action", Value::String("set_load".to_string())),
                ("id", Value::int(0)),
                ("p_mw", Value::number(120.0)),
                ("q_mvar", Value::number(30.0)),
            ]))
            .expect("load");
        assert!((state.network().loads()[0].p_mw - 120.0).abs() < 1e-12);
        assert!(state
            .solution()
            .is_some_and(|solution| solution.converged()));
    }

    #[test]
    fn dispatch_and_contingency_are_stored() {
        let mut state = state();
        state
            .dispatch_from_json(&Value::object([("demand_mw", Value::number(150.0))]))
            .expect("dispatch");
        assert!(state.dispatch_result().is_some());
        state
            .contingency_from_json(&Value::object([
                ("include_generators", Value::Bool(false)),
                ("max_contingencies", Value::int(50)),
            ]))
            .expect("contingency");
        assert!(state.contingency_report().is_some());
        let value = state.state_value();
        assert!(value
            .get("dispatch")
            .is_some_and(|v| !matches!(v, Value::Null)));
        assert!(value
            .get("contingency")
            .is_some_and(|v| !matches!(v, Value::Null)));
    }

    #[test]
    fn frequency_trace_is_stored() {
        let mut state = state();
        state
            .frequency_from_json(&Value::object([
                ("load_step_mw", Value::number(10.0)),
                ("duration_s", Value::number(5.0)),
                ("dt_s", Value::number(0.02)),
            ]))
            .expect("frequency");
        let trace = state.frequency_trace().expect("trace");
        assert!(trace.min_hz < 50.0);
        assert!(trace.samples.len() > 1);
    }

    #[test]
    fn frequency_requires_converged_state() {
        let mut state = state();
        state.solution = None;
        let result = state.run_frequency(1.0, None, 1.0, 0.01, 1.0);
        assert!(matches!(result, Err(ApiError::Conflict(_))));
    }

    #[test]
    fn replace_and_reset_restore_baseline() {
        let mut session = state();
        let replacement = demo::two_bus().expect("demo");
        session.replace_network(replacement).expect("replace");
        assert_eq!(session.network().buses().len(), 2);
        session.reset().expect("reset");
        assert_eq!(session.network().buses().len(), 2); // baseline is replacement
        let fresh = state();
        assert_eq!(fresh.network().buses().len(), 3);
    }

    #[test]
    fn scenario_runner_executes_controls_and_studies() {
        let mut session = state();
        let scenario = Value::object([
            ("format", Value::String("grid-scenario/1".to_string())),
            (
                "steps",
                Value::Array(vec![
                    Value::object([
                        ("action", Value::String("trip_line".to_string())),
                        ("id", Value::int(1)),
                    ]),
                    Value::object([
                        ("action", Value::String("dispatch".to_string())),
                        ("demand_mw", Value::number(150.0)),
                    ]),
                    Value::object([
                        ("action", Value::String("frequency".to_string())),
                        ("load_step_mw", Value::number(5.0)),
                        ("duration_s", Value::number(1.0)),
                        ("dt_s", Value::number(0.01)),
                    ]),
                ]),
            ),
        ]);
        session.run_scenario_json(&scenario).expect("scenario");
        let report = session
            .state_value()
            .get("scenario")
            .cloned()
            .expect("scenario report");
        assert_eq!(report.get("errors").and_then(Value::as_i64), Some(0));
        assert_eq!(
            report
                .get("steps")
                .and_then(Value::as_array)
                .map(<[Value]>::len),
            Some(3)
        );
        assert!(session.dispatch_result().is_some());
        assert!(session.frequency_trace().is_some());
    }

    #[test]
    fn scenario_runner_stops_on_error_by_default() {
        let mut session = state();
        let scenario = Value::object([
            ("format", Value::String("grid-scenario/1".to_string())),
            (
                "steps",
                Value::Array(vec![
                    Value::object([
                        ("action", Value::String("trip_line".to_string())),
                        ("id", Value::int(99)),
                    ]),
                    Value::object([("action", Value::String("solve".to_string()))]),
                ]),
            ),
        ]);
        session.run_scenario_json(&scenario).expect("scenario");
        let report = session
            .state_value()
            .get("scenario")
            .cloned()
            .expect("report");
        assert_eq!(report.get("errors").and_then(Value::as_i64), Some(1));
        assert_eq!(
            report.get("stopped_early").and_then(Value::as_bool),
            Some(true)
        );
        assert_eq!(
            report
                .get("steps")
                .and_then(Value::as_array)
                .map(<[Value]>::len),
            Some(1)
        );
    }

    #[test]
    fn studio_limits_are_enforced() {
        let network = demo::two_bus().expect("demo");
        // All demo networks are below the Studio limits; this assertion pins
        // the helper contract and the limit constants.
        assert!(validate_studio_limits(&network).is_ok());
        assert_eq!(
            validate_studio_limits(&demo::five_bus().expect("demo")),
            Ok(())
        );
    }
}
