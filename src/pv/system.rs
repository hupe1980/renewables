//! The PV plant chain: arrays behind one inverter, with an optional export limit and horizon.

use super::temperature::{FAIMAN_U0, FAIMAN_U1, faiman};
use super::{Horizon, Losses, Mount, Rows, iam, pvwatts_dc, pvwatts_inverter_parts, rows};
use crate::error::check;
use crate::irradiance::{ALBEDO_DEFAULT, Components, PlaneOfArray, dirint, erbs, perez};
use crate::math::{clip, maximum, minimum};
use crate::sun::{SunPosition, incidence_deg};
use crate::{Error, Surface};

/// Which model set [`System`] runs. Required on every call, never defaulted: the choice
/// changes the number, so it is visible in the code.
///
/// | Step | `Settlement` | `Forecast` |
/// |---|---|---|
/// | Decomposition (GHI only) | [`erbs`](crate::irradiance::erbs) (pvlib `erbs`) | [`dirint`](crate::irradiance::dirint) (pvlib `dirint`), with [`Weather::with_stability`] when given |
/// | Transposition | [`perez`](crate::irradiance::perez) (pvlib `perez`, 1990 coefficients, Kasten–Young airmass) | the same |
/// | Ground reflection | pvlib `get_ground_diffuse` | the same |
/// | Incidence-angle modifier | [`iam::physical`] on the beam (pvlib `iam.physical`, as `ModelChain`) | the same |
/// | Cell temperature | [`faiman`](super::temperature::faiman) on the plane-of-array total | the same |
/// | DC, losses | [`pvwatts_dc`](super::pvwatts_dc), [`pvwatts_losses`](super::pvwatts_losses), per array | the same |
/// | Inverter | [`pvwatts_inverter`](super::pvwatts_inverter) on the arrays' sum (pvlib `pvwatts_multi`) | the same |
///
/// The grades differ in how they split GHI, and in what they promise.
/// **Settlement** is a fixed composition of pvlib functions that a counterparty can
/// reproduce with pvlib's `ModelChain(transposition_model='perez', aoi_model='physical')`,
/// frozen within a major version: use it for the module-plane irradiance `G_i` of a
/// lost-energy claim, in W/m² (divide by 1,000 for kW/m²).
/// **Forecast** takes the split that measurements favour, and may change in a minor version
/// when they favour another. On hourly data from ten German stations (2023 to 2025) its RMSE
/// against the light from measured components is 6.0 % on 30° east and west roofs, against
/// 7.5 % for Erbs, and 5.0 % against 5.4 % on 35° south roofs; without
/// [`Weather::with_stability`] 6.3 % and 5.4 %. The error of a GHI forecast comes on top.
///
/// Given components, both grades give the same numbers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Grade {
    /// Reproducible in pvlib, frozen within a major version.
    Settlement,
    /// The split measurements favour; may improve in a minor version.
    Forecast,
}

/// One PV array: modules on a fixed plane or a tracker, with their DC rating, temperature
/// coefficient, losses, ground albedo and Faiman coefficients.
///
/// ```
/// use renewables::{Surface, pv};
///
/// let roof = pv::Array::new(Surface::new(35.0, 180.0)?, 10_000.0)?
///     .with_gamma_pdc(-0.0035)?      // datasheet: −0.35 %/K
///     .with_albedo(0.2)?;
/// # Ok::<(), renewables::Error>(())
/// ```
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Array {
    mount: Mount,
    back: Option<(Rows, f64)>,
    p_dc0_w: f64,
    gamma_pdc: f64,
    losses: Losses,
    albedo: f64,
    u0: f64,
    u1: f64,
}

impl Array {
    /// The same array on another surface with another DC rating (for the fit).
    pub(super) const fn resized(self, surface: Surface, p_dc0_w: f64) -> Self {
        Self { mount: Mount::Fixed(surface), p_dc0_w, ..self }
    }

