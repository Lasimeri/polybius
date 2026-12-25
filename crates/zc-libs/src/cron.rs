//! Cron expressions: the port's replacement for the npm package `croner` (10.0.1) as ZCodium
//! uses it: `new Cron(expression)` to validate, `nextRun(date)` and `previousRuns(1, date)` in
//! the local time zone (`packages/services/src/session/automationCron.ts`).
//!
//! The algorithm is croner's: it walks wall-clock fields (year, month, day, hour, minute,
//! second) with plain calendar arithmetic and only then turns the result into an instant. So
//! a wall-clock time inside a daylight saving gap fires at the shifted time (`02:30` becomes
//! `03:30`), a wall-clock time that occurs twice fires at its first occurrence, and an hourly
//! job skips the repeated hour, exactly as croner does.
//!
//! A text whose first colon stands behind something is a DATE for croner and never a pattern: it
//! goes to the engine's `Date.parse` (here `zc_json::date::parse_date`), and its one run is that
//! instant, to the second. A date without a zone is in the zone of the call. A day up to 31 that
//! its month does not have rolls over into the next month.
//!
//! croner reads a weekday with a mark and nothing behind it (`5#`) as every such weekday; so does
//! this module, because it is croner's behaviour.
//!
//! Differences from `croner`:
//! - Not ported: options (`timezone` is the `tz` argument, `startAt`, `stopAt`, `interval`,
//!   `maxRuns`, `utcOffset`, `dayOffset`, `mode`, `alternativeWeekdays`, `sloppyRanges`,
//!   `legacyMode`/`domAndDow`), the scheduling parts (`schedule`, `pause`, `trigger`, ...) and
//!   `nextRuns`/`previousRuns` for several runs (call `next_after` again with the previous
//!   result, as the callers do).
//! - Dates with slashes (`1/2/2030 10:00`, `2030/01/02 10:00`), which node takes, are refused:
//!   they wait on `zc_json::date::parse_date`.
//! - `0 0 1 * +5#L` exceeds the depth of croner's own recursion when its next run is asked; here
//!   it has an answer, which no row can prove.
//! - Errors are `CronError` with croner's message text.
//!
//! The dates and the marks are proven by lanes/t26/cron_date_probe.out: 54 `date` and 19 `nth`
//! rows of croner under node 26.15.0; 24.14.0, which the original pins, is not measured.

use std::fmt;

use zc_json::date::{parse_date, parse_date_local};

use crate::tz::{Civil, Tz, days_in_month, weekday};

/// A cron expression that does not parse.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CronError(pub String);

impl fmt::Display for CronError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for CronError {}

fn err<T>(message: String) -> Result<T, CronError> {
    Err(CronError(message))
}

/// Number of entries of the year table (years 1 to 9999).
const YEARS: usize = 10_000;
/// Bits of the day-of-week mask: occurrence 1 to 5 and "last".
const NTH_BITS: [u8; 5] = [1, 2, 4, 8, 16];
const LAST_BIT: u8 = 32;
const ALL_NTH: u8 = 63;
/// Days per month of a non-leap year, the table croner normalises against.
const MONTH_DAYS: [i64; 12] = [31, 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];

/// A parsed cron expression.
#[derive(Debug, Clone)]
pub struct Cron {
    pattern: String,
    second: [bool; 60],
    minute: [bool; 60],
    hour: [bool; 24],
    day: [bool; 31],
    month: [bool; 12],
    day_of_week: [u8; 7],
    year: Vec<bool>,
    last_day_of_month: bool,
    last_weekday: bool,
    nearest_weekdays: [bool; 31],
    star_dom: bool,
    star_dow: bool,
    star_year: bool,
    use_and_logic: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Part {
    Second,
    Minute,
    Hour,
    Day,
    Month,
    DayOfWeek,
    Year,
    NearestWeekdays,
}

impl Part {
    fn label(self) -> &'static str {
        match self {
            Part::Second => "second",
            Part::Minute => "minute",
            Part::Hour => "hour",
            Part::Day => "day",
            Part::Month => "month",
            Part::DayOfWeek => "dayOfWeek",
            Part::Year => "year",
            Part::NearestWeekdays => "nearestWeekdays",
        }
    }

    fn len(self) -> usize {
        match self {
            Part::Second | Part::Minute => 60,
            Part::Hour => 24,
            Part::Day | Part::NearestWeekdays => 31,
            Part::Month => 12,
            Part::DayOfWeek => 7,
            Part::Year => YEARS,
        }
    }
}

/// The occurrence selector of a day-of-week entry.
#[derive(Debug, Clone, Copy)]
enum Nth {
    Any,
    Last,
    Number(u32),
}

fn replace_ci(text: &str, needle: &str, with: &str) -> String {
    let lower = text.to_ascii_lowercase();
    let mut out = String::new();
    let mut from = 0;
    while let Some(found) = lower[from..].find(needle) {
        out.push_str(&text[from..from + found]);
        out.push_str(with);
        from += found + needle.len();
    }
    out.push_str(&text[from..]);
    out
}

fn replace_alpha_months(text: &str) -> String {
    let names = [
        "jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec",
    ];
    names
        .iter()
        .enumerate()
        .fold(text.to_string(), |acc, (i, name)| {
            replace_ci(&acc, name, &(i + 1).to_string())
        })
}

fn replace_alpha_days(text: &str) -> String {
    let mut out = replace_ci(text, "-sun", "-7");
    for (i, name) in ["sun", "mon", "tue", "wed", "thu", "fri", "sat"]
        .iter()
        .enumerate()
    {
        out = replace_ci(&out, name, &i.to_string());
    }
    out
}

fn handle_nicknames(pattern: &str) -> Result<String, CronError> {
    let lower = pattern.trim().to_lowercase();
    Ok(match lower.as_str() {
        "@yearly" | "@annually" => "0 0 1 1 *".to_string(),
        "@monthly" => "0 0 1 * *".to_string(),
        "@weekly" => "0 0 * * 0".to_string(),
        "@daily" | "@midnight" => "0 0 * * *".to_string(),
        "@hourly" => "0 * * * *".to_string(),
        "@reboot" => {
            return err("CronPattern: @reboot is not supported in this environment. This is an event-based trigger that requires system startup detection.".into());
        }
        _ => pattern.to_string(),
    })
}

