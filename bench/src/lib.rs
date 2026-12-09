//! Standard-library benchmarks for Grid.
//!
//! Every number is wall-clock measured with `std::time::Instant`. Nothing is
//! estimated. The harness is intentionally small and deterministic.

use std::hint::black_box;
use std::time::{Duration, Instant};

use grid_dispatch::{analyse, dispatch, ContingencyOptions, DispatchOptions};
use grid_dynamics::FrequencySimulator;
use grid_model::bus::{Bus, BusKind};
use grid_model::generator::{CostCurve, Generator};
use grid_model::line::Line;
use grid_model::load::Load;
use grid_model::{BusId, GeneratorId, LineId, LoadId, Network};
use grid_solver::{
    compute_flows, solve as solve_linear, solve_load_flow, LoadFlowOptions, Matrix, SystemBase,
};
use grid_studio::network_json;

/// One measured benchmark.
#[derive(Clone, Debug)]
pub struct BenchResult {
    /// Human-readable name.
    pub name: String,
    /// Measured iterations.
    pub iterations: usize,
    /// Total wall time.
    pub total: Duration,
    /// Work performed per iteration (for context).
    pub unit: String,
}

impl BenchResult {
    /// Mean duration per iteration.
    pub fn per_iteration(&self) -> Duration {
        self.total / self.iterations.max(1) as u32
    }

    /// Operations per second.
    pub fn throughput(&self) -> f64 {
        let seconds = self.total.as_secs_f64();
        if seconds > 0.0 {
            self.iterations as f64 / seconds
        } else {
            f64::INFINITY
        }
    }
}

/// Measure a closure after warm-up.
pub fn measure<F>(name: &str, unit: &str, iterations: usize, mut work: F) -> BenchResult
where
    F: FnMut(),
{
    for _ in 0..2 {
        work();
    }
    let started = Instant::now();
    for _ in 0..iterations {
        work();
    }
    let total = started.elapsed();
    BenchResult {
        name: name.to_string(),
        iterations,
        total,
        unit: unit.to_string(),
    }
}

/// Format a duration with an appropriate unit.
pub fn format_duration(duration: Duration) -> String {
    let nanos = duration.as_nanos();
    if nanos < 1_000 {
        format!("{nanos} ns")
    } else if nanos < 1_000_000 {
        format!("{:.2} µs", nanos as f64 / 1_000.0)
    } else if nanos < 1_000_000_000 {
        format!("{:.2} ms", nanos as f64 / 1_000_000.0)
    } else {
        format!("{:.3} s", nanos as f64 / 1_000_000_000.0)
    }
}

/// Print a result table.
pub fn print_results(results: &[BenchResult]) {
    println!(
        "{:<34} {:>9} {:>12} {:>12} {:>14}",
        "benchmark", "iters", "total", "per-op", "throughput"
    );
    for result in results {
        println!(
            "{:<34} {:>9} {:>12} {:>12} {:>10.0} {}/s",
            result.name,
            result.iterations,
            format_duration(result.total),
            format_duration(result.per_iteration()),
            result.throughput(),
            result.unit
        );
    }
}