    /// An array on `mount`, a [`Surface`] or a [`Tracker`](super::Tracker), with a DC rating at
    /// STC of `p_dc0_w` watts (0 < P ≤ 10 GW).
    ///
    /// Defaults: γ = −0.004/K (typical crystalline silicon: set it from the datasheet),
    /// [`Losses::PVWATTS`], albedo [`ALBEDO_DEFAULT`], [`FAIMAN_U0`] and [`FAIMAN_U1`].
    ///
    /// # Errors
    ///
    /// When `p_dc0_w` is not finite or not in (0, 1e10].
    pub fn new(mount: impl Into<Mount>, p_dc0_w: f64) -> Result<Self, Error> {
        let p_dc0_w = positive("p_dc0_w", p_dc0_w, 1e10)?;
        Ok(Self {
            mount: mount.into(),
            back: None,
            p_dc0_w,
            gamma_pdc: -0.004,
            losses: Losses::PVWATTS,
            albedo: ALBEDO_DEFAULT,
            u0: FAIMAN_U0,
            u1: FAIMAN_U1,
        })
    }

    /// The power temperature coefficient in 1/K, from −0.02 to 0.01. A datasheet's
    /// −0.35 %/K is −0.0035.
    ///
    /// # Errors
    ///
    /// When not finite or out of range (a value like −0.35 is a percentage: divide by 100).
    pub fn with_gamma_pdc(self, gamma_pdc: f64) -> Result<Self, Error> {
        Ok(Self { gamma_pdc: check("gamma_pdc (1/K, not %/K)", gamma_pdc, -0.02, 0.01)?, ..self })
    }

    /// The system losses; each field in percent, 0 to 100.
    ///
    /// # Errors
    ///
    /// When a field is not finite or out of range; the error names the field.
    pub fn with_losses(self, losses: Losses) -> Result<Self, Error> {
        for (what, v) in losses.fields() {
            check(what, v, 0.0, 100.0)?;
        }
        Ok(Self { losses, ..self })
    }

    /// The ground albedo, 0 to 1.
    ///
    /// # Errors
    ///
    /// When not finite or out of range.
    pub fn with_albedo(self, albedo: f64) -> Result<Self, Error> {
        Ok(Self { albedo: check("albedo", albedo, 0.0, 1.0)?, ..self })
    }

    /// Faiman's coefficients for this mounting: `u0` in (0, 100] W/(m²·K), `u1` in
    /// [0, 50] W·s/(m³·K).
    ///
    /// # Errors
    ///
    /// When either is not finite or out of range.
    pub fn with_faiman(self, u0: f64, u1: f64) -> Result<Self, Error> {
        Ok(Self { u0: positive("u0", u0, 100.0)?, u1: check("u1", u1, 0.0, 50.0)?, ..self })
    }

    /// Modules that also convert the light on their back, standing in long rows.
    /// `bifaciality` is the back's rating over the front's, 0 to 1 (datasheets give 0.65 to
    /// 0.9); lower it for shade from posts and frames.
    ///
    /// The back's irradiance comes from [`infinite_sheds`](super::infinite_sheds); the front
    /// keeps the grade's transposition. Rows that shade each other's front belong in the
    /// shading loss, or avoid it by backtracking.
    ///
    /// # Errors
    ///
    /// When `bifaciality` is not finite or out of range.
    pub fn with_bifacial(self, rows: Rows, bifaciality: f64) -> Result<Self, Error> {
        Ok(Self { back: Some((rows, check("bifaciality", bifaciality, 0.0, 1.0)?)), ..self })
    }

    /// What the modules stand on.
    #[must_use]
    pub const fn mount(&self) -> Mount {
        self.mount
    }

    /// The rows and the bifaciality, for modules with a back side.
    #[must_use]
    pub const fn bifacial(&self) -> Option<(Rows, f64)> {
        self.back
    }

