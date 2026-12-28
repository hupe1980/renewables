"""Night, NaN, time zones, intervals, refusals and pandas."""

from __future__ import annotations

import datetime as dt
import pickle
import struct
import sys
import sysconfig
from concurrent.futures import ThreadPoolExecutor

import numpy as np
import pandas as pd
import pytest

import renewables as rn
from renewables import irradiance, pv, quality, wind

BERLIN = rn.Site(52.52, 13.40, 34)
DAY = pd.date_range("2026-06-21", periods=24, freq="1h", tz="UTC")


def east_west() -> pv.System:
    arrays = [pv.Array(rn.Surface(30, 90), 4_200), pv.Array(rn.Surface(30, 270), 4_200)]
    return pv.System(arrays, pv.Inverter(8_000), export_limit_w=6_000)


def test_night_is_exactly_zero_and_nan_stays_nan() -> None:
    sun = rn.sun.position(BERLIN, DAY)
    ghi = irradiance.clear_sky_ineichen(sun, 3.0).ghi
    ghi[12] = np.nan
    ac = east_west().ac_power(sun, ghi=ghi, t_air_c=20.0, wind_m_s=2.0)
    assert np.all(ac[~sun.is_up] == 0.0)
    assert np.isnan(ac[12])
    assert np.nanmax(ac) <= 6_000


def test_times_in_any_zone_or_form_are_the_same_instants() -> None:
    utc = rn.sun.position(BERLIN, DAY).azimuth_deg
    berlin = rn.sun.position(BERLIN, DAY.tz_convert("Europe/Berlin")).azimuth_deg
    naive = rn.sun.position(BERLIN, DAY.tz_localize(None)).azimuth_deg
    series = rn.sun.position(BERLIN, pd.Series(DAY.tz_convert("Europe/Berlin"))).azimuth_deg
    stdlib = rn.sun.position(BERLIN, list(DAY.to_pydatetime())).azimuth_deg
    numpy = rn.sun.position(BERLIN, DAY.tz_localize(None).to_numpy()).azimuth_deg
    for other in (berlin, naive, series, stdlib, numpy):
        np.testing.assert_array_equal(utc, other)


def test_nat_gives_nan() -> None:
    times = pd.DatetimeIndex(["2026-06-21T12:00", None], tz="UTC")
    sun = rn.sun.position(BERLIN, times)
    assert np.isfinite(sun.azimuth_deg[0]) and np.isnan(sun.azimuth_deg[1])


def test_an_interval_label_ends_or_starts_it() -> None:
    end = rn.sun.position(BERLIN, DAY[1:], interval="1h", label="end")
    start = rn.sun.position(BERLIN, DAY[:-1], interval=dt.timedelta(hours=1), label="start")
    np.testing.assert_array_equal(end.sunlit_fraction, start.sunlit_fraction)
    assert not end.instants
    # 21 June, sunrise in Berlin at 02:43 UTC: the hour ending 03:00 is partly sunlit.
    assert 0.2 < end.sunlit_fraction[2] < 0.35


def test_results_become_frames_indexed_by_utc_time() -> None:
    sun = rn.sun.position(BERLIN, DAY.tz_convert("Europe/Berlin"))
    frame = sun.to_pandas()
    assert str(frame.index.tz) == "UTC" and frame.index[0] == DAY[0]
    c = irradiance.clear_sky_ineichen(sun, 3.0)
    poa = irradiance.transpose(c, sun, rn.Surface(35, 180))
    assert list(poa.to_pandas().columns) == [
        "beam",
        "circumsolar",
        "sky_diffuse",
        "ground_diffuse",
        "total",
    ]
    b = east_west().breakdown(sun, ghi=c.ghi, t_air_c=20.0, wind_m_s=2.0)
    assert {"poa_total_0", "poa_total_1", "clipped_w", "curtailed_w"} <= set(b.columns)
    assert b.decomposition == "dirint"
    assert b.to_pandas().shape == (24, len(b.columns))


