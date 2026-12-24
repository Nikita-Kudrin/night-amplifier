//! FITS file writing support for astronomical image storage
//!
//! This module provides functionality to write Frame data to FITS (Flexible Image
//! Transport System) format files, the standard format for astronomical imaging.

use std::path::Path;
use tracing::{debug, error, instrument};

use crate::error::{Result, StackError};
use crate::ffi_safety::catch_ffi_panic;
use crate::frame::{sample_to_u16, Frame};
use fitsio::FitsFile;

mod header;
mod metadata;
mod reader;
mod writers;

pub use metadata::FitsMetadata;
pub use reader::read_frame;

/// How a FITS image stores its colour samples.
///
/// The two 3-channel forms are genuinely different memory layouts, and the axis
/// order is the only thing that distinguishes them — so a reader that collapses
/// them into one path is wrong for one of the two. `write_rgb_fits` emits
/// [`FitsColourLayout::Planar`] (NAXIS3 = 3), which is also the convention for
/// astronomical colour FITS.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FitsColourLayout {
    /// Single channel: mono or an undebayered CFA frame.
    Mono,
    /// NAXIS3 = 3 — channels are the slowest-varying axis, so planes are
    /// contiguous. Matches `Frame`'s own layout, so no reordering is needed.
    Planar,
    /// NAXIS1 = 3 — channels are the fastest-varying axis, i.e. RGBRGB...
    /// Needs de-interleaving into `Frame`'s planes.
    Interleaved,
}

/// Geometry and colour layout of a FITS image HDU.
#[derive(Debug, Clone, Copy)]
pub struct FitsShape {
    pub width: usize,
    pub height: usize,
    pub channels: usize,
    pub layout: FitsColourLayout,
}

/// Interprets a `fitsio` HDU shape, which is in C order (`[NAXISn, ..., NAXIS1]`).
///
/// Returns `None` for shapes this codebase does not handle, so callers can raise
/// their own domain error.
pub fn interpret_shape(shape: &[usize]) -> Option<FitsShape> {
    match shape {
        // 2D: [height, width]
        [h, w] => Some(FitsShape {
            width: *w,
            height: *h,
            channels: 1,
            layout: FitsColourLayout::Mono,
        }),
        // NAXIS3 = 3 -> [3, height, width]. Checked first because it is what this
        // application writes; a cube whose height happens to be 3 is vanishingly
        // rare next to that.
        [c, h, w] if *c == 3 => Some(FitsShape {
            width: *w,
            height: *h,
            channels: 3,
            layout: FitsColourLayout::Planar,
        }),
        // NAXIS1 = 3 -> [height, width, 3]
        [h, w, c] if *c == 3 => Some(FitsShape {
            width: *w,
            height: *h,
            channels: 3,
            layout: FitsColourLayout::Interleaved,
        }),
        _ => None,
    }
}

use writers::{write_fits_raw, write_fits_u16_primary, write_mono_fits, write_rgb_fits};

/// Write a Frame to a FITS file
#[instrument(skip(frame, metadata), fields(
    path = %path.as_ref().display(),
    resolution = %format!("{}x{}x{}", frame.width(), frame.height(), frame.channels()),
    format = "f32"
))]
pub fn write_fits(
    frame: &Frame,
    path: impl AsRef<Path>,
    metadata: Option<&FitsMetadata>,
) -> Result<()> {
    let path = path.as_ref();

    if path.exists() {
        std::fs::remove_file(path).map_err(|e| StackError::ArithmeticError {
            message: format!("Failed to remove existing file: {}", e),
        })?;
    }

    debug!(path = ?path, width = frame.width(), height = frame.height(), channels = frame.channels(), "Writing FITS file");

    let path_buf = path.to_path_buf();
    let mut fptr = catch_ffi_panic("cfitsio::create", || FitsFile::create(&path_buf).open())
        .map_err(StackError::from)?
        .map_err(|e| {
            error!(error = %e, "Failed to create FITS file");
            StackError::ArithmeticError {
                message: format!("Failed to create FITS file: {}", e),
            }
        })?;

    if frame.channels() == 1 {
        write_mono_fits(&mut fptr, frame, metadata)?;
    } else {
        write_rgb_fits(&mut fptr, frame, metadata)?;
    }

    Ok(())
}

