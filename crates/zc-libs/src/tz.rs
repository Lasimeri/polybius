//! Time zones from the system's TZif files (`/usr/share/zoneinfo`): the port's replacement for
//! the zone lookups that `Intl.DateTimeFormat` and the JavaScript `Date` do for `croner` and the
//! callers' local-time arithmetic.
//!
//! A [`Tz`] answers two questions: which UTC offset applies at an instant ([`Tz::offset_at`]),
//! and which instants a wall-clock time can mean ([`Tz::local_to_utc`], which reports the two
//! odd cases of daylight saving time: a time that does not exist and a time that happens twice).
//! TZif versions 1 to 4 are read, including the POSIX TZ footer that describes every
//! transition after the last stored one.
//!
//! Differences from `Intl`: leap seconds are ignored, as in every JavaScript engine.

use std::fmt;
use std::path::PathBuf;
use std::sync::Arc;

/// Directory of the TZif database.
const ZONEINFO: &str = "/usr/share/zoneinfo";

/// A wall-clock time without a zone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Civil {
    /// Proleptic Gregorian year.
    pub year: i64,
    /// Month, 1 to 12.
    pub month: u32,
    /// Day of the month, 1 to 31.
    pub day: u32,
    /// Hour, 0 to 23.
    pub hour: u32,
    /// Minute, 0 to 59.
    pub minute: u32,
    /// Second, 0 to 59.
    pub second: u32,
    /// Millisecond, 0 to 999.
    pub millisecond: u32,
}

/// What a wall-clock time means in a zone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LocalResult {
    /// Exactly one instant (milliseconds since the epoch).
    Single(i64),
    /// The wall-clock time happens twice (the clocks went back); both instants, earlier first.
    Ambiguous {
        /// The first occurrence, with the offset before the transition.
        earlier: i64,
        /// The second occurrence, with the offset after the transition.
        later: i64,
    },
    /// The wall-clock time does not exist (the clocks jumped forward).
    Gap {
        /// The time read with the offset in force before the gap (the later instant).
        before: i64,
        /// The time read with the offset in force after the gap (the earlier instant).
        after: i64,
    },
}

impl LocalResult {
    /// The instant the JavaScript `Date` constructor picks: the first occurrence of an
    /// ambiguous time, and for a time in a gap the reading with the offset before the gap (so
    /// the time moves forward by the length of the gap).
    pub fn resolve_like_js(&self) -> i64 {
        match *self {
            LocalResult::Single(ms) => ms,
            LocalResult::Ambiguous { earlier, .. } => earlier,
            LocalResult::Gap { before, .. } => before,
        }
    }
}

/// A zone could not be loaded.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TzError(pub String);

impl fmt::Display for TzError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for TzError {}

#[derive(Debug, Clone, Copy)]
struct LocalType {
    utoff: i32,
}

/// When a POSIX TZ rule switches.
#[derive(Debug, Clone, Copy)]
enum RuleDay {
    /// `Mm.w.d`: month, week (5 = last), weekday (0 = Sunday).
    MonthWeekDay(u32, u32, u32),
    /// `Jn`: day 1 to 365, February 29 never counted.
    Julian(u32),
    /// `n`: day 0 to 365, February 29 counted.
    ZeroBased(u32),
}

#[derive(Debug, Clone, Copy)]
struct RuleChange {
    day: RuleDay,
    /// Seconds after local midnight (may be negative or above 24 hours).
    time: i32,
}

#[derive(Debug, Clone)]
struct PosixRule {
    std_utoff: i32,
    dst_utoff: i32,
    start: RuleChange,
    end: RuleChange,
    has_dst: bool,
}

#[derive(Debug)]
enum Data {
    Utc,
    Zone {
        transitions: Vec<i64>,
        indices: Vec<u8>,
        types: Vec<LocalType>,
        footer: Option<PosixRule>,
    },
}

/// A time zone. Cheap to clone.
#[derive(Debug, Clone)]
pub struct Tz {
    name: Arc<str>,
    data: Arc<Data>,
}