    /// DC rating at STC in W.
    #[must_use]
    pub const fn p_dc0_w(&self) -> f64 {
        self.p_dc0_w
    }

    /// Power temperature coefficient in 1/K.
    #[must_use]
    pub const fn gamma_pdc(&self) -> f64 {
        self.gamma_pdc
    }

    /// The losses.
    #[must_use]
    pub const fn losses(&self) -> Losses {
        self.losses
    }

    /// The ground albedo.
    #[must_use]
    pub const fn albedo(&self) -> f64 {
        self.albedo
    }

    /// Faiman's `(u0, u1)`.
    #[must_use]
    pub const fn faiman(&self) -> (f64, f64) {
        (self.u0, self.u1)
    }
}

/// A PVWatts inverter.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Inverter {
    p_dc0_w: f64,
    eta_nom: f64,
}

impl Inverter {
    /// A PVWatts inverter with an AC rating of `p_ac0_w` watts (0 < P ≤ 10 GW) and a
    /// nominal efficiency `eta_nom` in (0, 1] (datasheet "European" or "CEC" efficiency;
    /// PVWatts uses 0.96). Its DC limit is `p_ac0_w / eta_nom`.
    ///
    /// # Errors
    ///
    /// When either is not finite or out of range.
    pub fn pvwatts(p_ac0_w: f64, eta_nom: f64) -> Result<Self, Error> {
        let p_ac0_w = positive("p_ac0_w", p_ac0_w, 1e10)?;
        let eta_nom = positive("eta_nom", eta_nom, 1.0)?;
        Ok(Self { p_dc0_w: p_ac0_w / eta_nom, eta_nom })
    }

    /// DC input limit in W (pvlib's `pdc0`).
    #[must_use]
    pub const fn p_dc0_w(&self) -> f64 {
        self.p_dc0_w
    }

    /// AC rating in W.
    #[must_use]
    pub fn p_ac0_w(&self) -> f64 {
        self.eta_nom * self.p_dc0_w
    }

    /// Nominal efficiency.
    #[must_use]
    pub const fn eta_nom(&self) -> f64 {
        self.eta_nom
    }
}

/// The weather for one evaluation. Irradiance is either GHI alone (the grade's
/// decomposition splits it) or measured components.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Weather {
    irradiance: Irradiance,
    stability: Option<f64>,
    t_air_c: f64,
    wind_m_s: f64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Irradiance {
    Ghi(f64),
    Components(Components),
}

/// Which decomposition produced a [`Breakdown`]'s components.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Decomposition {
    /// [`erbs`](crate::irradiance::erbs) from GHI.
    Erbs,
    /// [`dirint`](crate::irradiance::dirint) from GHI, with the stability index if given.
    Dirint,
    /// None: the weather gave the components.
    Given,
}

impl Weather {
    /// GHI in W/m², air temperature in °C and wind speed in m/s at module height (a 10 m
    /// forecast wind is higher; the error is small next to the irradiance's).
    #[must_use]
    pub const fn from_ghi(ghi_w_m2: f64, t_air_c: f64, wind_m_s: f64) -> Self {
        Self { irradiance: Irradiance::Ghi(ghi_w_m2), stability: None, t_air_c, wind_m_s }
    }

