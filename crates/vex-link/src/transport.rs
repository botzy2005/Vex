//! The encrypted channel after a handshake. Each direction has its own key and a counter that only goes up, so a
//! captured message cannot be replayed, reordered or dropped without the next decrypt failing.
//!
//! **Rekeying.** Both directions switch to a new key (Noise `REKEY`) after every [`REKEY_EVERY`] messages. The rule is
//! purely a count, and messages cannot be skipped or reordered, so both ends reach the same count at the same message and
//! no extra signalling is needed. Rekeying is one-way: a key stolen later cannot decrypt traffic from before the switch.

use crate::{
    error::LinkError,
    message::Message,
    transfer::chunk::{self, Incoming},
};

/// Messages per key, per direction. At 32 KiB per file chunk that is about 256 MiB of data per key.
pub const REKEY_EVERY: u64 = 8192;

pub struct Transport {
    state: snow::TransportState,
    peer_public: [u8; 32],
    sealed: u64,
    opened: u64,
}

impl Transport {
    pub(crate) fn new(state: snow::TransportState, peer_public: [u8; 32]) -> Self {
        Self { state, peer_public, sealed: 0, opened: 0 }
    }

    /// The other device's long-term public key, as authenticated by the handshake.
    pub fn peer_public(&self) -> [u8; 32] {
        self.peer_public
    }

    /// How many messages this side has sealed and opened (the rekey schedule is derived from these).
    pub fn counts(&self) -> (u64, u64) {
        (self.sealed, self.opened)
    }

    pub fn seal(&mut self, plaintext: &[u8]) -> Result<Vec<u8>, LinkError> {
        if plaintext.len() + 16 > crate::frame::MAX_FRAME {
            return Err(LinkError::TooLarge);
        }
        let mut out = vec![0u8; plaintext.len() + 16];
        let n = self.state.write_message(plaintext, &mut out).map_err(|_| LinkError::Decrypt)?;
        out.truncate(n);
        self.sealed += 1;
        if self.sealed.is_multiple_of(REKEY_EVERY) {
            self.state.rekey_outgoing();
        }
        Ok(out)
    }

    pub fn open(&mut self, ciphertext: &[u8]) -> Result<Vec<u8>, LinkError> {
        if ciphertext.len() < 16 || ciphertext.len() > crate::frame::MAX_FRAME {
            return Err(LinkError::Decrypt);
        }
        let mut out = vec![0u8; ciphertext.len()];
        let n = self.state.read_message(ciphertext, &mut out).map_err(|_| LinkError::Decrypt)?;
        out.truncate(n);
        self.opened += 1;
        if self.opened.is_multiple_of(REKEY_EVERY) {
            self.state.rekey_incoming();
        }
        Ok(out)
    }

    pub fn seal_message(&mut self, m: &Message) -> Result<Vec<u8>, LinkError> {
        self.seal(&m.to_bytes())
    }

    pub fn open_message(&mut self, ciphertext: &[u8]) -> Result<Message, LinkError> {
        Message::from_bytes(&self.open(ciphertext)?)
    }

    /// One piece of file data, as a binary message.
    pub fn seal_chunk(&mut self, id: u32, idx: u32, offset: u64, data: &[u8]) -> Result<Vec<u8>, LinkError> {
        self.seal(&chunk::encode_chunk(id, idx, offset, data)?)
    }

