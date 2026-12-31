#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Tally {
    pub items: usize,
    pub bytes: u64,
}

impl Tally {
    pub fn of(sizes: impl Iterator<Item = u64>) -> Self {
        sizes.fold(Self::default(), |sum, bytes| Self {
            items: sum.items + 1,
            bytes: sum.bytes.saturating_add(bytes),
        })
    }

    pub fn text(&self) -> String {
        let plural = if self.items == 1 { "" } else { "s" };
        format!("{} item{plural}, {}", self.items, compact_size(self.bytes))
    }
}

pub fn human_size(bytes: u64) -> String {
    const KB: u64 = 1024;
    const MB: u64 = 1024 * KB;
    const GB: u64 = 1024 * MB;
    if bytes >= GB {
        format!("{:.2} GB", bytes as f64 / GB as f64)
    } else if bytes >= MB {
        format!("{:.2} MB", bytes as f64 / MB as f64)
    } else if bytes >= KB {
        format!("{:.1} KB", bytes as f64 / KB as f64)
    } else {
        format!("{} B", bytes)
    }
}

pub fn compact_size(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut v = bytes as f64;
    let mut i = 0;
    while v >= 1024.0 && i < UNITS.len() - 1 {
        v /= 1024.0;
        i += 1;
    }
    if i == 0 || v >= 100.0 {
        format!("{:.0}{}", v, UNITS[i])
    } else {
        let s = format!("{:.1}", v);
        let s = s.strip_suffix(".0").unwrap_or(&s).to_string();
        format!("{s}{}", UNITS[i])
    }
}

pub fn parse_size(text: &str) -> Option<u64> {
    let t = text.trim().to_ascii_uppercase();
    let split = t
        .find(|c: char| !(c.is_ascii_digit() || c == '.'))
        .unwrap_or(t.len());
    let (num, unit) = t.split_at(split);
    let mult: u64 = match unit.trim() {
        "" | "B" => 1,
        "K" | "KB" => 1 << 10,
        "M" | "MB" => 1 << 20,
        "G" | "GB" => 1 << 30,
        "T" | "TB" => 1 << 40,
        _ => return None,
    };
    if !num.is_empty() && !num.contains('.') {
        return num.parse::<u64>().ok()?.checked_mul(mult);
    }
    let n: f64 = num.parse().ok()?;
    let scaled = (n * mult as f64).round();
    if n < 0.0 || !scaled.is_finite() || scaled > u64::MAX as f64 {
        return None;
    }
    Some(scaled as u64)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wrappers::test_support::prop::*;

    #[test]
    fn zero_bytes_formats_as_zero_b() {
        assert_eq!(human_size(0), "0 B");
        assert_eq!(compact_size(0), "0B");
    }

    #[test]
    fn compact_and_human_size_tables_and_parse_units() {
        assert_eq!(compact_size(0), "0B");
        assert_eq!(compact_size(512 << 20), "512MB");
        assert_eq!(compact_size(20 << 30), "20GB");
        assert_eq!(compact_size((12 << 30) + (300 << 20)), "12.3GB");

        assert_eq!(human_size(0), "0 B");
        assert_eq!(human_size(1023), "1023 B");
        assert_eq!(human_size(1024), "1.0 KB");
        assert_eq!(human_size(1024 * 1024), "1.00 MB");
        assert_eq!(human_size(3 * 1024 * 1024 * 1024), "3.00 GB");

        assert_eq!(parse_size("20GB"), Some(20 << 30));
        assert_eq!(parse_size("20gb"), Some(20 << 30));
        assert_eq!(parse_size("1.5TB"), Some(3 << 39));
        assert_eq!(parse_size("500 MB"), Some(500 << 20));
        assert_eq!(parse_size("4096"), Some(4096));
        assert_eq!(parse_size("ten"), None);
        assert_eq!(parse_size("5XB"), None);
    }

    proptest! {
        #[test]
        fn compact_size_round_trips_through_parse_within_unit_step(n in 0u64..(1u64 << 42)) {
            let formatted = compact_size(n);
            let parsed = parse_size(&formatted).unwrap();
            if n < 1024 {
                prop_assert_eq!(parsed, n);
            } else {
                let diff = parsed.abs_diff(n);
                prop_assert!(diff <= (n / 15).max(1024), "n={n} fmt={formatted} parsed={parsed}");
            }
        }
    }
}
