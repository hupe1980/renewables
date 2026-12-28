+++
title = "Python"
description = "renewables from Python: the same models over numpy arrays and pandas time indexes, typed, with results that become data frames."
weight = 12
+++

```sh
pip install renewables            # numpy only
pip install "renewables[pandas]"  # for .to_pandas()
```

The Python package is the crate behind a typed module: the same models and the same
numbers, one wheel per platform for CPython 3.11 and later, and for free-threaded 3.14t and
3.15t. Inputs are numpy arrays, pandas Series or plain lists, and scalars broadcast.
Outputs are numpy arrays, or small typed results with `.to_pandas()`.

## The sun

Everything that needs the sun takes a `SolarPosition`. Times can be a pandas
`DatetimeIndex`, a datetime `Series`, a `datetime64` array or a list of `datetime`.
Times with a time zone are converted to UTC; naive times are UTC. NaT gives NaN.

```python
import pandas as pd
import renewables as rn

berlin = rn.Site(52.52, 13.40, altitude_m=34)
times = pd.date_range("2026-06-21", periods=24, freq="1h", tz="Europe/Berlin")

at = rn.sun.position(berlin, times)                          # instants
hourly = rn.sun.position(berlin, times, interval="1h")       # means of the hour ending at each label
frame = hourly.to_pandas()                                   # indexed by UTC time
assert frame["sunlit_fraction"].between(0, 1).all()
```

For hourly forecast means (Open-Meteo, ERA5), pass `interval`. `label="end"` (the
default) reads each time as the end of its interval; `label="start"` as the start. See
[Weather data](@/docs/weather.md).

Solar positions from elsewhere, pvlib's for instance, go in through `sun.from_angles`:

```python
import pandas as pd
import renewables as rn
from renewables import irradiance

site = rn.Site(52.52, 13.40)
times = pd.date_range("2026-06-21 04:00", periods=4, freq="1h", tz="UTC")
spa = rn.sun.position(site, times)         # or pvlib's get_solarposition(times).apparent_zenith …
sun = rn.sun.from_angles(site, times, apparent_zenith_deg=spa.apparent_zenith_deg,
                         azimuth_deg=spa.azimuth_deg)
assert (irradiance.clear_sky_ineichen(sun, 3.0).ghi > 0).all()
```

[Coming from pvlib](@/docs/pvlib.md) lists the Python function for each pvlib one.

## A plant

```python
import numpy as np
import pandas as pd
import renewables as rn
from renewables import irradiance, pv

berlin = rn.Site(52.52, 13.40, altitude_m=34)
times = pd.date_range("2026-06-21", periods=24, freq="1h", tz="UTC")
sun = rn.sun.position(berlin, times, interval="1h")
ghi = irradiance.clear_sky_ineichen(sun, linke_turbidity=3.0).ghi   # or a forecast's GHI

plant = pv.System(
    [pv.Array(rn.Surface(30, 90), 4_200, gamma_pdc=-0.0035),
     pv.Array(rn.Surface(30, 270), 4_200)],
    pv.Inverter(8_000, eta_nom=0.96),
    export_limit_w=6_000,
)
ac_w = plant.ac_power(sun, ghi=ghi, t_air_c=20.0, wind_m_s=2.0)
assert ac_w[0] == 0.0 and np.nanmax(ac_w) <= 6_000      # night is 0, the limit holds

why = plant.breakdown(sun, ghi=ghi, t_air_c=20.0, wind_m_s=2.0)
print(why.decomposition)                                  # "dirint"
print(why.to_pandas()[["poa_total_0", "poa_total_1", "clipped_w", "curtailed_w", "ac_w"]])
```

The weather decides the decomposition, as in Rust:

| Given | Forecast grade | Settlement grade |
|---|---|---|
| `ghi` | DIRINT | Erbs |
| `ghi`, `dni`, `dhi` | as given | as given |

DIRINT reads the samples before and after each one, up to 1.5 hours away, so pass a series
in time order. A single value works too, a little less well ([Accuracy](@/docs/accuracy.md)).

`grade="settlement"` is reproducible with pvlib and frozen within a major version; see
[How it works](@/docs/how-it-works.md).

[Trackers and bifacial modules](@/docs/trackers.md) has the same for `pv.Tracker` and
`bifacial=(rows, 0.7)`.

## Measured data

