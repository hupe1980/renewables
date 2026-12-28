"""Clear sky, decomposition of GHI, and transposition onto a plane."""

from __future__ import annotations

from dataclasses import dataclass
from typing import TYPE_CHECKING, Literal, TypeAlias

import numpy.typing as npt

from . import _native
from ._arrays import FloatArray, TimeArray, floats, frame, out
from .sun import SolarPosition

if TYPE_CHECKING:
    import pandas as pd

__all__ = [
    "Components",
    "PlaneOfArray",
    "Resolution",
    "clear_sky_haurwitz",
    "clear_sky_ineichen",
    "clear_sky_rest2",
    "dirint",
    "engerer2",
    "erbs",
    "transpose",
    "yang4",
]

Resolution: TypeAlias = Literal["1min", "5min", "10min", "15min", "30min", "1h"]
"""The interval the irradiance is averaged over."""


@dataclass(frozen=True, slots=True)
class Components:
    """Global and diffuse horizontal and direct normal irradiance, W/m²."""

    ghi: FloatArray
    dni: FloatArray
    dhi: FloatArray
    times: TimeArray | None = None

    def to_pandas(self) -> pd.DataFrame:
        return frame({"ghi": self.ghi, "dni": self.dni, "dhi": self.dhi}, self.times)


@dataclass(frozen=True, slots=True)
class PlaneOfArray:
    """Irradiance on a plane by origin, W/m²."""

    beam: FloatArray
    circumsolar: FloatArray
    sky_diffuse: FloatArray
    ground_diffuse: FloatArray
    times: TimeArray | None = None

    @property
    def total(self) -> FloatArray:
        """pvlib's `poa_global`."""
        return self.beam + (self.sky_diffuse + self.circumsolar) + self.ground_diffuse

    def to_pandas(self) -> pd.DataFrame:
        names = ("beam", "circumsolar", "sky_diffuse", "ground_diffuse")
        columns = {n: getattr(self, n) for n in names} | {"total": self.total}
        return frame(columns, self.times)


def _components(columns: list[bytearray], sun: SolarPosition) -> Components:
    ghi, dni, dhi = (out(c) for c in columns)
    return Components(ghi, dni, dhi, sun.times)


def clear_sky_ineichen(sun: SolarPosition, linke_turbidity: npt.ArrayLike) -> Components:
    """Ineichen–Perez clear sky at the sun's site (pvlib's `ineichen`)."""
    tl = floats(linke_turbidity, "linke_turbidity", len(sun))
    return _components(_native.clear_sky_ineichen(sun._native, tl), sun)


def clear_sky_haurwitz(sun: SolarPosition) -> FloatArray:
    """Haurwitz clear-sky GHI, W/m²."""
    return out(_native.clear_sky_haurwitz(sun._native))


def clear_sky_rest2(
    sun: SolarPosition,
    *,
    angstrom_alpha: npt.ArrayLike,
    angstrom_beta: npt.ArrayLike,
    ozone_atm_cm: npt.ArrayLike,
    precipitable_water_cm: npt.ArrayLike,
    no2_atm_cm: npt.ArrayLike = 0.0002,
    albedo: npt.ArrayLike = 0.2,
    pressure_pa: npt.ArrayLike | None = None,
) -> Components:
    """Gueymard's REST2 clear sky from aerosols, water vapour, ozone and NO₂ (CAMS, NWP).

    `pressure_pa` defaults to the standard atmosphere at the site's altitude.
    """
    n = len(sun)
    if pressure_pa is None:
        pressure_pa = _native.elementwise(
            "pressure_at_altitude", [floats(sun.site.altitude_m, "altitude_m", n)]
        )
        pressure_pa = out(pressure_pa)
    args = [
        floats(v, name, n)
        for name, v in (
            ("pressure_pa", pressure_pa),
            ("albedo", albedo),
            ("angstrom_alpha", angstrom_alpha),
            ("angstrom_beta", angstrom_beta),
            ("ozone_atm_cm", ozone_atm_cm),
            ("precipitable_water_cm", precipitable_water_cm),
            ("no2_atm_cm", no2_atm_cm),
        )
    ]
    return _components(_native.clear_sky_rest2(sun._native, *args), sun)


def erbs(ghi: npt.ArrayLike, sun: SolarPosition) -> Components:
    """Erbs decomposition of GHI into DNI and DHI (pvlib's `erbs`)."""
    return _components(_native.erbs(floats(ghi, "ghi", len(sun)), sun._native), sun)


def dirint(ghi: npt.ArrayLike, sun: SolarPosition, *, neighbours: bool = True) -> Components:
    """DIRINT decomposition of GHI (pvlib's `dirint` without a dew point).

    With `neighbours`, the samples right before and after each one tell how steady the sky
    is, when they are at most 1.5 hours away: pass a series in time order. Ten German
    stations, hourly: the beam's RMSE is 21 % with neighbours, 23 % without, 25 % for `erbs`.
    """
    g = floats(ghi, "ghi", len(sun))
    return _components(_native.dirint(g, sun._native, neighbours), sun)


def engerer2(
    ghi: npt.ArrayLike,
    ghi_clear: npt.ArrayLike,
    sun: SolarPosition,
    *,
    resolution: Resolution,
) -> Components:
    """Engerer2 decomposition with Bright and Engerer's coefficients for the data's resolution."""
    n = len(sun)
    g, c = floats(ghi, "ghi", n), floats(ghi_clear, "ghi_clear", n)
    return _components(_native.engerer2(g, c, sun._native, resolution), sun)


def yang4(
    ghi: npt.ArrayLike,
    ghi_clear: npt.ArrayLike,
    sun: SolarPosition,
    *,
    mid_hour: SolarPosition | None = None,
) -> Components:
    """YANG4 decomposition of one-minute GHI (Yang 2021).

    The hourly Engerer2 input is computed from the same series: by the hour (h − 1, h], with
    the sun at mid-hour, as bsrn's `yang4_separation`. `sun` must be at instants. The
    mid-hour sun is SPA's at the site unless `mid_hour` gives it (at h − 30 min, e.g. from
    `sun.from_angles`).
    """
    n = len(sun)
    g, c = floats(ghi, "ghi", n), floats(ghi_clear, "ghi_clear", n)
    mid = None if mid_hour is None else mid_hour._native
    return _components(_native.yang4(g, c, sun._native, mid), sun)


def transpose(
    components: Components,
    sun: SolarPosition,
    mount: _native.Surface | _native.Tracker,
    *,
    model: Literal["perez", "hay_davies", "hdkr", "isotropic"] = "perez",
    albedo: npt.ArrayLike = 0.25,
) -> PlaneOfArray:
    """Irradiance on a plane, or on a tracker as it turns, from GHI, DNI and DHI (pvlib's
    `get_total_irradiance`)."""
    n = len(sun)
    g = floats(components.ghi, "ghi", n)
    d = floats(components.dni, "dni", n)
    h = floats(components.dhi, "dhi", n)
    a = floats(albedo, "albedo", n)
    beam, circumsolar, sky, ground = (
        out(c) for c in _native.transpose(model, g, d, h, sun._native, mount, a)
    )
    return PlaneOfArray(beam, circumsolar, sky, ground, sun.times)