/// Write a Frame to a 16-bit FITS file
#[instrument(skip(frame, metadata), fields(
    path = %path.as_ref().display(),
    resolution = %format!("{}x{}x{}", frame.width(), frame.height(), frame.channels()),
    format = "u16"
))]
pub fn write_fits_u16(
    frame: &Frame,
    path: impl AsRef<Path>,
    metadata: Option<&FitsMetadata>,
) -> Result<()> {
    let path = path.as_ref();

    if path.exists() {
        std::fs::remove_file(path).map_err(|e| StackError::ArithmeticError {
            message: format!("Failed to remove existing file: {}", e),
        })?;
    }

    debug!(path = ?path, "Writing 16-bit FITS file to primary HDU");

    let width = frame.width();
    let height = frame.height();
    let channels = frame.channels();

    let data = frame.data();
    let u16_data: Vec<u16> = data
        .iter()
        .map(|&v| sample_to_u16(v))
        .collect();

    write_fits_u16_primary(&u16_data, width, height, channels, path, metadata)
}

/// Write a raw captured frame directly to FITS
#[instrument(skip(frame, metadata), fields(
    path = %path.as_ref().display(),
    resolution = %format!("{}x{}", frame.width, frame.height),
    format = "raw"
))]
pub fn write_fits_from_raw(
    frame: &crate::camera::RawFrame,
    path: impl AsRef<Path>,
    metadata: Option<&FitsMetadata>,
) -> Result<()> {
    let path = path.as_ref();

    if path.exists() {
        std::fs::remove_file(path).map_err(|e| StackError::ArithmeticError {
            message: format!("Failed to remove existing file: {}", e),
        })?;
    }

    debug!(path = ?path, "Writing FITS file from raw buffer");
    write_fits_raw(frame, path, metadata)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_write_mono_fits() {
        let frame = Frame::filled(100, 100, 1, 0.5).unwrap();
        let temp_dir = std::env::temp_dir();
        let path = temp_dir.join("test_mono.fits");

        let meta = FitsMetadata::new()
            .with_exposure_us(1_000_000)
            .with_gain(50);

        let result = write_fits(&frame, &path, Some(&meta));
        assert!(result.is_ok(), "Failed to write mono FITS: {:?}", result);
        assert!(path.exists());

        std::fs::remove_file(&path).ok();
    }

    #[test]
    fn test_write_rgb_fits() {
        let frame = Frame::filled(100, 100, 3, 0.5).unwrap();
        let temp_dir = std::env::temp_dir();
        let path = temp_dir.join("test_rgb.fits");

        let result = write_fits(&frame, &path, None);
        assert!(result.is_ok(), "Failed to write RGB FITS: {:?}", result);
        assert!(path.exists());

        std::fs::remove_file(&path).ok();
    }

    #[test]
    fn test_write_fits_u16() {
        let frame = Frame::filled(100, 100, 1, 0.5).unwrap();
        let temp_dir = std::env::temp_dir();
        let path = temp_dir.join("test_u16.fits");

        let result = write_fits_u16(&frame, &path, None);
        assert!(result.is_ok(), "Failed to write u16 FITS: {:?}", result);
        assert!(path.exists());

        std::fs::remove_file(&path).ok();
    }

    /// Everything the session knows about a picture.
    fn full_metadata() -> FitsMetadata {
        let mut metadata = FitsMetadata::new()
            .with_exposure_us(2_500_000)
            .with_gain(150)
            .with_offset(20)
            .with_camera("Player One's Ares-C")
            .with_date_obs("2024-01-15T22:30:00.000")
            .with_frame_number(42)
            .with_stacked_frames(100)
            .with_cfa_pattern(crate::CfaPattern::Gbrg)
            .with_binning(2)
            .with_temperature(-9.5)
            .with_set_temp(-10.0)
            .with_subframe_origin(24, 8);
        metadata.object = Some("M 31".into());
        metadata
    }

    /// Reads every card back as text, through cfitsio, from the HDU the image is in.
    fn cards_in(path: &Path) -> Vec<(String, String)> {
        let mut file = FitsFile::open(path).unwrap();
        let index = file.num_hdus().unwrap() - 1;
        let hdu = file.hdu(index).unwrap();
        full_metadata()
            .cards()
            .iter()
            .filter_map(|card| {
                let value = match card.value {
                    header::CardValue::Real(_) => hdu.read_key::<f64>(&mut file, card.keyword).ok()?.to_string(),
                    header::CardValue::Int(_) => hdu.read_key::<i64>(&mut file, card.keyword).ok()?.to_string(),
                    header::CardValue::Text(_) => hdu.read_key::<String>(&mut file, card.keyword).ok()?,
                };
                Some((card.keyword.to_string(), value))
            })
            .collect()
    }

    /// The three writers carry the same cards. The raw one, which every saved sub goes
    /// through, once wrote exposure, gain, camera and software and nothing else.
    #[test]
    fn every_writer_carries_everything_the_session_knows() {
        use crate::camera::{ImageFormat, RawFrame};
        let dir = tempfile::tempdir().unwrap();
        let metadata = full_metadata();
        let frame = Frame::filled(16, 8, 1, 0.5).unwrap();
        let raw = |format, samples: usize| RawFrame { data: vec![7u8; samples].into(), width: 16, height: 8, format };

        let expected: Vec<(String, String)> = [
            ("EXPTIME", "2.5"), ("EXPOSURE", "2.5"), ("GAIN", "150"), ("OFFSET", "20"),
            ("INSTRUME", "Player One's Ares-C"), ("OBJECT", "M 31"), ("DATE-OBS", "2024-01-15T22:30:00.000"),
            ("FRAMENUM", "42"), ("NCOMBINE", "100"), ("SOFTWARE", "Night Amplifier"), ("BAYERPAT", "GBRG"),
            ("ROWORDER", "TOP-DOWN"), ("XBINNING", "2"), ("YBINNING", "2"), ("CCD-TEMP", "-9.5"),
            ("SET-TEMP", "-10"), ("XORGSUBF", "24"), ("YORGSUBF", "8"),
        ]
        .map(|(keyword, value)| (keyword.to_string(), value.to_string()))
        .into();

        let path = |name: &str| dir.path().join(name);
        write_fits(&frame, path("stack.fits"), Some(&metadata)).unwrap();
        write_fits_u16(&frame, path("u16.fits"), Some(&metadata)).unwrap();
        write_fits_from_raw(&raw(ImageFormat::Raw16, 256), path("raw16.fits"), Some(&metadata)).unwrap();
        write_fits_from_raw(&raw(ImageFormat::Raw8, 128), path("raw8.fits"), Some(&metadata)).unwrap();
        for name in ["stack.fits", "u16.fits", "raw16.fits", "raw8.fits"] {
            assert_eq!(cards_in(&path(name)), expected, "{name}");
        }

        write_fits_from_raw(&raw(ImageFormat::Rgb24, 384), path("rgb.fits"), Some(&metadata)).unwrap();
        let colour = cards_in(&path("rgb.fits"));
        assert!(!colour.iter().any(|(k, _)| k == "BAYERPAT" || k == "ROWORDER"), "no mosaic left: {colour:?}");
        assert_eq!(colour.len(), expected.len() - 2);
    }

    /// What was not measured is left out, never written as a zero a reader would believe.
    #[test]
    fn unknown_metadata_leaves_no_card() {
        let keywords: Vec<_> = FitsMetadata::new().cards().iter().map(|card| card.keyword).collect();
        assert_eq!(keywords, ["SOFTWARE"]);
        assert!(FitsMetadata::default().cards().is_empty());
    }

    /// A cropped stack says where it came from; an uncropped one carries no origin at all,
    /// rather than a (0, 0) that would claim it was cropped.
    #[test]
    fn a_subframe_origin_is_written_only_for_a_crop() {
        let dir = std::env::temp_dir().join(format!("na_fits_origin_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let frame = Frame::filled(16, 8, 3, 0.5).unwrap();
        let read = |path: &std::path::Path| {
            let mut file = FitsFile::open(path).unwrap();
            // The image, and its keywords, sit in the extension `write_fits` creates.
            let hdu = file.hdu(1).unwrap();
            let x = hdu.read_key::<i64>(&mut file, "XORGSUBF").ok();
            let y = hdu.read_key::<i64>(&mut file, "YORGSUBF").ok();
            (x, y)
        };

        let cropped = dir.join("cropped.fits");
        write_fits(&frame, &cropped, Some(&FitsMetadata::new().with_subframe_origin(24, 8))).unwrap();
        assert_eq!(read(&cropped), (Some(24), Some(8)));

        let whole = dir.join("whole.fits");
        write_fits(&frame, &whole, Some(&FitsMetadata::new())).unwrap();
        assert_eq!(read(&whole), (None, None));
        std::fs::remove_dir_all(&dir).ok();
    }
}
