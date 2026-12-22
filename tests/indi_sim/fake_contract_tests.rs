//! `FakeCcd` held to `indi_simulator_ccd`: every property the fake defines, the simulator
//! defines with the same kind and elements, before and after connecting; its frames carry
//! the simulator's FITS encoding and BLOB formats. Values may differ — those are the fake's
//! script. A refusal (`CONNECTION` in Alert) the simulator cannot be made to give is not
//! checked here.

use std::collections::{BTreeSet, HashMap};
use std::time::Duration;

use night_amplifier::indi::client::{apply_message, IndiEvent};
use night_amplifier::indi::device::{IndiDevice, IndiProperty};
use night_amplifier::indi::testing::{shapes, FAKE_CCD};
use night_amplifier::indi::xml::{parse_message, IndiMessage, PropertyState, SwitchState};
use night_amplifier::indi::xml_stream::{text, ElementStream};

use super::harness::{Driver, IndiSim, READY_WITHIN};
use super::oracle::{fits_bytes, header_value};

const CCD: &str = "CCD Simulator";

/// The device `xml` defines, folded as the client folds what a server sends.
fn device_from(xml: &str) -> IndiDevice {
    let mut stream = ElementStream::new();
    stream.push(xml.as_bytes());
    let mut devices = HashMap::new();
    for element in stream.drain().into_iter().map(text) {
        let message = parse_message(&element).unwrap_or_else(|e| panic!("the fake sent unparsable XML ({e}): {element}"));
        apply_message(&mut devices, &message);
    }
    devices.remove(FAKE_CCD).expect("the fake defines its CCD")
}

fn kind(property: &IndiProperty) -> &'static str {
    match property {
        IndiProperty::Number { .. } => "number",
        IndiProperty::Switch { .. } => "switch",
        IndiProperty::Text { .. } => "text",
        IndiProperty::Light { .. } => "light",
        IndiProperty::Blob { .. } => "BLOB",
    }
}

fn elements(property: &IndiProperty) -> BTreeSet<&str> {
    match property {
        IndiProperty::Number { elements, .. } => elements.keys().map(String::as_str).collect(),
        IndiProperty::Switch { elements, .. } => elements.keys().map(String::as_str).collect(),
        IndiProperty::Text { elements, .. } => elements.keys().map(String::as_str).collect(),
        IndiProperty::Light { elements, .. } => elements.keys().map(String::as_str).collect(),
        IndiProperty::Blob { elements, .. } => elements.keys().map(String::as_str).collect(),
    }
}

/// Every property of `fake` is one of `real`'s, of the same kind, with no element `real`
/// lacks.
fn assert_defined_alike(fake: &IndiDevice, real: &IndiDevice, when: &str) {
    for (name, property) in &fake.properties {
        let Some(defined) = real.properties.get(name) else {
            panic!("{when}: the fake defines {name}, the simulator does not");
        };
        assert_eq!(kind(property), kind(defined), "{when}: {name}");
        let extra: Vec<_> = elements(property).difference(&elements(defined)).copied().collect();
        assert!(extra.is_empty(), "{when}: the fake's {name} has {extra:?}, the simulator's does not");
    }
}

/// Before a client connects it, a libindi CCD defines its identity and nothing of the
/// CCD: the fake's unconnected mode is that, with the same interface bits.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs indiserver (indi-bin)"]
async fn the_fake_s_unconnected_definitions_are_the_simulator_s() {
    let sim = IndiSim::with(&[Driver::Ccd]).await;
    let real = sim.client().await.wait_for(CCD, "defined", READY_WITHIN, |d| d.has_driver_identity()).await;
    let fake = device_from(&shapes::unconnected_definitions());

    assert_defined_alike(&fake, &real, "unconnected");
    for undefined in ["CCD_EXPOSURE", "CCD_INFO", "CCD_CFA"] {
        assert!(!real.properties.contains_key(undefined), "the simulator defines {undefined} unconnected");
    }
    assert_eq!(fake.driver_interface(), real.driver_interface());
    assert_eq!((fake.is_connected(), real.is_connected()), (false, false));
}

