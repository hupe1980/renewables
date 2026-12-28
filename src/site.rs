//! [`Site`] and [`Surface`]: where a plant is and how a plane faces.

use crate::Error;
use crate::error::check;

/// Where a plant is: latitude and longitude in degrees (WGS 84), altitude in metres above
/// sea level.
///
/// ```
/// use renewables::Site;
///
/// let berlin = Site::new(52.52, 13.40, 34.0)?;
/// assert!(Site::new(13.40, 252.52, 34.0).is_err()); // swapped by mistake: refused
/// # Ok::<(), renewables::Error>(())
/// ```
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Site {
    latitude_deg: f64,
    longitude_deg: f64,
    altitude_m: f64,
}

impl Site {
    /// A site from latitude (−90 to 90, north positive), longitude (−180 to 180, east
    /// positive) and altitude (−500 to 9,000 m).
    ///
    /// # Errors
    ///
    /// [`Error::NotFinite`] or [`Error::OutOfRange`], naming the value and its range.
    pub fn new(latitude_deg: f64, longitude_deg: f64, altitude_m: f64) -> Result<Self, Error> {
        Ok(Self {
            latitude_deg: check("latitude_deg", latitude_deg, -90.0, 90.0)?,
            longitude_deg: check("longitude_deg", longitude_deg, -180.0, 180.0)?,
            altitude_m: check("altitude_m", altitude_m, -500.0, 9_000.0)?,
        })
    }

    /// Latitude in degrees, north positive.
    #[must_use]
    pub const fn latitude_deg(self) -> f64 {
        self.latitude_deg
    }

    /// Longitude in degrees, east positive.
    #[must_use]
    pub const fn longitude_deg(self) -> f64 {
        self.longitude_deg
    }

    /// Altitude in metres above sea level.
    #[must_use]
    pub const fn altitude_m(self) -> f64 {
        self.altitude_m
    }
}

/// How a plane faces: tilt from horizontal and azimuth from north, clockwise, in degrees.
///
/// South is 180°, east 90°, west 270° (pvlib's convention). A tilt of 0° is horizontal,
/// 90° vertical; above 90° the plane faces downward.
///
/// ```
/// use renewables::Surface;
///
/// let south_roof = Surface::new(35.0, 180.0)?;
/// let flat = Surface::HORIZONTAL;
/// assert!(Surface::new(35.0, 360.0).is_err()); // north is 0°, not 360°
/// # Ok::<(), renewables::Error>(())
/// ```
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Surface {
    tilt_deg: f64,
    azimuth_deg: f64,
}

impl Surface {
    /// A horizontal plane (tilt 0°, azimuth 180°).
    pub const HORIZONTAL: Self = Self { tilt_deg: 0.0, azimuth_deg: 180.0 };

    /// A plane from tilt (0 to 180°) and azimuth (0 to 360°, exclusive; north 0°, clockwise).
    ///
    /// # Errors
    ///
    /// [`Error::NotFinite`] or [`Error::OutOfRange`], naming the value and its range.
    pub fn new(tilt_deg: f64, azimuth_deg: f64) -> Result<Self, Error> {
        let tilt_deg = check("tilt_deg", tilt_deg, 0.0, 180.0)?;
        let azimuth_deg = check("azimuth_deg", azimuth_deg, 0.0, 360.0)?;
        if azimuth_deg >= 360.0 {
            return Err(Error::OutOfRange {
                what: "azimuth_deg (360 is north: use 0)",
                value: azimuth_deg,
                min: 0.0,
                max: 359.999_999,
            });
        }
        Ok(Self { tilt_deg, azimuth_deg })
    }

    /// A plane computed from valid parts, or NaN from an unknown sun.
    pub(crate) const fn unchecked(tilt_deg: f64, azimuth_deg: f64) -> Self {
        Self { tilt_deg, azimuth_deg }
    }

    /// Tilt from horizontal in degrees.
    #[must_use]
    pub const fn tilt_deg(self) -> f64 {
        self.tilt_deg
    }

    /// Azimuth from north, clockwise, in degrees.
    #[must_use]
    pub const fn azimuth_deg(self) -> f64 {
        self.azimuth_deg
    }
}
