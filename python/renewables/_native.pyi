from collections.abc import Sequence
from typing import Any, Self, final

__all__ = [
    "MAX_ARRAYS",
    "Array",
    "Error",
    "Fit",
    "Horizon",
    "Inverter",
    "Losses",
    "PowerCurve",
    "Rows",
    "Site",
    "Sun",
    "Surface",
    "System",
    "Tracker",
    "__version__",
    "clear_sky_haurwitz",
    "clear_sky_ineichen",
    "clear_sky_rest2",
    "detect_clear_sky",
    "dirint",
    "elementwise",
    "engerer2",
    "erbs",
    "incidence_deg",
    "infinite_sheds",
    "of_time",
    "performance_ratio",
    "performance_ratio_corrected",
    "quality_check",
    "sun_from_angles",
    "sun_position",
    "track",
    "transpose",
    "variability_index",
    "weighted_cell_temperature",
    "yang4",
]

__version__: str
MAX_ARRAYS: int

class Error(ValueError):
    """A refused value or series: the message names the value and the allowed range."""

@final
class Site:
    """A place on Earth: latitude and longitude in degrees, altitude in metres."""

    def __new__(
        cls, latitude_deg: float, longitude_deg: float, altitude_m: float = 0.0
    ) -> Self: ...
    @property
    def latitude_deg(self) -> float: ...
    @property
    def longitude_deg(self) -> float: ...
    @property
    def altitude_m(self) -> float: ...

@final
class Surface:
    """A plane: tilt from horizontal and azimuth from north, clockwise, in degrees."""

    def __new__(cls, tilt_deg: float, azimuth_deg: float) -> Self: ...
    @property
    def tilt_deg(self) -> float: ...
    @property
    def azimuth_deg(self) -> float: ...

@final
class Sun:
    def __new__(
        cls,
        site: Site,
        times_ns: Any,
        instants: bool,
        apparent_elevation_deg: Any,
        elevation_deg: Any,
        azimuth_deg: Any,
        dni_extra_w_m2: Any,
        sunlit_fraction: Any,
        solar_time_h: Any,
        pressure_pa: Any,
    ) -> Self: ...
    def __len__(self) -> int: ...
    @property
    def site(self) -> Site: ...
    @property
    def instants(self) -> bool: ...
    def times_ns(self) -> bytearray: ...
    def column(self, name: str) -> bytearray: ...

@final
class Losses:
    """PVWatts losses, in percent each; the defaults are PVWatts' (14.08 % in total)."""

    def __new__(
        cls,
        *,
        soiling: float = 2.0,
        shading: float = 3.0,
        snow: float = 0.0,
        mismatch: float = 2.0,
        wiring: float = 2.0,
        connections: float = 0.5,
        lid: float = 1.5,
        nameplate_rating: float = 1.0,
        age: float = 0.0,
        availability: float = 3.0,
    ) -> Self: ...
    def __getnewargs_ex__(self) -> tuple[tuple[Any, ...], dict[str, Any]]: ...
    @staticmethod
    def none() -> Losses: ...
    @property
    def total_percent(self) -> float: ...

@final
class Tracker:
    """A single-axis tracker: long rows that turn about one axis to follow the sun (pvlib's
    `singleaxis`): axis tilt, azimuth of the axis' lower end, largest rotation to either side,
    degrees. `backtracking` is `(gcr, cross_axis_tilt_deg)`: the rows turn back while the sun
    is low, so that none shades the next."""

    def __new__(
        cls,
        axis_tilt_deg: float = 0.0,
        axis_azimuth_deg: float = 180.0,
        max_angle_deg: float = 60.0,
        *,
        backtracking: tuple[float, float] | None = None,
    ) -> Self: ...
    def __getnewargs_ex__(self) -> tuple[tuple[Any, ...], dict[str, Any]]: ...
    @property
    def axis_tilt_deg(self) -> float: ...
    @property
    def axis_azimuth_deg(self) -> float: ...
    @property
    def max_angle_deg(self) -> float: ...
    @property
    def backtracking(self) -> tuple[float, float] | None: ...