def test_the_weather_and_the_grade_choose_the_decomposition() -> None:
    sun = rn.sun.position(BERLIN, DAY)
    c = irradiance.clear_sky_ineichen(sun, 3.0)
    plant = east_west()
    split = plant.breakdown(sun, ghi=c.ghi, t_air_c=20.0, wind_m_s=2.0)
    given = plant.breakdown(sun, ghi=c.ghi, dni=c.dni, dhi=c.dhi, t_air_c=20.0, wind_m_s=2.0)
    settled = plant.breakdown(sun, ghi=c.ghi, t_air_c=20.0, wind_m_s=2.0, grade="settlement")
    assert (split.decomposition, given.decomposition, settled.decomposition) == (
        "dirint",
        "given",
        "erbs",
    )
    np.testing.assert_array_equal(split["dni"], irradiance.dirint(c.ghi, sun).dni)
    np.testing.assert_array_equal(settled["dni"], irradiance.erbs(c.ghi, sun).dni)


def test_dirint_reads_only_near_neighbours() -> None:
    times = pd.date_range("2026-06-21 08:00", periods=5, freq="1h", tz="UTC")
    ghi = np.array([300.0, 700.0, 250.0, np.nan, 800.0])
    weather = {"t_air_c": 20.0, "wind_m_s": 2.0}
    plant = east_west()

    def dni(index: pd.DatetimeIndex, values: np.ndarray, neighbours: bool = True) -> np.ndarray:
        sun = rn.sun.position(BERLIN, index)
        got = irradiance.dirint(values, sun, neighbours=neighbours).dni
        if neighbours:
            np.testing.assert_array_equal(plant.breakdown(sun, ghi=values, **weather)["dni"], got)
        return got

    series, alone = dni(times, ghi), dni(times, ghi, neighbours=False)
    assert (series[:3] != alone[:3]).all()
    # The value after the gap has no neighbour, the one before it only the earlier one.
    assert np.isnan(series[3]) and series[4] == alone[4]
    assert series[2] == dni(times[1:3], ghi[1:3])[1]
    # Three hours apart, or in reverse order, no sample is a neighbour.
    apart = pd.date_range("2026-06-21 06:00", periods=5, freq="3h", tz="UTC")
    np.testing.assert_array_equal(dni(apart, ghi), dni(apart, ghi, neighbours=False))
    np.testing.assert_array_equal(dni(times[::-1], ghi), dni(times[::-1], ghi, neighbours=False))


def test_no_default_hides_a_decision() -> None:
    sun = rn.sun.position(BERLIN, DAY)
    with pytest.raises(TypeError, match="resolution"):
        irradiance.engerer2(0.0, 0.0, sun)  # type: ignore[call-arg]
    with pytest.raises(TypeError, match="t_ref_c"):
        pv.performance_ratio_corrected(1.0, 1.0, 25.0, 1_000, -0.004)  # type: ignore[call-arg]


def test_the_fit_finds_a_roof_facing_almost_north() -> None:
    times = pd.date_range("2026-01-01", periods=1_752, freq="5h", tz="UTC")
    sun = rn.sun.position(BERLIN, times)
    c = irradiance.clear_sky_ineichen(sun, 3.0)
    weather = {"ghi": c.ghi, "dni": c.dni, "dhi": c.dhi, "t_air_c": 12.0, "wind_m_s": 3.0}
    inverter = pv.Inverter(8_000)
    truth = pv.System(pv.Array(rn.Surface(30, 355), 9_000), inverter).ac_power(sun, **weather)
    fit = pv.System(pv.Array(rn.Surface(10, 180), 1_000), inverter).fit(sun, ac_w=truth, **weather)
    assert fit.surface.azimuth_deg == pytest.approx(355, abs=0.2)
    assert fit.surface.tilt_deg == pytest.approx(30, abs=0.2)


