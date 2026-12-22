//! The FITS an INDI driver sends, read into the frame's unsigned samples. libindi writes
//! 16-bit frames as cfitsio's unsigned type: stored signed, `BZERO = 32768`.

use super::*;
use crate::camera::BufferPool;
use crate::fits::write_fits_from_raw;

/// A FITS file of these header records (`END` added) and these big-endian data bytes.
fn fits(records: &[&str], data: &[u8]) -> Vec<u8> {
    let header: String = records.iter().chain(&["END"]).map(|record| format!("{record:<80}")).collect();
    let mut fits = format!("{header:<2880}").into_bytes();
    fits.extend_from_slice(data);
    fits.resize(fits.len().div_ceil(2880) * 2880, 0);
    fits
}

fn header_16(width: usize, height: usize, scaling: &[&'static str]) -> Vec<String> {
    let mut records = vec![
        "SIMPLE  =                    T".to_string(),
        "BITPIX  =                   16".to_string(),
        "NAXIS   =                    2".to_string(),
        format!("NAXIS1  = {width:>20}"),
        format!("NAXIS2  = {height:>20}"),
    ];
    records.extend(scaling.iter().map(|record| record.to_string()));
    records
}

fn signed_be(values: &[i16]) -> Vec<u8> {
    values.iter().flat_map(|value| value.to_be_bytes()).collect()
}

fn decode(fits: &[u8]) -> Result<RawFrame> {
    FitsDecoder::parse_fits_buffer(fits, &mut BufferPool::new())
}

fn samples_16(frame: &RawFrame) -> Vec<u16> {
    frame.data.as_chunks::<2>().0.iter().map(|pair| u16::from_le_bytes(*pair)).collect()
}

const LIBINDI: [&str; 2] = ["BZERO   =                32768 / offset data range to that of unsigned short", "BSCALE  =                    1 / default scaling factor"];

/// Read as plain `u16`, every sample was `value XOR 0x8000`: a dark sky read mid-grey and
/// a star past half scale went black.
#[test]
fn a_libindi_16_bit_frame_reads_as_its_unsigned_values() {
    let unsigned = [0u16, 10, 32767, 32768, 65535, 1000];
    let stored: Vec<i16> = unsigned.iter().map(|&v| (i32::from(v) - 32768) as i16).collect();
    let records = header_16(3, 2, &LIBINDI);
    let records: Vec<&str> = records.iter().map(String::as_str).collect();

    let frame = decode(&fits(&records, &signed_be(&stored))).unwrap();
    assert_eq!((frame.width, frame.height, frame.format), (3, 2, ImageFormat::Raw16));
    assert_eq!(samples_16(&frame), unsigned);
}

/// Without `BZERO` the samples are signed values: a negative one is below the sensor's zero.
#[test]
fn a_signed_16_bit_frame_without_bzero_clamps_below_zero() {
    let records = header_16(4, 1, &[]);
    let records: Vec<&str> = records.iter().map(String::as_str).collect();

    let frame = decode(&fits(&records, &signed_be(&[-5, 0, 7, 32767]))).unwrap();
    assert_eq!(samples_16(&frame), [0, 0, 7, 32767]);
}

#[test]
fn a_scaled_frame_applies_bscale_then_bzero_within_range() {
    let records = header_16(4, 1, &["BZERO   =                  100", "BSCALE  =                    2"]);
    let records: Vec<&str> = records.iter().map(String::as_str).collect();

    let frame = decode(&fits(&records, &signed_be(&[0, 10, -100, 32767]))).unwrap();
    assert_eq!(samples_16(&frame), [100, 120, 0, 65535], "x*2+100, clamped to u16");
}

#[test]
fn an_8_bit_frame_is_unsigned_unless_scaled() {
    let plain = ["SIMPLE  =                    T", "BITPIX  =                    8", "NAXIS   =                    2", "NAXIS1  =                    3", "NAXIS2  =                    1"];
    let frame = decode(&fits(&plain, &[0, 128, 255])).unwrap();
    assert_eq!((frame.format, &frame.data[..]), (ImageFormat::Raw8, &[0u8, 128, 255][..]));

    let signed: Vec<&str> = plain.iter().copied().chain(["BZERO   =                 -128"]).collect();
    let frame = decode(&fits(&signed, &[0, 128, 255])).unwrap();
    assert_eq!(&frame.data[..], &[0, 0, 127], "signed bytes, clamped below zero");
}

/// What we save as raw FITS reads back as it was captured: our writer and the drivers
/// agree on the encoding.
#[test]
fn a_frame_our_fits_writer_saved_reads_back_unchanged() {
    let unsigned: Vec<u16> = vec![0, 1, 9, 32767, 32768, 40000, 65534, 65535];
    let mut data = BufferPool::new().get(unsigned.len() * 2);
    for (pair, value) in data.as_chunks_mut::<2>().0.iter_mut().zip(&unsigned) {
        *pair = value.to_le_bytes();
    }
    let raw = RawFrame { data, width: 4, height: 2, format: ImageFormat::Raw16 };
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("frame.fits");
    write_fits_from_raw(&raw, &path, None).unwrap();

    let frame = decode(&std::fs::read(&path).unwrap()).unwrap();
    assert_eq!((frame.width, frame.height), (4, 2));
    assert_eq!(samples_16(&frame), unsigned);
}

#[test]
fn malformed_frames_are_invalid_frames() {
    let records = header_16(4, 4, &LIBINDI);
    let records: Vec<&str> = records.iter().map(String::as_str).collect();
    let mut truncated = fits(&records, &[0; 8]);
    truncated.truncate(2880 + 8);
    let mut no_end = truncated.clone();
    no_end.truncate(2880);
    no_end[..2880].fill(b' ');
    let float = fits(&["SIMPLE  =                    T", "BITPIX  =                  -32", "NAXIS   =                    2", "NAXIS1  =                    1", "NAXIS2  =                    1"], &[0; 4]);

    let huge = fits(&["SIMPLE  =                    T", "BITPIX  =                   16", "NAXIS   =                    2", "NAXIS1  =           4294967295", "NAXIS2  =           4294967295"], &[]);

    for (fits, expected) in [(truncated, "Truncated"), (no_end, "END"), (float, "BITPIX"), (huge, "Truncated")] {
        let error = decode(&fits).unwrap_err();
        assert!(matches!(&error, IndiError::InvalidFrame(m) if m.contains(expected)), "{expected}: {error}");
    }
}

#[test]
fn a_quoted_value_keeps_its_slash_and_loses_its_comment() {
    assert_eq!(record_value(" '2026/12/14T01:02:03' / observation date"), "2026/12/14T01:02:03");
    assert_eq!(record_value("                32768 / offset"), "32768");
    assert_eq!(record_value(" 'RGGB    '           / Bayer color pattern"), "RGGB");
}

/// libindi's header names the exposure and binning: what tells our frame from another's.
#[test]
fn the_header_comes_with_the_frame() {
    let mut records = header_16(2, 1, &["BZERO   =                32768"]);
    records.insert(3, "EXPTIME =         5.000000E-02 / Total Exposure Time (s)".to_string());
    records.insert(3, "FRAME   = 'Light   '           / Frame Type".to_string());
    let records: Vec<&str> = records.iter().map(String::as_str).collect();
    let fits = fits(&records, &signed_be(&[0, 1]));
    let (_, header) = FitsDecoder::parse_fits_frame(&fits, &mut BufferPool::new()).unwrap();
    assert_eq!(header.number("EXPTIME"), Some(0.05));
    assert_eq!(header.text("FRAME"), Some("Light"));
    assert_eq!(header.number("XBINNING"), None);
}

#[test]
fn a_cube_is_refused_rather_than_read_as_its_first_plane() {
    let fits = fits(
        &["SIMPLE  =                    T", "BITPIX  =                    8", "NAXIS   =                    3",
          "NAXIS1  =                    2", "NAXIS2  =                    1", "NAXIS3  =                    3"],
        &[0; 6],
    );
    assert!(matches!(decode(&fits), Err(IndiError::InvalidFrame(_))), "{:?}", decode(&fits).map(|f| f.width));
}
