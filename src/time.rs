//! [`UtcTime`]: an instant in UTC, independent of any time crate.

use core::fmt;

use crate::Error;

const SECS_PER_DAY: i64 = 86_400;
const NANOS_PER_SEC: i128 = 1_000_000_000;
const YEAR_MIN: i64 = -9_999;
const YEAR_MAX: i64 = 9_999;

/// An instant in UTC: seconds and nanoseconds since 1970-01-01T00:00:00Z.
///
/// Build it from Unix time, from a UTC calendar date, or (behind the `jiff` and `time`
/// features) from those crates' instants with `From`/`into()` (for a
/// `jiff::ZonedDateTime`, take `.timestamp()`). From chrono, which is unmaintained
/// (RUSTSEC-2026-0543), use `UtcTime::from_unix_nanos(dt.timestamp_nanos_opt()?.into())`. Time zones are the
/// caller's crate's business: convert to an instant first, and a local time becomes the
/// same `UtcTime` whatever its offset. Leap seconds are not counted, as in all three crates
/// and in pvlib.
///
/// ```
/// use renewables::UtcTime;
///
/// let t = UtcTime::from_ymd_hms(2026, 6, 21, 11, 0, 0)?;
/// assert_eq!(t.unix_seconds(), 1_782_039_600);
/// assert_eq!(t.to_string(), "2026-06-21T11:00:00Z");
/// // The middle of an hourly interval, for hourly mean weather.
/// let end = UtcTime::from_ymd_hms(2026, 6, 21, 12, 0, 0)?;
/// assert_eq!(t.midpoint(end).to_string(), "2026-06-21T11:30:00Z");
/// # Ok::<(), renewables::Error>(())
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct UtcTime {
    secs: i64,
    nanos: u32,
}

impl UtcTime {
    /// The Unix epoch, 1970-01-01T00:00:00Z.
    pub const UNIX_EPOCH: Self = Self { secs: 0, nanos: 0 };

    /// From whole seconds since the Unix epoch. Every `i64` is accepted.
    #[must_use]
    pub const fn from_unix(secs: i64) -> Self {
        Self { secs, nanos: 0 }
    }

    /// From nanoseconds since the Unix epoch.
    ///
    /// # Errors
    ///
    /// [`Error::OutOfRange`] when the seconds do not fit in an `i64`.
    pub fn from_unix_nanos(nanos: i128) -> Result<Self, Error> {
        let secs = nanos.div_euclid(NANOS_PER_SEC);
        let sub = nanos.rem_euclid(NANOS_PER_SEC);
        match (i64::try_from(secs), u32::try_from(sub)) {
            (Ok(secs), Ok(nanos)) => Ok(Self { secs, nanos }),
            _ => Err(Error::OutOfRange {
                what: "unix nanoseconds",
                // Lossy, for the message only.
                #[allow(clippy::cast_precision_loss)]
                value: nanos as f64,
                min: i64::MIN as f64 * 1e9,
                max: i64::MAX as f64 * 1e9,
            }),
        }
    }

    /// From a calendar date and time in UTC (proleptic Gregorian, years −9999 to 9999).
    ///
    /// # Errors
    ///
    /// [`Error::InvalidDate`] when the date or time does not exist (30 February, hour 24,
    /// second 60) or the year is outside −9999 to 9999.
    pub fn from_ymd_hms(
        year: i32,
        month: u32,
        day: u32,
        hour: u32,
        minute: u32,
        second: u32,
    ) -> Result<Self, Error> {
        let y = i64::from(year);
        let valid = (YEAR_MIN..=YEAR_MAX).contains(&y)
            && (1..=12).contains(&month)
            && day >= 1
            && day <= days_in_month(y, month)
            && hour < 24
            && minute < 60
            && second < 60;
        if !valid {
            return Err(Error::InvalidDate { year: y, month, day });
        }
        let days = days_from_civil(y, month, day);
        let secs = days * SECS_PER_DAY + i64::from(hour * 3600 + minute * 60 + second);
        Ok(Self { secs, nanos: 0 })
    }

    /// Whole seconds since the Unix epoch (floor for instants before it).
    #[must_use]
    pub const fn unix_seconds(self) -> i64 {
        self.secs
    }

    /// Nanoseconds past [`unix_seconds`](Self::unix_seconds), in `0..1_000_000_000`.
    #[must_use]
    pub const fn subsec_nanos(self) -> u32 {
        self.nanos
    }

    /// Nanoseconds since the Unix epoch.
    #[must_use]
    pub const fn unix_nanos(self) -> i128 {
        self.secs as i128 * NANOS_PER_SEC + self.nanos as i128
    }

    /// Seconds since the Unix epoch as a float, as pvlib computes it.
    #[must_use]
    #[allow(clippy::cast_precision_loss)]
    pub fn unix_seconds_f64(self) -> f64 {
        self.secs as f64 + f64::from(self.nanos) * 1e-9
    }

    /// The instant halfway between `self` and `other`, rounded down to the nanosecond.
    /// The order of the arguments does not matter.
    #[must_use]
    pub fn midpoint(self, other: Self) -> Self {
        let sum = self.unix_nanos() + other.unix_nanos();
        // Both halves of an i64-seconds range fit, so this cannot fail.
        let mid = sum.div_euclid(2);
        let secs = mid.div_euclid(NANOS_PER_SEC);
        let nanos = mid.rem_euclid(NANOS_PER_SEC);
        Self {
            secs: i64::try_from(secs).unwrap_or(if secs < 0 { i64::MIN } else { i64::MAX }),
            nanos: u32::try_from(nanos).unwrap_or(0),
        }
    }

