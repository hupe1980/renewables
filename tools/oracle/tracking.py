# /// script
# requires-python = ">=3.11,<3.14"
# dependencies = ["pvlib==0.16.2", "scipy==1.16.3"]
# [tool.uv]
# exclude-newer = "2026-12-28T00:00:00Z"
# ///
"""Single-axis trackers, both sides of long rows, and the plant on them.

tracker.csv         pvlib tracking.singleaxis over a grid of suns and axes in every quadrant
sheds.csv           pvlib bifacial.infinite_sheds, Hay-Davies sky. pvlib sums the row's view of
                    the ground over 20 rows; the columns front and back take the integral of its
                    own point formula instead (scipy quad), front_sum and back_sum are pvlib as
                    published
system_tracker.csv  spa_python, singleaxis, erbs or dirint, perez, iam.physical, the back from
                    infinite_sheds, faiman, PVWatts
"""

import numpy as np
import pandas as pd
from pvlib import atmosphere, iam, inverter, irradiance, pvsystem, solarposition, spa, temperature, tracking
from pvlib.bifacial import infinite_sheds, utils
from scipy.integrate import quad

import _common

SUMMED = utils.vf_row_ground_2d_integ


def integrated(surface_tilt, gcr, **_):
    value = quad(lambda x: utils.vf_row_ground_2d(surface_tilt, gcr, x), 0, 1, epsabs=1e-13, epsrel=1e-13)[0]
    return np.array(value)


def angle(degrees):
    """0 for rounding noise: rows that touch (gcr 1) lie flat, and the noise differs by platform."""
    return 0.0 if abs(degrees) < 1e-12 else float(degrees)


def trackers():
    rows = []
    axes = [(0, 180, 60, 0.4, 0), (0, 0, 90, 0.4, 0), (0, 90, 45, 0.6, 0), (20, 180, 60, 0.35, 0),
            (10, 215, 55, 0.5, 5), (5, 30, 70, 0.3, -8), (35, 300, 60, 0, 0), (0, 180, 60, 0, 0), (0, 180, 60, 1.0, 0)]
    for tilt, azimuth, largest, gcr, cross in axes:
        for zenith in [2.0, 25.0, 48.0, 63.0, 75.0, 84.0, 89.5]:
            for sun_azimuth in np.arange(7.0, 360.0, 23.0):
                r = tracking.singleaxis(zenith, sun_azimuth, tilt, azimuth, largest, gcr > 0, gcr or 0.5, cross)
                rows.append([tilt, azimuth, largest, gcr, cross, zenith, sun_azimuth,
                             *[angle(r[k][0]) for k in ("tracker_theta", "surface_tilt", "surface_azimuth")]])
    _common.write("tracker", "tracking.py",
                  ["axis_tilt", "axis_azimuth", "max_angle", "gcr", "cross_axis_tilt", "zenith", "azimuth",
                   "rotation", "surface_tilt", "surface_azimuth"], rows, 0.0, 1e-9)


def both_sides(tilt, surface_azimuth, zenith, azimuth, width, pitch, height, ghi, dhi, dni, albedo, e0, **k):
    r = infinite_sheds.get_irradiance(tilt, surface_azimuth, zenith, azimuth, width / pitch, height, pitch, ghi, dhi, dni,
                                      albedo, model="haydavies", dni_extra=e0, **k)
    return {key: float(np.squeeze(v)) for key, v in r.items()}


def sheds():
    rows, n = [], 0
    geometry = [(2.0, 5.0, 1.5), (4.0, 7.0, 2.4), (1.0, 1.0, 0.6), (2.2, 12.0, 1.2), (2.0, 4.0, 10.0)]
    skies = [(850.0, 780.0, 150.0), (300.0, 20.0, 290.0), (120.0, 400.0, 60.0), (500.0, 0.0, 500.0)]
    for width, pitch, height in geometry:
        for tilt, surface_azimuth in [(0.0, 180.0), (25.0, 180.0), (60.0, 90.0), (52.0, 270.0), (90.0, 90.0)]:
            for zenith in [15.0, 45.0, 70.0, 84.0, 88.5]:
                for azimuth in [95.0, 170.0, 262.0, 350.0]:
                    ghi, dni, dhi = skies[n % 4]
                    albedo = [0.2, 0.5, 0.8][n % 3]
                    n += 1
                    args = (tilt, surface_azimuth, zenith, azimuth, width, pitch, height, ghi, dhi, dni, albedo, 1390.0)
                    utils.vf_row_ground_2d_integ = integrated
                    exact = both_sides(*args)
                    utils.vf_row_ground_2d_integ = SUMMED
                    summed = both_sides(*args)
                    rows.append([*args, *[exact[f"poa_{s}{p}"] for s in ("front", "back")
                                          for p in ("_direct", "_sky_diffuse", "_ground_diffuse")],
                                 exact["shaded_fraction_front"], exact["shaded_fraction_back"],
                                 summed["poa_front"], summed["poa_back"]])
    _common.write("sheds", "tracking.py",
                  ["tilt", "surface_azimuth", "zenith", "azimuth", "width", "pitch", "height", "ghi", "dhi", "dni", "albedo",
                   "dni_extra", "front_direct", "front_sky", "front_ground", "back_direct", "back_sky", "back_ground",
                   "front_shaded", "back_shaded", "front_sum", "back_sum"], rows, 1e-9, 1e-9)


