//! The Python package `renewables`: the crate's models over whole series. Arrays cross as
//! buffers of `float64` (in) and `bytearray`s (out); `python/renewables` turns them into
//! numpy arrays and typed results. Every refusal is `renewables.Error`, a `ValueError`.

use std::collections::BTreeMap;

use pyo3::buffer::{Element, PyBuffer};
use pyo3::create_exception;
use pyo3::exceptions::PyValueError;
use pyo3::prelude::*;
use pyo3::types::{PyByteArray, PyBytes, PyDict, PyTuple};
use renewables::irradiance::{self, Components, PlaneOfArray, Resolution};
use renewables::pv::{self, Breakdown, Grade, Weather};
use renewables::sun::{self, SunPosition};
use renewables::{UtcTime, atmosphere, quality, wind};

create_exception!(
    renewables,
    Error,
    PyValueError,
    "A refused value or series: the message names the value and the allowed range."
);

fn refused(e: renewables::Error) -> PyErr {
    Error::new_err(e.to_string())
}

fn refuse(message: String) -> PyErr {
    Error::new_err(message)
}

/// A contiguous buffer of `T` (numpy's float64 or int64), or any sequence of numbers,
/// copied so the GIL can be released.
fn read<'py, T>(py: Python<'py>, obj: &Bound<'py, PyAny>) -> PyResult<Vec<T>>
where
    T: Element + Copy + for<'a> FromPyObject<'a, 'py>,
{
    match PyBuffer::<T>::get(obj) {
        Ok(buffer) => buffer.to_vec(py),
        // A bytes-like of another element type would read as its bytes.
        Err(_) if obj.is_instance_of::<PyByteArray>() || obj.is_instance_of::<PyBytes>() => {
            Err(refuse("expected numbers, got bytes".into()))
        }
        Err(_) => obj.extract::<Vec<T>>().map_err(|_| {
            refuse(format!(
                "expected a sequence of numbers, got {}",
                obj.get_type().name().map_or_else(|_| "?".into(), |n| n.to_string())
            ))
        }),
    }
}

macro_rules! take {
    ($cols:expr; $($name:ident),+) => {
        let mut it = $cols.into_iter();
        $(let $name = it.next().unwrap_or_default();)+
    };
}

/// What `__getnewargs_ex__` returns: positional and keyword arguments of the constructor.
type NewArgs<'py, A> = PyResult<(A, Bound<'py, PyDict>)>;

/// numpy's NaT as int64.
const NAT: i64 = i64::MIN;

fn floats_out<'py>(py: Python<'py>, values: &[f64]) -> PyResult<Bound<'py, PyByteArray>> {
    PyByteArray::new_with(py, values.len() * 8, |buf| {
        for (chunk, v) in buf.chunks_exact_mut(8).zip(values) {
            chunk.copy_from_slice(&v.to_ne_bytes());
        }
        Ok(())
    })
}

fn bytes_out<'py>(py: Python<'py>, values: &[u8]) -> Bound<'py, PyByteArray> {
    PyByteArray::new(py, values)
}

fn same_length(what: &str, found: usize, expected: usize) -> PyResult<()> {
    if found == expected {
        Ok(())
    } else {
        Err(refuse(format!("{what} has {found} values, the sun {expected}")))
    }
}

fn resolution(name: &str) -> PyResult<Resolution> {
    Ok(match name {
        "1min" => Resolution::OneMinute,
        "5min" => Resolution::FiveMinutes,
        "10min" => Resolution::TenMinutes,
        "15min" => Resolution::FifteenMinutes,
        "30min" => Resolution::ThirtyMinutes,
        "1h" => Resolution::Hourly,
        _ => return Err(refuse(format!("resolution {name:?}: one of 1min, 5min, 10min, 15min, 30min, 1h"))),
    })
}

fn time(ns: i64) -> PyResult<UtcTime> {
    UtcTime::from_unix_nanos(i128::from(ns)).map_err(refused)
}

/// A place on Earth: latitude and longitude in degrees, altitude in metres.
#[pyclass(frozen, eq, module = "renewables")]
#[derive(Clone, Copy, PartialEq)]
struct Site(renewables::Site);

#[pymethods]
impl Site {
    #[new]
    #[pyo3(signature = (latitude_deg, longitude_deg, altitude_m = 0.0))]
    fn new(latitude_deg: f64, longitude_deg: f64, altitude_m: f64) -> PyResult<Self> {
        renewables::Site::new(latitude_deg, longitude_deg, altitude_m).map(Self).map_err(refused)
    }

    /// Degrees north, −90 to 90.
    #[getter]
    fn latitude_deg(&self) -> f64 {
        self.0.latitude_deg()
    }

    /// Degrees east, −180 to 180.
    #[getter]
    fn longitude_deg(&self) -> f64 {
        self.0.longitude_deg()
    }

    /// Metres above sea level.
    #[getter]
    fn altitude_m(&self) -> f64 {
        self.0.altitude_m()
    }

    fn __getnewargs__(&self) -> (f64, f64, f64) {
        (self.0.latitude_deg(), self.0.longitude_deg(), self.0.altitude_m())
    }

    fn __repr__(&self) -> String {
        format!(
            "Site({}, {}, altitude_m={})",
            self.0.latitude_deg(),
            self.0.longitude_deg(),
            self.0.altitude_m()
        )
    }
}

/// A plane: tilt from horizontal and azimuth from north, clockwise, in degrees.
#[pyclass(frozen, eq, from_py_object, module = "renewables")]
#[derive(Clone, Copy, PartialEq)]
struct Surface(renewables::Surface);

#[pymethods]
impl Surface {
    #[new]
    fn new(tilt_deg: f64, azimuth_deg: f64) -> PyResult<Self> {
        renewables::Surface::new(tilt_deg, azimuth_deg).map(Self).map_err(refused)
    }

    /// Degrees from horizontal, 0 to 180 (above 90 faces down).
    #[getter]
    fn tilt_deg(&self) -> f64 {
        self.0.tilt_deg()
    }

    /// Degrees from north, clockwise: 180 faces south.
    #[getter]
    fn azimuth_deg(&self) -> f64 {
        self.0.azimuth_deg()
    }

    fn __getnewargs__(&self) -> (f64, f64) {
        (self.0.tilt_deg(), self.0.azimuth_deg())
    }

    fn __repr__(&self) -> String {
        format!("Surface({}, {})", self.0.tilt_deg(), self.0.azimuth_deg())
    }
}

/// The sun over a series of instants or intervals at one site.
#[pyclass(frozen, module = "renewables._native")]
struct Sun {
    site: renewables::Site,
    times_ns: Vec<i64>,
    positions: Vec<SunPosition>,
    instants: bool,
}

/// The seven stored columns of a `Sun`, in constructor order.
const SUN_COLUMNS: [&str; 7] = [
    "apparent_elevation_deg",
    "elevation_deg",
    "azimuth_deg",
    "dni_extra_w_m2",
    "sunlit_fraction",
    "solar_time_h",
    "pressure_pa",
];

#[pymethods]
impl Sun {
    /// Rebuilds a `Sun` from its columns (what pickling stores); every column has one value
    /// per time and `sunlit_fraction` lies in [0, 1].
    #[new]
    #[allow(clippy::too_many_arguments, reason = "the seven columns")]
    fn new(
        py: Python<'_>,
        site: &Site,
        times_ns: &Bound<'_, PyAny>,
        instants: bool,
        apparent_elevation_deg: &Bound<'_, PyAny>,
        elevation_deg: &Bound<'_, PyAny>,
        azimuth_deg: &Bound<'_, PyAny>,
        dni_extra_w_m2: &Bound<'_, PyAny>,
        sunlit_fraction: &Bound<'_, PyAny>,
        solar_time_h: &Bound<'_, PyAny>,
        pressure_pa: &Bound<'_, PyAny>,
    ) -> PyResult<Self> {
        let times: Vec<i64> = read(py, times_ns)?;
        let given = [
            apparent_elevation_deg,
            elevation_deg,
            azimuth_deg,
            dni_extra_w_m2,
            sunlit_fraction,
            solar_time_h,
            pressure_pa,
        ];
        let mut cols = Vec::with_capacity(7);
        for (name, obj) in SUN_COLUMNS.iter().zip(given) {
            let v: Vec<f64> = read(py, obj)?;
            if v.len() != times.len() {
                return Err(refuse(format!("{name} has {} values, times_ns {}", v.len(), times.len())));
            }
            cols.push(v);
        }
        take!(cols; ae, e, az, dni, lit, st, p);
        if let Some(bad) = lit.iter().find(|f| !(f.is_nan() || (0.0..=1.0).contains(*f))) {
            return Err(refuse(format!("sunlit_fraction = {bad} is outside [0, 1]")));
        }
        let positions = (0..times.len())
            .map(|i| {
                let at = |v: &[f64]| v.get(i).copied().unwrap_or(f64::NAN);
                SunPosition {
                    apparent_elevation_deg: at(&ae),
                    elevation_deg: at(&e),
                    azimuth_deg: at(&az),
                    dni_extra_w_m2: at(&dni),
                    sunlit_fraction: at(&lit),
                    solar_time_h: at(&st),
                    pressure_pa: at(&p),
                }
            })
            .collect();
        Ok(Self { site: site.0, times_ns: times, positions, instants })
    }

