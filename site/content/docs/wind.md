+++
title = "Wind power curves"
description = "Wind power in Rust: the certified power curve (linear, cut-in, cut-out, quarter-hour means), a forecast's wind taken to hub height, hub air density and the density-corrected curve, checked against windpowerlib and OpenOA."
weight = 38
+++

A turbine's **power curve** is its certified table of wind speed at hub height against
electrical power. Reading it at a measured speed gives the power the turbine could have
produced. In a Redispatch lost-energy claim that number is `P_theo`. renewables reads the
curve. The claim itself (correction factors, comparison periods, money) belongs to the
settlement engine.

## A curve in five lines

```rust,hide_lines=13
use renewables::wind::{Averaging, PowerCurve};

// (m/s, W) as published; cut-in 3 m/s, cut-out 25 m/s.
const CURVE: &[(f64, f64)] = &[
    (3.0, 40_000.0), (4.0, 160_000.0), (5.0, 380_000.0), (6.0, 720_000.0),
    (7.0, 1_150_000.0), (8.0, 1_600_000.0), (9.0, 1_900_000.0), (10.0, 2_000_000.0),
    (25.0, 2_000_000.0),
];
let curve = PowerCurve::new(CURVE, 3.0, 25.0)?;

let p_theo = curve.power(7.4); // W at 7.4 m/s
assert!((p_theo - 1_330_000.0).abs() < 1e-6);
# Ok::<(), renewables::Error>(())
```

The points can live anywhere: a `&'static` table in code, an array, or a `Vec` read
from the manufacturer's file. The curve keeps your storage and never allocates.

## How the curve is read

| Speed | Power |
|---|---|
| below the cut-in | 0 |
| on a published point | the published power, exactly |
| between two points | linear between them |
| at the cut-out | the published power (tables list the rated power there) |
| above the cut-out | 0 |
| NaN | NaN |

The interpolation is linear, as IEC 61400-12-1 does it. The BNetzA's BilAReM annex
(3.2.2.1) asks for the same thing: if the curve is not published in 0.1 m/s steps, *"sind
anhand der vorhandenen Werte die Zwischenschritte linear zu interpolieren"* (fill in the
steps in between by linear interpolation). Interpolating onto a 0.1 m/s grid and then
reading a speed with 0.1 m/s resolution gives the same number as reading the curve
directly. A test pins this on every 0.1 m/s step from 0 to 30 m/s.

The curve is used **as published**: no air-density correction, which BilAReM does not
apply to the certified curve, and no hysteresis around the cut-out.

## A quarter hour from finer speeds

A quarter-hour `P_theo` from one-minute or ten-second speeds can mean two things:

| `Averaging` | Formula | Differs where |
|---|---|---|
| `CurveAtMeanSpeed` | `P(mean(v))` | |
| `MeanOfCurve` | `mean(P(v))` | the curve bends: below at the rated knee, above near the cut-in, and it counts minutes above the cut-out as 0 |

BilAReM's *"durchschnittliche theoretische Leistung"* (average theoretical power) can be
read either way. renewables does not pick one: `interval_mean` takes the `Averaging` as a
required argument, so the choice is visible in the code that settles the claim.

```rust,hide_lines=1 2 7
# use renewables::wind::{Averaging, PowerCurve};
# let curve = PowerCurve::new([(3.0, 0.0), (12.0, 2e6), (25.0, 2e6)], 3.0, 25.0)?;
let minutes = [10.0, 11.0, 12.0, 13.0, 14.0];
let a = curve.interval_mean(&minutes, Averaging::CurveAtMeanSpeed); // 2.0 MW
let b = curve.interval_mean(&minutes, Averaging::MeanOfCurve);      // 1.87 MW
assert!(b < a);
# Ok::<(), renewables::Error>(())
```

## Refused curves

`PowerCurve::new` refuses a curve with fewer than two points, a speed that is
negative, non-finite or not above the one before, a negative power, a cut-in outside the
table, or a cut-out not above the cut-in or beyond the last point. The error names the
value: `power curve speed_m_s = 3 must be above the previous value 3`. A table that ends
below the cut-out is refused rather than extended: add the published point.

## Air density and normalised wind speed

For work with measured curves, `atmosphere::air_density` gives the density of humid air in kg/m³ by IEC 61400-12-1, as OpenOA computes it:

```rust
use renewables::{atmosphere::air_density, wind::normalise_wind_speed};

let rho = air_density(-5.0, 101_325.0, 0.75); // °C, Pa, relative humidity 0–1
let v_norm = normalise_wind_speed(9.2, rho, 1.225); // pitch-regulated turbines
assert!(v_norm > 9.2); // cold, dense air: more power per m/s
```

