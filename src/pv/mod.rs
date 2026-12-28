//! Photovoltaics: trackers, the back of bifacial modules, cell temperature, PVWatts DC power,
//! losses and inverter, the [`System`] chain that runs them for one plant, and the performance
//! ratio of a measured plant.

mod fit;
mod horizon;
pub mod iam;
mod performance;
mod rows;
mod system;
pub mod temperature;
mod tracker;

pub use fit::{Fit, Observation};
pub use horizon::Horizon;
pub use performance::{
    Measurement, performance_ratio, performance_ratio_corrected, weighted_cell_temperature,
};
pub use rows::{Rows, Sheds, infinite_sheds};
pub use system::{Array, ArrayBreakdown, Breakdown, Decomposition, Grade, Inverter, System, Weather};
pub use tracker::{Mount, Tracker};

use crate::math::{maximum, minimum, powi};

/// PVWatts system losses in percent, one field per cause (pvlib's `pvwatts_losses`
/// arguments). They combine multiplicatively, not by sum.
#[derive(Debug, Clone, Copy, PartialEq)]
#[allow(missing_docs)]
pub struct Losses {
    pub soiling: f64,
    pub shading: f64,
    pub snow: f64,
    pub mismatch: f64,
    pub wiring: f64,
    pub connections: f64,
    pub lid: f64,
    pub nameplate_rating: f64,
    pub age: f64,
    pub availability: f64,
}

impl Losses {
    /// pvlib's and PVWatts's defaults: soiling 2, shading 3, snow 0, mismatch 2, wiring 2,
    /// connections 0.5, light-induced degradation 1.5, nameplate 1, age 0, availability 3:
    /// 14.08 % in total.
    pub const PVWATTS: Self = Self {
        soiling: 2.0,
        shading: 3.0,
        snow: 0.0,
        mismatch: 2.0,
        wiring: 2.0,
        connections: 0.5,
        lid: 1.5,
        nameplate_rating: 1.0,
        age: 0.0,
        availability: 3.0,
    };

    /// No losses.
    pub const NONE: Self = Self {
        soiling: 0.0,
        shading: 0.0,
        snow: 0.0,
        mismatch: 0.0,
        wiring: 0.0,
        connections: 0.0,
        lid: 0.0,
        nameplate_rating: 0.0,
        age: 0.0,
        availability: 0.0,
    };

    /// The combined loss in percent ([`pvwatts_losses`]).
    #[must_use]
    pub fn total_percent(self) -> f64 {
        pvwatts_losses(self)
    }

    pub(crate) fn fields(self) -> [(&'static str, f64); 10] {
        [
            ("losses.soiling", self.soiling),
            ("losses.shading", self.shading),
            ("losses.snow", self.snow),
            ("losses.mismatch", self.mismatch),
            ("losses.wiring", self.wiring),
            ("losses.connections", self.connections),
            ("losses.lid", self.lid),
            ("losses.nameplate_rating", self.nameplate_rating),
            ("losses.age", self.age),
            ("losses.availability", self.availability),
        ]
    }
}

/// Combined PVWatts loss in percent: `100 · (1 − Π(1 − Lᵢ / 100))` (pvlib's
/// `pvsystem.pvwatts_losses`).
///
/// ```
/// use renewables::pv::{Losses, pvwatts_losses};
///
/// assert!((pvwatts_losses(Losses::PVWATTS) - 14.08).abs() < 0.01);
/// ```
#[must_use]
pub fn pvwatts_losses(losses: Losses) -> f64 {
    let perf = losses.fields().iter().fold(1.0, |acc, &(_, l)| acc * (1.0 - l / 100.0));
    (1.0 - perf) * 100.0
}

/// DC power in W by PVWatts (pvlib's `pvsystem.pvwatts_dc`):
/// `P = E / 1000 · P_dc0 · (1 + γ · (T_cell − 25))`.
///
/// `effective_w_m2` is the irradiance the cells convert (plane of array, after any
/// reflection loss); `gamma_pdc` is the power temperature coefficient in 1/K (−0.004 is
/// −0.4 %/K). Linear in irradiance: ignores the efficiency drop at low light
/// ([`pvwatts_dc_marion`] corrects it).
#[must_use]
pub fn pvwatts_dc(effective_w_m2: f64, t_cell_c: f64, p_dc0_w: f64, gamma_pdc: f64) -> f64 {
    effective_w_m2 * 0.001 * p_dc0_w * (1.0 + gamma_pdc * (t_cell_c - 25.0))
}

/// [`pvwatts_dc`] with Marion's low-irradiance correction (pvlib's `pvwatts_dc` with `k`
/// and `cap_adjustment`), as PVWatts version 8 uses: `k` is the relative error at
/// 200 W/m² (PVWatts uses 0.01). With `cap_adjustment` the correction is 0 at and above
/// 1000 W/m². Negative results become 0.
#[must_use]
pub fn pvwatts_dc_marion(
    effective_w_m2: f64,
    t_cell_c: f64,
    p_dc0_w: f64,
    gamma_pdc: f64,
    k: f64,
    cap_adjustment: bool,
) -> f64 {
    let e = effective_w_m2;
    let pdc = pvwatts_dc(e, t_cell_c, p_dc0_w, gamma_pdc);
    let err =
        if e <= 200.0 { k * (1.0 - powi(1.0 - e / 200.0, 4)) } else { k * (1000.0 - e) / (1000.0 - 200.0) };
    let err = if cap_adjustment && e >= 1000.0 { 0.0 } else { err };
    let pdc = pdc - p_dc0_w * err;
    if pdc < 0.0 { 0.0 } else { pdc }
}

/// The reference efficiency of the PVWatts inverter curve, 0.9637 (pvlib's
/// `eta_inv_ref`).
pub const PVWATTS_ETA_REF: f64 = 0.9637;

/// Unclipped AC power and the efficiency at `p_dc_w`.
pub(crate) fn pvwatts_inverter_parts(p_dc_w: f64, p_dc0_w: f64, eta_nom: f64) -> (f64, f64) {
    let zeta = p_dc_w / p_dc0_w;
    #[allow(clippy::float_cmp)]
    let inv = if p_dc_w == 0.0 { 0.0 } else { 0.0059 / zeta };
    let eta = eta_nom / PVWATTS_ETA_REF * (-0.0162 * zeta - inv + 0.9858);
    (eta * p_dc_w, eta)
}

/// AC power in W by the PVWatts inverter model (pvlib's `inverter.pvwatts`, Dobos 2014):
/// efficiency `η = η_nom / 0.9637 · (−0.0162 ζ − 0.0059 / ζ + 0.9858)` with `ζ = P_dc /
/// P_dc0`, output clipped to `[0, η_nom · P_dc0]`.
///
/// `p_dc0_w` is the inverter's DC input limit; its AC rating is `eta_nom · p_dc0_w`.
/// Ignores input voltage, temperature derating and night tare losses.
///
/// ```
/// use renewables::pv::pvwatts_inverter;
///
/// let ac = pvwatts_inverter(12_000.0, 8_333.3, 0.96);
/// assert!((ac - 8_000.0).abs() < 0.1); // clipped at the AC rating
/// ```
#[must_use]
pub fn pvwatts_inverter(p_dc_w: f64, p_dc0_w: f64, eta_nom: f64) -> f64 {
    let pac0 = eta_nom * p_dc0_w;
    let (ac, _) = pvwatts_inverter_parts(p_dc_w, p_dc0_w, eta_nom);
    maximum(0.0, minimum(pac0, ac))
}
