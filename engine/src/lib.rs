//! The flipbook-score sound engine. It only turns data into data, so the same input always gives
//! the same samples, in WebAssembly and natively.

#[cfg(target_arch = "wasm32")]
mod ffi;
mod render;

pub use render::{render, Audio, Input, Note, RenderError, SAMPLE_RATE};
