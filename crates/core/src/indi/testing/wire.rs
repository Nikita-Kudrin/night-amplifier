//! The XML [`super::FakeCcd`] reads and writes, worded as libindi words it.

use super::{FAKE_CCD, FAKE_CCD_HEIGHT, FAKE_CCD_WIDTH};

/// What the fake's `definitions` vary by.
#[derive(Default)]
pub(super) struct Defines {
    pub video: bool,
    pub cfa: Option<&'static str>,
    pub controls: bool,
    /// `CCD_INFO` reads 0x0.
    pub unsized_yet: bool,
    /// `CCD_FRAME` is read-only.
    pub fixed_region: bool,
    pub cooled: bool,
}

pub(super) fn attribute<'a>(xml: &'a str, name: &str) -> Option<&'a str> {
    let start = xml.find(&format!("{name}=\""))? + name.len() + 2;
    Some(&xml[start..start + xml[start..].find('"')?])
}

pub(super) fn summary(xml: &str) -> String {
    let tag = xml.trim_start_matches('<').split([' ', '>', '/']).next().unwrap_or("");
    let mut summary = format!("{tag} {}", attribute(xml, "name").unwrap_or(""));
    let switched_on = switches_on(xml).into_iter().next();
    if let Some(on) = switched_on {
        summary.push(' ');
        summary.push_str(on);
    }
    summary.trim_end().to_string()
}

fn switches_on(xml: &str) -> Vec<&str> {
    xml.split("<oneSwitch ")
        .skip(1)
        .filter(|element| element.contains(">On<"))
        .filter_map(|element| attribute(element, "name"))
        .collect()
}

pub(super) fn numbers(xml: &str) -> Vec<(String, f64)> {
    xml.split("<oneNumber ")
        .skip(1)
        .filter_map(|element| {
            let name = attribute(element, "name")?.to_string();
            let value = element.split_once('>')?.1.split('<').next()?.trim().parse().ok()?;
            Some((name, value))
        })
        .collect()
}

/// The `set*Vector` a driver answers a `new*Vector` with, carrying its values.
pub(super) fn set_vector(xml: &str, state: &str, message: Option<&str>) -> String {
    let property = attribute(xml, "name").unwrap_or_default();
    let message = message.map(|m| format!(" message='{m}'")).unwrap_or_default();
    if xml.starts_with("<newSwitchVector") {
        let elements: String = switches_on(xml).iter().map(|on| format!("  <oneSwitch name='{on}'>\nOn\n  </oneSwitch>\n")).collect();
        return format!("<setSwitchVector device='{FAKE_CCD}' name='{property}' state='{state}'{message}>\n{elements}</setSwitchVector>\n");
    }
    let elements: String =
        numbers(xml).iter().map(|(name, value)| format!("  <oneNumber name='{name}'>\n{value}\n  </oneNumber>\n")).collect();
    format!("<setNumberVector device='{FAKE_CCD}' name='{property}' state='{state}'{message}>\n{elements}</setNumberVector>\n")
}

pub(super) fn exposure_state(state: &str, seconds: f64) -> String {
    format!(
        "<setNumberVector device='{FAKE_CCD}' name='CCD_EXPOSURE' state='{state}'>\n  \
         <oneNumber name='CCD_EXPOSURE_VALUE'>\n{seconds}\n  </oneNumber>\n</setNumberVector>\n"
    )
}

/// `CCD_INFO` once a DSLR's driver has read a frame, before it sends it.
pub(super) fn sensor_size() -> String {
    format!(
        "<setNumberVector device='{FAKE_CCD}' name='CCD_INFO' state='Ok'>\n  \
         <oneNumber name='CCD_MAX_X'>\n{FAKE_CCD_WIDTH}\n  </oneNumber>\n  \
         <oneNumber name='CCD_MAX_Y'>\n{FAKE_CCD_HEIGHT}\n  </oneNumber>\n</setNumberVector>\n"
    )
}

