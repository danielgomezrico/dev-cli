use std::ffi::c_int;
use std::mem::size_of;

use super::proc_types::{join_args, MemoryState, Pressure, ProcInfo};
use super::sys::mac;
pub(super) use super::sys::mac::{started_us, usage};

const ARGS_BUFFER_BYTES: usize = 1 << 20;

pub(super) fn list(own_uid: u32) -> Vec<ProcInfo> {
    let mut buffer = vec![0u8; ARGS_BUFFER_BYTES];
    mac::all_pids()
        .into_iter()
        .filter_map(|pid| read_one(pid, own_uid, &mut buffer))
        .collect()
}

fn read_one(pid: i32, own_uid: u32, buffer: &mut [u8]) -> Option<ProcInfo> {
    let short = mac::short_info(pid).filter(|s| !s.is_zombie)?;
    let mut out = ProcInfo {
        pid,
        ppid: short.ppid,
        uid: short.uid,
        name: short.name,
        ..ProcInfo::default()
    };
    if out.uid == own_uid {
        out.started_us = started_us(pid)?;
        (out.bytes, out.cpu_ns) = usage(pid).unwrap_or_default();
        if let Some((exe, args)) = mac::raw_args(pid, buffer).and_then(parse_args) {
            out.exe = exe;
            out.args = args;
        }
    }
    Some(out)
}

fn parse_args(raw: &[u8]) -> Option<(String, String)> {
    let (head, rest) = raw.split_at_checked(size_of::<c_int>())?;
    let argc = c_int::from_ne_bytes(head.try_into().ok()?).max(0) as usize;
    let exe_end = rest.iter().position(|b| *b == 0)?;
    let exe = String::from_utf8_lossy(&rest[..exe_end]).into_owned();
    let after = &rest[exe_end..];
    let first = after.iter().position(|b| *b != 0).unwrap_or(after.len());
    let args = join_args(after[first..].split(|b| *b == 0).take(argc));
    Some((exe, args))
}

pub(super) fn memory() -> MemoryState {
    let total = mac::number_u64(c"hw.memsize").unwrap_or(0);
    let free_pct = mac::number_i32(c"kern.memorystatus_level")
        .unwrap_or(0)
        .clamp(0, 100) as u64;
    let swap = mac::swap_used().unwrap_or(0);
    let pressure = match mac::number_i32(c"kern.memorystatus_vm_pressure_level") {
        Some(4) => Pressure::Critical,
        Some(2) => Pressure::Warn,
        _ => Pressure::Ok,
    };
    MemoryState {
        total,
        available: total / 100 * free_pct,
        swap_used: swap,
        pressure,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn argument_block_yields_program_and_only_argc_words() {
        let mut raw = 2i32.to_ne_bytes().to_vec();
        raw.extend(b"/usr/bin/node\0\0\0node\0server.js\0TOKEN=hidden\0");
        assert_eq!(
            parse_args(&raw),
            Some(("/usr/bin/node".into(), "node server.js".into()))
        );
        assert_eq!(parse_args(&[1, 0]), None);
    }
}