    fn __reduce__<'py>(slf: &Bound<'py, Self>) -> PyResult<(Bound<'py, PyAny>, Bound<'py, PyTuple>)> {
        let py = slf.py();
        let me = slf.get();
        let column = |f: fn(&SunPosition) -> f64| me.positions.iter().map(f).collect::<Vec<_>>();
        let mut args: Vec<Bound<'py, PyAny>> = vec![
            Site(me.site).into_pyobject(py)?.into_any(),
            me.times_ns.clone().into_pyobject(py)?,
            me.instants.into_pyobject(py)?.to_owned().into_any(),
        ];
        let fields: [fn(&SunPosition) -> f64; 7] = [
            |s| s.apparent_elevation_deg,
            |s| s.elevation_deg,
            |s| s.azimuth_deg,
            |s| s.dni_extra_w_m2,
            |s| s.sunlit_fraction,
            |s| s.solar_time_h,
            |s| s.pressure_pa,
        ];
        for f in fields {
            args.push(column(f).into_pyobject(py)?);
        }
        Ok((slf.get_type().into_any(), PyTuple::new(py, args)?))
    }

    fn __eq__(&self, other: &Bound<'_, PyAny>) -> bool {
        let Ok(other) = other.cast::<Self>() else { return false };
        let o = other.get();
        let bits = |s: &SunPosition| {
            [
                s.apparent_elevation_deg,
                s.elevation_deg,
                s.azimuth_deg,
                s.dni_extra_w_m2,
                s.sunlit_fraction,
                s.solar_time_h,
                s.pressure_pa,
            ]
            .map(f64::to_bits)
        };
        self.site == o.site
            && self.instants == o.instants
            && self.times_ns == o.times_ns
            && self.positions.iter().map(bits).eq(o.positions.iter().map(bits))
    }

    fn __len__(&self) -> usize {
        self.positions.len()
    }

    /// The site.
    #[getter]
    fn site(&self) -> Site {
        Site(self.site)
    }

    /// `True` for instants, `False` for interval means.
    #[getter]
    fn instants(&self) -> bool {
        self.instants
    }

    /// The labels as given, Unix nanoseconds (int64 buffer).
    fn times_ns<'py>(&self, py: Python<'py>) -> Bound<'py, PyByteArray> {
        let bytes: Vec<u8> = self.times_ns.iter().flat_map(|t| t.to_ne_bytes()).collect();
        bytes_out(py, &bytes)
    }

    /// One column of every position, by field name.
    fn column<'py>(&self, py: Python<'py>, name: &str) -> PyResult<Bound<'py, PyByteArray>> {
        let pick: fn(&SunPosition) -> f64 = match name {
            "apparent_elevation_deg" => |s| s.apparent_elevation_deg,
            "elevation_deg" => |s| s.elevation_deg,
            "azimuth_deg" => |s| s.azimuth_deg,
            "apparent_zenith_deg" => |s| s.apparent_zenith_deg(),
            "zenith_deg" => |s| s.zenith_deg(),
            "dni_extra_w_m2" => |s| s.dni_extra_w_m2,
            "sunlit_fraction" => |s| s.sunlit_fraction,
            "solar_time_h" => |s| s.solar_time_h,
            "pressure_pa" => |s| s.pressure_pa,
            _ => return Err(refuse(format!("no column {name:?}"))),
        };
        let values: Vec<f64> = self.positions.iter().map(pick).collect();
        floats_out(py, &values)
    }
}

/// The sun by NREL SPA at instants (`interval_ns` None) or as interval means; `end_label`
/// says whether a label ends its interval (Open-Meteo, ERA5) or starts it.
#[pyfunction]
#[pyo3(signature = (site, times_ns, interval_ns, end_label, pressure_pa, temperature_c, delta_t_s))]
#[allow(clippy::too_many_arguments, reason = "one keyword each in Python")]
fn sun_position(
    py: Python<'_>,
    site: &Site,
    times_ns: &Bound<'_, PyAny>,
    interval_ns: Option<i64>,
    end_label: bool,
    pressure_pa: Option<f64>,
    temperature_c: Option<f64>,
    delta_t_s: Option<f64>,
) -> PyResult<Sun> {
    let times: Vec<i64> = read(py, times_ns)?;
    let site = site.0;
    let positions = match interval_ns {
        None => {
            let default = atmosphere::Atmosphere::at_altitude(site.altitude_m());
            let air = atmosphere::Atmosphere {
                pressure_pa: pressure_pa.unwrap_or(default.pressure_pa),
                t_air_c: temperature_c.unwrap_or(default.t_air_c),
            };
            let utc = times
                .iter()
                .map(|&t| if t == NAT { Ok(None) } else { time(t).map(Some) })
                .collect::<PyResult<Vec<_>>>()?;
            py.detach(|| {
                utc.iter()
                    .map(|t| match *t {
                        Some(t) => {
                            sun::position_with(site, t, air, delta_t_s.unwrap_or_else(|| sun::delta_t(t)))
                        }
                        None => SunPosition::NAN,
                    })
                    .collect()
            })
        }
        Some(width) => {
            if pressure_pa.is_some() || temperature_c.is_some() || delta_t_s.is_some() {
                return Err(refuse(
                    "interval means use the standard atmosphere at the site and SPA's ΔT: \
                     leave pressure_pa, temperature_c and delta_t_s out"
                        .into(),
                ));
            }
            if width <= 0 {
                return Err(refuse(format!("interval {width} ns: must be positive")));
            }
            let spans = times
                .iter()
                .map(|&t| {
                    if t == NAT {
                        return Ok(None);
                    }
                    let (a, b) =
                        if end_label { (t.saturating_sub(width), t) } else { (t, t.saturating_add(width)) };
                    Ok(Some((time(a)?, time(b)?)))
                })
                .collect::<PyResult<Vec<_>>>()?;
            py.detach(|| {
                spans
                    .iter()
                    .map(|s| s.map_or(SunPosition::NAN, |(a, b)| sun::position_during(site, a, b)))
                    .collect()
            })
        }
    };
    Ok(Sun { site, times_ns: times, positions, instants: interval_ns.is_none() })
}

/// A `Sun` at instants from given angles (pvlib's `solarposition`): solar time, and unless
/// given extraterrestrial irradiance, from the times, the pressure from the altitude; without `zenith_deg` the geometric
/// elevation is the apparent one.
#[pyfunction]
#[pyo3(signature = (site, times_ns, apparent_zenith_deg, azimuth_deg, zenith_deg = None, dni_extra_w_m2 = None))]
fn sun_from_angles(
    py: Python<'_>,
    site: &Site,
    times_ns: &Bound<'_, PyAny>,
    apparent_zenith_deg: &Bound<'_, PyAny>,
    azimuth_deg: &Bound<'_, PyAny>,
    zenith_deg: Option<&Bound<'_, PyAny>>,
    dni_extra_w_m2: Option<&Bound<'_, PyAny>>,
) -> PyResult<Sun> {
    let times: Vec<i64> = read(py, times_ns)?;
    let n = times.len();
    let read_n = |what: &str, obj: &Bound<'_, PyAny>| -> PyResult<Vec<f64>> {
        let v: Vec<f64> = read(py, obj)?;
        if v.len() == n { Ok(v) } else { Err(refuse(format!("{what} has {} values, times {n}", v.len()))) }
    };
    let apparent = read_n("apparent_zenith_deg", apparent_zenith_deg)?;
    let azimuth = read_n("azimuth_deg", azimuth_deg)?;
    let zenith = zenith_deg.map(|z| read_n("zenith_deg", z)).transpose()?;
    let extra = dni_extra_w_m2.map(|e| read_n("dni_extra_w_m2", e)).transpose()?;
    let site = site.0;
    let positions = times
        .iter()
        .enumerate()
        .map(|(i, &t)| {
            if t == NAT {
                return Ok(SunPosition::NAN);
            }
            let t = time(t)?;
            let at = |v: &[f64]| v.get(i).copied().unwrap_or(f64::NAN);
            let apparent_elevation_deg = 90.0 - at(&apparent);
            let elevation_deg = zenith.as_deref().map_or(apparent_elevation_deg, |z| 90.0 - at(z));
            let sunlit_fraction = if apparent_elevation_deg.is_nan() {
                f64::NAN
            } else if apparent_elevation_deg > 0.0 {
                1.0
            } else {
                0.0
            };
            Ok(SunPosition {
                apparent_elevation_deg,
                elevation_deg,
                azimuth_deg: at(&azimuth),
                dni_extra_w_m2: extra.as_deref().map_or_else(|| irradiance::extraterrestrial(t), at),
                sunlit_fraction,
                solar_time_h: sun::solar_time_h(t, site.longitude_deg()),
                pressure_pa: atmosphere::pressure_at_altitude(site.altitude_m()),
            })
        })
        .collect::<PyResult<Vec<_>>>()?;
    Ok(Sun { site, times_ns: times, positions, instants: true })
}

/// Functions of time by name: `delta_t` (s), `extraterrestrial` (W/m²), `solar_time_h` at
/// `longitude_deg`. NaT gives NaN.
#[pyfunction]
#[pyo3(signature = (name, times_ns, longitude_deg = 0.0))]
fn of_time<'py>(
    py: Python<'py>,
    name: &str,
    times_ns: &Bound<'_, PyAny>,
    longitude_deg: f64,
) -> PyResult<Bound<'py, PyByteArray>> {
    let f: fn(UtcTime, f64) -> f64 = match name {
        "delta_t" => |t, _| sun::delta_t(t),
        "extraterrestrial" => |t, _| irradiance::extraterrestrial(t),
        "solar_time_h" => sun::solar_time_h,
        _ => return Err(refuse(format!("no function of time {name:?}"))),
    };
    let times: Vec<i64> = read(py, times_ns)?;
    let out = times
        .iter()
        .map(|&t| if t == NAT { Ok(f64::NAN) } else { time(t).map(|t| f(t, longitude_deg)) })
        .collect::<PyResult<Vec<_>>>()?;
    floats_out(py, &out)
}

