//! Cutting a byte stream into whole top-level INDI elements.
//!
//! Shared by the client connection and the server probe. Bytes of an element still in
//! flight stay in the buffer for the next read; text between elements is dropped.

use quick_xml::events::Event;

use crate::indi::xml::{parse_message, IndiMessage};

/// One complete top-level element and what it parsed as.
pub struct Element {
    pub xml: String,
    pub message: Result<IndiMessage, quick_xml::DeError>,
}

/// Removes every complete top-level element from the front of `buffer`.
pub fn drain_elements(buffer: &mut Vec<u8>) -> Vec<Element> {
    let mut elements = Vec::new();
    let mut consumed = 0;
    {
        let mut reader = quick_xml::Reader::from_reader(buffer.as_slice());
        reader.config_mut().trim_text(true);
        let mut scratch = Vec::new();
        let mut depth = 0usize;
        let mut start = 0;
        loop {
            let before = reader.buffer_position() as usize;
            let complete_from = match reader.read_event_into(&mut scratch) {
                Ok(Event::Start(_)) => {
                    if depth == 0 {
                        start = before;
                    }
                    depth += 1;
                    None
                }
                Ok(Event::Empty(_)) if depth == 0 => Some(before),
                Ok(Event::End(_)) => {
                    depth = depth.saturating_sub(1);
                    (depth == 0).then_some(start)
                }
                // An element cut off mid-tag reads as an error until the rest arrives.
                Ok(Event::Eof) | Err(_) => break,
                Ok(_) => None,
            };
            scratch.clear();
            let Some(from) = complete_from else { continue };
            let to = reader.buffer_position() as usize;
            let xml = String::from_utf8_lossy(&buffer[from..to]).into_owned();
            let message = parse_message(&xml);
            elements.push(Element { xml, message });
            consumed = to;
        }
    }
    buffer.drain(..consumed);
    elements
}

#[cfg(test)]
mod tests {
    use super::*;

    const NUMBER: &str = r#"<defNumberVector device="CCD" name="GAIN" state="Idle"><defNumber name="G" min="0" max="500" step="1">100</defNumber></defNumberVector>"#;
    const DELETE: &str = r#"<delProperty device="CCD" name="GAIN"/>"#;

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

    #[test]
    fn two_elements_in_one_read_are_both_returned() {
        let mut buffer = format!("{NUMBER}\n{DELETE}\n").into_bytes();
        assert_eq!(names(&drain_elements(&mut buffer)), ["defNumberVector", "delProperty"]);
        assert!(buffer.iter().all(u8::is_ascii_whitespace), "{:?}", String::from_utf8_lossy(&buffer));
    }

    #[test]
    fn a_partial_element_is_kept_for_the_next_read() {
        let (head, tail) = NUMBER.split_at(NUMBER.len() / 2);
        let mut buffer = format!("{DELETE}{head}").into_bytes();
        assert_eq!(names(&drain_elements(&mut buffer)), ["delProperty"]);
        assert_eq!(buffer, head.as_bytes());

        buffer.extend_from_slice(tail.as_bytes());
        assert_eq!(names(&drain_elements(&mut buffer)), ["defNumberVector"]);
        assert!(buffer.is_empty());
    }

    /// Cut inside a tag, not only between elements: the reader errors on the half tag.
    #[test]
    fn an_element_split_inside_a_tag_is_parsed_once() {
        let cut = NUMBER.find("min=").unwrap();
        let mut buffer = NUMBER.as_bytes()[..cut].to_vec();
        assert!(drain_elements(&mut buffer).is_empty());
        buffer.extend_from_slice(&NUMBER.as_bytes()[cut..]);
        let elements = drain_elements(&mut buffer);
        assert_eq!(names(&elements), ["defNumberVector"]);
        assert_eq!(elements[0].xml, NUMBER);
    }

    #[test]
    fn an_element_that_is_not_indi_is_returned_unparsed() {
        let mut buffer = b"<html><body>hello</body></html>".to_vec();
        assert_eq!(names(&drain_elements(&mut buffer)), ["unparsed"]);
    }
}
