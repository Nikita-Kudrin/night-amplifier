//! Cutting a byte stream into whole top-level INDI elements.
//!
//! Shared by the client connection and the server probe. Bytes of an element still in
//! flight stay buffered for the next read; text between elements is dropped. The scan
//! resumes where the last read left it: re-reading from the element's start on each 64 KB
//! read made a frame BLOB quadratic (a 24 MB one took 2.4 s, against 58 ms in one read).
//! End names are not checked, so a mismatched or stray end tag cannot wedge the stream:
//! the element it closes fails to parse and is returned unparsed.

use std::ops::Range;

use quick_xml::events::Event;

use crate::indi::xml::{IndiMessage, MessageParser};

/// One complete top-level element and what it parsed as.
pub struct Element {
    pub message: Result<IndiMessage, quick_xml::DeError>,
}

impl Element {
    pub fn parse(xml: Vec<u8>) -> Self {
        Self::parse_with(xml, &MessageParser::default())
    }

    pub fn parse_with(xml: Vec<u8>, parser: &MessageParser) -> Self {
        Self { message: parser.parse(&text(xml)) }
    }
}

/// The element as text, without a copy unless it is not UTF-8.
pub fn text(xml: Vec<u8>) -> String {
    String::from_utf8(xml).unwrap_or_else(|e| String::from_utf8_lossy(e.as_bytes()).into_owned())
}

/// A byte stream's unfinished tail and how far into it the scan has got.
#[derive(Debug, Default)]
pub struct ElementStream {
    buffer: Vec<u8>,
    /// Offset of the first byte no event has been read from.
    scanned: usize,
    /// Open tags of the element in flight.
    depth: usize,
    /// Offset of the element in flight's start tag.
    start: usize,
}

impl ElementStream {
    pub fn new() -> Self {
        Self::default()
    }

    /// Bytes held: an element in flight, or a cut-off tag.
    pub fn pending(&self) -> &[u8] {
        &self.buffer
    }

    pub fn push(&mut self, bytes: &[u8]) {
        self.buffer.extend_from_slice(bytes);
    }

    /// Removes every complete top-level element pushed so far, as written. The last one
    /// takes the buffer itself rather than a copy: a frame BLOB is most of it.
    pub fn drain(&mut self) -> Vec<Vec<u8>> {
        let (ranges, consumed) = self.scan();
        if consumed == 0 {
            return Vec::new();
        }
        // What follows the last element arrived in this read, so moving it is cheap.
        let rest = self.buffer.split_off(consumed);
        let mut done = std::mem::replace(&mut self.buffer, rest);
        self.scanned -= consumed;
        self.start = self.start.saturating_sub(consumed);
        let Some((last, earlier)) = ranges.split_last() else { return Vec::new() };
        let mut elements: Vec<Vec<u8>> = earlier.iter().map(|range| done[range.clone()].to_vec()).collect();
        done.truncate(last.end);
        done.drain(..last.start);
        elements.push(done);
        elements
    }

    /// The complete elements' ranges, and the offset everything before is done with.
    fn scan(&mut self) -> (Vec<Range<usize>>, usize) {
        let mut ranges = Vec::new();
        let mut consumed = 0;
        let base = self.scanned;
        let mut reader = quick_xml::Reader::from_reader(&self.buffer[base..]);
        // A scan resumed inside an element meets end tags whose start it never read.
        reader.config_mut().check_end_names = false;
        reader.config_mut().allow_unmatched_ends = true;
        loop {
            let before = base + reader.buffer_position() as usize;
            let event = reader.read_event();
            let after = base + reader.buffer_position() as usize;
            let complete_from = match event {
                Ok(Event::Start(_)) => {
                    if self.depth == 0 {
                        self.start = before;
                    }
                    self.depth += 1;
                    None
                }
                Ok(Event::Empty(_)) if self.depth == 0 => Some(before),
                // A stray end tag outside any element closes nothing.
                Ok(Event::End(_)) if self.depth == 0 => None,
                Ok(Event::End(_)) => {
                    self.depth -= 1;
                    (self.depth == 0).then_some(self.start)
                }
                // A tag cut off mid-read is an error until the rest arrives: scan it again.
                Ok(Event::Eof) | Err(_) => break,
                Ok(_) => None,
            };
            self.scanned = after;
            if let Some(from) = complete_from {
                ranges.push(from..after);
            }
            if self.depth == 0 {
                consumed = after;
            }
        }
        (ranges, consumed)
    }
}

#[cfg(test)]
#[path = "xml_stream_tests.rs"]
mod tests;
