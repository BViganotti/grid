//! Engineering-unit helpers and per-unit conversions.
//!
//! Grid uses three-phase balanced quantities. A base pair of (MVA, kV)
//! defines base impedance, admittance and current. All helpers are total
//! three-phase quantities unless their name says otherwise.

/// Square root of three, used for three-phase current conversion.
pub const SQRT3: f64 = 1.732_050_807_568_877_2;

/// Check that a value is finite and return it unchanged.
pub fn finite(value: f64) -> Option<f64> {
    if value.is_finite() {
        Some(value)
    } else {
        None
    }
}

/// Base impedance in ohms for a three-phase system.
///
/// Returns `None` for non-positive or non-finite inputs.
pub fn base_impedance(nominal_kv: f64, base_mva: f64) -> Option<f64> {
    if !(nominal_kv.is_finite() && base_mva.is_finite()) || nominal_kv <= 0.0 || base_mva <= 0.0 {
        return None;
    }
    let z = nominal_kv * nominal_kv / base_mva;
    (z.is_finite() && z > 0.0).then_some(z)
}

/// Base admittance in siemens for a three-phase system.
pub fn base_admittance(nominal_kv: f64, base_mva: f64) -> Option<f64> {
    base_impedance(nominal_kv, base_mva).map(|z| 1.0 / z)
}

/// Base current in kiloamperes for a three-phase system.
pub fn base_current_ka(nominal_kv: f64, base_mva: f64) -> Option<f64> {
    if !(nominal_kv.is_finite() && base_mva.is_finite()) || nominal_kv <= 0.0 || base_mva <= 0.0 {
        return None;
    }
    let i = base_mva / (SQRT3 * nominal_kv);
    (i.is_finite() && i > 0.0).then_some(i)
}

/// Convert an impedance in ohms to per unit on the given base.
pub fn impedance_ohm_to_pu(ohms: f64, nominal_kv: f64, base_mva: f64) -> Option<f64> {
    let zbase = base_impedance(nominal_kv, base_mva)?;
    let pu = ohms / zbase;
    pu.is_finite().then_some(pu)
}

/// Convert a per-unit impedance to ohms on the given base.
pub fn impedance_pu_to_ohm(pu: f64, nominal_kv: f64, base_mva: f64) -> Option<f64> {
    let zbase = base_impedance(nominal_kv, base_mva)?;
    let ohms = pu * zbase;
    ohms.is_finite().then_some(ohms)
}

/// Convert a susceptance in siemens to per unit on the given base.
///
/// Susceptance has the same dimension as admittance, so `Y_pu = Y / Ybase`.
pub fn siemens_to_pu(siemens: f64, nominal_kv: f64, base_mva: f64) -> Option<f64> {
    let ybase = base_admittance(nominal_kv, base_mva)?;
    let pu = siemens / ybase;
    pu.is_finite().then_some(pu)
}

/// Convert a per-unit susceptance to siemens.
pub fn pu_to_siemens(pu: f64, nominal_kv: f64, base_mva: f64) -> Option<f64> {
    let ybase = base_admittance(nominal_kv, base_mva)?;
    let s = pu * ybase;
    s.is_finite().then_some(s)
}

/// Convert three-phase apparent power in MVA to per unit.
pub fn mva_to_pu(mva: f64, base_mva: f64) -> Option<f64> {
    if base_mva <= 0.0 || !base_mva.is_finite() || !mva.is_finite() {
        return None;
    }
    Some(mva / base_mva)
}

/// Convert per-unit apparent power to MVA.
pub fn pu_to_mva(pu: f64, base_mva: f64) -> Option<f64> {
    if base_mva <= 0.0 || !base_mva.is_finite() || !pu.is_finite() {
        return None;
    }
    Some(pu * base_mva)
}

/// Per-unit frequency deviation: `(f - f_nominal) / f_nominal`.
pub fn hertz_to_per_unit(hertz: f64, nominal_hz: f64) -> Option<f64> {
    if nominal_hz <= 0.0 || !nominal_hz.is_finite() || !hertz.is_finite() {
        return None;
    }
    Some((hertz - nominal_hz) / nominal_hz)
}