/// The irradiance-weighted mean cell temperature, °C.
#[pyfunction]
fn weighted_cell_temperature(
    py: Python<'_>,
    poa_w_m2: &Bound<'_, PyAny>,
    t_cell_c: &Bound<'_, PyAny>,
) -> PyResult<f64> {
    let (g, t): (Vec<f64>, Vec<f64>) = (read(py, poa_w_m2)?, read(py, t_cell_c)?);
    if g.len() != t.len() {
        return Err(refuse(format!("poa_w_m2 has {} values, t_cell_c {}", g.len(), t.len())));
    }
    Ok(pv::weighted_cell_temperature(g.iter().zip(&t).map(|(&poa_w_m2, &t_cell_c)| pv::Measurement {
        ac_w: f64::NAN,
        poa_w_m2,
        t_cell_c,
    })))
}

/// Angle between the sun and the plane's normal, degrees.
#[pyfunction]
fn incidence_deg<'py>(py: Python<'py>, sun: &Sun, mount: Mount) -> PyResult<Bound<'py, PyByteArray>> {
    let mount = pv::Mount::from(mount);
    let v: Vec<f64> = sun.positions.iter().map(|&s| sun::incidence_deg(s, mount.surface(s))).collect();
    floats_out(py, &v)
}

type Columns<'py> = Vec<Bound<'py, PyByteArray>>;

fn components_out<'py>(py: Python<'py>, c: &[Components]) -> PyResult<Columns<'py>> {
    [|c: &Components| c.ghi, |c: &Components| c.dni, |c: &Components| c.dhi]
        .iter()
        .map(|f| floats_out(py, &c.iter().map(f).collect::<Vec<_>>()))
        .collect()
}

fn poa_out<'py>(py: Python<'py>, p: &[PlaneOfArray]) -> PyResult<Columns<'py>> {
    let parts: [fn(&PlaneOfArray) -> f64; 4] =
        [|p| p.beam, |p| p.circumsolar, |p| p.sky_diffuse, |p| p.ground_diffuse];
    parts.iter().map(|f| floats_out(py, &p.iter().map(f).collect::<Vec<_>>())).collect()
}

/// Reads float columns that must each have one value per sun position.
fn columns(py: Python<'_>, sun: &Sun, named: &[(&str, &Bound<'_, PyAny>)]) -> PyResult<Vec<Vec<f64>>> {
    named
        .iter()
        .map(|(what, obj)| {
            let v: Vec<f64> = read(py, obj)?;
            same_length(what, v.len(), sun.positions.len())?;
            Ok(v)
        })
        .collect()
}

/// Ineichen–Perez clear sky (pvlib's `ineichen`, Linke turbidity per sample).
#[pyfunction]
fn clear_sky_ineichen<'py>(
    py: Python<'py>,
    sun: &Sun,
    linke_turbidity: &Bound<'_, PyAny>,
) -> PyResult<Columns<'py>> {
    take!(columns(py, sun, &[("linke_turbidity", linke_turbidity)])?; tl);
    let c: Vec<_> = sun
        .positions
        .iter()
        .zip(&tl)
        .map(|(&s, &t)| irradiance::clear_sky_ineichen(s, sun.site, t))
        .collect();
    components_out(py, &c)
}

/// Haurwitz clear-sky GHI.
#[pyfunction]
fn clear_sky_haurwitz<'py>(py: Python<'py>, sun: &Sun) -> PyResult<Bound<'py, PyByteArray>> {
    let v: Vec<f64> = sun.positions.iter().map(|&s| irradiance::clear_sky_haurwitz(s)).collect();
    floats_out(py, &v)
}

/// Gueymard's REST2 clear sky, every atmospheric input per sample.
#[pyfunction]
#[allow(clippy::too_many_arguments, reason = "REST2's seven inputs")]
fn clear_sky_rest2<'py>(
    py: Python<'py>,
    sun: &Sun,
    pressure_pa: &Bound<'_, PyAny>,
    albedo: &Bound<'_, PyAny>,
    angstrom_alpha: &Bound<'_, PyAny>,
    angstrom_beta: &Bound<'_, PyAny>,
    ozone_atm_cm: &Bound<'_, PyAny>,
    precipitable_water_cm: &Bound<'_, PyAny>,
    no2_atm_cm: &Bound<'_, PyAny>,
) -> PyResult<Columns<'py>> {
    let cols = columns(
        py,
        sun,
        &[
            ("pressure_pa", pressure_pa),
            ("albedo", albedo),
            ("angstrom_alpha", angstrom_alpha),
            ("angstrom_beta", angstrom_beta),
            ("ozone_atm_cm", ozone_atm_cm),
            ("precipitable_water_cm", precipitable_water_cm),
            ("no2_atm_cm", no2_atm_cm),
        ],
    )?;
    take!(cols; p, al, a, b, o3, w, no2);
    let c: Vec<_> = (0..sun.positions.len())
        .map(|i| {
            let at = |v: &[f64]| v.get(i).copied().unwrap_or(f64::NAN);
            let atmosphere = irradiance::Rest2Atmosphere {
                pressure_pa: at(&p),
                albedo: at(&al),
                angstrom_alpha: at(&a),
                angstrom_beta: at(&b),
                ozone_atm_cm: at(&o3),
                precipitable_water_cm: at(&w),
                no2_atm_cm: at(&no2),
            };
            sun.positions.get(i).map_or(Components { ghi: f64::NAN, dni: f64::NAN, dhi: f64::NAN }, |&s| {
                irradiance::clear_sky_rest2(s, atmosphere)
            })
        })
        .collect();
    components_out(py, &c)
}

/// Erbs decomposition of GHI.
#[pyfunction]
fn erbs<'py>(py: Python<'py>, ghi: &Bound<'_, PyAny>, sun: &Sun) -> PyResult<Columns<'py>> {
    take!(columns(py, sun, &[("ghi", ghi)])?; g);
    let c: Vec<_> = g.iter().zip(&sun.positions).map(|(&g, &s)| irradiance::erbs(g, s)).collect();
    components_out(py, &c)
}

/// How far apart two samples may be to be neighbours for DIRINT (pvlib's advice).
const NEIGHBOUR_NS: i64 = 5_400_000_000_000;

/// The stability index per sample, from the samples right before and after it when they are
/// at most 1.5 hours away.
fn stability(sun: &Sun, ghi: &[f64]) -> Vec<Option<f64>> {
    let sample = |i: usize| Some((*sun.times_ns.get(i)?, (*ghi.get(i)?, *sun.positions.get(i)?)));
    let near =
        |a: i64, b: i64| a != NAT && b != NAT && b.checked_sub(a).is_some_and(|d| d > 0 && d <= NEIGHBOUR_NS);
    (0..ghi.len())
        .map(|i| {
            let (t, now) = sample(i)?;
            let before = i.checked_sub(1).and_then(sample).filter(|&(b, _)| near(b, t));
            let after = sample(i + 1).filter(|&(a, _)| near(t, a));
            irradiance::stability_index(now, before.map(|b| b.1), after.map(|a| a.1))
        })
        .collect()
}

/// DIRINT decomposition of GHI, with the neighbouring samples or without.
#[pyfunction]
fn dirint<'py>(
    py: Python<'py>,
    ghi: &Bound<'_, PyAny>,
    sun: &Sun,
    neighbours: bool,
) -> PyResult<Columns<'py>> {
    take!(columns(py, sun, &[("ghi", ghi)])?; g);
    let stability = if neighbours { stability(sun, &g) } else { vec![None; g.len()] };
    let c: Vec<_> = g
        .iter()
        .zip(&sun.positions)
        .zip(stability)
        .map(|((&g, &s), i)| irradiance::dirint(g, s, i))
        .collect();
    components_out(py, &c)
}

/// Engerer2 decomposition of GHI at a data resolution.
#[pyfunction]
fn engerer2<'py>(
    py: Python<'py>,
    ghi: &Bound<'_, PyAny>,
    ghi_clear: &Bound<'_, PyAny>,
    sun: &Sun,
    resolution_name: &str,
) -> PyResult<Columns<'py>> {
    let r = resolution(resolution_name)?;
    take!(columns(py, sun, &[("ghi", ghi), ("ghi_clear", ghi_clear)])?; g, c);
    let out: Vec<_> = sun
        .positions
        .iter()
        .zip(g.iter().zip(&c))
        .map(|(&s, (&g, &c))| irradiance::engerer2(g, c, s, r))
        .collect();
    components_out(py, &out)
}

const HOUR_NS: i64 = 3_600_000_000_000;

/// YANG4 decomposition of one-minute GHI; the hourly Engerer2 input comes from the same
/// series, by the hour (h − 1, h] with the sun at mid-hour: from `mid_hour` (instants at
/// h − 30 min) when given, else SPA at the site.
#[pyfunction]
#[pyo3(signature = (ghi, ghi_clear, sun, mid_hour = None))]
fn yang4<'py>(
    py: Python<'py>,
    ghi: &Bound<'_, PyAny>,
    ghi_clear: &Bound<'_, PyAny>,
    sun: &Sun,
    mid_hour: Option<&Sun>,
) -> PyResult<Columns<'py>> {
    if !sun.instants {
        return Err(refuse("yang4 needs the sun at instants, not interval means".into()));
    }
    take!(columns(py, sun, &[("ghi", ghi), ("ghi_clear", ghi_clear)])?; g, c);
    let hour_end = |t: i64| {
        t.div_euclid(HOUR_NS).saturating_add(i64::from(t.rem_euclid(HOUR_NS) != 0)).saturating_mul(HOUR_NS)
    };
    let mut hours: BTreeMap<i64, Vec<(f64, f64)>> = BTreeMap::new();
    for ((&t, &g), &c) in sun.times_ns.iter().zip(&g).zip(&c) {
        if t == NAT {
            continue;
        }
        hours.entry(hour_end(t)).or_default().push((g, c));
    }
    let given: Option<BTreeMap<i64, SunPosition>> = mid_hour.map(|m| {
        m.times_ns.iter().map(|&t| t.saturating_add(HOUR_NS / 2)).zip(m.positions.iter().copied()).collect()
    });
    let mut k = BTreeMap::new();
    for (h, samples) in hours {
        let mid = match &given {
            Some(m) => m.get(&h).copied().unwrap_or(SunPosition::NAN),
            None => sun::position(sun.site, time(h.saturating_sub(HOUR_NS / 2))?),
        };
        k.insert(h, irradiance::hourly_diffuse_fraction(samples, mid));
    }
    let out: Vec<_> = sun
        .times_ns
        .iter()
        .zip(&sun.positions)
        .zip(g.iter().zip(&c))
        .map(|((&t, &s), (&g, &c))| {
            irradiance::yang4(g, c, s, k.get(&hour_end(t)).copied().unwrap_or(f64::NAN))
        })
        .collect();
    components_out(py, &out)
}

