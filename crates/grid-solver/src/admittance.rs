//! Sparse Y-bus assembly.
//!
//! Rows are sorted neighbour lists. The representation is genuinely sparse in
//! storage even though Newton's Jacobian is dense at this problem size.

use std::collections::BTreeMap;

use grid_model::network::Network;
use grid_model::BusId;

use crate::complex::Complex;
use crate::error::SolverError;
use crate::per_unit::{line_parameters, transformer_parameters, SystemBase};

/// A complex sparse matrix with sorted row entries.
#[derive(Clone, Debug)]
pub struct YBus {
    dimension: usize,
    rows: Vec<Vec<(usize, Complex)>>,
    bus_ids: Vec<BusId>,
}

impl YBus {
    /// Build the bus admittance matrix for the in-service network.
    ///
    /// Mutable construction is internal; every public accessor is immutable.
    pub fn build(network: &Network, base: &SystemBase) -> Result<Self, SolverError> {
        let dimension = network.buses().len();
        let mut rows: Vec<BTreeMap<usize, Complex>> = vec![BTreeMap::new(); dimension];
        let bus_ids: Vec<BusId> = network.buses().iter().map(|b| b.id).collect();
        let index_of = |id: BusId| -> Option<usize> { bus_ids.iter().position(|b| *b == id) };
        for line in network.lines() {
            if !line.is_closed() {
                continue;
            }
            let from = index_of(line.from).ok_or(SolverError::BranchParameter {
                kind: "line",
                id: line.id.raw(),
            })?;
            let to = index_of(line.to).ok_or(SolverError::BranchParameter {
                kind: "line",
                id: line.id.raw(),
            })?;
            let from_kv = network.buses()[from].nominal_kv;
            let (series, charging) =
                line_parameters(line, from_kv, base).ok_or(SolverError::BranchParameter {
                    kind: "line",
                    id: line.id.raw(),
                })?;
            let half_shunt = Complex::new(0.0, charging * 0.5);
            add(&mut rows, from, from, series + half_shunt);
            add(&mut rows, to, to, series + half_shunt);
            add(&mut rows, from, to, -series);
            add(&mut rows, to, from, -series);
        }
        for transformer in network.transformers() {
            if !transformer.is_closed() {
                continue;
            }
            let from = index_of(transformer.from).ok_or(SolverError::BranchParameter {
                kind: "transformer",
                id: transformer.id.raw(),
            })?;
            let to = index_of(transformer.to).ok_or(SolverError::BranchParameter {
                kind: "transformer",
                id: transformer.id.raw(),
            })?;
            let (series, tap) = transformer_parameters(transformer, base).ok_or(
                SolverError::BranchParameter {
                    kind: "transformer",
                    id: transformer.id.raw(),
                },
            )?;
            let tap_sqr = tap.norm_sqr();
            if tap_sqr <= 0.0 || !tap_sqr.is_finite() {
                return Err(SolverError::BranchParameter {
                    kind: "transformer",
                    id: transformer.id.raw(),
                });
            }
            add(&mut rows, from, from, series.scale(1.0 / tap_sqr));
            add(&mut rows, to, to, series);
            add(&mut rows, from, to, -(series / tap.conj()));
            add(&mut rows, to, from, -(series / tap));
        }
        for (index, bus) in network.buses().iter().enumerate() {
            let conductance = bus.shunt_conductance_mw / base.mva;
            let susceptance = bus.shunt_susceptance_mvar / base.mva;
            if conductance != 0.0 || susceptance != 0.0 {
                add(
                    &mut rows,
                    index,
                    index,
                    Complex::new(conductance, susceptance),
                );
            }
        }
        let rows: Vec<Vec<(usize, Complex)>> = rows
            .into_iter()
            .map(|row| row.into_iter().collect())
            .collect();
        Ok(Self {
            dimension,
            rows,
            bus_ids,
        })
    }

    /// Matrix dimension.
    pub fn dimension(&self) -> usize {
        self.dimension
    }

    /// Number of stored non-zero entries.
    pub fn nonzeros(&self) -> usize {
        self.rows.iter().map(Vec::len).sum()
    }

    /// Sorted row entries.
    pub fn row(&self, index: usize) -> &[(usize, Complex)] {
        self.rows.get(index).map(Vec::as_slice).unwrap_or(&[])
    }

    /// An entry, if stored.
    pub fn get(&self, row: usize, column: usize) -> Option<Complex> {
        self.rows
            .get(row)?
            .iter()
            .find(|(c, _)| *c == column)
            .map(|(_, value)| *value)
    }

