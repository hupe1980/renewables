#![no_std]
#![doc = include_str!("../README.md")]

/// PV cell temperature in °C by the NOCT model.
///
/// `T_cell = T_ambient + (NOCT − 20 °C) × G / 800 W/m²`, where `G` is the irradiance on
/// the module plane in W/m² and NOCT is the module's nominal operating cell temperature
/// from its datasheet (measured at 800 W/m², 20 °C ambient and 1 m/s wind). Hotter
/// cells produce less, so this feeds the temperature correction of a PV power model.
///
/// The model ignores wind speed and mounting; it is the datasheet baseline, not a
/// thermal simulation. A NaN in any input gives NaN.
///
/// ```
/// use renewables::cell_temperature_noct;
///
/// // At the NOCT conditions the cell is at NOCT.
/// assert_eq!(cell_temperature_noct(20.0, 800.0, 45.0), 45.0);
/// // A summer noon: 25 °C, 1,000 W/m², NOCT 45 °C.
/// assert_eq!(cell_temperature_noct(25.0, 1000.0, 45.0), 56.25);
/// ```
#[must_use]
pub fn cell_temperature_noct(ambient_c: f64, irradiance_w_m2: f64, noct_c: f64) -> f64 {
    ambient_c + (noct_c - 20.0) * irradiance_w_m2 / 800.0
}

#[cfg(test)]
mod tests {
    use super::cell_temperature_noct;

    #[test]
    fn at_night_the_cell_is_at_ambient() {
        assert_eq!(cell_temperature_noct(-3.5, 0.0, 47.0), -3.5);
    }

    #[test]
    fn nan_propagates() {
        assert!(cell_temperature_noct(f64::NAN, 800.0, 45.0).is_nan());
        assert!(cell_temperature_noct(20.0, f64::NAN, 45.0).is_nan());
    }
}
