use tokio::io::AsyncReadExt;
use tokio::net::TcpListener;

use super::*;
use crate::indi::testing::{FakeIndiServer, FakeReply};
use crate::indi::xml::{parse_message, PropertyState, SwitchState};

async fn apply(devices: &Arc<RwLock<HashMap<String, IndiDevice>>>, xml: &str) {
    let msg = parse_message(xml).unwrap_or_else(|e| panic!("{xml}: {e}"));
    apply_message(&mut *devices.write().await, &msg);
}

/// A `set*Vector` moves only elements its `def*Vector` declared, and never creates a device.
#[tokio::test]
async fn a_set_vector_updates_only_what_was_defined() {
    let devices = Arc::new(RwLock::new(HashMap::new()));
    apply(&devices, r#"<defNumberVector device="CCD" name="TEMP" state="Idle"><defNumber name="T" min="-50" max="50" step="1">0</defNumber></defNumberVector>"#).await;
    apply(&devices, r#"<defSwitchVector device="CCD" name="STREAM" state="Idle" rule="OneOfMany"><defSwitch name="ON">Off</defSwitch></defSwitchVector>"#).await;

    apply(&devices, r#"<setNumberVector device="CCD" name="TEMP" state="Busy"><oneNumber name="T">-10</oneNumber><oneNumber name="U">5</oneNumber></setNumberVector>"#).await;
    apply(&devices, r#"<setSwitchVector device="CCD" name="STREAM" state="Ok"><oneSwitch name="ON">On</oneSwitch></setSwitchVector>"#).await;
    apply(&devices, r#"<setSwitchVector device="Mount" name="STREAM" state="Ok"><oneSwitch name="ON">On</oneSwitch></setSwitchVector>"#).await;
    apply(&devices, r#"<setNumberVector device="CCD" name="UNDEFINED" state="Ok"><oneNumber name="T">1</oneNumber></setNumberVector>"#).await;

    let devs = devices.read().await;
    let ccd = &devs["CCD"];
    assert_eq!(ccd.get_number("TEMP", "T").map(|n| n.value), Some(-10.0));
    assert!(ccd.get_number("TEMP", "U").is_none(), "an undeclared element was inserted");
    assert_eq!(ccd.get_property_state("TEMP"), Some(PropertyState::Busy));
    assert_eq!(ccd.get_switch("STREAM", "ON").map(|s| s.value.clone()), Some(SwitchState::On));
    assert!(!ccd.properties.contains_key("UNDEFINED"));
    assert!(!devs.contains_key("Mount"), "a set for an unknown device created it");
}

#[tokio::test]
async fn del_property_removes_one_property_or_the_whole_device() {
    let devices = Arc::new(RwLock::new(HashMap::new()));
    apply(&devices, r#"<defNumberVector device="CCD" name="TEMP" state="Idle"><defNumber name="T" min="-50" max="50" step="1">0</defNumber></defNumberVector>"#).await;
    apply(&devices, r#"<defNumberVector device="CCD" name="GAIN" state="Idle"><defNumber name="G" min="0" max="500" step="1">100</defNumber></defNumberVector>"#).await;

    apply(&devices, r#"<delProperty device="CCD" name="TEMP"/>"#).await;
    apply(&devices, r#"<delProperty device="Mount" name="TEMP"/>"#).await;
    {
        let devs = devices.read().await;
        assert!(!devs["CCD"].properties.contains_key("TEMP"));
        assert!(devs["CCD"].properties.contains_key("GAIN"), "deleting one property took another");
        assert!(!devs.contains_key("Mount"));
    }

    apply(&devices, r#"<delProperty device="CCD"/>"#).await;
    assert!(devices.read().await.is_empty());
}

/// A `set` carrying `min`/`max`/`step` moves the range: libindi's `updateMinMax`, which the
/// simulator sends for `CCD_FRAME` once its sensor is known (defined 0..0 before).
#[tokio::test]
async fn a_set_with_a_range_moves_it_and_one_without_a_state_keeps_it() {
    let devices = Arc::new(RwLock::new(HashMap::new()));
    apply(&devices, r#"<defNumberVector device="CCD" name="CCD_FRAME" state="Idle"><defNumber name="WIDTH" min="0" max="0" step="0">0</defNumber></defNumberVector>"#).await;
    apply(&devices, r#"<setNumberVector device="CCD" name="CCD_FRAME" state="Ok"><oneNumber name="WIDTH" min="1" max="1280" step="1">1280</oneNumber></setNumberVector>"#).await;
    apply(&devices, r#"<setNumberVector device="CCD" name="CCD_FRAME"><oneNumber name="WIDTH">640</oneNumber></setNumberVector>"#).await;

    let devs = devices.read().await;
    let width = devs["CCD"].get_number("CCD_FRAME", "WIDTH").unwrap();
    assert_eq!((width.min, width.max, width.step, width.value), (1.0, 1280.0, 1.0, 640.0));
    assert_eq!(devs["CCD"].get_property_state("CCD_FRAME"), Some(PropertyState::Ok), "a set without a state reset it");
}

async fn listener() -> (TcpListener, u16) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    (listener, port)
}

/// A reset was logged and nothing else: the client read as connected and a capture waited
/// out its stall budget. Now the client is disconnected and its watchers told.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_reset_connection_reads_as_disconnected_and_ends_every_watch() {
    let (listener, port) = listener().await;
    let mut client = IndiClient::new();
    let mut blobs = client.watch_blobs("CCD", "CCD1");
    let mut updates = client.updates();
    client.connect("127.0.0.1", port, Duration::from_secs(1)).await.unwrap();
    let (socket, _) = listener.accept().await.unwrap();
    socket2::SockRef::from(&socket).set_linger(Some(Duration::ZERO)).unwrap(); // close = reset
    drop(socket);

    let watched = blobs.next(Duration::from_secs(5)).await;
    assert!(matches!(watched, Err(IndiError::Disconnected)), "{watched:?}");
    assert!(!client.is_connected().await);
    let event = tokio::time::timeout(Duration::from_secs(1), updates.recv()).await.unwrap();
    assert!(matches!(event, Ok(IndiEvent::Disconnected)), "{event:?}");
}

/// A camera closes through a clone of its client: that closed nothing while the original
/// held the connection, and the server kept sending into it.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn disconnecting_any_clone_closes_the_socket() {
    let (listener, port) = listener().await;
    let mut client = IndiClient::new();
    client.connect("127.0.0.1", port, Duration::from_secs(1)).await.unwrap();
    let (mut socket, _) = listener.accept().await.unwrap();
    let mut buffer = [0u8; 1024];
    assert!(socket.read(&mut buffer).await.unwrap() > 0, "getProperties");

    let mut clone = client.clone();
    clone.disconnect().await;
    let closed = tokio::time::timeout(Duration::from_secs(2), socket.read(&mut buffer)).await;
    assert!(matches!(closed, Ok(Ok(0))), "the server still has the connection: {closed:?}");
    assert!(!client.is_connected().await);
    assert!(matches!(client.set_number("CCD", "X", vec![]).await, Err(IndiError::Disconnected)));
}

/// A close, or the last clone's drop, sends what was queued before it: aborting the writer
/// lost a cooler's switch-off in 195 of 200 closes.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn everything_sent_before_a_close_reaches_the_server() {
    for round in 0..50 {
        let (listener, port) = listener().await;
        let mut client = IndiClient::new();
        client.connect("127.0.0.1", port, Duration::from_secs(1)).await.unwrap();
        let (mut socket, _) = listener.accept().await.unwrap();
        for n in 0..20 {
            client.set_number("CCD", &format!("SETTING_{n}"), vec![("VALUE", 1.0)]).await.unwrap();
        }
        if round % 2 == 0 { client.disconnect().await } else { drop(client) }

        let mut received = String::new();
        let closed = tokio::time::timeout(Duration::from_secs(2), socket.read_to_string(&mut received)).await;
        assert!(matches!(closed, Ok(Ok(_))), "round {round}: the socket stayed open: {closed:?}");
        assert_eq!(received.matches("<newNumberVector").count(), 20, "round {round}");
    }
}

/// `perm` is on the definition only, and an unknown spelling keeps the property.
#[tokio::test]
async fn a_property_defined_read_only_reads_as_one_through_its_updates() {
    let devices = Arc::new(RwLock::new(HashMap::new()));
    for (name, perm) in [("CCD_FRAME", r#"perm="ro""#), ("CCD_GAIN", r#"perm="rw""#), ("ODD", r#"perm="r/w""#), ("BARE", "")] {
        apply(&devices, &format!(r#"<defNumberVector device="CCD" name="{name}" state="Idle" {perm}><defNumber name="N" min="0" max="9" step="1">1</defNumber></defNumberVector>"#)).await;
    }
    apply(&devices, r#"<defSwitchVector device="CCD" name="FIXED" state="Idle" perm="ro" rule="OneOfMany"><defSwitch name="ON">On</defSwitch></defSwitchVector>"#).await;
    apply(&devices, r#"<setNumberVector device="CCD" name="CCD_FRAME" state="Ok"><oneNumber name="N">2</oneNumber></setNumberVector>"#).await;

    let devs = devices.read().await;
    let read_only = ["CCD_FRAME", "CCD_GAIN", "ODD", "BARE", "FIXED", "UNDEFINED"].map(|name| devs["CCD"].is_read_only(name));
    assert_eq!(read_only, [true, false, false, false, true, false]);
    assert!(devs["CCD"].get_number("ODD", "N").is_some());
}

/// Dropping the last clone closes the connection, as it did before the clones shared it.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn dropping_every_clone_closes_the_socket() {
    let (listener, port) = listener().await;
    let mut client = IndiClient::new();
    client.connect("127.0.0.1", port, Duration::from_secs(1)).await.unwrap();
    let (mut socket, _) = listener.accept().await.unwrap();
    let mut buffer = [0u8; 1024];
    assert!(socket.read(&mut buffer).await.unwrap() > 0, "getProperties");

    let clone = client.clone();
    drop(client);
    drop(clone);
    let closed = tokio::time::timeout(Duration::from_secs(2), socket.read(&mut buffer)).await;
    assert!(matches!(closed, Ok(Ok(0))), "the server still has the connection: {closed:?}");
}

/// The end of a connection a reconnect replaced is not the end of the new one.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_replaced_connection_ending_leaves_the_new_one_connected() {
    let first = FakeIndiServer::start(FakeReply::Silent).await;
    let second = FakeIndiServer::start(FakeReply::Silent).await;
    let mut client = IndiClient::new();
    client.connect("127.0.0.1", first.port, Duration::from_secs(1)).await.unwrap();
    client.connect("127.0.0.1", second.port, Duration::from_secs(1)).await.unwrap();
    drop(first);
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert!(client.is_connected().await);
}

/// The end of a connection was once a `<message>` reading "Disconnected": a server that
/// said so ended every watch.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_server_message_reading_disconnected_ends_nothing() {
    let server = FakeIndiServer::start(FakeReply::Raw(r#"<message message="Disconnected"/>"#.into())).await;
    let mut client = IndiClient::new();
    let mut blobs = client.watch_blobs("CCD", "CCD1");
    client.connect("127.0.0.1", server.port, Duration::from_secs(1)).await.unwrap();
    assert!(matches!(blobs.next(Duration::from_millis(300)).await, Ok(None)));
    assert!(client.is_connected().await);
}
