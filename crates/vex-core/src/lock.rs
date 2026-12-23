//! A thread that failed while holding a lock must not take every later user of it down with it.

use std::sync::{Mutex, MutexGuard};

pub trait Lock<T: ?Sized> {
    /// The value, also when the last holder panicked: VEX's shared state is replaced whole or in single steps, so what
    /// is there is usable.
    fn hold(&self) -> MutexGuard<'_, T>;
}

impl<T: ?Sized> Lock<T> for Mutex<T> {
    fn hold(&self) -> MutexGuard<'_, T> {
        self.lock().unwrap_or_else(|e| e.into_inner())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_failed_holder_does_not_close_the_door() {
        let m = std::sync::Arc::new(Mutex::new(1));
        let other = m.clone();
        let _ = std::thread::spawn(move || {
            *other.hold() = 2;
            let _held = other.hold();
            panic!("on purpose");
        })
        .join();
        assert!(m.is_poisoned());
        assert_eq!(*m.hold(), 2);
    }
}