/// Irradiance on a plane from GHI, DNI and DHI by a transposition model.
#[pyfunction]
#[allow(clippy::too_many_arguments, reason = "one keyword each in Python")]
fn transpose<'py>(
    py: Python<'py>,
    model: &str,
    ghi: &Bound<'_, PyAny>,
    dni: &Bound<'_, PyAny>,
    dhi: &Bound<'_, PyAny>,
    sun: &Sun,
    mount: Mount,
    albedo: &Bound<'_, PyAny>,
) -> PyResult<Columns<'py>> {
    let mount = pv::Mount::from(mount);
    let f = match model {
        "perez" => irradiance::perez,
        "hay_davies" => irradiance::hay_davies,
        "hdkr" => irradiance::hdkr,
        "isotropic" => irradiance::isotropic,
        _ => return Err(refuse(format!("model {model:?}: one of perez, hay_davies, hdkr, isotropic"))),
    };
    take!(columns(py, sun, &[("ghi", ghi), ("dni", dni), ("dhi", dhi), ("albedo", albedo)])?; g, n, d, a);
    let out: Vec<_> = (0..sun.positions.len())
        .map(|i| {
            let at = |v: &[f64]| v.get(i).copied().unwrap_or(f64::NAN);
            let c = Components { ghi: at(&g), dni: at(&n), dhi: at(&d) };
            sun.positions.get(i).map_or(PlaneOfArray::NIGHT, |&s| f(c, s, mount.surface(s), at(&a)))
        })
        .collect();
    poa_out(py, &out)
}

/// BSRN quality control: three levels as codes (0 plausible, 1 extremely rare,
/// 2 physically impossible, 3 missing) and two booleans.
#[pyfunction]
fn quality_check<'py>(
    py: Python<'py>,
    ghi: &Bound<'_, PyAny>,
    dni: &Bound<'_, PyAny>,
    dhi: &Bound<'_, PyAny>,
    sun: &Sun,
) -> PyResult<Columns<'py>> {
    take!(columns(py, sun, &[("ghi", ghi), ("dni", dni), ("dhi", dhi)])?; g, n, d);
    let reports: Vec<_> = (0..sun.positions.len())
        .filter_map(|i| {
            let c = Components { ghi: *g.get(i)?, dni: *n.get(i)?, dhi: *d.get(i)? };
            Some(quality::check(c, *sun.positions.get(i)?))
        })
        .collect();
    let level = |l: quality::Level| match l {
        quality::Level::Plausible => 0u8,
        quality::Level::ExtremelyRare => 1,
        quality::Level::PhysicallyImpossible => 2,
        _ => 3,
    };
    let col = |f: &dyn Fn(&quality::Report) -> u8| bytes_out(py, &reports.iter().map(f).collect::<Vec<_>>());
    Ok(vec![
        col(&|r| level(r.ghi)),
        col(&|r| level(r.dni)),
        col(&|r| level(r.dhi)),
        col(&|r| u8::from(r.closure)),
        col(&|r| u8::from(r.diffuse_ratio)),
    ])
}

/// Clear-sky detection (Reno and Hansen; Jordan and Hansen limits for longer intervals).
/// Returns the mask and `(alpha, iterations, converged)`.
#[pyfunction]
fn detect_clear_sky<'py>(
    py: Python<'py>,
    measured: &Bound<'_, PyAny>,
    clear_sky: &Bound<'_, PyAny>,
    resolution_name: &str,
    limits: &str,
) -> PyResult<(Bound<'py, PyByteArray>, f64, u32, bool)> {
    let r = resolution(resolution_name)?;
    let limits = match limits {
        "reno_hansen" => quality::ClearSkyLimits::RENO_HANSEN,
        "jordan_hansen" => quality::ClearSkyLimits::jordan_hansen(r),
        _ => return Err(refuse(format!("limits {limits:?}: reno_hansen or jordan_hansen"))),
    };
    let (m, c): (Vec<f64>, Vec<f64>) = (read(py, measured)?, read(py, clear_sky)?);
    let mut clear = vec![false; m.len()];
    let d = py.detach(|| quality::detect_clear_sky(&m, &c, r, limits, &mut clear)).map_err(refused)?;
    let mask: Vec<u8> = clear.into_iter().map(u8::from).collect();
    Ok((bytes_out(py, &mask), d.alpha, d.iterations, d.converged))
}

/// Stein's variability index of measured against clear-sky GHI.
#[pyfunction]
fn variability_index(
    py: Python<'_>,
    ghi: &Bound<'_, PyAny>,
    ghi_clear: &Bound<'_, PyAny>,
    resolution_name: &str,
) -> PyResult<f64> {
    let r = resolution(resolution_name)?;
    let (g, c): (Vec<f64>, Vec<f64>) = (read(py, ghi)?, read(py, ghi_clear)?);
    if g.len() != c.len() {
        return Err(refuse(format!("ghi has {} values, ghi_clear {}", g.len(), c.len())));
    }
    Ok(quality::variability_index(g.into_iter().zip(c), r))
}

fn measurements(
    py: Python<'_>,
    ac_w: &Bound<'_, PyAny>,
    poa_w_m2: &Bound<'_, PyAny>,
    t_cell_c: Option<&Bound<'_, PyAny>>,
) -> PyResult<Vec<pv::Measurement>> {
    let (ac, poa): (Vec<f64>, Vec<f64>) = (read(py, ac_w)?, read(py, poa_w_m2)?);
    let t = match t_cell_c {
        Some(t) => read(py, t)?,
        None => vec![f64::NAN; ac.len()],
    };
    if poa.len() != ac.len() || t.len() != ac.len() {
        return Err(refuse(format!(
            "ac_w has {} values, poa_w_m2 {}, t_cell_c {}",
            ac.len(),
            poa.len(),
            t.len()
        )));
    }
    Ok(ac
        .into_iter()
        .zip(poa)
        .zip(t)
        .map(|((ac_w, poa_w_m2), t_cell_c)| pv::Measurement { ac_w, poa_w_m2, t_cell_c })
        .collect())
}

/// IEC 61724-1 performance ratio.
#[pyfunction]
fn performance_ratio(
    py: Python<'_>,
    ac_w: &Bound<'_, PyAny>,
    poa_w_m2: &Bound<'_, PyAny>,
    p_dc0_w: f64,
) -> PyResult<f64> {
    Ok(pv::performance_ratio(measurements(py, ac_w, poa_w_m2, None)?, p_dc0_w))
}

/// NREL's weather-corrected performance ratio at the reference cell temperature `t_ref_c`.
#[pyfunction]
fn performance_ratio_corrected(
    py: Python<'_>,
    ac_w: &Bound<'_, PyAny>,
    poa_w_m2: &Bound<'_, PyAny>,
    t_cell_c: &Bound<'_, PyAny>,
    p_dc0_w: f64,
    gamma_pdc: f64,
    t_ref_c: f64,
) -> PyResult<f64> {
    let m = measurements(py, ac_w, poa_w_m2, Some(t_cell_c))?;
    Ok(pv::performance_ratio_corrected(m, p_dc0_w, gamma_pdc, t_ref_c))
}

/// PVWatts losses, in percent each; the defaults are PVWatts' (14.08 % in total).
#[pyclass(frozen, eq, module = "renewables.pv")]
#[derive(Clone, Copy, PartialEq)]
struct Losses(pv::Losses);

#[pymethods]
impl Losses {
    #[new]
    #[pyo3(signature = (*, soiling = 2.0, shading = 3.0, snow = 0.0, mismatch = 2.0, wiring = 2.0,
        connections = 0.5, lid = 1.5, nameplate_rating = 1.0, age = 0.0, availability = 3.0))]
    #[allow(clippy::too_many_arguments, reason = "PVWatts' ten losses")]
    fn new(
        soiling: f64,
        shading: f64,
        snow: f64,
        mismatch: f64,
        wiring: f64,
        connections: f64,
        lid: f64,
        nameplate_rating: f64,
        age: f64,
        availability: f64,
    ) -> Self {
        Self(pv::Losses {
            soiling,
            shading,
            snow,
            mismatch,
            wiring,
            connections,
            lid,
            nameplate_rating,
            age,
            availability,
        })
    }

    /// No losses at all.
    #[staticmethod]
    fn none() -> Self {
        Self(pv::Losses::NONE)
    }

    /// The combined loss, percent, as PVWatts compounds it.
    #[getter]
    fn total_percent(&self) -> f64 {
        self.0.total_percent()
    }

    fn __getnewargs_ex__<'py>(&self, py: Python<'py>) -> NewArgs<'py, ()> {
        let l = self.0;
        let kwargs = PyDict::new(py);
        for (k, v) in [
            ("soiling", l.soiling),
            ("shading", l.shading),
            ("snow", l.snow),
            ("mismatch", l.mismatch),
            ("wiring", l.wiring),
            ("connections", l.connections),
            ("lid", l.lid),
            ("nameplate_rating", l.nameplate_rating),
            ("age", l.age),
            ("availability", l.availability),
        ] {
            kwargs.set_item(k, v)?;
        }
        Ok(((), kwargs))
    }

    fn __repr__(&self) -> String {
        let l = self.0;
        format!(
            "Losses(soiling={}, shading={}, snow={}, mismatch={}, wiring={}, connections={}, lid={}, \
             nameplate_rating={}, age={}, availability={})",
            l.soiling,
            l.shading,
            l.snow,
            l.mismatch,
            l.wiring,
            l.connections,
            l.lid,
            l.nameplate_rating,
            l.age,
            l.availability
        )
    }
}

