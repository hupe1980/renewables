# /// script
# requires-python = ">=3.11,<3.14"
# dependencies = ["windpowerlib==0.2.2", "openoa==3.3.1"]
# [tool.uv]
# exclude-newer = "2026-12-28T00:00:00Z"
# ///
"""Wind references: windpowerlib's power curve, OpenOA's IEC air density and normalised speed.

power_curve: windpowerlib.power_output.power_curve (numpy interp, 0 outside the table) on
three hand-built curves; renewables builds each with cut-in and cut-out at its first and
last point. Speeds on every point, between points, at and beyond both ends.

air_density: openoa.utils.met_data_processing.compute_air_density (IEC 61400-12-1 humid
air; temperature in K there, in °C in renewables).

normalised_speed: openoa air_density_adjusted_wind_speed, whose reference is the mean
density of the series; renewables takes the reference as an argument.

power_at_density: windpowerlib power_curve_density_correction (Svenningsen) on the three
curves at densities from 0.9 to 1.6 kg/m³. Only speeds inside the scaled table and inside
the curve's first and last speed: outside, windpowerlib gives 0 and renewables keeps the
cut-in and cut-out you state (tested by hand).

height: windpowerlib logarithmic_profile (roughness and obstacle height) and hellman
(exponent given, from a roughness, and the 1/7 default); temperature_at_height: its
linear_gradient; hub_density: its ideal_gas (dry air), which renewables reaches by
pressure_at_height and air_density with zero humidity.
"""

import numpy as np
import pandas as pd
from openoa.utils import met_data_processing as mdp
from windpowerlib import density, power_output, temperature, wind_speed

import _common

CURVES = {  # name: (speeds m/s, powers W)
    # A 3 MW pitch-regulated turbine in 0.5 m/s steps from cut-in to cut-out.
    "pitch3mw": (
        np.arange(3.0, 25.01, 0.5).round(1),
        np.array([25, 60, 110, 175, 260, 365, 490, 640, 815, 1015, 1235, 1470, 1715, 1960, 2200, 2420,
                  2610, 2760, 2870, 2940, 2980, 2995] + [3000] * 23, dtype=float) * 1000.0,
    ),
    # 1 m/s steps with a standby point at 0 W and a storm-control tail.
    "tail": (
        np.arange(1.0, 29.0, 1.0),
        np.array([0, 0, 40, 160, 380, 720, 1150, 1600, 1900, 2000] + [2000] * 14 + [1800, 1500, 1100, 700],
                 dtype=float) * 1000.0,
    ),
    # Irregular speeds with decimals that are not exact in binary.
    "irregular": (
        np.array([2.7, 3.1, 4.35, 5.9, 7.25, 9.8, 11.65, 13.3, 22.1]),
        np.array([0.0, 12.5, 98.3, 401.7, 812.25, 1602.0, 2311.9, 2350.0, 2350.0]) * 1000.0,
    ),
}


def power_curve():
    rows = []
    for index, (speeds, powers) in enumerate(CURVES.values()):
        probe = np.unique(np.concatenate([
            np.round(np.arange(0.0, 30.0001, 0.1), 1),  # the 0.1 m/s grid
            speeds, (speeds[:-1] + speeds[1:]) / 2, speeds - 1e-9, speeds + 1e-9,
            [-1.0, speeds[0] - 0.05, speeds[-1] + 0.05, 1e3],
        ]))
        got = power_output.power_curve(pd.Series(probe), pd.Series(speeds), pd.Series(powers))
        rows += [[index, v, p] for v, p in zip(probe, got)]
    _common.write("power_curve", "wind.py", ["curve", "wind_speed", "power"], rows, 1e-12, 1e-9,
                  library="windpowerlib")


def air_density():
    rows = []
    for t_c in [-40.0, -10.0, 0.0, 15.0, 25.0, 40.0]:
        for p in [70000.0, 85000.0, 101325.0, 105000.0]:
            for rh in [0.0, 0.3, 0.5, 0.8, 1.0]:
                rho = float(mdp.compute_air_density(pd.Series([t_c + 273.15]), pd.Series([p]), pd.Series([rh])).iloc[0])
                rows.append([t_c, p, rh, rho])
    _common.write("air_density", "wind.py", ["temp_air", "pressure", "relative_humidity", "density"], rows,
                  1e-12, 1e-12, library="openoa")


