# /// script
# requires-python = ">=3.11"
# dependencies = ["bsrn==0.2.1"]
# [tool.uv]
# exclude-newer = "2026-12-01T00:00:00Z"
# ///
"""bsrn references: Engerer2 separation, apparent solar time, BSRN quality-control flags.

engerer2: bsrn.modeling.separation.engerer2_separation at each sub-daily coefficient set
(1, 5, 10, 15, 30, 60 minutes). bsrn computes the geometric zenith (SPA, elevation 0,
ΔT 69.1 s) and its own Spencer E0n; both are written out and renewables reads them back
through a SunPosition, so the comparison is the separation's arithmetic alone. The
apparent solar time is not written: renewables computes it from the time and longitude.
Rows with the sun at or below the horizon are left out (bsrn returns DHI = GHI there,
renewables 0 by its night policy). Clear-sky GHI is Haurwitz on the same zenith.

apparent_solar_time: bsrn's Ridley et al. (2010) equation of time, on a year of instants
and longitudes from −180° to 180°.

quality: the Long and Shi (2008) physically possible and extremely rare limits, the
closure and diffuse-ratio comparisons (low and high zenith together), on a grid around
every limit. Values sit 0.01 W/m² from a limit, never on it.
"""

import numpy as np
import pandas as pd
from bsrn.modeling import separation
from bsrn.qc import closure, diff_ratio, erl, ppl

import _common

LIB = "bsrn"
SITES = [(52.52, 13.40), (-33.87, 151.21), (47.61, -122.33), (0.0, -0.1)]
DAYS = ["2026-03-20", "2026-06-21", "2026-09-23", "2026-12-21"]
MINUTES = [1, 5, 10, 15, 30, 60]
# Measured over clear-sky GHI: overcast to cloud enhancement; one value is a negative offset.
RATIOS = [0.03, 0.2, 0.45, 0.7, 0.9, 1.0, 1.12, 1.3]


def unix(times):
    return (times.as_unit("ns").asi8 // 1_000_000_000).tolist()


def engerer2():
    rows = []
    for lat, lon in SITES:
        times = pd.DatetimeIndex(np.concatenate([
            pd.date_range(f"{d} 00:00", periods=72, freq="20min", tz="UTC").values for d in DAYS
        ]), tz="UTC")
        sol = separation.geometry.get_solar_position(times, lat, lon, 0)
        zen = sol["zenith"].to_numpy()
        e0n = np.asarray(separation.geometry.get_bni_extra(times), dtype=float)
        mu0 = np.cos(np.radians(zen))
        clear = np.where(mu0 > 0, 1098.0 * mu0 * np.exp(-0.057 / np.where(mu0 > 0, mu0, 1.0)), 0.0)
        for j, minutes in enumerate(MINUTES):
            ratio = np.array([RATIOS[(i + j) % len(RATIOS)] for i in range(len(times))])
            ghi = ratio * clear
            ghi[(np.arange(len(times)) + j) % 23 == 0] = -2.0  # a pyranometer's night offset
            out = separation.engerer2_separation(times, ghi, lat, lon, ghi_clear=clear,
                                                 averaging_period=minutes)
            for i in np.flatnonzero(zen < 90.0):
                rows.append([unix(times[i:i + 1])[0], lon, zen[i], e0n[i], ghi[i], clear[i], minutes,
                             out["dhi"].iloc[i], out["bni"].iloc[i]])
    rows.sort(key=lambda r: (r[1], r[0], r[6]))
    _common.write("engerer2", "separation_qc.py",
                  ["unix", "lon", "zenith", "bni_extra", "ghi", "ghi_clear", "minutes", "dhi", "bni"],
                  rows, 1e-11, 1e-9, library=LIB)


def apparent_solar_time():
    times = pd.date_range("2026-01-01 00:17:23", periods=180, freq="2D1h7min", tz="UTC")
    rows = []
    for lon in [-180.0, -122.33, -45.0, -0.1, 0.0, 13.4, 90.0, 151.21, 179.9, 180.0]:
        ast = separation._apparent_solar_time(times, lon)
        rows += [[u, lon, a] for u, a in zip(unix(times), ast)]
    _common.write("apparent_solar_time", "separation_qc.py", ["unix", "lon", "ast"], rows, 1e-12, 1e-12,
                  library=LIB)


def quality():
    rows = []
    zeniths = [0.0, 30.0, 60.0, 74.9, 75.0, 75.1, 80.0, 85.0, 89.0, 90.0, 95.0]
    extras = [1321.4, 1412.7]
    g = [-5.0, -4.0, -3.0, -2.0, -1.0, 0.0, 40.0, 50.0, 51.0, 300.0, 800.0, 1200.0, 1500.0, np.nan]
    b = [-5.0, -3.0, 0.0, 200.0, 900.0, 1300.0, 1400.0, np.nan]
    d = [-5.0, -3.0, 0.0, 30.0, 100.0, 400.0, 700.0, np.nan]
    for z in zeniths:
        mu0 = max(np.cos(np.radians(z)), 0.0)
        for e in extras:
            cases = [(g[i % len(g)], b[(i * 3) % len(b)], d[(i * 5) % len(d)]) for i in range(56)]
            for eps in (-0.01, 0.01):  # just inside and just outside each limit
                cases += [
                    (1.5 * e * mu0 ** 1.2 + 100 + eps, 100.0, 100.0),
                    (1.2 * e * mu0 ** 1.2 + 50 + eps, 100.0, 100.0),
                    (300.0, e + eps, 100.0),
                    (300.0, 0.95 * e * mu0 ** 0.2 + 10 + eps, 100.0),
                    (300.0, 100.0, 0.95 * e * mu0 ** 1.2 + 50 + eps),
                    (300.0, 100.0, 0.75 * e * mu0 ** 1.2 + 30 + eps),
                ]
            if mu0 > 0:  # closure ratios either side of 8 % and 15 %, diffuse ratios of 1.05 and 1.1
                for r in (0.079, 0.081, 0.149, 0.151):
                    for s in (1.0, -1.0):
                        cases.append((400.0, 0.0, 400.0 / (1.0 + s * r)))
                for k in (1.049, 1.051, 1.099, 1.101):
                    cases.append((400.0, 0.0, 400.0 * k))
            for gh, bn, dh in cases:
                rows.append([z, e, gh, bn, dh,
                             bool(ppl.ghi_ppl_test(gh, z, e)), bool(ppl.bni_ppl_test(bn, e)),
                             bool(ppl.dhi_ppl_test(dh, z, e)),
                             bool(erl.ghi_erl_test(gh, z, e)), bool(erl.bni_erl_test(bn, z, e)),
                             bool(erl.dhi_erl_test(dh, z, e)),
                             bool(closure.closure_low_sza_test(gh, bn, dh, z))
                             and bool(closure.closure_high_sza_test(gh, bn, dh, z)),
                             bool(diff_ratio.k_low_sza_test(gh, dh, z))
                             and bool(diff_ratio.k_high_sza_test(gh, dh, z))])
    _common.write("quality", "separation_qc.py",
                  ["zenith", "bni_extra", "ghi", "bni", "dhi", "ghi_ppl", "bni_ppl", "dhi_ppl",
                   "ghi_erl", "bni_erl", "dhi_erl", "closure", "diffuse_ratio"],
                  rows, 0.0, 0.0, library=LIB)


if __name__ == "__main__":
    engerer2()
    apparent_solar_time()
    quality()
