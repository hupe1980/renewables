# /// script
# requires-python = ">=3.11"
# dependencies = ["pvlib==0.16.1"]
# [tool.uv]
# exclude-newer = "2026-12-01T00:00:00Z"
# ///
"""Perez, Kasten–Young airmass, Ineichen and incidence-angle modifier fixtures.

Perez rows with DHI = DNI = 0 are left out: pvlib gives NaN there (0/0 in the clearness),
renewables gives 0; a separate test pins it.
"""

import itertools

import numpy as np
from pvlib import atmosphere, clearsky, iam, irradiance

import _common

ZENITHS = [0.0, 10.0, 30.0, 45.0, 60.0, 75.0, 80.0, 85.0, 86.9, 87.5, 89.0, 89.9]


def main():
    # Airmass: relative (Kasten–Young 1989) and absolute at three pressures.
    rows = []
    for z, p in itertools.product(ZENITHS + [20.5, 70.25, 90.0, 90.5, 120.0], [101325.0, 95000.0, 70000.0]):
        rel = float(atmosphere.get_relative_airmass(z, "kastenyoung1989"))
        rows.append([z, p, rel, float(atmosphere.get_absolute_airmass(rel, p))])
    _common.write("airmass", "p2.py", ["apparent_zenith", "pressure", "airmass_relative", "airmass_absolute"],
                  rows, 1e-12, 1e-12)

    # Perez 1990 with components; the airmass is the relative Kasten–Young of the apparent zenith.
    rows = []
    for tilt, saz, zen, az, (dhi, dni), ea in itertools.product(
            [0.0, 35.0, 90.0, 135.0],
            [180.0, 270.0],
            ZENITHS,
            [100.0, 250.0],
            [(0.0, 500.0), (5.0, 0.0), (50.0, 900.0), (120.0, 600.0), (200.0, 200.0), (300.0, 20.0), (450.0, 0.0)],
            [1366.1]):
        am = float(atmosphere.get_relative_airmass(zen))
        c = irradiance.perez(tilt, saz, np.array([dhi]), np.array([dni]), np.array([ea]), np.array([zen]),
                             np.array([az]), np.array([am]), return_components=True)
        rows.append([tilt, saz, zen, az, dhi, dni, ea, am,
                     float(c["poa_sky_diffuse"][0]), float(c["poa_isotropic"][0]),
                     float(c["poa_circumsolar"][0]), float(c["poa_horizon"][0])])
    _common.write("perez", "p2.py",
                  ["surface_tilt", "surface_azimuth", "apparent_zenith", "solar_azimuth", "dhi", "dni", "dni_extra",
                   "airmass", "poa_sky_diffuse", "poa_isotropic", "poa_circumsolar", "poa_horizon"],
                  rows, 1e-12, 1e-9)

    # Ineichen as Location.get_clearsky calls it: absolute airmass at alt2pres(altitude).
    rows = []
    for zen, alt, tl, ea in itertools.product(ZENITHS, [0.0, 500.0, 2500.0], [1.5, 2.0, 3.5, 5.0, 7.0],
                                              [1321.0, 1366.1, 1412.0]):
        p = float(atmosphere.alt2pres(alt))
        am = float(atmosphere.get_absolute_airmass(atmosphere.get_relative_airmass(zen), p))
        c = clearsky.ineichen(np.array([zen]), np.array([am]), tl, altitude=alt, dni_extra=ea)
        rows.append([zen, alt, tl, ea, am, float(c["ghi"][0]), float(c["dni"][0]), float(c["dhi"][0])])
    _common.write("ineichen", "p2.py",
                  ["apparent_zenith", "altitude", "linke_turbidity", "dni_extra", "airmass_absolute", "ghi", "dni",
                   "dhi"], rows, 1e-12, 1e-9)

    # Incidence-angle modifiers.
    rows = []
    aois = [0.0, 1.0, 10.0, 25.0, 40.0, 55.0, 60.0, 70.0, 75.0, 80.0, 85.0, 88.0, 89.0, 89.9, 90.0, 95.0, 135.0, 180.0]
    for a, (n, k, l), ar in itertools.product(aois, [(1.526, 4.0, 0.002), (1.5, 4.0, 0.002), (1.526, 10.0, 0.003)],
                                              [0.16, 0.1, 0.3]):
        rows.append([a, n, k, l, ar, float(iam.physical(a, n, k, l)), float(iam.martin_ruiz(a, ar))])
    _common.write("iam", "p2.py", ["aoi", "n", "K", "L", "a_r", "physical", "martin_ruiz"], rows, 1e-12, 1e-12)


if __name__ == "__main__":
    main()
