//! Times as the service writes them. The crate has no clock: the caller
//! passes the time in, as seconds since 1970.

/// Seconds since 1970 as `2026-11-12T15:06:03.000Z`.
#[allow(clippy::arithmetic_side_effects, clippy::cast_possible_wrap)]
// The civil-calendar conversion of a clock reading far from any limit, with
// every step bounded by the calendar.
pub fn iso(secs: u64) -> String {
    let days = (secs / 86_400) as i64;
    let rest = secs % 86_400;
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}.000Z",
        rest / 3_600,
        rest % 3_600 / 60,
        rest % 60
    )
}

/// The time of an HTTP `Date` header, such as `Wed, 23 Dec 2026 12:11:22 GMT`.
pub(crate) fn http_date(text: &str) -> Option<u64> {
    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let mut words = text.split_ascii_whitespace().skip(1);
    let day = words.next()?;
    let name = words.next()?;
    let month = MONTHS.iter().position(|known| *known == name)?;
    let (year, clock) = (words.next()?, words.next()?);
    if words.next() != Some("GMT") {
        return None;
    }
    parse(&format!(
        "{year}-{:02}-{day}T{clock}Z",
        month.saturating_add(1)
    ))
}

/// The same time however the service wrote it: `Z` or `+00:00`, with or
/// without a fraction of zeros, in either case of the letters.
pub(crate) fn moment(text: &str) -> String {
    let text = text.trim().to_ascii_uppercase();
    let text = match text.strip_suffix("+00:00") {
        Some(head) => format!("{head}Z"),
        None => text,
    };
    let Some((head, tail)) = text.split_once('.') else {
        return text;
    };
    match tail.strip_suffix('Z') {
        Some(digits) if !digits.is_empty() && digits.bytes().all(|digit| digit == b'0') => {
            format!("{head}Z")
        }
        _ => text,
    }
}

/// A UTC time of the service as seconds since 1970; a fraction is dropped.
/// `None` for anything else, another offset included.
pub(crate) fn parse(text: &str) -> Option<u64> {
    let text = moment(text);
    let body = text.strip_suffix('Z')?;
    let body = match body.split_once('.') {
        Some((head, fraction)) => {
            if fraction.is_empty() || !fraction.bytes().all(|byte| byte.is_ascii_digit()) {
                return None;
            }
            head
        }
        None => body,
    };
    let (date, clock) = body.split_once('T')?;
    let number = |part: &str, width: usize| -> Option<u64> {
        if part.len() != width || !part.bytes().all(|byte| byte.is_ascii_digit()) {
            return None;
        }
        part.parse().ok()
    };
    let mut date = date.split('-');
    let mut clock = clock.split(':');
    let year = number(date.next()?, 4)?;
    let month = number(date.next()?, 2)?;
    let day = number(date.next()?, 2)?;
    let hour = number(clock.next()?, 2)?;
    let minute = number(clock.next()?, 2)?;
    let second = number(clock.next()?, 2)?;
    if date.next().is_some()
        || clock.next().is_some()
        || year < 1970
        || !(1..=12).contains(&month)
        || !(1..=31).contains(&day)
        || hour > 23
        || minute > 59
        || second > 59
    {
        return None;
    }
    // Days from the civil date; bounded by the four-digit year above.
    let year = if month <= 2 {
        year.checked_sub(1)?
    } else {
        year
    };
    let era = year / 400;
    let yoe = year % 400;
    let mp = (month.checked_add(9)?) % 12;
    let doy = mp.checked_mul(153)?.checked_add(2)? / 5;
    let doy = doy.checked_add(day)?.checked_sub(1)?;
    let doe = yoe
        .checked_mul(365)?
        .checked_add(yoe / 4)?
        .checked_sub(yoe / 100)?
        .checked_add(doy)?;
    let days = era
        .checked_mul(146_097)?
        .checked_add(doe)?
        .checked_sub(719_468)?;
    let secs = days
        .checked_mul(86_400)?
        .checked_add(hour.checked_mul(3_600)?)?
        .checked_add(minute.checked_mul(60)?)?
        .checked_add(second)?;
    // A day the month does not have would have rolled into the next one.
    iso(secs)
        .starts_with(&text.get(..10)?.to_owned())
        .then_some(secs)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_and_reads_the_same_moment() {
        assert_eq!(iso(0), "1970-01-01T00:00:00.000Z");
        let mut secs = 0u64;
        while secs < 4_000_000_000 {
            assert_eq!(parse(&iso(secs)), Some(secs));
            secs += 7_777_777;
        }
        assert_eq!(
            parse("2026-12-23T11:58:23Z"),
            parse("2026-12-23T11:58:23.000Z")
        );
        assert_eq!(
            parse("2026-12-23T11:58:23.9+00:00"),
            parse("2026-12-23T11:58:23Z")
        );
    }

    #[test]
    fn refuses_what_is_not_a_utc_time() {
        for bad in [
            "",
            "2026-12-23",
            "2026-12-23T11:58:23",
            "2026-12-23T11:58:23+03:00",
            "2026-02-30T00:00:00Z",
            "2026-13-01T00:00:00Z",
            "2026-12-23T24:00:00Z",
            "2026-12-23T11:58:23.Z",
            "2026-1-23T11:58:23Z",
        ] {
            assert_eq!(parse(bad), None, "{bad}");
        }
    }
}
