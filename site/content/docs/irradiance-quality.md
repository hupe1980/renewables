+++
title = "Decomposition, REST2 and quality control"
description = "Split GHI into beam and diffuse with DIRINT, Engerer2 or YANG4, compute the REST2 clear sky, and check measured irradiance against the BSRN limits."
weight = 36
+++

Most data gives you only **GHI**, the light on a flat sensor. A tilted roof needs to know
how much of it came straight from the sun (DNI) and how much from the sky (DHI). That split
is called decomposition. It is the largest source of error in a GHI-only chain;
[Accuracy](@/docs/accuracy.md) has the numbers.

Measured irradiance has another problem. Sensors fail in quiet ways: a pyranometer dome
ices over, a tracker stops, a logger swaps two columns. If a measurement feeds a
lost-energy claim or trains a model, check it first.

## DIRINT: the forecast grade

`irradiance::erbs` reads one number, the clearness index (GHI over the light at the top of
the atmosphere). `irradiance::dirint` (Perez et al. 1992) also reads the sun's height, the air
pressure and how steady the sky is. A GHI that jumps from one hour to the next means broken
clouds, and broken clouds let less beam through than a thin, even veil with the same GHI.

The forecast grade uses it for every GHI-only weather. Give it the values before and after:

```rust,hide_lines=1 2 3 4 5 17 18
# use renewables::{Site, Surface, UtcTime, irradiance, pv, sun};
# let site = Site::new(52.52, 13.40, 34.0)?;
# let plant = pv::System::new([pv::Array::new(Surface::new(30.0, 90.0)?, 10_000.0)?], pv::Inverter::pvwatts(8_000.0, 0.96)?);
# let start = UtcTime::from_ymd_hms(2026, 6, 21, 8, 0, 0)?.unix_seconds();
# let hour = |k: i64| sun::position_during(site, UtcTime::from_unix(start + 3600 * k), UtcTime::from_unix(start + 3600 * (k + 1)));
// Three hourly means of a forecast, each with its sun.
let (before, now, after) = ((420.0, hour(0)), (610.0, hour(1)), (450.0, hour(2)));

let stability = irradiance::stability_index(now, Some(before), Some(after));
let weather = pv::Weather::from_ghi(now.0, 22.0, 2.0).with_stability(stability);
let b = plant.breakdown(now.1, weather, pv::Grade::Forecast);
assert_eq!(b.decomposition, pv::Decomposition::Dirint);

// The same split on its own.
let c = irradiance::dirint(now.0, now.1, stability);
assert_eq!(c.dni, b.components.dni);
# assert!(b.ac_w > 0.0);
# Ok::<(), renewables::Error>(())
```

Neighbours are the values one step away, at most about 1.5 hours; pass `None` for one that is
missing. Without any, DIRINT still beats Erbs on east and west roofs, but not on a south roof
in winter. In Python the neighbours come from the series itself.

`Grade::Settlement` keeps Erbs and ignores the stability. DIRINT's fourth input, the dew
point, is not offered: weather services rarely deliver it with the irradiance, and pvlib
defines the model without it.

## Engerer2: when you know the clear sky

`irradiance::engerer2` needs the site's clear-sky GHI. It reads five numbers:

- the clearness index;
- how far the sky is from clear (the clear-sky GHI minus the measured one);
- the zenith angle;
- the apparent solar time;
- the share of GHI above the clear sky: clouds can briefly add light (cloud enhancement).

Bright and Engerer (2019) refitted the model on worldwide data with a coefficient set for
each averaging period. Name the one that matches your data:

```rust,hide_lines=12 13
use renewables::irradiance::{self, Resolution};
use renewables::{Site, UtcTime, sun};

let site = Site::new(52.52, 13.40, 34.0)?;
let s = sun::position(site, UtcTime::from_ymd_hms(2026, 6, 21, 11, 0, 0)?);

// Clear-sky GHI from Ineichen with a Linke turbidity of 3 (any clear-sky model will do).
let clear = irradiance::clear_sky_ineichen(s, site, 3.0).ghi;

let c = irradiance::engerer2(610.0, clear, s, Resolution::FifteenMinutes);
println!("DNI {:.0} W/m², DHI {:.0} W/m²", c.dni, c.dhi);
# assert!(c.dni > 0.0 && c.dhi > 0.0);
# Ok::<(), renewables::Error>(())
```

There is no default resolution. A one-minute value and an hourly mean of the same sky
split differently: averaging smooths out the minutes of full sun between clouds.

| Resolution | Use it for |
|---|---|
| `OneMinute`, `FiveMinutes`, `TenMinutes` | station data, fast pyranometers |
| `FifteenMinutes`, `ThirtyMinutes` | satellite products, meters, market intervals |
| `Hourly` | weather forecasts, reanalyses |

For an interval mean, use `sun::position_during`: the sun position and the solar time then
belong to the middle of the sunlit part of the interval.

### Into the plant