def system():
    rows = []
    lat, lon, alt, pdc0, pac0, eta, limit = 37.4, -6.0, 10.0, 100_000.0, 80_000.0, 0.98, 70_000.0
    pressure = atmosphere.alt2pres(alt)
    width, pitch, height, bifaciality, albedo = 2.0, 5.0, 1.5, 0.7, 0.3
    utils.vf_row_ground_2d_integ = integrated
    for day in ["2026-03-20", "2026-06-21", "2026-12-21"]:
        times = pd.date_range(f"{day} 00:10", periods=48, freq="30min", tz="UTC")
        dt = spa.calculate_deltat(times.year, times.month)
        sun = solarposition.spa_python(times, lat, lon, alt, pressure, 12.0, delta_t=np.asarray(dt))
        e0 = irradiance.get_extra_radiation(times)
        for k, (t, s) in enumerate(sun.iterrows()):
            z, az, up = s["apparent_zenith"], s["azimuth"], s["apparent_elevation"] > 0
            ghi = max(np.cos(np.radians(z)), 0) * [950.0, 600.0, 250.0][k % 3]
            wind, air = [1.0, 4.0][k % 2], 22.0
            for grade, bifacial in [("settlement", 0), ("forecast", 0), ("settlement", 1), ("forecast", 1)]:
                if not up:
                    rows.append([t.timestamp(), ghi, air, wind, grade == "forecast", bifacial, 0.0, 0.0, 0.0, 0.0, 0.0])
                    continue
                plane = tracking.singleaxis(z, az, 0, 180, 60, True, width / pitch)
                tilt, surface_azimuth = float(plane["surface_tilt"][0]), float(plane["surface_azimuth"][0])
                if grade == "settlement":
                    parts = irradiance.erbs(ghi, z, t.day_of_year)
                    dni, dhi = float(parts["dni"]), float(parts["dhi"])
                else:
                    one = pd.DatetimeIndex([t])
                    dni = float(irradiance.dirint(pd.Series([ghi], one), pd.Series([z], one), one, pressure=pressure,
                                                  use_delta_kt_prime=False).iloc[0])
                    dhi = ghi - dni * np.cos(np.radians(z))
                am = atmosphere.get_relative_airmass(z)
                sky = float(irradiance.perez(tilt, surface_azimuth, dhi, dni, e0[t], z, az, am))
                beam = float(irradiance.beam_component(tilt, surface_azimuth, z, az, dni))
                ground = float(irradiance.get_ground_diffuse(tilt, ghi, albedo))
                total = beam + sky + ground
                effective = beam * float(iam.physical(irradiance.aoi(tilt, surface_azimuth, z, az))) + sky + ground
                back = 0.0
                if bifacial:
                    behind = irradiance.aoi(180 - tilt, (180 + surface_azimuth) % 360, z, az)
                    back = bifaciality * both_sides(tilt, surface_azimuth, z, az, width, pitch, height, ghi, dhi, dni,
                                                    albedo, e0[t], iam_back=float(iam.physical(behind)))["poa_back"]
                cell = float(temperature.faiman(total + back, air, wind))
                dc = float(pvsystem.pvwatts_dc(effective + back, cell, pdc0, -0.004))
                dc *= 1 - float(pvsystem.pvwatts_losses()) / 100
                ac = float(np.maximum(inverter.pvwatts(dc, pac0 / eta, eta), 0))
                rows.append([t.timestamp(), ghi, air, wind, grade == "forecast", bifacial, tilt, total, back, dc, min(ac, limit)])
    _common.write("system_tracker", "tracking.py",
                  ["unixtime", "ghi", "temp_air", "wind_speed", "forecast", "bifacial", "surface_tilt", "poa_global", "poa_back",
                   "pdc", "pac"], rows, 1e-9, 1e-6)


if __name__ == "__main__":
    trackers()
    sheds()
    system()