/// Connected (in Bayer mode, for `CCD_CFA`), everything the fake defines is the simulator's.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs indiserver (indi-bin)"]
async fn the_fake_s_connected_definitions_are_the_simulator_s() {
    let sim = IndiSim::with(&[Driver::Ccd]).await;
    let client = sim.client().await;
    client.connect_device(CCD).await;
    client.simulate_bayer(CCD).await;
    client.disconnect_device(CCD).await;
    client.connect_device(CCD).await;
    let real = client.wait_for(CCD, "colour", READY_WITHIN, |d| d.properties.contains_key("CCD_CFA")).await;
    let fake = device_from(&shapes::connected_definitions());

    assert_defined_alike(&fake, &real, "connected");
    assert_eq!(fake.cfa_pattern(), real.cfa_pattern());
    assert!(real.is_connected() && real.get_property_state("CONNECTION") == Some(PropertyState::Ok));

    let report = parse_message(shapes::temperature_report().trim()).expect("the fake's report parses");
    let IndiMessage::SetNumberVector(report) = report else { panic!("not a number report: {report:?}") };
    for element in &report.elements {
        let reported = real.get_number(&report.name, &element.name);
        assert!(reported.is_some(), "the fake reports {}.{}, the simulator has no such number", report.name, element.name);
    }
}

/// The fake's FITS is encoded as the simulator's: 16-bit, stored signed, `BZERO = 32768`,
/// rows top-down (our decoder assumes it).
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs indiserver (indi-bin)"]
async fn the_fake_s_fits_is_encoded_as_the_simulator_s() {
    let sim = IndiSim::with(&[Driver::Ccd]).await;
    let client = sim.client().await;
    client.connect_device(CCD).await;
    let real = fits_bytes(&client.capture_blob(CCD, 0.1).await);
    let fake = shapes::exposure_fits();

    for key in ["SIMPLE", "BITPIX", "NAXIS", "BZERO", "BSCALE"] {
        let (ours, theirs) = (header_value(&fake, key), header_value(&real, key));
        assert_eq!(ours.as_deref().map(str::trim), theirs.as_deref().map(str::trim), "{key}");
    }
    assert_eq!(header_value(&real, "ROWORDER").as_deref(), Some("TOP-DOWN"));
}

/// An exposure, an exposure with compression on, and another client's video frame arrive
/// in the formats the fake sends them in.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs indiserver (indi-bin)"]
async fn the_fake_s_blob_formats_are_the_simulator_s() {
    let sim = IndiSim::with(&[Driver::Ccd]).await;
    let client = sim.client().await;
    client.connect_device(CCD).await;
    let (exposure, compressed, stream) = shapes::blob_formats();

    assert_eq!(client.capture_blob(CCD, 0.1).await.format, exposure);
    client.switch_on(CCD, "CCD_COMPRESSION", "INDI_ENABLED").await;
    let compressing = |d: &IndiDevice| d.get_switch("CCD_COMPRESSION", "INDI_ENABLED").is_some_and(|s| s.value == SwitchState::On);
    client.wait_for(CCD, "compressing", READY_WITHIN, compressing).await;
    assert_eq!(client.capture_blob(CCD, 0.1).await.format, compressed);
    client.switch_on(CCD, "CCD_COMPRESSION", "INDI_DISABLED").await;

    let mut blobs = client.raw().watch_blobs(CCD, "CCD1");
    client.switch_on(CCD, "CCD_VIDEO_STREAM", "STREAM_ON").await;
    let frame = blobs.next(Duration::from_secs(10)).await.expect("the server is up").expect("a video frame");
    client.switch_on(CCD, "CCD_VIDEO_STREAM", "STREAM_OFF").await;
    assert_eq!(frame.format, stream);
}

/// A driver says nothing to a value sent for a property it defined read-only, which is why
/// our captures do not send one, and what `FakeCcd::with_a_fixed_region` models.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs indiserver (indi-bin)"]
async fn a_read_only_property_is_never_answered() {
    let sim = IndiSim::with(&[Driver::Ccd]).await;
    let client = sim.client().await;
    client.connect_device(CCD).await;
    let real = client.wait_for(CCD, "sized", READY_WITHIN, |d| d.properties.contains_key("CCD_INFO")).await;
    assert!(real.is_read_only("CCD_INFO") && !real.is_read_only("CCD_FRAME"));

    let mut updates = client.raw().updates();
    client.set_numbers(CCD, "CCD_INFO", &[("CCD_MAX_X", 640.0)]).await;
    let until = tokio::time::Instant::now() + Duration::from_secs(1);
    while let Ok(event) = tokio::time::timeout_at(until, updates.recv()).await {
        if let Ok(IndiEvent::Message(IndiMessage::SetNumberVector(v))) = event {
            assert_ne!(v.name, "CCD_INFO", "answered: {v:?}");
        }
    }
}
