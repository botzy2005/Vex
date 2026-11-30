//! Sending one file: decides how much may be sent now (the window), hashes what is sent, and tracks acknowledgements.
//! It does no I/O. The caller reads the bytes from the source.

use super::chunk::CHUNK_SIZE;
use super::receiver::{hex, FileError};
use sha2::{Digest, Sha256};

/// At most this many unacknowledged bytes are in flight per file.
pub const WINDOW: u64 = 1024 * 1024;

pub struct FileSender {
    size: u64,
    sent: u64,
    acked: u64,
    hasher: Sha256,
}

impl FileSender {
    pub fn new(size: u64) -> Self {
        Self { size, sent: 0, acked: 0, hasher: Sha256::new() }
    }

    /// Resuming: the receiver already has the first bytes. Feed them (they still count in the hash), in order, and do not send them.
    pub fn skip(&mut self, prefix: &[u8]) -> Result<(), FileError> {
        let end = self.sent.checked_add(prefix.len() as u64).ok_or(FileError::TooMuch)?;
        if end > self.size {
            return Err(FileError::TooMuch);
        }
        self.hasher.update(prefix);
        self.sent = end;
        self.acked = end;
        Ok(())
    }

    pub fn sent(&self) -> u64 {
        self.sent
    }

    pub fn acked(&self) -> u64 {
        self.acked
    }

    pub fn is_done(&self) -> bool {
        self.sent == self.size
    }

    /// How many bytes to read and send next, or `None` when everything was sent or the window is full.
    pub fn next_len(&self) -> Option<usize> {
        if self.sent >= self.size || self.sent - self.acked >= WINDOW {
            return None;
        }
        Some((self.size - self.sent).min(CHUNK_SIZE as u64) as usize)
    }

    /// Record that `data` (just read from the source) is being sent. Returns the offset it belongs at.
    pub fn sent_chunk(&mut self, data: &[u8]) -> Result<u64, FileError> {
        let at = self.sent;
        let end = at.checked_add(data.len() as u64).ok_or(FileError::TooMuch)?;
        if end > self.size || data.is_empty() {
            return Err(FileError::TooMuch);
        }
        self.hasher.update(data);
        self.sent = end;
        Ok(at)
    }

    /// The receiver confirmed `offset` bytes are safe. Offsets only move forward and never past what was sent.
    pub fn on_ack(&mut self, offset: u64) -> Result<(), FileError> {
        if offset < self.acked || offset > self.sent {
            return Err(FileError::OutOfOrder { expected: self.sent, got: offset });
        }
        self.acked = offset;
        Ok(())
    }

    /// The SHA-256 of the whole file, once everything has been sent.
    pub fn finish(self) -> Result<String, FileError> {
        if self.sent != self.size {
            return Err(FileError::Incomplete { have: self.sent, size: self.size });
        }
        Ok(hex(&self.hasher.finalize()))
    }
}

#[cfg(test)]
mod tests {
    use super::super::receiver::FileReceiver;
    use super::*;

    #[test]
    fn the_window_limits_what_is_in_flight() {
        let mut s = FileSender::new(10 * 1024 * 1024);
        let chunk = vec![0u8; CHUNK_SIZE];
        let mut n = 0;
        while let Some(len) = s.next_len() {
            assert_eq!(len, CHUNK_SIZE);
            s.sent_chunk(&chunk).unwrap();
            n += 1;
        }
        assert_eq!(n as u64 * CHUNK_SIZE as u64, WINDOW, "stops exactly when the window is full");
        s.on_ack(256 * 1024).unwrap();
        assert!(s.next_len().is_some(), "an acknowledgement opens the window again");
        assert_eq!(s.on_ack(100), Err(FileError::OutOfOrder { expected: WINDOW, got: 100 }), "acks never go backwards");
        assert!(s.on_ack(WINDOW + 1).is_err(), "nor beyond what was sent");
    }

    #[test]
    fn the_last_chunk_is_the_remainder() {
        let mut s = FileSender::new(CHUNK_SIZE as u64 + 5);
        assert_eq!(s.next_len(), Some(CHUNK_SIZE));
        s.sent_chunk(&vec![1u8; CHUNK_SIZE]).unwrap();
        assert_eq!(s.next_len(), Some(5));
        s.sent_chunk(&[2u8; 5]).unwrap();
        assert!(s.is_done());
        assert_eq!(s.next_len(), None);
        assert!(s.sent_chunk(&[1]).is_err(), "nothing more to send");
    }

    #[test]
    fn sender_and_receiver_agree_on_the_hash_end_to_end() {
        let data: Vec<u8> = (0..200_000u32).map(|i| (i % 253) as u8).collect();
        let mut s = FileSender::new(data.len() as u64);
        let mut r = FileReceiver::new(data.len() as u64);
        let mut pos = 0usize;
        while let Some(len) = s.next_len() {
            let part = &data[pos..pos + len];
            let at = s.sent_chunk(part).unwrap();
            r.accept(at, part).unwrap();
            pos += len;
            if let Some(a) = r.ack_due() {
                s.on_ack(a).unwrap();
            }
        }
        assert!(s.is_done());
        let h = s.finish().unwrap();
        assert_eq!(r.finish(&h), Ok(()));
    }

    #[test]
    fn a_resumed_transfer_still_hashes_the_whole_file() {
        let data: Vec<u8> = (0..100_000u32).map(|i| (i * 31 % 256) as u8).collect();
        let have = 40_000usize;
        let mut r = FileReceiver::new(data.len() as u64);
        r.seed(&data[..have]).unwrap();
        let mut s = FileSender::new(data.len() as u64);
        s.skip(&data[..r.next_offset() as usize]).unwrap();
        assert_eq!(s.sent(), have as u64);
        let mut pos = have;
        while let Some(len) = s.next_len() {
            let at = s.sent_chunk(&data[pos..pos + len]).unwrap();
            r.accept(at, &data[pos..pos + len]).unwrap();
            pos += len;
            if let Some(a) = r.ack_due() {
                s.on_ack(a).unwrap();
            }
        }
        assert_eq!(r.finish(&s.finish().unwrap()), Ok(()));
    }

    #[test]
    fn finishing_early_and_empty_files() {
        assert_eq!(FileSender::new(10).finish(), Err(FileError::Incomplete { have: 0, size: 10 }));
        let s = FileSender::new(0);
        assert!(s.is_done());
        assert_eq!(s.next_len(), None);
        assert_eq!(s.finish().unwrap(), hex(&Sha256::digest(b"")));
        assert!(FileSender::new(5).skip(&[0; 6]).is_err());
    }
}