    /// The calendar date and time in UTC: `(year, month, day, hour, minute, second)`.
    #[must_use]
    pub fn ymd_hms(self) -> (i64, u32, u32, u32, u32, u32) {
        let days = self.secs.div_euclid(SECS_PER_DAY);
        let rem = self.secs.rem_euclid(SECS_PER_DAY);
        let (y, m, d) = civil_from_days(days);
        // rem < 86_400, so the casts are exact.
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let (h, mi, s) = ((rem / 3600) as u32, (rem % 3600 / 60) as u32, (rem % 60) as u32);
        (y, m, d, h, mi, s)
    }

    /// Day of the year in UTC, 1 to 366.
    #[must_use]
    pub fn day_of_year(self) -> u32 {
        let (y, m, d, ..) = self.ymd_hms();
        let jan1 = days_from_civil(y, 1, 1);
        let doy = days_from_civil(y, m, d) - jan1 + 1;
        // 1..=366
        u32::try_from(doy).unwrap_or(1)
    }

    /// The year and month in UTC, as pvlib's `calculate_deltat` takes them.
    pub(crate) fn year_month(self) -> (i64, u32) {
        let (y, m, ..) = self.ymd_hms();
        (y, m)
    }
}

impl fmt::Display for UtcTime {
    /// ISO 8601 / RFC 3339 in UTC, with fractional seconds only when present.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (y, mo, d, h, mi, s) = self.ymd_hms();
        if y < 0 {
            write!(f, "-{:04}", -y)?;
        } else {
            write!(f, "{y:04}")?;
        }
        write!(f, "-{mo:02}-{d:02}T{h:02}:{mi:02}:{s:02}")?;
        if self.nanos != 0 {
            write!(f, ".{:09}", self.nanos)?;
        }
        f.write_str("Z")
    }
}

fn is_leap(y: i64) -> bool {
    (y % 4 == 0 && y % 100 != 0) || y % 400 == 0
}

fn days_in_month(y: i64, m: u32) -> u32 {
    match m {
        2 if is_leap(y) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

/// Days since 1970-01-01 for a proleptic Gregorian date (Howard Hinnant, `days_from_civil`).
fn days_from_civil(y: i64, m: u32, d: u32) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let m = i64::from(m);
    let mp = if m > 2 { m - 3 } else { m + 9 };
    let doy = (153 * mp + 2) / 5 + i64::from(d) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// The proleptic Gregorian date of a day count since 1970-01-01 (Hinnant, `civil_from_days`).
/// Exact for every `i64` day count that `i64` seconds can produce.
fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    // d in 1..=31 and m in 1..=12 by construction.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    (y, m as u32, d as u32)
}

#[cfg(feature = "jiff")]
impl From<jiff::Timestamp> for UtcTime {
    fn from(t: jiff::Timestamp) -> Self {
        // jiff's range (years −9999 to 9999) always fits.
        Self::from_unix_nanos(t.as_nanosecond()).unwrap_or(Self::UNIX_EPOCH)
    }
}

#[cfg(feature = "time")]
impl From<time::OffsetDateTime> for UtcTime {
    fn from(t: time::OffsetDateTime) -> Self {
        // time's range (years −9999 to 9999, or ±999,999 with large-dates) always fits.
        Self::from_unix_nanos(t.unix_timestamp_nanos()).unwrap_or(Self::UNIX_EPOCH)
    }
}

#[cfg(feature = "time")]
impl From<time::UtcDateTime> for UtcTime {
    fn from(t: time::UtcDateTime) -> Self {
        Self::from_unix_nanos(t.unix_timestamp_nanos()).unwrap_or(Self::UNIX_EPOCH)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::string::ToString;

    #[test]
    fn civil_round_trip() {
        for &(y, m, d) in
            &[(1970, 1, 1), (2000, 2, 29), (2024, 12, 31), (-9999, 1, 1), (9999, 12, 31), (1, 3, 1)]
        {
            let t = UtcTime::from_ymd_hms(y, m, d, 23, 59, 59).unwrap();
            assert_eq!(t.ymd_hms(), (i64::from(y), m, d, 23, 59, 59));
        }
    }

    #[test]
    fn rejects_impossible_dates() {
        assert!(UtcTime::from_ymd_hms(2023, 2, 29, 0, 0, 0).is_err());
        assert!(UtcTime::from_ymd_hms(2024, 4, 31, 0, 0, 0).is_err());
        assert!(UtcTime::from_ymd_hms(2024, 1, 1, 24, 0, 0).is_err());
        assert!(UtcTime::from_ymd_hms(2024, 1, 1, 0, 0, 60).is_err());
        assert!(UtcTime::from_ymd_hms(10_000, 1, 1, 0, 0, 0).is_err());
        assert!(UtcTime::from_ymd_hms(2024, 0, 1, 0, 0, 0).is_err());
    }

    #[test]
    fn day_of_year() {
        assert_eq!(UtcTime::from_ymd_hms(2024, 12, 31, 0, 0, 0).unwrap().day_of_year(), 366);
        assert_eq!(UtcTime::from_ymd_hms(2023, 3, 1, 0, 0, 0).unwrap().day_of_year(), 60);
    }

    #[test]
    fn midpoint_extremes() {
        let a = UtcTime::from_unix(i64::MIN);
        let b = UtcTime::from_unix(i64::MAX);
        assert_eq!(a.midpoint(b), UtcTime { secs: -1, nanos: 500_000_000 });
        assert_eq!(b.midpoint(b), b);
    }

    #[test]
    fn display_and_negative_instants() {
        let t = UtcTime::from_unix_nanos(-1).unwrap();
        assert_eq!((t.unix_seconds(), t.subsec_nanos()), (-1, 999_999_999));
        assert_eq!(t.to_string(), "1969-12-31T23:59:59.999999999Z");
        assert!(UtcTime::from_unix_nanos(i128::MAX).is_err());
    }
}