// ---------------------------------------------------------------------------------------------
// Calendar arithmetic
// ---------------------------------------------------------------------------------------------

/// Days since 1970-01-01 of a proleptic Gregorian date (month 1 to 12).
pub fn days_from_civil(year: i64, month: u32, day: u32) -> i64 {
    let y = if month <= 2 { year - 1 } else { year };
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400);
    let mp = (i64::from(month) + 9) % 12;
    let doy = (153 * mp + 2) / 5 + i64::from(day) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// The proleptic Gregorian date of a day count since 1970-01-01.
pub fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let year = yoe + era * 400 + i64::from(month <= 2);
    (year, month, day)
}

/// True for a leap year.
pub fn is_leap_year(year: i64) -> bool {
    (year % 4 == 0 && year % 100 != 0) || year % 400 == 0
}

/// Days in a month (1 to 12).
pub fn days_in_month(year: i64, month: u32) -> u32 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        _ => {
            if is_leap_year(year) {
                29
            } else {
                28
            }
        }
    }
}

/// Weekday of a date, 0 = Sunday.
pub fn weekday(year: i64, month: u32, day: u32) -> u32 {
    (days_from_civil(year, month, day) + 4).rem_euclid(7) as u32
}

impl Civil {
    /// The wall-clock time as if it were UTC, in milliseconds since the epoch.
    pub fn to_wall_ms(&self) -> i64 {
        let days = days_from_civil(self.year, self.month, self.day);
        ((days * 24 + i64::from(self.hour)) * 60 + i64::from(self.minute)) * 60_000
            + i64::from(self.second) * 1000
            + i64::from(self.millisecond)
    }

    /// The fields of a wall-clock time given as milliseconds since the epoch.
    pub fn from_wall_ms(wall_ms: i64) -> Civil {
        let days = wall_ms.div_euclid(86_400_000);
        let in_day = wall_ms.rem_euclid(86_400_000);
        let (year, month, day) = civil_from_days(days);
        Civil {
            year,
            month,
            day,
            hour: (in_day / 3_600_000) as u32,
            minute: (in_day / 60_000 % 60) as u32,
            second: (in_day / 1000 % 60) as u32,
            millisecond: (in_day % 1000) as u32,
        }
    }
}

// ---------------------------------------------------------------------------------------------
// POSIX TZ strings
// ---------------------------------------------------------------------------------------------

struct PosixParser<'a> {
    text: &'a [u8],
    pos: usize,
}

impl PosixParser<'_> {
    fn peek(&self) -> Option<u8> {
        self.text.get(self.pos).copied()
    }

    fn name(&mut self) -> Option<()> {
        if self.peek() == Some(b'<') {
            while self.peek()? != b'>' {
                self.pos += 1;
            }
            self.pos += 1;
            return Some(());
        }
        let start = self.pos;
        while self.peek().is_some_and(|c| c.is_ascii_alphabetic()) {
            self.pos += 1;
        }
        (self.pos - start >= 3).then_some(())
    }

    fn number(&mut self) -> Option<i32> {
        let start = self.pos;
        while self.peek().is_some_and(|c| c.is_ascii_digit()) {
            self.pos += 1;
        }
        std::str::from_utf8(&self.text[start..self.pos])
            .ok()?
            .parse()
            .ok()
    }

    /// `[+-]hh[:mm[:ss]]` in seconds.
    fn time(&mut self) -> Option<i32> {
        let sign = match self.peek() {
            Some(b'-') => {
                self.pos += 1;
                -1
            }
            Some(b'+') => {
                self.pos += 1;
                1
            }
            _ => 1,
        };
        let mut seconds = self.number()? * 3600;
        if self.peek() == Some(b':') {
            self.pos += 1;
            seconds += self.number()? * 60;
            if self.peek() == Some(b':') {
                self.pos += 1;
                seconds += self.number()?;
            }
        }
        Some(sign * seconds)
    }

    fn change(&mut self) -> Option<RuleChange> {
        let day = match self.peek()? {
            b'M' => {
                self.pos += 1;
                let month = self.number()? as u32;
                self.pos += 1;
                let week = self.number()? as u32;
                self.pos += 1;
                let weekday = self.number()? as u32;
                RuleDay::MonthWeekDay(month, week, weekday)
            }
            b'J' => {
                self.pos += 1;
                RuleDay::Julian(self.number()? as u32)
            }
            _ => RuleDay::ZeroBased(self.number()? as u32),
        };
        let mut time = 7200;
        if self.peek() == Some(b'/') {
            self.pos += 1;
            time = self.time()?;
        }
        Some(RuleChange { day, time })
    }
}

