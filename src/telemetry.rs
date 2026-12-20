use crate::performance::PerformanceCounters;
use std::{
    collections::VecDeque,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::Duration,
};
use sysinfo::{Disks, System};

pub const MAX_HISTORY: usize = 120;

#[derive(Clone, Debug)]
pub struct DiskUsage {
    pub name: String,
    pub total: u64,
    pub used: u64,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Sample {
    pub cpu: Option<f32>,
    pub gpu: Option<f32>,
    pub disk_activity: Option<f32>,
}

#[derive(Clone, Debug, Default)]
pub struct Snapshot {
    pub current: Sample,
    pub disks: Vec<DiskUsage>,
    pub history: VecDeque<Sample>,
}

/// The monitoring thread takes a sample once per second; the UI reads snapshots
/// without ever waiting on the Windows performance APIs or disk enumeration.
pub struct Monitor {
    state: Arc<Mutex<Snapshot>>,
    stopped: Arc<AtomicBool>,
    worker: Option<thread::JoinHandle<()>>,
}

impl Monitor {
    pub fn start() -> Self {
        let state = Arc::new(Mutex::new(Snapshot::default()));
        let stopped = Arc::new(AtomicBool::new(false));
        let worker = {
            let state = state.clone();
            let stopped = stopped.clone();
            thread::spawn(move || {
                let mut system = System::new();
                system.refresh_cpu_usage();
                let mut disks = Disks::new();
                let mut counters = PerformanceCounters::new();
                let mut ticks = 0u64;
                while !stopped.load(Ordering::Relaxed) {
                    thread::park_timeout(Duration::from_secs(1));
                    if stopped.load(Ordering::Relaxed) {
                        break;
                    }
                    system.refresh_cpu_usage();
                    if counters.is_none() && ticks % 15 == 0 {
                        counters = PerformanceCounters::new();
                    }
                    let (gpu, disk_activity) =
                        counters.as_ref().map_or((None, None), |c| c.sample());
                    let current = Sample {
                        cpu: Some(system.global_cpu_usage().clamp(0.0, 100.0)),
                        gpu,
                        disk_activity,
                    };
                    // Capacity changes slowly; hot-plugged drives are found on each refresh.
                    let capacity = if ticks % 5 == 0 {
                        disks.refresh(true);
                        let mut list: Vec<_> = disks
                            .list()
                            .iter()
                            .filter(|d| d.total_space() > 0)
                            .map(|d| DiskUsage {
                                name: d.mount_point().display().to_string(),
                                total: d.total_space(),
                                used: d.total_space().saturating_sub(d.available_space()),
                            })
                            .collect();
                        list.sort_by(|a, b| a.name.cmp(&b.name));
                        Some(list)
                    } else {
                        None
                    };
                    let mut s = state.lock().unwrap();
                    s.current = current;
                    if let Some(disks) = capacity {
                        s.disks = disks;
                    }
                    s.history.push_back(current);
                    if s.history.len() > MAX_HISTORY {
                        s.history.pop_front();
                    }
                    ticks += 1;
                }
            })
        };
        Self {
            state,
            stopped,
            worker: Some(worker),
        }
    }

    pub fn snapshot(&self) -> Snapshot {
        self.state.lock().unwrap().clone()
    }
}

impl Drop for Monitor {
    fn drop(&mut self) {
        self.stopped.store(true, Ordering::Relaxed);
        if let Some(worker) = self.worker.take() {
            worker.thread().unpark();
            let _ = worker.join();
        }
    }
}