    /// How unsteady the sky is around this GHI:
    /// [`irradiance::stability_index`](crate::irradiance::stability_index) of the value
    /// before, this one and the value after. [`Grade::Forecast`] then splits GHI better,
    /// most of all on east and west roofs. `None`, the default, for a value on its own.
    ///
    /// [`Grade::Settlement`] ignores it, and so does weather
    /// [`from_components`](Self::from_components), which needs no split.
    ///
    /// ```
    /// use renewables::{Site, Surface, UtcTime, irradiance, pv, sun};
    /// let site = Site::new(52.52, 13.40, 34.0)?;
    /// let start = UtcTime::from_ymd_hms(2026, 6, 21, 8, 0, 0)?.unix_seconds();
    /// let hour = |k: i64| sun::position_during(site, UtcTime::from_unix(start + 3600 * k), UtcTime::from_unix(start + 3600 * (k + 1)));
    /// // Hourly means of the forecast, from 08:00 UTC.
    /// let series = [(420.0, hour(0)), (610.0, hour(1)), (450.0, hour(2))];
    /// let [before, now, after] = series;
    ///
    /// let stability = irradiance::stability_index(now, Some(before), Some(after));
    /// let weather = pv::Weather::from_ghi(now.0, 22.0, 2.0).with_stability(stability);
    /// let plant = pv::System::new([pv::Array::new(Surface::new(30.0, 90.0)?, 10_000.0)?], pv::Inverter::pvwatts(8_000.0, 0.96)?);
    /// let b = plant.breakdown(now.1, weather, pv::Grade::Forecast);
    /// assert_eq!(b.decomposition, pv::Decomposition::Dirint);
    /// # Ok::<(), renewables::Error>(())
    /// ```
    #[must_use]
    pub const fn with_stability(self, stability: Option<f64>) -> Self {
        Self { stability, ..self }
    }

    /// The decomposition `grade` runs on this weather.
    const fn decomposition(&self, grade: Grade) -> Decomposition {
        match (self.irradiance, grade) {
            (Irradiance::Components(_), _) => Decomposition::Given,
            (Irradiance::Ghi(_), Grade::Forecast) => Decomposition::Dirint,
            (Irradiance::Ghi(_), Grade::Settlement) => Decomposition::Erbs,
        }
    }

    /// Measured or forecast components (GHI, DNI, DHI), air temperature in °C and wind in m/s.
    /// The decomposition is skipped.
    #[must_use]
    pub const fn from_components(components: Components, t_air_c: f64, wind_m_s: f64) -> Self {
        Self { irradiance: Irradiance::Components(components), stability: None, t_air_c, wind_m_s }
    }

    /// Air temperature in °C.
    #[must_use]
    pub const fn t_air_c(&self) -> f64 {
        self.t_air_c
    }

    /// Wind speed in m/s.
    #[must_use]
    pub const fn wind_m_s(&self) -> f64 {
        self.wind_m_s
    }
}

/// One array's part of an evaluation.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ArrayBreakdown {
    /// The modules' plane: the array's own, or the tracker's for this sun.
    pub surface: Surface,
    /// Irradiance on the array's plane, by origin (beam and circumsolar are 0 while a
    /// horizon hides the sun).
    pub poa: PlaneOfArray,
    /// Incidence-angle modifier applied to the beam ([`iam::physical`]).
    pub iam: f64,
    /// What the light on the back adds, W/m² on the front: the back's irradiance after its
    /// incidence-angle modifier, times the bifaciality. 0 without a back side.
    pub back_w_m2: f64,
    /// Irradiance the cells convert, W/m²: `beam · iam + circumsolar + sky + ground + back`.
    pub effective_w_m2: f64,
    /// Cell temperature in °C (from the plane-of-array total and the back's part).
    pub cell_temperature_c: f64,
    /// DC power before losses, W.
    pub dc_w: f64,
    /// DC power after the array's losses, W.
    pub dc_after_losses_w: f64,
}

impl ArrayBreakdown {
    /// A slot the plant does not use ([`System::from_slice`] with fewer arrays than its
    /// capacity): every value 0.
    pub const UNUSED: Self = Self {
        surface: Surface::HORIZONTAL,
        poa: PlaneOfArray::NIGHT,
        iam: 0.0,
        back_w_m2: 0.0,
        effective_w_m2: 0.0,
        cell_temperature_c: 0.0,
        dc_w: 0.0,
        dc_after_losses_w: 0.0,
    };
}

