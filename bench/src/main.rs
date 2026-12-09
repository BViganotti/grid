//! Grid benchmark runner. Not part of the product UI.

use grid_bench::{environment_line, print_results, run_all};

fn main() {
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
