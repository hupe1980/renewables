# /// script
# requires-python = ">=3.11"
# dependencies = ["pvlib==0.16.2"]
# [tool.uv]
# exclude-newer = "2026-12-28T00:00:00Z"
# ///
"""The pv::System chain of each grade, from the pvlib functions it names.

spa_python (ΔT from calculate_deltat, pressure from alt2pres, 12 °C) → erbs (settlement:
system, system_multi) or dirint without neighbours (forecast:
system_forecast, system_multi_forecast), both on the apparent zenith → perez (relative Kasten–Young airmass of the apparent zenith) + beam_component +
get_ground_diffuse → physical IAM on the beam, as ModelChain(transposition_model='perez',
aoi_model='physical') does → faiman on poa_global → pvwatts_dc on the effective irradiance
→ × (1 − pvwatts_losses / 100) → inverter.pvwatts (pdc0 = pac0 / eta) → export limit.
No ModelChain: its model inference is what the library avoids. Daytime rows only.

system_multi: two arrays on one inverter, inverter.pvwatts_multi on their DC after losses.
"""

import numpy as np
import pandas as pd
from pvlib import atmosphere, iam, inverter, irradiance, pvsystem, solarposition, spa, temperature

import _common

LOSSES = float(pvsystem.pvwatts_losses())
PLANTS = [  # lat, lon, alt, tilt, azimuth, pdc0, gamma, pac0, eta, export limit (0 = none)
    (52.52, 13.40, 34.0, 35.0, 180.0, 10000.0, -0.004, 8000.0, 0.96, 6000.0),
    (52.52, 13.40, 34.0, 30.0, 90.0, 5000.0, -0.0035, 4600.0, 0.97, 0.0),
    (48.14, 11.58, 520.0, 90.0, 200.0, 3000.0, -0.003, 3000.0, 0.96, 0.0),
    (-33.86, 151.21, 58.0, 20.0, 0.0, 6600.0, -0.0037, 5000.0, 0.975, 0.0),
    (69.65, 18.96, 10.0, 60.0, 180.0, 4000.0, -0.004, 4000.0, 0.95, 0.0),
]
DAYS = ["2026-03-20", "2026-06-21", "2026-09-23", "2026-12-21", "2024-02-29"]
WEATHER = [(850.0, 24.0, 2.0), (300.0, 10.0, 5.0), (50.0, -5.0, 0.0), (1100.0, 35.0, 1.0)]


def split(grade, ghi, zen, t, alt):
    """DNI and DHI by the grade's decomposition."""
    if grade == "settlement":
        e = irradiance.erbs(ghi, zen, t.day_of_year)
        return float(e["dni"]), float(e["dhi"])
    at = pd.DatetimeIndex([t])
    dni = float(irradiance.dirint(pd.Series([ghi], at), pd.Series([zen], at), at, pressure=atmosphere.alt2pres(alt),
                                  use_delta_kt_prime=False).iloc[0])
    return dni, ghi - dni * float(np.cos(np.radians(zen)))


def main(grade, name):
    rows = []
    for lat, lon, alt, tilt, saz, pdc0, gamma, pac0, eta, limit in PLANTS:
        times = pd.DatetimeIndex([pd.Timestamp(d, tz="UTC") + pd.Timedelta(minutes=m)
                                  for d in DAYS for m in range(0, 24 * 60, 97)])
        dt = spa.calculate_deltat(times.year, times.month)
        sp = solarposition.spa_python(times, lat, lon, altitude=alt, pressure=atmosphere.alt2pres(alt),
                                      temperature=12.0, delta_t=dt)
        ea = irradiance.get_extra_radiation(times)
        for i, t in enumerate(times):
            zen = float(sp["apparent_zenith"].iloc[i])
            az = float(sp["azimuth"].iloc[i])
            if zen >= 90.0:
                continue
            for ghi, ta, ws in WEATHER:
                dni, dhi = split(grade, ghi, zen, t, alt)
                poa, _, tc, dc, dcl = array_dc(tilt, saz, pdc0, gamma, 0.25, ghi, dni, dhi, float(ea.iloc[i]),
                                               zen, az, ta, ws)
                ac = float(inverter.pvwatts(dcl, pac0 / eta, eta))
                if limit > 0:
                    ac = min(ac, limit)
                rows.append([int(t.timestamp()), lat, lon, alt, tilt, saz, pdc0, gamma, pac0, eta, limit,
                             ghi, ta, ws, dni, dhi, poa, tc, dc, ac])
    _common.write(name, "system.py",
                  ["unixtime", "lat", "lon", "altitude_m", "surface_tilt", "surface_azimuth", "pdc0", "gamma_pdc",
                   "pac0", "eta_inv_nom", "export_limit", "ghi", "temp_air", "wind_speed", "dni", "dhi",
                   "poa_global", "temp_cell", "pdc", "pac"],
                  rows, 1e-9, 1e-6)


