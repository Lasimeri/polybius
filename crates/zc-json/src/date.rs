//! Dates as JavaScript sees them: `Date.prototype.toISOString`, `Date.parse` for the ISO 8601
//! forms plus the HTTP date forms, and the civil-calendar arithmetic under both.
//!
//! No TypeScript file is ported here. A timestamp is `i64` milliseconds since the Unix epoch,
//! valid when its magnitude is at most 8.64e15 (the range of a JavaScript `Date`). Test vectors
//! were observed with `bun` (`lanes/f03/obs_date.mjs`).
//!
//! Local time is a caller concern: `Date.parse` reads a date-time without an offset as local
//! time, and this crate has no time zone database. [`parse_iso`] and [`parse_date`] read such
//! input as UTC; [`parse_iso_local`] and [`parse_date_local`] take the zone as a function.

/// Milliseconds in a day.
pub const MS_PER_DAY: i64 = 86_400_000;

/// The largest magnitude of a valid JavaScript time value, in milliseconds.
pub const MAX_TIME_MS: i64 = 8_640_000_000_000_000;

/// Days since 1970-01-01 of the proleptic Gregorian date `year`-`month`-`day` (`month` 1..=12,
/// `day` 1..=31; a day past the end of the month rolls into the next one, as in `Date.UTC`).
pub fn days_from_civil(year: i64, month: u32, day: u32) -> i64 {
    let shifted = if month <= 2 { year - 1 } else { year };
    let era = shifted.div_euclid(400);
    let year_of_era = shifted.rem_euclid(400);
    let month_from_march = i64::from((month + 9) % 12);
    let day_of_year = (153 * month_from_march + 2) / 5 + i64::from(day) - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    era * 146_097 + day_of_era - 719_468
}

/// The inverse of [`days_from_civil`]: `(year, month 1..=12, day 1..=31)` of a day count since
/// 1970-01-01.
pub fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let shifted = days + 719_468;
    let era = shifted.div_euclid(146_097);
    let day_of_era = shifted.rem_euclid(146_097);
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_from_march = (5 * day_of_year + 2) / 153;
    let day = u32::try_from(day_of_year - (153 * month_from_march + 2) / 5 + 1).unwrap_or(1);
    let month = u32::try_from(if month_from_march < 10 {
        month_from_march + 3
    } else {
        month_from_march - 9
    })
    .unwrap_or(1);
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    (year, month, day)
}

/// True for a Gregorian leap year.
pub fn is_leap_year(year: i64) -> bool {
    (year % 4 == 0 && year % 100 != 0) || year % 400 == 0
}

/// Days in `month` (1..=12) of `year`; 0 for an invalid month.
pub fn days_in_month(year: i64, month: u32) -> u32 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if is_leap_year(year) => 29,
        2 => 28,
        _ => 0,
    }
}

/// `Date.UTC(year, month - 1, day, hour, minute, second, ms)` without range validation:
/// out-of-range fields roll over (`month` is 1-based here).
pub fn utc_ms(
    year: i64,
    month: u32,
    day: u32,
    hour: u32,
    minute: u32,
    second: u32,
    ms: u32,
) -> i64 {
    days_from_civil(year, month, day) * MS_PER_DAY
        + i64::from(hour) * 3_600_000
        + i64::from(minute) * 60_000
        + i64::from(second) * 1_000
        + i64::from(ms)
}

/// `new Date(ms).getUTCDay()`: 0 is Sunday.
pub fn weekday(ms: i64) -> u32 {
    // 1970-01-01 was a Thursday.
    u32::try_from((ms.div_euclid(MS_PER_DAY) + 4).rem_euclid(7)).unwrap_or(0)
}