/// JavaScript `parseInt(text, 10)` of the leading digits; `None` for NaN.
fn parse_int_prefix(text: &str) -> Option<i64> {
    let digits: String = text.chars().take_while(char::is_ascii_digit).collect();
    if digits.is_empty() {
        None
    } else {
        digits.parse().ok()
    }
}

/// Whether croner takes the text for a date and not for a pattern: its first colon stands behind
/// something.
fn is_date(pattern: &str) -> bool {
    pattern.find(':').is_some_and(|index| index > 0)
}

fn is_js_space(c: char) -> bool {
    matches!(
        c,
        '\t' | '\n' | '\u{0B}' | '\u{0C}' | '\r' | ' ' | '\u{A0}' | '\u{1680}' | '\u{2000}'
            ..='\u{200A}'
                | '\u{2028}'
                | '\u{2029}'
                | '\u{202F}'
                | '\u{205F}'
                | '\u{3000}'
                | '\u{FEFF}'
    )
}

impl Cron {
    fn empty(pattern: &str) -> Cron {
        Cron {
            pattern: pattern.to_string(),
            second: [false; 60],
            minute: [false; 60],
            hour: [false; 24],
            day: [false; 31],
            month: [false; 12],
            day_of_week: [0; 7],
            year: vec![false; YEARS],
            last_day_of_month: false,
            last_weekday: false,
            nearest_weekdays: [false; 31],
            star_dom: false,
            star_dow: false,
            star_year: false,
            use_and_logic: false,
        }
    }

    /// Parses a cron expression of 5 to 7 fields (`second` and `year` optional), nicknames
    /// (`@daily`), names (`JAN`, `MON`) and the modifiers `L`, `W`, `#`, `+`, `?`.
    pub fn parse(pattern: &str) -> Result<Cron, CronError> {
        let mut cron = Cron::empty(pattern);
        if is_date(pattern) {
            return match parse_date(pattern) {
                Some(_) => Ok(cron),
                None => err("Invalid ISO8601 passed to timezone parser.".into()),
            };
        }
        let mut text = pattern.to_string();
        if text.contains('@') {
            text = handle_nicknames(&text)?
                .trim_matches(is_js_space)
                .to_string();
        }
        let mut parts: Vec<String> = text
            .split(is_js_space)
            .filter(|s| !s.is_empty())
            .map(String::from)
            .collect();
        if parts.is_empty() {
            parts.push(String::new());
        }
        if parts.len() < 5 || parts.len() > 7 {
            return err(format!(
                "CronPattern: invalid configuration format ('{text}'), exactly five, six, or seven space separated parts are required."
            ));
        }
        if parts.len() == 5 {
            parts.insert(0, "0".to_string());
        }
        if parts.len() == 6 {
            parts.push("*".to_string());
        }
        if parts[3].eq_ignore_ascii_case("LW") {
            cron.last_weekday = true;
            parts[3] = String::new();
        } else if parts[3].to_ascii_uppercase().contains('L') {
            parts[3] = parts[3].replace(['L', 'l'], "");
            cron.last_day_of_month = true;
        }
        if parts[3] == "*" {
            cron.star_dom = true;
        }
        if parts[6] == "*" {
            cron.star_year = true;
        }
        if parts[4].chars().count() >= 3 {
            parts[4] = replace_alpha_months(&parts[4]);
        }
        if parts[5].chars().count() >= 3 {
            parts[5] = replace_alpha_days(&parts[5]);
        }
        if let Some(rest) = parts[5].strip_prefix('+') {
            cron.use_and_logic = true;
            parts[5] = rest.to_string();
            if parts[5].is_empty() {
                return err(
                    "CronPattern: Day-of-week field cannot be empty after '+' modifier.".into(),
                );
            }
        }
        if parts[5] == "*" {
            cron.star_dow = true;
        }
        if text.contains('?') {
            for part in parts.iter_mut().take(6) {
                *part = part.replace('?', "*");
            }
            parts[6] = parts[6].replace('?', "*");
        }
        for (index, part) in parts.iter().enumerate() {
            let allowed = |c: char| {
                c.is_ascii_digit()
                    || matches!(c, '/' | '*' | ',' | '-')
                    || (index == 3 && matches!(c, 'W' | 'w' | 'L' | 'l'))
                    || (index == 5 && matches!(c, '#' | 'L' | 'l'))
            };
            if !part.chars().all(allowed) {
                return err(format!(
                    "CronPattern: configuration entry {index} ({part}) contains illegal characters."
                ));
            }
        }
        cron.part_to_array(Part::Second, &parts[0], 0, Nth::Number(1))?;
        cron.part_to_array(Part::Minute, &parts[1], 0, Nth::Number(1))?;
        cron.part_to_array(Part::Hour, &parts[2], 0, Nth::Number(1))?;
        cron.part_to_array(Part::Day, &parts[3], -1, Nth::Number(1))?;
        cron.part_to_array(Part::Month, &parts[4], -1, Nth::Number(1))?;
        cron.part_to_array(Part::DayOfWeek, &parts[5], 0, Nth::Any)?;
        cron.part_to_array(Part::Year, &parts[6], 0, Nth::Number(1))?;
        Ok(cron)
    }

    /// The expression as given.
    pub fn pattern(&self) -> &str {
        &self.pattern
    }

    fn part_to_array(
        &mut self,
        part: Part,
        token: &str,
        offset: i64,
        fill: Nth,
    ) -> Result<(), CronError> {
        let allow_empty = (part == Part::Day && self.last_day_of_month)
            || (part == Part::Day && self.last_weekday);
        if token.is_empty() && !allow_empty {
            return err(format!(
                "CronPattern: configuration entry {} ({token}) is empty, check for trailing spaces.",
                part.label()
            ));
        }
        if token == "*" {
            for index in 0..part.len() {
                self.set_slot(part, index, fill)?;
            }
            return Ok(());
        }
        let pieces: Vec<&str> = token.split(',').collect();
        if pieces.len() > 1 {
            for piece in pieces {
                self.part_to_array(part, piece, offset, fill)?;
            }
        } else if token.contains('-') && token.contains('/') {
            self.handle_range_with_stepping(token, part, offset, fill)?;
        } else if token.contains('-') {
            self.handle_range(token, part, offset, fill)?;
        } else if token.contains('/') {
            self.handle_stepping(token, part, offset, fill)?;
        } else if !token.is_empty() {
            self.handle_number(token, part, offset, fill)?;
        }
        Ok(())
    }

