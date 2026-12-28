"""mypy --strict on the public API as a user writes it, with negative controls: each
`type: ignore` must stay needed (strict fails on an unused one), so a signature that
degenerates to Any is caught."""

from __future__ import annotations

import numpy as np
import numpy.typing as npt
import pandas as pd

import renewables as rn
from renewables import irradiance, pv, quality, wind


def forecast(times: pd.DatetimeIndex, ghi: npt.NDArray[np.float64]) -> pd.DataFrame:
    site: rn.Site = rn.Site(52.52, 13.40, 34.0)
    sun: rn.sun.SolarPosition = rn.sun.position(site, times, interval="1h")
    plant = pv.System(pv.Array(rn.Surface(35.0, 180.0), 9_000.0), pv.Inverter(8_000.0))
    ac: npt.NDArray[np.float64] = plant.ac_power(sun, ghi=ghi, t_air_c=20.0, wind_m_s=2.0)
    breakdown: pv.Breakdown = plant.breakdown(sun, ghi=ghi, t_air_c=20.0, wind_m_s=2.0)
    clear: irradiance.Components = irradiance.clear_sky_ineichen(sun, 3.0)
    found: quality.ClearSky = quality.detect_clear_sky(ghi, clear.ghi, resolution="1h")
    fit: pv.Fit = plant.fit(sun, ac_w=ac, ghi=ghi, t_air_c=20.0, wind_m_s=2.0)
    tilt: float = fit.surface.tilt_deg
    curve = wind.PowerCurve([3.0, 12.0], [0.0, 2e6], cut_in_m_s=3.0, cut_out_m_s=25.0)
    mean: float = curve.interval_mean([8.0, 9.0], averaging="mean_of_curve")
    rows = pv.Rows(2.0, 5.0, 1.5)
    tracker = pv.Tracker(backtracking=(rows.gcr, 0.0))
    array = pv.Array(tracker, 9_000.0, bifacial=(rows, 0.7))
    mount: rn.Surface | pv.Tracker = array.mount
    back: npt.NDArray[np.float64] = pv.infinite_sheds(clear, sun, mount, rows).back.total
    synthetic: wind.PowerCurve = wind.PowerCurve.synthetic(3.05e6, 101.0)
    _ = (found.alpha, tilt, mean, back, synthetic)

    plant.ac_power(sun, ghi=ghi, t_air_c=20.0, wind_m_s=2.0, grade="best")  # type: ignore[arg-type]
    irradiance.engerer2(ghi, ghi, sun, resolution="2min")  # type: ignore[arg-type]
    curve.interval_mean([8.0], averaging="mean")  # type: ignore[arg-type]
    rn.Site("52.52", 13.40)  # type: ignore[arg-type]
    plant.ac_power(sun, ghi=ghi)  # type: ignore[call-arg]
    pv.Array(35.0, 9_000.0)  # type: ignore[arg-type]
    return breakdown.to_pandas()
