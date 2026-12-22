//! `setBLOBVector` without serde: the payload is base64-decoded straight out of the element
//! into a pooled buffer, and handed on behind an `Arc`.
//!
//! Through serde a frame was copied as base64 three times before it was decoded (element
//! string, `$value` string, the broadcast's clone per watcher): ~300 MB in flight for one
//! 26 MP frame. Now it is the read buffer, then the decoded bytes, shared by every watcher.

use std::borrow::Cow;
use std::sync::Arc;

use base64::prelude::BASE64_STANDARD;
use base64::Engine;
use quick_xml::events::{BytesStart, Event};
use quick_xml::{DeError, XmlVersion};
use serde::de::Error as _;

use crate::camera::{BufferPool, PooledBuffer};
use crate::indi::xml::{IndiMessage, PropertyState};

/// One BLOB of a `setBLOBVector`, decoded.
#[derive(Debug, Clone)]
pub struct SetBlob {
    pub name: String,
    /// What the driver says the BLOB holds: the decoded length, uncompressed for `.z` formats.
    pub size: usize,
    pub format: String,
    pub data: BlobData,
}

#[derive(Debug, Clone)]
pub struct SetBlobVector {
    pub device: String,
    pub name: String,
    pub state: Option<PropertyState>,
    pub message: Option<String>,
    pub elements: Vec<SetBlob>,
}

/// A BLOB's decoded bytes, shared by every watcher that receives the message.
#[derive(Clone)]
pub struct BlobData {
    buffer: Arc<PooledBuffer>,
    len: usize,
}

impl BlobData {
    pub fn as_bytes(&self) -> &[u8] {
        &self.buffer[..self.len]
    }

    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }
}

impl std::fmt::Debug for BlobData {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("BlobData").field("len", &self.len).finish()
    }
}

impl From<Vec<u8>> for BlobData {
    fn from(bytes: Vec<u8>) -> Self {
        let len = bytes.len();
        Self { buffer: Arc::new(PooledBuffer::from(bytes)), len }
    }
}

pub(crate) fn is_set_blob_vector(xml: &str) -> bool {
    xml.trim_start().starts_with("<setBLOBVector")
}

