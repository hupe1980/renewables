//! Both sides of long parallel rows of modules.

use crate::error::{Error, check};
use crate::irradiance::{Components, PlaneOfArray, night};
use crate::math::{atan2, ceil, cosd, deg, maximum, minimum, pymod, sind, sqrt, tand};
use crate::site::Surface;
use crate::sun::{SunPosition, cos_incidence};

/// Long parallel rows on level ground: the geometry that decides how much light reaches the
/// back of the modules.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rows {
    width_m: f64,
    pitch_m: f64,
    height_m: f64,
}

impl Rows {
    /// Rows from the module length across the row, the spacing from row to row (at least the
    /// length) and the height of the row's centre above the ground (up to ten spacings), in
    /// metres.
    ///
    /// # Errors
    ///
    /// When a length is not finite, not above 0 or out of range.
    pub fn new(width_m: f64, pitch_m: f64, height_m: f64) -> Result<Self, Error> {
        let pitch_m = check("pitch_m", pitch_m, 1e-3, 1e4)?;
        Ok(Self {
            width_m: check("width_m", width_m, 1e-3 * pitch_m, pitch_m)?,
            pitch_m,
            height_m: check("height_m", height_m, 1e-3 * pitch_m, 10.0 * pitch_m)?,
        })
    }

    /// Module length across the row in metres.
    #[must_use]
    pub const fn width_m(&self) -> f64 {
        self.width_m
    }

    /// Spacing from row to row in metres.
    #[must_use]
    pub const fn pitch_m(&self) -> f64 {
        self.pitch_m
    }

    /// Height of the row's centre in metres.
    #[must_use]
    pub const fn height_m(&self) -> f64 {
        self.height_m
    }

    /// Ground coverage ratio: length over spacing.
    #[must_use]
    pub fn gcr(&self) -> f64 {
        self.width_m / self.pitch_m
    }
}

/// Irradiance on both sides of a row, from [`infinite_sheds`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sheds {
    /// The front side.
    pub front: PlaneOfArray,
    /// The back side.
    pub back: PlaneOfArray,
    /// Share of the front, 0 to 1, that the next row keeps out of the direct sun.
    pub front_shaded: f64,
    /// Share of the back out of the direct sun.
    pub back_shaded: f64,
}

/// Irradiance on both sides of a row in the middle of a large field, averaged over the
/// module length (pvlib's `bifacial.infinite_sheds` with the Hay–Davies sky). `surface` is the
/// front.
///
/// The rows shade the ground and each other and hide part of the sky; light reflected by the
/// ground reaches both sides. pvlib adds up the view of the ground strip by strip as far as
/// 20 rows; this takes the exact sum (the two differ by less than 0.001 of the reflected
/// light).
///
/// Ignores the edges of the field, posts and frames, uneven ground, and light through the
/// gaps between modules.
///
/// ```
/// use renewables::irradiance::Components;
/// use renewables::{Site, Surface, UtcTime, pv, sun};
///
/// let s = sun::position(Site::new(52.52, 13.40, 34.0)?, UtcTime::from_ymd_hms(2026, 6, 21, 11, 0, 0)?);
/// let rows = pv::Rows::new(2.0, 5.0, 1.5)?;
/// let sky = Components { ghi: 850.0, dni: 800.0, dhi: 140.0 };
/// let both = pv::infinite_sheds(sky, s, Surface::new(25.0, 180.0)?, rows, 0.25);
/// assert!(both.back.total() > 0.05 * both.front.total());
/// # Ok::<(), renewables::Error>(())
/// ```
#[must_use]
pub fn infinite_sheds(
    components: Components,
    sun: SunPosition,
    surface: Surface,
    rows: Rows,
    albedo: f64,
) -> Sheds {
    let (front, front_shaded) = side(components, sun, surface, rows, albedo);
    let (back, back_shaded) = side(components, sun, behind(surface), rows, albedo);
    Sheds { front, back, front_shaded, back_shaded }
}

/// The plane of the other side.
pub(super) fn behind(surface: Surface) -> Surface {
    Surface::unchecked(180.0 - surface.tilt_deg(), pymod(180.0 + surface.azimuth_deg(), 360.0))
}

