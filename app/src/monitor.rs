//! Memory/CPU of the app's whole process tree (browser, GPU, renderers), pushed to the UI.

use crate::events;
use serde_json::json;
use std::collections::HashSet;
use std::time::Duration;
use sysinfo::{MemoryRefreshKind, Pid, ProcessRefreshKind, ProcessesToUpdate, System};

pub async fn run() {
    let Ok(mut sys) = System::new() else { return };
    let me = Pid::from_u32(std::process::id());
    let kind = ProcessRefreshKind::nothing().with_memory().with_cpu();
    let mut ticker = tokio::time::interval(Duration::from_secs(3));
    loop {
        ticker.tick().await;
        if events::receivers() == 0 {
            continue;
        }
        sys.refresh_processes_specifics(ProcessesToUpdate::All, true, kind);
        sys.refresh_memory_specifics(MemoryRefreshKind::nothing().with_ram());
        // Collect our descendants (CEF spawns zygote, GPU, utility and renderer processes).
        let mut tree: HashSet<Pid> = HashSet::from([me]);
        loop {
            let before = tree.len();
            for (pid, p) in sys.processes() {
                // Linux threads show up as tasks sharing the parent's memory; skip them.
                if p.thread_kind().is_some() {
                    continue;
                }
                if p.parent().is_some_and(|pp| tree.contains(&pp)) {
                    tree.insert(*pid);
                }
            }
            if tree.len() == before {
                break;
            }
        }
        let (mut rss, mut cpu) = (0u64, 0f64);
        for pid in &tree {
            if let Some(p) = sys.process(*pid) {
                rss += p.memory();
                cpu += p.cpu_usage() as f64;
            }
        }
        let cores = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1) as f64;
        events::emit(
            "resources",
            json!({
                "rssMB": rss / 1_048_576, "cpuPercent": (cpu / cores * 10.0).round() / 10.0, "processes": tree.len(),
                "systemTotalMB": sys.total_memory() / 1_048_576, "systemAvailableMB": sys.available_memory() / 1_048_576,
            }),
        );
    }
}
