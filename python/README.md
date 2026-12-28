# renewables

What a PV plant or a wind turbine produces from the weather, in Python, backed by a Rust
core. Every model equals its reference implementation (pvlib-python, bsrn, pvanalytics,
windpowerlib, OpenOA, RESKit), checked against committed fixtures on every build.

- **PV:** NREL SPA sun position, also as interval means; Ineichen and REST2 clear sky;
  Erbs, DIRINT, Engerer2 and YANG4 decomposition; Perez transposition; cell temperature; PVWatts
  with up to eight arrays on one inverter, single-axis trackers, bifacial modules, a horizon and
  an export limit.
- **Measured data:** BSRN quality control, clear-sky detection, the plant's orientation
  and kWp fitted to its meter, the performance ratio, the variability index.
- **Wind:** power curves with cut-in and cut-out, synthetic curves from the nameplate, density correction, the wind at hub
  height, IEC air density.

numpy in, numpy out; every result has `.to_pandas()`. Typed, picklable, with the GIL
released; one wheel per platform for CPython 3.11 and later, and for free-threaded 3.14t
and 3.15t.

```sh
pip install renewables            # numpy only
pip install "renewables[pandas]"  # for .to_pandas()
```

## An east–west roof from an hourly forecast

```python
import pandas as pd
import renewables as rn
from renewables import pv

site = rn.Site(52.52, 13.40, altitude_m=34)
plant = pv.System(
    [pv.Array(rn.Surface(30, 90), 4_200), pv.Array(rn.Surface(30, 270), 4_200)],
    pv.Inverter(8_000),
    export_limit_w=6_000,
)

# Open-Meteo's hourly values are means of the hour that ends at the label.
times = pd.date_range("2026-06-21", periods=24, freq="1h", tz="Europe/Berlin")
sun = rn.sun.position(site, times, interval="1h", label="end")
ghi = rn.irradiance.clear_sky_ineichen(sun, linke_turbidity=3.0).ghi  # or the forecast's GHI

ac_w = plant.ac_power(sun, ghi=ghi, t_air_c=20.0, wind_m_s=2.0)
why = plant.breakdown(sun, ghi=ghi, t_air_c=20.0, wind_m_s=2.0).to_pandas()
```

Night is exactly 0 W; NaN in gives NaN out. A value outside its range raises
`renewables.Error` (a `ValueError`) that names the value and the range.

## Documentation

<https://hupe1980.github.io/renewables/docs/python/>. The Rust crate is
[`renewables`](https://crates.io/crates/renewables) on crates.io.

Licensed under MIT or Apache-2.0.
