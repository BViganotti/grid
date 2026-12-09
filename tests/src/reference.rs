//! Independent Gauss–Seidel reference load flow used only by tests.
//!
//! This intentionally does not call the production Y-bus or Newton code. It
//! re-derives branch admittances from the model and iterates the voltage
//! equation, which catches formulation and indexing errors in the solver.

use grid_model::{BusKind, Network};
use grid_solver::Complex;

fn add(matrix: &mut [Vec<Complex>], row: usize, column: usize, value: Complex) {
    matrix[row][column] += value;
}

/// Build a dense Y-bus independently of the production solver.
pub fn reference_ybus(network: &Network, base_mva: f64) -> Vec<Vec<Complex>> {
    let n = network.buses().len();
    let mut y = vec![vec![Complex::ZERO; n]; n];
    let index = |id: grid_model::BusId| {
        network
            .buses()
            .iter()
            .position(|bus| bus.id == id)
            .expect("reference: bus exists")
    };
    for line in network.lines() {
        if !line.is_closed() {
            continue;
        }
        let from = index(line.from);
        let to = index(line.to);
        let kv = network.buses()[from].nominal_kv;
        let zbase = kv * kv / base_mva;
        let z = Complex::new(line.resistance_ohm / zbase, line.reactance_ohm / zbase);
        let series = z.inv().expect("reference: nonzero line impedance");
        let b = line.charging_siemens * zbase;
        let half = Complex::new(0.0, b / 2.0);
        add(&mut y, from, from, series + half);
        add(&mut y, to, to, series + half);
        add(&mut y, from, to, -series);
        add(&mut y, to, from, -series);
    }
    for transformer in network.transformers() {
        if !transformer.is_closed() {
            continue;
        }
        let from = index(transformer.from);
        let to = index(transformer.to);
        let z = Complex::new(
            transformer.resistance_pu * base_mva / transformer.rated_mva,
            transformer.reactance_pu() * base_mva / transformer.rated_mva,
        );
        let series = z.inv().expect("reference: nonzero transformer impedance");
        let tap = Complex::from_polar(
            transformer.tap_ratio,
            transformer.phase_shift_deg.to_radians(),
        );
        add(&mut y, from, from, series.scale(1.0 / tap.norm_sqr()));
        add(&mut y, to, to, series);
        add(&mut y, from, to, -(series / tap.conj()));
        add(&mut y, to, from, -(series / tap));
    }
    for (i, bus) in network.buses().iter().enumerate() {
        let shunt = Complex::new(
            bus.shunt_conductance_mw / base_mva,
            bus.shunt_susceptance_mvar / base_mva,
        );
        add(&mut y, i, i, shunt);
    }
    y
}

/// Reference solution in polar form: `(bus index, magnitude, angle)`.
#[derive(Clone, Debug, PartialEq)]
pub struct ReferenceSolution {
    /// Voltage magnitudes in per unit.
    pub vm: Vec<f64>,
    /// Voltage angles in radians.
    pub va: Vec<f64>,
    /// Iterations used.
    pub iterations: usize,
    /// Final maximum mismatch in per unit.
    pub mismatch: f64,
}

/// Solve with Gauss–Seidel, including PV magnitude restoration.
pub fn gauss_seidel(
    network: &Network,
    base_mva: f64,
    tolerance: f64,
    max_iterations: usize,
) -> Result<ReferenceSolution, String> {
    let n = network.buses().len();
    let y = reference_ybus(network, base_mva);
    let mut vm: Vec<f64> = network
        .buses()
        .iter()
        .map(|bus| {
            if bus.has_fixed_voltage() {
                bus.voltage_setpoint_pu
            } else {
                1.0
            }
        })
        .collect();
    let mut va = vec![0.0; n];
    let slack = network
        .buses()
        .iter()
        .position(|bus| bus.kind == BusKind::Slack)
        .ok_or_else(|| "reference: no slack".to_string())?;
    let p_spec: Vec<f64> = (0..n)
        .map(|i| {
            let id = network.buses()[i].id;
            let generation: f64 = network
                .generators()
                .iter()
                .filter(|g| g.in_service && g.bus == id)
                .map(|g| g.p_mw)
                .sum();
            let load: f64 = network
                .loads()
                .iter()
                .filter(|l| l.in_service && l.bus == id)
                .map(|l| l.p_mw)
                .sum();
            (generation - load) / base_mva
        })
        .collect();
    let q_spec: Vec<f64> = (0..n)
        .map(|i| {
            let id = network.buses()[i].id;
            let load: f64 = network
                .loads()
                .iter()
                .filter(|l| l.in_service && l.bus == id)
                .map(|l| l.q_mvar)
                .sum();
            -load / base_mva
        })
        .collect();
    let mut mismatch = f64::INFINITY;
    for iteration in 0..max_iterations {
        for i in 0..n {
            if i == slack {
                continue;
            }
            // Current injected into the network by all other buses.
            let mut other = Complex::ZERO;
            for j in 0..n {
                if j != i {
                    let vj = Complex::from_polar(vm[j], va[j]);
                    other += y[i][j] * vj;
                }
            }
            let vi = Complex::from_polar(vm[i], va[i]);
            let current = other + y[i][i] * vi;
            let power = vi * current.conj();
            let q_used = if network.buses()[i].kind == BusKind::Pq {
                q_spec[i]
            } else {
                power.im
            };
            let numerator = Complex::new(p_spec[i], -q_used) / vi.conj() - other;
            let updated = numerator / y[i][i];
            if !updated.is_finite() {
                return Err(format!(
                    "reference diverged at bus {i}, iteration {iteration}"
                ));
            }
            let mut new_vm = updated.abs();
            let mut new_va = updated.arg();
            if network.buses()[i].kind == BusKind::Pv {
                new_vm = network.buses()[i].voltage_setpoint_pu;
            }
            if !new_vm.is_finite() || !new_va.is_finite() || new_vm <= 0.0 {
                return Err(format!("reference produced invalid voltage at bus {i}"));
            }
            new_va = grid_model::wrap_angle(new_va);
            vm[i] = new_vm;
            va[i] = new_va;
        }
        // Recompute mismatch from the updated voltage vector.
        mismatch = 0.0_f64;
        for i in 0..n {
            let mut current = Complex::ZERO;
            for j in 0..n {
                current += y[i][j] * Complex::from_polar(vm[j], va[j]);
            }
            let injection = Complex::from_polar(vm[i], va[i]) * current.conj();
            if i != slack {
                mismatch = mismatch.max((injection.re - p_spec[i]).abs());
                if network.buses()[i].kind == BusKind::Pq {
                    mismatch = mismatch.max((injection.im - q_spec[i]).abs());
                }
            }
        }
        if mismatch <= tolerance {
            return Ok(ReferenceSolution {
                vm,
                va,
                iterations: iteration + 1,
                mismatch,
            });
        }
    }
    Err(format!(
        "reference did not converge: mismatch {mismatch:.3e} after {max_iterations} iterations"
    ))
}
