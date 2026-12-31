use std::fs;
use std::os::unix::fs::MetadataExt;

use super::proc_types::{join_args, MemoryState, Pressure, ProcInfo};
use super::sys::ticks_per_second;

pub(super) fn list(own_uid: u32) -> Vec<ProcInfo> {
    let boot_us = boot_time_us();
    let Ok(entries) = fs::read_dir("/proc") else {
        return Vec::new();
    };
    entries
        .flatten()
        .filter_map(|e| e.file_name().to_str()?.parse::<i32>().ok())
        .filter_map(|pid| read_one(pid, own_uid, boot_us))
        .collect()
}

fn read_one(pid: i32, own_uid: u32, boot_us: u64) -> Option<ProcInfo> {
    let stat = Stat::read(pid)?;
    let uid = fs::metadata(format!("/proc/{pid}")).ok()?.uid();
    let mut out = ProcInfo {
        pid,
        ppid: stat.ppid,
        uid,
        started_us: boot_us + stat.start_us(),
        cpu_ns: stat.cpu_ns(),
        name: stat.name,
        ..ProcInfo::default()
    };
    if uid == own_uid {
        out.bytes = memory_of(pid);
        out.exe = fs::read_link(format!("/proc/{pid}/exe"))
            .map(|p| p.display().to_string())
            .unwrap_or_default();
        let raw = fs::read(format!("/proc/{pid}/cmdline")).unwrap_or_default();
        out.args = join_args(raw.split(|b| *b == 0));
    }
    Some(out)
}

struct Stat {
    name: String,
    ppid: i32,
    cpu: u64,
    start_ticks: u64,
}

impl Stat {
    fn read(pid: i32) -> Option<Self> {
        Self::parse(&fs::read_to_string(format!("/proc/{pid}/stat")).ok()?)
    }

    fn parse(text: &str) -> Option<Self> {
        let (head, tail) = text.rsplit_once(')')?;
        let name = head.split_once('(')?.1.to_string();
        let fields: Vec<&str> = tail.split_whitespace().collect();
        if *fields.first()? == "Z" {
            return None;
        }
        let number = |i: usize| fields.get(i).and_then(|f| f.parse::<u64>().ok());
        Some(Self {
            name,
            ppid: number(1)? as i32,
            cpu: number(11)? + number(12)?,
            start_ticks: number(19)?,
        })
    }

    fn start_us(&self) -> u64 {
        self.start_ticks * 1_000_000 / ticks_per_second()
    }

    fn cpu_ns(&self) -> u64 {
        self.cpu * 1_000_000_000 / ticks_per_second()
    }
}

fn boot_time_us() -> u64 {
    fs::read_to_string("/proc/stat")
        .ok()
        .and_then(|t| {
            t.lines()
                .find_map(|l| l.strip_prefix("btime ")?.trim().parse::<u64>().ok())
        })
        .unwrap_or(0)
        * 1_000_000
}

fn field_bytes(text: &str, name: &str) -> u64 {
    text.lines()
        .find_map(|l| l.strip_prefix(name)?.strip_prefix(':'))
        .and_then(|v| v.split_whitespace().next()?.parse::<u64>().ok())
        .unwrap_or(0)
        * 1024
}

fn memory_of(pid: i32) -> u64 {
    fs::read_to_string(format!("/proc/{pid}/smaps_rollup"))
        .map(|t| field_bytes(&t, "Pss") + field_bytes(&t, "SwapPss"))
        .unwrap_or(0)
}

pub(super) fn started_us(pid: i32) -> Option<u64> {
    Some(boot_time_us() + Stat::read(pid)?.start_us())
}

pub(super) fn usage(pid: i32) -> Option<(u64, u64)> {
    Some((memory_of(pid), Stat::read(pid)?.cpu_ns()))
}

pub(super) fn memory() -> MemoryState {
    let text = fs::read_to_string("/proc/meminfo").unwrap_or_default();
    let total = field_bytes(&text, "MemTotal");
    let available = field_bytes(&text, "MemAvailable").min(total);
    let swap_used = field_bytes(&text, "SwapTotal").saturating_sub(field_bytes(&text, "SwapFree"));
    let pressure = match available.saturating_mul(100).checked_div(total) {
        Some(0..=4) => Pressure::Critical,
        Some(5..=14) => Pressure::Warn,
        _ => Pressure::Ok,
    };
    MemoryState {
        total,
        available,
        swap_used,
        pressure,
    }
}
