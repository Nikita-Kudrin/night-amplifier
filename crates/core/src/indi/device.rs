//! INDI Device

use std::collections::HashMap;

use crate::debayer::CfaPattern;

use crate::indi::xml::{
    DefBlob, DefLight, DefNumber, DefSwitch, DefText, PropertyState, SwitchRule, SwitchState,
};

pub const CONNECTION: &str = "CONNECTION";
pub const DRIVER_INFO: &str = "DRIVER_INFO";
pub const CCD_CFA: &str = "CCD_CFA";
/// `INDI::BaseDevice::CCD_INTERFACE`.
pub const CCD_INTERFACE: u32 = 1 << 1;
/// `INDI::BaseDevice::TELESCOPE_INTERFACE`.
pub const TELESCOPE_INTERFACE: u32 = 1;

#[derive(Debug, Clone)]
pub enum IndiProperty {
    Number {
        state: PropertyState,
        read_only: bool,
        elements: HashMap<String, DefNumber>,
    },
    Switch {
        state: PropertyState,
        rule: SwitchRule,
        read_only: bool,
        elements: HashMap<String, DefSwitch>,
    },
    Text {
        state: PropertyState,
        elements: HashMap<String, DefText>,
    },
    Light {
        state: PropertyState,
        elements: HashMap<String, DefLight>,
    },
    Blob {
        state: PropertyState,
        elements: HashMap<String, DefBlob>,
    },
}

#[derive(Debug, Clone, Default)]
pub struct IndiDevice {
    pub name: String,
    pub properties: HashMap<String, IndiProperty>,
}

impl IndiDevice {
    pub fn new(name: String) -> Self {
        Self {
            name,
            properties: HashMap::new(),
        }
    }

    /// A camera, connected or not: a CCD driver defines `CCD_EXPOSURE` only once its
    /// device is connected, but announces `CCD_INTERFACE` in `DRIVER_INFO` from the start.
    pub fn is_ccd(&self) -> bool {
        self.properties.contains_key("CCD_EXPOSURE")
            || self.driver_interface().is_some_and(|bits| bits & CCD_INTERFACE != 0)
    }

    /// Defines a property every libindi driver defines from the start (`INDI::DefaultDevice`):
    /// the evidence a server probe takes as proof that it is talking to INDI.
    pub fn has_driver_identity(&self) -> bool {
        matches!(self.properties.get(CONNECTION), Some(IndiProperty::Switch { .. }))
            || matches!(self.properties.get(DRIVER_INFO), Some(IndiProperty::Text { .. }))
    }

    /// `DRIVER_INFO.DRIVER_INTERFACE`, the bitmask of what the driver is.
    pub fn driver_interface(&self) -> Option<u32> {
        self.get_text(DRIVER_INFO, "DRIVER_INTERFACE")?.value.trim().parse().ok()
    }

    /// The colour filter a CCD driver names in `CCD_CFA` (libindi defines it, once connected,
    /// for a sensor with a Bayer matrix), shifted by its `CFA_OFFSET_X`/`_Y`. `None` for a
    /// mono sensor, which defines no `CCD_CFA`.
    pub fn cfa_pattern(&self) -> Option<CfaPattern> {
        let pattern = CfaPattern::from_name(&self.get_text(CCD_CFA, "CFA_TYPE")?.value)?;
        let offset = |element| {
            let value = self.get_text(CCD_CFA, element).map(|t| t.value.trim().to_string());
            value.and_then(|v| v.parse::<f64>().ok()).map_or(0, |v| v.max(0.0) as usize)
        };
        Some(pattern.shifted(offset("CFA_OFFSET_X"), offset("CFA_OFFSET_Y")))
    }

    /// `CONNECTION.CONNECT` is on: the driver holds its device open.
    pub fn is_connected(&self) -> bool {
        self.get_switch(CONNECTION, "CONNECT").is_some_and(|s| s.value == SwitchState::On)
    }

    /// A mount, or encoders on one, connected or not: a telescope driver defines
    /// `EQUATORIAL_EOD_COORD` only once connected, but announces itself from the start.
    pub fn is_telescope(&self) -> bool {
        self.properties.contains_key("EQUATORIAL_EOD_COORD")
            || self.driver_interface().is_some_and(|bits| bits & TELESCOPE_INTERFACE != 0)
    }

    pub fn get_number(&self, property_name: &str, element_name: &str) -> Option<&DefNumber> {
        if let Some(IndiProperty::Number { elements, .. }) = self.properties.get(property_name) {
            elements.get(element_name)
        } else {
            None
        }
    }

    pub fn get_switch(&self, property_name: &str, element_name: &str) -> Option<&DefSwitch> {
        if let Some(IndiProperty::Switch { elements, .. }) = self.properties.get(property_name) {
            elements.get(element_name)
        } else {
            None
        }
    }

    pub fn get_text(&self, property_name: &str, element_name: &str) -> Option<&DefText> {
        if let Some(IndiProperty::Text { elements, .. }) = self.properties.get(property_name) {
            elements.get(element_name)
        } else {
            None
        }
    }

    /// A number or switch the driver only reports. It answers nothing to a value sent for one.
    pub fn is_read_only(&self, property_name: &str) -> bool {
        matches!(
            self.properties.get(property_name),
            Some(IndiProperty::Number { read_only: true, .. } | IndiProperty::Switch { read_only: true, .. })
        )
    }