/// A single-axis tracker: long rows that turn about one axis to follow the sun (pvlib's
/// `singleaxis`). `backtracking` is `(gcr, cross_axis_tilt_deg)`.
#[pyclass(frozen, eq, from_py_object, module = "renewables.pv")]
#[derive(Clone, Copy, PartialEq)]
struct Tracker(pv::Tracker);

#[pymethods]
impl Tracker {
    #[new]
    #[pyo3(signature = (axis_tilt_deg = 0.0, axis_azimuth_deg = 180.0, max_angle_deg = 60.0, *, backtracking = None))]
    fn new(
        axis_tilt_deg: f64,
        axis_azimuth_deg: f64,
        max_angle_deg: f64,
        backtracking: Option<(f64, f64)>,
    ) -> PyResult<Self> {
        let t = pv::Tracker::new(axis_tilt_deg, axis_azimuth_deg, max_angle_deg).map_err(refused)?;
        match backtracking {
            Some((gcr, cross)) => t.with_backtracking(gcr, cross).map(Self).map_err(refused),
            None => Ok(Self(t)),
        }
    }

    /// Tilt of the axis from horizontal, degrees.
    #[getter]
    fn axis_tilt_deg(&self) -> f64 {
        self.0.axis_tilt_deg()
    }

    /// Azimuth of the axis, degrees.
    #[getter]
    fn axis_azimuth_deg(&self) -> f64 {
        self.0.axis_azimuth_deg()
    }

    /// Largest rotation to either side, degrees.
    #[getter]
    fn max_angle_deg(&self) -> f64 {
        self.0.max_angle_deg()
    }

    /// `(gcr, cross_axis_tilt_deg)`, or None.
    #[getter]
    fn backtracking(&self) -> Option<(f64, f64)> {
        self.0.backtracking()
    }

    fn __getnewargs_ex__<'py>(&self, py: Python<'py>) -> NewArgs<'py, (f64, f64, f64)> {
        let kwargs = PyDict::new(py);
        kwargs.set_item("backtracking", self.0.backtracking())?;
        Ok(((self.0.axis_tilt_deg(), self.0.axis_azimuth_deg(), self.0.max_angle_deg()), kwargs))
    }

    fn __repr__(&self) -> String {
        let back = self.0.backtracking().map_or(String::new(), |(g, c)| format!(", backtracking=({g}, {c})"));
        format!(
            "Tracker({}, {}, {}{back})",
            self.0.axis_tilt_deg(),
            self.0.axis_azimuth_deg(),
            self.0.max_angle_deg()
        )
    }
}

/// What modules stand on: a `Surface` or a `Tracker`.
#[derive(Clone, Copy, FromPyObject, IntoPyObject)]
enum Mount {
    Surface(Surface),
    Tracker(Tracker),
}

impl From<Mount> for pv::Mount {
    fn from(mount: Mount) -> Self {
        match mount {
            Mount::Surface(s) => Self::Fixed(s.0),
            Mount::Tracker(t) => Self::Tracker(t.0),
        }
    }
}

impl From<pv::Mount> for Mount {
    fn from(mount: pv::Mount) -> Self {
        match mount {
            pv::Mount::Fixed(s) => Self::Surface(Surface(s)),
            pv::Mount::Tracker(t) => Self::Tracker(Tracker(t)),
        }
    }
}

impl Mount {
    fn repr(self) -> String {
        match self {
            Self::Surface(s) => s.__repr__(),
            Self::Tracker(t) => t.__repr__(),
        }
    }
}

/// Rotation, tilt and azimuth of a tracker per sun position.
#[pyfunction]
fn track<'py>(py: Python<'py>, tracker: &Tracker, sun: &Sun) -> PyResult<Columns<'py>> {
    let parts: [fn(&pv::Tracker, SunPosition) -> f64; 3] =
        [pv::Tracker::rotation_deg, |t, s| t.surface(s).tilt_deg(), |t, s| t.surface(s).azimuth_deg()];
    parts
        .iter()
        .map(|f| floats_out(py, &sun.positions.iter().map(|&s| f(&tracker.0, s)).collect::<Vec<_>>()))
        .collect()
}

/// Long parallel rows on level ground: module length across the row, spacing, and height of
/// the row's centre, metres.
#[pyclass(frozen, eq, from_py_object, module = "renewables.pv")]
#[derive(Clone, Copy, PartialEq)]
struct Rows(pv::Rows);

#[pymethods]
impl Rows {
    #[new]
    fn new(width_m: f64, pitch_m: f64, height_m: f64) -> PyResult<Self> {
        pv::Rows::new(width_m, pitch_m, height_m).map(Self).map_err(refused)
    }

    /// Module length across the row, m.
    #[getter]
    fn width_m(&self) -> f64 {
        self.0.width_m()
    }

    /// Spacing from row to row, m.
    #[getter]
    fn pitch_m(&self) -> f64 {
        self.0.pitch_m()
    }

    /// Height of the row's centre, m.
    #[getter]
    fn height_m(&self) -> f64 {
        self.0.height_m()
    }

    /// Ground coverage ratio: length over spacing.
    #[getter]
    fn gcr(&self) -> f64 {
        self.0.gcr()
    }

    fn __getnewargs__(&self) -> (f64, f64, f64) {
        (self.0.width_m(), self.0.pitch_m(), self.0.height_m())
    }

    fn __repr__(&self) -> String {
        format!("Rows({}, {}, {})", self.0.width_m(), self.0.pitch_m(), self.0.height_m())
    }
}

/// Front and back irradiance of long rows, and the share of each out of the direct sun.
#[pyfunction]
#[allow(clippy::too_many_arguments, reason = "one keyword each in Python")]
fn infinite_sheds<'py>(
    py: Python<'py>,
    ghi: &Bound<'_, PyAny>,
    dni: &Bound<'_, PyAny>,
    dhi: &Bound<'_, PyAny>,
    sun: &Sun,
    mount: Mount,
    rows: Rows,
    albedo: &Bound<'_, PyAny>,
) -> PyResult<(Columns<'py>, Columns<'py>, Columns<'py>)> {
    let mount = pv::Mount::from(mount);
    take!(columns(py, sun, &[("ghi", ghi), ("dni", dni), ("dhi", dhi), ("albedo", albedo)])?; g, n, d, a);
    let sheds: Vec<pv::Sheds> = sun
        .positions
        .iter()
        .enumerate()
        .map(|(i, &s)| {
            let c = Components { ghi: arg(&g, i), dni: arg(&n, i), dhi: arg(&d, i) };
            pv::infinite_sheds(c, s, mount.surface(s), rows.0, arg(&a, i))
        })
        .collect();
    let side = |f: fn(&pv::Sheds) -> PlaneOfArray| poa_out(py, &sheds.iter().map(f).collect::<Vec<_>>());
    let share = |f: fn(&pv::Sheds) -> f64| floats_out(py, &sheds.iter().map(f).collect::<Vec<_>>());
    Ok((side(|s| s.front)?, side(|s| s.back)?, vec![share(|s| s.front_shaded)?, share(|s| s.back_shaded)?]))
}

/// One PV array: modules on a `Surface` or a `Tracker`, with their DC rating at STC.
/// `bifacial` is `(rows, bifaciality)` for modules that also convert the light on their back.
#[pyclass(frozen, eq, module = "renewables.pv")]
#[derive(Clone, Copy, PartialEq)]
struct Array(pv::Array);

#[pymethods]
impl Array {
    #[new]
    #[pyo3(signature = (mount, p_dc0_w, *, gamma_pdc = None, losses = None, albedo = None, faiman = None, bifacial = None))]
    fn new(
        mount: Mount,
        p_dc0_w: f64,
        gamma_pdc: Option<f64>,
        losses: Option<&Losses>,
        albedo: Option<f64>,
        faiman: Option<(f64, f64)>,
        bifacial: Option<(Rows, f64)>,
    ) -> PyResult<Self> {
        let mut a = pv::Array::new(mount, p_dc0_w).map_err(refused)?;
        if let Some(g) = gamma_pdc {
            a = a.with_gamma_pdc(g).map_err(refused)?;
        }
        if let Some(l) = losses {
            a = a.with_losses(l.0).map_err(refused)?;
        }
        if let Some(al) = albedo {
            a = a.with_albedo(al).map_err(refused)?;
        }
        if let Some((u0, u1)) = faiman {
            a = a.with_faiman(u0, u1).map_err(refused)?;
        }
        if let Some((rows, bifaciality)) = bifacial {
            a = a.with_bifacial(rows.0, bifaciality).map_err(refused)?;
        }
        Ok(Self(a))
    }

    /// What the modules stand on: a `Surface` or a `Tracker`.
    #[getter]
    fn mount(&self) -> Mount {
        self.0.mount().into()
    }

