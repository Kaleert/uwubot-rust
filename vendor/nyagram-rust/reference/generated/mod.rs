#![allow(clippy::too_many_arguments)]
//! Typed bindings generated from the pinned official Bot API 10.4 schema.
//! The lightweight runtime DTOs remain available through `api::objects`.
pub mod methods;
pub mod objects;
mod support;
pub use support::*;