/// `new Date(ms).toISOString()`, or `None` where JavaScript throws `RangeError: Invalid time
/// value` (a magnitude above 8.64e15). Years outside 0..=9999 print as `+YYYYYY` or `-YYYYYY`.
pub fn to_iso_checked(ms: i64) -> Option<String> {
    if !(-MAX_TIME_MS..=MAX_TIME_MS).contains(&ms) {
        return None;
    }
    let (year, month, day) = civil_from_days(ms.div_euclid(MS_PER_DAY));
    let time_of_day = ms.rem_euclid(MS_PER_DAY);
    let hour = time_of_day / 3_600_000;
    let minute = time_of_day / 60_000 % 60;
    let second = time_of_day / 1_000 % 60;
    let milli = time_of_day % 1_000;
    let year_text = if (0..=9999).contains(&year) {
        format!("{year:04}")
    } else {
        format!("{}{:06}", if year < 0 { '-' } else { '+' }, year.abs())
    };
    Some(format!(
        "{year_text}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}.{milli:03}Z"
    ))
}

/// `new Date(ms).toISOString()`. For a time value outside the JavaScript range, where the
/// JavaScript call throws, this returns the text `Invalid Date` (what `String(new Date(NaN))`
/// prints); use [`to_iso_checked`] to tell the cases apart.
pub fn to_iso(ms: i64) -> String {
    to_iso_checked(ms).unwrap_or_else(|| "Invalid Date".to_owned())
}

/// A date-time as read from text: the wall-clock fields as if they were UTC, and the offset the
/// text gave (milliseconds east of UTC), if any.
struct Fields {
    wall_ms: i64,
    offset_ms: Option<i64>,
    has_time: bool,
}

fn digits(bytes: &[u8], at: usize, count: usize) -> Option<i64> {
    let slice = bytes.get(at..at + count)?;
    let mut value = 0i64;
    for &byte in slice {
        if !byte.is_ascii_digit() {
            return None;
        }
        value = value * 10 + i64::from(byte - b'0');
    }
    Some(value)
}

fn clip(ms: i64) -> Option<i64> {
    (-MAX_TIME_MS..=MAX_TIME_MS).contains(&ms).then_some(ms)
}

/// Reads `YYYY`, `YYYY-MM`, `YYYY-MM-DD`, with `+YYYYYY` or `-YYYYYY` for expanded years, then an optional
/// `T`, `t` or space and `HH:mm[:ss[.f+]]`, then an optional `Z`, `+HH:mm` or `+HHmm`.
fn parse_iso_fields(s: &str) -> Option<Fields> {
    let bytes = s.as_bytes();
    let (year, mut at) = match bytes.first()? {
        sign @ (b'+' | b'-') => {
            let value = digits(bytes, 1, 6)?;
            if *sign == b'-' {
                if value == 0 {
                    return None;
                }
                (-value, 7)
            } else {
                (value, 7)
            }
        }
        _ => (digits(bytes, 0, 4)?, 4),
    };
    let (mut month, mut day) = (1u32, 1u32);
    if bytes.get(at) == Some(&b'-') {
        month = u32::try_from(digits(bytes, at + 1, 2)?).ok()?;
        at += 3;
        if bytes.get(at) == Some(&b'-') {
            day = u32::try_from(digits(bytes, at + 1, 2)?).ok()?;
            at += 3;
        }
    }
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    let (mut hour, mut minute, mut second, mut milli) = (0i64, 0i64, 0i64, 0i64);
    let mut has_time = false;
    if matches!(bytes.get(at), Some(b'T' | b't' | b' ')) {
        hour = digits(bytes, at + 1, 2)?;
        if bytes.get(at + 3) != Some(&b':') {
            return None;
        }
        minute = digits(bytes, at + 4, 2)?;
        at += 6;
        if bytes.get(at) == Some(&b':') {
            second = digits(bytes, at + 1, 2)?;
            at += 3;
            if bytes.get(at) == Some(&b'.') {
                let fraction = bytes[at + 1..]
                    .iter()
                    .take_while(|b| b.is_ascii_digit())
                    .count();
                if fraction == 0 {
                    return None;
                }
                let mut scale = 100;
                for &byte in &bytes[at + 1..at + 1 + fraction.min(3)] {
                    milli += i64::from(byte - b'0') * scale;
                    scale /= 10;
                }
                at += 1 + fraction;
            }
        }
        if hour > 24 || minute > 59 || second > 59 || (hour == 24 && (minute | second | milli) != 0)
        {
            return None;
        }
        has_time = true;
    }
    let mut offset_ms = None;
    match bytes.get(at) {
        Some(b'Z' | b'z') => {
            offset_ms = Some(0);
            at += 1;
        }
        Some(sign @ (b'+' | b'-')) if has_time => {
            let offset_hours = digits(bytes, at + 1, 2)?;
            let mut next = at + 3;
            if bytes.get(next) == Some(&b':') {
                next += 1;
            }
            let offset_minutes = digits(bytes, next, 2)?;
            at = next + 2;
            if offset_hours > 23 || offset_minutes > 59 {
                return None;
            }
            let total = (offset_hours * 60 + offset_minutes) * 60_000;
            offset_ms = Some(if *sign == b'-' { -total } else { total });
        }
        _ => {}
    }
    if at != bytes.len() {
        return None;
    }
    let wall_ms = utc_ms(year, month, day, 0, 0, 0, 0)
        + hour * 3_600_000
        + minute * 60_000
        + second * 1_000
        + milli;
    Some(Fields {
        wall_ms,
        offset_ms,
        has_time,
    })
}

