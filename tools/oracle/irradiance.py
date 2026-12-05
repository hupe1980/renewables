# /// script
# requires-python = ">=3.11"
# dependencies = ["pvlib==0.16.1"]
# [tool.uv]
# exclude-newer = "2026-12-01T00:00:00Z"
# ///
"""Extraterrestrial, Haurwitz, Erbs, angle of incidence and transposition fixtures.

Inputs are the sun's apparent zenith, azimuth and the day's extraterrestrial irradiance,
so each model is checked alone. Rows with the sun at or below the horizon are left out:
there the library returns 0 by its night policy, which a separate test pins.
"""

import itertools

import numpy as np
import pandas as pd
from pvlib import clearsky, irradiance

import _common

ZENITHS = [0.0, 10.0, 30.0, 45.0, 60.0, 75.0, 80.0, 85.0, 86.9, 87.5, 89.0, 89.9]
DOYS = [1, 60, 172, 266, 355, 366]


def main():
    # Extraterrestrial: one row per UTC instant (the day of year is taken in UTC).
    times = pd.date_range("2023-12-31 23:00", "2025-01-01 01:00", freq="7h", tz="UTC")
    ea = irradiance.get_extra_radiation(times)
    rows = [[int(t.timestamp()), float(ea.iloc[i])] for i, t in enumerate(times)]
    _common.write("extraterrestrial", "irradiance.py", ["unixtime", "dni_extra"], rows, 1e-12, 1e-9)

    # Haurwitz
    z = np.array(ZENITHS)
    cs = clearsky.haurwitz(pd.Series(z))
    rows = [[z[i], float(cs["ghi"].iloc[i])] for i in range(len(z))]
    _common.write("haurwitz", "irradiance.py", ["apparent_zenith", "ghi"], rows, 1e-12, 1e-9)

    # Erbs, including bad data (negative GHI, GHI above extraterrestrial).
    rows = []
    for doy, zen, ghi in itertools.product(DOYS, ZENITHS, [-5.0, 0.0, 1.0, 50.0, 200.0, 500.0, 800.0, 1100.0, 1500.0]):
        ea = float(irradiance.get_extra_radiation(doy))
        out = irradiance.erbs(ghi, zen, doy)
        rows.append([ghi, zen, ea, float(out["dni"]), float(out["dhi"])])
    _common.write("erbs", "irradiance.py", ["ghi", "apparent_zenith", "dni_extra", "dni", "dhi"], rows, 1e-12, 1e-9)

    # Angle of incidence, including planes facing away and below horizontal.
    rows = []
    for tilt, saz, zen, az in itertools.product([0.0, 20.0, 35.0, 60.0, 90.0, 135.0, 180.0],
                                                [0.0, 90.0, 180.0, 270.0, 359.0],
                                                [0.0, 30.0, 60.0, 89.0],
                                                [0.0, 100.0, 180.0, 250.0]):
        rows.append([tilt, saz, zen, az,
                     float(irradiance.aoi_projection(tilt, saz, zen, az)),
                     float(irradiance.aoi(tilt, saz, zen, az))])
    _common.write("aoi", "irradiance.py",
                  ["surface_tilt", "surface_azimuth", "apparent_zenith", "solar_azimuth", "cos_aoi", "aoi"],
                  rows, 0.0, 1e-9)

    # Transposition: isotropic, Hay–Davies, Reindl (HDKR); beam and ground.
    rows = []
    sky = [  # ghi, dni, dhi
        (0.0, 0.0, 0.0), (100.0, 0.0, 100.0), (500.0, 300.0, 250.0), (900.0, 850.0, 120.0),
        (300.0, 900.0, 80.0),  # components that do not close (bad data)
    ]
    for (tilt, saz), (zen, az), (ghi, dni, dhi), doy, albedo in itertools.product(
        [(0.0, 180.0), (35.0, 180.0), (30.0, 90.0), (30.0, 270.0), (90.0, 180.0), (90.0, 0.0), (60.0, 135.0)],
        [(20.0, 180.0), (50.0, 120.0), (70.0, 250.0), (85.0, 60.0), (89.5, 300.0)],
        sky, [1, 172], [0.0, 0.25],
    ):
        ea = float(irradiance.get_extra_radiation(doy))
        beam = float(irradiance.beam_component(tilt, saz, zen, az, dni))
        ground = float(irradiance.get_ground_diffuse(tilt, ghi, albedo=albedo))
        iso = float(irradiance.isotropic(tilt, dhi))
        hd = float(irradiance.haydavies(tilt, saz, dhi, dni, ea, zen, az))
        re = float(irradiance.reindl(tilt, saz, dhi, dni, ghi, ea, zen, az))
        rows.append([tilt, saz, zen, az, ghi, dni, dhi, ea, albedo, beam, ground, iso, hd, re])
    _common.write("transposition", "irradiance.py",
                  ["surface_tilt", "surface_azimuth", "apparent_zenith", "solar_azimuth", "ghi", "dni", "dhi",
                   "dni_extra", "albedo", "beam", "ground", "isotropic_sky", "haydavies_sky", "reindl_sky"],
                  rows, 1e-12, 1e-9)


if __name__ == "__main__":
    main()
