//! The horizon around a site: hills, trees and buildings that hide the low sun.

use core::fmt;
use core::num::NonZeroUsize;

use crate::Error;
use crate::math::{floor, pymod};
use crate::sun::SunPosition;

const MAX_POINTS: usize = 360;

/// A horizon profile: the elevation of the skyline at evenly spaced azimuths, from north
/// clockwise, linearly interpolated and wrapping through north.
///
/// While the sun is at or below the skyline, `pv::System` removes the beam and the
/// circumsolar light on every array; the rest of the sky's diffuse light and the ground
/// reflection stay (as PVGIS does). Profiles come from PVGIS (`printhorizon`, 48 points at
/// 7.5°), phone apps or a survey.
///
/// ```
/// use renewables::pv::Horizon;
///
/// // A hill to the east: 15° from 60° to 120°, 2° elsewhere (36 points, one per 10°).
/// let mut skyline = [2.0; 36];
/// skyline[6..=12].fill(15.0);
/// let horizon = Horizon::new(&skyline)?;
/// assert_eq!(horizon.elevation_deg(90.0), 15.0);
/// assert!((horizon.elevation_deg(55.0) - 8.5).abs() < 1e-9); // halfway between 2° and 15°
/// # Ok::<(), renewables::Error>(())
/// ```
///
/// Ignores the diffuse light the obstacles block (a sky-view factor) and light they reflect.
#[derive(Clone, Copy, PartialEq)]
pub struct Horizon {
    elevations: [f32; MAX_POINTS],
    len: NonZeroUsize,
}

impl Horizon {
    /// A profile from 1 to 360 elevations in degrees, the first at north (0°), the rest
    /// evenly spaced clockwise. Each must be finite and at least 0° and below 90°.
    ///
    /// # Errors
    ///
    /// When the profile is empty or longer than 360, or an elevation is not finite or out of
    /// range; the error names the value.
    pub fn new(elevations_deg: &[f64]) -> Result<Self, Error> {
        let count = elevations_deg.len();
        let len = NonZeroUsize::new(count).filter(|n| n.get() <= MAX_POINTS).ok_or(Error::OutOfRange {
            what: "horizon points",
            value: count as f64,
            min: 1.0,
            max: MAX_POINTS as f64,
        })?;
        let mut elevations = [0.0; MAX_POINTS];
        for (slot, &e) in elevations.iter_mut().zip(elevations_deg) {
            if !e.is_finite() {
                return Err(Error::NotFinite { what: "horizon_deg", value: e });
            }
            if !(0.0..90.0).contains(&e) {
                return Err(Error::OutOfRange {
                    what: "horizon_deg (below 90)",
                    value: e,
                    min: 0.0,
                    max: 90.0,
                });
            }
            #[allow(clippy::cast_possible_truncation)]
            {
                *slot = e as f32;
            }
        }
        Ok(Self { elevations, len })
    }

    /// The skyline's elevation in degrees at an azimuth (degrees from north, any value:
    /// it wraps). NaN for a NaN azimuth.
    #[must_use]
    pub fn elevation_deg(&self, azimuth_deg: f64) -> f64 {
        let n = self.len.get();
        let x = pymod(azimuth_deg, 360.0) / 360.0 * n as f64;
        let i = floor(x);
        let frac = x - i;
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let i0 = (i as usize) % self.len;
        let i1 = (i0 + 1) % self.len;
        let at = |k: usize| self.elevations.get(k).map_or(f64::NAN, |&e| f64::from(e));
        let (e0, e1) = (at(i0), at(i1));
        e0 + (e1 - e0) * frac
    }

    /// `true` when the sun is at or below the skyline: its apparent elevation is not above
    /// the horizon at its azimuth. `false` for a NaN position.
    #[must_use]
    pub fn hides(&self, sun: SunPosition) -> bool {
        sun.apparent_elevation_deg <= self.elevation_deg(sun.azimuth_deg)
    }

    /// The elevations as given (rounded to `f32`).
    pub fn points(&self) -> impl Iterator<Item = f64> + '_ {
        self.elevations.iter().take(self.len.get()).map(|&e| f64::from(e))
    }
}

impl fmt::Debug for Horizon {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("Horizon").field(&format_args!("{} points", self.len)).finish()
    }
}
