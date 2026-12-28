"""The Python package against the same reference fixtures as the crate."""

from __future__ import annotations

import numpy as np
import pandas as pd
from conftest import fixture

import renewables as rn
from renewables import atmosphere, irradiance, pv, quality, wind

PVLIB = "pvlib-0.16.2"


def utc(unix: object) -> pd.DatetimeIndex:
    return pd.to_datetime(np.asarray(unix, dtype=np.int64), unit="s", utc=True)


def test_solar_position_equals_pvlib_spa() -> None:
    f, rel, abs_ = fixture(PVLIB, "solar_position")
    for r in f.itertuples():
        site = rn.Site(r.lat, r.lon, r.altitude_m)
        sun = rn.sun.position(
            site,
            utc([r.unixtime]),
            pressure_pa=r.pressure_pa,
            temperature_c=r.temp_c,
            delta_t_s=r.delta_t,
        )
        got = [sun.apparent_elevation_deg[0], sun.elevation_deg[0], sun.azimuth_deg[0]]
        want = [r.apparent_elevation, r.elevation, r.azimuth]
        np.testing.assert_allclose(got, want, rtol=rel, atol=abs_)


def test_one_array_plant_equals_pvlib_in_both_grades() -> None:
    for name, grade in (("system", "settlement"), ("system_forecast", "forecast")):
        one_array_plant(name, grade)


def one_array_plant(name: str, grade: pv.Grade) -> None:
    f, rel, abs_ = fixture(PVLIB, name)
    for r in f.itertuples():
        site = rn.Site(r.lat, r.lon, r.altitude_m)
        array = pv.Array(
            rn.Surface(r.surface_tilt, r.surface_azimuth), r.pdc0, gamma_pdc=r.gamma_pdc
        )
        limit = r.export_limit if r.export_limit > 0 else None
        plant = pv.System(array, pv.Inverter(r.pac0, r.eta_inv_nom), export_limit_w=limit)
        sun = rn.sun.position(site, utc([r.unixtime]))
        b = plant.breakdown(sun, ghi=r.ghi, t_air_c=r.temp_air, wind_m_s=r.wind_speed, grade=grade)
        got = [b["dni"][0], b["dhi"][0], b["poa_total_0"][0], b["dc_w_0"][0], b.ac_w[0]]
        want = [r.dni, r.dhi, r.poa_global, r.pdc, r.pac]
        np.testing.assert_allclose(got, want, rtol=rel, atol=abs_)


def test_trackers_equal_pvlib() -> None:
    f, rel, abs_ = fixture(PVLIB, "tracker")
    keys = ["axis_tilt", "axis_azimuth", "max_angle", "gcr", "cross_axis_tilt"]
    for (tilt, azimuth, largest, gcr, cross), g in f.groupby(keys):
        tracker = pv.Tracker(tilt, azimuth, largest, backtracking=(gcr, cross) if gcr > 0 else None)
        times = pd.date_range("2026-06-21", periods=len(g), freq="1min", tz="UTC")
        sun = rn.sun.from_angles(
            rn.Site(0, 0), times, apparent_zenith_deg=g["zenith"], azimuth_deg=g["azimuth"]
        )
        t = pv.track(tracker, sun)
        np.testing.assert_allclose(t.rotation_deg, g["rotation"], rtol=rel, atol=abs_)
        np.testing.assert_allclose(t.tilt_deg, g["surface_tilt"], rtol=rel, atol=abs_)
        turn = (t.azimuth_deg - g["surface_azimuth"] + 540) % 360 - 180
        np.testing.assert_allclose(turn, 0, atol=abs_)


def test_infinite_sheds_equals_pvlib() -> None:
    f, rel, abs_ = fixture(PVLIB, "sheds")
    for r in f.itertuples():
        sun = rn.sun.from_angles(
            rn.Site(0, 0),
            utc([0]),
            apparent_zenith_deg=r.zenith,
            azimuth_deg=r.azimuth,
            dni_extra_w_m2=r.dni_extra,
        )
        sky = irradiance.Components(*(np.array([v]) for v in (r.ghi, r.dni, r.dhi)))
        rows = pv.Rows(r.width, r.pitch, r.height)
        plane = rn.Surface(r.tilt, r.surface_azimuth)
        s = pv.infinite_sheds(sky, sun, plane, rows, albedo=r.albedo)
        got = [s.front_shaded[0], s.back_shaded[0]]
        want = [r.front_shaded, r.back_shaded]
        for side, name in ((s.front, "front"), (s.back, "back")):
            got += [side.beam[0] + side.circumsolar[0], side.sky_diffuse[0], side.ground_diffuse[0]]
            want += [getattr(r, f"{name}_{part}") for part in ("direct", "sky", "ground")]
        np.testing.assert_allclose(got, want, rtol=rel, atol=abs_)


