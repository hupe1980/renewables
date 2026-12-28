+++
title = "Weather input"
description = "Map weather forecasts to a PV model: hourly means against instants, and the fields of Open-Meteo and DWD ICON."
weight = 30
+++

## Instants and interval means

A weather value is either an instant (a sensor reading) or a mean over an interval (most
forecasts, satellite products and meter energy). For an instant, use
`sun::position(site, t)`. For a mean, use `sun::position_during(site, start, end)`: in
daylight it is the sun at the interval's middle; in the hour of sunrise or sunset it is
the sun in the middle of the sunlit minutes, with their share as `sunlit_fraction`, and
`pv::System` returns the interval's mean power. Using the start or the end instead shifts
every hour by half an hour of sun; using the midpoint loses the sunrise hour whose middle
is still dark.

## Forecast fields

Check each service's documentation for the interval convention; the ones below are as
documented in December 2026. Open-Meteo has [its own guide](@/docs/open-meteo.md).

| Field | Meaning | Input |
|---|---|---|
| Open-Meteo `shortwave_radiation` | GHI, mean over the **preceding** hour (or 15 min with `minutely_15`) | `Weather::from_ghi`, `sun::position_during(site, t − step, t)` |
| Open-Meteo `direct_normal_irradiance`, `diffuse_radiation` | DNI and DHI, same interval | `Weather::from_components` (skips the decomposition) |
| DWD ICON `ASWDIR_S` + `ASWDIFD_S` | direct and diffuse on the horizontal, **mean since the run start** | the interval mean from steps at `t₁`, `t₂` hours: `(t₂·A₂ − t₁·A₁) / (t₂ − t₁)`; GHI = direct + diffuse, DHI = diffuse; give `Weather::from_ghi` the GHI, or derive DNI = direct / cos z with the interval sun |

Wind at 10 m is faster than at the module; Faiman's coefficients were fitted with wind
near the module. The error is small next to the irradiance's.

## Measured data

Pyranometer GHI with small negative values at night is fine: night is decided by the sun.
Flag your own bad data before the model: a NaN in gives a NaN out, never a plausible
number.
