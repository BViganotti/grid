//! Dense linear algebra with partial pivoting.
//!
//! Newton–Raphson needs a reliable solve of a small dense system each
//! iteration. This module implements LU factorisation with implicit partial
//! pivoting and explicit singularity detection. It never panics on malformed
//! dimensions; dimension conflicts are typed errors.

use std::fmt;

/// Hard limit on a dense matrix dimension accepted by the solver.
pub const MAX_DENSE_DIMENSION: usize = 1_024;

/// Errors from dense linear operations.
#[derive(Clone, Debug, PartialEq)]
pub enum LinearError {
    /// The requested dimension exceeded the hard cap.
    DimensionTooLarge {
        /// Requested dimension.
        dimension: usize,
        /// Maximum accepted.
        max: usize,
    },
    /// Matrix was not square where required.
    NotSquare {
        /// Row count.
        rows: usize,
        /// Column count.
        columns: usize,
    },
    /// An index was outside the matrix.
    OutOfBounds {
        /// Row index.
        row: usize,
        /// Column index.
        column: usize,
    },
    /// Right-hand side length did not match the matrix dimension.
    RhsLength {
        /// Expected length.
        expected: usize,
        /// Actual length.
        actual: usize,
    },
    /// A value was not finite.
    NonFinite {
        /// Row index.
        row: usize,
        /// Column index.
        column: usize,
    },
    /// A pivot was too small relative to the matrix scale.
    Singular {
        /// Elimination step at which singularity was detected.
        step: usize,
    },
}

impl fmt::Display for LinearError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::DimensionTooLarge { dimension, max } => {
                write!(f, "dense dimension {dimension} exceeds {max}")
            }
            Self::NotSquare { rows, columns } => {
                write!(f, "matrix is {rows}x{columns}, expected square")
            }
            Self::OutOfBounds { row, column } => {
                write!(f, "matrix index ({row},{column}) out of bounds")
            }
            Self::RhsLength { expected, actual } => {
                write!(f, "rhs length {actual}, expected {expected}")
            }
            Self::NonFinite { row, column } => {
                write!(f, "matrix entry ({row},{column}) is not finite")
            }
            Self::Singular { step } => write!(f, "matrix is singular at step {step}"),
        }
    }
}

impl std::error::Error for LinearError {}

/// Row-major dense matrix.
#[derive(Clone, Debug, PartialEq)]
pub struct Matrix {
    rows: usize,
    columns: usize,
    data: Vec<f64>,
}

impl Matrix {
    /// Allocate a zero matrix.
    pub fn zeros(rows: usize, columns: usize) -> Result<Self, LinearError> {
        let dimension = rows.max(columns);
        if dimension > MAX_DENSE_DIMENSION {
            return Err(LinearError::DimensionTooLarge {
                dimension,
                max: MAX_DENSE_DIMENSION,
            });
        }
        let entries = rows
            .checked_mul(columns)
            .ok_or(LinearError::DimensionTooLarge {
                dimension: usize::MAX,
                max: MAX_DENSE_DIMENSION,
            })?;
        Ok(Self {
            rows,
            columns,
            data: vec![0.0; entries],
        })
    }

    /// Identity matrix.
    pub fn identity(dimension: usize) -> Result<Self, LinearError> {
        let mut matrix = Self::zeros(dimension, dimension)?;
        for i in 0..dimension {
            matrix.set(i, i, 1.0)?;
        }
        Ok(matrix)
    }

    /// Row count.
    pub fn rows(&self) -> usize {
        self.rows
    }

    /// Column count.
    pub fn columns(&self) -> usize {
        self.columns
    }

    /// Read an entry.
    pub fn get(&self, row: usize, column: usize) -> Option<f64> {
        if row >= self.rows || column >= self.columns {
            return None;
        }
        self.data.get(row * self.columns + column).copied()
    }

    /// Write an entry.
    pub fn set(&mut self, row: usize, column: usize, value: f64) -> Result<(), LinearError> {
        if row >= self.rows || column >= self.columns {
            return Err(LinearError::OutOfBounds { row, column });
        }
        if !value.is_finite() {
            return Err(LinearError::NonFinite { row, column });
        }
        self.data[row * self.columns + column] = value;
        Ok(())
    }

    /// Add to an entry, validating finiteness of the result.
    pub fn add(&mut self, row: usize, column: usize, value: f64) -> Result<(), LinearError> {
        let current = self
            .get(row, column)
            .ok_or(LinearError::OutOfBounds { row, column })?;
        self.set(row, column, current + value)
    }

    /// Borrow the row-major data.
    pub fn data(&self) -> &[f64] {
        &self.data
    }

    /// Multiply by a vector.
    pub fn multiply(&self, vector: &[f64]) -> Result<Vec<f64>, LinearError> {
        if vector.len() != self.columns {
            return Err(LinearError::RhsLength {
                expected: self.columns,
                actual: vector.len(),
            });
        }
        let mut result = vec![0.0; self.rows];
        for row in 0..self.rows {
            let mut sum = 0.0;
            for column in 0..self.columns {
                sum += self.data[row * self.columns + column] * vector[column];
            }
            result[row] = sum;
        }
        Ok(result)
    }

    /// Largest absolute entry.
    pub fn max_abs(&self) -> f64 {
        self.data
            .iter()
            .fold(0.0_f64, |acc, value| acc.max(value.abs()))
    }

    /// True when every entry is finite.
    pub fn is_finite(&self) -> bool {
        self.data.iter().all(|value| value.is_finite())
    }
}