def test_a_bifacial_plant_on_trackers_equals_pvlib() -> None:
    f, rel, abs_ = fixture(PVLIB, "system_tracker")
    rows = pv.Rows(2.0, 5.0, 1.5)
    tracker = pv.Tracker(backtracking=(rows.gcr, 0.0))
    for (forecast, bifacial), g in f.groupby(["forecast", "bifacial"]):
        array = pv.Array(tracker, 100_000, albedo=0.3, bifacial=(rows, 0.7) if bifacial else None)
        plant = pv.System(array, pv.Inverter(80_000, 0.98), export_limit_w=70_000)
        for r in g.itertuples():  # one at a time: the fixture splits each GHI on its own
            b = plant.breakdown(
                rn.sun.position(rn.Site(37.4, -6.0, 10.0), utc([r.unixtime])),
                ghi=r.ghi,
                t_air_c=r.temp_air,
                wind_m_s=r.wind_speed,
                grade="forecast" if forecast else "settlement",
            )
            names = ["surface_tilt_0", "poa_total_0", "back_w_m2_0", "dc_after_losses_w_0", "ac_w"]
            want = [r.surface_tilt, r.poa_global, r.poa_back, r.pdc, r.pac]
            np.testing.assert_allclose([b[n][0] for n in names], want, rtol=rel, atol=abs_)


def test_synthetic_curves_equal_reskit() -> None:
    f, rel, abs_ = fixture("reskit-0.5.0", "synthetic_curve")
    for (rated, rotor, cut_out), g in f.groupby(["rated_w", "rotor_diameter_m", "cut_out"]):
        curve = wind.PowerCurve.synthetic(rated, rotor, cut_out_m_s=cut_out)
        np.testing.assert_allclose(curve.power(g["wind_speed"]), g["power"], rtol=rel, atol=abs_)


def test_dirint_equals_pvlib() -> None:
    f, _, abs_ = fixture(PVLIB, "dirint")
    # The sun carries the pressure of the site's altitude: compare the sea-level rows, to the
    # 1.2e-8 by which pvlib's alt2pres misses 101,325 Pa at 0 m.
    f = f[f["pressure"] == 101_325.0]
    hour = pd.Timedelta("1h")
    for r in f.itertuples():
        t = pd.Timestamp("2026-06-21 12:00", tz="UTC")
        sun = rn.sun.from_angles(
            rn.Site(0, 0, 0),
            [t - hour, t, t + hour],
            apparent_zenith_deg=[r.zenith_before, r.zenith, r.zenith_after],
            azimuth_deg=180.0,
            dni_extra_w_m2=r.dni_extra,
        )
        ghi = [r.ghi_before, r.ghi, r.ghi_after]
        for neighbours, want in ((True, r.dni), (False, r.dni_pointwise)):
            got = irradiance.dirint(ghi, sun, neighbours=neighbours).dni[1]
            np.testing.assert_allclose(got, want, rtol=2e-8, atol=abs_)


def test_clear_sky_detection_equals_pvlib_flag_for_flag() -> None:
    f, rel, abs_ = fixture(PVLIB, "clear_sky_detection")
    for _, rows in f.groupby("case"):
        minutes = int(rows["minutes"].iloc[0])
        limits = "jordan_hansen" if rows["jordan_hansen"].iloc[0] == 1 else "reno_hansen"
        found = quality.detect_clear_sky(
            rows["measured"], rows["clear"], resolution=f"{minutes}min", limits=limits
        )
        np.testing.assert_array_equal(found.clear, rows["flag"].to_numpy() == 1)
        np.testing.assert_allclose(found.alpha, rows["alpha"].iloc[0], rtol=rel, atol=abs_)
        assert found.converged


