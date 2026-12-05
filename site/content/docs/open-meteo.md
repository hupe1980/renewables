+++
title = "From Open-Meteo"
description = "Turn an Open-Meteo forecast into PV power: which fields to request, their units and intervals, and a worked hour with renewables."
weight = 35
+++

[Open-Meteo](https://open-meteo.com/en/docs) is the forecast service most Rust energy
managers start with: free for non-commercial use, no key, global. Its radiation values
are **means over the preceding interval**, which is the detail most hand-rolled PV
forecasts get wrong.

## What to request

```text
https://api.open-meteo.com/v1/forecast?latitude=52.52&longitude=13.40
  &minutely_15=shortwave_radiation,direct_normal_irradiance,diffuse_radiation,temperature_2m,wind_speed_10m
  &wind_speed_unit=ms&timeformat=unixtime&forecast_days=2
```

| Field | Meaning | renewables input |
|---|---|---|
| `shortwave_radiation` | GHI, W/m², **mean over the preceding hour** (or 15 minutes with `minutely_15`) | `pv::Weather::from_ghi` |
| `direct_normal_irradiance`, `diffuse_radiation` | DNI and DHI, W/m², same interval | `pv::Weather::from_components` (skips Erbs) |
| `temperature_2m` | air temperature at 2 m, °C, instant | `t_air_c` |
| `wind_speed_10m` | wind at 10 m, **km/h unless `wind_speed_unit=ms`** | `wind_m_s` |
| `time` | the **end** of the interval; with `timeformat=unixtime` seconds since 1970 in UTC | `UtcTime::from_unix` |

Use `timeformat=unixtime`: the default ISO strings are in the requested `timezone` (GMT
unless you set one) without an offset, which invites a daylight-saving bug.

Leave `global_tilted_irradiance` alone. It is Open-Meteo's own transposition (isotropic sky,
20 % albedo, azimuth **0° = south**, −90° east) onto one plane; renewables transposes
each of your arrays with Perez or Hay–Davies and needs the horizontal components.

## A worked quarter hour

The value stamped `t` describes `[t − 15 min, t]`. Ask for the sun **during** that
interval, not at `t`:

```rust,hide_lines=21 22
use renewables::{Site, Surface, UtcTime, irradiance::Components, pv, sun};

let site = Site::new(52.52, 13.40, 34.0)?;
let plant = pv::System::new(
    [
        pv::Array::new(Surface::new(30.0, 90.0)?, 5_000.0)?,
        pv::Array::new(Surface::new(30.0, 270.0)?, 5_000.0)?,
    ],
    pv::Inverter::pvwatts(8_000.0, 0.96)?,
);

// One row of the response (minutely_15, unixtime, wind in m/s).
let (time, ghi, dni, dhi, t2m, wind10) = (1_782_018_000_i64, 212.0, 410.0, 96.0, 13.5, 2.4);

let end = UtcTime::from_unix(time);
let start = UtcTime::from_unix(time - 15 * 60);
let sun = sun::position_during(site, start, end);
let weather = pv::Weather::from_components(Components { ghi, dni, dhi }, t2m, wind10);
let mean_w = plant.ac_power(sun, weather, pv::Grade::Forecast); // mean AC power over the 15 minutes
let energy_wh = mean_w * 0.25;
# assert!(mean_w >= 0.0 && energy_wh <= 2_000.0);
# Ok::<(), renewables::Error>(())
```

`position_during` matters at sunrise and sunset. A quarter hour that ends five minutes
after sunrise has its midpoint below the horizon: with the midpoint the light Open-Meteo
reports is lost; with `position_during` the sun is placed in the five sunlit minutes and the
power is scaled by their share. Over a clear day this keeps the energy within 1 % of a
one-minute simulation.

## Units and pitfalls

- **Wind** at 10 m is faster than at the modules; Faiman's coefficients were fitted near the
  module. The error is small next to the irradiance's; do not reduce the wind unless you
  have measurements.
- **GHI only?** Then `Weather::from_ghi` and the grade's decomposition (Erbs) split it. Add
  a clear-sky GHI with `.with_clear_sky(clear, Resolution::FifteenMinutes)` and the forecast
  grade uses Engerer2 ([Engerer2 and quality control](@/docs/irradiance-quality.md)). When
  DNI and DHI are available from the same model run, they are better than any
  decomposition.
- **Wind turbines** need `wind_speed_100m` (or 80 m, 120 m), `temperature_2m`,
  `surface_pressure` and `relative_humidity_2m`; the [wind guide](@/docs/wind.md) takes them
  to the hub.
- **Models.** Open-Meteo's `best_match` blends weather models; DWD ICON-D2 has its own
  direct and diffuse radiation, others separate them with a decomposition model. For a
  single model, add `&models=icon_d2` (Germany) or another from its documentation.
- **Licence.** Open-Meteo's free API is for non-commercial use; a commercial product needs
  its paid plan. renewables does no downloading: the request is yours.
