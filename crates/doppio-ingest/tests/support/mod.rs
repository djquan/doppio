use std::time::Duration;

/// The processor time of this thread. A limit on it holds on a busy computer too.
pub struct CpuTime(Duration);

impl CpuTime {
    pub fn start() -> Self {
        Self(used())
    }

    pub fn elapsed(&self) -> Duration {
        used() - self.0
    }
}

fn used() -> Duration {
    let stat = std::fs::read_to_string("/proc/thread-self/schedstat").unwrap();
    Duration::from_nanos(stat.split(' ').next().unwrap().parse().unwrap())
}
