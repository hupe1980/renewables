//! Performance ratio from measured data (IEC 61724-1; NREL's weather-corrected ratio).

/// One measured interval of a plant.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Measurement {
    /// AC power out of the plant, W (or energy per interval: any unit, as long as all
    /// intervals are of equal length).
    pub ac_w: f64,
    /// Irradiance on the module plane, W/m², from a pyranometer or reference cell.
    pub poa_w_m2: f64,
    /// Cell temperature, °C: measured on the back sheet plus `ΔT`, or modelled with
    /// [`temperature::sapm`](super::temperature::sapm). Only the corrected ratio reads it.
    pub t_cell_c: f64,
}

/// The performance ratio of IEC 61724-1: the energy delivered over the energy the nameplate
/// would deliver at the measured irradiance, `Σ P_ac / Σ (P_dc0 · G / 1000)`.
///
/// It falls in summer, because hot cells lose power: compare periods with
/// [`performance_ratio_corrected`] instead. Intervals with a NaN power or irradiance are
/// left out of both sums (IEC 61724-1 removes missing data from numerator and denominator
/// alike); with none left it is NaN. Equals pvanalytics' `performance_ratio_nrel` with
/// `gamma_pdc = 0`.
///
/// ```
/// use renewables::pv::{self, Measurement};
///
/// let year = [
///     Measurement { ac_w: 6_400.0, poa_w_m2: 800.0, t_cell_c: 45.0 },
///     Measurement { ac_w: 2_600.0, poa_w_m2: 300.0, t_cell_c: 20.0 },
/// ];
/// let pr = pv::performance_ratio(year, 10_000.0);
/// assert!((pr - 0.818).abs() < 1e-3);
/// ```
#[must_use]
pub fn performance_ratio(samples: impl IntoIterator<Item = Measurement>, p_dc0_w: f64) -> f64 {
    let (mut ac, mut expected) = (0.0, 0.0);
    for s in samples.into_iter().filter(|s| !s.ac_w.is_nan() && !s.poa_w_m2.is_nan()) {
        ac += s.ac_w;
        expected += s.poa_w_m2 * 0.001 * p_dc0_w;
    }
    ac / expected
}

/// The temperature-corrected performance ratio: the nameplate's expectation adjusted by
/// PVWatts for each interval's cell temperature against `t_ref_c`,
/// `Σ P_ac / Σ (G / 1000 · P_dc0 · (1 + γ · (T_cell − T_ref)))`.
///
/// - NREL's weather-corrected ratio (Dierauf et al. 2013) takes `t_ref_c` from a typical
///   year: the [`weighted_cell_temperature`] of a TMY simulation of the plant. A month's
///   ratio is then comparable to the annual one, and a summer dip means a fault, not heat.
/// - IEC 61724-1's STC-corrected ratio takes `t_ref_c = 25`.
///
/// Do not take `t_ref_c` from the same data: the correction then cancels and this is
/// [`performance_ratio`] (pvanalytics' `performance_ratio_nrel` does that). Intervals with a
/// NaN power, irradiance or cell temperature are left out of both sums.
///
/// ```
/// use renewables::pv::{self, Measurement};
///
/// let august = [Measurement { ac_w: 6_000.0, poa_w_m2: 800.0, t_cell_c: 55.0 }];
/// let january = [Measurement { ac_w: 7_040.0, poa_w_m2: 800.0, t_cell_c: 15.0 }];
/// let (raw_aug, raw_jan) = (pv::performance_ratio(august, 10_000.0), pv::performance_ratio(january, 10_000.0));
/// let fixed = |m| pv::performance_ratio_corrected(m, 10_000.0, -0.004, 35.0);
/// assert!(raw_jan - raw_aug > 0.1);              // the heat, not the plant
/// assert!((fixed(january) - fixed(august)).abs() < 0.01);
/// ```
#[must_use]
pub fn performance_ratio_corrected(
    samples: impl IntoIterator<Item = Measurement>,
    p_dc0_w: f64,
    gamma_pdc: f64,
    t_ref_c: f64,
) -> f64 {
    let (mut ac, mut expected) = (0.0, 0.0);
    for s in samples.into_iter().filter(complete) {
        ac += s.ac_w;
        expected += s.poa_w_m2 * 0.001 * p_dc0_w * (1.0 + gamma_pdc * (s.t_cell_c - t_ref_c));
    }
    ac / expected
}

/// The irradiance-weighted mean cell temperature `Σ (G · T_cell) / Σ G`, °C: the reference
/// temperature of NREL's weather-corrected performance ratio, from a typical year.
/// `ac_w` is not read. Intervals with a NaN irradiance or cell temperature are left out.
///
/// ```
/// use renewables::pv::{self, Measurement};
///
/// let tmy = [
///     Measurement { ac_w: f64::NAN, poa_w_m2: 900.0, t_cell_c: 50.0 },
///     Measurement { ac_w: f64::NAN, poa_w_m2: 100.0, t_cell_c: 10.0 },
/// ];
/// assert_eq!(pv::weighted_cell_temperature(tmy), 46.0);
/// ```
#[must_use]
pub fn weighted_cell_temperature(samples: impl IntoIterator<Item = Measurement>) -> f64 {
    let (mut weighted, mut irradiance) = (0.0, 0.0);
    for s in samples.into_iter().filter(|s| !s.poa_w_m2.is_nan() && !s.t_cell_c.is_nan()) {
        weighted += s.t_cell_c * s.poa_w_m2;
        irradiance += s.poa_w_m2;
    }
    weighted / irradiance
}

fn complete(s: &Measurement) -> bool {
    !s.ac_w.is_nan() && !s.poa_w_m2.is_nan() && !s.t_cell_c.is_nan()
}