    fn extract_nth(token: &str, part: Part) -> Result<(String, Option<Nth>), CronError> {
        if token.contains('#') {
            if part != Part::DayOfWeek {
                return err("CronPattern: nth (#) only allowed in day-of-week field".into());
            }
            let mut split = token.split('#');
            let base = split.next().unwrap_or("").to_string();
            let nth = split.next().unwrap_or("");
            if nth.eq_ignore_ascii_case("L") {
                return Ok((base, Some(Nth::Last)));
            }
            // croner reads a mark with nothing behind it as every such weekday.
            if nth.is_empty() {
                return Ok((base, None));
            }
            let parsed = nth
                .parse::<u32>()
                .ok()
                .or_else(|| parse_int_prefix(nth).map(|n| n as u32));
            return match parsed {
                Some(n) if (1..6).contains(&n) && nth.chars().all(|c| c.is_ascii_digit()) => {
                    Ok((base, Some(Nth::Number(n))))
                }
                _ => err(format!(
                    "CronPattern: nth weekday out of range, should be 1-5 or L. Value: {nth}, Type: string"
                )),
            };
        }
        if token.to_ascii_uppercase().ends_with('L') {
            if part != Part::DayOfWeek {
                return err("CronPattern: L modifier only allowed in day-of-week field (use L alone for day-of-month)".into());
            }
            return Ok((token[..token.len() - 1].to_string(), Some(Nth::Last)));
        }
        Ok((token.to_string(), None))
    }

    fn handle_number(
        &mut self,
        token: &str,
        part: Part,
        offset: i64,
        fill: Nth,
    ) -> Result<(), CronError> {
        let (base, nth) = Self::extract_nth(token, part)?;
        let nearest = token.to_ascii_uppercase().contains('W');
        if part != Part::Day && nearest {
            return err(
                "CronPattern: Nearest weekday modifier (W) only allowed in day-of-month.".into(),
            );
        }
        let target = if nearest { Part::NearestWeekdays } else { part };
        let Some(number) = parse_int_prefix(&base) else {
            return err(format!(
                "CronPattern: {} is not a number: '{token}'",
                part.label()
            ));
        };
        self.set_part(target, number + offset, nth.unwrap_or(fill))
    }

    fn validate_range(
        &self,
        from: i64,
        to: i64,
        step: Option<i64>,
        part: Part,
        token: &str,
    ) -> Result<(), CronError> {
        if from > to {
            return err(format!(
                "CronPattern: From value is larger than to value: '{token}'"
            ));
        }
        if let Some(step) = step {
            if step == 0 {
                return err("CronPattern: Syntax error, illegal stepping: 0".into());
            }
            if step > part.len() as i64 {
                return err(format!(
                    "CronPattern: Syntax error, steps cannot be greater than maximum value of part ({})",
                    part.len()
                ));
            }
        }
        Ok(())
    }

    fn handle_range_with_stepping(
        &mut self,
        token: &str,
        part: Part,
        offset: i64,
        fill: Nth,
    ) -> Result<(), CronError> {
        if token.to_ascii_uppercase().contains('W') {
            return err(
                "CronPattern: Syntax error, W is not allowed in ranges with stepping.".into(),
            );
        }
        let (base, nth) = Self::extract_nth(token, part)?;
        let illegal = || {
            CronError(format!(
                "CronPattern: Syntax error, illegal range with stepping: '{token}'"
            ))
        };
        let (range, step) = base.split_once('/').ok_or_else(illegal)?;
        let (low, high) = range.split_once('-').ok_or_else(illegal)?;
        let all_digits = |s: &str| !s.is_empty() && s.chars().all(|c| c.is_ascii_digit());
        if !(all_digits(low) && all_digits(high) && all_digits(step)) {
            return Err(illegal());
        }
        let low = low.parse::<i64>().map_err(|_| illegal())? + offset;
        let high = high.parse::<i64>().map_err(|_| illegal())? + offset;
        let step = step.parse::<i64>().map_err(|_| illegal())?;
        self.validate_range(low, high, Some(step), part, token)?;
        let mut value = low;
        while value <= high {
            self.set_part(part, value, nth.unwrap_or(fill))?;
            value += step;
        }
        Ok(())
    }

    fn handle_range(
        &mut self,
        token: &str,
        part: Part,
        offset: i64,
        fill: Nth,
    ) -> Result<(), CronError> {
        if token.to_ascii_uppercase().contains('W') {
            return err("CronPattern: Syntax error, W is not allowed in a range.".into());
        }
        let (base, nth) = Self::extract_nth(token, part)?;
        let pieces: Vec<&str> = base.split('-').collect();
        if pieces.len() != 2 {
            return err(format!(
                "CronPattern: Syntax error, illegal range: '{token}'"
            ));
        }
        let Some(low) = parse_int_prefix(pieces[0]) else {
            return err("CronPattern: Syntax error, illegal lower range (NaN)".into());
        };
        let Some(high) = parse_int_prefix(pieces[1]) else {
            return err("CronPattern: Syntax error, illegal upper range (NaN)".into());
        };
        let (low, high) = (low + offset, high + offset);
        self.validate_range(low, high, None, part, token)?;
        for value in low..=high {
            self.set_part(part, value, nth.unwrap_or(fill))?;
        }
        Ok(())
    }