/// Build a radial 230 kV network with `buses` buses and one generator.
pub fn chain_network(buses: usize) -> Result<Network, String> {
    if !(2..=80).contains(&buses) {
        return Err("chain size must be 2..=80".to_string());
    }
    let mut network = Network::new(format!("Bench chain {buses}"))
        .map_err(|error| error.to_string())?
        .with_base_mva(100.0)
        .map_err(|error| error.to_string())?;
    for index in 0..buses {
        network
            .add_bus(
                Bus::new(
                    BusId::from_raw(index as u32),
                    format!("B{index}"),
                    230.0,
                    if index == 0 {
                        BusKind::Slack
                    } else {
                        BusKind::Pq
                    },
                )
                .map_err(|error| error.to_string())?,
            )
            .map_err(|error| error.to_string())?;
    }
    for index in 1..buses {
        network
            .add_line(
                Line::new(
                    LineId::from_raw((index - 1) as u32),
                    format!("L{}", index - 1),
                    BusId::from_raw((index - 1) as u32),
                    BusId::from_raw(index as u32),
                    0.5,
                    8.0,
                )
                .map_err(|error| error.to_string())?
                .with_rating(300.0)
                .map_err(|error| error.to_string())?,
            )
            .map_err(|error| error.to_string())?;
        network
            .add_load(
                Load::new(
                    LoadId::from_raw((index - 1) as u32),
                    format!("D{}", index - 1),
                    BusId::from_raw(index as u32),
                    10.0,
                    3.0,
                )
                .map_err(|error| error.to_string())?,
            )
            .map_err(|error| error.to_string())?;
    }
    network
        .add_generator(
            Generator::new(
                GeneratorId::from_raw(0),
                "Slack",
                BusId::from_raw(0),
                0.0,
                1_000.0,
            )
            .map_err(|error| error.to_string())?
            .with_q_limits(-1_000.0, 1_000.0)
            .map_err(|error| error.to_string())?
            .with_rating(1_100.0)
            .map_err(|error| error.to_string())?
            .with_dynamics(5.0, 5.0, 2.0)
            .map_err(|error| error.to_string())?
            .with_cost(CostCurve::new(100.0, 20.0, 0.005).map_err(|error| error.to_string())?)
            .map_err(|error| error.to_string())?,
        )
        .map_err(|error| error.to_string())?;
    network.validate().map_err(|errors| {
        errors
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join("; ")
    })?;
    Ok(network)
}

/// Build a dispatch test fleet with `units` generators on one bus.
pub fn dispatch_network(units: usize) -> Result<Network, String> {
    if !(1..=100).contains(&units) {
        return Err("unit count must be 1..=100".to_string());
    }
    let mut network =
        Network::new(format!("Bench dispatch {units}")).map_err(|error| error.to_string())?;
    network
        .add_bus(
            Bus::new(BusId::from_raw(0), "Bus", 110.0, BusKind::Slack)
                .map_err(|error| error.to_string())?,
        )
        .map_err(|error| error.to_string())?;
    for index in 0..units {
        network
            .add_generator(
                Generator::new(
                    GeneratorId::from_raw(index as u32),
                    format!("G{index}"),
                    BusId::from_raw(0),
                    10.0,
                    100.0,
                )
                .map_err(|error| error.to_string())?
                .with_cost(
                    CostCurve::new(0.0, 10.0 + index as f64, 0.01 + index as f64 * 1.0e-4)
                        .map_err(|error| error.to_string())?,
                )
                .map_err(|error| error.to_string())?,
            )
            .map_err(|error| error.to_string())?;
    }
    Ok(network)
}

/// Create a diagonally dominant dense matrix with the given dimension.
pub fn dense_matrix(dimension: usize) -> Result<Matrix, String> {
    let mut matrix = Matrix::zeros(dimension, dimension).map_err(|error| error.to_string())?;
    let mut state = 0x1234_5678_9abc_def0u64;
    for row in 0..dimension {
        let mut row_sum = 0.0;
        for column in 0..dimension {
            if row == column {
                continue;
            }
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            let value = ((state >> 11) as f64 / (1u64 << 53) as f64) - 0.5;
            matrix
                .set(row, column, value)
                .map_err(|error| error.to_string())?;
            row_sum += value.abs();
        }
        matrix
            .set(row, row, row_sum + 1.0)
            .map_err(|error| error.to_string())?;
    }
    Ok(matrix)
}