@final
class Rows:
    """Long parallel rows on level ground: module length across the row, spacing, and height
    of the row's centre, m."""

    def __new__(cls, width_m: float, pitch_m: float, height_m: float) -> Self: ...
    @property
    def width_m(self) -> float: ...
    @property
    def pitch_m(self) -> float: ...
    @property
    def height_m(self) -> float: ...
    @property
    def gcr(self) -> float: ...

@final
class Array:
    """One PV array: modules on a `Surface` or a `Tracker`, with their DC rating at STC, W.
    `bifacial` is `(rows, bifaciality)` for modules that also convert the light on their
    back."""

    def __new__(
        cls,
        mount: Surface | Tracker,
        p_dc0_w: float,
        *,
        gamma_pdc: float | None = None,
        losses: Losses | None = None,
        albedo: float | None = None,
        faiman: tuple[float, float] | None = None,
        bifacial: tuple[Rows, float] | None = None,
    ) -> Self: ...
    def __getnewargs_ex__(self) -> tuple[tuple[Any, ...], dict[str, Any]]: ...
    @property
    def mount(self) -> Surface | Tracker: ...
    @property
    def bifacial(self) -> tuple[Rows, float] | None: ...
    @property
    def p_dc0_w(self) -> float: ...
    @property
    def gamma_pdc(self) -> float: ...
    @property
    def losses(self) -> Losses: ...
    @property
    def albedo(self) -> float: ...
    @property
    def faiman(self) -> tuple[float, float]: ...

@final
class Inverter:
    """The PVWatts inverter: AC rating, W, and nominal efficiency."""

    def __new__(cls, p_ac0_w: float, eta_nom: float = 0.96) -> Self: ...
    @property
    def p_ac0_w(self) -> float: ...
    @property
    def eta_nom(self) -> float: ...

@final
class Horizon:
    """A skyline: elevations in degrees at equally spaced azimuths from north, clockwise."""

    def __new__(cls, elevations_deg: Sequence[float] | Any) -> Self: ...
    def elevation_deg(self, azimuth_deg: float) -> float: ...
    def points(self) -> list[float]: ...

@final
class Fit:
    """What `System.fit` found."""

    def __new__(cls, surface: Surface, p_dc0_w: float, rmse_w: float, samples: int) -> Self: ...
    @property
    def surface(self) -> Surface: ...
    @property
    def p_dc0_w(self) -> float: ...
    @property
    def rmse_w(self) -> float: ...
    @property
    def samples(self) -> int: ...

@final
class System:
    def __new__(
        cls,
        arrays: list[Array],
        inverter: Inverter,
        *,
        export_limit_w: float | None = None,
        horizon: Horizon | None = None,
    ) -> Self: ...
    def __getnewargs_ex__(self) -> tuple[tuple[Any, ...], dict[str, Any]]: ...
    @property
    def arrays(self) -> list[Array]: ...
    @property
    def inverter(self) -> Inverter: ...
    @property
    def export_limit_w(self) -> float | None: ...
    @property
    def horizon(self) -> Horizon | None: ...
    def ac_power(
        self,
        sun: Sun,
        ghi: Any,
        t_air_c: Any,
        wind_m_s: Any,
        grade_name: str,
        dni: Any | None = None,
        dhi: Any | None = None,
    ) -> bytearray: ...
    def breakdown(
        self,
        sun: Sun,
        ghi: Any,
        t_air_c: Any,
        wind_m_s: Any,
        grade_name: str,
        dni: Any | None = None,
        dhi: Any | None = None,
    ) -> tuple[dict[str, bytearray], str]: ...
    def fit(
        self,
        sun: Sun,
        ghi: Any,
        t_air_c: Any,
        wind_m_s: Any,
        ac_w: Any,
        tilt_deg: tuple[float, float],
        azimuth_deg: tuple[float, float],
        dni: Any | None = None,
        dhi: Any | None = None,
    ) -> Fit: ...