/// Resolves parsed fields to a UTC time value; a date-time without an offset is local time,
/// whose offset (milliseconds east of UTC at that wall-clock time) `local_offset_ms` supplies.
fn resolve_fields(fields: &Fields, local_offset_ms: &dyn Fn(i64) -> i64) -> Option<i64> {
    let offset = match fields.offset_ms {
        Some(offset) => offset,
        None if fields.has_time => local_offset_ms(fields.wall_ms),
        None => 0,
    };
    clip(fields.wall_ms - offset)
}

/// `Date.parse(s)` for the ISO 8601 forms (`YYYY`, `YYYY-MM`, `YYYY-MM-DD`, with `T` or a space
/// before `HH:mm[:ss[.fff]]`, `Z` or `+HH:mm` or `+HHmm` (or the same with `-`), expanded 6-digit years), as the
/// engines accept them: fractions of any length are cut to milliseconds, `24:00:00` is the end
/// of the day, a day of month up to 31 rolls over (`2023-02-29` is March 1st), lower-case `t`
/// and `z` are accepted. Anything else gives `None`, including surrounding whitespace.
///
/// A date-time with no offset is local time in JavaScript; here it is read as UTC (see
/// [`parse_iso_local`]).
pub fn parse_iso(s: &str) -> Option<i64> {
    parse_iso_local(s, &|_| 0)
}

/// [`parse_iso`] with a local time zone: `local_offset_ms(wall_ms)` returns the zone's offset in
/// milliseconds east of UTC for a wall-clock reading `wall_ms` (the reading as if it were UTC).
/// It is called only for a date-time without an offset; date-only forms are always UTC.
pub fn parse_iso_local(s: &str, local_offset_ms: &dyn Fn(i64) -> i64) -> Option<i64> {
    resolve_fields(&parse_iso_fields(s)?, local_offset_ms)
}

const MONTHS: [&str; 12] = [
    "january",
    "february",
    "march",
    "april",
    "may",
    "june",
    "july",
    "august",
    "september",
    "october",
    "november",
    "december",
];

const WEEKDAYS: [&str; 7] = [
    "sunday",
    "monday",
    "tuesday",
    "wednesday",
    "thursday",
    "friday",
    "saturday",
];

/// True when `word` (lower case, at least three letters) is a prefix of `full`.
fn is_name_prefix(word: &str, full: &str) -> bool {
    word.len() >= 3 && full.starts_with(word)
}

fn month_from_name(word: &str) -> Option<u32> {
    MONTHS
        .iter()
        .position(|full| is_name_prefix(word, full))
        .and_then(|i| u32::try_from(i + 1).ok())
}

/// Offset in milliseconds east of UTC of a zone abbreviation.
fn zone_from_name(word: &str) -> Option<i64> {
    let hours = match word {
        "gmt" | "utc" | "ut" | "z" => 0,
        "est" => -5,
        "edt" => -4,
        "cst" => -6,
        "cdt" => -5,
        "mst" => -7,
        "mdt" => -6,
        "pst" => -8,
        "pdt" => -7,
        _ => return None,
    };
    Some(hours * 3_600_000)
}