/// Every intermediate value of one evaluation, in the order the chain computes them.
/// `ac_w` is what [`System::ac_power`] returns.
///
/// Irradiances and powers are means over the interval the sun stands for: with a sunlit
/// fraction below 1 ([`sun::position_during`](crate::sun::position_during)) they are the
/// values while the sun is up, multiplied by the fraction. Temperatures and efficiencies
/// are those while the sun is up.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Breakdown<const N: usize = 1> {
    /// The sun position used.
    pub sun: SunPosition,
    /// The irradiance components (decomposed from GHI, or as given).
    pub components: Components,
    /// How the components were obtained.
    pub decomposition: Decomposition,
    /// `true` when the system's horizon hides the sun: beam and circumsolar are 0.
    pub horizon_hides_sun: bool,
    /// Each array, in the order given to [`System::new`] or [`System::from_slice`]; slots
    /// past the plant's array count are [`ArrayBreakdown::UNUSED`].
    pub arrays: [ArrayBreakdown; N],
    /// DC power into the inverter, W: the sum of the arrays' DC after losses.
    pub dc_w: f64,
    /// Inverter efficiency at this input (before clipping), 0 when the input is 0.
    pub inverter_efficiency: f64,
    /// Power the inverter could not convert because of its AC rating, W.
    pub clipped_w: f64,
    /// Inverter output, W.
    pub ac_inverter_w: f64,
    /// Power withheld by the export limit, W.
    pub curtailed_w: f64,
    /// AC power delivered, W.
    pub ac_w: f64,
}

/// A PV plant: up to `N` arrays behind one inverter, with an optional export limit and
/// horizon. [`System::new`] takes exactly `N`; [`System::from_slice`] takes 1 to `N`
/// arrays known only at run time (a plant read from a file), with one type for every count.
///
/// ```
/// use renewables::{Site, Surface, UtcTime, pv, sun};
///
/// let site = Site::new(52.52, 13.40, 34.0)?;
/// let east = pv::Array::new(Surface::new(30.0, 90.0)?, 5_000.0)?;
/// let west = pv::Array::new(Surface::new(30.0, 270.0)?, 5_000.0)?;
/// let plant = pv::System::new([east, west], pv::Inverter::pvwatts(8_000.0, 0.96)?);
///
/// let sun = sun::position(site, UtcTime::from_ymd_hms(2026, 6, 21, 6, 0, 0)?);
/// let b = plant.breakdown(sun, pv::Weather::from_ghi(500.0, 18.0, 2.0), pv::Grade::Forecast);
/// let [e, w] = b.arrays;
/// assert!(e.dc_w > w.dc_w); // the morning sun is in the east
/// assert_eq!(b.dc_w, e.dc_after_losses_w + w.dc_after_losses_w);
/// # Ok::<(), renewables::Error>(())
/// ```
///
/// One array is a list of one: `pv::System::new([roof], inverter)`, of type `pv::System`.
///
/// A plant read from a configuration, with up to four planes:
///
/// ```
/// use renewables::{Surface, pv};
/// # fn planes() -> Result<Vec<pv::Array>, renewables::Error> {
/// #     Ok(vec![pv::Array::new(Surface::new(30.0, 90.0)?, 5_000.0)?, pv::Array::new(Surface::new(30.0, 270.0)?, 5_000.0)?])
/// # }
/// let planes: Vec<pv::Array> = planes()?;
/// let plant = pv::System::<4>::from_slice(&planes, pv::Inverter::pvwatts(8_000.0, 0.96)?)?;
/// assert_eq!(plant.arrays().len(), 2);
/// assert!(pv::System::<4>::from_slice(&[], pv::Inverter::pvwatts(8_000.0, 0.96)?).is_err());
/// # Ok::<(), renewables::Error>(())
/// ```
///
/// The grade is required:
///
/// ```compile_fail
/// # use renewables::{Site, Surface, UtcTime, pv, sun};
/// # let plant = pv::System::new([pv::Array::new(Surface::HORIZONTAL, 1.0).unwrap()], pv::Inverter::pvwatts(1.0, 0.96).unwrap());
/// # let sun = sun::position(Site::new(0.0, 0.0, 0.0).unwrap(), UtcTime::UNIX_EPOCH);
/// let p = plant.ac_power(sun, pv::Weather::from_ghi(800.0, 20.0, 1.0)); // no grade: does not build
/// ```
///
/// A plant without arrays does not build either:
///
/// ```compile_fail
/// # use renewables::pv;
/// let plant = pv::System::<0>::new([], pv::Inverter::pvwatts(1.0, 0.96).unwrap());
/// ```
///
/// Nor with a capacity of none:
///
/// ```compile_fail
/// # use renewables::pv;
/// let plant = pv::System::<0>::from_slice(&[], pv::Inverter::pvwatts(1.0, 0.96).unwrap());
/// ```
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct System<const N: usize = 1> {
    pub(super) arrays: [Array; N],
    /// Arrays in use, 1 to `N`; the slots after them are never evaluated.
    pub(super) len: usize,
    pub(super) inverter: Inverter,
    pub(super) export_limit_w: Option<f64>,
    pub(super) horizon: Option<Horizon>,
}

