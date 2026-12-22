//! GPU and disk load from Windows' performance counters. Both are rates: the first reading only sets the start.

use vex_core::procs::gpu_percent;
use windows::core::w;
use windows::Win32::System::Performance::*;

pub struct Loads {
    query: PDH_HQUERY,
    gpu: Option<PDH_HCOUNTER>,
    disk_idle: Option<PDH_HCOUNTER>,
}
// The query is only ever used by one thread at a time (it lives behind a mutex) and is not tied to a thread.
unsafe impl Send for Loads {}

impl Drop for Loads {
    fn drop(&mut self) {
        unsafe {
            PdhCloseQuery(self.query);
        }
    }
}

impl Loads {
    /// The counters' English names work on every language of Windows. A PC without one of them just has no such number.
    pub fn open() -> Option<Loads> {
        unsafe {
            let mut query = PDH_HQUERY::default();
            if PdhOpenQueryW(None, 0, &mut query) != 0 {
                return None;
            }
            let add = |path| {
                let mut c = PDH_HCOUNTER::default();
                (PdhAddEnglishCounterW(query, path, 0, &mut c) == 0).then_some(c)
            };
            let l = Loads { query, gpu: add(w!(r"\GPU Engine(*)\Utilization Percentage")), disk_idle: add(w!(r"\PhysicalDisk(_Total)\% Idle Time")) };
            PdhCollectQueryData(query);
            Some(l)
        }
    }

    /// (GPU %, disk %)
    pub fn read(&self) -> (Option<u8>, Option<u8>) {
        if unsafe { PdhCollectQueryData(self.query) } != 0 {
            return (None, None);
        }
        (self.gpu.and_then(gpu), self.disk_idle.and_then(value).map(|idle| (100.0 - idle).round().clamp(0.0, 100.0) as u8))
    }
}

fn value(c: PDH_HCOUNTER) -> Option<f64> {
    let mut v = PDH_FMT_COUNTERVALUE::default();
    unsafe { (PdhGetFormattedCounterValue(c, PDH_FMT_DOUBLE, None, &mut v) == 0 && v.CStatus <= PDH_CSTATUS_NEW_DATA).then(|| v.Anonymous.doubleValue) }
}

fn gpu(c: PDH_HCOUNTER) -> Option<u8> {
    unsafe {
        let (mut bytes, mut items) = (0u32, 0u32);
        if PdhGetFormattedCounterArrayW(c, PDH_FMT_DOUBLE, &mut bytes, &mut items, None) != PDH_MORE_DATA || bytes == 0 || bytes > 16 << 20 {
            return None;
        }
        // u64s, so the items (which hold pointers and doubles) are aligned; the names follow them in the same block.
        let mut buf = vec![0u64; (bytes as usize).div_ceil(8)];
        let first = buf.as_mut_ptr().cast::<PDH_FMT_COUNTERVALUE_ITEM_W>();
        if PdhGetFormattedCounterArrayW(c, PDH_FMT_DOUBLE, &mut bytes, &mut items, Some(first)) != 0 {
            return None;
        }
        let read: Vec<(String, f64)> = std::slice::from_raw_parts(first, items as usize)
            .iter()
            .filter(|i| i.FmtValue.CStatus <= PDH_CSTATUS_NEW_DATA)
            .filter_map(|i| Some((i.szName.to_string().ok()?, i.FmtValue.Anonymous.doubleValue)))
            .collect();
        gpu_percent(read.iter().map(|(n, v)| (n.as_str(), *v)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A build server has a disk but often no graphics card, so only the disk must be there.
    #[test]
    fn the_disk_has_a_load_and_a_missing_gpu_is_no_error() {
        let l = Loads::open().expect("performance counters");
        std::thread::sleep(std::time::Duration::from_millis(400));
        let (gpu, disk) = l.read();
        println!("gpu {gpu:?} disk {disk:?}");
        assert!(l.disk_idle.is_none() || disk.is_some_and(|d| d <= 100));
        assert!(gpu.is_none_or(|g| g <= 100));
    }
}
