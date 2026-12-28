#![doc = include_str!("../README.md")]
#![no_std]
#![cfg_attr(docsrs, feature(doc_cfg))]

#[cfg(any(feature = "std", test))]
extern crate std;

#[cfg(not(any(feature = "std", feature = "libm")))]
compile_error!("renewables needs float math: enable the `std` feature (default) or, for no_std, `libm`");

// With both features on, `std` wins and `libm` is linked but unused.
#[cfg(all(feature = "std", feature = "libm"))]
use libm as _;

#[rustfmt::skip]
mod dirint_table;
mod error;
mod math;
mod site;
#[rustfmt::skip]
mod synthetic_curve_table;
mod time;

pub mod atmosphere;
pub mod irradiance;
pub mod pv;
pub mod quality;
pub mod sun;
pub mod wind;

pub use error::Error;
pub use site::{Site, Surface};
pub use time::UtcTime;