impl<const N: usize> System<N> {
    /// A plant from its arrays and their inverter, without an export limit or horizon.
    #[must_use]
    pub const fn new(arrays: [Array; N], inverter: Inverter) -> Self {
        const { assert!(N > 0, "a pv::System needs at least one array") };
        Self { arrays, len: N, inverter, export_limit_w: None, horizon: None }
    }

    /// A plant from 1 to `N` arrays, in order, and their inverter: `N` is the capacity, the
    /// slice's length the plant. Equal in every output to [`new`](Self::new) with the same
    /// arrays; the breakdown's slots past them are [`ArrayBreakdown::UNUSED`].
    ///
    /// # Errors
    ///
    /// [`Error::OutOfRange`] (`"arrays"`) for an empty slice or more than `N` arrays.
    pub fn from_slice(arrays: &[Array], inverter: Inverter) -> Result<Self, Error> {
        const { assert!(N > 0, "a pv::System needs at least one array") };
        let len = arrays.len();
        let Some(&first) = arrays.first().filter(|_| len <= N) else {
            #[allow(clippy::cast_precision_loss)]
            return Err(Error::OutOfRange { what: "arrays", value: len as f64, min: 1.0, max: N as f64 });
        };
        let mut slots = [first; N];
        for (slot, a) in slots.iter_mut().zip(arrays) {
            *slot = *a;
        }
        Ok(Self { arrays: slots, len, inverter, export_limit_w: None, horizon: None })
    }

    /// Caps the delivered AC power at `limit_w` watts (≥ 0): a grid connection limit, or a
    /// feed-in cap such as 60 % of the DC rating.
    ///
    /// # Errors
    ///
    /// When `limit_w` is negative, NaN or infinite.
    pub fn with_export_limit(self, limit_w: f64) -> Result<Self, Error> {
        Ok(Self { export_limit_w: Some(check("export_limit_w", limit_w, 0.0, f64::MAX)?), ..self })
    }

    /// The skyline around the site: beam and circumsolar light are removed on every array
    /// while it hides the sun.
    #[must_use]
    pub const fn with_horizon(self, horizon: Horizon) -> Self {
        Self { horizon: Some(horizon), ..self }
    }

    /// The arrays, in order: `N` from [`new`](Self::new), the slice's from
    /// [`from_slice`](Self::from_slice).
    #[must_use]
    pub fn arrays(&self) -> &[Array] {
        self.arrays.get(..self.len).unwrap_or(&self.arrays)
    }

    /// The inverter.
    #[must_use]
    pub const fn inverter(&self) -> &Inverter {
        &self.inverter
    }

    /// The export limit in W, if any.
    #[must_use]
    pub const fn export_limit_w(&self) -> Option<f64> {
        self.export_limit_w
    }

