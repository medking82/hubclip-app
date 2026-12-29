//! Lines for the log, each with its time.
use std::time::{SystemTime, UNIX_EPOCH};

/// Writes one line, with the time in UTC.
#[macro_export]
macro_rules! log {
    ($($part:tt)*) => {
        eprintln!("{}{}", $crate::log::time(), format_args!($($part)*))
    };
}

pub fn time() -> String {
    let since = SystemTime::now().duration_since(UNIX_EPOCH);
    format!("{} ", utc(since.unwrap_or_default().as_millis() as u64))
}

fn utc(ms: u64) -> String {
    let (days, ms) = (ms / 86_400_000, ms % 86_400_000);
    // Years start in March here, so that a leap day comes last.
    let days = days + 719_468;
    let (era, day) = (days / 146_097, days % 146_097);
    let year = (day - day / 1460 + day / 36_524 - day / 146_096) / 365;
    let day = day - (365 * year + year / 4 - year / 100);
    let month = (5 * day + 2) / 153;
    let day = day - (153 * month + 2) / 5 + 1;
    let month = if month < 10 { month + 3 } else { month - 9 };
    let year = era * 400 + year + u64::from(month <= 2);
    let (s, ms) = (ms / 1000, ms % 1000);
    let (h, m, s) = (s / 3600, s / 60 % 60, s % 60);
    format!("{year}-{month:02}-{day:02} {h:02}:{m:02}:{s:02}.{ms:03}Z")
}

#[cfg(test)]
mod tests {
    use super::utc;

    #[test]
    fn times_are_right_around_leap_days_and_new_year() {
        for (seconds, expected) in [
            (0, "1970-01-01 00:00:00.007Z"),
            (951_782_399, "2000-02-28 23:59:59.007Z"),
            (951_782_400, "2000-02-29 00:00:00.007Z"),
            (1_798_675_199, "2026-12-30 23:59:59.007Z"),
            (1_798_761_600, "2027-01-01 00:00:00.007Z"),
            (4_107_542_400, "2100-03-01 00:00:00.007Z"),
        ] {
            assert_eq!(utc(seconds * 1000 + 7), expected);
        }
    }
}