    /// `(rows, bifaciality)`, or None.
    #[getter]
    fn bifacial(&self) -> Option<(Rows, f64)> {
        self.0.bifacial().map(|(rows, b)| (Rows(rows), b))
    }

    /// DC power at STC, W.
    #[getter]
    fn p_dc0_w(&self) -> f64 {
        self.0.p_dc0_w()
    }

    /// Temperature coefficient of power, 1/K.
    #[getter]
    fn gamma_pdc(&self) -> f64 {
        self.0.gamma_pdc()
    }

    /// The losses.
    #[getter]
    fn losses(&self) -> Losses {
        Losses(self.0.losses())
    }

    /// Ground albedo.
    #[getter]
    fn albedo(&self) -> f64 {
        self.0.albedo()
    }

    /// Faiman's (u0, u1).
    #[getter]
    fn faiman(&self) -> (f64, f64) {
        self.0.faiman()
    }

    fn __getnewargs_ex__<'py>(&self, py: Python<'py>) -> NewArgs<'py, (Mount, f64)> {
        let kwargs = PyDict::new(py);
        kwargs.set_item("gamma_pdc", self.0.gamma_pdc())?;
        kwargs.set_item("losses", Losses(self.0.losses()))?;
        kwargs.set_item("albedo", self.0.albedo())?;
        kwargs.set_item("faiman", self.0.faiman())?;
        kwargs.set_item("bifacial", self.bifacial())?;
        Ok(((self.mount(), self.0.p_dc0_w()), kwargs))
    }

    fn __repr__(&self) -> String {
        let back =
            self.bifacial().map_or(String::new(), |(r, b)| format!(", bifacial=({}, {b})", r.__repr__()));
        format!(
            "Array({}, {}, gamma_pdc={}, albedo={}{back})",
            self.mount().repr(),
            self.0.p_dc0_w(),
            self.0.gamma_pdc(),
            self.0.albedo()
        )
    }
}

/// The PVWatts inverter: AC rating and nominal efficiency.
#[pyclass(frozen, eq, module = "renewables.pv")]
#[derive(Clone, Copy, PartialEq)]
struct Inverter {
    inner: pv::Inverter,
    /// As given: the crate keeps `p_ac0_w / eta_nom`, which need not round-trip exactly.
    p_ac0_w: f64,
}

#[pymethods]
impl Inverter {
    #[new]
    #[pyo3(signature = (p_ac0_w, eta_nom = 0.96))]
    fn new(p_ac0_w: f64, eta_nom: f64) -> PyResult<Self> {
        let inner = pv::Inverter::pvwatts(p_ac0_w, eta_nom).map_err(refused)?;
        Ok(Self { inner, p_ac0_w })
    }

    /// AC rating, W.
    #[getter]
    fn p_ac0_w(&self) -> f64 {
        self.p_ac0_w
    }

    /// Nominal efficiency.
    #[getter]
    fn eta_nom(&self) -> f64 {
        self.inner.eta_nom()
    }

    fn __getnewargs__(&self) -> (f64, f64) {
        (self.p_ac0_w, self.inner.eta_nom())
    }

    fn __repr__(&self) -> String {
        format!("Inverter({}, eta_nom={})", self.p_ac0_w, self.inner.eta_nom())
    }
}

/// A skyline: elevations in degrees at equally spaced azimuths from north, clockwise.
#[pyclass(frozen, eq, module = "renewables.pv")]
#[derive(Clone, Copy, PartialEq)]
struct Horizon(pv::Horizon);

#[pymethods]
impl Horizon {
    #[new]
    fn new(py: Python<'_>, elevations_deg: &Bound<'_, PyAny>) -> PyResult<Self> {
        let e: Vec<f64> = read(py, elevations_deg)?;
        pv::Horizon::new(&e).map(Self).map_err(refused)
    }

    /// The horizon's elevation at an azimuth, degrees, interpolated.
    fn elevation_deg(&self, azimuth_deg: f64) -> f64 {
        self.0.elevation_deg(azimuth_deg)
    }

    /// The elevations as given (stored as float32).
    fn __getnewargs__(&self) -> (Vec<f64>,) {
        (self.0.points().collect(),)
    }

    fn points(&self) -> Vec<f64> {
        self.0.points().collect()
    }
}

const MAX_ARRAYS: usize = 8;

/// Every plant: 1 to `MAX_ARRAYS` arrays, one type.
type Plant = pv::System<MAX_ARRAYS>;

/// The breakdown's columns, in order.
#[derive(Default)]
struct Table {
    names: Vec<String>,
    values: Vec<Vec<f64>>,
    decomposition: &'static str,
}

impl Table {
    fn push<const N: usize>(&mut self, b: &Breakdown<N>, arrays: usize) {
        let mut row: Vec<(String, f64)> = vec![
            ("ghi".into(), b.components.ghi),
            ("dni".into(), b.components.dni),
            ("dhi".into(), b.components.dhi),
            ("horizon_hides_sun".into(), f64::from(u8::from(b.horizon_hides_sun))),
        ];
        for (i, a) in b.arrays.iter().take(arrays).enumerate() {
            row.extend([
                (format!("surface_tilt_{i}"), a.surface.tilt_deg()),
                (format!("surface_azimuth_{i}"), a.surface.azimuth_deg()),
                (format!("poa_beam_{i}"), a.poa.beam),
                (format!("poa_circumsolar_{i}"), a.poa.circumsolar),
                (format!("poa_sky_diffuse_{i}"), a.poa.sky_diffuse),
                (format!("poa_ground_diffuse_{i}"), a.poa.ground_diffuse),
                (format!("poa_total_{i}"), a.poa.total()),
                (format!("iam_{i}"), a.iam),
                (format!("back_w_m2_{i}"), a.back_w_m2),
                (format!("effective_w_m2_{i}"), a.effective_w_m2),
                (format!("cell_temperature_c_{i}"), a.cell_temperature_c),
                (format!("dc_w_{i}"), a.dc_w),
                (format!("dc_after_losses_w_{i}"), a.dc_after_losses_w),
            ]);
        }
        row.extend([
            ("dc_w".into(), b.dc_w),
            ("inverter_efficiency".into(), b.inverter_efficiency),
            ("clipped_w".into(), b.clipped_w),
            ("ac_inverter_w".into(), b.ac_inverter_w),
            ("curtailed_w".into(), b.curtailed_w),
            ("ac_w".into(), b.ac_w),
        ]);
        if self.names.is_empty() {
            self.decomposition = match b.decomposition {
                pv::Decomposition::Erbs => "erbs",
                pv::Decomposition::Dirint => "dirint",
                pv::Decomposition::Given => "given",
            };
            self.names = row.iter().map(|(n, _)| n.clone()).collect();
            self.values = vec![Vec::new(); row.len()];
        }
        for (column, (_, v)) in self.values.iter_mut().zip(row) {
            column.push(v);
        }
    }
}

fn grade(name: &str) -> PyResult<Grade> {
    match name {
        "forecast" => Ok(Grade::Forecast),
        "settlement" => Ok(Grade::Settlement),
        _ => Err(refuse(format!("grade {name:?}: forecast or settlement"))),
    }
}

/// The weather per sample: GHI alone, with its neighbours for DIRINT (the settlement grade
/// ignores them), or all three components.
struct Inputs {
    weather: Vec<Weather>,
}

impl Inputs {
    fn read(
        py: Python<'_>,
        sun: &Sun,
        ghi: &Bound<'_, PyAny>,
        dni: Option<&Bound<'_, PyAny>>,
        dhi: Option<&Bound<'_, PyAny>>,
        t_air_c: &Bound<'_, PyAny>,
        wind_m_s: &Bound<'_, PyAny>,
    ) -> PyResult<Self> {
        take!(columns(py, sun, &[("ghi", ghi), ("t_air_c", t_air_c), ("wind_m_s", wind_m_s)])?; g, t, w);
        let n = g.len();
        let at = |v: &[f64], i: usize| v.get(i).copied().unwrap_or(f64::NAN);
        let weather = match (dni, dhi) {
            (Some(dni), Some(dhi)) => {
                take!(columns(py, sun, &[("dni", dni), ("dhi", dhi)])?; dni, dhi);
                (0..n)
                    .map(|i| {
                        let c = Components { ghi: at(&g, i), dni: at(&dni, i), dhi: at(&dhi, i) };
                        Weather::from_components(c, at(&t, i), at(&w, i))
                    })
                    .collect()
            }
            (None, None) => stability(sun, &g)
                .into_iter()
                .enumerate()
                .map(|(i, s)| Weather::from_ghi(at(&g, i), at(&t, i), at(&w, i)).with_stability(s))
                .collect(),
            _ => return Err(refuse("give dni and dhi together, or neither".into())),
        };
        Ok(Self { weather })
    }
}

/// A PV plant: up to eight arrays behind one inverter, an optional export limit and horizon.
#[pyclass(frozen, module = "renewables._native")]
struct System(Plant, Inverter);

#[pymethods]
impl System {
    #[new]
    #[pyo3(signature = (arrays, inverter, *, export_limit_w = None, horizon = None))]
    fn new(
        arrays: Vec<PyRef<'_, Array>>,
        inverter: &Inverter,
        export_limit_w: Option<f64>,
        horizon: Option<&Horizon>,
    ) -> PyResult<Self> {
        let arrays: Vec<pv::Array> = arrays.iter().map(|a| a.0).collect();
        let mut plant = Plant::from_slice(&arrays, inverter.inner).map_err(refused)?;
        if let Some(limit) = export_limit_w {
            plant = plant.with_export_limit(limit).map_err(refused)?;
        }
        if let Some(h) = horizon {
            plant = plant.with_horizon(h.0);
        }
        Ok(Self(plant, *inverter))
    }