def test_fit_recovers_pvanalytics_test_plants() -> None:
    f, _, _ = fixture("pvanalytics-0.2.2", "orientation_fit")
    for _, rows in f.groupby("case"):
        r0 = rows.iloc[0]
        site = rn.Site(r0["lat"], r0["lon"], r0["altitude_m"])
        guess = pv.Array(rn.Surface(30, 180), 1_000, gamma_pdc=r0["gamma_pdc"])
        plant = pv.System(guess, pv.Inverter(r0["pac0"], r0["eta"]))
        sun = rn.sun.position(site, utc(rows["unixtime"]))
        fit = plant.fit(
            sun,
            ac_w=rows["ac"],
            ghi=rows["ghi"],
            dni=rows["dni"],
            dhi=rows["dhi"],
            t_air_c=rows["t_air"],
            wind_m_s=rows["wind"],
        )
        assert abs(fit.surface.tilt_deg - r0["tilt"]) <= 0.1
        assert abs(fit.surface.azimuth_deg - r0["azimuth"]) <= 0.1
        assert abs(fit.p_dc0_w / r0["pdc0"] - 1) < 1e-3
        assert abs(fit.surface.tilt_deg - r0["tilt"]) <= abs(r0["pva_tilt"] - r0["tilt"])


def test_elementwise_models_equal_their_references() -> None:
    t, rel, abs_ = fixture(PVLIB, "temperature")
    np.testing.assert_allclose(
        pv.faiman(t["poa_global"], t["temp_air"], t["wind_speed"]), t["faiman"], rtol=rel, atol=abs_
    )
    np.testing.assert_allclose(
        pv.ross(t["poa_global"], t["temp_air"], t["noct"]), t["ross"], rtol=rel, atol=abs_
    )
    i, rel, abs_ = fixture(PVLIB, "iam")
    np.testing.assert_allclose(
        pv.iam_physical(i["aoi"], i["n"], i["K"], i["L"]), i["physical"], rtol=rel, atol=abs_
    )
    np.testing.assert_allclose(
        pv.iam_martin_ruiz(i["aoi"], i["a_r"]), i["martin_ruiz"], rtol=rel, atol=abs_
    )
    d, rel, abs_ = fixture(PVLIB, "pvwatts_dc")
    got = pv.pvwatts_dc(d["effective_irradiance"], d["temp_cell"], d["pdc0"], d["gamma_pdc"])
    np.testing.assert_allclose(got, d["pdc"], rtol=rel, atol=abs_)
    a, rel, abs_ = fixture("openoa-3.3.1", "air_density")
    got = atmosphere.air_density(a["temp_air"], a["pressure"], a["relative_humidity"])
    np.testing.assert_allclose(got, a["density"], rtol=rel, atol=abs_)


def test_wind_at_height_equals_windpowerlib() -> None:
    h, rel, abs_ = fixture("windpowerlib-0.2.2", "height")
    log, power = h[h["profile"] == 0], h[h["profile"] == 1]
    got = wind.speed_at_height(
        log["wind_speed"],
        log["from_height"],
        log["to_height"],
        roughness_m=log["roughness"],
        obstacle_height_m=log["obstacle_height"],
    )
    np.testing.assert_allclose(got, log["speed"], rtol=rel, atol=abs_)
    got = wind.speed_at_height(
        power["wind_speed"], power["from_height"], power["to_height"], exponent=power["exponent"]
    )
    np.testing.assert_allclose(got, power["speed"], rtol=rel, atol=abs_)


BSRN = "bsrn-0.2.1"


def bsrn_sun(unix: object, zenith: object, bni_extra: object, lon: float = 0.0) -> rn.SolarPosition:
    """bsrn's geometric zenith and E0n through `sun.from_angles`, as the crate's tests do."""
    return rn.sun.from_angles(
        rn.Site(0.0, lon),
        utc(unix),
        apparent_zenith_deg=zenith,
        zenith_deg=zenith,
        azimuth_deg=180.0,
        dni_extra_w_m2=bni_extra,
    )


