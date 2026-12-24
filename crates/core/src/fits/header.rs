//! The cards that describe a picture, and the two ways they reach a file: through cfitsio
//! for the 32-bit stack, as bytes for the 16-bit subs.

use super::metadata::FitsMetadata;
use fitsio::FitsFile;

/// What a card holds.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum CardValue {
    Real(f64),
    Int(i64),
    Text(String),
}

/// One header card.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Card {
    pub keyword: &'static str,
    pub value: CardValue,
    pub comment: &'static str,
}

impl FitsMetadata {
    /// Every card this metadata asks for, for every writer: the raw subs' writers once had
    /// lists of their own, four cards long, and dropped the rest of what the session knew.
    pub(crate) fn cards(&self) -> Vec<Card> {
        let real = |keyword, value: Option<f64>, comment| {
            value.map(|value| Card { keyword, value: CardValue::Real(value), comment })
        };
        let int = |keyword, value: Option<i64>, comment| {
            value.map(|value| Card { keyword, value: CardValue::Int(value), comment })
        };
        let text = |keyword, value: Option<&str>, comment| {
            value.map(|value| Card { keyword, value: CardValue::Text(value.to_string()), comment })
        };
        let bin = self.binning.map(i64::from);
        // A sensor's rows are stored from its top: without saying so a reader may take the
        // file for bottom-up, where the mosaic starts on its other row.
        let row_order = self.cfa_pattern.as_ref().map(|_| "TOP-DOWN");
        [
            real("EXPTIME", self.exposure_s, "exposure time in seconds"),
            real("EXPOSURE", self.exposure_s, "exposure time in seconds"),
            int("GAIN", self.gain.map(i64::from), "gain value"),
            int("OFFSET", self.offset.map(i64::from), "black level offset"),
            text("INSTRUME", self.camera.as_deref(), "camera name"),
            text("OBJECT", self.object.as_deref(), "target name"),
            text("DATE-OBS", self.date_obs.as_deref(), "UTC"),
            int("FRAMENUM", self.frame_number.map(|n| n as i64), "number in the session"),
            int("NCOMBINE", self.stacked_frames.map(|n| n as i64), "subs in the stack"),
            text("SOFTWARE", self.software.as_deref(), "software name"),
            text("BAYERPAT", self.cfa_pattern.as_deref(), "colour filter mosaic"),
            text("ROWORDER", row_order, "order of the rows"),
            int("XBINNING", bin, ""),
            int("YBINNING", bin, ""),
            real("CCD-TEMP", self.temperature, "sensor temperature in C"),
            real("SET-TEMP", self.set_temp_c, "sensor temperature asked for in C"),
            int("XORGSUBF", self.subframe_origin.map(|(x, _)| x as i64), "crop origin"),
            int("YORGSUBF", self.subframe_origin.map(|(_, y)| y as i64), "crop origin"),
        ]
        .into_iter()
        .flatten()
        .collect()
    }
}

/// Write standard FITS headers from metadata
pub(crate) fn write_fits_headers(
    fptr: &mut FitsFile,
    hdu: &fitsio::hdu::FitsHdu,
    metadata: Option<&FitsMetadata>,
) {
    // Always write BSCALE and BZERO for proper interpretation
    hdu.write_key(fptr, "BSCALE", 1.0f64).ok();
    hdu.write_key(fptr, "BZERO", 0.0f64).ok();

    for card in metadata.map(FitsMetadata::cards).unwrap_or_default() {
        match card.value {
            CardValue::Real(value) => hdu.write_key(fptr, card.keyword, value).ok(),
            CardValue::Int(value) => hdu.write_key(fptr, card.keyword, value).ok(),
            CardValue::Text(value) => hdu.write_key(fptr, card.keyword, value.as_str()).ok(),
        };
    }
}

