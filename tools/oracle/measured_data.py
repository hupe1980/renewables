# /// script
# requires-python = ">=3.11"
# dependencies = ["pvlib==0.16.1", "pvanalytics==0.2.2"]
# [tool.uv]
# exclude-newer = "2026-12-01T00:00:00Z"
# ///
"""References for measured data: clear-sky detection, SAPM cell temperature, performance
ratio and variability index.

clear_sky_detection: pvlib.clearsky.detect_clearsky (Reno and Hansen 2016) with its
defaults on one-minute data and with infer_limits (Jordan and Hansen 2023) at 1, 5, 10, 15
and 30 minutes. The measured GHI is Ineichen's clear sky at Berlin scaled by 0.96, with a
deterministic ripple, cloud passages, an overcast afternoon, a short gap of NaN and the
night; coarser series are block means of the one-minute series. Each row holds one sample,
the reference's flag and its fitted clear-sky scale alpha.

sapm_cell: pvlib.temperature.sapm_cell on a grid with the four SAPM mounting sets.

performance_ratio: pvanalytics.metrics.performance_ratio_nrel on five synthetic series:
with gamma_pdc = 0 it is the IEC 61724-1 performance ratio, with the default gamma_pdc it
is NREL's weather-corrected ratio with the reference temperature taken from the same data.
The ratio at an explicit reference temperature is pvlib's pvwatts_dc(temp_ref=...) summed
the same way. variability_index: pvanalytics.metrics.variability_index on the same series.
"""

import numpy as np
import pandas as pd
import pvlib
from pvanalytics import metrics

import _common

BERLIN = pvlib.location.Location(52.52, 13.40, altitude=34.0)


def ripple(n, seed):
    """Deterministic noise in [-1, 1]: no random generator, the same on every machine."""
    i = np.arange(n, dtype=float)
    return np.sin(i * 12.9898 + seed) * np.cos(i * 4.1414 + 2 * seed)


def one_minute_day(day, seed):
    times = pd.date_range(f"{day} 00:00", periods=1440, freq="1min", tz="UTC")
    clear = BERLIN.get_clearsky(times, model="ineichen", linke_turbidity=3.0)["ghi"].to_numpy()
    n = len(times)
    i = np.arange(n)
    measured = 0.96 * clear * (1.0 + 0.004 * ripple(n, seed))
    for start, length, depth in [(620 + 7 * seed, 6, 0.55), (690, 14, 0.7), (735 + seed, 3, 0.3)]:
        measured[start:start + length] *= 1.0 - depth  # cloud passages
    overcast = i >= 840
    measured[overcast] = clear[overcast] * (0.35 + 0.25 * np.abs(ripple(int(overcast.sum()), seed + 1)))
    measured[700 + seed:704 + seed] = np.nan  # a logger gap
    return times, measured, clear


def block_mean(values, minutes):
    return values.reshape(-1, minutes).mean(axis=1)


def clear_sky_detection():
    rows = []
    cases = []
    for k, day in enumerate(["2026-06-21", "2026-04-02"]):
        times, measured, clear = one_minute_day(day, k)
        cases.append((f"{day} 1min defaults", times, measured, clear, 1, "reno_hansen"))
        for minutes in [1, 5, 10, 15, 30]:
            t = times[::minutes]
            cases.append((f"{day} {minutes}min inferred", t, block_mean(measured, minutes),
                          block_mean(clear, minutes), minutes, "jordan_hansen"))
    for case, (_, times, measured, clear, minutes, limits) in enumerate(cases):
        if limits == "reno_hansen":
            flags, _, alpha = pvlib.clearsky.detect_clearsky(measured, clear, times,
                                                             return_components=True)
        else:
            flags, _, alpha = pvlib.clearsky.detect_clearsky(measured, clear, times, infer_limits=True,
                                                             return_components=True)
        for m, c, f in zip(measured, clear, flags):
            rows.append([case, minutes, limits == "jordan_hansen", m, c, bool(f), alpha])
    _common.write("clear_sky_detection", "measured_data.py",
                  ["case", "minutes", "jordan_hansen", "measured", "clear", "flag", "alpha"],
                  rows, 1e-12, 1e-12)


SAPM = [
    ("open_rack_glass_glass", -3.47, -0.0594, 3.0),
    ("close_mount_glass_glass", -2.98, -0.0471, 1.0),
    ("open_rack_glass_polymer", -3.56, -0.075, 3.0),
    ("insulated_back_glass_polymer", -2.81, -0.0455, 0.0),
]


def sapm_cell():
    rows = []
    for m, (_, a, b, dt) in enumerate(SAPM):
        for poa in [0.0, 50.0, 200.0, 600.0, 1000.0, 1250.0]:
            for t_air in [-20.0, 0.0, 25.0, 40.0]:
                for ws in [0.0, 1.0, 4.5, 12.0]:
                    t = pvlib.temperature.sapm_cell(poa, t_air, ws, a, b, dt)
                    rows.append([m, poa, t_air, ws, float(t)])
    _common.write("sapm_cell", "measured_data.py", ["mount", "poa", "t_air", "wind", "t_cell"],
                  rows, 1e-12, 1e-12)


def series(seed, n):
    """A synthetic hour-resolved record: plane-of-array irradiance, air, wind, AC power."""
    i = np.arange(n, dtype=float)
    poa = np.clip(1000.0 * np.sin(np.pi * (i % 14) / 14.0) * (0.75 + 0.25 * ripple(n, seed)), 0.0, None)
    t_air = 12.0 + 10.0 * np.sin(i / 30.0 + seed) + 2.0 * ripple(n, seed + 3)
    wind = 3.0 + 2.5 * ripple(n, seed + 5)
    t_cell = pvlib.temperature.sapm_cell(poa, t_air, wind, -3.56, -0.075, 3.0)
    ac = 0.97 * 0.86 * poa / 1000.0 * 8000.0 * (1.0 - 0.0037 * (t_cell - 25.0))
    return poa, t_air, wind, t_cell, np.clip(ac, 0.0, 6000.0)


def performance():
    rows = []
    for s, n in enumerate([14, 100, 365, 1000, 2000]):
        poa, t_air, wind, t_cell, ac = series(s, n)
        P = pd.Series
        pr = metrics.performance_ratio_nrel(P(poa), P(t_air), P(wind), P(ac), 8000.0, gamma_pdc=0.0)
        pr_nrel = metrics.performance_ratio_nrel(P(poa), P(t_air), P(wind), P(ac), 8000.0)
        t_ref = 31.5  # a typical year's irradiance-weighted cell temperature, as NREL prescribes
        modeled = pvlib.pvsystem.pvwatts_dc(poa, t_cell, 8000.0, -0.00433, temp_ref=t_ref)
        pr_typical = ac.sum() / modeled.sum()
        clear = 1000.0 * np.sin(np.pi * (np.arange(n) % 14) / 14.0)
        vi = metrics.variability_index(P(poa, index=pd.date_range("2026-06-01", periods=n, freq="1min")),
                                       P(clear, index=pd.date_range("2026-06-01", periods=n, freq="1min")))
        for k in range(n):
            rows.append([s, poa[k], t_air[k], wind[k], t_cell[k], ac[k], clear[k], pr, pr_nrel, pr_typical, vi])
    _common.write("performance", "measured_data.py",
                  ["set", "poa", "t_air", "wind", "t_cell", "ac", "clear", "pr", "pr_nrel", "pr_typical", "vi"],
                  rows, 1e-12, 1e-12, library="pvanalytics")


if __name__ == "__main__":
    clear_sky_detection()
    sapm_cell()
    performance()