/// Parses `CET-1CEST,M3.5.0,M10.5.0/3` and the like.
fn parse_posix_tz(text: &str) -> Option<PosixRule> {
    let mut p = PosixParser {
        text: text.as_bytes(),
        pos: 0,
    };
    p.name()?;
    let std_utoff = -p.time()?;
    if p.peek().is_none() {
        let none = RuleChange {
            day: RuleDay::ZeroBased(0),
            time: 0,
        };
        return Some(PosixRule {
            std_utoff,
            dst_utoff: std_utoff,
            start: none,
            end: none,
            has_dst: false,
        });
    }
    p.name()?;
    let dst_utoff = match p.peek() {
        Some(b',') | None => std_utoff + 3600,
        _ => -p.time()?,
    };
    let (start, end) = if p.peek() == Some(b',') {
        p.pos += 1;
        let start = p.change()?;
        if p.peek()? != b',' {
            return None;
        }
        p.pos += 1;
        (start, p.change()?)
    } else {
        // No rule given: the United States rule of the time the format was defined.
        (
            RuleChange {
                day: RuleDay::MonthWeekDay(3, 2, 0),
                time: 7200,
            },
            RuleChange {
                day: RuleDay::MonthWeekDay(11, 1, 0),
                time: 7200,
            },
        )
    };
    Some(PosixRule {
        std_utoff,
        dst_utoff,
        start,
        end,
        has_dst: true,
    })
}

impl RuleChange {
    /// Seconds since the epoch of the local midnight-based change time in `year`, as if the
    /// local clock were UTC.
    fn local_seconds(&self, year: i64) -> i64 {
        let days = match self.day {
            RuleDay::MonthWeekDay(month, week, wd) => {
                let first = weekday(year, month, 1);
                let mut day = 1 + (wd + 7 - first) % 7 + (week - 1) * 7;
                while day > days_in_month(year, month) {
                    day -= 7;
                }
                days_from_civil(year, month, day)
            }
            RuleDay::Julian(n) => {
                let mut day = i64::from(n) - 1;
                if is_leap_year(year) && n >= 60 {
                    day += 1;
                }
                days_from_civil(year, 1, 1) + day
            }
            RuleDay::ZeroBased(n) => days_from_civil(year, 1, 1) + i64::from(n),
        };
        days * 86_400 + i64::from(self.time)
    }
}

impl PosixRule {
    fn offset_at(&self, utc_seconds: i64) -> i32 {
        if !self.has_dst {
            return self.std_utoff;
        }
        let (year, _, _) =
            civil_from_days((utc_seconds + i64::from(self.std_utoff)).div_euclid(86_400));
        let start = self.start.local_seconds(year) - i64::from(self.std_utoff);
        let end = self.end.local_seconds(year) - i64::from(self.dst_utoff);
        let in_dst = if start < end {
            start <= utc_seconds && utc_seconds < end
        } else {
            !(end <= utc_seconds && utc_seconds < start)
        };
        if in_dst {
            self.dst_utoff
        } else {
            self.std_utoff
        }
    }
}

// ---------------------------------------------------------------------------------------------
// TZif
// ---------------------------------------------------------------------------------------------