    fn handle_stepping(
        &mut self,
        token: &str,
        part: Part,
        offset: i64,
        fill: Nth,
    ) -> Result<(), CronError> {
        let _ = offset;
        if token.to_ascii_uppercase().contains('W') {
            return err(
                "CronPattern: Syntax error, W is not allowed in parts with stepping.".into(),
            );
        }
        let (base, nth) = Self::extract_nth(token, part)?;
        let pieces: Vec<&str> = base.split('/').collect();
        if pieces.len() != 2 {
            return err(format!(
                "CronPattern: Syntax error, illegal stepping: '{token}'"
            ));
        }
        if pieces[0].is_empty() {
            return err(format!(
                "CronPattern: Syntax error, stepping with missing prefix ('{token}') is not allowed. Use wildcard (*/step) or range (min-max/step) instead."
            ));
        }
        if pieces[0] != "*" {
            return err(format!(
                "CronPattern: Syntax error, stepping with numeric prefix ('{token}') is not allowed. Use wildcard (*/step) or range (min-max/step) instead."
            ));
        }
        let Some(step) = parse_int_prefix(pieces[1]) else {
            return err("CronPattern: Syntax error, illegal stepping: (NaN)".into());
        };
        self.validate_range(0, part.len() as i64 - 1, Some(step), part, token)?;
        let mut value = 0i64;
        while (value as usize) < part.len() {
            self.set_part(part, value, nth.unwrap_or(fill))?;
            value += step;
        }
        Ok(())
    }

    fn set_part(&mut self, part: Part, value: i64, nth: Nth) -> Result<(), CronError> {
        let mut value = value;
        let label = part.label();
        match part {
            Part::DayOfWeek => {
                if value == 7 {
                    value = 0;
                }
                if !(0..=6).contains(&value) {
                    return err(format!("CronPattern: Invalid value for dayOfWeek: {value}"));
                }
                return self.set_nth_weekday(value as usize, nth);
            }
            Part::Second | Part::Minute if !(0..60).contains(&value) => {
                return err(format!("CronPattern: Invalid value for {label}: {value}"));
            }
            Part::Hour if !(0..24).contains(&value) => {
                return err(format!("CronPattern: Invalid value for {label}: {value}"));
            }
            Part::Day | Part::NearestWeekdays if !(0..31).contains(&value) => {
                return err(format!("CronPattern: Invalid value for {label}: {value}"));
            }
            Part::Month if !(0..12).contains(&value) => {
                return err(format!("CronPattern: Invalid value for {label}: {value}"));
            }
            Part::Year if !(1..10_000).contains(&value) => {
                return err(format!(
                    "CronPattern: Invalid value for {label}: {value} (supported range: 1-9999)"
                ));
            }
            _ => {}
        }
        self.set_slot(part, value as usize, nth)
    }

    fn set_slot(&mut self, part: Part, index: usize, nth: Nth) -> Result<(), CronError> {
        match part {
            Part::Second => self.second[index] = true,
            Part::Minute => self.minute[index] = true,
            Part::Hour => self.hour[index] = true,
            Part::Day => self.day[index] = true,
            Part::Month => self.month[index] = true,
            Part::Year => self.year[index] = true,
            Part::NearestWeekdays => self.nearest_weekdays[index] = true,
            Part::DayOfWeek => return self.set_nth_weekday(index, nth),
        }
        Ok(())
    }

    fn set_nth_weekday(&mut self, weekday: usize, nth: Nth) -> Result<(), CronError> {
        match nth {
            Nth::Last => self.day_of_week[weekday] |= LAST_BIT,
            Nth::Any => self.day_of_week[weekday] = ALL_NTH,
            Nth::Number(n) if (1..6).contains(&n) => {
                self.day_of_week[weekday] |= NTH_BITS[n as usize - 1];
            }
            Nth::Number(n) => {
                return err(format!(
                    "CronPattern: nth weekday out of range, should be 1-5 or L. Value: {n}, Type: number"
                ));
            }
        }
        Ok(())
    }

    fn slot(&self, part: Part, index: usize) -> bool {
        match part {
            Part::Second => self.second.get(index).copied().unwrap_or(false),
            Part::Minute => self.minute.get(index).copied().unwrap_or(false),
            Part::Hour => self.hour.get(index).copied().unwrap_or(false),
            Part::Day => self.day.get(index).copied().unwrap_or(false),
            Part::Month => self.month.get(index).copied().unwrap_or(false),
            Part::Year => self.year.get(index).copied().unwrap_or(false),
            Part::NearestWeekdays => self.nearest_weekdays.get(index).copied().unwrap_or(false),
            Part::DayOfWeek => false,
        }
    }

    /// The instant of a pattern that is a date. A date without a zone is in `tz`; croner drops the
    /// milliseconds and keeps the wall clock, so an hour that occurs twice is its first occurrence.
    fn date_in(&self, tz: &Tz) -> Option<i64> {
        let offset = |wall_ms| {
            wall_ms
                - tz.local_to_utc(&Civil::from_wall_ms(wall_ms))
                    .resolve_like_js()
        };
        let mut date = CronDate::from_ms(parse_date_local(&self.pattern, &offset)?, tz);
        date.ms = 0;
        Some(date.to_ms(tz))
    }

    /// The next run strictly after `from_ms`, as croner's `nextRun(new Date(from_ms))` in
    /// the zone `tz`. `None` when there is none (before year 3000 for open-ended patterns).
    pub fn next_after(&self, from_ms: i64, tz: &Tz) -> Option<i64> {
        if is_date(&self.pattern) {
            return self.date_in(tz).filter(|&date| date > from_ms);
        }
        let mut date = CronDate::from_ms(from_ms, tz);
        date.second += 1;
        date.ms = 0;
        date.apply();
        date.recurse(self)?;
        Some(date.to_ms(tz))
    }

    /// The last run strictly before `from_ms`, as croner's `previousRuns(1, new Date(from_ms))`.
    pub fn previous_before(&self, from_ms: i64, tz: &Tz) -> Option<i64> {
        if is_date(&self.pattern) {
            return self.date_in(tz).filter(|&date| date < from_ms);
        }
        let mut date = CronDate::from_ms(from_ms, tz);
        date.second -= 1;
        date.ms = 0;
        date.apply();
        date.recurse_backward(self)?;
        Some(date.to_ms(tz))
    }
}

/// Parses `expression` and reports whether it is a valid cron expression (the check
/// `isValidCronExpr` makes).
pub fn is_valid(expression: &str) -> bool {
    Cron::parse(expression).is_ok()
}

// ---------------------------------------------------------------------------------------------
// CronDate: wall-clock fields with croner's arithmetic
// ---------------------------------------------------------------------------------------------

#[derive(Debug, Clone, Copy)]
struct CronDate {
    year: i64,
    month: i64,
    day: i64,
    hour: i64,
    minute: i64,
    second: i64,
    ms: i64,
}