def test_refusals_name_the_value() -> None:
    with pytest.raises(rn.Error, match="latitude_deg"):
        rn.Site(95, 0)
    with pytest.raises(ValueError, match="tilt_deg"):
        rn.Surface(200, 180)
    sun = rn.sun.position(BERLIN, DAY)
    with pytest.raises(rn.Error, match="ghi has 3 values, the sun 24"):
        irradiance.erbs([1.0, 2.0, 3.0], sun)
    with pytest.raises(rn.Error, match="resolution"):
        irradiance.engerer2(0.0, 0.0, sun, resolution="2min")  # type: ignore[arg-type]
    with pytest.raises(rn.Error, match="instants"):
        irradiance.yang4(0.0, 0.0, rn.sun.position(BERLIN, DAY, interval="1h"))
    with pytest.raises(rn.Error, match="interval"):
        rn.sun.position(BERLIN, DAY, interval="1 fortnight")
    with pytest.raises(rn.Error, match=r"arrays = 0 is outside \[1, 8\]"):
        pv.System([], pv.Inverter(8_000))
    south = pv.Array(rn.Surface(30, 180), 1_000)
    with pytest.raises(rn.Error, match=r"arrays = 9 is outside \[1, 8\]"):
        pv.System([south] * 9, pv.Inverter(8_000))
    assert len(pv.System([south] * 8, pv.Inverter(8_000)).arrays) == 8
    with pytest.raises(rn.Error, match="one array"):
        east_west().fit(sun, ac_w=0.0, ghi=0.0, t_air_c=20.0, wind_m_s=2.0)
    with pytest.raises(TypeError, match="datetimes"):
        rn.sun.position(BERLIN, [1, 2, 3])


def test_yang4_splits_a_minute_series_and_closes() -> None:
    times = pd.date_range("2026-06-21 04:00", "2026-06-21 18:00", freq="1min", tz="UTC")
    sun = rn.sun.position(BERLIN, times)
    clear = irradiance.clear_sky_ineichen(sun, 3.0).ghi
    ghi = clear * (0.6 + 0.4 * np.sin(np.arange(len(times)) / 7.0) ** 2)
    c = irradiance.yang4(ghi, clear, sun)
    cos_z = np.cos(np.radians(sun.zenith_deg))  # geometric, as bsrn splits
    up = sun.is_up & np.isfinite(c.dhi)
    np.testing.assert_allclose(c.dhi[up] + c.dni[up] * cos_z[up], ghi[up], rtol=1e-9)


def test_quality_levels_and_passes() -> None:
    sun = rn.sun.position(BERLIN, DAY)
    c = irradiance.clear_sky_ineichen(sun, 3.0)
    report = quality.check(c.ghi, c.dni, c.dhi, sun)
    noon = 11
    assert report.ghi[noon] == quality.Level.PLAUSIBLE and report.passes[noon]
    impossible = quality.check(c.ghi * 3, c.dni, c.dhi, sun)
    assert impossible.ghi[noon] == quality.Level.PHYSICALLY_IMPOSSIBLE
    assert impossible.to_pandas()["ghi"].iloc[noon] == "physically_impossible"


def test_power_curve() -> None:
    curve = wind.PowerCurve([3, 10, 25], [0, 2e6, 2e6], cut_in_m_s=3, cut_out_m_s=25)
    np.testing.assert_allclose(curve.power([5.0, 12.0, 30.0]), [2e6 * 2 / 7, 2e6, 0.0])
    assert curve.power(np.full((2, 3), 12.0)).shape == (2, 3)
    thin = curve.power(8.0, density_kg_m3=1.0)
    assert thin < curve.power(8.0)
    gusty = [4.0, 12.0, 4.0, 12.0]
    at_mean = curve.interval_mean(gusty, averaging="curve_at_mean_speed")
    mean_of = curve.interval_mean(gusty, averaging="mean_of_curve")
    assert at_mean != mean_of
    assert curve.rated_w == 2e6


def test_the_gil_is_released_for_the_heavy_parts() -> None:
    times = pd.date_range("2026-01-01", periods=35_040, freq="15min", tz="UTC")

    def year(_: int) -> float:
        sun = rn.sun.position(BERLIN, times, interval="15min")
        ghi = irradiance.clear_sky_ineichen(sun, 3.0).ghi
        return float(east_west().ac_power(sun, ghi=ghi, t_air_c=15.0, wind_m_s=3.0).sum())

    with ThreadPoolExecutor(4) as pool:
        totals = list(pool.map(year, range(4)))
    assert len(set(totals)) == 1 and totals[0] > 0


