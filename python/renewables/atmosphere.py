"""Air: pressure, density, temperature and pressure at hub height, airmass."""

from __future__ import annotations

import numpy.typing as npt

from . import _native
from ._arrays import FloatArray, elementwise

__all__ = [
    "air_density",
    "airmass_absolute",
    "airmass_relative",
    "pressure_at_altitude",
    "pressure_at_height",
    "temperature_at_height",
]


def pressure_at_altitude(altitude_m: npt.ArrayLike) -> FloatArray:
    """Standard-atmosphere pressure, Pa."""
    return elementwise(_native, "pressure_at_altitude", altitude_m)


def air_density(
    t_air_c: npt.ArrayLike, pressure_pa: npt.ArrayLike, relative_humidity: npt.ArrayLike = 0.0
) -> FloatArray:
    """IEC 61400-12-1 air density, kg/m³; humidity from 0 to 1 (OpenOA's)."""
    return elementwise(_native, "air_density", t_air_c, pressure_pa, relative_humidity)


def temperature_at_height(
    t_air_c: npt.ArrayLike, from_height_m: npt.ArrayLike, to_height_m: npt.ArrayLike
) -> FloatArray:
    """Air temperature at another height, −6.5 K/km (windpowerlib's), °C."""
    return elementwise(_native, "temperature_at_height", t_air_c, from_height_m, to_height_m)


def pressure_at_height(
    pressure_pa: npt.ArrayLike, from_height_m: npt.ArrayLike, to_height_m: npt.ArrayLike
) -> FloatArray:
    """Pressure at another height, −1/8 hPa per metre (windpowerlib's), Pa."""
    return elementwise(_native, "pressure_at_height", pressure_pa, from_height_m, to_height_m)


def airmass_relative(apparent_zenith_deg: npt.ArrayLike) -> FloatArray:
    """Kasten–Young relative airmass; NaN with the sun down."""
    return elementwise(_native, "airmass_relative", apparent_zenith_deg)


def airmass_absolute(airmass_relative: npt.ArrayLike, pressure_pa: npt.ArrayLike) -> FloatArray:
    """Airmass at a pressure."""
    return elementwise(_native, "airmass_absolute", airmass_relative, pressure_pa)