struct Block<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl Block<'_> {
    fn take(&mut self, n: usize) -> Result<&[u8], TzError> {
        let end = self.pos + n;
        let slice = self
            .bytes
            .get(self.pos..end)
            .ok_or_else(|| TzError("truncated TZif data".into()))?;
        self.pos = end;
        Ok(slice)
    }

    fn be32(&mut self) -> Result<i32, TzError> {
        let b = self.take(4)?;
        Ok(i32::from_be_bytes([b[0], b[1], b[2], b[3]]))
    }

    fn be64(&mut self) -> Result<i64, TzError> {
        let b = self.take(8)?;
        Ok(i64::from_be_bytes([
            b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7],
        ]))
    }
}

struct Counts {
    isut: usize,
    isstd: usize,
    leap: usize,
    time: usize,
    type_: usize,
    char_: usize,
}

fn read_header(block: &mut Block<'_>) -> Result<(u8, Counts), TzError> {
    if block.take(4)? != b"TZif" {
        return Err(TzError("not a TZif file".into()));
    }
    let version = block.take(1)?[0];
    block.take(15)?;
    let mut next = || block.be32().map(|n| n.max(0) as usize);
    let counts = Counts {
        isut: next()?,
        isstd: next()?,
        leap: next()?,
        time: next()?,
        type_: next()?,
        char_: next()?,
    };
    Ok((version, counts))
}

fn parse_tzif(bytes: &[u8]) -> Result<Data, TzError> {
    let mut block = Block { bytes, pos: 0 };
    let (version, counts) = read_header(&mut block)?;
    let mut wide = false;
    let mut counts = counts;
    if version >= b'2' {
        // Skip the 32-bit block and read the 64-bit one that follows.
        let skip = counts.time * 4
            + counts.time
            + counts.type_ * 6
            + counts.char_
            + counts.leap * 8
            + counts.isstd
            + counts.isut;
        block.take(skip)?;
        counts = read_header(&mut block)?.1;
        wide = true;
    }
    let mut transitions = Vec::with_capacity(counts.time);
    for _ in 0..counts.time {
        transitions.push(if wide {
            block.be64()?
        } else {
            i64::from(block.be32()?)
        });
    }
    let indices = block.take(counts.time)?.to_vec();
    let mut types = Vec::with_capacity(counts.type_);
    for _ in 0..counts.type_ {
        let utoff = block.be32()?;
        block.take(2)?;
        types.push(LocalType { utoff });
    }
    if types.is_empty() || indices.iter().any(|&i| usize::from(i) >= types.len()) {
        return Err(TzError("invalid TZif time types".into()));
    }
    block.take(counts.char_)?;
    block.take(counts.leap * if wide { 12 } else { 8 })?;
    block.take(counts.isstd + counts.isut)?;
    let mut footer = None;
    if wide && block.bytes.get(block.pos) == Some(&b'\n') {
        let rest = &block.bytes[block.pos + 1..];
        if let Some(end) = rest.iter().position(|&c| c == b'\n') {
            footer = std::str::from_utf8(&rest[..end])
                .ok()
                .and_then(parse_posix_tz);
        }
    }
    Ok(Data::Zone {
        transitions,
        indices,
        types,
        footer,
    })
}

// ---------------------------------------------------------------------------------------------
// Tz
// ---------------------------------------------------------------------------------------------

impl Tz {
    /// Coordinated Universal Time.
    pub fn utc() -> Tz {
        Tz {
            name: Arc::from("UTC"),
            data: Arc::new(Data::Utc),
        }
    }

    /// The zone called `name` in the IANA database (`Europe/Berlin`, `UTC`, `America/New_York`).
    pub fn named(name: &str) -> Result<Tz, TzError> {
        if name.is_empty()
            || name.starts_with('/')
            || name.split('/').any(|part| part.is_empty() || part == "..")
            || name.contains('\0')
        {
            return Err(TzError(format!("invalid time zone name '{name}'")));
        }
        let path: PathBuf = [ZONEINFO, name].iter().collect();
        let bytes = std::fs::read(&path)
            .map_err(|e| TzError(format!("unknown time zone '{name}': {e}")))?;
        let data = parse_tzif(&bytes).map_err(|e| TzError(format!("time zone '{name}': {e}")))?;
        Ok(Tz {
            name: Arc::from(name),
            data: Arc::new(data),
        })
    }

