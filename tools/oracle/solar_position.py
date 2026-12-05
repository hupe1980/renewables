# /// script
# requires-python = ">=3.11"
# dependencies = ["pvlib==0.16.1"]
# [tool.uv]
# exclude-newer = "2026-12-01T00:00:00Z"
# ///
"""Sun position (spa_python) and ΔT (calculate_deltat) fixtures."""

import pandas as pd
from pvlib import atmosphere, solarposition, spa

import _common

SITES = [  # name, lat, lon, altitude
    ("golden", 39.742476, -105.1786, 1830.14),
    ("berlin", 52.52, 13.40, 34.0),
    ("sydney", -33.86, 151.21, 58.0),
    ("tromso", 69.65, 18.96, 10.0),  # polar day and night
    ("quito", -0.18, -78.47, 2850.0),
    ("dateline", -16.5, 179.99, 0.0),
    ("dateline_w", 64.84, -179.99, 0.0),
    ("near_north_pole", 89.9, 0.0, 0.0),
    ("near_south_pole", -89.9, 45.0, 2835.0),
]
DAYS = [
    "2026-03-20", "2026-06-21", "2026-09-23", "2026-12-21",
    "2024-02-29",  # leap day
    "2024-12-31",
    "1900-01-01", "1980-07-15", "2100-07-01", "1700-04-10",
]


def main():
    rows = []
    for _, lat, lon, alt in SITES:
        times = pd.DatetimeIndex(
            [pd.Timestamp(d, tz="UTC") + pd.Timedelta(hours=h, minutes=17, seconds=23)
             for d in DAYS for h in range(0, 24, 3)]
        )
        dt = spa.calculate_deltat(times.year, times.month)
        pressure = atmosphere.alt2pres(alt)
        sp = solarposition.spa_python(times, lat, lon, altitude=alt, pressure=pressure,
                                      temperature=12.0, delta_t=dt)
        for i, t in enumerate(times):
            rows.append([
                int(t.timestamp()), lat, lon, alt, pressure, 12.0, float(dt[i]),
                sp["apparent_elevation"].iloc[i], sp["elevation"].iloc[i], sp["azimuth"].iloc[i],
            ])
    _common.write(
        "solar_position", "solar_position.py",
        ["unixtime", "lat", "lon", "altitude_m", "pressure_pa", "temp_c", "delta_t",
         "apparent_elevation", "elevation", "azimuth"],
        rows, rel=0.0, abs_=1e-9,
    )

    rows = []
    for year in [-1500, -600, -500, 0, 499, 500, 1000, 1599, 1600, 1650, 1700, 1799, 1800,
                 1830, 1860, 1880, 1900, 1910, 1920, 1930, 1941, 1950, 1961, 1975, 1986,
                 1999, 2005, 2026, 2049, 2050, 2100, 2149, 2150, 2500, 3000]:
        for month in (1, 6, 12):
            rows.append([year, month, float(spa.calculate_deltat(year, month))])
    _common.write("delta_t", "solar_position.py", ["year", "month", "delta_t"],
                  rows, rel=1e-12, abs_=1e-12)


if __name__ == "__main__":
    main()
