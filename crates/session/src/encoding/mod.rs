//! The wire formats: SA09 lossless RGB8 and SA10 JPEG, framed around the pixels
//! `render::display` produces.

pub mod format;
pub mod jpeg;
pub mod lz4;

#[cfg(any(test, feature = "test-support"))]
pub mod testing;
#[cfg(test)]
pub mod tests;
#[cfg(test)]
mod layout_tests;

pub use format::*;
pub use jpeg::*;
pub use lz4::*;