```python
import numpy as np
import pandas as pd
import renewables as rn
from renewables import irradiance, pv, quality

site = rn.Site(48.14, 11.58, altitude_m=520)
times = pd.date_range("2026-05-01 04:00", "2026-05-01 18:00", freq="1min", tz="UTC")
sun = rn.sun.position(site, times)
clear = irradiance.clear_sky_ineichen(sun, 3.0)

# A synthetic meter: a 9 kWp roof at 32° facing 205°.
truth = pv.System(pv.Array(rn.Surface(32, 205), 9_000), pv.Inverter(10_000))
ac_w = truth.ac_power(sun, ghi=clear.ghi, dni=clear.dni, dhi=clear.dhi, t_air_c=18.0, wind_m_s=2.0)

checked = quality.check(clear.ghi, clear.dni, clear.dhi, sun)      # BSRN limits per sample
found = quality.detect_clear_sky(clear.ghi, clear.ghi)             # pvlib's detect_clearsky
guess = pv.System(pv.Array(rn.Surface(30, 180), 1_000), pv.Inverter(10_000))
fit = guess.fit(sun, ac_w=ac_w, ghi=clear.ghi, dni=clear.dni, dhi=clear.dhi,
                t_air_c=18.0, wind_m_s=2.0)
assert abs(fit.surface.tilt_deg - 32) < 0.2 and abs(fit.surface.azimuth_deg - 205) < 0.2
```

`quality.check` returns a `Level` per component (`PLAUSIBLE` to `MISSING`), the closure
and diffuse-ratio tests, and `passes`. `irradiance.yang4(ghi, ghi_clear, sun)` splits
one-minute GHI and computes the hourly input itself. See
[Measured data](@/docs/measured-data.md) and
[Decomposition, REST2 and quality control](@/docs/irradiance-quality.md).

## Wind

```python
import renewables as rn
from renewables import atmosphere, wind

v100 = [6.2, 8.9, 11.4]                                       # a forecast at 100 m
v_hub = wind.speed_at_height(v100, 100, 135, roughness_m=0.1)
rho = atmosphere.air_density(atmosphere.temperature_at_height(12.0, 2, 135),
                             atmosphere.pressure_at_height(100_800, 0, 135))
curve = wind.PowerCurve([3, 5, 8, 11, 13, 25], [0, 0.3e6, 1.6e6, 3.4e6, 4.2e6, 4.2e6],
                        cut_in_m_s=3, cut_out_m_s=25)
p_w = curve.power(v_hub, density_kg_m3=rho)
mean_w = curve.interval_mean([9.1, 9.8, 10.4, 9.6], averaging="mean_of_curve")
```

`PowerCurve.synthetic(rated_w, rotor_diameter_m)` gives a typical curve when only the nameplate
is known. `PowerCurve` is for forecasts and plausibility. The certified curve of a Redispatch
lost-energy claim is the [bilarem](https://pypi.org/project/bilarem/) package's; see
[Wind power curves](@/docs/wind.md).

## At scale

Every value (`Site`, `System`, `PowerCurve`, `SolarPosition`, …) is immutable and
pickles, so it goes to a process pool, Dask or Ray as it is. Unpickling runs the
constructors, so a tampered pickle is refused like any bad value. The models run with
the GIL released and the module runs without one on free-threaded CPython, so threads
compute in parallel. A year of quarter-hour means for a two-array plant, SPA included,
takes 0.12 s on one core (Apple M4 Pro).

## Errors

A value outside its range raises `renewables.Error`, a `ValueError` that names the value
and the range: `latitude_deg = 95 is outside [-90, 90]`. Series of different lengths are
refused the same way. The physics never raises: night is exactly 0, and NaN in gives NaN
out.

## What is where

| Module | Contents |
|---|---|
| `renewables` | `Site`, `Surface`, `Error` |
| `renewables.sun` | `position`, `from_angles`, `SolarPosition`, `incidence_deg`, `delta_t`, `extraterrestrial`, `solar_time_h` |
| `renewables.irradiance` | `clear_sky_ineichen`, `clear_sky_rest2`, `clear_sky_haurwitz`, `erbs`, `dirint`, `engerer2`, `yang4`, `transpose` |
| `renewables.pv` | `System`, `Array`, `Inverter`, `Losses`, `Horizon`, `Tracker`, `Rows`, `Fit`; `track`, `infinite_sheds`; `faiman`, `ross`, `sapm`, `iam_physical`, `iam_martin_ruiz`, `pvwatts_dc`, `pvwatts_dc_marion`, `pvwatts_inverter`, `performance_ratio`, `performance_ratio_corrected`, `weighted_cell_temperature` |
| `renewables.quality` | `check`, `Level`, `detect_clear_sky`, `variability_index` |
| `renewables.wind` | `PowerCurve`, `speed_at_height`, `normalise_wind_speed` |
| `renewables.atmosphere` | `air_density`, `pressure_at_altitude`, `temperature_at_height`, `pressure_at_height`, `airmass_relative`, `airmass_absolute` |

Every function carries a docstring and type hints; the package is checked with
`mypy --strict`, and its tests run against the same reference fixtures as the crate.