/// The primary header of an integer image, padded to a whole block: 16-bit samples are
/// stored signed, `BZERO` below their value.
pub(crate) fn primary_header(
    bits: u8,
    (width, height, channels): (usize, usize, usize),
    metadata: Option<&FitsMetadata>,
) -> Vec<u8> {
    let mut header = Vec::new();
    write_fits_keyword(&mut header, "SIMPLE", "T", "file conforms to FITS standard");
    write_fits_keyword(&mut header, "BITPIX", &bits.to_string(), "number of bits per data pixel");
    let naxis = if channels == 1 { "2" } else { "3" };
    write_fits_keyword(&mut header, "NAXIS", naxis, "number of array dimensions");
    write_fits_keyword(&mut header, "NAXIS1", &width.to_string(), "width");
    write_fits_keyword(&mut header, "NAXIS2", &height.to_string(), "height");
    if channels > 1 {
        write_fits_keyword(&mut header, "NAXIS3", &channels.to_string(), "color channels");
    }
    if bits == 16 {
        write_fits_keyword(&mut header, "BZERO", "32768", "offset for unsigned 16-bit");
        write_fits_keyword(&mut header, "BSCALE", "1", "scale factor");
    }

    for card in metadata.map(FitsMetadata::cards).unwrap_or_default() {
        match card.value {
            CardValue::Real(value) => write_fits_keyword(&mut header, card.keyword, &format!("{value:.6}"), card.comment),
            CardValue::Int(value) => write_fits_keyword(&mut header, card.keyword, &value.to_string(), card.comment),
            CardValue::Text(value) => write_fits_keyword_string(&mut header, card.keyword, &value, card.comment),
        }
    }

    header.extend_from_slice(b"END");
    header.resize(header.len().next_multiple_of(FITS_BLOCK), b' ');
    header
}

/// FITS files are a whole number of these.
pub(crate) const FITS_BLOCK: usize = 2880;

/// Write a FITS keyword with numeric or boolean value
fn write_fits_keyword(header: &mut Vec<u8>, keyword: &str, value: &str, comment: &str) {
    let mut card = [b' '; 80];

    // Keyword (8 chars, left-justified)
    let keyword_bytes = keyword.as_bytes();
    card[..keyword_bytes.len().min(8)]
        .copy_from_slice(&keyword_bytes[..keyword_bytes.len().min(8)]);

    // "= " at positions 8-9
    card[8] = b'=';
    card[9] = b' ';

    // Value (right-justified in columns 11-30)
    let value_bytes = value.as_bytes();
    let value_start = 30 - value_bytes.len().min(20);
    card[value_start..value_start + value_bytes.len().min(20)]
        .copy_from_slice(&value_bytes[..value_bytes.len().min(20)]);

    // Comment after " / "
    if !comment.is_empty() {
        card[31] = b'/';
        card[32] = b' ';
        let comment_bytes = comment.as_bytes();
        let comment_len = comment_bytes.len().min(80 - 33);
        card[33..33 + comment_len].copy_from_slice(&comment_bytes[..comment_len]);
    }

    header.extend_from_slice(&card);
}

/// Write a FITS keyword with string value (in single quotes)
fn write_fits_keyword_string(
    header: &mut Vec<u8>,
    keyword: &str,
    value: &str,
    comment: &str,
) {
    let mut card = [b' '; 80];

    // Keyword (8 chars, left-justified)
    let keyword_bytes = keyword.as_bytes();
    card[..keyword_bytes.len().min(8)]
        .copy_from_slice(&keyword_bytes[..keyword_bytes.len().min(8)]);

    // "= " at positions 8-9
    card[8] = b'=';
    card[9] = b' ';

    // String value in quotes (starting at position 10), a quote inside it doubled
    card[10] = b'\'';
    let value = value.replace('\'', "''");
    let value_bytes = value.as_bytes();
    let value_len = value_bytes.len().min(68);
    card[11..11 + value_len].copy_from_slice(&value_bytes[..value_len]);
    card[11 + value_len] = b'\'';

    // Comment after " / " if there's room
    let comment_start = 11 + value_len + 2;
    if comment_start < 77 && !comment.is_empty() {
        card[comment_start] = b'/';
        card[comment_start + 1] = b' ';
        let comment_bytes = comment.as_bytes();
        let comment_len = comment_bytes.len().min(80 - comment_start - 2);
        card[comment_start + 2..comment_start + 2 + comment_len]
            .copy_from_slice(&comment_bytes[..comment_len]);
    }

    header.extend_from_slice(&card);
}