/// croner's table of levels: the field, its parent and the offset of its table index.
const LEVELS: [(Part, Option<Part>, i64); 5] = [
    (Part::Month, None, 0),
    (Part::Day, Some(Part::Month), -1),
    (Part::Hour, Some(Part::Day), 0),
    (Part::Minute, Some(Part::Hour), 0),
    (Part::Second, Some(Part::Minute), 0),
];

impl CronDate {
    fn from_ms(ms: i64, tz: &Tz) -> CronDate {
        let civil = tz.civil_at(ms);
        CronDate {
            year: civil.year,
            month: i64::from(civil.month) - 1,
            day: i64::from(civil.day),
            hour: i64::from(civil.hour),
            minute: i64::from(civil.minute),
            second: i64::from(civil.second),
            ms: ms.rem_euclid(1000),
        }
    }

    fn to_ms(self, tz: &Tz) -> i64 {
        let civil = Civil {
            year: self.year,
            month: (self.month + 1) as u32,
            day: self.day as u32,
            hour: self.hour as u32,
            minute: self.minute as u32,
            second: self.second as u32,
            millisecond: self.ms as u32,
        };
        tz.local_to_utc(&civil).resolve_like_js()
    }

    fn get(&self, part: Part) -> i64 {
        match part {
            Part::Month => self.month,
            Part::Day => self.day,
            Part::Hour => self.hour,
            Part::Minute => self.minute,
            Part::Second => self.second,
            _ => self.year,
        }
    }

    fn set(&mut self, part: Part, value: i64) {
        match part {
            Part::Month => self.month = value,
            Part::Day => self.day = value,
            Part::Hour => self.hour = value,
            Part::Minute => self.minute = value,
            Part::Second => self.second = value,
            _ => self.year = value,
        }
    }

    /// `Date.UTC`-style normalisation of out-of-range fields; true when it changed anything.
    fn apply(&mut self) -> bool {
        let out_of_range = self.month > 11
            || self.month < 0
            || (0..12).contains(&self.month) && self.day > MONTH_DAYS[self.month as usize]
            || self.day < 1
            || self.hour > 59
            || self.minute > 59
            || self.second > 59
            || self.hour < 0
            || self.minute < 0
            || self.second < 0;
        if !out_of_range {
            return false;
        }
        let year = self.year + self.month.div_euclid(12);
        let month = self.month.rem_euclid(12);
        let days = crate::tz::days_from_civil(year, (month + 1) as u32, 1) + self.day - 1;
        let total =
            ((days * 24 + self.hour) * 60 + self.minute) * 60_000 + self.second * 1000 + self.ms;
        let civil = Civil::from_wall_ms(total);
        self.year = civil.year;
        self.month = i64::from(civil.month) - 1;
        self.day = i64::from(civil.day);
        self.hour = i64::from(civil.hour);
        self.minute = i64::from(civil.minute);
        self.second = i64::from(civil.second);
        self.ms = i64::from(civil.millisecond);
        true
    }

    fn last_day_of_month(&self, year: i64, month: i64) -> i64 {
        if month != 1 {
            MONTH_DAYS[month.rem_euclid(12) as usize]
        } else {
            i64::from(days_in_month(year, 2))
        }
    }

    fn weekday_of(year: i64, month: i64, day: i64) -> i64 {
        i64::from(weekday(year, (month + 1) as u32, day as u32))
    }

    fn last_weekday(&self, year: i64, month: i64) -> i64 {
        let last = self.last_day_of_month(year, month);
        match Self::weekday_of(year, month, last) {
            0 => last - 2,
            6 => last - 1,
            _ => last,
        }
    }

    fn nearest_weekday(&self, year: i64, month: i64, day: i64) -> i64 {
        let last = self.last_day_of_month(year, month);
        if day > last {
            return -1;
        }
        match Self::weekday_of(year, month, day) {
            0 => {
                if day == last {
                    day - 2
                } else {
                    day + 1
                }
            }
            6 => {
                if day == 1 {
                    day + 2
                } else {
                    day - 1
                }
            }
            _ => day,
        }
    }

    fn is_nth_weekday(&self, year: i64, month: i64, day: i64, mask: u8) -> bool {
        let wd = Self::weekday_of(year, month, day);
        let occurrence = (1..=day)
            .filter(|&d| Self::weekday_of(year, month, d) == wd)
            .count();
        if mask & ALL_NTH != 0 && occurrence >= 1 && NTH_BITS[occurrence - 1] & mask != 0 {
            return true;
        }
        if mask & LAST_BIT != 0 {
            let last = self.last_day_of_month(year, month);
            return !(day + 1..=last).any(|d| Self::weekday_of(year, month, d) == wd);
        }
        false
    }

    /// croner's `_findMatch`: 1 when the field kept its value, 2 when it moved, 3 when no
    /// value is left in that direction.
    fn find_match(&mut self, cron: &Cron, part: Part, offset: i64, direction: i64) -> u8 {
        let before = self.get(part);
        let last_day = cron
            .last_day_of_month
            .then(|| self.last_day_of_month(self.year, self.month));
        let first_weekday = (!cron.star_dow && part == Part::Day)
            .then(|| Self::weekday_of(self.year, self.month, 1));
        let mut index = self.get(part) + offset;
        let len = part.len() as i64;
        while if direction == 1 {
            index < len
        } else {
            index >= 0
        } {
            let mut hit = cron.slot(part, index as usize);
            if part == Part::Day && !hit {
                for (c, &set) in cron.nearest_weekdays.iter().enumerate() {
                    if set {
                        let nearest =
                            self.nearest_weekday(self.year, self.month, c as i64 - offset);
                        if nearest == -1 {
                            continue;
                        }
                        if nearest == index - offset {
                            hit = true;
                            break;
                        }
                    }
                }
            }
            if part == Part::Day
                && cron.last_weekday
                && index - offset == self.last_weekday(self.year, self.month)
            {
                hit = true;
            }
            if part == Part::Day && cron.last_day_of_month && Some(index - offset) == last_day {
                hit = true;
            }
            if part == Part::Day && !cron.star_dow {
                let first = first_weekday.unwrap_or(0);
                let mask = cron.day_of_week[((first + (index - offset - 1)) % 7) as usize];
                let dow_hit =
                    mask != 0 && self.is_nth_weekday(self.year, self.month, index - offset, mask);
                hit = if cron.use_and_logic {
                    hit && dow_hit
                } else if !cron.star_dom {
                    hit || dow_hit
                } else {
                    hit && dow_hit
                };
            }
            if hit {
                self.set(part, index - offset);
                return if before != self.get(part) { 2 } else { 1 };
            }
            index += direction;
        }
        3
    }