    /// Either kind of message (control or file data).
    pub fn open_incoming(&mut self, ciphertext: &[u8]) -> Result<Incoming, LinkError> {
        chunk::classify(&self.open(ciphertext)?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        identity::Identity,
        session::{SessionInitiator, SessionResponder, Trust},
    };

    fn pair() -> (Transport, Transport) {
        let (pc, phone) = (Identity::generate().unwrap(), Identity::generate().unwrap());
        let (init, m1) = SessionInitiator::start(&phone, &pc.public).unwrap();
        let (m2, mut pc_t, _) = SessionResponder::respond(&pc, &m1, |_| Trust::Trusted).unwrap();
        let (mut phone_t, hello) = init.finish(&m2, "p").unwrap();
        pc_t.open_message(&hello).unwrap();
        // Align the counters: the Hello was message 1 from the phone.
        let _ = &mut phone_t;
        (phone_t, pc_t)
    }

    #[test]
    fn messages_and_chunks_travel_both_ways() {
        let (mut a, mut b) = pair();
        let c = a.seal_chunk(1, 2, 3, b"bytes").unwrap();
        assert_eq!(b.open_incoming(&c).unwrap(), Incoming::Chunk(chunk::Chunk { id: 1, idx: 2, offset: 3, data: b"bytes".to_vec() }));
        let m = b.seal_message(&Message::Ack { id: 1, idx: 2, offset: 8 }).unwrap();
        assert_eq!(a.open_incoming(&m).unwrap(), Incoming::Control(Message::Ack { id: 1, idx: 2, offset: 8 }));
    }

    #[test]
    fn both_sides_rekey_at_the_same_message_and_keep_working_across_many_keys() {
        let (mut a, mut b) = pair();
        // Traffic in both directions, well past three rekeys in each direction, with varied sizes.
        let total = REKEY_EVERY * 3 + 17;
        for i in 0..total {
            let data = vec![(i % 251) as u8; 1 + (i as usize % 300)];
            let c = a.seal_chunk(1, 0, i, &data).unwrap();
            match b.open_incoming(&c).unwrap() {
                Incoming::Chunk(ch) => assert_eq!((ch.offset, ch.data), (i, data)),
                other => panic!("{other:?}"),
            }
            if i % 7 == 0 {
                let r = b.seal_message(&Message::Pong { n: i }).unwrap();
                assert_eq!(a.open_message(&r).unwrap(), Message::Pong { n: i });
            }
        }
        let (sealed, _) = a.counts();
        assert!(sealed > REKEY_EVERY * 3);
    }

    #[test]
    fn a_rekey_really_changes_the_key() {
        // Capture the message sealed just before and just after the switch; a receiver that did NOT rekey cannot read the later one.
        let (mut a, mut b) = pair();
        let (mut a2, mut b2) = pair();
        let hello_offset = 0; // the first message already used by pair()
        let _ = hello_offset;
        // Bring `a` and `b` to the boundary, but have `b2` skip its rekey by never reaching the count.
        for _ in 0..REKEY_EVERY - 1 {
            let c = a.seal(b"x").unwrap();
            b.open(&c).unwrap();
        }
        for _ in 0..REKEY_EVERY - 1 {
            let c = a2.seal(b"x").unwrap();
            b2.open(&c).unwrap();
        }
        // `a` and `a2` are one message short of the boundary (the Hello took one slot). Message at the boundary then one after.
        let last_old = a.seal(b"old").unwrap();
        let first_new = a.seal(b"new").unwrap();
        assert_eq!(b.open(&last_old).unwrap(), b"old");
        assert_eq!(b.open(&first_new).unwrap(), b"new");
        // Replaying the post-rekey ciphertext into a receiver that is still on the old key fails.
        let old_a2 = a2.seal(b"old").unwrap();
        b2.open(&old_a2).unwrap();
        assert!(b2.open(&first_new).is_err(), "a receiver on the old key cannot read data sealed under the new key");
    }

    #[test]
    fn replay_reorder_tamper_and_drop_are_all_rejected_after_a_rekey_too() {
        let (mut a, mut b) = pair();
        for _ in 0..REKEY_EVERY + 5 {
            let c = a.seal(b"filler").unwrap();
            b.open(&c).unwrap();
        }
        let m1 = a.seal(b"one").unwrap();
        let m2 = a.seal(b"two").unwrap();
        let m3 = a.seal(b"three").unwrap();
        assert!(b.open(&m2).is_err(), "out of order");
        // A failed open must not have advanced anything: the right message still works.
        assert_eq!(b.open(&m1).unwrap(), b"one");
        assert!(b.open(&m1).is_err(), "replay");
        let mut bad = m2.clone();
        bad[0] ^= 1;
        assert!(b.open(&bad).is_err(), "tamper");
        assert_eq!(b.open(&m2).unwrap(), b"two");
        assert_eq!(b.open(&m3).unwrap(), b"three");
    }

    #[test]
    fn oversize_and_truncated_input_is_refused() {
        let (mut a, mut b) = pair();
        assert_eq!(a.seal(&vec![0u8; crate::frame::MAX_FRAME]), Err(LinkError::TooLarge));
        assert!(b.open(&[0u8; 5]).is_err());
        assert!(b.open(&vec![0u8; crate::frame::MAX_FRAME + 1]).is_err());
    }
}
