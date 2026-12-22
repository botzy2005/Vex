//! System Monitor: one command the page calls on a timer, only while the widget is visible.
//! Nothing runs in the background. The previous reading is kept so rates can be computed from the difference.

use std::sync::Mutex;
use vex_core::sysmon::{compute, Raw, Snapshot};

#[derive(Default)]
pub struct SysmonHandle {
    prev: Mutex<Option<Raw>>,
    /// GPU and disk counters, open only between the first reading and the next reset. `Some(None)`: not available.
    #[cfg(windows)]
    loads: Mutex<Option<Option<crate::loads_windows::Loads>>>,
}

impl SysmonHandle {
    /// Forget the previous reading (the page calls this when the widget is shown again after a pause,
    /// so a long gap does not produce one misleading average).
    pub fn reset(&self) {
        *self.prev.lock().unwrap() = None;
        #[cfg(windows)]
        {
            *self.loads.lock().unwrap() = None;
        }
    }

    pub fn sample(&self) -> Snapshot {
        #[cfg_attr(not(windows), allow(unused_mut))]
        let mut cur = match read() {
            Ok(r) => r,
            Err(e) => return Snapshot::unavailable(&e),
        };
        #[cfg(windows)]
        if let Some(l) = self.loads.lock().unwrap().get_or_insert_with(crate::loads_windows::Loads::open) {
            (cur.gpu, cur.disk) = l.read();
        }
        let mut prev = self.prev.lock().unwrap();
        let snap = compute(prev.as_ref(), &cur);
        *prev = Some(cur);
        snap
    }
}

#[cfg(windows)]
fn read() -> Result<Raw, String> {
    crate::sysmon_windows::read()
}

#[cfg(not(windows))]
fn read() -> Result<Raw, String> {
    Err("System Monitor is available on Windows only".to_string())
}