/// `+HHMM`, `+HH:MM`, `-HHMM`, `-HH:MM`.
fn numeric_offset(text: &str) -> Option<i64> {
    let bytes = text.as_bytes();
    let sign = match bytes.first()? {
        b'+' => 1,
        b'-' => -1,
        _ => return None,
    };
    let (hours, minutes) = match bytes.len() {
        5 => (digits(bytes, 1, 2)?, digits(bytes, 3, 2)?),
        6 if bytes[3] == b':' => (digits(bytes, 1, 2)?, digits(bytes, 4, 2)?),
        _ => return None,
    };
    (hours <= 23 && minutes <= 59).then_some(sign * (hours * 60 + minutes) * 60_000)
}

/// `H:MM`, `HH:MM`, `HH:MM:SS`, `HH:MM:SS.fff` as (hour, minute, second, millisecond).
fn clock_time(text: &str) -> Option<(i64, i64, i64, i64)> {
    let mut parts = text.split(':');
    let hour: i64 = parts.next()?.parse().ok()?;
    let minute: i64 = parts.next()?.parse().ok()?;
    let (second, milli) = match parts.next() {
        None => (0, 0),
        Some(rest) => {
            let (whole, fraction) = rest.split_once('.').unwrap_or((rest, ""));
            let mut milli = 0i64;
            let mut scale = 100;
            for byte in fraction.bytes().take(3) {
                if !byte.is_ascii_digit() {
                    return None;
                }
                milli += i64::from(byte - b'0') * scale;
                scale /= 10;
            }
            (whole.parse().ok()?, milli)
        }
    };
    if parts.next().is_some() || hour > 24 || minute > 59 || second > 59 {
        return None;
    }
    if hour == 24 && (minute | second | milli) != 0 {
        return None;
    }
    Some((hour, minute, second, milli))
}

/// The date forms of HTTP (RFC 9110) and `Date.prototype.toString`: an optional weekday name
/// (its value is not checked), day, month name, year, optional `HH:MM[:SS[.fff]]` and an
/// optional zone, in the layouts `Tue, 15 Nov 1994 08:12:31 GMT`, `Tuesday, 15-Nov-94 08:12:31
/// GMT`, `Tue Nov 15 08:12:31 1994`, `November 15, 1994`, `1994-11-15 08:12:31 GMT`.
/// A two-digit year is 2000..=2049 below 50 and 1950..=1999 from 50.
fn parse_legacy(s: &str, local_offset_ms: &dyn Fn(i64) -> i64) -> Option<i64> {
    let lowered = s.to_ascii_lowercase();
    let mut day: Option<u32> = None;
    let mut month: Option<u32> = None;
    let mut year: Option<i64> = None;
    let mut clock: Option<(i64, i64, i64, i64)> = None;
    let mut offset: Option<i64> = None;
    for token in lowered
        .split(|c: char| c.is_whitespace() || c == ',')
        .filter(|t| !t.is_empty())
    {
        let first = token.as_bytes()[0];
        if token.contains(':') && first.is_ascii_digit() {
            if clock.is_some() {
                return None;
            }
            clock = Some(clock_time(token)?);
        } else if first.is_ascii_alphabetic() {
            // A zone name may carry a numeric offset: `gmt+0100`.
            let letters_end = token
                .find(|c: char| !c.is_ascii_alphabetic())
                .unwrap_or(token.len());
            let (word, rest) = token.split_at(letters_end);
            if let Some(zone) = zone_from_name(word) {
                let extra = if rest.is_empty() {
                    0
                } else {
                    numeric_offset(rest)?
                };
                offset = Some(zone + extra);
            } else if rest.is_empty() && WEEKDAYS.iter().any(|full| is_name_prefix(word, full)) {
                // The weekday is ignored, as the engines do.
            } else if rest.is_empty() {
                if month.is_some() {
                    return None;
                }
                month = Some(month_from_name(word)?);
            } else {
                return None;
            }
        } else if (first == b'+' || first == b'-') && clock.is_some() {
            offset = Some(numeric_offset(token)?);
        } else if token.contains('-') {
            let parts: Vec<&str> = token.split('-').collect();
            if parts.len() != 3 || day.is_some() || month.is_some() || year.is_some() {
                return None;
            }
            if parts[0].len() == 4 {
                year = Some(parts[0].parse().ok()?);
                month = Some(parts[1].parse().ok()?);
                day = Some(parts[2].parse().ok()?);
            } else {
                day = Some(parts[0].parse().ok()?);
                month = Some(month_from_name(parts[1]).or_else(|| parts[1].parse().ok())?);
                let value: i64 = parts[2].parse().ok()?;
                year = Some(expand_year(value, parts[2].len()));
            }
        } else if token.bytes().all(|b| b.is_ascii_digit()) {
            let value: i64 = token.parse().ok()?;
            if token.len() >= 3 || (value > 31 && day.is_some()) {
                if year.is_some() {
                    return None;
                }
                year = Some(expand_year(value, token.len()));
            } else if day.is_none() {
                day = Some(u32::try_from(value).ok().filter(|d| (1..=31).contains(d))?);
            } else if year.is_none() {
                year = Some(expand_year(value, token.len()));
            } else {
                return None;
            }
        } else {
            return None;
        }
    }
    let (day, month, year) = (day?, month?, year?);
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    let (hour, minute, second, milli) = clock.unwrap_or((0, 0, 0, 0));
    let wall_ms = utc_ms(year, month, day, 0, 0, 0, 0)
        + hour * 3_600_000
        + minute * 60_000
        + second * 1_000
        + milli;
    let applied = match offset {
        Some(offset) => offset,
        None => local_offset_ms(wall_ms),
    };
    clip(wall_ms - applied)
}

