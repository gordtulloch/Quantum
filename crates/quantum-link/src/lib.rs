//! Server-to-driver protocol (SDD 4.3): JSON text frames, and binary frames for images.

use quantum_model::{Property, State, Values};
use serde::{Deserialize, Serialize};

pub const VERSION_MAJOR: u32 = 0;
pub const VERSION_MINOR: u32 = 1;
/// Largest frame either side accepts.
pub const MAX_FRAME: usize = 256 * 1024 * 1024;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum DriverMsg {
    Hello { major: u32, minor: u32, token: String, name: String },
    Define { property: Property },
    Update { device: String, property: String, state: State, elements: Values },
    Delete { device: String, property: Option<String> },
    Message { device: String, text: String },
    Subscribe { device: String, property: String },
    Unsubscribe { device: String, property: String },
    Pong,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ServerMsg {
    Welcome,
    Reject { reason: String },
    Write { device: String, property: String, elements: Values },
    Snoop { property: Property },
    SnoopGone { device: String, property: String },
    Ping,
    Shutdown,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BlobHeader {
    pub device: String,
    pub property: String,
    pub element: String,
    pub format: String,
}

/// Binary frame: 4-byte big-endian header length, JSON header, data.
pub fn encode_blob(header: &BlobHeader, data: &[u8]) -> Vec<u8> {
    let json = serde_json::to_vec(header).expect("header serialises");
    let mut out = Vec::with_capacity(4 + json.len() + data.len());
    out.extend_from_slice(&(json.len() as u32).to_be_bytes());
    out.extend_from_slice(&json);
    out.extend_from_slice(data);
    out
}

/// Returns the header and the offset at which the data starts.
pub fn decode_blob(frame: &[u8]) -> Option<(BlobHeader, usize)> {
    let len = u32::from_be_bytes(frame.get(..4)?.try_into().ok()?) as usize;
    let end = len.checked_add(4)?;
    let header = serde_json::from_slice(frame.get(4..end)?).ok()?;
    Some((header, end))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blob_round_trip_and_truncation() {
        let h = BlobHeader { device: "d".into(), property: "CCD1".into(), element: "CCD1".into(), format: ".fits".into() };
        let frame = encode_blob(&h, b"data");
        let (got, at) = decode_blob(&frame).unwrap();
        assert_eq!((got, &frame[at..]), (h, &b"data"[..]));
        assert!(decode_blob(&frame[..5]).is_none());
        assert!(decode_blob(&[0xff, 0xff, 0xff, 0xff]).is_none());
    }

    #[test]
    fn values_keep_their_types() {
        let msg = r#"{"type":"update","device":"d","property":"p","state":"Busy","elements":[["A",1.5],["B",true],["C","x"]]}"#;
        let DriverMsg::Update { elements, .. } = serde_json::from_str(msg).unwrap() else { panic!() };
        use quantum_model::Value::*;
        assert_eq!(elements.into_iter().map(|e| e.1).collect::<Vec<_>>(), vec![Number(1.5), Switch(true), Text("x".into())]);
    }
}
