//! File transfer rules shared by VEX Desktop and VEX Connect for Android. Pure logic, no I/O.
//!
//! * [`names`]: hostile-name sanitising and collision-free naming.
//! * [`offer`]: validation of what the other side offers.
//! * [`chunk`]: the binary data message.
//! * [`sender`] / [`receiver`]: per-file flow control, ordering and SHA-256.

pub mod chunk;
pub mod names;
pub mod offer;
pub mod receiver;
pub mod sender;