    /// croner's `recurse`, written as a loop (every recursive call there is a tail call).
    fn recurse(&mut self, cron: &Cron) -> Option<()> {
        let mut level: isize = 0;
        loop {
            if level == 0 && !cron.star_year {
                if self.year >= 0 && (self.year as usize) < YEARS && !cron.year[self.year as usize]
                {
                    let next = (self.year as usize + 1..YEARS).find(|&y| cron.year[y])?;
                    self.year = next as i64;
                    self.month = 0;
                    self.day = 1;
                    self.hour = 0;
                    self.minute = 0;
                    self.second = 0;
                    self.ms = 0;
                }
                if self.year >= 10_000 {
                    return None;
                }
            }
            let (part, parent, offset) = *LEVELS.get(usize::try_from(level).ok()?)?;
            let found = self.find_match(cron, part, offset, 1);
            if found > 1 {
                for &(lower, _, lower_offset) in &LEVELS[level as usize + 1..] {
                    self.set(lower, -lower_offset);
                }
                if found == 3 {
                    let parent = parent.unwrap_or(Part::Year);
                    self.set(parent, self.get(parent) + 1);
                    self.set(part, -offset);
                    self.apply();
                    if level == 0 && !cron.star_year {
                        while self.year >= 0
                            && (self.year as usize) < YEARS
                            && !cron.year[self.year as usize]
                            && self.year < 10_000
                        {
                            self.year += 1;
                        }
                        if self.year >= 10_000 || self.year as usize >= YEARS {
                            return None;
                        }
                    }
                    level = 0;
                    continue;
                } else if self.apply() {
                    level -= 1;
                    continue;
                }
            }
            level += 1;
            if level as usize >= LEVELS.len() {
                return Some(());
            }
            let limit = if cron.star_year { 3000 } else { 10_000 };
            if self.year >= limit {
                return None;
            }
        }
    }

    fn max_pattern_value(&self, part: Part, cron: &Cron, offset: i64) -> i64 {
        if part == Part::Day && cron.last_day_of_month {
            return self.last_day_of_month(self.year, self.month);
        }
        if part == Part::Day && !cron.star_dow {
            return self.last_day_of_month(self.year, self.month);
        }
        for index in (0..part.len()).rev() {
            if cron.slot(part, index) {
                return index as i64 - offset;
            }
        }
        part.len() as i64 - 1 - offset
    }