    /// The arrays.
    #[getter]
    fn arrays(&self) -> Vec<Array> {
        self.0.arrays().iter().copied().map(Array).collect()
    }

    /// The inverter.
    #[getter]
    fn inverter(&self) -> Inverter {
        self.1
    }

    /// The export limit, W, if any.
    #[getter]
    fn export_limit_w(&self) -> Option<f64> {
        self.0.export_limit_w()
    }

    /// The horizon, if any.
    #[getter]
    fn horizon(&self) -> Option<Horizon> {
        self.0.horizon().copied().map(Horizon)
    }

    /// AC power, W, per sample.
    #[pyo3(signature = (sun, ghi, t_air_c, wind_m_s, grade_name, dni = None, dhi = None))]
    #[allow(clippy::too_many_arguments, reason = "one keyword each in Python")]
    fn ac_power<'py>(
        &self,
        py: Python<'py>,
        sun: &Sun,
        ghi: &Bound<'_, PyAny>,
        t_air_c: &Bound<'_, PyAny>,
        wind_m_s: &Bound<'_, PyAny>,
        grade_name: &str,
        dni: Option<&Bound<'_, PyAny>>,
        dhi: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<Bound<'py, PyByteArray>> {
        let g = grade(grade_name)?;
        let inputs = Inputs::read(py, sun, ghi, dni, dhi, t_air_c, wind_m_s)?;
        let plant = self.0;
        let v: Vec<f64> = py.detach(|| {
            sun.positions.iter().zip(&inputs.weather).map(|(&s, &w)| plant.ac_power(s, w, g)).collect()
        });
        floats_out(py, &v)
    }

    /// Every intermediate value per sample, as named columns.
    #[pyo3(signature = (sun, ghi, t_air_c, wind_m_s, grade_name, dni = None, dhi = None))]
    #[allow(clippy::too_many_arguments, reason = "one keyword each in Python")]
    fn breakdown<'py>(
        &self,
        py: Python<'py>,
        sun: &Sun,
        ghi: &Bound<'_, PyAny>,
        t_air_c: &Bound<'_, PyAny>,
        wind_m_s: &Bound<'_, PyAny>,
        grade_name: &str,
        dni: Option<&Bound<'_, PyAny>>,
        dhi: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<(Bound<'py, PyDict>, String)> {
        let g = grade(grade_name)?;
        let inputs = Inputs::read(py, sun, ghi, dni, dhi, t_air_c, wind_m_s)?;
        let plant = self.0;
        let mut table = Table::default();
        py.detach(|| {
            for (&s, &w) in sun.positions.iter().zip(&inputs.weather) {
                table.push(&plant.breakdown(s, w, g), plant.arrays().len());
            }
        });
        let dict = PyDict::new(py);
        if table.names.is_empty() {
            // No samples: the column names of one NaN sample, with no values.
            let nan = Weather::from_ghi(f64::NAN, f64::NAN, f64::NAN);
            table.push(&plant.breakdown(SunPosition::NAN, nan, g), plant.arrays().len());
            table.values.iter_mut().for_each(Vec::clear);
        }
        for (name, values) in table.names.iter().zip(&table.values) {
            dict.set_item(name, floats_out(py, values)?)?;
        }
        Ok((dict, table.decomposition.to_owned()))
    }

    /// The orientation and DC size of a one-array plant from measured AC power.
    #[pyo3(signature = (sun, ghi, t_air_c, wind_m_s, ac_w, tilt_deg, azimuth_deg, dni = None, dhi = None))]
    #[allow(clippy::too_many_arguments, reason = "one keyword each in Python")]
    fn fit(
        &self,
        py: Python<'_>,
        sun: &Sun,
        ghi: &Bound<'_, PyAny>,
        t_air_c: &Bound<'_, PyAny>,
        wind_m_s: &Bound<'_, PyAny>,
        ac_w: &Bound<'_, PyAny>,
        tilt_deg: (f64, f64),
        azimuth_deg: (f64, f64),
        dni: Option<&Bound<'_, PyAny>>,
        dhi: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<Fit> {
        let &[array] = self.0.arrays() else {
            return Err(refuse("fit takes a plant with one array".into()));
        };
        let mut system = pv::System::new([array], self.0.inverter().to_owned());
        if let Some(limit) = self.0.export_limit_w() {
            system = system.with_export_limit(limit).map_err(refused)?;
        }
        if let Some(&h) = self.0.horizon() {
            system = system.with_horizon(h);
        }
        let inputs = Inputs::read(py, sun, ghi, dni, dhi, t_air_c, wind_m_s)?;
        take!(columns(py, sun, &[("ac_w", ac_w)])?; ac);
        let observations: Vec<pv::Observation> = sun
            .positions
            .iter()
            .zip(&inputs.weather)
            .zip(&ac)
            .map(|((&sun, &weather), &ac_w)| pv::Observation { sun, weather, ac_w })
            .collect();
        py.detach(|| system.fit(&observations, tilt_deg.0..=tilt_deg.1, azimuth_deg.0..=azimuth_deg.1))
            .map(Fit)
            .map_err(refused)
    }

    fn __repr__(&self) -> String {
        let arrays = self.0.arrays();
        let limit = self.0.export_limit_w().map_or(String::new(), |l| format!(", export_limit_w={l}"));
        format!("System({} arrays, Inverter({}){limit})", arrays.len(), self.1.p_ac0_w)
    }

    fn __getnewargs_ex__<'py>(&self, py: Python<'py>) -> NewArgs<'py, (Vec<Array>, Inverter)> {
        let kwargs = PyDict::new(py);
        kwargs.set_item("export_limit_w", self.0.export_limit_w())?;
        kwargs.set_item("horizon", self.horizon())?;
        Ok(((self.arrays(), self.1), kwargs))
    }

    fn __eq__(&self, other: &Bound<'_, PyAny>) -> bool {
        other.cast::<Self>().is_ok_and(|o| {
            let o = o.get();
            self.1 == o.1
                && self.0.arrays() == o.0.arrays()
                && self.0.export_limit_w().map(f64::to_bits) == o.0.export_limit_w().map(f64::to_bits)
                && self.0.horizon() == o.0.horizon()
        })
    }
}

/// What `System.fit` found.
#[pyclass(frozen, eq, module = "renewables.pv")]
#[derive(PartialEq)]
struct Fit(pv::Fit);

#[pymethods]
impl Fit {
    #[new]
    fn new(surface: &Surface, p_dc0_w: f64, rmse_w: f64, samples: usize) -> Self {
        Self(pv::Fit { surface: surface.0, p_dc0_w, rmse_w, samples })
    }

    fn __getnewargs__(&self) -> (Surface, f64, f64, usize) {
        (Surface(self.0.surface), self.0.p_dc0_w, self.0.rmse_w, self.0.samples)
    }

    /// The orientation that explains the measurements best.
    #[getter]
    fn surface(&self) -> Surface {
        Surface(self.0.surface)
    }

    /// The DC power at STC that goes with it, W.
    #[getter]
    fn p_dc0_w(&self) -> f64 {
        self.0.p_dc0_w
    }

    /// Root-mean-square difference to the measurements, W.
    #[getter]
    fn rmse_w(&self) -> f64 {
        self.0.rmse_w
    }

    /// Observations used.
    #[getter]
    fn samples(&self) -> usize {
        self.0.samples
    }

    fn __repr__(&self) -> String {
        let s = self.0.surface;
        format!(
            "Fit(Surface({:.1}, {:.1}), p_dc0_w={:.0}, rmse_w={:.1}, samples={})",
            s.tilt_deg(),
            s.azimuth_deg(),
            self.0.p_dc0_w,
            self.0.rmse_w,
            self.0.samples
        )
    }
}

/// A turbine's power curve: (wind speed m/s, power W) points, linear between them, 0 below
/// cut-in and above cut-out.
#[pyclass(frozen, module = "renewables._native")]
struct PowerCurve(wind::PowerCurve<Vec<(f64, f64)>>);

#[pymethods]
impl PowerCurve {
    #[new]
    #[pyo3(signature = (speeds_m_s, powers_w, *, cut_in_m_s, cut_out_m_s))]
    fn new(
        py: Python<'_>,
        speeds_m_s: &Bound<'_, PyAny>,
        powers_w: &Bound<'_, PyAny>,
        cut_in_m_s: f64,
        cut_out_m_s: f64,
    ) -> PyResult<Self> {
        let (v, p): (Vec<f64>, Vec<f64>) = (read(py, speeds_m_s)?, read(py, powers_w)?);
        if v.len() != p.len() {
            return Err(refuse(format!("speeds_m_s has {} values, powers_w {}", v.len(), p.len())));
        }
        wind::PowerCurve::new(v.into_iter().zip(p).collect(), cut_in_m_s, cut_out_m_s)
            .map(Self)
            .map_err(refused)
    }

    /// A typical curve for a turbine known only by its nameplate.
    #[staticmethod]
    fn synthetic(rated_w: f64, rotor_diameter_m: f64, cut_out_m_s: f64) -> PyResult<Self> {
        let c = wind::PowerCurve::synthetic(rated_w, rotor_diameter_m, cut_out_m_s).map_err(refused)?;
        wind::PowerCurve::new(c.points().to_vec(), c.cut_in_m_s(), c.cut_out_m_s()).map(Self).map_err(refused)
    }

