"""The sun's position by NREL SPA, at instants or as interval means."""

from __future__ import annotations

import datetime as dt
from typing import TYPE_CHECKING, Any, Literal

import numpy as np
import numpy.typing as npt

from . import _native
from ._arrays import (
    BoolArray,
    FloatArray,
    TimeArray,
    Times,
    duration_ns,
    floats,
    frame,
    out,
    times_ns,
)

if TYPE_CHECKING:
    import pandas as pd

__all__ = [
    "SolarPosition",
    "delta_t",
    "extraterrestrial",
    "from_angles",
    "incidence_deg",
    "position",
    "solar_time_h",
]


class SolarPosition:
    """The sun at one site over a series of times. Every model that needs the sun takes this.

    Angles in degrees, azimuth from north, clockwise. `sunlit_fraction` is the share of
    each interval with the sun up (1 or 0 at an instant).
    """

    __slots__ = ("_native",)

    def __init__(self, native: _native.Sun) -> None:
        self._native = native

    def __eq__(self, other: object) -> bool:
        return isinstance(other, type(self)) and self._native == other._native

    __hash__ = None  # type: ignore[assignment]

    def __len__(self) -> int:
        return len(self._native)

    def __repr__(self) -> str:
        kind = "instants" if self.instants else "interval means"
        return f"SolarPosition({len(self)} {kind}, {self.site!r})"

    @property
    def site(self) -> _native.Site:
        return self._native.site

    @property
    def instants(self) -> bool:
        """`True` for instants, `False` for interval means."""
        return self._native.instants

    @property
    def times(self) -> TimeArray:
        """The times as given, UTC, `datetime64[ns]`."""
        return np.frombuffer(self._native.times_ns(), dtype="datetime64[ns]")

    @property
    def apparent_elevation_deg(self) -> FloatArray:
        """Elevation with refraction; ≤ 0 is night, where every irradiance and power is 0."""
        return out(self._native.column("apparent_elevation_deg"))

    @property
    def elevation_deg(self) -> FloatArray:
        return out(self._native.column("elevation_deg"))

    @property
    def apparent_zenith_deg(self) -> FloatArray:
        return out(self._native.column("apparent_zenith_deg"))

    @property
    def zenith_deg(self) -> FloatArray:
        return out(self._native.column("zenith_deg"))

    @property
    def azimuth_deg(self) -> FloatArray:
        return out(self._native.column("azimuth_deg"))

    @property
    def dni_extra_w_m2(self) -> FloatArray:
        """Extraterrestrial irradiance normal to the sun's rays."""
        return out(self._native.column("dni_extra_w_m2"))

    @property
    def sunlit_fraction(self) -> FloatArray:
        return out(self._native.column("sunlit_fraction"))

    @property
    def solar_time_h(self) -> FloatArray:
        """Apparent solar time, hours: 12 when the sun crosses the meridian."""
        return out(self._native.column("solar_time_h"))

    @property
    def pressure_pa(self) -> FloatArray:
        """Air pressure at the site, Pa, as used for the refraction."""
        return out(self._native.column("pressure_pa"))

    @property
    def is_up(self) -> BoolArray:
        return self.apparent_elevation_deg > 0.0

    def to_pandas(self) -> pd.DataFrame:
        """Every column, indexed by UTC time."""
        names = (
            "apparent_elevation_deg",
            "elevation_deg",
            "apparent_zenith_deg",
            "zenith_deg",
            "azimuth_deg",
            "dni_extra_w_m2",
            "sunlit_fraction",
            "solar_time_h",
            "pressure_pa",
        )
        return frame({n: getattr(self, n) for n in names}, self.times)


def position(
    site: _native.Site,
    times: Times,
    *,
    interval: str | dt.timedelta | Any | None = None,
    label: Literal["end", "start"] = "end",
    pressure_pa: float | None = None,
    temperature_c: float | None = None,
    delta_t_s: float | None = None,
) -> SolarPosition:
    """The sun at each time (pvlib's `spa_python`, to 5e-11°).

    With `interval` (`'1h'`, `'15min'`, a `timedelta`), each time labels the interval it
    ends (`label='end'`: Open-Meteo, ERA5) or starts, and the position is the middle of the
    interval's sunlit part: right for hourly means, including the hour of sunrise.
    `pressure_pa`, `temperature_c` and `delta_t_s` (instants only) default to the standard
    atmosphere at the site's altitude, 12 °C and ΔT by Espenak and Meeus.
    """
    if label not in ("end", "start"):
        raise _native.Error(f"label {label!r}: 'end' or 'start'")
    width = None if interval is None else duration_ns(interval)
    native = _native.sun_position(
        site,
        times_ns(times),
        width,
        label == "end",
        pressure_pa,
        temperature_c,
        delta_t_s,
    )
    return SolarPosition(native)


def incidence_deg(sun: SolarPosition, mount: _native.Surface | _native.Tracker) -> FloatArray:
    """Angle between the sun and the normal of a plane, or of a tracker as it turns."""
    return out(_native.incidence_deg(sun._native, mount))


def from_angles(
    site: _native.Site,
    times: Times,
    *,
    apparent_zenith_deg: npt.ArrayLike,
    azimuth_deg: npt.ArrayLike,
    zenith_deg: npt.ArrayLike | None = None,
    dni_extra_w_m2: npt.ArrayLike | None = None,
) -> SolarPosition:
    """The sun at instants from angles computed elsewhere (pvlib's `solarposition`).

    Solar time comes from the times, and so does the extraterrestrial irradiance unless
    given; the pressure comes from the site's altitude. Without `zenith_deg`
    the geometric zenith is taken as the apparent one.
    """
    t = times_ns(times)
    n = len(t)
    native = _native.sun_from_angles(
        site,
        t,
        floats(apparent_zenith_deg, "apparent_zenith_deg", n),
        floats(azimuth_deg, "azimuth_deg", n),
        None if zenith_deg is None else floats(zenith_deg, "zenith_deg", n),
        None if dni_extra_w_m2 is None else floats(dni_extra_w_m2, "dni_extra_w_m2", n),
    )
    return SolarPosition(native)


def delta_t(times: Times) -> FloatArray:
    """ΔT = TT − UT, seconds (Espenak and Meeus, as SPA uses)."""
    return out(_native.of_time("delta_t", times_ns(times)))


def extraterrestrial(times: Times) -> FloatArray:
    """Extraterrestrial irradiance normal to the sun's rays, W/m² (Spencer, as pvlib)."""
    return out(_native.of_time("extraterrestrial", times_ns(times)))


def solar_time_h(times: Times, longitude_deg: float) -> FloatArray:
    """Apparent solar time, hours, at a longitude (degrees east)."""
    return out(_native.of_time("solar_time_h", times_ns(times), longitude_deg))
