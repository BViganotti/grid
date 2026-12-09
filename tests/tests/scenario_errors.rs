//! Scenario script failure semantics: errors are recorded, never converted to
//! success; optional continuation is explicit.

use grid_model::demo;
use grid_studio::json::Value;
use grid_studio::{ApiError, StudioState};

fn state() -> StudioState {
    let mut state = StudioState::new(demo::three_bus().expect("demo")).expect("state");
    state.set_auto_protection(false);
    state
}

fn step(action: &str, extra: Option<(&str, Value)>) -> Value {
    let mut entries = vec![("action".to_string(), Value::String(action.to_string()))];
    if let Some((key, value)) = extra {
        entries.push((key.to_string(), value));
    }
    Value::Object(entries)
}

fn scenario(steps: Vec<Value>, stop_on_error: bool) -> Value {
    Value::object([
        ("format", Value::String("grid-scenario/1".to_string())),
        ("stop_on_error", Value::Bool(stop_on_error)),
        ("steps", Value::Array(steps)),
    ])
}

#[test]
fn failed_step_is_recorded_and_can_continue() {
    let mut state = state();
    let report = scenario(
        vec![
            step("trip_line", Some(("id", Value::int(99)))),
            step("solve", None),
        ],
        false,
    );
    state.run_scenario_json(&report).expect("scenario command");
    let value = state.state_value();
    let scenario = value.get("scenario").expect("report");
    assert_eq!(scenario.get("errors").and_then(Value::as_i64), Some(1));
    assert_eq!(
        scenario.get("stopped_early").and_then(Value::as_bool),
        Some(false)
    );
    let steps = scenario
        .get("steps")
        .and_then(Value::as_array)
        .expect("steps");
    assert_eq!(steps.len(), 2);
    assert_eq!(steps[0].get("ok").and_then(Value::as_bool), Some(false));
    assert!(steps[0].get("error").and_then(Value::as_str).is_some());
    assert_eq!(steps[1].get("ok").and_then(Value::as_bool), Some(true));
}

#[test]
fn default_stop_on_error_stops_after_first_failure() {
    let mut state = state();
    let report = scenario(
        vec![
            step("trip_line", Some(("id", Value::int(99)))),
            step("solve", None),
        ],
        true,
    );
    state.run_scenario_json(&report).expect("scenario command");
    let value = state.state_value();
    let scenario = value.get("scenario").expect("report");
    assert_eq!(scenario.get("errors").and_then(Value::as_i64), Some(1));
    assert_eq!(
        scenario.get("stopped_early").and_then(Value::as_bool),
        Some(true)
    );
    assert_eq!(
        scenario
            .get("steps")
            .and_then(Value::as_array)
            .map(<[Value]>::len),
        Some(1)
    );
}

#[test]
fn script_shape_and_nesting_are_validated() {
    let mut state = state();
    let missing_format = Value::object([("steps", Value::Array(vec![step("solve", None)]))]);
    assert!(matches!(
        state.run_scenario_json(&missing_format),
        Err(ApiError::BadRequest(_))
    ));
    let too_many = scenario(vec![step("solve", None); 65], true);
    assert!(matches!(
        state.run_scenario_json(&too_many),
        Err(ApiError::BadRequest(_))
    ));
    let nested = scenario(vec![step("reset", None)], true);
    state.run_scenario_json(&nested).expect("command accepted");
    let value = state.state_value();
    let scenario = value.get("scenario").expect("report");
    assert_eq!(scenario.get("errors").and_then(Value::as_i64), Some(1));
    assert!(scenario
        .get("steps")
        .and_then(Value::as_array)
        .and_then(|steps| steps.first())
        .and_then(|step| step.get("error"))
        .and_then(Value::as_str)
        .is_some_and(|message| message.contains("nested")));
}
