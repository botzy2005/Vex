//! Application messages carried inside encrypted frames (JSON, small, versioned by the `t` tag).

use crate::{error::LinkError, transfer::offer::OfferFile};
use serde::{Deserialize, Serialize};

/// Largest decrypted control message the parser accepts. An offer of 100 long file names is about 35 KB; this stops memory abuse
/// while staying inside one encrypted frame (file data itself uses the binary chunk message, not this one).
pub const MAX_MESSAGE: usize = 60_000;

/// What the receiver wants for one file: where the sender should start (0, or the length of a verified partial file).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AcceptFile {
    pub idx: u32,
    pub resume_from: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "t", rename_all = "snake_case")]
pub enum Message {
    /// Phone -> PC, first encrypted message of pairing. Proves the phone knew the QR secret.
    PairHello { name: String },
    /// PC -> phone, reply to `PairHello`.
    PairInfo { name: String },
    /// Either side, once its user has compared the 6-digit codes.
    PairConfirm { accepted: bool },
    /// Both sides, first message of a normal session.
    Hello { name: String, protocol: u32 },
    Ping { n: u64 },
    Pong { n: u64 },
    /// The sender removed this device; the receiver must forget the sender.
    Revoked,
    /// Orderly close.
    Bye,
    Error { code: String },

    // ---- file transfer (session version 2). The sender owns the id: odd for the phone, even for the PC.
    /// Sender -> receiver: these files are available. The receiver asks its user before answering.
    Offer { id: u32, files: Vec<OfferFile> },
    /// Receiver -> sender: go ahead, starting each file at `resume_from`.
    Accept { id: u32, files: Vec<AcceptFile> },
    /// Receiver -> sender: not wanted (or not possible, for example no disk space).
    Decline { id: u32, reason: String },
    /// Receiver -> sender: `offset` bytes of this file are safely written.
    Ack { id: u32, idx: u32, offset: u64 },
    /// Sender -> receiver: every byte of the file was sent; this is its SHA-256 (64 hex characters).
    FileDone { id: u32, idx: u32, sha256: String },
    /// Receiver -> sender: the verdict for one file.
    FileResult {
        id: u32,
        idx: u32,
        ok: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        reason: Option<String>,
    },
    /// Either side: stop this transfer.
    Cancel { id: u32, reason: String },
}

impl Message {
    pub fn to_bytes(&self) -> Vec<u8> {
        serde_json::to_vec(self).expect("message serialises")
    }

    pub fn from_bytes(b: &[u8]) -> Result<Self, LinkError> {
        if b.len() > MAX_MESSAGE {
            return Err(LinkError::TooLarge);
        }
        serde_json::from_slice(b).map_err(|_| LinkError::Malformed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_and_unknown_tags() {
        for m in [
            Message::PairHello { name: "P".into() },
            Message::PairConfirm { accepted: true },
            Message::Hello { name: "x".into(), protocol: 1 },
            Message::Ping { n: 5 },
            Message::Revoked,
            Message::Bye,
            Message::Offer { id: 1, files: vec![OfferFile { idx: 0, name: "a.txt".into(), size: 5, modified: Some(9) }] },
            Message::Accept { id: 1, files: vec![AcceptFile { idx: 0, resume_from: 3 }] },
            Message::Decline { id: 1, reason: "no".into() },
            Message::Ack { id: 1, idx: 0, offset: 1 << 40 },
            Message::FileDone { id: 1, idx: 0, sha256: "ab".repeat(32) },
            Message::FileResult { id: 1, idx: 0, ok: false, reason: Some("hash".into()) },
            Message::FileResult { id: 1, idx: 0, ok: true, reason: None },
            Message::Cancel { id: 2, reason: "user".into() },
        ] {
            assert_eq!(Message::from_bytes(&m.to_bytes()).unwrap(), m);
        }
        assert_eq!(Message::from_bytes(br#"{"t":"rm_rf"}"#), Err(LinkError::Malformed));
        assert_eq!(Message::from_bytes(b"not json"), Err(LinkError::Malformed));
        assert_eq!(Message::from_bytes(&vec![b' '; MAX_MESSAGE + 1]), Err(LinkError::TooLarge));
    }

    #[test]
    fn a_full_offer_fits_in_one_control_message() {
        let files: Vec<OfferFile> = (0..100).map(|i| OfferFile { idx: i, name: "é".repeat(90), size: u64::MAX, modified: Some(u64::MAX) }).collect();
        let bytes = Message::Offer { id: 1, files }.to_bytes();
        assert!(bytes.len() < MAX_MESSAGE, "{} bytes", bytes.len());
        assert!(bytes.len() + 16 <= crate::frame::MAX_FRAME);
    }

    #[test]
    fn the_modified_time_is_optional_on_the_wire() {
        let m = Message::from_bytes(br#"{"t":"offer","id":3,"files":[{"idx":0,"name":"a","size":1}]}"#).unwrap();
        let Message::Offer { files, .. } = m else { panic!() };
        assert_eq!(files[0].modified, None);
    }
}
