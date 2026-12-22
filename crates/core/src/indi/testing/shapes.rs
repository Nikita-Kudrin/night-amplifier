//! What the fake sends, for `tests/indi_sim/fake_contract_tests.rs` to hold against
//! `indi_simulator_ccd`: a fake that invents a property or a format passes tests a real
//! driver fails (its FITS once lacked the `BZERO` every libindi frame carries).

use super::wire::{definitions, driver_identity, Defines};
use super::FAKE_CCD;
use super::frames::{fits_frame, COMPRESSED_FORMAT, EXPOSURE_FORMAT, STREAM_FORMAT};

/// Every property the fake defines once connected: its identity, the CCD, colour, video.
pub fn connected_definitions() -> String {
    driver_identity(true) + &definitions(&Defines { video: true, cfa: Some("RGGB"), ..Defines::default() })
}

/// What it defines before a client connects it.
pub fn unconnected_definitions() -> String {
    driver_identity(false)
}

/// A cooler report, as `FakeCcd::chatty` sends them.
pub fn temperature_report() -> String {
    format!(
        "<setNumberVector device='{FAKE_CCD}' name='CCD_TEMPERATURE' state='Busy'>\n  \
         <oneNumber name='CCD_TEMPERATURE_VALUE'>\n-10\n  </oneNumber>\n</setNumberVector>\n"
    )
}

/// An exposure's FITS, as sent (base64 aside).
pub fn exposure_fits() -> Vec<u8> {
    fits_frame()
}

/// The BLOB formats it sends: `(exposure, compressed exposure, video frame)`.
pub fn blob_formats() -> (&'static str, &'static str, &'static str) {
    (EXPOSURE_FORMAT, COMPRESSED_FORMAT, STREAM_FORMAT)
}