@pytest.mark.skipif(not sysconfig.get_config_var("Py_GIL_DISABLED"), reason="GIL build")
def test_the_gil_stays_off_on_free_threaded_python() -> None:
    assert not sys._is_gil_enabled()


def test_version_and_reprs() -> None:
    assert rn.__version__.count(".") == 2
    assert repr(rn.Site(52.52, 13.4)) == "Site(52.52, 13.4, altitude_m=0)"
    assert "2 arrays" in repr(east_west())
    assert pv.Losses().total_percent == pytest.approx(14.08, abs=0.01)


def test_a_tracker_and_a_back_side_reach_the_plant() -> None:
    sun = rn.sun.position(BERLIN, DAY)
    rows, tracker = pv.Rows(2, 5, 1.5), pv.Tracker()
    array = pv.Array(tracker, 10_000, bifacial=(rows, 0.7))
    assert array.mount == tracker and array.bifacial == (rows, 0.7)
    assert pv.Array(rn.Surface(30, 90), 1).mount == rn.Surface(30, 90)
    plant = pv.System([array, pv.Array(rn.Surface(30, 180), 10_000)], pv.Inverter(20_000))
    b = plant.breakdown(sun, ghi=400.0, t_air_c=20.0, wind_m_s=2.0)

    at = pv.track(tracker, sun)
    np.testing.assert_array_equal(b["surface_tilt_0"], at.tilt_deg)
    assert (b["surface_tilt_1"] == 30).all() and (b["back_w_m2_1"] == 0).all()
    assert (b["back_w_m2_0"][sun.is_up] > 0).all()
    np.testing.assert_array_equal(at.rotation_deg[~sun.is_up], 0)
    assert list(at.to_pandas().columns) == ["rotation_deg", "tilt_deg", "azimuth_deg"]

    # The light on a tracker, without a loop over its positions.
    sky = irradiance.Components(b["ghi"], b["dni"], b["dhi"])
    np.testing.assert_array_equal(irradiance.transpose(sky, sun, tracker).total, b["poa_total_0"])
    assert (rn.sun.incidence_deg(sun, tracker)[sun.is_up] < 90).all()
    assert pv.infinite_sheds(sky, sun, tracker, rows).back.total[12] > 0

    with pytest.raises(rn.Error, match="tracker"):
        pv.System(pv.Array(tracker, 1), pv.Inverter(1)).fit(
            sun, ac_w=1.0, ghi=1.0, t_air_c=20.0, wind_m_s=2.0
        )
    with pytest.raises(rn.Error, match="bifaciality"):
        pv.Array(tracker, 1, bifacial=(rows, 70))
    with pytest.raises(rn.Error, match=r"specific power .* \[100, 1000\]"):
        wind.PowerCurve.synthetic(3_050, 101)
    with pytest.raises(TypeError):
        pv.Array("roof", 1)  # type: ignore[arg-type]


def test_every_value_pickles_and_comes_back_equal() -> None:
    sun = rn.sun.position(BERLIN, DAY, interval="1h")
    curve = wind.PowerCurve([3, 8, 13, 25], [0, 1.6e6, 4.2e6, 4.2e6], cut_in_m_s=3, cut_out_m_s=25)
    fit = pv.Fit(rn.Surface(32, 205), 9_000.0, 12.5, 400)
    plant = pv.System(
        [pv.Array(rn.Surface(30, 90), 4_200, losses=pv.Losses(soiling=4), faiman=(25, 6.8))],
        pv.Inverter(5_000.3, eta_nom=0.951),  # p_ac0_w / eta_nom does not round-trip
        export_limit_w=4_000,
        horizon=pv.Horizon([5, 10.3, 2, 0]),
    )
    values: list[object] = [BERLIN, rn.Surface(30, 90), pv.Losses(), plant.arrays[0], plant]
    values += [plant.inverter, plant.horizon, curve, fit, sun]
    rows, tracker = pv.Rows(2, 5, 1.5), pv.Tracker(5, 190, 55, backtracking=(0.4, -3))
    tracked = pv.Array(tracker, 4_200, albedo=0.3, bifacial=(rows, 0.7))
    values += [rows, tracker, tracked, pv.System([tracked, plant.arrays[0]], plant.inverter)]
    values += [pv.Tracker(), wind.PowerCurve.synthetic(3.05e6, 101)]
    for value in values:
        back = pickle.loads(pickle.dumps(value))
        assert type(back) is type(value) and back == value, value
    back = pickle.loads(pickle.dumps(plant))
    np.testing.assert_array_equal(
        back.ac_power(sun, ghi=500.0, t_air_c=20.0, wind_m_s=2.0),
        plant.ac_power(sun, ghi=500.0, t_air_c=20.0, wind_m_s=2.0),
    )


