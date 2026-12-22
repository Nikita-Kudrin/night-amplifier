//! The frames [`super::FakeCcd`] sends: libindi's 16-bit FITS (`BZERO`, `EXPTIME`,
//! `XBINNING`) and a video stream's raw bytes, as indiserver formats their BLOBs.

use base64::prelude::BASE64_STANDARD;
use base64::Engine;

use super::{FAKE_CCD, FAKE_CCD_HEIGHT, FAKE_CCD_WIDTH};

/// `count` pixels counting up from 1000, the last one past half scale.
pub(super) fn pixels(count: usize) -> Vec<u16> {
    let mut pixels: Vec<u16> = (0..count).map(|i| 1000 + i as u16).collect();
    if let Some(last) = pixels.last_mut() {
        *last = 60000;
    }
    pixels
}

/// The fake's whole-sensor pixels.
pub fn fake_ccd_pixels() -> Vec<u16> {
    pixels(FAKE_CCD_WIDTH * FAKE_CCD_HEIGHT)
}

/// A whole-sensor FITS of the fake's pixels, a one-second exposure.
pub fn fits_frame() -> Vec<u8> {
    fits_frame_of(FAKE_CCD_WIDTH, FAKE_CCD_HEIGHT, 1.0, 1)
}

/// A FITS file encoded as libindi encodes 16-bit frames (cfitsio's unsigned type): stored
/// signed, `BZERO = 32768`, with the exposure and binning it was taken at.
pub(super) fn fits_frame_of(width: usize, height: usize, seconds: f64, bin: usize) -> Vec<u8> {
    let mut header = String::new();
    for record in [
        "SIMPLE  =                    T".to_string(),
        "BITPIX  =                   16 / number of bits per data pixel".to_string(),
        "NAXIS   =                    2 / number of data axes".to_string(),
        format!("NAXIS1  = {width:>20} / length of data axis 1"),
        format!("NAXIS2  = {height:>20} / length of data axis 2"),
        "BZERO   =                32768 / offset data range to that of unsigned short".to_string(),
        "BSCALE  =                    1 / default scaling factor".to_string(),
        format!("EXPTIME = {:>20} / Total Exposure Time (s)", format!("{seconds:.6E}")),
        format!("XBINNING= {bin:>20} / Binning factor in width"),
        format!("YBINNING= {bin:>20} / Binning factor in height"),
        "END".to_string(),
    ] {
        header.push_str(&format!("{record:<80}"));
    }
    let mut fits = format!("{header:<2880}").into_bytes();
    for value in pixels(width * height) {
        fits.extend_from_slice(&((i32::from(value) - 32768) as i16).to_be_bytes());
    }
    fits.resize(fits.len().div_ceil(2880) * 2880, 0);
    fits
}

/// The BLOB formats the fake sends: an exposure, one with `CCD_COMPRESSION` on, a video frame.
pub(super) const EXPOSURE_FORMAT: &str = ".fits";
pub(super) const COMPRESSED_FORMAT: &str = ".fits.fz";
pub(super) const STREAM_FORMAT: &str = ".stream";

/// Formatted as indiserver writes it: single quotes, each value on a line of its own.
pub(super) fn blob_message(format: &str, bytes: &[u8], size: usize) -> String {
    format!(
        "<setBLOBVector device='{FAKE_CCD}' name='CCD1' state='Ok'>\n  <oneBLOB\n    name='CCD1'\n    size='{size}'\n    format='{format}'>\n{}\n  </oneBLOB>\n</setBLOBVector>\n",
        BASE64_STANDARD.encode(bytes)
    )
}

/// A video stream's frame: raw 8-bit pixels, no header.
pub(super) fn stream_frame() -> String {
    let pixels = [0x80; FAKE_CCD_WIDTH * FAKE_CCD_HEIGHT];
    blob_message(STREAM_FORMAT, &pixels, pixels.len())
}
