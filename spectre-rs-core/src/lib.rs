//! The Spectre (formerly Master Password) algorithm: site passwords derived from a user name, a
//! secret and a site name, so nothing ever has to be stored.
//!
//! ```
//! use std::num::NonZeroU32;
//!
//! use secstr::SecStr;
//! use spectre_rs_core::{Purpose, ResultType, UserKey};
//!
//! let secret = SecStr::from("banana colored duckling");
//! let user_key = UserKey::derive("Robert Lee Mitchell", &secret)?; // slow; reuse it
//! let site_key = user_key.site_key("spectre.app", Purpose::Authentication, NonZeroU32::MIN)?;
//! assert_eq!(site_key.result(ResultType::Long).unsecure(), "ReqoCenuXonu1?");
//! # Ok::<(), spectre_rs_core::NameTooLong>(())
//! ```

#![forbid(unsafe_code)]

mod algorithm;
pub mod identicon;
mod result_type;

pub use algorithm::{NameTooLong, Purpose, SiteKey, UserKey};
pub use result_type::ResultType;