    pub fn get_property_state(&self, property_name: &str) -> Option<PropertyState> {
        self.properties.get(property_name).map(|p| match p {
            IndiProperty::Number { state, .. } => state.clone(),
            IndiProperty::Switch { state, .. } => state.clone(),
            IndiProperty::Text { state, .. } => state.clone(),
            IndiProperty::Light { state, .. } => state.clone(),
            IndiProperty::Blob { state, .. } => state.clone(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::indi::client::apply_message;
    use crate::indi::xml::parse_message;

    /// As `indi_simulator_ccd` and `indi_simulator_telescope` define them before connecting
    /// (captured 2026-12-13): values on lines of their own, interface 22 and 5.
    fn driver(name: &str, interface: u32) -> String {
        format!(
            "<defSwitchVector device=\"{name}\" name=\"CONNECTION\" state=\"Idle\" rule=\"OneOfMany\">\n\
             <defSwitch name=\"CONNECT\" label=\"Connect\">\nOff\n    </defSwitch>\n\
             <defSwitch name=\"DISCONNECT\" label=\"Disconnect\">\nOn\n    </defSwitch>\n</defSwitchVector>\n\
             <defTextVector device=\"{name}\" name=\"DRIVER_INFO\" state=\"Idle\">\n\
             <defText name=\"DRIVER_NAME\" label=\"Name\">\n{name}\n    </defText>\n\
             <defText name=\"DRIVER_INTERFACE\" label=\"Interface\">\n{interface}\n    </defText>\n</defTextVector>"
        )
    }

    fn device(xml: &[&str]) -> IndiDevice {
        let mut devices = HashMap::new();
        for element in xml.iter().flat_map(|x| split(x)) {
            apply_message(&mut devices, &parse_message(&element).unwrap_or_else(|e| panic!("{element}: {e}")));
        }
        assert_eq!(devices.len(), 1);
        devices.into_values().next().unwrap()
    }

    fn split(xml: &str) -> Vec<String> {
        let mut stream = crate::indi::xml_stream::ElementStream::new();
        stream.push(xml.as_bytes());
        stream.drain().into_iter().map(crate::indi::xml_stream::text).collect()
    }

    #[test]
    fn a_driver_announcing_the_ccd_interface_is_a_camera_before_it_connects() {
        let ccd = device(&[&driver("CCD Simulator", 22)]);
        assert!(ccd.is_ccd());
        assert!(ccd.has_driver_identity());
        assert!(!ccd.is_connected());
    }

    #[test]
    fn a_telescope_driver_is_not_a_camera() {
        let mount = device(&[&driver("Telescope Simulator", 5)]);
        assert!(!mount.is_ccd());
        assert!(mount.is_telescope(), "before it connects, by its interface");
        assert!(mount.has_driver_identity());
        assert!(!device(&[&driver("CCD Simulator", 22)]).is_telescope());
    }

    #[test]
    fn a_connected_ccd_without_driver_info_is_still_a_camera() {
        let ccd = device(&[r#"<defNumberVector device="CCD" name="CCD_EXPOSURE" state="Idle"><defNumber name="CCD_EXPOSURE_VALUE" min="0" max="3600" step="1">1</defNumber></defNumberVector>"#]);
        assert!(ccd.is_ccd());
        assert!(!ccd.has_driver_identity(), "CCD_EXPOSURE alone is no proof of a libindi driver");
    }

    fn cfa(kind: &str, x: u32, y: u32) -> String {
        format!(
            "<defTextVector device=\"CCD Simulator\" name=\"CCD_CFA\" state=\"Idle\">\n\
             <defText name=\"CFA_OFFSET_X\">\n{x}\n</defText>\n<defText name=\"CFA_OFFSET_Y\">\n{y}\n</defText>\n\
             <defText name=\"CFA_TYPE\">\n{kind}\n</defText>\n</defTextVector>"
        )
    }

    #[test]
    fn a_colour_sensor_names_its_pattern_in_ccd_cfa() {
        let driver = driver("CCD Simulator", 22);
        assert_eq!(device(&[&driver, &cfa("RGGB", 0, 0)]).cfa_pattern(), Some(CfaPattern::Rggb));
        assert_eq!(device(&[&driver, &cfa("RGGB", 1, 0)]).cfa_pattern(), Some(CfaPattern::Grbg));
        assert_eq!(device(&[&driver, &cfa("GBRG", 0, 1)]).cfa_pattern(), Some(CfaPattern::Rggb));
    }

    #[test]
    fn a_mono_sensor_or_an_unknown_pattern_has_none() {
        let driver = driver("CCD Simulator", 22);
        assert_eq!(device(&[&driver]).cfa_pattern(), None);
        assert_eq!(device(&[&driver, &cfa("", 0, 0)]).cfa_pattern(), None, "drivers leave it empty for mono");
        assert_eq!(device(&[&driver, &cfa("CYGM", 0, 0)]).cfa_pattern(), None);
    }

    #[test]
    fn a_connected_driver_reads_as_connected() {
        let xml = driver("CCD Simulator", 22).replacen("\nOff\n", "\nOn\n", 1).replacen("\nOn\n    </defSwitch>\n</def", "\nOff\n    </defSwitch>\n</def", 1);
        assert!(device(&[&xml]).is_connected());
    }
}
