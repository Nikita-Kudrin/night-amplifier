//! Where a driver keeps gain and offset: `CCD_GAIN`/`CCD_OFFSET` (the simulator, QHY), or as
//! elements of `CCD_CONTROLS` named after the vendor SDK's controls (ZWO's and Player One's
//! drivers). Only the first held a gain: on the others it was sent where no driver read it,
//! and the range read as the 0-100 default.

use crate::indi::device::IndiDevice;
use crate::indi::xml::DefNumber;

pub(super) struct Control {
    pub property: &'static str,
    pub element: &'static str,
}

pub(super) const GAIN: [Control; 2] =
    [Control { property: "CCD_GAIN", element: "GAIN" }, Control { property: "CCD_CONTROLS", element: "Gain" }];

pub(super) const OFFSET: [Control; 2] =
    [Control { property: "CCD_OFFSET", element: "OFFSET" }, Control { property: "CCD_CONTROLS", element: "Offset" }];

/// The first of `places` the device defines, and its number as last reported.
pub(super) fn find<'a>(device: &'a IndiDevice, places: &'static [Control]) -> Option<(&'static Control, &'a DefNumber)> {
    places.iter().find_map(|place| Some((place, device.get_number(place.property, place.element)?)))
}

/// `value` within the range the driver last reported for it.
pub(super) fn clamped(number: &DefNumber, value: f64) -> f64 {
    if number.max > number.min { value.clamp(number.min, number.max) } else { value }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::indi::client::apply_message;
    use crate::indi::xml::parse_message;

    fn device(xml: &str) -> IndiDevice {
        let mut devices = std::collections::HashMap::new();
        apply_message(&mut devices, &parse_message(xml).unwrap());
        devices.remove("CCD").unwrap()
    }

    #[test]
    fn gain_is_found_in_ccd_gain_or_among_the_sdk_controls() {
        let simulator = device(r#"<defNumberVector device="CCD" name="CCD_GAIN"><defNumber name="GAIN" min="0" max="300" step="10">90</defNumber></defNumberVector>"#);
        let (place, gain) = find(&simulator, &GAIN).unwrap();
        assert_eq!((place.property, gain.max), ("CCD_GAIN", 300.0));

        let zwo = device(r#"<defNumberVector device="CCD" name="CCD_CONTROLS"><defNumber name="Gain" min="0" max="570" step="1">120</defNumber><defNumber name="Offset" min="0" max="80" step="1">8</defNumber></defNumberVector>"#);
        let (place, gain) = find(&zwo, &GAIN).unwrap();
        assert_eq!((place.property, place.element, gain.max), ("CCD_CONTROLS", "Gain", 570.0));
        assert_eq!(find(&zwo, &OFFSET).map(|(_, offset)| offset.max), Some(80.0));
        assert!(find(&simulator, &OFFSET).is_none());
    }

    #[test]
    fn a_value_is_held_to_the_driver_s_range_unless_it_has_none() {
        let number = |min, max| DefNumber { name: "N".into(), label: String::new(), format: String::new(), min, max, step: 1.0, value: 0.0 };
        assert_eq!(clamped(&number(0.0, 6000.0), 999_999.0), 6000.0);
        assert_eq!(clamped(&number(0.0, 6000.0), -5.0), 0.0);
        assert_eq!(clamped(&number(0.0, 0.0), 42.0), 42.0, "a range of 0..0 is no range");
    }
}
