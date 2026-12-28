//! Local dates, as people and models write them.
use chrono::{Days, Local, NaiveDate, NaiveDateTime, NaiveTime, TimeZone};

/// `2026-12-23 19:05`
pub fn show(at_ms: u64) -> String {
    i64::try_from(at_ms)
        .ok()
        .and_then(|ms| Local.timestamp_millis_opt(ms).single())
        .map_or_else(String::new, |t| t.format("%Y-%m-%d %H:%M").to_string())
}

/// Start and end of what the text names: a whole day, or one minute.
pub fn parse(text: &str) -> Result<(u64, u64), String> {
    let text = text.trim();
    let today = Local::now().date_naive();
    let day = match text.to_ascii_lowercase().as_str() {
        "today" => Some(today),
        "yesterday" => today.checked_sub_days(Days::new(1)),
        _ => NaiveDate::parse_from_str(text, "%Y-%m-%d").ok(),
    };
    let range = match day {
        Some(day) => day.checked_add_days(Days::new(1)).and_then(|next| {
            Some((
                ms(day.and_time(NaiveTime::MIN))?,
                ms(next.and_time(NaiveTime::MIN))?,
            ))
        }),
        None => ["%Y-%m-%d %H:%M", "%Y-%m-%dT%H:%M", "%Y-%m-%dT%H:%M:%S"]
            .iter()
            .find_map(|format| NaiveDateTime::parse_from_str(text, format).ok())
            .and_then(ms)
            .map(|start| (start, start + 60_000)),
    };
    range.ok_or_else(|| {
        format!("{text:?} is not a time Skulltape understands. Use today, yesterday, 2026-12-23 or 2026-12-23 19:05, in local time.")
    })
}

fn ms(local: NaiveDateTime) -> Option<u64> {
    // An hour that a clock change skipped does not exist; one hour later does.
    let at = Local.from_local_datetime(&local).earliest().or_else(|| {
        Local
            .from_local_datetime(&(local + chrono::Duration::hours(1)))
            .earliest()
    })?;
    at.timestamp_millis().try_into().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates() {
        let (start, end) = parse("2026-12-23").unwrap();
        assert_eq!(
            (show(start), end - start),
            ("2026-12-23 00:00".into(), 24 * 3_600_000)
        );
        let (at, _) = parse("2026-12-23 19:05").unwrap();
        assert_eq!(show(at), "2026-12-23 19:05");
        assert_eq!(parse("2026-12-23T19:05").unwrap().0, at);
        let (yesterday, today) = (parse("yesterday").unwrap(), parse("Today").unwrap());
        assert_eq!(yesterday.1, today.0);
        assert!(parse("last week").unwrap_err().contains("today, yesterday"));
        assert!(parse("1901-01-01").is_err());
    }
}
