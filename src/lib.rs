//! redactly: masks personal data before requests reach cloud AI APIs and
//! restores it in the responses.
//!
//! The binary is the main product; the library exposes the pieces so they
//! can be tested on their own.

pub mod audit;
pub mod config;
pub mod detect;
pub mod i18n;
pub mod json;
pub mod mask;
pub mod proxy;
pub mod sse;