def normalised_speed():
    rows = []
    densities = pd.Series([1.05, 1.15, 1.225, 1.3, 1.4])
    reference = float(densities.mean())
    for v in [0.0, 3.5, 7.2, 12.0, 25.0]:
        speeds = pd.Series([v] * len(densities))
        got = mdp.air_density_adjusted_wind_speed(speeds, densities)
        rows += [[v, rho, reference, float(n)] for rho, n in zip(densities, got)]
    _common.write("normalised_speed", "wind.py", ["wind_speed", "density", "reference", "normalised"], rows,
                  1e-12, 1e-12, library="openoa")


def power_at_density():
    rows = []
    for index, (speeds, powers) in enumerate(CURVES.values()):
        probe = np.unique(np.concatenate([np.round(np.arange(0.0, 30.0001, 0.1), 1), speeds]))
        for rho in [0.9, 1.0, 1.1, 1.225, 1.3, 1.4, 1.6]:
            scaled = (1.225 / rho) ** np.interp(speeds, [7.5, 12.5], [1 / 3, 2 / 3]) * speeds
            got = power_output.power_curve_density_correction(pd.Series(probe), pd.Series(speeds),
                                                              pd.Series(powers), pd.Series([rho] * len(probe)))
            for v, p in zip(probe, got):
                if scaled[0] <= v <= scaled[-1] and speeds[0] <= v <= speeds[-1]:
                    rows.append([index, rho, v, p])
    _common.write("power_at_density", "wind.py", ["curve", "density", "wind_speed", "power"], rows,
                  1e-12, 1e-9, library="windpowerlib")


def height():
    rows = []  # profile: 0 logarithmic, 1 power law
    for v in [0.0, 3.7, 8.2, 14.5]:
        for h_from, h_to in [(10.0, 100.0), (100.0, 135.0), (80.0, 60.0), (120.0, 120.0), (10.0, 166.5)]:
            for z0 in [0.0002, 0.03, 0.1, 0.4, 1.0]:
                for obstacle in [0.0, 5.0, 12.0]:
                    if 0.7 * obstacle + z0 >= h_from:
                        continue
                    got = wind_speed.logarithmic_profile(v, h_from, h_to, z0, obstacle)
                    rows.append([0, v, h_from, h_to, z0, obstacle, float("nan"), float(got)])
                exponent = 1 / np.log(h_to / z0)
                rows.append([1, v, h_from, h_to, z0, 0.0, exponent,
                             float(wind_speed.hellman(v, h_from, h_to, roughness_length=z0))])
            for exponent in [0.1, 1 / 7, 0.25, 0.4]:
                got = wind_speed.hellman(v, h_from, h_to, hellman_exponent=exponent)
                rows.append([1, v, h_from, h_to, float("nan"), 0.0, exponent, float(got)])
            rows.append([1, v, h_from, h_to, float("nan"), 0.0, 1 / 7, float(wind_speed.hellman(v, h_from, h_to))])
    _common.write("height", "wind.py",
                  ["profile", "wind_speed", "from_height", "to_height", "roughness", "obstacle_height",
                   "exponent", "speed"], rows, 1e-12, 1e-12, library="windpowerlib")


def hub_air():
    rows = []
    for t_c in [-20.0, 0.0, 12.0, 30.0]:
        for p in [80000.0, 95000.0, 101325.0]:
            for h_from, h_to in [(2.0, 100.0), (0.0, 166.5), (10.0, 10.0), (120.0, 80.0)]:
                t_hub = float(temperature.linear_gradient(t_c, h_from, h_to))
                rho = float(density.ideal_gas(p, h_from, h_to, t_hub + 273.15))
                rows.append([t_c, p, h_from, h_to, t_hub, rho])
    _common.write("hub_air", "wind.py",
                  ["temp_air", "pressure", "from_height", "to_height", "temp_hub", "density_hub"], rows,
                  1e-12, 1e-12, library="windpowerlib")


if __name__ == "__main__":
    power_curve()
    air_density()
    normalised_speed()
    power_at_density()
    height()
    hub_air()