    /// The horizon, if any.
    #[must_use]
    pub const fn horizon(&self) -> Option<&Horizon> {
        self.horizon.as_ref()
    }

    /// AC power delivered in W, in `[0, f · min(AC rating, export limit)]` for a sunlit
    /// fraction `f`, or NaN when an input it depends on is NaN. Exactly 0 when the sun is
    /// down. For interval-mean weather, take the sun from
    /// [`sun::position_during`](crate::sun::position_during): the result is then the
    /// interval's mean power.
    #[must_use]
    pub fn ac_power(&self, sun: SunPosition, weather: Weather, grade: Grade) -> f64 {
        self.run(sun, weather, grade, |_, _| {}).ac_w
    }

    /// Every intermediate value of [`ac_power`](Self::ac_power).
    #[must_use]
    pub fn breakdown(&self, sun: SunPosition, weather: Weather, grade: Grade) -> Breakdown<N> {
        let mut arrays = [ArrayBreakdown::UNUSED; N];
        let plant = self.run(sun, weather, grade, |i, array| {
            if let Some(slot) = arrays.get_mut(i) {
                *slot = array;
            }
        });
        Breakdown {
            sun: plant.sun,
            components: plant.components,
            decomposition: plant.decomposition,
            horizon_hides_sun: plant.horizon_hides_sun,
            arrays,
            dc_w: plant.dc_w,
            inverter_efficiency: plant.inverter_efficiency,
            clipped_w: plant.clipped_w,
            ac_inverter_w: plant.ac_inverter_w,
            curtailed_w: plant.curtailed_w,
            ac_w: plant.ac_w,
        }
    }

    /// The chain. Hands each array's part to `keep` and returns the plant's, so
    /// [`ac_power`](Self::ac_power) need not store the arrays.
    fn run(
        &self,
        sun: SunPosition,
        weather: Weather,
        grade: Grade,
        mut keep: impl FnMut(usize, ArrayBreakdown),
    ) -> Breakdown<0> {
        let known = !(sun.apparent_elevation_deg.is_nan() || sun.azimuth_deg.is_nan());
        let f = clip(sun.sunlit_fraction, 0.0, 1.0);
        #[allow(clippy::float_cmp)]
        let dark = f == 0.0;
        if known && (!sun.is_up() || dark) {
            for (i, a) in self.arrays().iter().enumerate() {
                let (surface, cell_temperature_c) = (a.mount.surface(sun), weather.t_air_c);
                keep(i, ArrayBreakdown { surface, cell_temperature_c, ..ArrayBreakdown::UNUSED });
            }
            return Breakdown {
                sun,
                components: Components::NIGHT,
                decomposition: weather.decomposition(grade),
                horizon_hides_sun: false,
                arrays: [],
                dc_w: 0.0,
                inverter_efficiency: 0.0,
                clipped_w: 0.0,
                ac_inverter_w: 0.0,
                curtailed_w: 0.0,
                ac_w: 0.0,
            };
        }
        let (components, decomposition) = sunlit_components(sun, weather, grade, f);
        let hidden = self.horizon.as_ref().is_some_and(|h| h.hides(sun));
        let mut dc_w = 0.0;
        for (i, array) in self.arrays().iter().enumerate() {
            let a = array_chain(array, components, sun, weather, hidden);
            dc_w += a.dc_after_losses_w;
            keep(
                i,
                ArrayBreakdown {
                    poa: a.poa.scaled(f),
                    back_w_m2: a.back_w_m2 * f,
                    effective_w_m2: a.effective_w_m2 * f,
                    dc_w: a.dc_w * f,
                    dc_after_losses_w: a.dc_after_losses_w * f,
                    ..a
                },
            );
        }

        let inv = &self.inverter;
        let (unclipped, eta) = pvwatts_inverter_parts(dc_w, inv.p_dc0_w, inv.eta_nom);
        let ac_inverter_w = maximum(0.0, minimum(inv.p_ac0_w(), unclipped));
        let clipped_w = maximum(unclipped - inv.p_ac0_w(), 0.0);
        let ac_w = match self.export_limit_w {
            Some(limit) => minimum(ac_inverter_w, limit),
            None => ac_inverter_w,
        };
        #[allow(clippy::float_cmp)]
        let no_input = dc_w == 0.0;
        Breakdown {
            sun,
            components: Components {
                ghi: components.ghi * f,
                dni: components.dni * f,
                dhi: components.dhi * f,
            },
            decomposition,
            horizon_hides_sun: hidden,
            arrays: [],
            dc_w: dc_w * f,
            inverter_efficiency: if no_input { 0.0 } else { eta },
            clipped_w: clipped_w * f,
            ac_inverter_w: ac_inverter_w * f,
            curtailed_w: (ac_inverter_w - ac_w) * f,
            ac_w: ac_w * f,
        }
    }
}

