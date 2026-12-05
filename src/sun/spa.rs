//! NREL's Solar Position Algorithm, ported step by step from `pvlib.spa.solar_position_numpy`
//! (pvlib 0.16.1), which follows Reda and Andreas (2008). Each function keeps pvlib's name.

use super::spa_tables::{B0, B1, L0, L1, L2, L3, L4, L5, NUTATION_ABCD, NUTATION_Y, R0, R1, R2, R3, R4};
use crate::math::{asin, atan, atan2, cos, deg, powi, pymod, rad, sin, tan};

/// What the SPA gives for one instant and place.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Spa {
    /// Topocentric elevation with refraction, degrees.
    pub apparent_elevation: f64,
    /// Topocentric elevation without refraction, degrees.
    pub elevation: f64,
    /// Topocentric azimuth from north, clockwise, degrees.
    pub azimuth: f64,
}

/// Σ A·cos(B + C·x) over one periodic-term table.
fn sum_mult_cos_add_mult(table: &[[f64; 3]], x: f64) -> f64 {
    table.iter().map(|&[a, b, c]| a * cos(b + c * x)).sum()
}

fn heliocentric_longitude(jme: f64) -> f64 {
    let l = [L0.as_slice(), &L1, &L2, &L3, &L4, &L5]
        .iter()
        .rev()
        .fold(0.0, |acc, t| acc * jme + sum_mult_cos_add_mult(t, jme));
    pymod(deg(l / 1e8), 360.0)
}

fn heliocentric_latitude(jme: f64) -> f64 {
    let b0 = sum_mult_cos_add_mult(&B0, jme);
    let b1 = sum_mult_cos_add_mult(&B1, jme);
    deg((b0 + b1 * jme) / 1e8)
}

fn heliocentric_radius_vector(jme: f64) -> f64 {
    [R0.as_slice(), &R1, &R2, &R3, &R4]
        .iter()
        .rev()
        .fold(0.0, |acc, t| acc * jme + sum_mult_cos_add_mult(t, jme))
        / 1e8
}

/// Nutation in longitude and obliquity, degrees.
fn longitude_obliquity_nutation(jce: f64, x: [f64; 5]) -> (f64, f64) {
    let (mut psi, mut eps) = (0.0, 0.0);
    for (&[a, b, c, d], y) in NUTATION_ABCD.iter().zip(NUTATION_Y.iter()) {
        let arg = rad(y.iter().zip(x.iter()).map(|(yi, xi)| yi * xi).sum());
        psi += (a + b * jce) * sin(arg);
        eps += (c + d * jce) * cos(arg);
    }
    (psi / 36_000_000.0, eps / 36_000_000.0)
}

fn mean_ecliptic_obliquity(jme: f64) -> f64 {
    let u = jme / 10.0;
    const C: [f64; 11] =
        [84_381.448, -4_680.93, -1.55, 1_999.25, -51.38, -249.67, -39.05, 7.12, 27.87, 5.79, 2.45];
    C.iter().rev().fold(0.0, |acc, c| acc * u + c)
}

fn atmospheric_refraction_correction(pressure_mbar: f64, temp_c: f64, e0: f64, atmos_refract: f64) -> f64 {
    if e0 >= -(0.26667 + atmos_refract) {
        (pressure_mbar / 1010.0) * (283.0 / (273.0 + temp_c)) * 1.02
            / (60.0 * tan(rad(e0 + 10.3 / (e0 + 5.11))))
    } else {
        0.0
    }
}

/// pvlib's `atmos_refract` default: 0.5667°, the sun's refraction at the horizon.
pub(crate) const ATMOS_REFRACT: f64 = 0.5667;

