# renewables

> **Experimental.** The API may still change before 1.0.

What a PV plant or a wind turbine produces from the weather, in Rust.

- **PV:** NREL SPA sun position; Ineichen and REST2 clear sky; Erbs, DIRINT, Engerer2
  and YANG4 decomposition; Perez transposition; cell temperature; PVWatts with up to `N` arrays on one
  inverter (the count fixed or read from a file), single-axis trackers with backtracking, bifacial
  modules, a horizon and an export limit; correct interval means.
- **Measured data:** BSRN quality control, clear-sky detection, the plant's orientation and
  kWp fitted to its meter, the performance ratio (IEC 61724-1 and weather-corrected), the
  variability index.
- **Wind:** power curves with explicit cut-in and cut-out, a synthetic curve for a turbine
  known only by its rated power and rotor, quarter-hour means, a forecast's
  wind taken to hub height, IEC air density and the density-corrected curve.

Every model equals its reference implementation (pvlib-python, bsrn, pvanalytics,
windpowerlib, OpenOA, RESKit), checked against committed fixtures on every `cargo test`; the split of
GHI is chosen by [measurement](https://hupe1980.github.io/renewables/docs/accuracy/). No I/O, no
allocation, no dependencies; `no_std` with `libm`. From Python: `pip install renewables`,
the same models over numpy arrays and pandas time indexes.

[Guide](https://hupe1980.github.io/renewables/docs/getting-started/) ·
[How it works](https://hupe1980.github.io/renewables/docs/how-it-works/) ·
[From Open-Meteo](https://hupe1980.github.io/renewables/docs/open-meteo/) ·
[Decomposition, REST2 and quality control](https://hupe1980.github.io/renewables/docs/irradiance-quality/) ·
[Accuracy](https://hupe1980.github.io/renewables/docs/accuracy/) ·
[Measured data](https://hupe1980.github.io/renewables/docs/measured-data/) ·
[Trackers and bifacial](https://hupe1980.github.io/renewables/docs/trackers/) ·
[Wind](https://hupe1980.github.io/renewables/docs/wind/) ·
[Coming from pvlib](https://hupe1980.github.io/renewables/docs/pvlib/) ·
[Python](https://hupe1980.github.io/renewables/docs/python/) ·
[API](https://docs.rs/renewables)

```rust
use renewables::{Site, Surface, UtcTime, pv, sun};

// A 10 kWp south roof at 35° in Berlin on an 8 kW inverter.
let site = Site::new(52.52, 13.40, 34.0)?; // latitude °, longitude °, altitude m
let plant = pv::System::new(
    [pv::Array::new(Surface::new(35.0, 180.0)?, 10_000.0)?], // tilt °, azimuth ° from north; W DC
    pv::Inverter::pvwatts(8_000.0, 0.96)?,                   // W AC, nominal efficiency
);

// 21 June, 11:00 UTC: 850 W/m² global horizontal, 24 °C, 2 m/s wind.
let t = UtcTime::from_ymd_hms(2026, 6, 21, 11, 0, 0)?;
let weather = pv::Weather::from_ghi(850.0, 24.0, 2.0);
let p = plant.ac_power(sun::position(site, t), weather, pv::Grade::Forecast);
assert!(p > 6_000.0 && p <= 8_000.0);

// Why that number: every step of the chain.
let b = plant.breakdown(sun::position(site, t), weather, pv::Grade::Forecast);
let [roof] = b.arrays;
assert!(roof.poa.total() > 850.0); // the tilted roof catches more than the ground
assert!(roof.cell_temperature_c > 24.0); // and runs hotter than the air
assert_eq!(b.ac_w, p);

// At night the answer is exactly zero.
let night = UtcTime::from_ymd_hms(2026, 6, 21, 23, 0, 0)?;
assert_eq!(plant.ac_power(sun::position(site, night), weather, pv::Grade::Forecast), 0.0);
# Ok::<(), renewables::Error>(())
```

An east–west roof, a hill to the east, and an hourly forecast whose values are means over
the hour:

```rust
use renewables::{Site, Surface, UtcTime, pv, sun};

let site = Site::new(52.52, 13.40, 34.0)?;
let mut skyline = [2.0; 36]; // horizon elevation every 10° from north
skyline[6..=12].fill(12.0); // 12° from 60° to 120°
let plant = pv::System::new(
    [
        pv::Array::new(Surface::new(30.0, 90.0)?, 5_000.0)?,
        pv::Array::new(Surface::new(30.0, 270.0)?, 5_000.0)?,
    ],
    pv::Inverter::pvwatts(8_000.0, 0.96)?,
)
.with_horizon(pv::Horizon::new(&skyline)?)
.with_export_limit(6_000.0)?;

// GHI averaged over 04:00–05:00 UTC: the sun for that interval, not for an instant.
let start = UtcTime::from_ymd_hms(2026, 6, 21, 4, 0, 0)?;
let end = UtcTime::from_ymd_hms(2026, 6, 21, 5, 0, 0)?;
let sun = sun::position_during(site, start, end);
let mean_w = plant.ac_power(sun, pv::Weather::from_ghi(180.0, 14.0, 2.0), pv::Grade::Forecast);
assert!(mean_w > 0.0 && mean_w < 6_000.0);
# Ok::<(), renewables::Error>(())
```

A wind turbine's power from its published curve, for forecasts and plausibility checks
(the settlement `P_theo` of a Redispatch lost-energy claim is
[bilarem](https://docs.rs/bilarem)'s `wind::CertifiedCurve`, in exact decimals):

```rust
use renewables::wind::{Averaging, PowerCurve};

// The published curve in (m/s, W); cut-in 3 m/s, cut-out 25 m/s.
const CURVE: &[(f64, f64)] = &[
    (3.0, 40_000.0), (5.0, 380_000.0), (7.0, 1_150_000.0), (9.0, 1_900_000.0),
    (10.0, 2_000_000.0), (25.0, 2_000_000.0),
];
let curve = PowerCurve::new(CURVE, 3.0, 25.0)?;
assert_eq!(curve.power(6.0), 765_000.0); // linear between published points
assert_eq!(curve.power(25.5), 0.0); // above the cut-out

// A quarter hour from one-minute speeds: the averaging is named, never assumed.
let minutes = [9.1, 9.8, 10.4, 9.6, 8.9, 10.2, 9.7, 9.3, 10.6, 9.9, 9.4, 10.1, 9.5, 9.8, 10.0];
let mean_w = curve.interval_mean(&minutes, Averaging::MeanOfCurve);
assert!(mean_w < curve.interval_mean(&minutes, Averaging::CurveAtMeanSpeed));
# Ok::<(), renewables::Error>(())
```

## What is in it

| Module | Models | Reference |
|---|---|---|
| `sun` | NREL SPA with refraction; ΔT (Espenak–Meeus); angle of incidence; the sun for an interval mean; apparent solar time (Ridley) | `solarposition.spa_python`, `spa.calculate_deltat`, `irradiance.aoi`; bsrn `_apparent_solar_time` |
| `atmosphere` | pressure from altitude; Kasten–Young relative and absolute airmass; IEC 61400-12-1 humid air density; temperature and pressure at hub height | pvlib `alt2pres`, `get_relative_airmass`, `get_absolute_airmass`; OpenOA `compute_air_density`; windpowerlib `linear_gradient`, `ideal_gas` |
| `irradiance` | extraterrestrial (Spencer); Haurwitz, Ineichen and REST2 clear sky; Erbs, DIRINT, Engerer2 and YANG4 decomposition; isotropic, Hay–Davies, HDKR and Perez transposition; ground reflection | `get_extra_radiation`, `clearsky.haurwitz`, `clearsky.ineichen`, `erbs`, `dirint`, `isotropic`, `haydavies`, `reindl`, `perez`, `get_ground_diffuse`; bsrn `engerer2_separation`, `yang4_separation`, `rest2_model` |
| `quality` | BSRN limits (physically possible, extremely rare) for GHI, DNI, DHI; closure; diffuse ratio; clear-sky detection (Reno–Hansen, Jordan–Hansen limits); variability index | bsrn `qc.ppl`, `qc.erl`, `qc.closure`, `qc.diff_ratio`; pvlib `detect_clearsky`; pvanalytics `variability_index` |
| `pv::temperature`, `pv::iam` | Ross, Faiman, SAPM; physical (Fresnel) and Martin–Ruiz incidence-angle modifiers | `temperature.ross`, `faiman`, `sapm_cell`; `iam.physical`, `iam.martin_ruiz` |
| `pv` | PVWatts DC (with Marion's low-light correction), losses, inverter; `System` with several arrays (`from_slice` when the count comes from a file), a horizon and an export limit; `Tracker` with backtracking; the back of bifacial modules (`infinite_sheds`); performance ratio, plain and temperature-corrected; orientation and kWp fitted to a meter | `pvwatts_dc`, `pvwatts_losses`, `inverter.pvwatts`, `pvwatts_multi`, `tracking.singleaxis`, `bifacial.infinite_sheds`; pvanalytics `performance_ratio_nrel`, `infer_orientation_fit_pvwatts` |
| `wind` | power curve (linear, cut-in, cut-out), interval means by a named `Averaging`, the curve at the site's density (Svenningsen), a synthetic curve from rated power and rotor diameter (Ryberg); wind speed at hub height (log law, power law); density-normalised wind speed | windpowerlib `power_curve`, `power_curve_density_correction`, `logarithmic_profile`, `hellman`; OpenOA `air_density_adjusted_wind_speed`; RESKit `PowerCurve.from_specific_power` |

Each step is a plain function you can call alone. `pv::System` runs them for a plant
(arrays → inverter → export limit) with a required `Grade`:

| Grade | Promise |
|---|---|
| `Settlement` | a fixed pvlib composition a counterparty can reproduce (the module-plane irradiance of a lost-energy claim); frozen within a major version |
| `Forecast` | the set that measured best for the input (DIRINT for GHI); may improve in a minor version |

They differ only in how they split GHI: Erbs for settlement, DIRINT for forecasts. At ten
German weather stations DIRINT cuts the hourly error on east and west roofs from 7 to 8 % to
about 6 %. It does best when it knows the hours before and after:
`Weather::from_ghi(…).with_stability(irradiance::stability_index(…))`. With DNI and DHI given,
both grades are the same. The rest of the chain is Perez 1990, the physical IAM, Faiman,
PVWatts and the PVWatts inverter, equal to the same functions of pvlib to 1e-9 relative.

## Conventions

| Quantity | Unit and frame |
|---|---|
| Time | `UtcTime`, an instant in UTC; `From` jiff and time behind features |
| Angles | degrees; azimuth from north, clockwise (south 180°); tilt from horizontal |
| Irradiance | W/m²; GHI, DNI, DHI in `Components`; plane of array in `PlaneOfArray` |
| Temperature | °C |
| Power | W, generation positive |
| Sun position | apparent (refracted) elevation, as pvlib's `ModelChain` uses |
| Interval means | `sun::position_during(site, start, end)`; the plant returns the interval's mean power |
| Wind | m/s at hub height; air density kg/m³; relative humidity a fraction 0–1 |

Night is exact: with the sun's apparent elevation at or below 0°, every irradiance and
power is 0; `SunPosition::NIGHT` is such a sun, for a slot with no valid site. NaN in gives NaN out, never a plausible number. Physics functions never panic
and never fail; constructors and the series functions return an `Error` that names the
value and the allowed range.

Where renewables deliberately differs from pvlib, bsrn, pvanalytics, windpowerlib,
OpenOA or RESKit (night, NaN, raising, missing data) is listed under
[Verification](https://hupe1980.github.io/renewables/docs/verification/#where-renewables-differs-from-the-references).

## Features

| Feature | Default | What it does |
|---|---|---|
| `std` | yes | float math from the standard library |
| `libm` | no | float math from `libm`, for `no_std` (for example `thumbv7em-none-eabihf`) |
| `jiff`, `time` | no | `From` their instants into `UtcTime` (chrono is unmaintained: convert with `UtcTime::from_unix_nanos`) |

The minimum Rust version is 1.85 for the default build, `libm` and `jiff`; `time` needs
Rust 1.88, as time 0.3.47 does.

With neither `std` nor `libm` the build stops and says which to enable.

## Verified against the references

`tests/fixtures/` holds 45,446 rows produced by pinned pvlib 0.16.2, bsrn 0.2.1,
pvanalytics 0.2.2, windpowerlib 0.2.2, OpenOA 3.3.1 and RESKit 0.5.0 (`just oracle` regenerates and checks
them). The sun position agrees to 1e-9°, the plant chain to 1e-9 relative, the
closed-form models to 1e-12 relative, and every quality and clear-sky flag exactly. Details:
[Verification](https://hupe1980.github.io/renewables/docs/verification/).

## Citing

[CITATION.cff](https://github.com/hupe1980/renewables/blob/main/CITATION.cff); GitHub's "Cite this repository" reads it.

## Licence

MIT or Apache-2.0, at your option. Model sources and attributions: [NOTICE](https://github.com/hupe1980/renewables/blob/main/NOTICE).
