pub const MAX_ARGS_BYTES: usize = 4096;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ProcInfo {
    pub pid: i32,
    pub ppid: i32,
    pub uid: u32,
    pub started_us: u64,
    pub name: String,
    pub exe: String,
    pub args: String,
    pub bytes: u64,
    pub cpu_ns: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Signal {
    Term,
    Kill,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default)]
pub enum Pressure {
    #[default]
    Ok,
    Warn,
    Critical,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct MemoryState {
    pub total: u64,
    pub available: u64,
    pub swap_used: u64,
    pub pressure: Pressure,
}

pub(super) fn join_args<'a>(parts: impl Iterator<Item = &'a [u8]>) -> String {
    let mut out = String::new();
    for part in parts.filter(|p| !p.is_empty()) {
        if out.len() >= MAX_ARGS_BYTES {
            break;
        }
        if !out.is_empty() {
            out.push(' ');
        }
        let room = MAX_ARGS_BYTES.saturating_sub(out.len()).min(part.len());
        out.push_str(&String::from_utf8_lossy(&part[..room]));
    }
    out.trim_end().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wrappers::test_support::prop::*;

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(32))]

        #[test]
        fn joined_arguments_keep_order_and_stay_bounded(
            parts in collection::vec("[a-z/-]{0,900}", 0..12)
        ) {
            let joined = join_args(parts.iter().map(|p| p.as_bytes()));
            prop_assert!(joined.len() <= MAX_ARGS_BYTES);
            let full = parts
                .iter()
                .filter(|p| !p.is_empty())
                .cloned()
                .collect::<Vec<_>>()
                .join(" ");
            prop_assert!(full.starts_with(&joined));
        }
    }
}
