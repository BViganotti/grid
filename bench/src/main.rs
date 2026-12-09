//! Grid benchmark runner. Not part of the product UI.

use std::path::Path;

use grid_bench::{environment_line, print_results, run_all};
use grid_model::demo;
use grid_studio::json::{self, Value};
use grid_studio::network_json;

fn scenario(network: Value, steps: Vec<Value>, stop_on_error: bool) -> Value {
    Value::object([
        ("format", Value::String("grid-scenario/1".to_string())),
        ("network", network),
        ("stop_on_error", Value::Bool(stop_on_error)),
        ("steps", Value::Array(steps)),
    ])
}

fn write_examples(directory: &str) -> Result<(), String> {
    let root = Path::new(directory);
    std::fs::create_dir_all(root).map_err(|error| error.to_string())?;
    let three = demo::three_bus().map_err(|error| error.to_string())?;
    let five = demo::five_bus().map_err(|error| error.to_string())?;
    let two = demo::two_bus().map_err(|error| error.to_string())?;
    let three_value = network_json::to_value(&three);
    let networks = [
        ("three_bus.json", &three),
        ("five_bus.json", &five),
        ("two_bus.json", &two),
    ];
    for (name, network) in networks {
        let text = json::to_string_pretty(&network_json::to_value(network));
        std::fs::write(root.join(name), format!("{text}\n")).map_err(|error| error.to_string())?;
    }
    let trip = scenario(
        three_value.clone(),
        vec![
            Value::object([
                ("action", Value::String("trip_line".to_string())),
                ("id", Value::int(1)),
            ]),
            Value::object([
                ("action", Value::String("dispatch".to_string())),
                ("demand_mw", Value::number(150.0)),
                ("reserve_up_mw", Value::number(50.0)),
                ("reserve_down_mw", Value::number(20.0)),
            ]),
            Value::object([
                ("action", Value::String("frequency".to_string())),
                ("load_step_mw", Value::number(20.0)),
                ("trip_generator", Value::int(1)),
                ("duration_s", Value::number(20.0)),
                ("dt_s", Value::number(0.02)),
            ]),
            Value::object([
                ("action", Value::String("contingency".to_string())),
                ("include_generators", Value::Bool(true)),
                ("max_contingencies", Value::int(50)),
            ]),
        ],
        true,
    );
    let blackout = scenario(
        three_value,
        vec![
            Value::object([
                ("action", Value::String("trip_line".to_string())),
                ("id", Value::int(0)),
            ]),
            Value::object([
                ("action", Value::String("trip_line".to_string())),
                ("id", Value::int(2)),
            ]),
            Value::object([("action", Value::String("solve".to_string()))]),
        ],
        false,
    );
    for (name, value) in [
        ("scenario_trip_frequency.json", trip),
        ("scenario_islanding.json", blackout),
    ] {
        let text = json::to_string_pretty(&value);
        std::fs::write(root.join(name), format!("{text}\n")).map_err(|error| error.to_string())?;
    }
    Ok(())
}

fn main() {
    if std::env::args().nth(1).as_deref() == Some("--write-examples") {
        let directory = std::env::args()
            .nth(2)
            .unwrap_or_else(|| "examples".to_string());
        match write_examples(&directory) {
            Ok(()) => {
                println!("wrote example networks and scenarios to {directory}");
                return;
            }
            Err(error) => {
                eprintln!("could not write examples: {error}");
                std::process::exit(1);
            }
        }
    }
    println!("Grid benchmarks — {}", environment_line());
    match run_all() {
        Ok(results) => {
            print_results(&results);
            println!("Note: wall-clock measurements only; no synthetic scores.");
        }
        Err(error) => {
            eprintln!("benchmark setup failed: {error}");
            std::process::exit(1);
        }
    }
}
