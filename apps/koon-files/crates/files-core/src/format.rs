//! Text for sizes and dates.

use std::time::SystemTime;

use jiff::{Timestamp, ToSpan, ZonedDateTime, tz::TimeZone};

/// `0 B`, `999 B`, `1.5 kB`, `24 MB`: decimal units, as disks are sold and as
/// the free space is shown.
pub fn size(bytes: u64) -> String {
    scaled(bytes, 1000, ["kB", "MB", "GB", "TB", "PB", "EB"])
}

/// `2.0 GiB`, `684 GiB`: binary units, as partitions are laid out. Only for
/// the name of a device that has none.
pub fn size_binary(bytes: u64) -> String {
    scaled(bytes, 1024, ["KiB", "MiB", "GiB", "TiB", "PiB", "EiB"])
}

fn scaled(bytes: u64, base: u32, units: [&str; 6]) -> String {
    if bytes < base.into() {
        return format!("{bytes} B");
    }
    let base = f64::from(base);
    let mut value = bytes as f64 / base;
    let mut unit = 0;
    // 999.95 would be rounded up to “1000”.
    while value >= base - 0.5 && unit < units.len() - 1 {
        value /= base;
        unit += 1;
    }
    if value < 9.95 {
        format!("{value:.1} {}", units[unit])
    } else {
        format!("{value:.0} {}", units[unit])
    }
}

/// `Today 14:05`, `Yesterday 09:12`, `3 Mar 2026`, in local time.
pub fn modified(time: SystemTime) -> String {
    Timestamp::try_from(time)
        .map(|t| relative(&t.to_zoned_datetime(TimeZone::system()), &ZonedDateTime::now()))
        .unwrap_or_default()
}

fn relative(time: &ZonedDateTime, now: &ZonedDateTime) -> String {
    if time.date() == now.date() {
        time.strftime("Today %H:%M").to_string()
    } else if now.date().checked_sub(1.day()).is_ok_and(|yesterday| time.date() == yesterday) {
        time.strftime("Yesterday %H:%M").to_string()
    } else {
        time.strftime("%-d %b %Y").to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes() {
        for (bytes, text) in [
            (0, "0 B"),
            (999, "999 B"),
            (1000, "1.0 kB"),
            (1536, "1.5 kB"),
            (24_300_000, "24 MB"),
            (999_999, "1.0 MB"),
            (684_000_000_000, "684 GB"),
            (u64::MAX, "18 EB"),
        ] {
            assert_eq!(size(bytes), text);
        }
        for (bytes, text) in [
            (1023, "1023 B"),
            (1024, "1.0 KiB"),
            (2 << 30, "2.0 GiB"),
            ((1 << 30) - 1, "1.0 GiB"),
            (734_422_630_400, "684 GiB"),
            (u64::MAX, "16 EiB"),
        ] {
            assert_eq!(size_binary(bytes), text);
        }
    }

    #[test]
    fn dates() {
        let now: ZonedDateTime = "2026-03-01T08:00[UTC]".parse().unwrap();
        let at = |s: &str| relative(&s.parse().unwrap(), &now);
        assert_eq!(at("2026-03-01T00:05[UTC]"), "Today 00:05");
        assert_eq!(at("2026-02-28T23:59[UTC]"), "Yesterday 23:59");
        assert_eq!(at("2026-02-27T10:00[UTC]"), "27 Feb 2026");
        assert_eq!(at("2026-03-02T10:00[UTC]"), "2 Mar 2026");
    }
}