    /// Diagonal entry.
    pub fn diagonal(&self, index: usize) -> Complex {
        self.get(index, index).unwrap_or(Complex::ZERO)
    }

    /// Bus identifier for a matrix index.
    pub fn bus_id(&self, index: usize) -> Option<BusId> {
        self.bus_ids.get(index).copied()
    }

    /// Bus index for an identifier.
    pub fn bus_index(&self, id: BusId) -> Option<usize> {
        self.bus_ids.iter().position(|b| *b == id)
    }

    /// Multiply the matrix by a complex vector.
    pub fn multiply(&self, vector: &[Complex]) -> Option<Vec<Complex>> {
        if vector.len() != self.dimension {
            return None;
        }
        let mut result = vec![Complex::ZERO; self.dimension];
        for (row, entries) in self.rows.iter().enumerate() {
            let mut sum = Complex::ZERO;
            for (column, value) in entries {
                sum += *value * vector[*column];
            }
            result[row] = sum;
        }
        Some(result)
    }
}

fn add(rows: &mut [BTreeMap<usize, Complex>], row: usize, column: usize, value: Complex) {
    if let Some(entries) = rows.get_mut(row) {
        let entry = entries.entry(column).or_insert(Complex::ZERO);
        *entry += value;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use grid_model::demo;

    #[test]
    fn simple_line_has_expected_structure() {
        let network = demo::three_bus().expect("demo");
        let base = SystemBase::from_network(&network);
        let ybus = YBus::build(&network, &base).expect("ybus");
        assert_eq!(ybus.dimension(), 3);
        assert_eq!(ybus.bus_index(grid_model::BusId::from_raw(1)), Some(1));
        assert_eq!(ybus.bus_id(2), Some(grid_model::BusId::from_raw(2)));
        assert!(ybus.nonzeros() >= 9);
        // Passive network without phase shift is symmetric.
        for row in 0..3 {
            for column in 0..3 {
                let a = ybus.get(row, column).unwrap_or(Complex::ZERO);
                let b = ybus.get(column, row).unwrap_or(Complex::ZERO);
                assert!((a - b).abs() < 1e-12, "asymmetry at {row},{column}");
            }
        }
    }

    #[test]
    fn multiply_matches_entrywise_sum() {
        let network = demo::two_bus().expect("demo");
        let base = SystemBase::from_network(&network);
        let ybus = YBus::build(&network, &base).expect("ybus");
        let voltage = [Complex::new(1.0, 0.0), Complex::new(0.98, -0.05)];
        let current = ybus.multiply(&voltage).expect("multiply");
        let expected = ybus.get(0, 0).expect("diag") * voltage[0]
            + ybus.get(0, 1).expect("offdiag") * voltage[1];
        assert!((current[0] - expected).abs() < 1e-14);
        assert!(ybus.multiply(&[Complex::ONE]).is_none());
    }

    #[test]
    fn opening_a_line_removes_its_entries() {
        let mut network = demo::two_bus().expect("demo");
        let base = SystemBase::from_network(&network);
        let before = YBus::build(&network, &base).expect("ybus").nonzeros();
        network
            .set_line_status(
                grid_model::LineId::from_raw(0),
                grid_model::ElementStatus::Open,
            )
            .expect("status");
        let after = YBus::build(&network, &base).expect("ybus").nonzeros();
        assert!(after < before);
    }

    #[test]
    fn shunt_adds_diagonal_entry() {
        use grid_model::bus::{Bus, BusKind};
        use grid_model::line::Line;
        let build = |shunt: f64| {
            let mut network = grid_model::Network::new("Shunt").expect("network");
            network
                .add_bus(
                    Bus::new(
                        grid_model::BusId::from_raw(0),
                        "A",
                        110.0,
                        BusKind::Slack,
                    )
                    .expect("bus")
                    .with_shunt(0.0, shunt)
                    .expect("shunt"),
                )
                .expect("bus");
            network
                .add_bus(
                    Bus::new(grid_model::BusId::from_raw(1), "B", 110.0, BusKind::Pq)
                        .expect("bus"),
                )
                .expect("bus");
            network
                .add_line(
                    Line::new(
                        grid_model::LineId::from_raw(0),
                        "L",
                        grid_model::BusId::from_raw(0),
                        grid_model::BusId::from_raw(1),
                        1.0,
                        10.0,
                    )
                    .expect("line"),
                )
                .expect("line");
            let base = SystemBase::from_network(&network);
            YBus::build(&network, &base).expect("ybus")
        };
        let without = build(0.0);
        let with = build(12.0);
        let delta = with.diagonal(0).im - without.diagonal(0).im;
        assert!((delta - 0.12).abs() < 1e-12);
    }
}