//! What a frame should decode to: cfitsio reading the same FITS bytes (it applies `BZERO`
//! and `BSCALE` by the standard), against our `FitsDecoder`. The simulator's noise is
//! random, so tests compare the two decodings of one BLOB, never fixed values.

use fitsio::hdu::HduInfo;
use night_amplifier::camera::{BufferPool, RawFrame};
use night_amplifier::indi::fits_decoder::FitsDecoder;
use night_amplifier::indi::xml::SetBlob;

pub fn fits_bytes(blob: &SetBlob) -> Vec<u8> {
    assert_eq!(blob.data.len(), blob.size, "the BLOB's bytes are not the size the driver gave");
    blob.data.as_bytes().to_vec()
}

pub fn decode_ours(fits: &[u8]) -> RawFrame {
    FitsDecoder::parse_fits_buffer(fits, &mut BufferPool::new()).expect("our decoder reads the frame")
}

/// `(width, height, samples)` as cfitsio reads them, row by row.
pub fn cfitsio_u16(fits: &[u8]) -> (usize, usize, Vec<u16>) {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let path = dir.path().join("frame.fits");
    std::fs::write(&path, fits).expect("write the frame");
    let mut file = fitsio::FitsFile::open(&path).expect("cfitsio opens the frame");
    let hdu = file.primary_hdu().expect("a primary HDU");
    let HduInfo::ImageInfo { shape, .. } = &hdu.info else { panic!("not an image: {:?}", hdu.info) };
    let (height, width) = (shape[0], shape[1]);
    let samples: Vec<u16> = hdu.read_image(&mut file).expect("cfitsio reads the samples");
    (width, height, samples)
}

pub fn samples_16(frame: &RawFrame) -> Vec<u16> {
    frame.data.as_chunks::<2>().0.iter().map(|pair| u16::from_le_bytes(*pair)).collect()
}

pub fn median(samples: &[u16]) -> u16 {
    let mut sorted = samples.to_vec();
    sorted.sort_unstable();
    sorted[sorted.len() / 2]
}

/// The value of a FITS header keyword, as written.
pub fn header_value(fits: &[u8], key: &str) -> Option<String> {
    fits.as_chunks::<80>().0.iter().take_while(|record| !record.starts_with(b"END ")).find_map(|record| {
        let record = String::from_utf8_lossy(record);
        let (name, value) = record.split_once('=')?;
        (name.trim() == key).then(|| value.split('/').next().unwrap_or("").trim().trim_matches('\'').trim().to_string())
    })
}

/// Asserts our decoding of `fits` is cfitsio's, sample for sample; returns the samples.
pub fn assert_decodes_as_cfitsio(fits: &[u8]) -> Vec<u16> {
    let ours = decode_ours(fits);
    let (width, height, expected) = cfitsio_u16(fits);
    assert_eq!((ours.width as usize, ours.height as usize), (width, height), "frame size");
    let samples = samples_16(&ours);
    let first_difference = samples.iter().zip(&expected).position(|(a, b)| a != b);
    assert!(first_difference.is_none(), "sample {first_difference:?} differs: ours {:?}, cfitsio {:?}",
        first_difference.map(|i| samples[i]), first_difference.map(|i| expected[i]));
    assert_eq!(samples.len(), expected.len());
    samples
}
