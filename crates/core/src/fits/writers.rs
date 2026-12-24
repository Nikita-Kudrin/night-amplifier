use super::header::{primary_header, write_fits_headers, FITS_BLOCK};
use super::metadata::FitsMetadata;
use crate::camera::{ImageFormat, RawFrame};
use crate::error::{Result, StackError};
use crate::ffi_safety::catch_ffi_panic;
use crate::frame::Frame;
use fitsio::images::{ImageDescription, ImageType};
use fitsio::FitsFile;
use std::io::Write;
use std::path::Path;

/// Write a monochrome frame to FITS
pub(crate) fn write_mono_fits(
    fptr: &mut FitsFile,
    frame: &Frame,
    metadata: Option<&FitsMetadata>,
) -> Result<()> {
    let width = frame.width();
    let height = frame.height();

    let description = ImageDescription {
        data_type: ImageType::Float,
        dimensions: &[height, width],
    };

    let hdu = catch_ffi_panic("cfitsio::create_image", || {
        fptr.create_image("".to_string(), &description)
    })
    .map_err(StackError::from)?
    .map_err(|e| StackError::ArithmeticError {
        message: format!("Failed to create FITS image HDU: {}", e),
    })?;

    let data = frame.data();
    catch_ffi_panic("cfitsio::write_image", || hdu.write_image(fptr, data))
        .map_err(StackError::from)?
        .map_err(|e| StackError::ArithmeticError {
            message: format!("Failed to write FITS image data: {}", e),
        })?;

    write_fits_headers(fptr, &hdu, metadata);

    Ok(())
}

/// Write an RGB frame to FITS
pub(crate) fn write_rgb_fits(
    fptr: &mut FitsFile,
    frame: &Frame,
    metadata: Option<&FitsMetadata>,
) -> Result<()> {
    let width = frame.width();
    let height = frame.height();
    let channels = frame.channels();

    let description = ImageDescription {
        data_type: ImageType::Float,
        dimensions: &[channels, height, width],
    };

    let hdu = catch_ffi_panic("cfitsio::create_image", || {
        fptr.create_image("".to_string(), &description)
    })
    .map_err(StackError::from)?
    .map_err(|e| StackError::ArithmeticError {
        message: format!("Failed to create FITS image HDU: {}", e),
    })?;

    let data = frame.data();

    catch_ffi_panic("cfitsio::write_image", || hdu.write_image(fptr, data))
        .map_err(StackError::from)?
        .map_err(|e| StackError::ArithmeticError {
            message: format!("Failed to write FITS image data: {}", e),
        })?;

    write_fits_headers(fptr, &hdu, metadata);

    catch_ffi_panic("cfitsio::write_key", || {
        hdu.write_key(fptr, "CTYPE3", "RGB")
    })
    .map_err(StackError::from)?
    .map_err(|e| StackError::ArithmeticError {
        message: format!("Failed to write FITS header: {}", e),
    })?;

    Ok(())
}

/// Write 16-bit data directly to PRIMARY HDU
pub(crate) fn write_fits_u16_primary(
    data: &[u16],
    width: usize,
    height: usize,
    channels: usize,
    path: &Path,
    metadata: Option<&FitsMetadata>,
) -> Result<()> {
    let header = primary_header(16, (width, height, channels), metadata);
    write_primary(path, &header, signed_big_endian(data.iter().copied()))
}

/// Write raw camera data directly to PRIMARY HDU
pub(crate) fn write_fits_raw(frame: &RawFrame, path: &Path, metadata: Option<&FitsMetadata>) -> Result<()> {
    let channels = if frame.format == ImageFormat::Rgb24 { 3 } else { 1 };
    let bits = if frame.format == ImageFormat::Raw16 { 16 } else { 8 };
    // A driver that demosaics hands over colour: there is no mosaic left to name.
    let demosaiced = metadata.filter(|_| channels == 3).cloned().map(|m| FitsMetadata { cfa_pattern: None, ..m });
    let shape = (frame.width as usize, frame.height as usize, channels);
    let header = primary_header(bits, shape, demosaiced.as_ref().or(metadata));

    let data = frame.data_slice();
    let samples = match bits {
        16 => signed_big_endian(data.as_chunks::<2>().0.iter().map(|&bytes| u16::from_le_bytes(bytes))),
        _ => data.to_vec(),
    };
    write_primary(path, &header, samples)
}

/// Unsigned samples as FITS stores them: signed, 32768 lower, big-endian.
fn signed_big_endian(samples: impl Iterator<Item = u16>) -> Vec<u8> {
    samples.flat_map(|value| ((i32::from(value) - 32768) as i16).to_be_bytes()).collect()
}

fn write_primary(path: &Path, header: &[u8], mut data: Vec<u8>) -> Result<()> {
    data.resize(data.len().next_multiple_of(FITS_BLOCK), 0);
    let failed = |what: &str, e: std::io::Error| StackError::ArithmeticError {
        message: format!("Failed to {what}: {e}"),
    };
    let mut file = std::fs::File::create(path).map_err(|e| failed("create FITS file", e))?;
    file.write_all(header).map_err(|e| failed("write FITS header", e))?;
    file.write_all(&data).map_err(|e| failed("write FITS data", e))
}
