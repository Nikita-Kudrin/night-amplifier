use super::*;

const NUMBER: &str = r#"<defNumberVector device="CCD" name="GAIN" state="Idle"><defNumber name="G" min="0" max="500" step="1">100</defNumber></defNumberVector>"#;
const DELETE: &str = r#"<delProperty device="CCD" name="GAIN"/>"#;

fn feed(stream: &mut ElementStream, bytes: &str) -> Vec<Element> {
    stream.push(bytes.as_bytes());
    stream.drain().into_iter().map(Element::parse).collect()
}

fn names(elements: &[Element]) -> Vec<&str> {
    elements
        .iter()
        .map(|element| match element.message {
            Ok(IndiMessage::DefNumberVector(_)) => "defNumberVector",
            Ok(IndiMessage::DelProperty(_)) => "delProperty",
            Ok(_) => "other",
            Err(_) => "unparsed",
        })
        .collect()
}

fn blob(payload: &str) -> String {
    format!(r#"<setBLOBVector device="CCD" name="CCD1" state="Ok"><oneBLOB name="CCD1" size="1" format=".fits">{payload}</oneBLOB></setBLOBVector>"#)
}

/// A BLOB ending a read is handed on as the buffer it was read into, not a copy; what
/// followed it stays for the next drain.
#[test]
fn the_last_element_takes_the_buffer_and_the_tail_stays() {
    let xml = blob(&"A".repeat(1 << 16));
    let mut stream = ElementStream::new();
    stream.push(format!("{DELETE}{xml}<delPro").as_bytes());
    let elements = stream.drain();
    assert_eq!(elements, [DELETE.as_bytes().to_vec(), xml.into_bytes()]);
    assert_eq!(stream.pending(), b"<delPro");
    stream.push(br#"perty device="CCD"/>"#);
    assert_eq!(stream.drain(), [br#"<delProperty device="CCD"/>"#.to_vec()]);
}

#[test]
fn two_elements_in_one_read_are_both_returned() {
    let mut stream = ElementStream::new();
    let elements = feed(&mut stream, &format!("{NUMBER}\n{DELETE}\n"));
    assert_eq!(names(&elements), ["defNumberVector", "delProperty"]);
    assert!(stream.pending().iter().all(u8::is_ascii_whitespace), "{:?}", String::from_utf8_lossy(stream.pending()));
}

#[test]
fn a_partial_element_is_kept_for_the_next_read() {
    let (head, tail) = NUMBER.split_at(NUMBER.len() / 2);
    let mut stream = ElementStream::new();
    assert_eq!(names(&feed(&mut stream, &format!("{DELETE}{head}"))), ["delProperty"]);
    assert_eq!(stream.pending(), head.as_bytes());

    assert_eq!(names(&feed(&mut stream, tail)), ["defNumberVector"]);
    assert!(stream.pending().is_empty());
}

/// Cut inside a tag, not only between elements: the reader errors on the half tag.
#[test]
fn an_element_split_inside_a_tag_is_parsed_once() {
    let cut = NUMBER.find("min=").unwrap();
    let mut stream = ElementStream::new();
    stream.push(&NUMBER.as_bytes()[..cut]);
    assert!(stream.drain().is_empty());
    stream.push(&NUMBER.as_bytes()[cut..]);
    let raw = stream.drain();
    assert_eq!(raw, [NUMBER.as_bytes()]);
    assert_eq!(names(&raw.into_iter().map(Element::parse).collect::<Vec<_>>()), ["defNumberVector"]);
}

/// One byte at a time: every cut a socket can make, inside tags, attributes and text.
#[test]
fn an_element_read_one_byte_at_a_time_is_parsed_once() {
    let mut stream = ElementStream::new();
    let mut raw = Vec::new();
    for byte in format!("{NUMBER}\n{DELETE}").bytes() {
        stream.push(&[byte]);
        raw.extend(stream.drain());
    }
    assert_eq!(raw[0], NUMBER.as_bytes());
    assert_eq!(names(&raw.into_iter().map(Element::parse).collect::<Vec<_>>()), ["defNumberVector", "delProperty"]);
}

/// The scan resumes where the last read left it, so a BLOB's text is read once, not once
/// per chunk: 2.4 s for a 24 MB BLOB in 64 KB reads before.
#[test]
fn a_blob_in_flight_is_not_scanned_again_on_each_read() {
    let xml = blob(&"A".repeat(1 << 20));
    let mut stream = ElementStream::new();
    let mut elements = Vec::new();
    for chunk in xml.as_bytes().chunks(65536) {
        stream.push(chunk);
        elements.extend(stream.drain());
        if elements.is_empty() {
            assert!(stream.scanned + 65536 > stream.pending().len(), "rescanned from the element's start");
        }
    }
    assert_eq!(elements, [xml.into_bytes()]);
    assert!(stream.pending().is_empty());
}

#[test]
fn an_element_that_is_not_indi_is_returned_unparsed() {
    let mut stream = ElementStream::new();
    assert_eq!(names(&feed(&mut stream, "<html><body>hello</body></html>")), ["unparsed"]);
}

/// A mismatched end tag used to stop the scan for good: every later element waited
/// behind it until the 100 MB buffer cap dropped the connection.
#[test]
fn a_malformed_element_does_not_hold_up_the_ones_after_it() {
    let mut stream = ElementStream::new();
    let elements = feed(&mut stream, &format!("<a></b>{NUMBER}</oops>{DELETE}"));
    assert_eq!(names(&elements), ["unparsed", "defNumberVector", "delProperty"]);
    assert!(stream.pending().is_empty());
}
