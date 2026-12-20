use std::{collections::HashMap, ptr};
use windows_sys::Win32::System::Performance::*;

// PDH reports process/engine pairs. Add usage for processes sharing an engine,
// then choose the busiest engine (the same utilization interpretation as Task Manager).
pub struct PerformanceCounters {
    query: PDH_HQUERY,
    gpu: PDH_HCOUNTER,
    disk: PDH_HCOUNTER,
}

impl PerformanceCounters {
    pub fn new() -> Option<Self> {
        unsafe {
            let mut query = ptr::null_mut();
            if PdhOpenQueryW(ptr::null(), 0, &mut query) != 0 {
                return None;
            }
            let add = |name: &str| {
                let mut handle = ptr::null_mut();
                let wide: Vec<_> = name.encode_utf16().chain(Some(0)).collect();
                if PdhAddEnglishCounterW(query, wide.as_ptr(), 0, &mut handle) != 0 {
                    return ptr::null_mut();
                }
                handle
            };
            let gpu = add(r"\GPU Engine(*)\Utilization Percentage");
            let disk = add(r"\PhysicalDisk(*)\% Disk Time");
            PdhCollectQueryData(query);
            Some(Self { query, gpu, disk })
        }
    }

    pub fn sample(&self) -> (Option<f32>, Option<f32>) {
        if unsafe { PdhCollectQueryData(self.query) } != 0 {
            return (None, None);
        }
        let mut engines: HashMap<String, f64> = HashMap::new();
        if let Some(items) = values(self.gpu) {
            for (name, value) in items {
                // The luid suffix identifies a physical adapter/engine across processes.
                let engine = name
                    .split_once("luid_")
                    .map_or(name.as_str(), |(_, suffix)| suffix);
                *engines.entry(engine.to_owned()).or_default() += value;
            }
        }
        let gpu = engines.into_values().reduce(f64::max).map(percent);
        let disk = values(self.disk).and_then(|items| {
            items
                .into_iter()
                .filter(|(name, _)| name != "_Total")
                .map(|(_, value)| value)
                .reduce(f64::max)
                .map(percent)
        });
        (gpu, disk)
    }
}

fn percent(value: f64) -> f32 {
    value.clamp(0.0, 100.0) as f32
}

fn values(counter: PDH_HCOUNTER) -> Option<Vec<(String, f64)>> {
    if counter.is_null() {
        return None;
    }
    unsafe {
        let (mut bytes, mut count) = (0, 0);
        if PdhGetFormattedCounterArrayW(
            counter,
            PDH_FMT_DOUBLE,
            &mut bytes,
            &mut count,
            ptr::null_mut(),
        ) != PDH_MORE_DATA
            || bytes == 0
        {
            return None;
        }
        // Allocate aligned storage for both the array and the embedded UTF-16 names.
        for _ in 0..3 {
            let mut storage = vec![0usize; (bytes as usize).div_ceil(size_of::<usize>())];
            let ptr = storage.as_mut_ptr().cast::<PDH_FMT_COUNTERVALUE_ITEM_W>();
            let status =
                PdhGetFormattedCounterArrayW(counter, PDH_FMT_DOUBLE, &mut bytes, &mut count, ptr);
            if status == PDH_MORE_DATA {
                continue;
            }
            if status != 0 {
                return None;
            }
            let items = std::slice::from_raw_parts(ptr, count as usize);
            return Some(
                items
                    .iter()
                    .filter_map(|item| {
                        let value = item.FmtValue.Anonymous.doubleValue;
                        if item.FmtValue.CStatus > 1 || !value.is_finite() || item.szName.is_null()
                        {
                            return None;
                        }
                        let len = (0..).take_while(|i| *item.szName.add(*i) != 0).count();
                        let name =
                            String::from_utf16_lossy(std::slice::from_raw_parts(item.szName, len));
                        Some((name, value.max(0.0)))
                    })
                    .collect(),
            );
        }
    }
    None
}

impl Drop for PerformanceCounters {
    fn drop(&mut self) {
        unsafe {
            PdhCloseQuery(self.query);
        }
    }
}
