//! Host for capability-limited wasm image filter plugins.

pub mod error;
pub mod image;
pub mod manifest;
pub mod plugin;
pub mod policy;
mod sandbox;
pub mod synth;

pub use error::PluginError;
pub use manifest::Manifest;
pub use plugin::Plugin;
pub use policy::{Granted, Policy};