Humidity is a fraction: `80.0` gives NaN, which catches a percentage passed by mistake.
The reference density is yours to choose: 1.225 kg/m³ or the site's mean.

## From a weather forecast to the hub

A weather model gives the wind at 10 m or 100 m, the temperature at 2 m and the pressure
at the surface. The turbine feels the wind at its hub, in air that is colder, thinner, and
often lighter or heavier than the 1.225 kg/m³ its curve was certified in. Four steps:

```rust,hide_lines=1 2 3 18
# use renewables::atmosphere::{air_density, pressure_at_height, temperature_at_height};
# use renewables::wind::{self, PowerCurve, Profile};
# let curve = PowerCurve::new([(3.0, 0.0), (12.0, 3.6e6), (25.0, 3.6e6)], 3.0, 25.0)?;
// One hour from Open-Meteo (wind_speed_unit=ms): wind_speed_100m, temperature_2m,
// surface_pressure (hPa), relative_humidity_2m (%).
let (v100, t2m, p_hpa, rh_pct) = (7.8, 9.5, 978.0, 82.0);
let hub_m = 135.0;

// 1. The wind at the hub: farmland, roughness 0.1 m.
let v = wind::speed_at_height(v100, 100.0, hub_m, Profile::Logarithmic { roughness_m: 0.1, obstacle_height_m: 0.0 });
// 2. The air at the hub: −6.5 K per km, −12.5 Pa per m, humidity as a fraction.
let t = temperature_at_height(t2m, 2.0, hub_m);
let p = pressure_at_height(p_hpa * 100.0, 0.0, hub_m);
let rho = air_density(t, p, rh_pct / 100.0);
// 3. The curve at that density (Svenningsen, as windpowerlib).
let power_w = curve.power_at_density(v, rho);
assert!(v > v100 && rho < 1.225 && power_w < curve.power(v));
# Ok::<(), renewables::Error>(())
```

| `Profile` | Formula | Use it |
|---|---|---|
| `Logarithmic { roughness_m, obstacle_height_m }` | `v · ln((h − d)/z₀) / ln((h_data − d)/z₀)`, `d = 0.7 · obstacle` | from a model's 10 m wind; the roughness from the land cover |
| `PowerLaw { exponent }` | `v · (h / h_data)^α` | with a shear exponent you know (from two measured heights); `Profile::ONE_SEVENTH` for open land |

Roughness lengths: open sea 0.0002 m, grassland 0.03 m, farmland 0.1 m, villages and
scattered woods 0.4 m, forest and towns 1 m (with the trees' height as `obstacle_height_m`).
Both profiles describe a well-mixed atmosphere. At night the air near the ground is often
stable and the wind at the hub much stronger than either predicts: prefer the model's
100 m (or higher) wind to its 10 m wind whenever it has one.

**The density-corrected curve** (`power_at_density`) scales each point's speed by
`(1.225 / ρ)^e`, with `e` rising from 1/3 below 7.5 m/s to 2/3 above 12.5 m/s
(Svenningsen 2010), as windpowerlib does. The cut-in and cut-out stay where you put them;
above the last scaled point the turbine stays at the last point's power. It is for
forecasts and plausibility only: a lost-energy claim reads the certified curve as
published.

## Compared with windpowerlib and OpenOA

| Reference | renewables | Why |
|---|---|---|
| windpowerlib `power_curve`: 0 outside the table | 0 below the cut-in and above the cut-out, which you state | the datasheet's cut-in and cut-out, not the table's ends |
| OpenOA `compute_air_density`: temperature in K, humidity defaults to 0.5 | temperature in °C, humidity required | the crate's units; no hidden default |
| OpenOA raises for negative inputs; a vapour pressure above the air pressure gives a negative density | NaN | physics functions never raise; an impossible state never gives a number |
| OpenOA normalises to the series mean | the reference is an argument | the reference density is a choice the standard leaves open |
| windpowerlib `power_curve_density_correction`: 0 outside the scaled table | 0 outside your cut-in and cut-out, the last power above the last scaled point | a dense-air curve ends early; the turbine does not stop there |
| windpowerlib `logarithmic_profile` raises when the obstacle is too high, and turns negative below the roughness length | NaN, and 0 | physics never raises; calm is 0 m/s |
| windpowerlib `density.ideal_gas(pressure, …, temperature in K)` | `pressure_at_height`, then `air_density` with humidity | one density function, humid air included |

Every row of the windpowerlib 0.2.2 and OpenOA 3.2 fixtures matches to 1e-12 relative.