    /// The system's local zone: `TZ` if it names a zone, else `/etc/localtime`, else UTC.
    pub fn local() -> Tz {
        if let Ok(value) = std::env::var("TZ") {
            let name = value.strip_prefix(':').unwrap_or(&value);
            if !name.is_empty()
                && let Ok(tz) = Tz::named(name)
            {
                return tz;
            }
        }
        if let Ok(target) = std::fs::read_link("/etc/localtime")
            && let Some(name) = target.to_str().and_then(|t| t.split("zoneinfo/").nth(1))
            && let Ok(tz) = Tz::named(name)
        {
            return tz;
        }
        if let Ok(bytes) = std::fs::read("/etc/localtime")
            && let Ok(data) = parse_tzif(&bytes)
        {
            return Tz {
                name: Arc::from("localtime"),
                data: Arc::new(data),
            };
        }
        Tz::utc()
    }

    /// The zone's name as given.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The UTC offset in seconds that applies at `utc_ms` (milliseconds since the epoch).
    pub fn offset_at(&self, utc_ms: i64) -> i32 {
        let Data::Zone {
            transitions,
            indices,
            types,
            footer,
        } = &*self.data
        else {
            return 0;
        };
        let t = utc_ms.div_euclid(1000);
        let position = transitions.partition_point(|&at| at <= t);
        if position == transitions.len()
            && let Some(rule) = footer
        {
            return rule.offset_at(t);
        }
        if position == 0 {
            return types[0].utoff;
        }
        types[usize::from(indices[position - 1])].utoff
    }

    /// The wall-clock fields at `utc_ms`.
    pub fn civil_at(&self, utc_ms: i64) -> Civil {
        Civil::from_wall_ms(utc_ms + i64::from(self.offset_at(utc_ms)) * 1000)
    }

