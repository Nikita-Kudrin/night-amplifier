//! In-Memory FITS Decoder

use std::collections::HashMap;

use crate::camera::{ImageFormat, RawFrame};
use crate::indi::error::{IndiError, Result};

pub struct FitsDecoder;

impl FitsDecoder {
    /// Parses a raw FITS buffer (in memory) and returns a RawFrame of the physical values
    /// (`stored × BSCALE + BZERO`), clamped to the frame's unsigned range.
    pub fn parse_fits_buffer(
        buffer: &[u8],
        pool: &mut crate::camera::BufferPool,
    ) -> Result<RawFrame> {
        Self::parse_fits_frame(buffer, pool).map(|(frame, _)| frame)
    }

    /// [`Self::parse_fits_buffer`], with the header the frame came with.
    pub fn parse_fits_frame(
        buffer: &[u8],
        pool: &mut crate::camera::BufferPool,
    ) -> Result<(RawFrame, FitsHeader)> {
        let (header, data_start) = parse_header(buffer)?;
        let header = FitsHeader(header);
        let number = |key: &str| header.number(key);
        let dimension = |key: &str| number(key).filter(|v| *v >= 1.0).map(|v| v as u32);
        // A colour cube read as a mono frame would be its first plane, silently.
        if number("NAXIS").is_some_and(|axes| axes > 2.0) && number("NAXIS3").is_some_and(|planes| planes > 1.0) {
            return Err(invalid("FITS with more than one image plane"));
        }
        let (Some(width), Some(height)) = (dimension("NAXIS1"), dimension("NAXIS2")) else {
            return Err(invalid("Invalid FITS dimensions"));
        };
        let bitpix = number("BITPIX").unwrap_or(8.0) as i32;
        let scaling = Scaling { zero: number("BZERO").unwrap_or(0.0), scale: number("BSCALE").unwrap_or(1.0) };

        let format = match bitpix {
            8 => ImageFormat::Raw8,
            16 => ImageFormat::Raw16,
            _ => return Err(invalid(&format!("Unsupported BITPIX: {bitpix}"))),
        };
        let bytes = (width as usize).checked_mul(height as usize).and_then(|pixels| pixels.checked_mul(bitpix as usize / 8));
        let Some(stored) = bytes.and_then(|bytes| buffer.get(data_start..data_start.checked_add(bytes)?)) else {
            return Err(invalid(&format!("Truncated {bitpix}-bit FITS data")));
        };
        let mut data = pool.get(stored.len());
        if bitpix == 8 {
            scaling.unsigned_8(stored, &mut data);
        } else {
            scaling.unsigned_16(stored, &mut data);
        }
        Ok((RawFrame { data, width, height, format }, header))
    }
}

/// A FITS header's `KEY = value` records, values without their comments or quotes.
#[derive(Debug, Clone, Default)]
pub struct FitsHeader(HashMap<String, String>);

impl FitsHeader {
    pub fn number(&self, key: &str) -> Option<f64> {
        self.0.get(key)?.parse().ok()
    }

    pub fn text(&self, key: &str) -> Option<&str> {
        self.0.get(key).map(String::as_str)
    }
}

fn invalid(message: &str) -> IndiError {
    IndiError::InvalidFrame(message.to_string())
}

/// The header's `KEY = value` records, and where the data starts: 80-byte records in
/// 2880-byte blocks, up to `END`.
fn parse_header(buffer: &[u8]) -> Result<(HashMap<String, String>, usize)> {
    let mut header = HashMap::new();
    for (index, block) in buffer.as_chunks::<2880>().0.iter().enumerate() {
        for record in block.as_chunks::<80>().0 {
            let record = String::from_utf8_lossy(record);
            if record.starts_with("END ") {
                return Ok((header, (index + 1) * 2880));
            }
            let Some((key, value)) = record.split_once('=') else { continue };
            header.insert(key.trim().to_string(), record_value(value));
        }
    }
    Err(invalid("FITS END keyword not found"))
}

/// A record's value without its `/ comment`; a quoted string may hold a `/` itself.
fn record_value(value: &str) -> String {
    let value = value.trim_start();
    if let Some(quoted) = value.strip_prefix('\'') {
        return quoted.split_once('\'').map_or(quoted, |(text, _)| text).trim().to_string();
    }
    value.split_once('/').map_or(value, |(value, _comment)| value).trim().to_string()
}

/// `physical = stored × scale + zero`. libindi writes unsigned 16-bit frames as cfitsio's
/// `TUSHORT`: stored signed, `BZERO = 32768`. Read as plain `u16`, every sample was
/// `value XOR 0x8000` (a dark sky mid-grey, a star past half scale black).
struct Scaling {
    zero: f64,
    scale: f64,
}

impl Scaling {
    fn is(&self, zero: f64) -> bool {
        self.zero == zero && self.scale == 1.0
    }

    /// Big-endian stored samples into little-endian unsigned ones.
    fn unsigned_16(&self, stored: &[u8], out: &mut [u8]) {
        let samples = stored.as_chunks::<2>().0.iter().zip(out.as_chunks_mut::<2>().0);
        if self.is(32768.0) {
            for (stored, out) in samples {
                *out = (u16::from_be_bytes(*stored) ^ 0x8000).to_le_bytes();
            }
            return;
        }
        for (stored, out) in samples {
            let physical = f64::from(i16::from_be_bytes(*stored)) * self.scale + self.zero;
            *out = (physical.round().clamp(0.0, 65535.0) as u16).to_le_bytes();
        }
    }

    /// FITS bytes are unsigned; `BZERO = -128` makes them signed.
    fn unsigned_8(&self, stored: &[u8], out: &mut [u8]) {
        if self.is(0.0) {
            out.copy_from_slice(stored);
            return;
        }
        for (stored, out) in stored.iter().zip(out.iter_mut()) {
            *out = (f64::from(*stored) * self.scale + self.zero).round().clamp(0.0, 255.0) as u8;
        }
    }
}

#[cfg(test)]
#[path = "fits_decoder_tests.rs"]
mod tests;