pub(crate) fn parse(xml: &str, pool: &BufferPool) -> Result<IndiMessage, DeError> {
    let mut reader = quick_xml::Reader::from_str(xml);
    let mut vector: Option<SetBlobVector> = None;
    let mut open: Option<(SetBlob, Option<Cow<'_, [u8]>>)> = None;
    loop {
        match reader.read_event()? {
            Event::Start(tag) | Event::Empty(tag) if tag.local_name().as_ref() == b"setBLOBVector" => {
                vector = Some(vector_from(&tag)?);
            }
            Event::Start(tag) if tag.local_name().as_ref() == b"oneBLOB" => open = Some((blob_from(&tag)?, None)),
            Event::Empty(tag) if tag.local_name().as_ref() == b"oneBLOB" => {
                let blob = blob_from(&tag)?;
                push(&mut vector, blob)?;
            }
            Event::Text(text) => {
                let Some((_, payload)) = open.as_mut() else { continue };
                if payload.is_some() {
                    return Err(DeError::custom("a BLOB's payload is split by markup"));
                }
                *payload = Some(text.into_inner());
            }
            Event::End(tag) if tag.local_name().as_ref() == b"oneBLOB" => {
                let Some((mut blob, payload)) = open.take() else { continue };
                blob.data = decode(payload.as_deref().unwrap_or_default(), pool)?;
                push(&mut vector, blob)?;
            }
            Event::Eof => break,
            _ => {}
        }
    }
    vector.map(IndiMessage::SetBlobVector).ok_or_else(|| DeError::custom("no setBLOBVector"))
}

fn push(vector: &mut Option<SetBlobVector>, blob: SetBlob) -> Result<(), DeError> {
    let vector = vector.as_mut().ok_or_else(|| DeError::custom("a oneBLOB outside setBLOBVector"))?;
    vector.elements.push(blob);
    Ok(())
}

fn attributes(tag: &BytesStart<'_>) -> Result<Vec<(Vec<u8>, String)>, DeError> {
    tag.attributes()
        .map(|attribute| {
            let attribute = attribute.map_err(quick_xml::Error::from)?;
            let value = attribute.normalized_value(XmlVersion::Implicit1_0)?.into_owned();
            Ok((attribute.key.local_name().as_ref().to_vec(), value))
        })
        .collect()
}

fn vector_from(tag: &BytesStart<'_>) -> Result<SetBlobVector, DeError> {
    let (mut device, mut name, mut state, mut message) = (None, None, None, None);
    for (key, value) in attributes(tag)? {
        match key.as_slice() {
            b"device" => device = Some(value),
            b"name" => name = Some(value),
            b"state" => state = Some(state_from(&value)?),
            b"message" => message = Some(value),
            _ => {}
        }
    }
    Ok(SetBlobVector {
        device: device.ok_or_else(|| DeError::missing_field("@device"))?,
        name: name.ok_or_else(|| DeError::missing_field("@name"))?,
        state,
        message,
        elements: Vec::new(),
    })
}

fn blob_from(tag: &BytesStart<'_>) -> Result<SetBlob, DeError> {
    let (mut name, mut size, mut format) = (None, None, None);
    for (key, value) in attributes(tag)? {
        match key.as_slice() {
            b"name" => name = Some(value),
            b"size" => size = Some(value.trim().parse().map_err(|_| DeError::custom(format!("BLOB size '{value}'")))?),
            b"format" => format = Some(value),
            _ => {}
        }
    }
    Ok(SetBlob {
        name: name.ok_or_else(|| DeError::missing_field("@name"))?,
        size: size.ok_or_else(|| DeError::missing_field("@size"))?,
        format: format.unwrap_or_default(),
        data: BlobData::from(Vec::new()),
    })
}

fn state_from(value: &str) -> Result<PropertyState, DeError> {
    match value.trim() {
        "Idle" => Ok(PropertyState::Idle),
        "Ok" => Ok(PropertyState::Ok),
        "Busy" => Ok(PropertyState::Busy),
        "Alert" => Ok(PropertyState::Alert),
        other => Err(DeError::custom(format!("unknown property state '{other}'"))),
    }
}

/// indiserver writes the payload on a line of its own; some servers also wrap it.
fn decode(payload: &[u8], pool: &BufferPool) -> Result<BlobData, DeError> {
    let payload = payload.trim_ascii();
    let mut buffer = pool.get(base64::decoded_len_estimate(payload.len()));
    let len = match BASE64_STANDARD.decode_slice(payload, &mut buffer[..]) {
        Ok(len) => len,
        Err(base64::DecodeSliceError::DecodeError(base64::DecodeError::InvalidByte(_, byte)))
            if byte.is_ascii_whitespace() =>
        {
            let unwrapped: Vec<u8> = payload.iter().copied().filter(|b| !b.is_ascii_whitespace()).collect();
            BASE64_STANDARD.decode_slice(&unwrapped, &mut buffer[..]).map_err(invalid_base64)?
        }
        Err(e) => return Err(invalid_base64(e)),
    };
    Ok(BlobData { buffer: Arc::new(buffer), len })
}

fn invalid_base64(error: base64::DecodeSliceError) -> DeError {
    DeError::custom(format!("BLOB base64: {error}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parsed(xml: &str) -> SetBlobVector {
        match parse(xml, &BufferPool::new()) {
            Ok(IndiMessage::SetBlobVector(vector)) => vector,
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn indiserver_s_layout_decodes_with_its_attributes() {
        let payload = BASE64_STANDARD.encode(b"SIMPLE  = T");
        let xml = format!(
            "<setBLOBVector device='CCD Simulator' name='CCD1' state='Ok' timeout='60' message='done'>\n  <oneBLOB\n    name='CCD1'\n    size='11'\n    format='.fits'>\n{payload}\n  </oneBLOB>\n</setBLOBVector>"
        );
        let vector = parsed(&xml);
        assert_eq!((vector.device.as_str(), vector.name.as_str()), ("CCD Simulator", "CCD1"));
        assert_eq!((vector.state, vector.message.as_deref()), (Some(PropertyState::Ok), Some("done")));
        let blob = &vector.elements[0];
        assert_eq!((blob.name.as_str(), blob.size, blob.format.as_str()), ("CCD1", 11, ".fits"));
        assert_eq!(blob.data.as_bytes(), b"SIMPLE  = T");
    }

    /// Frames come every few seconds for hours: each decodes into the buffer the last one
    /// gave back, never a fresh 50 MB (nor a `String` of its base64, as it once did).
    #[test]
    fn a_frame_decodes_into_the_buffer_the_last_one_gave_back() {
        let pool = BufferPool::new();
        let xml = format!(r#"<setBLOBVector device="D" name="B"><oneBLOB name="B" size="3000" format=".fits">{}</oneBLOB></setBLOBVector>"#, BASE64_STANDARD.encode([9u8; 3000]));
        let decode = || match parse(&xml, &pool) {
            Ok(IndiMessage::SetBlobVector(mut vector)) => vector.elements.remove(0).data,
            other => panic!("{other:?}"),
        };
        let first = decode();
        let address = first.as_bytes().as_ptr();
        drop(first);
        let second = decode();
        assert_eq!(second.as_bytes().as_ptr(), address);
        assert_eq!(second.as_bytes(), &[9u8; 3000]);
    }

    #[test]
    fn a_payload_wrapped_over_lines_decodes() {
        let payload = BASE64_STANDARD.encode([7u8; 100]);
        let wrapped = payload.as_bytes().chunks(76).map(|line| std::str::from_utf8(line).unwrap()).collect::<Vec<_>>().join("\n");
        let xml = format!(r#"<setBLOBVector device="D" name="B"><oneBLOB name="B" size="100" format=".fits">{wrapped}</oneBLOB></setBLOBVector>"#);
        assert_eq!(parsed(&xml).elements[0].data.as_bytes(), &[7u8; 100]);
    }

    #[test]
    fn an_empty_blob_and_a_missing_state_parse() {
        let vector = parsed(r#"<setBLOBVector device="D" name="B"><oneBLOB name="B" size="0" format=""/></setBLOBVector>"#);
        assert_eq!(vector.state, None, "an absent state is no change, not Idle");
        assert!(vector.elements[0].data.is_empty());
    }

    #[test]
    fn bad_base64_or_a_missing_size_is_an_error() {
        let pool = BufferPool::new();
        let bad = r#"<setBLOBVector device="D" name="B"><oneBLOB name="B" size="3" format=".fits">!!!!</oneBLOB></setBLOBVector>"#;
        assert!(parse(bad, &pool).is_err());
        let without_size = r#"<setBLOBVector device="D" name="B"><oneBLOB name="B" format=".fits">AAAA</oneBLOB></setBLOBVector>"#;
        assert!(parse(without_size, &pool).is_err());
    }
}