def test_rest2_equals_bsrn() -> None:
    f, rel, abs_ = fixture(BSRN, "rest2")
    sun = bsrn_sun(np.zeros(len(f)), f["zenith"], f["bni_extra"])
    c = irradiance.clear_sky_rest2(
        sun,
        pressure_pa=f["pressure_hpa"] * 100,
        albedo=f["albedo"],
        angstrom_alpha=f["alpha"],
        angstrom_beta=f["beta"],
        ozone_atm_cm=f["ozone"],
        precipitable_water_cm=f["water"],
        no2_atm_cm=f["no2"],
    )
    known = f["zenith"].notna().to_numpy()  # bsrn reads an unknown zenith as night; NaN here
    assert np.isnan(c.ghi[~known]).all()
    for got, col in ((c.ghi, "ghi"), (c.dni, "bni"), (c.dhi, "dhi")):
        want = f[col].to_numpy()[known]
        np.testing.assert_allclose(got[known], want, rtol=rel, atol=abs_)


def test_yang4_equals_bsrn() -> None:
    f, rel, abs_ = fixture(BSRN, "yang4")
    compared = 0
    for lon, rows in f.groupby("lon", sort=False):
        sun = bsrn_sun(rows["unix"], rows["zenith"], rows["bni_extra"], lon)
        hours = rows.drop_duplicates("hour_end")
        mid = bsrn_sun(hours["mid_unix"], hours["mid_zenith"], hours["mid_bni_extra"], lon)
        c = irradiance.yang4(rows["ghi"], rows["ghi_clear"], sun, mid_hour=mid)
        day = (rows["zenith"] < 90).to_numpy()  # night: bsrn gives DHI = GHI, renewables 0
        np.testing.assert_allclose(c.dhi[day], rows["dhi"][day], rtol=rel, atol=abs_)
        np.testing.assert_allclose(c.dni[day], rows["bni"][day], rtol=rel, atol=abs_)
        compared += int(day.sum())
    assert compared == 4_685


def test_quality_control_equals_bsrn_flag_for_flag() -> None:
    f, _, _ = fixture(BSRN, "quality")
    sun = bsrn_sun(np.zeros(len(f)), f["zenith"], f["bni_extra"])
    report = quality.check(f["ghi"], f["bni"], f["dhi"], sun)
    for level, col in ((report.ghi, "ghi"), (report.dni, "bni"), (report.dhi, "dhi")):
        possible = (level == quality.Level.PLAUSIBLE) | (level == quality.Level.EXTREMELY_RARE)
        np.testing.assert_array_equal(possible, f[f"{col}_ppl"] == 1)
        np.testing.assert_array_equal(level == quality.Level.PLAUSIBLE, f[f"{col}_erl"] == 1)
    np.testing.assert_array_equal(report.closure, f["closure"] == 1)
    np.testing.assert_array_equal(report.diffuse_ratio, f["diffuse_ratio"] == 1)


def test_functions_of_time_equal_their_references() -> None:
    a, rel, abs_ = fixture(BSRN, "apparent_solar_time")
    for lon, rows in a.groupby("lon"):
        got = rn.sun.solar_time_h(utc(rows["unix"]), lon)
        np.testing.assert_allclose(got, rows["ast"], rtol=rel, atol=abs_)
    e, rel, abs_ = fixture(PVLIB, "extraterrestrial")
    got = rn.sun.extraterrestrial(utc(e["unixtime"]))
    np.testing.assert_allclose(got, e["dni_extra"], rtol=rel, atol=abs_)
    d, rel, abs_ = fixture(PVLIB, "delta_t")
    d = d[(d["year"] > 1678) & (d["year"] < 2262)]  # datetime64[ns]
    times = pd.to_datetime({"year": d["year"], "month": d["month"], "day": 15}, utc=True)
    np.testing.assert_allclose(rn.sun.delta_t(times), d["delta_t"], rtol=rel, atol=abs_)
    assert len(d) > 10


def test_pvwatts_dc_marion_equals_pvlib() -> None:
    d, rel, abs_ = fixture(PVLIB, "pvwatts_dc")
    args = (d["effective_irradiance"], d["temp_cell"], d["pdc0"], d["gamma_pdc"])
    for capped, col in ((False, "pdc_marion"), (True, "pdc_marion_capped")):
        got = pv.pvwatts_dc_marion(*args, k=0.01, cap_adjustment=capped)
        np.testing.assert_allclose(got, d[col], rtol=rel, atol=abs_)