/// Convert a per-unit frequency deviation back to hertz.
pub fn per_unit_to_hertz(deviation_pu: f64, nominal_hz: f64) -> Option<f64> {
    if nominal_hz <= 0.0 || !nominal_hz.is_finite() || !deviation_pu.is_finite() {
        return None;
    }
    Some(nominal_hz * (1.0 + deviation_pu))
}

/// Wrap an angle in radians to `(-pi, pi]`.
pub fn wrap_angle(radians: f64) -> f64 {
    if !radians.is_finite() {
        return 0.0;
    }
    let two_pi = std::f64::consts::TAU;
    let mut a = radians % two_pi;
    if a <= -std::f64::consts::PI {
        a += two_pi;
    } else if a > std::f64::consts::PI {
        a -= two_pi;
    }
    a
}

/// Radians to degrees.
pub fn rad_to_deg(radians: f64) -> f64 {
    radians.to_degrees()
}

/// Degrees to radians.
pub fn deg_to_rad(degrees: f64) -> f64 {
    degrees.to_radians()
}

/// Absolute-tolerance comparison for non-negative engineering quantities.
pub fn approx_eq(a: f64, b: f64, tolerance: f64) -> bool {
    (a - b).abs() <= tolerance
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base_values_match_definitions() {
        // 100 MVA, 230 kV: Zbase = 529 ohm, Ybase = 1/529 S.
        let z = base_impedance(230.0, 100.0).expect("valid base");
        assert!((z - 529.0).abs() < 1e-9);
        let y = base_admittance(230.0, 100.0).expect("valid base");
        assert!((y - 1.0 / 529.0).abs() < 1e-15);
        let i = base_current_ka(230.0, 100.0).expect("valid base");
        assert!((i - 0.251_021_9).abs() < 1e-5);
    }

    #[test]
    fn impedance_conversion_round_trips() {
        let pu = impedance_ohm_to_pu(52.9, 230.0, 100.0).expect("valid");
        assert!((pu - 0.1).abs() < 1e-12);
        let ohm = impedance_pu_to_ohm(pu, 230.0, 100.0).expect("valid");
        assert!((ohm - 52.9).abs() < 1e-9);
    }

    #[test]
    fn susceptance_conversion_round_trips() {
        let s = 2.0e-4;
        let pu = siemens_to_pu(s, 138.0, 100.0).expect("valid");
        let back = pu_to_siemens(pu, 138.0, 100.0).expect("valid");
        assert!((back - s).abs() < 1e-15);
    }

    #[test]
    fn rejects_degenerate_bases() {
        assert!(base_impedance(0.0, 100.0).is_none());
        assert!(base_impedance(230.0, -1.0).is_none());
        assert!(base_impedance(f64::NAN, 100.0).is_none());
        assert!(base_current_ka(f64::INFINITY, 100.0).is_none());
    }

    #[test]
    fn frequency_conversion_round_trips() {
        let pu = hertz_to_per_unit(49.5, 50.0).expect("valid");
        assert!((pu - -0.01).abs() < 1e-15);
        let hz = per_unit_to_hertz(pu, 50.0).expect("valid");
        assert!((hz - 49.5).abs() < 1e-12);
    }

    #[test]
    fn angle_wrapping_is_bounded() {
        for value in [-10.0, -std::f64::consts::PI, 0.0, 3.0, 100.0] {
            let wrapped = wrap_angle(value);
            assert!(wrapped > -std::f64::consts::PI - 1e-12);
            assert!(wrapped <= std::f64::consts::PI + 1e-12);
        }
        assert!(wrap_angle(f64::NAN).is_finite());
        assert!((wrap_angle(std::f64::consts::PI).to_degrees() - 180.0).abs() < 1e-9);
    }

    #[test]
    fn finite_helper() {
        assert_eq!(finite(1.5), Some(1.5));
        assert_eq!(finite(f64::NAN), None);
    }

    #[test]
    fn approx_eq_is_absolute() {
        assert!(approx_eq(1.0, 1.001, 0.01));
        assert!(!approx_eq(1.0, 1.1, 0.01));
    }
}
