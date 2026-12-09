//! Shared validation helpers used by every element.

use crate::error::ModelError;
use crate::MAX_NAME_LEN;

/// Validate an element name.
pub(crate) fn name(kind: &'static str, value: &str) -> Result<(), ModelError> {
    if value.is_empty() || value.chars().any(|c| c.is_control()) {
        return Err(ModelError::InvalidName { kind });
    }
    if value.len() > MAX_NAME_LEN {
        return Err(ModelError::NameTooLong {
            kind,
            max: MAX_NAME_LEN,
        });
    }
    Ok(())
}

/// Validate a finite number inside an inclusive range.
pub(crate) fn range(
    field: &'static str,
    value: f64,
    min: f64,
    max: f64,
) -> Result<(), ModelError> {
    if !value.is_finite() {
        return Err(ModelError::NonFinite { field });
    }
    if value < min || value > max {
        return Err(ModelError::OutOfRange {
            field,
            value,
            min,
            max,
        });
    }
    Ok(())
}

/// Validate a finite positive number.
pub(crate) fn positive(field: &'static str, value: f64) -> Result<(), ModelError> {
    if !value.is_finite() {
        return Err(ModelError::NonFinite { field });
    }
    if value <= 0.0 {
        return Err(ModelError::OutOfRange {
            field,
            value,
            min: 0.0,
            max: 1.0e12,
        });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_reject_controls() {
        assert!(name("bus", "Main").is_ok());
        assert!(name("bus", "").is_err());
        assert!(name("bus", "bad\nname").is_err());
        assert!(name("bus", &"x".repeat(MAX_NAME_LEN + 1)).is_err());
    }

    #[test]
    fn ranges_are_inclusive() {
        assert!(range("x", 1.0, 0.0, 1.0).is_ok());
        assert!(range("x", 1.1, 0.0, 1.0).is_err());
        assert!(range("x", f64::NAN, 0.0, 1.0).is_err());
        assert!(positive("x", 0.0).is_err());
    }
}