    /// The instants a wall-clock time means in this zone.
    pub fn local_to_utc(&self, civil: &Civil) -> LocalResult {
        let wall = civil.to_wall_ms();
        const DAY_MS: i64 = 86_400_000;
        let before = self.offset_at(wall - DAY_MS);
        let after = self.offset_at(wall + DAY_MS);
        let candidates: Vec<i32> = if before == after {
            vec![before]
        } else {
            vec![before, after]
        };
        let mut valid: Vec<i64> = candidates
            .iter()
            .map(|&offset| wall - i64::from(offset) * 1000)
            .filter(|&instant| {
                let offset = self.offset_at(instant);
                instant + i64::from(offset) * 1000 == wall
            })
            .collect();
        valid.sort_unstable();
        match valid.as_slice() {
            [one] => LocalResult::Single(*one),
            [earlier, later] => LocalResult::Ambiguous {
                earlier: *earlier,
                later: *later,
            },
            _ => LocalResult::Gap {
                before: wall - i64::from(before) * 1000,
                after: wall - i64::from(after) * 1000,
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const INSTANTS: [i64; 23] = [
        -2195942400000,
        -1000,
        0,
        804556800000,
        1579089600000,
        1594814400000,
        1772953199000,
        1772953200000,
        1774745999000,
        1774746000000,
        1792889999000,
        1792890000000,
        1793512799000,
        1793512800000,
        1775314799000,
        1775314800000,
        1791043199000,
        1791043200000,
        2145830400000,
        2224713600000,
        4102444800000,
        4118083200000,
        9230284800000,
    ];

    /// Offsets observed with `Intl.DateTimeFormat` (`./x js lanes/f10/tz_cron_probe.mjs offsets`).
    const OFFSETS: &[(&str, [i32; 23])] = &[
        (
            "UTC",
            [
                0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
            ],
        ),
        (
            "Europe/Berlin",
            [
                3600, 3600, 3600, 7200, 3600, 7200, 3600, 3600, 3600, 7200, 7200, 3600, 3600, 3600,
                7200, 7200, 7200, 7200, 3600, 7200, 3600, 7200, 7200,
            ],
        ),
        (
            "America/New_York",
            [
                -18000, -18000, -18000, -14400, -18000, -14400, -18000, -14400, -14400, -14400,
                -14400, -14400, -14400, -18000, -14400, -14400, -14400, -14400, -18000, -14400,
                -18000, -14400, -14400,
            ],
        ),
        (
            "Asia/Kolkata",
            [
                19270, 19800, 19800, 19800, 19800, 19800, 19800, 19800, 19800, 19800, 19800, 19800,
                19800, 19800, 19800, 19800, 19800, 19800, 19800, 19800, 19800, 19800, 19800,
            ],
        ),
        (
            "Australia/Lord_Howe",
            [
                36000, 36000, 36000, 37800, 39600, 37800, 39600, 39600, 39600, 39600, 39600, 39600,
                39600, 39600, 39600, 37800, 39600, 39600, 39600, 37800, 39600, 37800, 37800,
            ],
        ),
        (
            "Pacific/Auckland",
            [
                41400, 43200, 43200, 43200, 46800, 43200, 46800, 46800, 46800, 46800, 46800, 46800,
                46800, 46800, 43200, 43200, 46800, 46800, 46800, 43200, 46800, 43200, 43200,
            ],
        ),
        (
            "America/Sao_Paulo",
            [
                -11188, -10800, -10800, -10800, -10800, -10800, -10800, -10800, -10800, -10800,
                -10800, -10800, -10800, -10800, -10800, -10800, -10800, -10800, -10800, -10800,
                -10800, -10800, -10800,
            ],
        ),
        (
            "Europe/London",
            [
                0, 3600, 3600, 3600, 0, 3600, 0, 0, 0, 3600, 3600, 0, 0, 0, 3600, 3600, 3600, 3600,
                0, 3600, 0, 3600, 3600,
            ],
        ),
        (
            "Asia/Tokyo",
            [
                32400, 32400, 32400, 32400, 32400, 32400, 32400, 32400, 32400, 32400, 32400, 32400,
                32400, 32400, 32400, 32400, 32400, 32400, 32400, 32400, 32400, 32400, 32400,
            ],
        ),
    ];

    #[test]
    fn offsets_match_intl_for_nine_zones_at_twenty_three_instants() {
        for (name, expected) in OFFSETS {
            let tz = Tz::named(name).expect("zone exists in /usr/share/zoneinfo");
            for (instant, want) in INSTANTS.iter().zip(expected) {
                assert_eq!(tz.offset_at(*instant), *want, "{name} at {instant}");
            }
        }
        assert_eq!(Tz::utc().offset_at(1_000_000_000_000), 0);
    }

    #[test]
    fn calendar_helpers_round_trip() {
        assert_eq!(days_from_civil(1970, 1, 1), 0);
        assert_eq!(days_from_civil(2000, 3, 1), 11_017);
        assert_eq!(civil_from_days(-1), (1969, 12, 31));
        for days in [-800_000, -1, 0, 59, 60, 11_016, 19_000, 2_932_896] {
            let (y, m, d) = civil_from_days(days);
            assert_eq!(days_from_civil(y, m, d), days);
        }
        assert_eq!(weekday(1970, 1, 1), 4);
        assert_eq!(weekday(2026, 11, 25), 3);
        assert!(is_leap_year(2000) && !is_leap_year(1900) && is_leap_year(2024));
        assert_eq!(days_in_month(2024, 2), 29);
        let civil = Civil {
            year: 2026,
            month: 3,
            day: 29,
            hour: 1,
            minute: 2,
            second: 3,
            millisecond: 4,
        };
        assert_eq!(Civil::from_wall_ms(civil.to_wall_ms()), civil);
        let before_epoch = Civil::from_wall_ms(-1);
        assert_eq!(
            (
                before_epoch.year,
                before_epoch.second,
                before_epoch.millisecond
            ),
            (1969, 59, 999)
        );
    }

    #[test]
    fn civil_at_applies_the_offset() {
        let berlin = Tz::named("Europe/Berlin").expect("zone");
        // 2026-03-29T01:00:00Z is the moment Berlin jumps from 02:00 to 03:00.
        let civil = berlin.civil_at(1_774_746_000_000);
        assert_eq!((civil.hour, civil.minute), (3, 0));
        let civil = berlin.civil_at(1_774_745_999_000);
        assert_eq!((civil.hour, civil.minute, civil.second), (1, 59, 59));
    }

    #[test]
    fn a_time_in_a_gap_is_reported_and_resolved_like_javascript() {
        let berlin = Tz::named("Europe/Berlin").expect("zone");
        let wanted = Civil {
            year: 2026,
            month: 3,
            day: 29,
            hour: 2,
            minute: 30,
            second: 0,
            millisecond: 0,
        };
        let result = berlin.local_to_utc(&wanted);
        // 02:30 does not exist; read with +01:00 it is 01:30Z, with +02:00 it is 00:30Z.
        assert_eq!(
            result,
            LocalResult::Gap {
                before: 1_774_747_800_000,
                after: 1_774_744_200_000
            }
        );
        assert_eq!(result.resolve_like_js(), 1_774_747_800_000);
        assert_eq!(berlin.civil_at(result.resolve_like_js()).hour, 3);
        let york = Tz::named("America/New_York").expect("zone");
        let wanted = Civil {
            year: 2026,
            month: 3,
            day: 8,
            hour: 2,
            minute: 30,
            second: 0,
            millisecond: 0,
        };
        let resolved = york.local_to_utc(&wanted).resolve_like_js();
        let civil = york.civil_at(resolved);
        assert_eq!((civil.hour, civil.minute), (3, 30));
    }

    #[test]
    fn a_time_that_happens_twice_is_reported_with_both_instants() {
        let berlin = Tz::named("Europe/Berlin").expect("zone");
        let wanted = Civil {
            year: 2026,
            month: 10,
            day: 25,
            hour: 2,
            minute: 30,
            second: 0,
            millisecond: 0,
        };
        let result = berlin.local_to_utc(&wanted);
        assert_eq!(
            result,
            LocalResult::Ambiguous {
                earlier: 1_792_888_200_000,
                later: 1_792_891_800_000
            }
        );
        assert_eq!(result.resolve_like_js(), 1_792_888_200_000);
        let normal = Civil {
            year: 2026,
            month: 7,
            day: 1,
            hour: 12,
            minute: 0,
            second: 0,
            millisecond: 0,
        };
        assert_eq!(
            berlin.local_to_utc(&normal),
            LocalResult::Single(1_782_900_000_000)
        );
    }

    #[test]
    fn posix_rules_cover_every_hemisphere() {
        let rule = parse_posix_tz("CET-1CEST,M3.5.0,M10.5.0/3").expect("rule");
        assert_eq!((rule.std_utoff, rule.dst_utoff), (3600, 7200));
        let rule = parse_posix_tz("<+1030>-10:30<+11>-11,M10.1.0,M4.1.0").expect("rule");
        assert_eq!((rule.std_utoff, rule.dst_utoff), (37_800, 39_600));
        let rule = parse_posix_tz("<-03>3").expect("rule");
        assert!(!rule.has_dst);
        assert_eq!(rule.offset_at(0), -10_800);
        assert!(parse_posix_tz("garbage").is_none());
    }

    #[test]
    fn names_are_checked_and_local_always_works() {
        assert!(Tz::named("No/Such_Zone").is_err());
        assert!(Tz::named("../etc/passwd").is_err());
        assert!(Tz::named("/etc/passwd").is_err());
        assert!(Tz::named("").is_err());
        assert_eq!(
            Tz::named("Europe/Berlin").expect("zone").name(),
            "Europe/Berlin"
        );
        let local = Tz::local();
        let offset = local.offset_at(1_700_000_000_000);
        assert!((-14 * 3600..=14 * 3600).contains(&offset));
    }
}
