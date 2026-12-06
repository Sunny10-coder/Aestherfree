//! Date arithmetic for "days until" style launcher queries.
//!
//! Uses the Howard Hinnant civil-from-days algorithm, which is exact for the whole
//! proleptic Gregorian range and needs no dependencies.

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Date {
    pub year: i32,
    pub month: u32,
    pub day: u32,
}

impl Date {
    pub const fn new(year: i32, month: u32, day: u32) -> Self {
        Self { year, month, day }
    }

    pub fn parse_iso(s: &str) -> Option<Date> {
        let mut parts = s.trim().split('-');
        let year: i32 = parts.next()?.parse().ok()?;
        let month: u32 = parts.next()?.parse().ok()?;
        let day: u32 = parts.next()?.parse().ok()?;
        if parts.next().is_some() || !(1..=12).contains(&month) || !(1..=31).contains(&day) {
            return None;
        }
        Some(Date::new(year, month, day))
    }

    /// Days since 1970-01-01 (negative before the epoch).
    pub fn to_days(self) -> i64 {
        let y = if self.month <= 2 {
            self.year - 1
        } else {
            self.year
        } as i64;
        let era = if y >= 0 { y } else { y - 399 } / 400;
        let yoe = y - era * 400;
        let m = self.month as i64;
        let d = self.day as i64;
        let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
        let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
        era * 146_097 + doe - 719_468
    }

    pub fn from_days(days: i64) -> Date {
        let z = days + 719_468;
        let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
        let doe = z - era * 146_097;
        let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
        let y = yoe + era * 400;
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
        let mp = (5 * doy + 2) / 153;
        let d = doy - (153 * mp + 2) / 5 + 1;
        let m = if mp < 10 { mp + 3 } else { mp - 9 };
        Date::new((if m <= 2 { y + 1 } else { y }) as i32, m as u32, d as u32)
    }

    /// 0 = Sunday .. 6 = Saturday.
    pub fn weekday(self) -> u32 {
        (((self.to_days() % 7) + 11) % 7) as u32
    }

    pub fn weekday_name(self) -> &'static str {
        [
            "Sunday",
            "Monday",
            "Tuesday",
            "Wednesday",
            "Thursday",
            "Friday",
            "Saturday",
        ][self.weekday() as usize]
    }

    pub fn add_days(self, days: i64) -> Date {
        Date::from_days(self.to_days() + days)
    }

    pub fn days_until(self, target: Date) -> i64 {
        target.to_days() - self.to_days()
    }

    pub fn humanize_delta(days: i64) -> String {
        match days {
            0 => "today".into(),
            1 => "tomorrow".into(),
            -1 => "yesterday".into(),
            d if d > 1 => format!("in {d} days"),
            d => format!("{} days ago", -d),
        }
    }
}

/// Parse phrases the launcher understands:
/// `days until 2027-03-01`, `in 3 days`, `date +30`.
pub fn parse_date_query(input: &str, today: Date) -> Option<String> {
    let lower = input.trim().to_lowercase();
    if let Some(rest) = lower
        .strip_prefix("days until ")
        .or_else(|| lower.strip_prefix("until "))
    {
        let target = Date::parse_iso(rest)?;
        let d = today.days_until(target);
        return Some(format!("{} ({})", Date::humanize_delta(d), target.ymd()));
    }
    if let Some(rest) = lower.strip_prefix("in ") {
        let mut parts = rest.split_whitespace();
        let n: i64 = parts.next()?.parse().ok()?;
        let unit = parts.next().unwrap_or("days");
        let days = match unit.trim_end_matches('s') {
            "day" => n,
            "week" => n * 7,
            "month" => n * 30,
            "year" => n * 365,
            _ => return None,
        };
        let target = today.add_days(days);
        return Some(format!("{} ({})", target.ymd(), target.weekday_name()));
    }
    if let Some(rest) = lower.strip_prefix("date +") {
        let n: i64 = rest.trim().parse().ok()?;
        let target = today.add_days(n);
        return Some(target.ymd());
    }
    None
}

impl Date {
    pub fn ymd(self) -> String {
        format!("{:04}-{:02}-{:02}", self.year, self.month, self.day)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn epoch_and_known_dates() {
        assert_eq!(Date::new(1970, 1, 1).to_days(), 0);
        assert_eq!(Date::new(2000, 1, 1).to_days(), 10957);
        assert_eq!(Date::new(2024, 2, 29).to_days(), 19782);
        for d in [0, 10957, 19782, -365, 30000] {
            assert_eq!(Date::from_days(d).to_days(), d);
        }
    }

    #[test]
    fn weekdays_are_correct() {
        assert_eq!(Date::new(2026, 12, 6).weekday_name(), "Sunday");
        assert_eq!(Date::new(2000, 1, 1).weekday_name(), "Saturday");
        assert_eq!(Date::new(1970, 1, 1).weekday_name(), "Thursday");
    }

    #[test]
    fn leap_years_are_handled() {
        let a = Date::new(2024, 2, 28);
        assert_eq!(a.add_days(1), Date::new(2024, 2, 29));
        assert_eq!(a.add_days(2), Date::new(2024, 3, 1));
        let b = Date::new(2023, 2, 28);
        assert_eq!(b.add_days(1), Date::new(2023, 3, 1));
    }

    #[test]
    fn parses_iso_and_rejects_garbage() {
        assert_eq!(Date::parse_iso("2027-03-01"), Some(Date::new(2027, 3, 1)));
        assert_eq!(Date::parse_iso("2027-13-01"), None);
        assert_eq!(Date::parse_iso("2027-03"), None);
        assert_eq!(Date::parse_iso("not-a-date"), None);
    }

    #[test]
    fn natural_language_queries() {
        let today = Date::new(2026, 12, 6);
        let out = parse_date_query("days until 2027-01-01", today).unwrap();
        assert!(out.contains("in 26 days"), "{out}");
        let out = parse_date_query("in 2 weeks", today).unwrap();
        assert!(out.contains("2026-12-20"), "{out}");
        assert!(parse_date_query("hello", today).is_none());
    }

    #[test]
    fn humanized_deltas() {
        assert_eq!(Date::humanize_delta(0), "today");
        assert_eq!(Date::humanize_delta(1), "tomorrow");
        assert_eq!(Date::humanize_delta(5), "in 5 days");
        assert_eq!(Date::humanize_delta(-3), "3 days ago");
    }
}
