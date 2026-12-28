//! The one error type. Constructors of validated values return it, and the functions over
//! measured series when the series do not fit together.

use core::fmt;

/// Why a value was refused. Physics functions never return it: they are infallible.
#[derive(Debug, Clone, Copy, PartialEq)]
#[non_exhaustive]
pub enum Error {
    /// A finite value outside its allowed range.
    OutOfRange {
        /// What the value is, for example `"latitude_deg"`.
        what: &'static str,
        /// The value given.
        value: f64,
        /// The smallest allowed value.
        min: f64,
        /// The largest allowed value.
        max: f64,
    },
    /// NaN or an infinity where a finite number is required.
    NotFinite {
        /// What the value is.
        what: &'static str,
        /// The value given.
        value: f64,
    },
    /// A value in a sequence that must strictly increase, at or below its predecessor.
    NotIncreasing {
        /// What the sequence holds, for example `"power curve speed_m_s"`.
        what: &'static str,
        /// The value given.
        value: f64,
        /// The value before it.
        previous: f64,
    },
    /// A calendar date or time that does not exist, or an instant outside
    /// years −9999 to 9999.
    InvalidDate {
        /// Year as given.
        year: i64,
        /// Month as given.
        month: u32,
        /// Day as given.
        day: u32,
    },
    /// Two series that must have one value per instant have different lengths.
    LengthMismatch {
        /// The series that does not fit, for example `"clear_sky_w_m2"`.
        what: &'static str,
        /// The length it must have: that of the measured series.
        expected: usize,
        /// The length given.
        found: usize,
    },
    /// Something this function has no model for, for example a fit of a tracker.
    Unsupported {
        /// What was given.
        what: &'static str,
    },
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::OutOfRange { what, value, min, max } => {
                write!(f, "{what} = {value} is outside [{min}, {max}]")
            }
            Self::NotFinite { what, value } => write!(f, "{what} = {value} is not a finite number"),
            Self::NotIncreasing { what, value, previous } => {
                write!(f, "{what} = {value} must be above the previous value {previous}")
            }
            Self::InvalidDate { year, month, day } => write!(
                f,
                "{year:04}-{month:02}-{day:02} is not a valid UTC date and time in years -9999 to 9999"
            ),
            Self::LengthMismatch { what, expected, found } => {
                write!(f, "{what} has {found} values, the measured series {expected}")
            }
            Self::Unsupported { what } => write!(f, "{what} is not supported"),
        }
    }
}

impl core::error::Error for Error {}

/// Checks that `value` is finite and in `[min, max]`.
pub(crate) fn check(what: &'static str, value: f64, min: f64, max: f64) -> Result<f64, Error> {
    if !value.is_finite() {
        Err(Error::NotFinite { what, value })
    } else if value < min || value > max {
        Err(Error::OutOfRange { what, value, min, max })
    } else {
        Ok(value)
    }
}