    /// Power, W, per wind speed; with densities, the density-corrected curve.
    #[pyo3(signature = (wind_m_s, density_kg_m3 = None))]
    fn power<'py>(
        &self,
        py: Python<'py>,
        wind_m_s: &Bound<'_, PyAny>,
        density_kg_m3: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<Bound<'py, PyByteArray>> {
        let v: Vec<f64> = read(py, wind_m_s)?;
        let out: Vec<f64> = match density_kg_m3 {
            None => v.iter().map(|&v| self.0.power(v)).collect(),
            Some(d) => {
                let d: Vec<f64> = read(py, d)?;
                if d.len() != v.len() {
                    return Err(refuse(format!(
                        "wind_m_s has {} values, density_kg_m3 {}",
                        v.len(),
                        d.len()
                    )));
                }
                v.iter().zip(&d).map(|(&v, &d)| self.0.power_at_density(v, d)).collect()
            }
        };
        floats_out(py, &out)
    }

    /// The mean power of one interval from its speed samples.
    fn interval_mean(&self, py: Python<'_>, speeds_m_s: &Bound<'_, PyAny>, averaging: &str) -> PyResult<f64> {
        let a = match averaging {
            "curve_at_mean_speed" => wind::Averaging::CurveAtMeanSpeed,
            "mean_of_curve" => wind::Averaging::MeanOfCurve,
            _ => {
                return Err(refuse(format!("averaging {averaging:?}: curve_at_mean_speed or mean_of_curve")));
            }
        };
        Ok(self.0.interval_mean(&read::<f64>(py, speeds_m_s)?, a))
    }

    /// The points.
    #[getter]
    fn points(&self) -> Vec<(f64, f64)> {
        self.0.points().to_vec()
    }

    /// Cut-in speed, m/s.
    #[getter]
    fn cut_in_m_s(&self) -> f64 {
        self.0.cut_in_m_s()
    }

    /// Cut-out speed, m/s.
    #[getter]
    fn cut_out_m_s(&self) -> f64 {
        self.0.cut_out_m_s()
    }

    /// The largest power of the curve, W.
    #[getter]
    fn rated_w(&self) -> f64 {
        self.0.rated_w()
    }

    fn __repr__(&self) -> String {
        format!(
            "PowerCurve({} points, cut_in_m_s={}, cut_out_m_s={}, rated_w={})",
            self.0.points().len(),
            self.0.cut_in_m_s(),
            self.0.cut_out_m_s(),
            self.0.rated_w()
        )
    }

    fn __getnewargs_ex__<'py>(&self, py: Python<'py>) -> NewArgs<'py, (Vec<f64>, Vec<f64>)> {
        let (v, p) = self.0.points().iter().copied().unzip();
        let kwargs = PyDict::new(py);
        kwargs.set_item("cut_in_m_s", self.0.cut_in_m_s())?;
        kwargs.set_item("cut_out_m_s", self.0.cut_out_m_s())?;
        Ok(((v, p), kwargs))
    }

    fn __eq__(&self, other: &Bound<'_, PyAny>) -> bool {
        other.cast::<Self>().is_ok_and(|o| {
            let o = &o.get().0;
            self.0.points() == o.points()
                && self.0.cut_in_m_s().to_bits() == o.cut_in_m_s().to_bits()
                && self.0.cut_out_m_s().to_bits() == o.cut_out_m_s().to_bits()
        })
    }
}

/// Element-wise functions of equally long float64 buffers, by name.
#[pyfunction]
fn elementwise<'py>(
    py: Python<'py>,
    name: &str,
    args: Vec<Bound<'_, PyAny>>,
) -> PyResult<Bound<'py, PyByteArray>> {
    let cols = args.iter().map(|a| read::<f64>(py, a)).collect::<PyResult<Vec<_>>>()?;
    let n = cols.first().map_or(0, Vec::len);
    if cols.iter().any(|c| c.len() != n) {
        return Err(refuse(format!("{name}: arguments of different lengths")));
    }
    let f: fn(&[f64]) -> f64 = match (name, cols.len()) {
        ("faiman", 5) => |a| pv::temperature::faiman(arg(a, 0), arg(a, 1), arg(a, 2), arg(a, 3), arg(a, 4)),
        ("ross", 3) => |a| pv::temperature::ross(arg(a, 0), arg(a, 1), arg(a, 2)),
        ("sapm", 6) => |a| {
            let p = pv::temperature::Sapm { a: arg(a, 3), b: arg(a, 4), delta_t_c: arg(a, 5) };
            pv::temperature::sapm(arg(a, 0), arg(a, 1), arg(a, 2), p)
        },
        ("iam_physical", 4) => |a| pv::iam::physical(arg(a, 0), arg(a, 1), arg(a, 2), arg(a, 3)),
        ("iam_martin_ruiz", 2) => |a| pv::iam::martin_ruiz(arg(a, 0), arg(a, 1)),
        ("pvwatts_dc", 4) => |a| pv::pvwatts_dc(arg(a, 0), arg(a, 1), arg(a, 2), arg(a, 3)),
        ("pvwatts_dc_marion", 6) => {
            |a| pv::pvwatts_dc_marion(arg(a, 0), arg(a, 1), arg(a, 2), arg(a, 3), arg(a, 4), arg(a, 5) != 0.0)
        }
        ("pvwatts_inverter", 3) => |a| pv::pvwatts_inverter(arg(a, 0), arg(a, 1), arg(a, 2)),
        ("air_density", 3) => |a| atmosphere::air_density(arg(a, 0), arg(a, 1), arg(a, 2)),
        ("pressure_at_altitude", 1) => |a| atmosphere::pressure_at_altitude(arg(a, 0)),
        ("temperature_at_height", 3) => {
            |a| atmosphere::temperature_at_height(arg(a, 0), arg(a, 1), arg(a, 2))
        }
        ("pressure_at_height", 3) => |a| atmosphere::pressure_at_height(arg(a, 0), arg(a, 1), arg(a, 2)),
        ("airmass_relative", 1) => |a| atmosphere::airmass_relative(arg(a, 0)),
        ("airmass_absolute", 2) => |a| atmosphere::airmass_absolute(arg(a, 0), arg(a, 1)),
        ("speed_at_height_log", 5) => |a| {
            let p = wind::Profile::Logarithmic { roughness_m: arg(a, 3), obstacle_height_m: arg(a, 4) };
            wind::speed_at_height(arg(a, 0), arg(a, 1), arg(a, 2), p)
        },
        ("speed_at_height_power", 4) => |a| {
            wind::speed_at_height(
                arg(a, 0),
                arg(a, 1),
                arg(a, 2),
                wind::Profile::PowerLaw { exponent: arg(a, 3) },
            )
        },
        ("normalise_wind_speed", 3) => |a| wind::normalise_wind_speed(arg(a, 0), arg(a, 1), arg(a, 2)),
        _ => return Err(refuse(format!("no element-wise function {name} of {} arguments", cols.len()))),
    };
    let mut row = vec![0.0; cols.len()];
    let out: Vec<f64> = (0..n)
        .map(|i| {
            for (slot, c) in row.iter_mut().zip(&cols) {
                *slot = c.get(i).copied().unwrap_or(f64::NAN);
            }
            f(&row)
        })
        .collect();
    floats_out(py, &out)
}

fn arg(a: &[f64], i: usize) -> f64 {
    a.get(i).copied().unwrap_or(f64::NAN)
}

/// PV and wind power from weather and plant data, checked against pvlib and windpowerlib.
#[pymodule(gil_used = false)]
#[pyo3(name = "_native")]
fn python_module(m: &Bound<'_, PyModule>) -> PyResult<()> {
    let py = m.py();
    m.add("__version__", env!("CARGO_PKG_VERSION"))?;
    m.add("Error", py.get_type::<Error>())?;
    m.add("MAX_ARRAYS", MAX_ARRAYS)?;
    m.add_class::<Site>()?;
    m.add_class::<Surface>()?;
    m.add_class::<Sun>()?;
    m.add_class::<Losses>()?;
    m.add_class::<Tracker>()?;
    m.add_class::<Rows>()?;
    m.add_class::<Array>()?;
    m.add_class::<Inverter>()?;
    m.add_class::<Horizon>()?;
    m.add_class::<System>()?;
    m.add_class::<Fit>()?;
    m.add_class::<PowerCurve>()?;
    m.add_function(wrap_pyfunction!(sun_position, m)?)?;
    m.add_function(wrap_pyfunction!(sun_from_angles, m)?)?;
    m.add_function(wrap_pyfunction!(of_time, m)?)?;
    m.add_function(wrap_pyfunction!(weighted_cell_temperature, m)?)?;
    m.add_function(wrap_pyfunction!(incidence_deg, m)?)?;
    m.add_function(wrap_pyfunction!(clear_sky_ineichen, m)?)?;
    m.add_function(wrap_pyfunction!(clear_sky_haurwitz, m)?)?;
    m.add_function(wrap_pyfunction!(clear_sky_rest2, m)?)?;
    m.add_function(wrap_pyfunction!(erbs, m)?)?;
    m.add_function(wrap_pyfunction!(dirint, m)?)?;
    m.add_function(wrap_pyfunction!(engerer2, m)?)?;
    m.add_function(wrap_pyfunction!(yang4, m)?)?;
    m.add_function(wrap_pyfunction!(transpose, m)?)?;
    m.add_function(wrap_pyfunction!(track, m)?)?;
    m.add_function(wrap_pyfunction!(infinite_sheds, m)?)?;
    m.add_function(wrap_pyfunction!(quality_check, m)?)?;
    m.add_function(wrap_pyfunction!(detect_clear_sky, m)?)?;
    m.add_function(wrap_pyfunction!(variability_index, m)?)?;
    m.add_function(wrap_pyfunction!(performance_ratio, m)?)?;
    m.add_function(wrap_pyfunction!(performance_ratio_corrected, m)?)?;
    m.add_function(wrap_pyfunction!(elementwise, m)?)?;
    Ok(())
}
