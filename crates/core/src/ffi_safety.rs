//! FFI safety utilities for handling C/C++ library boundaries
//!
//! Rust's safety guarantees end at FFI boundaries. This module provides utilities
//! to defensively handle operations that call into C/C++ libraries (camera SDKs, cfitsio)
//! which may panic, segfault, or otherwise misbehave.

use std::panic::{self, AssertUnwindSafe};
use std::time::Duration;
use tracing::error;

/// Error type for FFI boundary failures
#[derive(Debug, Clone, PartialEq)]
pub enum FfiError {
    /// The FFI call panicked
    Panic(String),
    /// The FFI call returned an unexpected null pointer
    NullPointer(&'static str),
    /// The operation timed out (SDK hung)
    Timeout(Duration),
    /// The FFI library is in an invalid state
    InvalidState(String),
    /// Memory allocation failed in the FFI layer
    AllocationFailed(String),
    /// Buffer overflow or underflow detected
    BufferOverflow { expected: usize, actual: usize },
}

impl std::fmt::Display for FfiError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            FfiError::Panic(msg) => write!(f, "FFI call panicked: {}", msg),
            FfiError::NullPointer(ctx) => write!(f, "Null pointer from FFI: {}", ctx),
            FfiError::Timeout(d) => write!(f, "FFI call timed out after {:?}", d),
            FfiError::InvalidState(msg) => write!(f, "FFI library in invalid state: {}", msg),
            FfiError::AllocationFailed(msg) => write!(f, "FFI allocation failed: {}", msg),
            FfiError::BufferOverflow { expected, actual } => {
                write!(
                    f,
                    "Buffer overflow: expected {} bytes, got {}",
                    expected, actual
                )
            }
        }
    }
}

impl std::error::Error for FfiError {}

/// Result type for FFI operations
pub type FfiResult<T> = Result<T, FfiError>;

/// Execute an FFI-calling closure with panic catching: wraps it in `catch_unwind` so a
/// panic can't unwind across the FFI boundary (UB). Uses `AssertUnwindSafe` to bypass
/// the non-unwind-safe check, so the caller must ensure the closure is actually safe
/// to unwind.
///
/// ```ignore
/// use night_amplifier_core::ffi_safety::catch_ffi_panic;
/// let result = catch_ffi_panic("camera_open", || unsafe_sdk_call());
/// ```
pub fn catch_ffi_panic<T, F>(context: &str, f: F) -> FfiResult<T>
where
    F: FnOnce() -> T,
{
    match panic::catch_unwind(AssertUnwindSafe(f)) {
        Ok(result) => Ok(result),
        Err(panic_info) => {
            let msg = if let Some(s) = panic_info.downcast_ref::<&str>() {
                s.to_string()
            } else if let Some(s) = panic_info.downcast_ref::<String>() {
                s.clone()
            } else {
                "Unknown panic".to_string()
            };
            error!(context = context, error = %msg, "FFI call panicked");
            Err(FfiError::Panic(format!("{}: {}", context, msg)))
        }
    }
}

/// A value for an SDK `long` parameter, refused rather than wrapped when it does not fit. C
/// `long` is 32 bits on Windows, where `as` turned anything past ±2 147 483 647 — an exposure
/// over 35 minutes in µs — into a different, possibly negative, number.
pub fn to_sdk_long<T, V>(name: &str, value: V) -> Result<T, String>
where
    T: TryFrom<V>,
    V: Copy + std::fmt::Display,
{
    T::try_from(value).map_err(|_| format!("{name} {value} does not fit the camera SDK's `long`"))
}

/// An SDK `long` as `i64`: a widening on Windows, where C `long` is 32 bits.
// A no-op on 64-bit Unix, which clippy would flag on the platform CI lints.
#[allow(clippy::useless_conversion)]
pub fn from_sdk_long(value: std::os::raw::c_long) -> i64 {
    i64::from(value)
}

/// A string an SDK wrote into a fixed `char` array, up to its NUL or the array's end: an
/// SDK that fills the whole array leaves no terminator, and `CStr::from_ptr` would read on.
pub fn fixed_c_str(chars: &[std::os::raw::c_char]) -> String {
    let bytes: Vec<u8> = chars.iter().take_while(|&&c| c != 0).map(|c| c.to_ne_bytes()[0]).collect();
    String::from_utf8_lossy(&bytes).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chars(s: &[u8]) -> Vec<std::os::raw::c_char> {
        s.iter().map(|&b| std::os::raw::c_char::from_ne_bytes([b])).collect()
    }

    #[test]
    fn a_fixed_c_str_stops_at_its_nul() {
        assert_eq!(fixed_c_str(&chars(b"ASI2600MC\0junk")), "ASI2600MC");
    }

    #[test]
    fn a_fixed_c_str_without_a_nul_stops_at_the_array_end() {
        assert_eq!(fixed_c_str(&chars(b"FULL")), "FULL");
    }

    /// `i32` stands in for Windows' 32-bit `long`, whatever the host.
    #[test]
    fn a_value_past_a_32_bit_sdk_long_is_refused_not_wrapped() {
        assert!(to_sdk_long::<i32, _>("exposure", 3_000_000_000_i64).is_err());
        assert!(to_sdk_long::<i32, _>("exposure", 3_000_000_000_u64).is_err());
    }

    #[test]
    fn a_value_that_fits_an_sdk_long_passes_unchanged() {
        assert_eq!(to_sdk_long::<i32, _>("gain", 450_i64), Ok(450));
        assert_eq!(to_sdk_long::<i32, _>("target temperature", -20_i64), Ok(-20));
        assert_eq!(
            to_sdk_long::<std::os::raw::c_long, _>("exposure", 2_000_000_000_u64),
            Ok(2_000_000_000)
        );
    }

    #[test]
    fn test_catch_ffi_panic_success() {
        let result = catch_ffi_panic("test", || 42);
        assert_eq!(result, Ok(42));
    }

    #[test]
    fn test_catch_ffi_panic_catches_panic() {
        let result: FfiResult<i32> = catch_ffi_panic("test_panic", || {
            panic!("test panic message");
        });
        assert!(result.is_err());
        match result {
            Err(FfiError::Panic(msg)) => {
                assert!(msg.contains("test_panic"));
                assert!(msg.contains("test panic message"));
            }
            _ => panic!("Expected Panic error"),
        }
    }

    #[test]
    fn test_ffi_error_display() {
        assert_eq!(
            FfiError::Panic("test".into()).to_string(),
            "FFI call panicked: test"
        );
        assert_eq!(
            FfiError::NullPointer("camera").to_string(),
            "Null pointer from FFI: camera"
        );
        assert_eq!(
            FfiError::BufferOverflow {
                expected: 100,
                actual: 50
            }
            .to_string(),
            "Buffer overflow: expected 100 bytes, got 50"
        );
    }
}
