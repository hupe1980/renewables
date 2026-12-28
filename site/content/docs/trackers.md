+++
title = "Trackers and bifacial modules"
description = "Single-axis trackers with backtracking and the back side of bifacial modules, in Rust and Python, equal to pvlib's singleaxis and infinite_sheds."
weight = 34
+++

An array stands on a fixed `Surface` or on a `Tracker`. Everything else about the plant stays
the same: one call for the AC power, one for the breakdown.

## A single-axis tracker

```rust,hide_lines=16
use renewables::{Site, UtcTime, pv, sun};

let site = Site::new(37.4, -6.0, 10.0)?;
// A horizontal north–south axis, ±60°. The modules cover 40 % of the ground: turn back at low sun.
let tracker = pv::Tracker::new(0.0, 180.0, 60.0)?.with_backtracking(0.4, 0.0)?;
let plant = pv::System::new(
    [pv::Array::new(tracker, 100_000.0)?],
    pv::Inverter::pvwatts(80_000.0, 0.98)?,
);

let morning = sun::position(site, UtcTime::from_ymd_hms(2026, 6, 21, 8, 0, 0)?);
let b = plant.breakdown(morning, pv::Weather::from_ghi(420.0, 22.0, 2.0), pv::Grade::Forecast);
let [rows] = b.arrays;
assert!((rows.surface.azimuth_deg() - 90.0).abs() < 1e-9); // the plane it had: facing east
assert!(rows.surface.tilt_deg() > 40.0);
# Ok::<(), renewables::Error>(())
```

| Value | Meaning |
|---|---|
| `axis_tilt_deg` | slope of the axis, 0 for level rows |
| `axis_azimuth_deg` | where the axis points, seen towards its lower end; 180° for a north–south axis |
| `max_angle_deg` | largest rotation to either side, usually 45 to 60° |
| `gcr` | module length across the row divided by the spacing of the rows |
| `cross_axis_tilt_deg` | slope of the ground from row to row, 0 on level ground |

At night the rows lie flat. A plant can mix trackers and fixed arrays.

**Give the backtracking when the plant has it.** The plant's chain does not shade one row's
front by the next. Without `with_backtracking` the rows follow a low sun as if they stood
alone, and the energy comes out too high: with the hourly irradiance measured in Potsdam in
2024, 17 % above a fixed south rack at 30° instead of 10 %.

## The back of the modules

```rust,hide_lines=17
use renewables::{Site, Surface, UtcTime, pv, sun};

let site = Site::new(52.52, 13.40, 34.0)?;
// Rows 2 m long, 5 m apart, centre 1.5 m above the ground; the back is worth 70 % of the front.
let rows = pv::Rows::new(2.0, 5.0, 1.5)?;
let rack = pv::Array::new(Surface::new(30.0, 180.0)?, 100_000.0)?.with_albedo(0.25)?;
let inverter = pv::Inverter::pvwatts(80_000.0, 0.98)?;

let sun = sun::position(site, UtcTime::from_ymd_hms(2026, 6, 21, 11, 0, 0)?);
let weather = pv::Weather::from_ghi(700.0, 22.0, 2.0);
let one = pv::System::new([rack], inverter).breakdown(sun, weather, pv::Grade::Forecast);
let two = pv::System::new([rack.with_bifacial(rows, 0.7)?], inverter)
    .breakdown(sun, weather, pv::Grade::Forecast);
let [array] = two.arrays;
assert!(array.back_w_m2 > 40.0); // what the back adds, in W/m² on the front
assert!(two.dc_w > 1.05 * one.dc_w);
# Ok::<(), renewables::Error>(())
```

The back's light comes from `pv::infinite_sheds`: long rows on level ground, which shade the
ground and each other. The plant takes it through the glass, multiplies it by the bifaciality,
and adds it to what the cells convert and to what heats them. `Tracker` and `with_bifacial`
combine: the rows are then lit as they stand at that moment.

What decides the gain: the **albedo** (pvlib lists 0.20 for grass, 0.30 for concrete, 0.65 for
snow, 0.75 when it is fresh), the **height** and **spacing** of the rows, and the
**bifaciality** on the datasheet. The measured year in Potsdam gives:

| 10 kWp, against the same rack without a back side | Yearly energy |
|---|---|
| rack at 30°, bifacial, albedo 0.25 | +8 % |
| rack at 30°, bifacial, albedo 0.5 | +15 % |

These are results of the model, not of a measured plant. Posts, frames and cables shade the
back and are not modelled: lower the bifaciality for them.

`infinite_sheds` also returns the front, with the share of it in the shade of the next row, for
layouts where that matters. It takes the sky as Hay and Davies do, the plant's front as Perez.

## From Python

```python
import pandas as pd
import renewables as rn
from renewables import irradiance, pv

seville = rn.Site(37.4, -6.0, altitude_m=10)
times = pd.date_range("2026-06-21", periods=24, freq="1h", tz="UTC")
sun = rn.sun.position(seville, times, interval="1h")
clear = irradiance.clear_sky_ineichen(sun, linke_turbidity=3.0)

rows = pv.Rows(width_m=2.0, pitch_m=5.0, height_m=1.5)
tracker = pv.Tracker(backtracking=(rows.gcr, 0.0))            # north–south, ±60°
plant = pv.System(pv.Array(tracker, 100_000, albedo=0.25, bifacial=(rows, 0.7)),
                  pv.Inverter(80_000, eta_nom=0.98))
b = plant.breakdown(sun, ghi=clear.ghi, t_air_c=28.0, wind_m_s=2.0)
print(b.to_pandas()[["surface_tilt_0", "surface_azimuth_0", "poa_total_0", "back_w_m2_0", "ac_w"]])

angles = pv.track(tracker, sun)                               # rotation, tilt, azimuth
on_rows = irradiance.transpose(clear, sun, tracker)           # a tracker works like a surface
both = pv.infinite_sheds(clear, sun, tracker, rows, albedo=0.25)
assert (both.back.total[sun.is_up] > 0).all()
```

## Limits

- Long rows on level ground, away from the edges of the field.
- `System::fit` finds a fixed plane, so it refuses a tracker and bifacial modules.
- For an hourly mean the tracker stands where the interval's sun puts it, not where each
  minute would.
- Diffuse stow, wind stow and curtailment by the tracker's controller are not modelled.

## Sources

- K. Anderson, M. Mikofski (2020), *Slope-aware backtracking for single-axis trackers*, NREL/TP-5K00-76626.
- M. Mikofski, R. Darawali, M. Hamer, A. Neubert, J. Newmiller (2019), *Bifacial performance modeling in large arrays*, 46th IEEE PVSC.