/// The components while the sun is up, from an interval mean over a sunlit fraction `f`
/// (exactly the input when f = 1), and the split that produced them.
pub(super) fn sunlit_components(
    sun: SunPosition,
    weather: Weather,
    grade: Grade,
    f: f64,
) -> (Components, Decomposition) {
    let decomposition = weather.decomposition(grade);
    let components = match weather.irradiance {
        Irradiance::Components(c) => Components { ghi: c.ghi / f, dni: c.dni / f, dhi: c.dhi / f },
        Irradiance::Ghi(ghi) => match grade {
            Grade::Settlement => erbs(ghi / f, sun),
            Grade::Forecast => dirint(ghi / f, sun, weather.stability),
        },
    };
    (components, decomposition)
}

/// One array from the components to its DC after losses.
pub(super) fn array_chain(
    a: &Array,
    components: Components,
    sun: SunPosition,
    weather: Weather,
    hidden: bool,
) -> ArrayBreakdown {
    let surface = a.mount.surface(sun);
    let glass = |s| iam::physical(incidence_deg(sun, s), iam::PHYSICAL_N, iam::PHYSICAL_K, iam::PHYSICAL_L);
    let poa = perez(components, sun, surface, a.albedo);
    let iam = glass(surface);
    let poa = if hidden { PlaneOfArray { beam: 0.0, circumsolar: 0.0, ..poa } } else { poa };
    let mut total = poa.total();
    let mut effective_w_m2 = poa.beam * iam + (poa.sky_diffuse + poa.circumsolar) + poa.ground_diffuse;
    let mut back_w_m2 = 0.0;
    if let Some((rows, bifaciality)) = a.back {
        let behind = rows::behind(surface);
        let (light, _) = rows::side(components, sun, behind, rows, a.albedo);
        let direct = if hidden { 0.0 } else { (light.beam + light.circumsolar) * glass(behind) };
        back_w_m2 = (direct + light.sky_diffuse + light.ground_diffuse) * bifaciality;
        total += back_w_m2;
        effective_w_m2 += back_w_m2;
    }
    let cell_temperature_c = faiman(total, weather.t_air_c, weather.wind_m_s, a.u0, a.u1);
    let dc_w = pvwatts_dc(effective_w_m2, cell_temperature_c, a.p_dc0_w, a.gamma_pdc);
    let dc_after_losses_w = dc_w * (1.0 - a.losses.total_percent() / 100.0);
    ArrayBreakdown {
        surface,
        poa,
        iam,
        back_w_m2,
        effective_w_m2,
        cell_temperature_c,
        dc_w,
        dc_after_losses_w,
    }
}

fn positive(what: &'static str, value: f64, max: f64) -> Result<f64, Error> {
    let v = check(what, value, 0.0, max)?;
    if v > 0.0 { Ok(v) } else { Err(Error::OutOfRange { what, value, min: f64::MIN_POSITIVE, max }) }
}
