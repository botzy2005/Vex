//! Receiving one file: enforces order and size, hashes as bytes arrive, and decides when to acknowledge.
//! It does no I/O. The caller writes the bytes to disk first, then asks for the acknowledgement.

use super::chunk::MAX_CHUNK;
use crate::error::LinkError;
use sha2::{Digest, Sha256};

/// The receiver confirms durable progress at least this often.
pub const ACK_EVERY: u64 = 256 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FileError {
    /// A chunk arrived at the wrong place (a gap, a repeat, or too far).
    OutOfOrder { expected: u64, got: u64 },
    /// More bytes than the offer promised.
    TooMuch,
    /// The sender said it was done before all bytes arrived.
    Incomplete { have: u64, size: u64 },
    HashMismatch,
    BadHash,
}

impl From<FileError> for LinkError {
    fn from(_: FileError) -> Self {
        LinkError::Malformed
    }
}

pub struct FileReceiver {
    size: u64,
    next: u64,
    acked: u64,
    hasher: Sha256,
}

impl FileReceiver {
    pub fn new(size: u64) -> Self {
        Self { size, next: 0, acked: 0, hasher: Sha256::new() }
    }

    /// Resuming: feed the bytes already on disk, in order, before any new chunk. Counts as acknowledged.
    pub fn seed(&mut self, prefix: &[u8]) -> Result<(), FileError> {
        let end = self.next.checked_add(prefix.len() as u64).ok_or(FileError::TooMuch)?;
        if end > self.size {
            return Err(FileError::TooMuch);
        }
        self.hasher.update(prefix);
        self.next = end;
        self.acked = end;
        Ok(())
    }

    /// Where the next byte must be. This is the resume offset to put in `Accept`.
    pub fn next_offset(&self) -> u64 {
        self.next
    }

    pub fn is_complete(&self) -> bool {
        self.next == self.size
    }

    /// Check a chunk and add it to the hash. Call this, then write `data` to the file at `offset`.
    pub fn accept(&mut self, offset: u64, data: &[u8]) -> Result<(), FileError> {
        if offset != self.next {
            return Err(FileError::OutOfOrder { expected: self.next, got: offset });
        }
        if data.is_empty() || data.len() > MAX_CHUNK {
            return Err(FileError::TooMuch);
        }
        let end = offset.checked_add(data.len() as u64).ok_or(FileError::TooMuch)?;
        if end > self.size {
            return Err(FileError::TooMuch);
        }
        self.hasher.update(data);
        self.next = end;
        Ok(())
    }

    /// An acknowledgement is due: `Some(offset)` once [`ACK_EVERY`] new bytes are on disk, or the file is complete.
    /// Call after the bytes have been written. Returns each offset only once.
    pub fn ack_due(&mut self) -> Option<u64> {
        if self.next > self.acked && (self.next - self.acked >= ACK_EVERY || self.is_complete()) {
            self.acked = self.next;
            Some(self.next)
        } else {
            None
        }
    }

    /// Compare with the hash the sender claims. `claimed` is 64 hex characters.
    pub fn finish(self, claimed: &str) -> Result<(), FileError> {
        if self.next != self.size {
            return Err(FileError::Incomplete { have: self.next, size: self.size });
        }
        let want = parse_hex_hash(claimed).ok_or(FileError::BadHash)?;
        let got: [u8; 32] = self.hasher.finalize().into();
        if got == want {
            Ok(())
        } else {
            Err(FileError::HashMismatch)
        }
    }
}