/// Solve `A x = b` using Gaussian elimination with partial pivoting.
///
/// The input matrix and right-hand side are copied; the caller's data is not
/// modified. Returns a typed error for singular or non-finite systems.
pub fn solve(matrix: &Matrix, rhs: &[f64]) -> Result<Vec<f64>, LinearError> {
    if matrix.rows != matrix.columns {
        return Err(LinearError::NotSquare {
            rows: matrix.rows,
            columns: matrix.columns,
        });
    }
    if rhs.len() != matrix.rows {
        return Err(LinearError::RhsLength {
            expected: matrix.rows,
            actual: rhs.len(),
        });
    }
    if matrix.rows > MAX_DENSE_DIMENSION {
        return Err(LinearError::DimensionTooLarge {
            dimension: matrix.rows,
            max: MAX_DENSE_DIMENSION,
        });
    }
    if !matrix.is_finite() {
        for row in 0..matrix.rows {
            for column in 0..matrix.columns {
                if !matrix.get(row, column).is_some_and(f64::is_finite) {
                    return Err(LinearError::NonFinite { row, column });
                }
            }
        }
    }
    for (index, value) in rhs.iter().enumerate() {
        if !value.is_finite() {
            return Err(LinearError::NonFinite {
                row: index,
                column: matrix.columns,
            });
        }
    }
    let n = matrix.rows;
    let mut a = matrix.data.clone();
    let mut b = rhs.to_vec();
    let scale = matrix.max_abs().max(1.0);
    let pivot_tolerance = 1.0e-13 * scale;
    for step in 0..n {
        let mut pivot = step;
        let mut best = a[step * n + step].abs();
        for row in (step + 1)..n {
            let candidate = a[row * n + step].abs();
            if candidate > best {
                best = candidate;
                pivot = row;
            }
        }
        if best <= pivot_tolerance || !best.is_finite() {
            return Err(LinearError::Singular { step });
        }
        if pivot != step {
            for column in 0..n {
                a.swap(step * n + column, pivot * n + column);
            }
            b.swap(step, pivot);
        }
        let diagonal = a[step * n + step];
        for row in (step + 1)..n {
            let factor = a[row * n + step] / diagonal;
            if factor == 0.0 {
                continue;
            }
            a[row * n + step] = 0.0;
            for column in (step + 1)..n {
                a[row * n + column] -= factor * a[step * n + column];
            }
            b[row] -= factor * b[step];
        }
    }
    let mut x = vec![0.0; n];
    for row in (0..n).rev() {
        let mut sum = b[row];
        for column in (row + 1)..n {
            sum -= a[row * n + column] * x[column];
        }
        let diagonal = a[row * n + row];
        if diagonal == 0.0 || !diagonal.is_finite() {
            return Err(LinearError::Singular { step: row });
        }
        x[row] = sum / diagonal;
        if !x[row].is_finite() {
            return Err(LinearError::NonFinite { row, column: n });
        }
    }
    Ok(x)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn solves_two_by_two() {
        let mut a = Matrix::zeros(2, 2).expect("matrix");
        a.set(0, 0, 4.0).expect("set");
        a.set(0, 1, 1.0).expect("set");
        a.set(1, 0, 2.0).expect("set");
        a.set(1, 1, 3.0).expect("set");
        let x = solve(&a, &[1.0, 2.0]).expect("solve");
        assert!((4.0 * x[0] + x[1] - 1.0).abs() < 1e-12);
        assert!((2.0 * x[0] + 3.0 * x[1] - 2.0).abs() < 1e-12);
    }

    #[test]
    fn pivots_without_zero_division() {
        let mut a = Matrix::zeros(2, 2).expect("matrix");
        a.set(0, 0, 0.0).expect("set");
        a.set(0, 1, 2.0).expect("set");
        a.set(1, 0, 1.0).expect("set");
        a.set(1, 1, 1.0).expect("set");
        let x = solve(&a, &[4.0, 3.0]).expect("solve");
        assert!((x[0] - 1.0).abs() < 1e-12);
        assert!((x[1] - 2.0).abs() < 1e-12);
    }

    #[test]
    fn detects_singular_matrix() {
        let mut a = Matrix::zeros(2, 2).expect("matrix");
        a.set(0, 0, 1.0).expect("set");
        a.set(0, 1, 2.0).expect("set");
        a.set(1, 0, 2.0).expect("set");
        a.set(1, 1, 4.0).expect("set");
        assert!(matches!(
            solve(&a, &[1.0, 2.0]),
            Err(LinearError::Singular { .. })
        ));
    }

    #[test]
    fn rejects_bad_shapes() {
        let a = Matrix::zeros(2, 3).expect("matrix");
        assert!(matches!(
            solve(&a, &[1.0, 2.0]),
            Err(LinearError::NotSquare { .. })
        ));
        let b = Matrix::zeros(2, 2).expect("matrix");
        assert!(matches!(
            solve(&b, &[1.0]),
            Err(LinearError::RhsLength { .. })
        ));
    }

    #[test]
    fn multiply_and_identity() {
        let identity = Matrix::identity(3).expect("identity");
        let input = [2.0, -1.0, 0.5];
        assert_eq!(identity.multiply(&input).expect("multiply"), input);
        assert_eq!(identity.max_abs(), 1.0);
        assert!(identity.is_finite());
    }

    #[test]
    fn rejects_non_finite_entries() {
        let mut a = Matrix::zeros(1, 1).expect("matrix");
        assert!(a.set(0, 0, f64::NAN).is_err());
        assert!(a.get(1, 0).is_none());
    }

    #[test]
    fn large_dimension_is_rejected() {
        assert!(matches!(
            Matrix::zeros(MAX_DENSE_DIMENSION + 1, 1),
            Err(LinearError::DimensionTooLarge { .. })
        ));
    }
}
