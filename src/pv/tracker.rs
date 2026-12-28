//! Single-axis trackers, and what an array stands on.

use crate::error::{Error, check};
use crate::math::{acos, atan2, clip, cosd, deg, pymod, sind};
use crate::site::Surface;
use crate::sun::SunPosition;

/// A single-axis tracker: long rows that turn about one axis to follow the sun (pvlib's
/// `tracking.singleaxis`, Anderson and Mikofski 2020).
///
/// ```
/// use renewables::{Site, UtcTime, pv, sun};
///
/// // A horizontal north–south axis, ±60°, rows spaced at 2.5 times the module length.
/// let tracker = pv::Tracker::new(0.0, 180.0, 60.0)?.with_backtracking(0.4, 0.0)?;
///
/// let site = Site::new(37.4, -6.0, 10.0)?;
/// let morning = sun::position(site, UtcTime::from_ymd_hms(2026, 6, 21, 8, 0, 0)?);
/// assert!((tracker.surface(morning).azimuth_deg() - 90.0).abs() < 1e-9); // faces east
/// assert!(tracker.rotation_deg(morning) < -40.0);
///
/// let plant = pv::System::new([pv::Array::new(tracker, 100_000.0)?], pv::Inverter::pvwatts(80_000.0, 0.98)?);
/// assert!(plant.ac_power(morning, pv::Weather::from_ghi(420.0, 25.0, 2.0), pv::Grade::Forecast) > 40_000.0);
/// # Ok::<(), renewables::Error>(())
/// ```
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Tracker {
    axis_tilt_deg: f64,
    axis_azimuth_deg: f64,
    max_angle_deg: f64,
    backtracking: Option<(f64, f64)>,
}

impl Tracker {
    /// A tracker from its axis (tilt 0 to 90° from horizontal, azimuth of the axis' lower end
    /// from north, 0 to 360° exclusive) and the largest rotation to either side (above 0 to
    /// 90°). It follows the sun without regard to the next row: see
    /// [`with_backtracking`](Self::with_backtracking).
    ///
    /// # Errors
    ///
    /// [`Error::NotFinite`] or [`Error::OutOfRange`], naming the value and its range.
    pub fn new(axis_tilt_deg: f64, axis_azimuth_deg: f64, max_angle_deg: f64) -> Result<Self, Error> {
        Ok(Self {
            axis_tilt_deg: check("axis_tilt_deg", axis_tilt_deg, 0.0, 90.0)?,
            axis_azimuth_deg: check("axis_azimuth_deg", axis_azimuth_deg, 0.0, 359.999_999)?,
            max_angle_deg: check("max_angle_deg", max_angle_deg, f64::MIN_POSITIVE, 90.0)?,
            backtracking: None,
        })
    }

    /// Turns the rows back while the sun is low, so that none shades the next. `gcr` is the
    /// module length across the row divided by the row spacing (above 0 to 1),
    /// `cross_axis_tilt_deg` the slope of the ground from row to row (−89 to 89°, 0 on level
    /// ground, positive as a positive rotation).
    ///
    /// # Errors
    ///
    /// When either is not finite or out of range.
    pub fn with_backtracking(self, gcr: f64, cross_axis_tilt_deg: f64) -> Result<Self, Error> {
        let gcr = check("gcr", gcr, f64::MIN_POSITIVE, 1.0)?;
        let cross = check("cross_axis_tilt_deg", cross_axis_tilt_deg, -89.0, 89.0)?;
        Ok(Self { backtracking: Some((gcr, cross)), ..self })
    }

    /// The rotation about the axis in degrees: 0 flat across the axis, positive clockwise
    /// seen along the axis' azimuth (for a south axis, positive faces west). 0 at night; NaN
    /// for an unknown sun.
    #[must_use]
    pub fn rotation_deg(&self, sun: SunPosition) -> f64 {
        let z = sun.apparent_zenith_deg();
        if z.is_nan() || sun.azimuth_deg.is_nan() {
            return f64::NAN;
        }
        if !sun.is_up() {
            return 0.0;
        }
        // The sun in the axis' frame, projected onto the plane across the axis.
        let (sx, sy, sz) = (sind(z) * sind(sun.azimuth_deg), sind(z) * cosd(sun.azimuth_deg), cosd(z));
        let (sa, ca) = (sind(self.axis_azimuth_deg), cosd(self.axis_azimuth_deg));
        let st = sind(self.axis_tilt_deg);
        let ideal =
            deg(atan2(sx * ca - sy * sa, sx * sa * st + sy * st * ca + sz * cosd(self.axis_tilt_deg)));
        let mut rotation = ideal;
        if let Some((gcr, cross)) = self.backtracking {
            let reach = (1.0 / (gcr * cosd(cross)) * cosd(ideal - cross)).abs();
            if reach < 1.0 {
                let back = deg(acos(reach));
                rotation = if ideal > 0.0 {
                    ideal - back
                } else if ideal < 0.0 {
                    ideal + back
                } else {
                    ideal
                };
            }
        }
        clip(rotation, -self.max_angle_deg, self.max_angle_deg)
    }

    /// The modules' plane for this sun. At night the rows lie flat.
    #[must_use]
    pub fn surface(&self, sun: SunPosition) -> Surface {
        let rotation = self.rotation_deg(sun);
        let tilt = deg(acos(cosd(rotation) * cosd(self.axis_tilt_deg)));
        let (sa, ca) = (sind(-self.axis_azimuth_deg), cosd(-self.axis_azimuth_deg));
        let (st, x_rot, z_rot) = (sind(-self.axis_tilt_deg), sind(rotation), cosd(rotation));
        #[allow(clippy::float_cmp)]
        let azimuth = if tilt == 0.0 {
            self.axis_azimuth_deg - 90.0
        } else {
            deg(atan2(sa * st * z_rot + ca * x_rot, sa * x_rot - ca * st * z_rot))
        };
        let azimuth = pymod(azimuth, 360.0);
        Surface::unchecked(tilt, if azimuth >= 360.0 { 0.0 } else { azimuth })
    }

    /// Tilt of the axis from horizontal in degrees.
    #[must_use]
    pub const fn axis_tilt_deg(&self) -> f64 {
        self.axis_tilt_deg
    }

    /// Azimuth of the axis in degrees.
    #[must_use]
    pub const fn axis_azimuth_deg(&self) -> f64 {
        self.axis_azimuth_deg
    }

    /// Largest rotation to either side in degrees.
    #[must_use]
    pub const fn max_angle_deg(&self) -> f64 {
        self.max_angle_deg
    }

    /// `(gcr, cross_axis_tilt_deg)` when backtracking.
    #[must_use]
    pub const fn backtracking(&self) -> Option<(f64, f64)> {
        self.backtracking
    }
}

/// What an array's modules stand on. [`Array::new`](super::Array::new) takes a [`Surface`]
/// or a [`Tracker`] directly.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Mount {
    /// A roof, a façade, a rack: the plane never changes.
    Fixed(Surface),
    /// Rows that follow the sun.
    Tracker(Tracker),
}

impl Mount {
    /// The modules' plane for this sun.
    #[must_use]
    pub fn surface(&self, sun: SunPosition) -> Surface {
        match self {
            Self::Fixed(surface) => *surface,
            Self::Tracker(tracker) => tracker.surface(sun),
        }
    }
}

impl From<Surface> for Mount {
    fn from(surface: Surface) -> Self {
        Self::Fixed(surface)
    }
}

impl From<Tracker> for Mount {
    fn from(tracker: Tracker) -> Self {
        Self::Tracker(tracker)
    }
}