pub(super) fn definitions(defines: &Defines) -> String {
    let (width, height) = if defines.unsized_yet { (0, 0) } else { (FAKE_CCD_WIDTH, FAKE_CCD_HEIGHT) };
    let number = |name: &str, value: usize| {
        format!("  <defNumber name='{name}' min='0' max='10000' step='1'>\n{value}\n  </defNumber>\n")
    };
    let ranged = |name: &str, min: usize, max: usize, value: usize| {
        format!("  <defNumber name='{name}' min='{min}' max='{max}' step='1'>\n{value}\n  </defNumber>\n")
    };
    let switches = |property: &str, rule: &str, on: &str, names: &[&str]| -> String {
        let elements: String = names
            .iter()
            .map(|name| format!("  <defSwitch name='{name}'>\n{}\n  </defSwitch>\n", if *name == on { "On" } else { "Off" }))
            .collect();
        format!("<defSwitchVector device='{FAKE_CCD}' name='{property}' state='Idle' rule='{rule}'>\n{elements}</defSwitchVector>\n")
    };
    let numbers = |property: &str, elements: String| {
        format!("<defNumberVector device='{FAKE_CCD}' name='{property}' state='Idle'>\n{elements}</defNumberVector>\n")
    };
    let mut xml = numbers("CCD_EXPOSURE", number("CCD_EXPOSURE_VALUE", 1))
        + &numbers("CCD_INFO", number("CCD_MAX_X", width) + &number("CCD_MAX_Y", height))
        + &numbers("CCD_BINNING", ranged("HOR_BIN", 1, 4, 1) + &ranged("VER_BIN", 1, 4, 1))
        + &numbers(
            "CCD_FRAME",
            ranged("X", 0, FAKE_CCD_WIDTH - 1, 0)
                + &ranged("Y", 0, FAKE_CCD_HEIGHT - 1, 0)
                + &ranged("WIDTH", 1, FAKE_CCD_WIDTH, FAKE_CCD_WIDTH)
                + &ranged("HEIGHT", 1, FAKE_CCD_HEIGHT, FAKE_CCD_HEIGHT),
        )
        + &if defines.controls {
            numbers("CCD_CONTROLS", ranged("Gain", 0, 570, 90) + &ranged("Offset", 0, 80, 8))
        } else {
            numbers("CCD_GAIN", ranged("GAIN", 0, 300, 90)) + &numbers("CCD_OFFSET", ranged("OFFSET", 0, 6000, 0))
        }
        + &switches("CCD_TRANSFER_FORMAT", "OneOfMany", "FORMAT_FITS", &["FORMAT_FITS", "FORMAT_NATIVE"])
        + &switches("CCD_COMPRESSION", "OneOfMany", "INDI_DISABLED", &["INDI_ENABLED", "INDI_DISABLED"])
        + &switches("CCD_FRAME_TYPE", "OneOfMany", "FRAME_LIGHT", &["FRAME_LIGHT", "FRAME_BIAS", "FRAME_DARK", "FRAME_FLAT"])
        + &switches("CCD_ABORT_EXPOSURE", "AtMostOne", "", &["ABORT"]);
    if let Some(cfa) = defines.cfa {
        xml.push_str(&format!(
            "<defTextVector device='{FAKE_CCD}' name='CCD_CFA' state='Idle'>\n  \
             <defText name='CFA_OFFSET_X'>\n0\n  </defText>\n  <defText name='CFA_OFFSET_Y'>\n0\n  </defText>\n  \
             <defText name='CFA_TYPE'>\n{cfa}\n  </defText>\n</defTextVector>\n"
        ));
    }
    if defines.video {
        xml.push_str(&switches("CCD_VIDEO_STREAM", "OneOfMany", "STREAM_OFF", &["STREAM_ON", "STREAM_OFF"]));
    }
    if defines.cooled {
        let sensor = "  <defNumber name='CCD_TEMPERATURE_VALUE' min='-50' max='50' step='0.1'>\n20\n  </defNumber>\n";
        xml.push_str(&numbers("CCD_TEMPERATURE", sensor.to_string()));
        xml.push_str(&switches("CCD_COOLER", "OneOfMany", "COOLER_OFF", &["COOLER_ON", "COOLER_OFF"]));
    }
    if defines.fixed_region {
        let region = "name='CCD_FRAME'";
        xml = xml.replace(region, &format!("{region} perm='ro'"));
    }
    xml
}

/// `CONNECTION` and a CCD's `DRIVER_INFO`, as `indi_simulator_ccd` defines them.
pub(super) fn driver_identity(connected: bool) -> String {
    let (connect, disconnect) = if connected { ("On", "Off") } else { ("Off", "On") };
    format!(
        "<defSwitchVector device='{FAKE_CCD}' name='CONNECTION' state='Idle' rule='OneOfMany'>\n  \
         <defSwitch name='CONNECT'>\n{connect}\n  </defSwitch>\n  \
         <defSwitch name='DISCONNECT'>\n{disconnect}\n  </defSwitch>\n</defSwitchVector>\n\
         <defTextVector device='{FAKE_CCD}' name='DRIVER_INFO' state='Idle'>\n  \
         <defText name='DRIVER_INTERFACE'>\n22\n  </defText>\n</defTextVector>\n"
    )
}

/// A failed `Connect()`: libindi puts `CONNECTION` back off, in Alert, with the reason.
pub(super) fn refusal(reason: &str) -> String {
    format!(
        "<setSwitchVector device='{FAKE_CCD}' name='CONNECTION' state='Alert' message='{reason}'>\n  \
         <oneSwitch name='CONNECT'>\nOff\n  </oneSwitch>\n  \
         <oneSwitch name='DISCONNECT'>\nOn\n  </oneSwitch>\n</setSwitchVector>\n"
    )
}