fn expand_year(value: i64, digit_count: usize) -> i64 {
    if digit_count <= 2 {
        if value < 50 {
            value + 2000
        } else {
            value + 1900
        }
    } else {
        value
    }
}

/// `Date.parse(s)` for ISO 8601 (see [`parse_iso`]) and for the HTTP and `toString` date forms
/// (see the module notes on zones): `Tue, 15 Nov 1994 08:12:31 GMT`, `Tuesday, 15-Nov-94
/// 08:12:31 GMT`, `Tue Nov 15 08:12:31 1994`. Text with no zone is read as UTC.
pub fn parse_date(s: &str) -> Option<i64> {
    parse_date_local(s, &|_| 0)
}

/// [`parse_date`] with a local time zone for text that names none (see [`parse_iso_local`]).
pub fn parse_date_local(s: &str, local_offset_ms: &dyn Fn(i64) -> i64) -> Option<i64> {
    parse_iso_local(s, local_offset_ms).or_else(|| parse_legacy(s, local_offset_ms))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn civil_conversions_are_inverse_across_the_calendar() {
        let mut days = -800_000i64;
        while days < 800_000 {
            let (year, month, day) = civil_from_days(days);
            assert_eq!(days_from_civil(year, month, day), days, "day {days}");
            assert!(
                day >= 1 && day <= days_in_month(year, month),
                "day {days} gave {year}-{month}-{day}"
            );
            days += 17;
        }
        assert_eq!(civil_from_days(0), (1970, 1, 1));
        assert_eq!(civil_from_days(-1), (1969, 12, 31));
        assert_eq!(civil_from_days(11_016), (2000, 2, 29));
        assert_eq!(days_from_civil(2000, 3, 1), 11_017);
        assert_eq!(days_from_civil(1, 1, 1), -719_162);
        assert_eq!(days_from_civil(0, 1, 1), -719_528);
    }

    #[test]
    fn leap_years_and_weekdays() {
        assert!(is_leap_year(2000));
        assert!(is_leap_year(2024));
        assert!(!is_leap_year(1900));
        assert!(!is_leap_year(2100));
        assert!(is_leap_year(-4));
        assert_eq!(days_in_month(2024, 2), 29);
        assert_eq!(days_in_month(2023, 2), 28);
        assert_eq!(days_in_month(2023, 13), 0);
        assert_eq!(weekday(0), 4);
        assert_eq!(weekday(-1), 3);
        assert_eq!(weekday(784_887_151_000), 2);
    }

    #[test]
    fn utc_ms_rolls_over_like_date_utc() {
        assert_eq!(utc_ms(1970, 1, 1, 0, 0, 0, 0), 0);
        assert_eq!(utc_ms(2024, 2, 30, 0, 0, 0, 0), 1_709_251_200_000);
        assert_eq!(utc_ms(2024, 2, 29, 12, 34, 56, 789), 1_709_210_096_789);
    }

    #[test]
    fn to_iso_matches_observed_javascript() {
        let vectors: &[(i64, &str)] = &[
            (0, "1970-01-01T00:00:00.000Z"),
            (1, "1970-01-01T00:00:00.001Z"),
            (-1, "1969-12-31T23:59:59.999Z"),
            (999, "1970-01-01T00:00:00.999Z"),
            (1000, "1970-01-01T00:00:01.000Z"),
            (86399999, "1970-01-01T23:59:59.999Z"),
            (86400000, "1970-01-02T00:00:00.000Z"),
            (951782400000, "2000-02-29T00:00:00.000Z"),
            (951868800000, "2000-03-01T00:00:00.000Z"),
            (4107542400000, "2100-03-01T00:00:00.000Z"),
            (1700000000123, "2023-11-14T22:13:20.123Z"),
            (1735689599999, "2024-12-31T23:59:59.999Z"),
            (-62135596800000, "0001-01-01T00:00:00.000Z"),
            (-62167219200000, "0000-01-01T00:00:00.000Z"),
            (-62167219200001, "-000001-12-31T23:59:59.999Z"),
            (-62198755200000, "-000001-01-01T00:00:00.000Z"),
            (-62198755200001, "-000002-12-31T23:59:59.999Z"),
            (253402300799999, "9999-12-31T23:59:59.999Z"),
            (253402300800000, "+010000-01-01T00:00:00.000Z"),
            (8640000000000000, "+275760-09-13T00:00:00.000Z"),
            (-8640000000000000, "-271821-04-20T00:00:00.000Z"),
            (1000000000000, "2001-09-09T01:46:40.000Z"),
            (-1000000000000, "1938-04-24T22:13:20.000Z"),
            (32503680000000, "3000-01-01T00:00:00.000Z"),
            (-2208988800000, "1900-01-01T00:00:00.000Z"),
            (1709164800000, "2024-02-29T00:00:00.000Z"),
            (1709251200000, "2024-03-01T00:00:00.000Z"),
            (-86400001, "1969-12-30T23:59:59.999Z"),
            (-2177452800001, "1900-12-31T23:59:59.999Z"),
            (951782399999, "2000-02-28T23:59:59.999Z"),
            (4102444800000, "2100-01-01T00:00:00.000Z"),
            (253402300800001, "+010000-01-01T00:00:00.001Z"),
            (-377705116800000, "-009999-01-01T00:00:00.000Z"),
            (-377705116800001, "-010000-12-31T23:59:59.999Z"),
        ];
        for (ms, expected) in vectors {
            assert_eq!(to_iso(*ms), *expected, "{ms}");
            assert_eq!(parse_iso(expected), Some(*ms), "round trip of {expected}");
        }
    }

    #[test]
    fn to_iso_outside_the_javascript_range() {
        assert_eq!(to_iso_checked(MAX_TIME_MS + 1), None);
        assert_eq!(to_iso_checked(-MAX_TIME_MS - 1), None);
        assert_eq!(to_iso_checked(i64::MAX), None);
        assert_eq!(to_iso_checked(i64::MIN), None);
        assert_eq!(to_iso(MAX_TIME_MS + 1), "Invalid Date");
        assert_eq!(
            to_iso_checked(MAX_TIME_MS).as_deref(),
            Some("+275760-09-13T00:00:00.000Z")
        );
    }

    #[test]
    fn parse_iso_matches_observed_javascript() {
        let vectors: &[(&str, Option<i64>)] = &[
            ("2000-01-01", Some(946684800000)),
            ("2000-01", Some(946684800000)),
            ("2000", Some(946684800000)),
            ("1970-01-01T00:00:00Z", Some(0)),
            ("1970-01-01T00:00:00.000Z", Some(0)),
            ("1970-01-01T00:00Z", Some(0)),
            ("1970-01-01T00:00:00.5Z", Some(500)),
            ("1970-01-01T00:00:00.12Z", Some(120)),
            ("1970-01-01T00:00:00.1234Z", Some(123)),
            ("1970-01-01T00:00:00.123456789Z", Some(123)),
            ("1970-01-01T00:00:00.9999Z", Some(999)),
            ("2024-02-29T12:34:56.789Z", Some(1709210096789)),
            ("2023-02-29", Some(1677628800000)),
            ("2023-02-29T00:00:00Z", Some(1677628800000)),
            ("2024-02-30", Some(1709251200000)),
            ("2024-13-01", None),
            ("2024-00-10", None),
            ("2024-01-00", None),
            ("2024-01-32", None),
            ("2024-04-31", Some(1714521600000)),
            ("2024-12-31T24:00:00Z", Some(1735689600000)),
            ("2024-12-31T24:00:01Z", None),
            ("2024-12-31T23:59:60Z", None),
            ("2024-12-31T23:59:59Z", Some(1735689599000)),
            ("2024-01-01T25:00:00Z", None),
            ("2024-01-01T10:60:00Z", None),
            ("2024-01-01T10:00:00+01:00", Some(1704099600000)),
            ("2024-01-01T10:00:00-05:30", Some(1704123000000)),
            ("2024-01-01T10:00:00+0100", Some(1704099600000)),
            ("2024-01-01T10:00:00+01", None),
            ("2024-01-01T10:00:00.250+02:00", Some(1704096000250)),
            ("2024-01-01T10:00:00+14:00", Some(1704052800000)),
            ("2024-01-01T10:00:00+24:00", None),
            ("2024-01-01T10:00:00+23:59", Some(1704016860000)),
            ("2024-01-01T10:00:00+00:60", None),
            ("2024-01-01T10:00:00z", Some(1704103200000)),
            ("2024-01-01t10:00:00Z", Some(1704103200000)),
            ("2024-01-01 10:00:00Z", Some(1704103200000)),
            ("2024-01-01 10:00:00+01:00", Some(1704099600000)),
            ("2024-01-01T10:00Z", Some(1704103200000)),
            ("2024-01-01T10Z", None),
            ("+002024-01-01T00:00:00Z", Some(1704067200000)),
            ("-000001-01-01T00:00:00Z", Some(-62198755200000)),
            ("-000000-01-01T00:00:00Z", None),
            ("+275760-09-13T00:00:00.000Z", Some(8640000000000000)),
            ("+275760-09-13T00:00:00.001Z", None),
            ("-271821-04-20T00:00:00.000Z", Some(-8640000000000000)),
            ("-271821-04-19T23:59:59.999Z", None),
            ("+010000-01-01T00:00:00Z", Some(253402300800000)),
            ("10000-01-01T00:00:00Z", None),
            ("0000-01-01T00:00:00Z", Some(-62167219200000)),
            ("0001-01-01T00:00:00Z", Some(-62135596800000)),
            ("9999-12-31T23:59:59.999Z", Some(253402300799999)),
            ("2024-01-01T1:00:00Z", None),
            ("2024-01-01T10:0:00Z", None),
            ("2024-01-01T", None),
            ("2024-01-01T10:00:00ZZ", None),
            ("2024-01-01T10:00:00.Z", None),
            ("2024-01-01T10:00:00.", None),
            ("2024-01-01Z", Some(1704067200000)),
            ("2024-01-01+01:00", None),
            ("2024-01", Some(1704067200000)),
            ("2024-01Z", Some(1704067200000)),
            ("2024-02-29T00:00:00.000+00:00", Some(1709164800000)),
            ("", None),
            ("abc", None),
            ("2024-01-01T10:00:00,5Z", None),
            ("1970-01-01T00:00:00-00:00", Some(0)),
            ("1969-12-31T23:59:59.999Z", Some(-1)),
            ("1900-01-01", Some(-2208988800000)),
            ("1600-02-29", Some(-11670998400000)),
            ("1700-02-29", Some(-8515238400000)),
            ("2100-02-29", Some(4107542400000)),
            ("2000-02-29", Some(951782400000)),
        ];
        for (text, expected) in vectors {
            assert_eq!(parse_iso(text), *expected, "Date.parse({text:?})");
        }
    }

    #[test]
    fn parse_iso_is_strict_about_non_iso_text() {
        for text in [
            " 2024-01-01",
            "2024-01-01 ",
            "2024/01/01",
            "2024-1-1",
            "99-01-01",
            "999-01-01",
        ] {
            assert_eq!(parse_iso(text), None, "{text:?}");
        }
    }

    #[test]
    fn parse_iso_local_applies_the_zone_to_date_times_without_an_offset() {
        // A zone six hours behind UTC (what `Date.parse` used on the observing machine).
        let zone = |_wall: i64| -6 * 3_600_000;
        assert_eq!(
            parse_iso_local("2024-01-01T10:00:00", &zone),
            Some(1704124800000)
        );
        assert_eq!(
            parse_iso_local("2024-01-01 10:00:00", &zone),
            Some(1704124800000)
        );
        assert_eq!(
            parse_iso_local("2024-01-01T10:00:00Z", &zone),
            Some(1704103200000)
        );
        assert_eq!(
            parse_iso_local("2024-01-01T10:00:00+01:00", &zone),
            Some(1704099600000)
        );
        assert_eq!(parse_iso_local("2024-01-01", &zone), Some(1704067200000));
        assert_eq!(parse_iso("2024-01-01T10:00:00"), Some(1704103200000));
    }

    #[test]
    fn parse_date_matches_observed_http_dates() {
        let vectors: &[(&str, Option<i64>)] = &[
            ("Tue, 15 Nov 1994 08:12:31 GMT", Some(784887151000)),
            ("Tuesday, 15-Nov-94 08:12:31 GMT", Some(784887151000)),
            ("Tue Nov 15 08:12:31 1994 GMT", Some(784887151000)),
            ("15 Nov 1994 08:12:31 GMT", Some(784887151000)),
            ("Tue, 15 Nov 1994 08:12:31 +0100", Some(784883551000)),
            ("Tue, 15 Nov 1994 08:12:31 UTC", Some(784887151000)),
            ("Tue, 15 Nov 1994 08:12:31 Z", Some(784887151000)),
            ("Wed, 15 Nov 1994 08:12:31 GMT", Some(784887151000)),
            ("Tue, 32 Nov 1994 08:12:31 GMT", None),
            ("Tue, 15 Nov 1994 25:12:31 GMT", None),
            ("Tue, 15 Nov 94 08:12:31 GMT", Some(784887151000)),
            ("November 15, 1994 08:12:31 GMT", Some(784887151000)),
            ("Nov 15 1994 GMT", Some(784857600000)),
            ("1994-11-15 08:12:31 GMT", Some(784887151000)),
            ("Tue, 15 Nov 1994 08:12 GMT", Some(784887120000)),
            ("Tue, 15 Nov 1994 GMT", Some(784857600000)),
            ("Tue, 15 Nov 1994 08:12:31.123 GMT", Some(784887151123)),
            ("Tue, 15 Nov 1994 08:12:31 PST", Some(784915951000)),
            ("Tue, 15 Nov 1994 08:12:31 EST", Some(784905151000)),
            ("Tue, 15 Nov 1994 08:12:31 GMT+0100", Some(784883551000)),
            ("2024-01-01T10:00:00Z", Some(1704103200000)),
            ("", None),
            ("not a date", None),
        ];
        for (text, expected) in vectors {
            assert_eq!(parse_date(text), *expected, "Date.parse({text:?})");
        }
    }

    #[test]
    fn parse_date_local_reads_zone_less_text_in_the_given_zone() {
        // Observed: Date.parse("Tue Nov 15 08:12:31 1994") is 784908751000 in a UTC-6 zone.
        let zone = |_wall: i64| -6 * 3_600_000;
        assert_eq!(
            parse_date_local("Tue Nov 15 08:12:31 1994", &zone),
            Some(784908751000)
        );
        assert_eq!(parse_date("Tue Nov 15 08:12:31 1994"), Some(784887151000));
    }
}