MULTI = [  # lat, lon, alt, pac0, eta, limit, arrays: (tilt, azimuth, pdc0, gamma, albedo)
    (52.52, 13.40, 34.0, 8000.0, 0.96, 0.0, [(30.0, 90.0, 5000.0, -0.004, 0.25), (30.0, 270.0, 5000.0, -0.004, 0.25)]),
    (48.14, 11.58, 520.0, 6000.0, 0.97, 4200.0, [(35.0, 180.0, 6000.0, -0.0035, 0.2), (90.0, 135.0, 2000.0, -0.003, 0.3)]),
    (-33.86, 151.21, 58.0, 5000.0, 0.975, 0.0, [(15.0, 0.0, 4000.0, -0.0037, 0.25), (25.0, 300.0, 3000.0, -0.0040, 0.25)]),
]


def array_dc(tilt, saz, pdc0, gamma, albedo, ghi, dni, dhi, ea, zen, az, ta, ws):
    """poa_global, effective irradiance, cell temperature, DC and DC after losses."""
    beam = float(irradiance.beam_component(tilt, saz, zen, az, dni))
    ground = float(irradiance.get_ground_diffuse(tilt, ghi, albedo=albedo))
    am = float(atmosphere.get_relative_airmass(zen))
    sky = float(irradiance.perez(tilt, saz, np.array([dhi]), np.array([dni]), np.array([ea]), np.array([zen]),
                                 np.array([az]), np.array([am]))[0])
    modifier = float(iam.physical(float(irradiance.aoi(tilt, saz, zen, az))))
    poa = beam + sky + ground
    effective = beam * modifier + sky + ground
    tc = float(temperature.faiman(poa, ta, ws))
    dc = float(pvsystem.pvwatts_dc(effective, tc, pdc0, gamma))
    return poa, effective, tc, dc, dc * (1 - LOSSES / 100)


def multi(grade, name):
    rows = []
    for lat, lon, alt, pac0, eta, limit, arrays in MULTI:
        times = pd.DatetimeIndex([pd.Timestamp(d, tz="UTC") + pd.Timedelta(minutes=m)
                                  for d in DAYS for m in range(0, 24 * 60, 131)])
        dt = spa.calculate_deltat(times.year, times.month)
        sp = solarposition.spa_python(times, lat, lon, altitude=alt, pressure=atmosphere.alt2pres(alt),
                                      temperature=12.0, delta_t=dt)
        ea = irradiance.get_extra_radiation(times)
        for i, t in enumerate(times):
            zen = float(sp["apparent_zenith"].iloc[i])
            az = float(sp["azimuth"].iloc[i])
            if zen >= 90.0:
                continue
            for ghi, ta, ws in WEATHER:
                dni, dhi = split(grade, ghi, zen, t, alt)
                parts = [array_dc(*a, ghi, dni, dhi, float(ea.iloc[i]), zen, az, ta, ws) for a in arrays]
                ac = float(inverter.pvwatts_multi([p[4] for p in parts], pac0 / eta, eta))
                if limit > 0:
                    ac = min(ac, limit)
                flat = [v for a in arrays for v in a]
                rows.append([int(t.timestamp()), lat, lon, alt, pac0, eta, limit, *flat, ghi, ta, ws,
                             parts[0][1], parts[1][1], parts[0][4], parts[1][4], ac])
    _common.write(name, "system.py",
                  ["unixtime", "lat", "lon", "altitude_m", "pac0", "eta_inv_nom", "export_limit",
                   "tilt1", "azimuth1", "pdc0_1", "gamma1", "albedo1", "tilt2", "azimuth2", "pdc0_2", "gamma2",
                   "albedo2", "ghi", "temp_air", "wind_speed", "effective1", "effective2", "pdc_loss1",
                   "pdc_loss2", "pac"],
                  rows, 1e-9, 1e-6)


if __name__ == "__main__":
    main("settlement", "system")
    multi("settlement", "system_multi")
    main("forecast", "system_forecast")
    multi("forecast", "system_multi_forecast")