pub(crate) fn parse_hex_hash(s: &str) -> Option<[u8; 32]> {
    if s.len() != 64 || !s.is_ascii() {
        return None;
    }
    let mut out = [0u8; 32];
    for (i, o) in out.iter_mut().enumerate() {
        *o = u8::from_str_radix(&s[i * 2..i * 2 + 2], 16).ok()?;
    }
    Some(out)
}

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sha(data: &[u8]) -> String {
        hex(&Sha256::digest(data))
    }

    #[test]
    fn a_file_arriving_in_pieces_verifies() {
        let data: Vec<u8> = (0..1000u32).map(|i| (i % 251) as u8).collect();
        let mut r = FileReceiver::new(1000);
        r.accept(0, &data[..400]).unwrap();
        r.accept(400, &data[400..]).unwrap();
        assert!(r.is_complete());
        assert_eq!(r.finish(&sha(&data)), Ok(()));
    }

    #[test]
    fn a_wrong_hash_or_a_bad_hash_string_fails() {
        let mut r = FileReceiver::new(3);
        r.accept(0, b"abc").unwrap();
        assert_eq!(r.finish(&sha(b"abd")), Err(FileError::HashMismatch));
        let mut r = FileReceiver::new(3);
        r.accept(0, b"abc").unwrap();
        assert_eq!(r.finish("not hex"), Err(FileError::BadHash));
        let mut r = FileReceiver::new(3);
        r.accept(0, b"abc").unwrap();
        assert_eq!(r.finish(&sha(b"abc").to_uppercase()), Ok(()), "upper-case hex is the same hash");
    }

    #[test]
    fn order_size_and_completeness_are_enforced() {
        let mut r = FileReceiver::new(10);
        assert_eq!(r.accept(1, b"x"), Err(FileError::OutOfOrder { expected: 0, got: 1 }));
        r.accept(0, b"abcde").unwrap();
        assert_eq!(r.accept(0, b"abcde"), Err(FileError::OutOfOrder { expected: 5, got: 0 }), "a repeat is refused");
        assert_eq!(r.accept(5, b"abcdef"), Err(FileError::TooMuch), "more than the offer promised");
        assert_eq!(r.accept(5, b""), Err(FileError::TooMuch));
        assert_eq!(r.finish(&sha(b"abcde")), Err(FileError::Incomplete { have: 5, size: 10 }));
        assert_eq!(FileReceiver::new(u64::MAX).accept(0, b"a"), Ok(()));
        let mut r = FileReceiver::new(u64::MAX);
        r.seed(&[]).unwrap();
        assert_eq!(r.accept(u64::MAX, b"a"), Err(FileError::OutOfOrder { expected: 0, got: u64::MAX }));
    }

    #[test]
    fn zero_length_files_verify_with_no_chunks() {
        let r = FileReceiver::new(0);
        assert!(r.is_complete());
        assert_eq!(r.finish(&sha(b"")), Ok(()));
    }

    #[test]
    fn resuming_hashes_the_prefix_already_on_disk() {
        let data: Vec<u8> = (0..5000u32).map(|i| (i * 7 % 256) as u8).collect();
        let mut r = FileReceiver::new(5000);
        r.seed(&data[..1200]).unwrap();
        assert_eq!(r.next_offset(), 1200);
        assert_eq!(r.accept(0, &data[..10]), Err(FileError::OutOfOrder { expected: 1200, got: 0 }));
        r.accept(1200, &data[1200..]).unwrap();
        assert_eq!(r.finish(&sha(&data)), Ok(()));
        // A corrupted partial file is caught by the final hash.
        let mut bad = data.clone();
        bad[100] ^= 1;
        let mut r = FileReceiver::new(5000);
        r.seed(&bad[..1200]).unwrap();
        r.accept(1200, &data[1200..]).unwrap();
        assert_eq!(r.finish(&sha(&data)), Err(FileError::HashMismatch));
        assert_eq!(FileReceiver::new(10).seed(&[0; 11]), Err(FileError::TooMuch));
    }

    #[test]
    fn acknowledgements_come_every_256k_and_at_the_end() {
        let mut r = FileReceiver::new(ACK_EVERY * 2 + 100);
        let chunk = vec![0u8; 32 * 1024];
        let mut acks = vec![];
        let mut off = 0;
        while off < ACK_EVERY * 2 {
            r.accept(off, &chunk).unwrap();
            off += chunk.len() as u64;
            if let Some(a) = r.ack_due() {
                acks.push(a);
            }
        }
        assert_eq!(acks, vec![ACK_EVERY, ACK_EVERY * 2]);
        assert_eq!(r.ack_due(), None, "an offset is acknowledged once");
        r.accept(off, &[1u8; 100]).unwrap();
        assert_eq!(r.ack_due(), Some(ACK_EVERY * 2 + 100), "the end of the file is always acknowledged");
    }
}
