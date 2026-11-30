//! File data travels as compact binary messages inside the encrypted session, not as JSON.
//!
//! plaintext = `0x01 | transfer id u32 | file index u32 | offset u64 | bytes`   (all big-endian)
//!
//! JSON control messages start with `{` (0x7B), so the first byte tells them apart unambiguously.

use crate::{error::LinkError, message::Message};

pub const TAG_CHUNK: u8 = 0x01;
const HEADER: usize = 1 + 4 + 4 + 8;
/// Payload size this implementation sends.
pub const CHUNK_SIZE: usize = 32 * 1024;
/// Largest payload accepted from the other side (the frame limit minus the header and the 16-byte tag).
pub const MAX_CHUNK: usize = crate::frame::MAX_FRAME - 16 - HEADER;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Chunk {
    pub id: u32,
    pub idx: u32,
    pub offset: u64,
    pub data: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Incoming {
    Control(Message),
    Chunk(Chunk),
}

pub fn encode_chunk(id: u32, idx: u32, offset: u64, data: &[u8]) -> Result<Vec<u8>, LinkError> {
    if data.is_empty() || data.len() > MAX_CHUNK {
        return Err(LinkError::TooLarge);
    }
    let mut v = Vec::with_capacity(HEADER + data.len());
    v.push(TAG_CHUNK);
    v.extend_from_slice(&id.to_be_bytes());
    v.extend_from_slice(&idx.to_be_bytes());
    v.extend_from_slice(&offset.to_be_bytes());
    v.extend_from_slice(data);
    Ok(v)
}

/// Decrypted plaintext -> a control message or a chunk.
pub fn classify(plain: &[u8]) -> Result<Incoming, LinkError> {
    match plain.first() {
        Some(&TAG_CHUNK) => {
            if plain.len() <= HEADER || plain.len() - HEADER > MAX_CHUNK {
                return Err(LinkError::Malformed);
            }
            let id = u32::from_be_bytes(plain[1..5].try_into().unwrap());
            let idx = u32::from_be_bytes(plain[5..9].try_into().unwrap());
            let offset = u64::from_be_bytes(plain[9..17].try_into().unwrap());
            Ok(Incoming::Chunk(Chunk { id, idx, offset, data: plain[HEADER..].to_vec() }))
        }
        Some(_) => Ok(Incoming::Control(Message::from_bytes(plain)?)),
        None => Err(LinkError::Malformed),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chunks_round_trip() {
        let p = encode_chunk(7, 3, 1 << 40, b"hello").unwrap();
        assert_eq!(p.len(), HEADER + 5);
        assert_eq!(classify(&p).unwrap(), Incoming::Chunk(Chunk { id: 7, idx: 3, offset: 1 << 40, data: b"hello".to_vec() }));
    }

    #[test]
    fn control_messages_are_still_json() {
        let p = Message::Ping { n: 9 }.to_bytes();
        assert_eq!(classify(&p).unwrap(), Incoming::Control(Message::Ping { n: 9 }));
    }

    #[test]
    fn bad_input_is_rejected_not_panicked_on() {
        assert_eq!(encode_chunk(1, 0, 0, &[]), Err(LinkError::TooLarge));
        assert_eq!(encode_chunk(1, 0, 0, &vec![0; MAX_CHUNK + 1]), Err(LinkError::TooLarge));
        assert!(encode_chunk(1, 0, 0, &vec![0; MAX_CHUNK]).is_ok());
        assert_eq!(classify(&[]), Err(LinkError::Malformed));
        assert_eq!(classify(&[TAG_CHUNK]), Err(LinkError::Malformed));
        assert_eq!(classify(&[TAG_CHUNK; HEADER]), Err(LinkError::Malformed), "a chunk with no data");
        assert_eq!(classify(&[0xFF, 1, 2]), Err(LinkError::Malformed), "not JSON");
        assert_eq!(classify(&vec![TAG_CHUNK; HEADER + MAX_CHUNK + 1]), Err(LinkError::Malformed));
    }

    #[test]
    fn the_largest_chunk_fits_in_one_encrypted_frame() {
        assert_eq!(HEADER + MAX_CHUNK + 16, crate::frame::MAX_FRAME);
        const _: () = assert!(CHUNK_SIZE <= MAX_CHUNK);
    }
}