/// Run the full benchmark suite.
pub fn run_all() -> Result<Vec<BenchResult>, String> {
    let mut results = Vec::new();
    let three = grid_model::demo::three_bus().map_err(|error| error.to_string())?;
    let five = grid_model::demo::five_bus().map_err(|error| error.to_string())?;
    let chain10 = chain_network(10)?;
    let chain30 = chain_network(30)?;
    let dispatch_fleet = dispatch_network(20)?;
    let options = LoadFlowOptions::default();
    let serialized_three = network_json::to_string(&three);

    results.push(measure(
        "json network round-trip 3-bus",
        "roundtrips",
        2_000,
        || {
            let _ = network_json::parse_str(black_box(&serialized_three));
        },
    ));

    for (label, network) in [
        ("3-bus", &three),
        ("5-bus", &five),
        ("10-bus", &chain10),
        ("30-bus", &chain30),
    ] {
        let base = SystemBase::from_network(network);
        let iterations = if network.buses().len() >= 30 {
            200
        } else {
            1_000
        };
        results.push(measure(
            &format!("newton load flow {label}"),
            "solves",
            iterations,
            || {
                let flow = solve_load_flow(black_box(network), &base, &options).expect("solve");
                black_box(flow.converged());
            },
        ));
    }

    {
        let base = SystemBase::from_network(&five);
        let flow = solve_load_flow(&five, &base, &options).expect("solve");
        results.push(measure("branch flows 5-bus", "flow sets", 5_000, || {
            black_box(compute_flows(black_box(&five), &base, black_box(&flow)).expect("flows"));
        }));
    }

    for dimension in [32usize, 64, 96] {
        let matrix = dense_matrix(dimension)?;
        let rhs: Vec<f64> = (0..dimension).map(|index| index as f64 + 1.0).collect();
        let iterations = if dimension >= 96 { 100 } else { 400 };
        results.push(measure(
            &format!("dense LU solve {dimension}x{dimension}"),
            "solves",
            iterations,
            || {
                let solution = solve_linear(black_box(&matrix), black_box(&rhs)).expect("lu");
                black_box(solution);
            },
        ));
    }

    {
        let base = SystemBase::from_network(&chain10);
        results.push(measure("N-1 study 10-bus", "studies", 20, || {
            let report = analyse(
                black_box(&chain10),
                &base,
                &ContingencyOptions {
                    include_generators: false,
                    max_contingencies: 50,
                    ..ContingencyOptions::default()
                },
            )
            .expect("n1");
            black_box(report.results.len());
        }));
    }

    results.push(measure(
        "economic dispatch 20 units",
        "dispatches",
        2_000,
        || {
            let result = dispatch(
                black_box(&dispatch_fleet),
                &DispatchOptions {
                    demand_mw: 800.0,
                    ..DispatchOptions::default()
                },
            )
            .expect("dispatch");
            black_box(result.served_mw);
        },
    ));

    {
        let base = SystemBase::from_network(&three);
        let flow = solve_load_flow(&three, &base, &options).expect("solve");
        let flows = compute_flows(&three, &base, &flow).expect("flows");
        results.push(measure("frequency 60 s RK4", "simulations", 50, || {
            let mut simulator =
                FrequencySimulator::from_load_flow(&three, base, &flow, &flows, 1.0)
                    .expect("simulator");
            simulator.apply_load_step(10.0).expect("step");
            let trace = simulator.advance(60.0, 0.02, 10).expect("trace");
            black_box(trace.final_hz());
        }));
    }

    Ok(results)
}

/// Environment line printed before results.
pub fn environment_line() -> String {
    let parallelism = std::thread::available_parallelism()
        .map(|value| value.get())
        .unwrap_or(1);
    format!(
        "{} {} · {} logical CPUs · std-only",
        std::env::consts::OS,
        std::env::consts::ARCH,
        parallelism
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generated_benchmark_networks_are_valid() {
        for network in [
            chain_network(5).expect("chain"),
            chain_network(30).expect("chain"),
            dispatch_network(10).expect("dispatch"),
        ] {
            assert!(network.validate().is_ok());
            assert!(network.topology().is_connected());
        }
    }

    #[test]
    fn dense_matrix_is_diagonally_dominant_and_solvable() {
        let matrix = dense_matrix(16).expect("matrix");
        for row in 0..16 {
            let diagonal = matrix.get(row, row).expect("diagonal");
            let off: f64 = (0..16)
                .filter(|column| *column != row)
                .map(|column| matrix.get(row, column).expect("entry").abs())
                .sum();
            assert!(diagonal > off);
        }
        let rhs = vec![1.0; 16];
        assert!(solve_linear(&matrix, &rhs).is_ok());
    }

    #[test]
    fn benchmark_result_arithmetic_is_exact() {
        let synthetic = BenchResult {
            name: "synthetic".to_string(),
            iterations: 10,
            total: Duration::from_millis(20),
            unit: "ops".to_string(),
        };
        assert_eq!(synthetic.per_iteration(), Duration::from_millis(2));
        assert!((synthetic.throughput() - 500.0).abs() < 1e-6);
        assert_eq!(format_duration(Duration::from_nanos(500)), "500 ns");
        let measured = measure("tiny", "ops", 10, || {
            black_box(1u64);
        });
        assert_eq!(measured.iterations, 10);
        assert!(!format_duration(measured.total).is_empty());
    }
}