/// One side's irradiance and its share out of the direct sun.
pub(super) fn side(
    c: Components,
    sun: SunPosition,
    surface: Surface,
    rows: Rows,
    albedo: f64,
) -> (PlaneOfArray, f64) {
    match night(sun) {
        Some(v) if v.is_nan() => return (PlaneOfArray::NAN, f64::NAN),
        Some(_) => return (PlaneOfArray::NIGHT, 0.0),
        None => {}
    }
    let gcr = rows.gcr();
    let tilt = surface.tilt_deg();
    // Hay and Davies: part of the diffuse light comes from around the sun, as beam does.
    let cz = sun.cos_zenith();
    let anisotropy = c.dni / sun.dni_extra_w_m2;
    let around_sun = maximum(c.dhi * (anisotropy / maximum(cz, 0.01745)), 0.0);
    let dhi = c.dhi - maximum(c.dhi * (anisotropy * (maximum(cz, 0.0) / maximum(cz, 0.01745))), 0.0);

    let across = cosd(sun.azimuth_deg - surface.azimuth_deg()) * tand(sun.apparent_zenith_deg());
    let cos_aoi = cos_incidence(sun, surface);
    let shadow = gcr * (sind(tilt) * across + cosd(tilt));
    let shaded = if shadow > 1.0 { if cos_aoi > 0.0 { 1.0 - 1.0 / shadow } else { 1.0 } } else { 0.0 };
    let direct = maximum(cos_aoi, 0.0) * (1.0 - shaded);
    let ground =
        albedo * (sunlit_ground(tilt, across, gcr) * (c.ghi - dhi) + ground_sees_sky(tilt, rows) * dhi);
    let plane = PlaneOfArray {
        beam: maximum(c.dni, 0.0) * direct,
        circumsolar: around_sun * direct,
        sky_diffuse: dhi * sees_sky(tilt, gcr),
        ground_diffuse: ground * sees_ground(tilt, gcr),
    };
    (plane, shaded)
}

/// The view factor from the row to the sky between it and the next row.
fn sees_sky(tilt: f64, gcr: f64) -> f64 {
    0.5 * (1.0 + (1.0 / gcr - edge(tilt, gcr, -1.0)))
}

/// The view factor from the row to all ground in front of it: the integral of pvlib's
/// `vf_row_ground_2d` over the row.
fn sees_ground(tilt: f64, gcr: f64) -> f64 {
    0.5 * (1.0 - (edge(tilt, gcr, 1.0) - 1.0 / gcr))
}

/// Distance between the row's edge and the next row's, in module lengths.
fn edge(tilt: f64, gcr: f64, side: f64) -> f64 {
    let a = 1.0 / gcr;
    sqrt(maximum(a * a + 2.0 * side * a * cosd(tilt) + 1.0, 0.0))
}

/// The share of the ground in the sun; none when the sun, seen across the rows, is within 5°
/// of the horizon.
fn sunlit_ground(tilt: f64, across: f64, gcr: f64) -> f64 {
    const ROWS: i32 = 10;
    if deg(atan2(across.abs(), 1.0)) > 85.0 {
        return 0.0;
    }
    let pitch = 1.0 / gcr;
    let (dx, dy) = (0.5 * cosd(tilt), 0.5 * sind(tilt));
    let mut shaded = 0.0;
    for k in -ROWS..=ROWS + 1 {
        let x = f64::from(k) * pitch;
        let one = x + dx + (1.0 + dy) * across;
        let other = x - dx + (1.0 - dy) * across;
        let (from, to) = (minimum(one, other), maximum(one, other));
        shaded += maximum(minimum(to, pitch) - maximum(from, 0.0), 0.0) / pitch;
    }
    1.0 - minimum(shaded, 1.0)
}

type Point = (f64, f64);

fn distance(a: Point, b: Point) -> f64 {
    let (x, y) = (a.0 - b.0, a.1 - b.1);
    sqrt(x * x + y * y)
}

fn angle(from: Point, to: Point) -> f64 {
    atan2(to.1 - from.1, to.0 - from.0)
}

/// The mean view factor from the ground between two rows to the sky, by crossed strings
/// (pvlib's `vf_ground_sky_2d_integ`), counting gaps down to 5° above the horizon.
fn ground_sees_sky(tilt: f64, rows: Rows) -> f64 {
    let (pitch, height) = (rows.pitch_m, rows.height_m);
    let (dx, dy) = (0.5 * rows.width_m * cosd(tilt), 0.5 * rows.width_m * sind(tilt));
    // At most 115 for the highest rows `Rows::new` accepts.
    #[allow(clippy::cast_possible_truncation)]
    let reach = ceil(height / (pitch * tand(5.0))) as i32;
    let (a, b) = ((0.0, 0.0), (pitch, 0.0));
    let up = if tilt > 0.0 { 1.0 } else { 0.0 };
    let mut sum = 0.0;
    for k in -reach..=reach {
        let x = f64::from(k) * pitch;
        // The sky seen between two neighbouring rows' upper edges.
        let c = (x + pitch + up * dx, height + up * dy);
        let d = (c.0 - pitch, c.1);
        // The edges that stand in the way: of the left row, and of the right one.
        let (low, high) = ((x - dx, height - dy), (x + dx, height + dy));
        let left = if angle(a, low) > angle(a, high) { high } else { low };
        let (low, high) = ((low.0 + pitch, low.1), (high.0 + pitch, high.1));
        let right = if angle(b, low) > angle(b, high) { low } else { high };
        let string = |from: Point, to: Point| {
            let direct = angle(from, to);
            if angle(from, right) - direct > 1e-8 {
                distance(from, right) + distance(right, to)
            } else if direct - angle(from, left) > 1e-8 {
                distance(from, left) + distance(left, to)
            } else {
                distance(from, to)
            }
        };
        let crossed = (string(a, c) + string(b, d)) - (string(b, c) + string(a, d));
        sum += maximum(0.5 / pitch * crossed, 0.0);
    }
    sum
}
