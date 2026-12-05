+++
title = "Engerer2 and quality control"
description = "Split GHI into beam and diffuse with Engerer2 at your data's resolution, and check measured GHI, DNI and DHI against the BSRN limits before they settle anything."
weight = 36
+++

Most data gives you only **GHI**, the light on a flat sensor. A tilted roof needs to know
how much of it came straight from the sun (DNI) and how much from the sky (DHI). That split
is called decomposition. It is the largest source of error in a GHI-only chain.

Measured irradiance has another problem. Sensors fail in quiet ways: a pyranometer dome
ices over, a tracker stops, a logger swaps two columns. If a measurement feeds a
lost-energy claim or trains a model, check it first.

## Engerer2: a better split when you know the clear sky

`irradiance::erbs` reads one number, the clearness index (GHI over the light at the top of
the atmosphere). `irradiance::engerer2` reads five:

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

Give the weather its clear sky and the forecast grade splits with Engerer2:

```rust,hide_lines=1 2 3 4 5 10 11
# use renewables::irradiance::{self, Resolution};
# use renewables::{Site, Surface, UtcTime, pv, sun};
# let site = Site::new(52.52, 13.40, 34.0)?;
# let s = sun::position(site, UtcTime::from_ymd_hms(2026, 6, 21, 11, 0, 0)?);
# let plant = pv::System::new([pv::Array::new(Surface::new(35.0, 180.0)?, 10_000.0)?], pv::Inverter::pvwatts(8_000.0, 0.96)?);
let clear = irradiance::clear_sky_ineichen(s, site, 3.0).ghi;
let weather = pv::Weather::from_ghi(610.0, 22.0, 2.0).with_clear_sky(clear, Resolution::Hourly);
let b = plant.breakdown(s, weather, pv::Grade::Forecast);
assert_eq!(b.decomposition, pv::Decomposition::Engerer2(Resolution::Hourly));
# assert!(b.ac_w > 0.0);
# Ok::<(), renewables::Error>(())
```

`Grade::Settlement` ignores the clear sky and keeps Erbs, so a counterparty can still
reproduce it with pvlib. Without a clear sky both grades use Erbs, which needs nothing but
GHI. For an interval mean from `sun::position_during`, give the clear-sky mean over the
same interval.

### Details

- Engerer2 uses the **geometric** zenith and the sun's `dni_extra_w_m2`, as the reference
  does. Night follows the crate's rule: with the apparent elevation at or below 0°, every
  component is 0.
- Above 87° zenith, or with a negative GHI, DNI is 0 and DHI equals GHI.
- The solar time is `SunPosition::solar_time_h`, from Ridley et al. (2010)'s equation of
  time, the one the model was fitted with (`sun::solar_time_h` gives it for any instant and
  longitude). It is within a minute of the sun's true meridian crossing.
- The daily coefficient set is left out: a day has no single sun position.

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

Engerer2, the solar time and every quality flag are checked against
[bsrn](https://github.com/dazhiyang/bsrn) 0.2.1 on 6,992 rows: Engerer2 at all six
resolutions at four sites on four days, the solar time over a year at ten longitudes, and
the quality tests 0.01 W/m² either side of every limit. See
[Verification](@/docs/verification.md).

## References

- J. M. Bright, N. A. Engerer (2019), *Engerer2: Global re-parameterisation, update, and validation of an irradiance separation model at different temporal resolutions*, Journal of Renewable and Sustainable Energy 11(3), 033701.
- N. A. Engerer (2015), *Minute resolution estimates of the diffuse fraction of global irradiance for southeastern Australia*, Solar Energy 116, 215–237.
- B. Ridley, J. Boland, P. Lauret (2010), *Modelling of diffuse solar fraction with multiple predictors*, Renewable Energy 35(2), 478–483.
- C. N. Long, Y. Shi (2008), *An automated quality assessment and control algorithm for surface radiation measurements*, The Open Atmospheric Science Journal 2, 23–37.