    /// croner's `recurseBackward`, as a loop.
    fn recurse_backward(&mut self, cron: &Cron) -> Option<()> {
        let mut level: isize = 0;
        let mut steps = 0u32;
        loop {
            if steps > 10_000 {
                return None;
            }
            if level == 0 && !cron.star_year {
                if self.year >= 0 && (self.year as usize) < YEARS && !cron.year[self.year as usize]
                {
                    let previous = (0..self.year as usize).rev().find(|&y| cron.year[y])?;
                    self.year = previous as i64;
                    self.month = 11;
                    self.day = 31;
                    self.hour = 23;
                    self.minute = 59;
                    self.second = 59;
                    self.ms = 0;
                }
                if self.year < 0 {
                    return None;
                }
            }
            let (part, parent, offset) = *LEVELS.get(usize::try_from(level).ok()?)?;
            let found = self.find_match(cron, part, offset, -1);
            if found > 1 {
                for &(lower, _, lower_offset) in &LEVELS[level as usize + 1..] {
                    let max = self.max_pattern_value(lower, cron, lower_offset);
                    self.set(lower, max);
                }
                if found == 3 {
                    let parent = parent.unwrap_or(Part::Year);
                    self.set(parent, self.get(parent) - 1);
                    if level == 0 {
                        let last = self.last_day_of_month(self.year, self.month);
                        if self.day > last {
                            self.day = last;
                        }
                    }
                    if level == 1 {
                        if self.day <= 0 {
                            self.day = 1;
                        } else {
                            let mut year = self.year;
                            let mut month = self.month;
                            while month < 0 {
                                month += 12;
                                year -= 1;
                            }
                            while month > 11 {
                                month -= 12;
                                year += 1;
                            }
                            let last = self.last_day_of_month(year, month);
                            if self.day > last {
                                self.day = last;
                            }
                        }
                    }
                    self.apply();
                    let max = self.max_pattern_value(part, cron, offset);
                    if part == Part::Day {
                        let last = self.last_day_of_month(self.year, self.month);
                        self.set(part, max.min(last));
                    } else {
                        self.set(part, max);
                    }
                    self.apply();
                    if level == 0 {
                        let day_max = self.max_pattern_value(Part::Day, cron, LEVELS[1].2);
                        let last = self.last_day_of_month(self.year, self.month);
                        let day = day_max.min(last);
                        if day != self.day {
                            self.day = day;
                            self.hour = self.max_pattern_value(Part::Hour, cron, LEVELS[2].2);
                            self.minute = self.max_pattern_value(Part::Minute, cron, LEVELS[3].2);
                            self.second = self.max_pattern_value(Part::Second, cron, LEVELS[4].2);
                        }
                    }
                    if level == 0 && !cron.star_year {
                        while self.year >= 0
                            && (self.year as usize) < YEARS
                            && !cron.year[self.year as usize]
                        {
                            self.year -= 1;
                        }
                        if self.year < 0 {
                            return None;
                        }
                    }
                    level = 0;
                    steps += 1;
                    continue;
                } else if self.apply() {
                    level -= 1;
                    steps += 1;
                    continue;
                }
            }
            level += 1;
            if level as usize >= LEVELS.len() {
                return Some(());
            }
            if self.year < 0 {
                return None;
            }
            steps += 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn zone(name: &str) -> Tz {
        Tz::named(name).expect("zone exists in /usr/share/zoneinfo")
    }

    /// Chained `next_after`, as the callers call `nextRun(previous)`.
    fn next_runs(pattern: &str, tz: &str, from: i64, count: usize) -> Vec<i64> {
        let cron = Cron::parse(pattern).expect("valid pattern");
        let tz = zone(tz);
        let mut out = Vec::new();
        let mut cursor = from;
        for _ in 0..count {
            match cron.next_after(cursor, &tz) {
                Some(next) => {
                    out.push(next);
                    cursor = next;
                }
                None => break,
            }
        }
        out
    }

    fn previous_runs(pattern: &str, tz: &str, from: i64, count: usize) -> Vec<i64> {
        let cron = Cron::parse(pattern).expect("valid pattern");
        let tz = zone(tz);
        let mut out = Vec::new();
        let mut cursor = from;
        for _ in 0..count {
            match cron.previous_before(cursor, &tz) {
                Some(previous) => {
                    out.push(previous);
                    cursor = previous;
                }
                None => break,
            }
        }
        out
    }

    /// Next runs observed with croner 10.0.1 on the local-time path ZCodium uses (no `timezone`
    /// option, `TZ` set: `./x js lanes/f10/tz_cron_probe.mjs cron local`). With a named
    /// `timezone` option croner resolves a wall time with a 30 minute DST overlap (Lord Howe)
    /// to its second occurrence instead; every other vector is identical on both paths.
    #[test]
    fn next_runs_match_croner_across_dst_gaps_overlaps_and_calendar_modifiers() {
        let cases: &[(&str, &str, i64, &[i64])] = &[
            (
                "30 2 * * *",
                "Europe/Berlin",
                1774699200000,
                &[1774747800000, 1774830600000, 1774917000000],
            ),
            (
                "30 2 * * *",
                "Europe/Berlin",
                1792843200000,
                &[1792888200000, 1792978200000, 1793064600000],
            ),
            (
                "0 * * * *",
                "Europe/Berlin",
                1774742400000,
                &[1774746000000, 1774749600000, 1774753200000, 1774756800000],
            ),
            (
                "0 * * * *",
                "Europe/Berlin",
                1792886400000,
                &[
                    1792893600000,
                    1792897200000,
                    1792900800000,
                    1792904400000,
                    1792908000000,
                ],
            ),
            (
                "30 2 * * *",
                "America/New_York",
                1772884800000,
                &[1772955000000, 1773037800000, 1773124200000],
            ),
            (
                "30 1 * * *",
                "America/New_York",
                1793448000000,
                &[1793511000000, 1793601000000, 1793687400000],
            ),
            (
                "0 2 8 3 *",
                "America/New_York",
                1767225600000,
                &[1772953200000, 1804489200000],
            ),
            (
                "*/15 * * * *",
                "America/New_York",
                1772951400000,
                &[1772952300000, 1772953200000, 1772954100000, 1772955000000],
            ),
            (
                "*/30 * * * *",
                "Australia/Lord_Howe",
                1775311200000,
                &[
                    1775313000000,
                    1775316600000,
                    1775318400000,
                    1775320200000,
                    1775322000000,
                ],
            ),
            (
                "0 9 * * 1-5",
                "Europe/Berlin",
                1774569600000,
                &[1774598400000, 1774854000000, 1774940400000, 1775026800000],
            ),
            (
                "0 0 L * *",
                "UTC",
                1767225600000,
                &[1769817600000, 1772236800000, 1774915200000, 1777507200000],
            ),
            (
                "0 0 15W * *",
                "UTC",
                1769904000000,
                &[1771200000000, 1773619200000, 1776211200000, 1778803200000],
            ),
            (
                "0 0 LW * *",
                "UTC",
                1767225600000,
                &[1769731200000, 1772150400000, 1774915200000],
            ),
            (
                "0 0 * * 5#2",
                "UTC",
                1767225600000,
                &[1767916800000, 1770940800000, 1773360000000],
            ),
            (
                "0 0 * * 5L",
                "UTC",
                1767225600000,
                &[1769731200000, 1772150400000, 1774569600000],
            ),
            (
                "0 0 13 * 5",
                "UTC",
                1767225600000,
                &[1767312000000, 1767916800000, 1768262400000, 1768521600000],
            ),
            (
                "0 0 13 * +5",
                "UTC",
                1767225600000,
                &[1770940800000, 1773360000000, 1794528000000],
            ),
            (
                "0 0 29 2 *",
                "UTC",
                1767225600000,
                &[1835395200000, 1961625600000],
            ),
            (
                "0 0 31 * *",
                "UTC",
                1767225600000,
                &[
                    1769817600000,
                    1774915200000,
                    1780185600000,
                    1785456000000,
                    1788134400000,
                ],
            ),
            (
                "*/10 * * * * *",
                "UTC",
                1767225605000,
                &[1767225610000, 1767225620000, 1767225630000, 1767225640000],
            ),
            ("0 0 0 1 1 * 2030", "UTC", 1767225600000, &[1893456000000]),
            (
                "@daily",
                "UTC",
                1777975200000,
                &[1778025600000, 1778112000000],
            ),
            (
                "0 0 * JAN-MAR MON",
                "UTC",
                1767225600000,
                &[1767571200000, 1768176000000, 1768780800000],
            ),
            (
                "5-10/2 8,20 * * *",
                "Asia/Kolkata",
                1767225600000,
                &[
                    1767234900000,
                    1767235020000,
                    1767235140000,
                    1767278100000,
                    1767278220000,
                    1767278340000,
                ],
            ),
            (
                "0 12 * * *",
                "Pacific/Auckland",
                1790380800000,
                &[1790463600000, 1790550000000, 1790636400000],
            ),
            (
                "59 23 * * *",
                "America/Sao_Paulo",
                1767225600000,
                &[1767236340000, 1767322740000],
            ),
        ];
        for (pattern, tz, from, expected) in cases {
            assert_eq!(
                &next_runs(pattern, tz, *from, expected.len()),
                expected,
                "{pattern} in {tz} from {from}"
            );
        }
    }

    #[test]
    fn previous_runs_match_croner() {
        let cases: &[(&str, &str, i64, &[i64])] = &[
            (
                "30 2 * * *",
                "Europe/Berlin",
                1774828800000,
                &[1774747800000, 1774747800000, 1774747800000],
            ),
            (
                "0 * * * *",
                "Europe/Berlin",
                1792897200000,
                &[1792893600000, 1792886400000, 1792882800000],
            ),
            (
                "0 0 L * *",
                "UTC",
                1773532800000,
                &[1772236800000, 1769817600000, 1767139200000],
            ),
            (
                "*/5 * * * *",
                "America/New_York",
                1772953920000,
                &[1772953800000, 1772953500000, 1772953200000],
            ),
            (
                "0 0 1 1 *",
                "UTC",
                1780272000000,
                &[1767225600000, 1735689600000, 1704067200000],
            ),
        ];
        for (pattern, tz, from, expected) in cases {
            assert_eq!(
                &previous_runs(pattern, tz, *from, expected.len()),
                expected,
                "{pattern} in {tz} before {from}"
            );
        }
    }

    #[test]
    fn invalid_patterns_are_rejected_like_croner() {
        let cases: &[(&str, bool)] = &[
            ("", false),
            ("* * * *", false),
            ("* * * * * * * *", false),
            ("60 * * * *", false),
            ("* 24 * * *", false),
            ("* * 32 * *", false),
            ("* * 0 * *", false),
            ("* * * 13 *", false),
            ("* * * * 8", false),
            ("*/0 * * * *", false),
            ("5/10 * * * *", false),
            ("10-5 * * * *", false),
            ("a b c d e", false),
            ("@reboot", false),
            ("* * W * *", false),
            ("0 0 1,L * *", true),
            ("0 0 * * 1#6", false),
            ("*/5 * * * *", true),
            ("0 9 * * mon-fri", true),
            ("0 0 1 jan *", true),
        ];
        for (pattern, valid) in cases {
            assert_eq!(is_valid(pattern), *valid, "is_valid({pattern:?})");
        }
        let message = Cron::parse("* * * *")
            .err()
            .map(|e| e.0)
            .unwrap_or_default();
        assert_eq!(
            message,
            "CronPattern: invalid configuration format ('* * * *'), exactly five, six, or seven space separated parts are required."
        );
    }

    /// Rows of croner 10.0.1 (node 26.15.0; 24.14.0, which the original pins, is not measured).
    const RECORD: &str = include_str!("../../../lanes/t26/cron_date_probe.out");

    fn rows(kind: &str) -> Vec<serde_json::Value> {
        RECORD
            .lines()
            .map(|line| serde_json::from_str::<serde_json::Value>(line).expect("a row is JSON"))
            .filter(|row| row["kind"] == kind)
            .collect()
    }

    /// The error text of a row without the name of its class.
    fn message(row: &serde_json::Value) -> Option<&str> {
        row["error"]
            .as_str()
            .and_then(|text| text.split_once(": "))
            .map(|(_, message)| message)
    }

    #[test]
    fn a_text_with_a_colon_is_the_date_that_croner_reads() {
        let rows = rows("date");
        assert_eq!(rows.len(), 54);
        let mut waiting = 0;
        let mut differ = Vec::new();
        for row in &rows {
            let input = row["input"].as_str().expect("a text");
            let tz = zone(row["zone"].as_str().expect("a zone"));
            let cron = match Cron::parse(input) {
                Ok(cron) => cron,
                // Node takes both; they wait on `zc_json::date::parse_date`.
                Err(_) if ["1/2/2030 10:00", "2030/01/02 10:00"].contains(&input) => {
                    assert_eq!(row["valid"], true, "{input}");
                    waiting += 1;
                    continue;
                }
                Err(error) => {
                    if Some(error.0.as_str()) != message(row) {
                        differ.push(format!("{input:?} refused: {error}"));
                    }
                    continue;
                }
            };
            if row["valid"] != true {
                differ.push(format!("{input:?} accepted"));
                continue;
            }
            for run in row["runs"].as_array().expect("runs") {
                let from = run["from"].as_i64().expect("an instant");
                let next = cron.next_after(from, &tz);
                let previous = cron.previous_before(from, &tz);
                if next != run["next"].as_i64() || previous != run["previous"].as_i64() {
                    differ.push(format!("{input:?} from {from}: {next:?} {previous:?}"));
                }
            }
        }
        assert!(differ.is_empty(), "{}", differ.join("\n"));
        assert_eq!(waiting, 2);
    }

    #[test]
    fn a_weekday_with_a_mark_runs_as_in_croner() {
        let rows = rows("nth");
        assert_eq!(rows.len(), 19);
        let mut differ = Vec::new();
        for row in &rows {
            let input = row["input"].as_str().expect("a text");
            // croner takes this one and then exceeds the depth of its own recursion.
            if message(row) == Some("Maximum call stack size exceeded") {
                assert_eq!(input, "0 0 1 * +5#L");
                continue;
            }
            match Cron::parse(input) {
                Err(error) => {
                    if Some(error.0.as_str()) != message(row) {
                        differ.push(format!("{input:?} refused: {error}"));
                    }
                }
                Ok(_) if row["valid"] != true => differ.push(format!("{input:?} accepted")),
                Ok(_) => {
                    let from = row["from"].as_i64().expect("an instant");
                    let next = next_runs(input, "UTC", from, 4);
                    let previous = previous_runs(input, "UTC", from, 2);
                    if serde_json::json!(next) != row["next"]
                        || serde_json::json!(previous) != row["previous"]
                    {
                        differ.push(format!("{input:?}: {next:?} {previous:?}"));
                    }
                }
            }
        }
        assert!(differ.is_empty(), "{}", differ.join("\n"));
    }

    #[test]
    fn a_pattern_that_never_matches_ends_instead_of_looping() {
        let cron = Cron::parse("0 0 31 2 *").expect("valid pattern");
        assert_eq!(cron.next_after(1_767_225_600_000, &Tz::utc()), None);
    }

    #[test]
    fn the_local_zone_works_end_to_end() {
        let cron = Cron::parse("*/5 * * * *").expect("valid pattern");
        let next = cron
            .next_after(1_767_225_600_000, &Tz::local())
            .expect("a next run exists");
        assert!(next > 1_767_225_600_000 && next - 1_767_225_600_000 <= 300_000);
    }
}
