+++
title = "Conventions"
description = "Units, angles and time in renewables, exact zeros at night, NaN handling, and which inputs are refused."
weight = 20
+++

| Quantity | Unit and frame |
|---|---|
| Time | `UtcTime`, an instant in UTC. `From` jiff (`Timestamp`) and time (`OffsetDateTime`, `UtcDateTime`) behind features; a local time becomes the same instant whatever its offset |
| Angles | degrees; azimuth from north, clockwise (east 90°, south 180°, west 270°); tilt from horizontal, 0 to 180° |
| Irradiance | W/m²; `Components { ghi, dni, dhi }`; `PlaneOfArray { beam, circumsolar, sky_diffuse, ground_diffuse }` |
| Temperature | °C |
| Wind | m/s at module height |
| Power | W, generation positive |
| Temperature coefficient | 1/K: −0.35 %/K is −0.0035 |
| Losses | percent, combined multiplicatively as PVWatts does |
| Sun position | the apparent (refracted) elevation feeds the models, as in pvlib's `ModelChain` |
| Interval means | `sun::position_during`; irradiance and power in the breakdown are interval means |
| Horizon | elevations in degrees, evenly spaced from north, clockwise |

Names carry their unit: `p_dc0_w`, `ghi_w_m2`, `t_air_c`, `tilt_deg`, `wind_m_s`.

## Night

When the sun's apparent elevation is at or below 0°, every irradiance and power output is
exactly 0, whatever the weather input says (a few W/m² of sensor noise at night, or a NaN,
gives 0). Geometry decides night.

## NaN and bad data

NaN in an input the output depends on gives NaN, never a plausible number: the clamps are
NumPy's (`maximum`, `clip`), which keep NaN, not `f64::max`, which hides it. Negative GHI
is treated as pvlib treats it: Erbs sends it all to the diffuse part and the plant's AC
power stays at or above 0.

## What can fail

Physics functions are infallible and never panic, for any `f64` including ±∞ (checked by
property tests and by a Cortex-M release build without panic symbols). Only constructors
return `Error`:

| Constructor | Refuses |
|---|---|
| `Site::new` | latitude outside ±90°, longitude outside ±180°, altitude outside −500 to 9,000 m, non-finite |
| `Surface::new` | tilt outside 0 to 180°, azimuth outside [0, 360) |
| `pv::Array::new`, `with_*` | DC rating ≤ 0; γ outside −0.02 to 0.01 1/K (a percentage by mistake); albedo outside 0 to 1; a loss outside 0 to 100 %; Faiman coefficients out of range |
| `pv::Tracker::new`, `with_backtracking` | axis tilt outside 0 to 90°, axis azimuth outside [0, 360), largest angle outside (0, 90°], `gcr` outside (0, 1] |
| `pv::Rows::new`, `with_bifacial` | rows longer than their spacing, a height above ten spacings, a bifaciality outside 0 to 1 |
| `pv::Inverter::pvwatts` | AC rating ≤ 0, efficiency outside (0, 1] |
| `System::with_export_limit` | negative or non-finite |
| `pv::Horizon::new` | no points or more than 360; an elevation that is not finite, negative or 90° and above |
| `wind::PowerCurve::new`, `synthetic` | speeds that do not rise, a negative power, a cut-out past the table; a rated power outside 100 to 1,000 W per m² of rotor |
| `UtcTime::from_ymd_hms` | a date or time that does not exist; years outside −9999 to 9999 |

The error's `Display` names the value and the range, for example
`latitude_deg = 91 is outside [-90, 90]`.
