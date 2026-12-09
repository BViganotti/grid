//! Minimal complex arithmetic for AC power flow.
//!
//! Power-system code needs only a handful of operations. Keeping the type
//! here avoids external crates and makes every division explicit about
//! zero-denominator behaviour.

use std::ops::{Add, AddAssign, Div, Mul, Neg, Sub, SubAssign};

/// Double-precision complex number.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Complex {
    /// Real part.
    pub re: f64,
    /// Imaginary part.
    pub im: f64,
}

impl Complex {
    /// Zero.
    pub const ZERO: Self = Self { re: 0.0, im: 0.0 };
    /// One.
    pub const ONE: Self = Self { re: 1.0, im: 0.0 };
    /// Imaginary unit.
    pub const I: Self = Self { re: 0.0, im: 1.0 };

    /// Construct from parts.
    pub const fn new(re: f64, im: f64) -> Self {
        Self { re, im }
    }

    /// Construct from magnitude and angle.
    pub fn from_polar(magnitude: f64, radians: f64) -> Self {
        Self {
            re: magnitude * radians.cos(),
            im: magnitude * radians.sin(),
        }
    }

    /// Magnitude.
    pub fn abs(self) -> f64 {
        self.re.hypot(self.im)
    }

    /// Squared magnitude, avoiding a square root.
    pub fn norm_sqr(self) -> f64 {
        self.re * self.re + self.im * self.im
    }

    /// Argument in radians.
    pub fn arg(self) -> f64 {
        self.im.atan2(self.re)
    }

    /// Complex conjugate.
    pub const fn conj(self) -> Self {
        Self {
            re: self.re,
            im: -self.im,
        }
    }

    /// True when both parts are finite.
    pub fn is_finite(self) -> bool {
        self.re.is_finite() && self.im.is_finite()
    }

    /// Multiplicative inverse, returning `None` for a zero or non-finite value.
    pub fn inv(self) -> Option<Self> {
        let denominator = self.norm_sqr();
        if denominator > 0.0 && denominator.is_finite() {
            Some(Self {
                re: self.re / denominator,
                im: -self.im / denominator,
            })
        } else {
            None
        }
    }

    /// Scale by a real value.
    pub fn scale(self, factor: f64) -> Self {
        Self {
            re: self.re * factor,
            im: self.im * factor,
        }
    }
}

impl Add for Complex {
    type Output = Self;

    fn add(self, rhs: Self) -> Self::Output {
        Self {
            re: self.re + rhs.re,
            im: self.im + rhs.im,
        }
    }
}

impl AddAssign for Complex {
    fn add_assign(&mut self, rhs: Self) {
        self.re += rhs.re;
        self.im += rhs.im;
    }
}

impl Sub for Complex {
    type Output = Self;

    fn sub(self, rhs: Self) -> Self::Output {
        Self {
            re: self.re - rhs.re,
            im: self.im - rhs.im,
        }
    }
}

impl SubAssign for Complex {
    fn sub_assign(&mut self, rhs: Self) {
        self.re -= rhs.re;
        self.im -= rhs.im;
    }
}

impl Mul for Complex {
    type Output = Self;

    fn mul(self, rhs: Self) -> Self::Output {
        Self {
            re: self.re * rhs.re - self.im * rhs.im,
            im: self.re * rhs.im + self.im * rhs.re,
        }
    }
}

impl Div for Complex {
    type Output = Self;

    /// Complex division.
    ///
    /// A zero denominator yields `NaN`, mirroring IEEE floating-point
    /// semantics. Callers that can encounter zero use [`Complex::inv`].
    ///
    /// Multiplication by the inverse is intentional; this is complex division,
    /// not a suspicious scalar operation.
    #[allow(clippy::suspicious_arithmetic_impl)]
    fn div(self, rhs: Self) -> Self::Output {
        match rhs.inv() {
            Some(inverse) => self * inverse,
            None => Self::new(f64::NAN, f64::NAN),
        }
    }
}

impl Neg for Complex {
    type Output = Self;

    fn neg(self) -> Self::Output {
        Self {
            re: -self.re,
            im: -self.im,
        }
    }
}

impl Mul<f64> for Complex {
    type Output = Self;

    fn mul(self, rhs: f64) -> Self::Output {
        self.scale(rhs)
    }
}

impl Mul<Complex> for f64 {
    type Output = Complex;

    fn mul(self, rhs: Complex) -> Self::Output {
        rhs.scale(self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn polar_round_trip() {
        let z = Complex::from_polar(2.5, 0.7);
        assert!((z.abs() - 2.5).abs() < 1e-12);
        assert!((z.arg() - 0.7).abs() < 1e-12);
    }

    #[test]
    fn arithmetic_matches_hand_computation() {
        let a = Complex::new(1.0, 2.0);
        let b = Complex::new(3.0, -4.0);
        assert_eq!(a + b, Complex::new(4.0, -2.0));
        assert_eq!(a - b, Complex::new(-2.0, 6.0));
        assert_eq!(a * b, Complex::new(11.0, 2.0));
        let quotient = a / b;
        assert!((quotient - Complex::new(-0.2, 0.4)).abs() < 1e-12);
    }

    #[test]
    fn conjugate_and_inverse() {
        let z = Complex::new(3.0, 4.0);
        assert_eq!(z.conj(), Complex::new(3.0, -4.0));
        let identity = z * z.inv().expect("nonzero");
        assert!((identity - Complex::ONE).abs() < 1e-12);
        assert!((z.norm_sqr() - 25.0).abs() < 1e-12);
    }

    #[test]
    fn zero_division_is_non_finite_not_panic() {
        let value = Complex::ONE / Complex::ZERO;
        assert!(!value.is_finite());
        assert!(Complex::ZERO.inv().is_none());
    }

    #[test]
    fn accumulation_operators() {
        let mut value = Complex::ZERO;
        value += Complex::new(1.0, 2.0);
        value -= Complex::new(0.5, 0.5);
        assert_eq!(value, Complex::new(0.5, 1.5));
        assert_eq!(2.0 * value, Complex::new(1.0, 3.0));
    }
}