/// The SPA for one Unix time (seconds), place and atmosphere. `pressure_mbar` is in hPa.
#[allow(clippy::similar_names, clippy::many_single_char_names)]
pub(crate) fn solar_position(
    unixtime: f64,
    lat: f64,
    lon: f64,
    elev: f64,
    pressure_mbar: f64,
    temp_c: f64,
    delta_t: f64,
) -> Spa {
    let jd = unixtime / 86_400.0 + 2_440_587.5;
    let jde = jd + delta_t / 86_400.0;
    let jc = (jd - 2_451_545.0) / 36_525.0;
    let jce = (jde - 2_451_545.0) / 36_525.0;
    let jme = jce / 10.0;

    let r = heliocentric_radius_vector(jme);
    let l = heliocentric_longitude(jme);
    let b = heliocentric_latitude(jme);
    let theta = pymod(l + 180.0, 360.0);
    let beta = -b;

    let jce2 = jce * jce;
    let jce3 = jce2 * jce;
    let x = [
        297.85036 + 445_267.111_480 * jce - 0.001_914_2 * jce2 + jce3 / 189_474.0,
        357.52772 + 35_999.050_340 * jce - 0.000_160_3 * jce2 - jce3 / 300_000.0,
        134.96298 + 477_198.867_398 * jce + 0.008_697_2 * jce2 + jce3 / 56_250.0,
        93.27191 + 483_202.017_538 * jce - 0.003_682_5 * jce2 + jce3 / 327_270.0,
        125.04452 - 1_934.136_261 * jce + 0.002_070_8 * jce2 + jce3 / 450_000.0,
    ];
    let (delta_psi, delta_epsilon) = longitude_obliquity_nutation(jce, x);
    let epsilon = mean_ecliptic_obliquity(jme) / 3600.0 + delta_epsilon;
    let delta_tau = -20.4898 / (3600.0 * r);
    let lamd = theta + delta_psi + delta_tau;

    let v0 = pymod(
        280.460_618_37 + 360.985_647_366_29 * (jd - 2_451_545.0) + 0.000_387_933 * jc * jc
            - jc * jc * jc / 38_710_000.0,
        360.0,
    );
    let v = v0 + delta_psi * cos(rad(epsilon));

    let (eps_r, lamd_r, beta_r) = (rad(epsilon), rad(lamd), rad(beta));
    let alpha = pymod(deg(atan2(sin(lamd_r) * cos(eps_r) - tan(beta_r) * sin(eps_r), cos(lamd_r))), 360.0);
    let delta = deg(asin(sin(beta_r) * cos(eps_r) + cos(beta_r) * sin(eps_r) * sin(lamd_r)));

    let h = pymod(v + lon - alpha, 360.0);
    let xi = 8.794 / (3600.0 * r);
    let u = atan(0.996_647_19 * tan(rad(lat)));
    let xt = cos(u) + elev / 6_378_140.0 * cos(rad(lat));
    let yt = 0.996_647_19 * sin(u) + elev / 6_378_140.0 * sin(rad(lat));

    let (xi_r, h_r, delta_r) = (rad(xi), rad(h), rad(delta));
    let delta_alpha = deg(atan2(-xt * sin(xi_r) * sin(h_r), cos(delta_r) - xt * sin(xi_r) * cos(h_r)));
    let delta_prime = deg(atan2(
        (sin(delta_r) - yt * sin(xi_r)) * cos(rad(delta_alpha)),
        cos(delta_r) - xt * sin(xi_r) * cos(h_r),
    ));
    let h_prime = h - delta_alpha;

    let (lat_r, dp_r, hp_r) = (rad(lat), rad(delta_prime), rad(h_prime));
    let e0 = deg(asin(sin(lat_r) * sin(dp_r) + cos(lat_r) * cos(dp_r) * cos(hp_r)));
    let e = e0 + atmospheric_refraction_correction(pressure_mbar, temp_c, e0, ATMOS_REFRACT);

    let gamma = pymod(deg(atan2(sin(hp_r), cos(hp_r) * sin(lat_r) - tan(dp_r) * cos(lat_r))), 360.0);
    let phi = pymod(gamma + 180.0, 360.0);

    Spa { apparent_elevation: e, elevation: e0, azimuth: phi }
}

/// ΔT = TT − UT in seconds for a year and month, by the Espenak and Meeus polynomials,
/// exactly as pvlib's `spa.calculate_deltat`.
#[allow(clippy::cast_precision_loss)]
pub(crate) fn calculate_deltat(year: i64, month: u32) -> f64 {
    let yr = year as f64;
    let y = yr + (f64::from(month) - 0.5) / 12.0;
    let p = |t: f64, c: &[f64]| c.iter().rev().fold(0.0, |acc, k| acc * t + k);
    match year {
        ..-500 => -20.0 + 32.0 * powi((y - 1820.0) / 100.0, 2),
        -500..500 => p(
            y / 100.0,
            &[10_583.6, -1_014.41, 33.783_11, -5.952_053, -0.179_845_2, 0.022_174_192, 0.009_031_652_1],
        ),
        500..1600 => p(
            (y - 1000.0) / 100.0,
            &[1_574.2, -556.01, 71.234_72, 0.319_781, -0.850_346_3, -0.005_050_998, 0.008_357_207_3],
        ),
        1600..1700 => {
            let t = y - 1600.0;
            120.0 - 0.9808 * t - 0.01532 * t * t + t * t * t / 7129.0
        }
        1700..1800 => {
            let t = y - 1700.0;
            8.83 + 0.1603 * t - 0.005_928_5 * t * t + 0.000_133_36 * t * t * t - powi(t, 4) / 1_174_000.0
        }
        1800..1860 => p(
            y - 1800.0,
            &[
                13.72,
                -0.332_447,
                0.006_861_2,
                0.004_111_6,
                -0.000_374_36,
                0.000_012_127_2,
                -0.000_000_169_9,
                0.000_000_000_875,
            ],
        ),
        1860..1900 => {
            let t = y - 1860.0;
            7.62 + 0.5737 * t - 0.251_754 * t * t + 0.016_806_68 * powi(t, 3) - 0.000_447_362_4 * powi(t, 4)
                + powi(t, 5) / 233_174.0
        }
        1900..1920 => p(y - 1900.0, &[-2.79, 1.494_119, -0.059_893_9, 0.006_196_6, -0.000_197]),
        1920..1941 => p(y - 1920.0, &[21.20, 0.844_93, -0.076_100, 0.002_093_6]),
        1941..1961 => {
            let t = y - 1950.0;
            29.07 + 0.407 * t - t * t / 233.0 + t * t * t / 2547.0
        }
        1961..1986 => {
            let t = y - 1975.0;
            45.45 + 1.067 * t - t * t / 260.0 - t * t * t / 718.0
        }
        1986..2005 => {
            p(y - 2000.0, &[63.86, 0.3345, -0.060_374, 0.001_727_5, 0.000_651_814, 0.000_023_735_99])
        }
        2005..2050 => p(y - 2000.0, &[62.92, 0.322_17, 0.005_589]),
        2050..2150 => -20.0 + 32.0 * powi((y - 1820.0) / 100.0, 2) - 0.5628 * (2150.0 - y),
        _ => -20.0 + 32.0 * powi((y - 1820.0) / 100.0, 2),
    }
}