def test_a_tampered_pickle_is_refused_by_the_constructor() -> None:
    data = pickle.dumps(rn.Site(52.0, 13.4))
    tampered = data.replace(struct.pack(">d", 52.0), struct.pack(">d", 95.0))
    assert tampered != data
    with pytest.raises(rn.Error, match="latitude_deg = 95"):
        pickle.loads(tampered)


def test_from_angles_gives_the_irradiance_of_position() -> None:
    spa = rn.sun.position(BERLIN, DAY)
    given = rn.sun.from_angles(
        BERLIN,
        DAY,
        apparent_zenith_deg=spa.apparent_zenith_deg,
        zenith_deg=spa.zenith_deg,
        azimuth_deg=spa.azimuth_deg,
    )
    np.testing.assert_array_equal(given.dni_extra_w_m2, spa.dni_extra_w_m2)
    np.testing.assert_array_equal(given.is_up, spa.is_up)
    np.testing.assert_allclose(given.solar_time_h, spa.solar_time_h, atol=0.02)
    a = irradiance.clear_sky_ineichen(given, 3.0)
    b = irradiance.clear_sky_ineichen(spa, 3.0)
    np.testing.assert_array_equal(a.ghi, b.ghi)
    with pytest.raises(rn.Error, match="azimuth_deg has 3 values"):
        rn.sun.from_angles(BERLIN, DAY, apparent_zenith_deg=40.0, azimuth_deg=[1, 2, 3])


def test_wrong_inputs_are_refused_and_slices_are_read_right() -> None:
    sun = rn.sun.position(BERLIN, DAY)
    with pytest.raises(rn.Error, match="ghi"):
        irradiance.erbs(np.ones((24, 2)), sun)
    with pytest.raises(rn.Error, match="ghi: expected numbers"):
        irradiance.erbs("sunny", sun)
    every_other = np.linspace(0, 1000, 48)[::2]
    assert not every_other.flags.c_contiguous
    np.testing.assert_array_equal(
        irradiance.erbs(every_other, sun).dhi, irradiance.erbs(every_other.copy(), sun).dhi
    )
    none = rn.sun.position(BERLIN, pd.DatetimeIndex([], tz="UTC"))
    assert len(none) == 0
    assert len(east_west().ac_power(none, ghi=[], t_air_c=[], wind_m_s=[])) == 0
    assert irradiance.clear_sky_ineichen(none, 3.0).ghi.shape == (0,)


def test_the_remaining_functions() -> None:
    np.testing.assert_allclose(pv.weighted_cell_temperature([900, 100], [50, 10]), 46.0)
    marion = pv.pvwatts_dc_marion(100.0, 25.0, 1_000.0, -0.004)
    assert float(marion) < float(pv.pvwatts_dc(100.0, 25.0, 1_000.0, -0.004))
    times = pd.DatetimeIndex(["2026-06-21 11:07", "NaT"], tz="UTC")
    st = rn.sun.solar_time_h(times, 13.4)
    assert abs(st[0] - 12) < 0.02 and np.isnan(st[1])
    assert 60 < rn.sun.delta_t(times)[0] < 80
    assert 1300 < rn.sun.extraterrestrial(times)[0] < 1330