@final
class PowerCurve:
    """A turbine's power curve: (wind speed m/s, power W) points, linear between them, 0
    below cut-in and above cut-out."""

    def __new__(
        cls,
        speeds_m_s: Sequence[float] | Any,
        powers_w: Sequence[float] | Any,
        *,
        cut_in_m_s: float,
        cut_out_m_s: float,
    ) -> Self: ...
    def __getnewargs_ex__(self) -> tuple[tuple[Any, ...], dict[str, Any]]: ...
    @staticmethod
    def synthetic(rated_w: float, rotor_diameter_m: float, cut_out_m_s: float) -> PowerCurve: ...
    def power(
        self, wind_m_s: Sequence[float] | Any, density_kg_m3: Sequence[float] | Any | None = None
    ) -> bytearray: ...
    def interval_mean(self, speeds_m_s: Sequence[float] | Any, averaging: str) -> float: ...
    @property
    def points(self) -> list[tuple[float, float]]: ...
    @property
    def cut_in_m_s(self) -> float: ...
    @property
    def cut_out_m_s(self) -> float: ...
    @property
    def rated_w(self) -> float: ...

def sun_position(
    site: Site,
    times_ns: Any,
    interval_ns: int | None,
    end_label: bool,
    pressure_pa: float | None,
    temperature_c: float | None,
    delta_t_s: float | None,
) -> Sun: ...
def sun_from_angles(
    site: Site,
    times_ns: Any,
    apparent_zenith_deg: Any,
    azimuth_deg: Any,
    zenith_deg: Any | None = None,
    dni_extra_w_m2: Any | None = None,
) -> Sun: ...
def of_time(name: str, times_ns: Any, longitude_deg: float = 0.0) -> bytearray: ...
def weighted_cell_temperature(poa_w_m2: Any, t_cell_c: Any) -> float: ...
def incidence_deg(sun: Sun, mount: Surface | Tracker) -> bytearray: ...
def clear_sky_ineichen(sun: Sun, linke_turbidity: Any) -> list[bytearray]: ...
def clear_sky_haurwitz(sun: Sun) -> bytearray: ...
def clear_sky_rest2(
    sun: Sun,
    pressure_pa: Any,
    albedo: Any,
    angstrom_alpha: Any,
    angstrom_beta: Any,
    ozone_atm_cm: Any,
    precipitable_water_cm: Any,
    no2_atm_cm: Any,
) -> list[bytearray]: ...
def erbs(ghi: Any, sun: Sun) -> list[bytearray]: ...
def dirint(ghi: Any, sun: Sun, neighbours: bool) -> list[bytearray]: ...
def engerer2(ghi: Any, ghi_clear: Any, sun: Sun, resolution_name: str) -> list[bytearray]: ...
def yang4(ghi: Any, ghi_clear: Any, sun: Sun, mid_hour: Sun | None = None) -> list[bytearray]: ...
def track(tracker: Tracker, sun: Sun) -> list[bytearray]: ...
def infinite_sheds(
    ghi: Any,
    dni: Any,
    dhi: Any,
    sun: Sun,
    mount: Surface | Tracker,
    rows: Rows,
    albedo: Any,
) -> tuple[list[bytearray], list[bytearray], list[bytearray]]: ...
def transpose(
    model: str, ghi: Any, dni: Any, dhi: Any, sun: Sun, mount: Surface | Tracker, albedo: Any
) -> list[bytearray]: ...
def quality_check(ghi: Any, dni: Any, dhi: Any, sun: Sun) -> list[bytearray]: ...
def detect_clear_sky(
    measured: Any, clear_sky: Any, resolution_name: str, limits: str
) -> tuple[bytearray, float, int, bool]: ...
def variability_index(ghi: Any, ghi_clear: Any, resolution_name: str) -> float: ...
def performance_ratio(ac_w: Any, poa_w_m2: Any, p_dc0_w: float) -> float: ...
def performance_ratio_corrected(
    ac_w: Any,
    poa_w_m2: Any,
    t_cell_c: Any,
    p_dc0_w: float,
    gamma_pdc: float,
    t_ref_c: float,
) -> float: ...
def elementwise(name: str, args: list[Any]) -> bytearray: ...