Give the plant the components: `pv::Weather::from_components(c, t_air_c, wind_m_s)`. The
clear sky decides the result. With Haurwitz, which knows neither altitude nor haze, Engerer2
was 8 to 17 % worse than Erbs on a south roof at nine of ten German stations. Use the
provider's clear-sky field, REST2, or Ineichen with the site's Linke turbidity.

### Details

- Engerer2 uses the **geometric** zenith and the sun's `dni_extra_w_m2`, as the reference
  does. Night follows the crate's rule: with the apparent elevation at or below 0°, every
  component is 0.
- Above 87° zenith, or with a negative GHI, DNI is 0 and DHI equals GHI.
- The solar time is `SunPosition::solar_time_h`, from Ridley et al. (2010)'s equation of
  time, the one the model was fitted with (`sun::solar_time_h` gives it for any instant and
  longitude). It is within a minute of the sun's true meridian crossing.
- The daily coefficient set is left out: a day has no single sun position.

## YANG4: one-minute data

On one-minute data, `irradiance::yang4` splits better still (best of the models in Yang's
2022 comparison at 126 stations). It adds one predictor to Engerer2: the diffuse fraction
of the whole hour. A clear minute in a broken hour gets more diffuse light than the same
minute in a blue hour, because cloud edges scatter light.

```rust,hide_lines=1 2 3 4 5 6 7 8 9 10 11 12 13 18 19
# use renewables::irradiance;
# use renewables::{Site, UtcTime, sun};
# let site = Site::new(52.52, 13.40, 34.0)?;
# let at = |m: i64| UtcTime::from_unix(1_782_036_000 + 60 * m); // 21 June 2026, 10:00 UTC
# let minutes: Vec<_> = (1..=60)
#     .map(|m| {
#         let s = sun::position(site, at(m));
#         let clear = irradiance::clear_sky_ineichen(s, site, 3.0).ghi;
#         let ghi = if m % 20 < 8 { 0.35 * clear } else { clear };
#         (s, ghi, clear)
#     })
#     .collect();
# let mid_hour = sun::position(site, at(30));
// The hour (10:00, 11:00]: its minutes' GHI and clear-sky GHI, and the sun at 10:30.
let hourly_k = irradiance::hourly_diffuse_fraction(minutes.iter().map(|&(_, ghi, clear)| (ghi, clear)), mid_hour);
let (s, ghi, clear) = minutes[50];
let c = irradiance::yang4(ghi, clear, s, hourly_k);
# assert!(c.dni > 500.0);
# Ok::<(), renewables::Error>(())
```

`hourly_diffuse_fraction` takes the hour's `(ghi, clear_sky)` pairs from any iterator,
skips NaN, and gives NaN when half the hour or more is missing or the sun is down at
mid-hour. Hours run as bsrn's do: (h − 1, h], the sun at h − 30 min. Everything else is as
for Engerer2.

## REST2: clear sky from the atmosphere

`clear_sky_ineichen` describes the atmosphere with one number. `irradiance::clear_sky_rest2`
(Gueymard 2008) reads what makes the sky clear or hazy, in two spectral bands: aerosols
(Ångström α and β), water vapour, ozone, NO₂, pressure and the ground's albedo. It ranked
near the top of 75 and 95 clear-sky models compared worldwide (Sun et al. 2019, 2021), when
the inputs are good.

```rust,hide_lines=1 2 3 4 17 18
# use renewables::irradiance::{self, Rest2Atmosphere};
# use renewables::{Site, UtcTime, sun};
# let site = Site::new(52.52, 13.40, 34.0)?;
# let s = sun::position(site, UtcTime::from_ymd_hms(2026, 6, 21, 11, 0, 0)?);
let alpha = 1.3;
let atmosphere = Rest2Atmosphere {
    pressure_pa: 101_000.0,
    albedo: 0.2,
    angstrom_alpha: alpha,
    angstrom_beta: 0.12 * 0.55_f64.powf(alpha), // from an AOD of 0.12 at 550 nm
    ozone_atm_cm: 0.33,                          // 330 Dobson units
    precipitable_water_cm: 2.1,                  // 21 kg/m²
    no2_atm_cm: 0.0002,
};
let c = irradiance::clear_sky_rest2(s, atmosphere);
println!("GHI {:.0}, DNI {:.0}, DHI {:.0} W/m²", c.ghi, c.dni, c.dhi);
# assert!(c.ghi > 850.0);
# Ok::<(), renewables::Error>(())
```

Where the inputs come from:

| Field | Source |
|---|---|
| `angstrom_alpha`, `angstrom_beta`, `ozone_atm_cm`, `precipitable_water_cm`, `albedo` | MERRA-2 (`ALPHA`, `BETA`, `TO3`, `TQV`, `ALBEDO`, as bsrn's `fetch_rest2` reads them) or CAMS |
| `angstrom_beta` from an optical depth at 550 nm | `τ₅₅₀ · 0.55^α` (Open-Meteo's air-quality API gives `aerosol_optical_depth`) |
| `precipitable_water_cm` | total column water vapour in kg/m², divided by 10 |
| `pressure_pa` | surface pressure, or `atmosphere::pressure_at_altitude` |

Values outside REST2's ranges are clipped, as bsrn does. REST2 uses the geometric zenith
and the sun's `dni_extra_w_m2`; it is 0 while the sun's centre is below the horizon. A
negative component, possible only in an implausible atmosphere, is NaN. The clear sky feeds
Engerer2 and YANG4 like any other.

## Quality control

`quality::check` runs the BSRN tests of Long and Shi (2008) on one set of components:

```rust,hide_lines=12
use renewables::irradiance::Components;
use renewables::{Site, UtcTime, quality, sun};

let s = sun::position(Site::new(52.52, 13.40, 34.0)?, UtcTime::from_ymd_hms(2026, 6, 21, 11, 0, 0)?);

let report = quality::check(Components { ghi: 820.0, dni: 790.0, dhi: 140.0 }, s);
assert!(report.passes());

// The logger swapped DNI and DHI: the three no longer add up.
let report = quality::check(Components { ghi: 820.0, dni: 140.0, dhi: 790.0 }, s);
assert!(!report.closure);
# Ok::<(), renewables::Error>(())
```

Each value gets a `quality::Level` against limits that depend on the sun's height:

| Level | Meaning |
|---|---|
| `Plausible` | within the extremely rare limits |
| `ExtremelyRare` | possible but rare, such as cloud enhancement: keep it and look at it |
| `PhysicallyImpossible` | outside what the sun can deliver: a fault |
| `Missing` | NaN |

The levels are ordered, so `report.ghi.max(report.dni)` gives the worst of two.

Two comparisons check the values against each other:

- **Closure** (`quality::closure_holds`): GHI must equal `DNI · cos z + DHI` within 8 %
  (zenith up to 75°) or 15 % (lower sun). It fails on a stopped tracker, a shaded or
  unshaded diffuse sensor, swapped columns.
- **Diffuse ratio** (`quality::diffuse_ratio_holds`): DHI may not exceed GHI by more than
  5 % (10 % for a low sun).

Both are tested only where they mean something: GHI above 50 W/m². Below that they hold.

A flag is not a verdict. An extremely rare GHI can be real, and a failed closure says that
one of the three values is wrong, not which one. Use the report to decide what to look at,
and keep the decision with a person.

With GHI only, use `quality::ghi` alone. To find the clear-sky periods in a measured series,
see [Measured data](@/docs/measured-data.md).

## Verification

DIRINT is checked against pvlib on all 252 conditions of its table (282 rows, 1e-11
relative). Engerer2, YANG4, REST2, the solar time and every quality flag are checked against
[bsrn](https://github.com/dazhiyang/bsrn) 0.2.1 on 16,024 rows: Engerer2 at all six
resolutions at four sites on four days; YANG4 on one-minute days at three sites with
clouds, cloud enhancement and gaps (6e-13 W/m²); REST2 for seven atmospheres, clipped
inputs included, to 1e-15 relative; the solar time over a year at ten longitudes; the
quality tests 0.01 W/m² either side of every limit. See
[Verification](@/docs/verification.md).

## References

- R. Perez, P. Ineichen, E. Maxwell, R. Seals, A. Zelenka (1992), *Dynamic global-to-direct irradiance conversion models*, ASHRAE Transactions 98(1), 354–369.
- J. M. Bright, N. A. Engerer (2019), *Engerer2: Global re-parameterisation, update, and validation of an irradiance separation model at different temporal resolutions*, Journal of Renewable and Sustainable Energy 11(3), 033701.
- N. A. Engerer (2015), *Minute resolution estimates of the diffuse fraction of global irradiance for southeastern Australia*, Solar Energy 116, 215–237.
- D. Yang (2021), *Temporal-resolution cascade model for separation of 1-min beam and diffuse irradiance*, Journal of Renewable and Sustainable Energy 13(5), 056101.
- D. Yang (2022), *Estimating 1-min beam and diffuse irradiance from the global irradiance: a review and an extensive worldwide comparison of latest separation models at 126 stations*, Renewable and Sustainable Energy Reviews 159, 112195.
- C. A. Gueymard (2008), *REST2: High-performance solar radiation model for cloudless-sky irradiance, illuminance, and photosynthetically active radiation – Validation with a benchmark dataset*, Solar Energy 82(3), 272–285.
- X. Sun, J. M. Bright, C. A. Gueymard, B. Acord, P. Wang, N. A. Engerer (2019), *Worldwide performance assessment of 75 global clear-sky irradiance models using principal component analysis*, Renewable and Sustainable Energy Reviews 111, 550–570.
- X. Sun, J. M. Bright, C. A. Gueymard, X. Bai, B. Acord, P. Wang (2021), *Worldwide performance assessment of 95 direct and diffuse clear-sky irradiance models using principal component analysis*, Renewable and Sustainable Energy Reviews 135, 110087.
- B. Ridley, J. Boland, P. Lauret (2010), *Modelling of diffuse solar fraction with multiple predictors*, Renewable Energy 35(2), 478–483.
- C. N. Long, Y. Shi (2008), *An automated quality assessment and control algorithm for surface radiation measurements*, The Open Atmospheric Science Journal 2, 23–37.
