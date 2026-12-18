//! One system and (optionally) one process. Bytes, and percentages of all logical CPUs.
#[derive(Clone, Copy, Default, PartialEq)]
pub struct Usage {
    pub total: u64,
    pub used: u64,
    pub cpu: Option<f64>,
    pub cores: usize,
    pub process_bytes: Option<u64>,
    pub process_cpu: Option<f64>,
}

impl Usage {
    pub fn memory_percent(self) -> Option<f64> {
        (self.used > 0 && self.used <= self.total)
            .then(|| 100. * self.used as f64 / self.total as f64)
    }

    pub fn memory(self) -> String {
        if self.memory_percent().is_none() {
            return "—".into();
        }
        const GIB: f64 = (1 << 30) as f64;
        format!(
            "{:.1} / {:.1} GiB",
            self.used as f64 / GIB,
            self.total as f64 / GIB
        )
    }
}

pub fn percent(value: Option<f64>) -> String {
    match value.filter(|v| v.is_finite()) {
        Some(v) if v > 0. && v < 0.05 => "<0.1%".into(),
        Some(v) => format!("{:.1}%", v.clamp(0., 100.)),
        None => "—".into(),
    }
}

pub fn mib(bytes: Option<u64>) -> String {
    match bytes {
        Some(n) if n > 0 => format!("{:.1} MiB", n as f64 / (1 << 20) as f64),
        _ => "—".into(),
    }
}

#[cfg(not(any(target_os = "ios", target_os = "android")))]
pub mod desktop {
    use super::Usage;
    use sysinfo::{MemoryRefreshKind, Pid, ProcessRefreshKind, ProcessesToUpdate, System};

    #[derive(Default)]
    pub struct Monitor {
        system: System,
        sampled: bool,
    }

    impl Monitor {
        pub fn read(&mut self, pid: Option<u32>) -> Usage {
            let sys = &mut self.system;
            sys.refresh_memory_specifics(MemoryRefreshKind::nothing().with_ram());
            sys.refresh_cpu_usage();
            let cores = sys.cpus().len();
            // CPU times need two observations. A single read can reflect uptime.
            let ready = self.sampled && cores > 0;
            self.sampled = cores > 0;
            let mut usage = Usage {
                total: sys.total_memory(),
                used: sys.used_memory(),
                cpu: ready.then(|| f64::from(sys.global_cpu_usage()).clamp(0., 100.)),
                cores,
                ..Usage::default()
            };
            if let Some(pid) = pid.map(Pid::from_u32) {
                sys.refresh_processes_specifics(
                    ProcessesToUpdate::Some(&[pid]),
                    true,
                    ProcessRefreshKind::nothing()
                        .without_tasks()
                        .with_memory()
                        .with_cpu(),
                );
                if let Some(process) = sys.process(pid) {
                    usage.process_bytes = Some(process.memory());
                    usage.process_cpu = ready
                        .then(|| (f64::from(process.cpu_usage()) / cores as f64).clamp(0., 100.));
                }
            }
            usage
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn memory_rejects_missing_and_inconsistent_readings() {
        let mut u = Usage::default();
        assert_eq!(u.memory_percent(), None);
        u.total = 4 << 30;
        u.used = 5 << 30;
        assert_eq!(u.memory(), "—");
        u.used = 3 << 30;
        assert_eq!(u.memory_percent(), Some(75.));
        assert_eq!(u.memory(), "3.0 / 4.0 GiB");
        assert_eq!(mib(Some(81 << 20)), "81.0 MiB");
        assert_eq!(percent(Some(0.03)), "<0.1%");
        assert_eq!(percent(Some(0.)), "0.0%");
        assert_eq!(percent(None), "—");
    }

    #[test]
    #[cfg(not(any(target_os = "ios", target_os = "android")))]
    fn desktop_samples_this_process_and_system() {
        let mut monitor = desktop::Monitor::default();
        let pid = Some(std::process::id());
        let initial = monitor.read(pid);
        assert!(initial.cpu.is_none() && initial.process_cpu.is_none());
        std::thread::sleep(
            sysinfo::MINIMUM_CPU_UPDATE_INTERVAL + std::time::Duration::from_millis(100),
        );
        let next = monitor.read(pid);
        assert!(next.cores > 0 && next.process_bytes.unwrap() > 0);
        for p in [next.memory_percent(), next.cpu, next.process_cpu] {
            assert!((0.0..=100.0).contains(&p.unwrap()));
        }
    }
}
