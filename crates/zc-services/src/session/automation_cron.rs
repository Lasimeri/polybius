//! Port of `packages/services/src/session/automationCron.ts` (350 lines): when an automation runs
//! next, from its cron text or from its repeat rule.
//!
//! The clock and the zone are handed in: a time in milliseconds and a [`Tz`]. Where the original
//! takes a part of an automation, the functions here take its members.
//!
//! RECORDED DEVIATION, A WEEKLY RULE WITH SUNDAY. IN THE ORIGINAL A WEEKLY RULE THAT HOLDS SUNDAY
//! BESIDE OTHER DAYS RUNS ON SUNDAYS ALONE, AND A RULE FOR EVERY DAY RUNS ONCE A WEEK: line 172 sorts
//! the days by their number, line 175 places Sunday last in its week, and the search takes the first
//! day it meets. The port sorts them by their place in the week and answers the earliest day. A user
//! who wrote "every day" meant every day, and a run that is silently left out is a fault and no
//! behaviour to keep. The `rule` rows with `weekdays` [0,1], [1,0], [0,1,2,3,4,5,6] and [6,0] show the
//! original's side. For every list without Sunday, and for Sunday alone, the answers are the
//! original's. (Days above 6, which automation_cron_validation.rs refuses, follow the same new order.)
//!
//! Other RECORDED DEVIATIONS, each with the original's side in a row:
//! - THE DATE IN [`StaleOneShotAutomationScheduleError`] is `YYYY-MM-DD HH:MM:SS` in the zone handed
//!   in. The original's `toLocaleString()` follows the machine's language (under en-US
//!   `6/15/2026, 9:00:00 AM`), and the port has none.
//! - WHAT THE RULE'S TYPE CANNOT HOLD IS REFUSED and named by its field, never by its value: a field
//!   of a cron text that is a negative whole number or none that 64 bits hold. The original writes it
//!   into the rule. [`infer_minute_interval_schedule_rule`] answers none for such an interval, whose
//!   cron text is not valid either.
//! - A TIME OUTSIDE JAVASCRIPT'S RANGE OF DATES: a relative delay is refused, where the original
//!   writes the cron text `NaN NaN NaN NaN *`; a search answers none, where the original's minute and
//!   hourly rules answer a number that is no date.
//! - A ONE-SHOT AUTOMATION ON A DAY THAT NEVER COMES (30 February) has no first run here, the answer
//!   that the original's own search gives for that text. The original looks for an earlier run too, and
//!   there its library ends in a type error of its own (two `initial` rows). What a caller makes of "no
//!   next run" for a one-shot automation is the caller's file, which is not ported here.
//!
//! AS IN THE ORIGINAL:
//! - A search gives up after 36,600 rounds of a daily rule, before week 5,220 of a weekly one, after
//!   month 1,200 of a monthly one and before year 400 of a yearly one, counted from the anchor.
//! - A yearly rule uses the first month and the first day of its lists alone, and a monthly rule by
//!   weekday the first weekday alone.
//!
//! The error for an unknown unit (line 338, the row `interval-unknown`) has no counterpart: the type of
//! the unit cannot hold one.
//!
//! The types here hold times and a cron text, no secret, and keep a derived debug text.
//!
//! Proven by the 571 other rows behind `meta` of lanes/t26/automation_cron_probe.out (node 26.15.0;
//! 24.14.0, which the original pins, is not measured), taken under Europe/Berlin and en-US.

use std::error::Error;
use std::fmt;

use serde_json::json;
use zc_json::number::{is_js_whitespace, parse_js_number};
use zc_libs::cron::{Cron, CronError};
use zc_libs::tz::{Civil, Tz, days_from_civil, weekday};
use zc_shared::automation_types::{
    ZCodeAutomationIntervalUnit, ZCodeAutomationMonthlyMode, ZCodeAutomationScheduleRule,
};

pub use super::automation_cron_validation::is_valid_cron_expr;

const SECOND_MS: i64 = 1_000;
const MINUTE_MS: i64 = 60 * SECOND_MS;
const HOUR_MS: i64 = 60 * MINUTE_MS;
const DAY_MS: i64 = 24 * HOUR_MS;
/// The last instant a JavaScript date can hold; its negative is the first.
const MAX_DATE_MS: i64 = 8_640_000_000_000_000;
/// The rounds a daily rule is searched for.
const DAILY_ROUNDS: i64 = 36_600;
/// The weeks behind the anchor's that a weekly rule is searched for.
const WEEKLY_BOUND: u64 = 5_220;
/// The last month behind the anchor's that a monthly rule is searched for: the longest valid interval
/// too, so that the round after 100 years is still found.
const MONTHLY_BOUND: u64 = 1_200;
/// The years behind the anchor's that a yearly rule is searched for.
const YEARLY_BOUND: u64 = 400;

const ONE_SHOT_MISSED_RUN_GRACE_MS: i64 = MINUTE_MS;
/// How long ago the target of a one-shot automation on a fixed day may lie to count as just missed.
/// A model's idea of "now" is often as old as its session or turn, so a relative request that it turned
/// into an absolute cron text has often passed by minutes. A target within the window is taken for a
/// miscalculation and not for a wish for next year: below one minute it runs at once, otherwise it is
/// refused before anything is stored. Beyond the window the next year stands.
const ONE_SHOT_STALE_TARGET_WINDOW_MS: i64 = 30 * MINUTE_MS;

/// The definition of a rule without its anchor, to tell whether a rule that was handed in changes
/// more than what is shown.
pub fn schedule_rule_definition(rule: &ZCodeAutomationScheduleRule) -> String {
    let sorted = |list: &Option<Vec<u64>>| {
        list.clone().map(|mut entries| {
            entries.sort_unstable();
            entries
        })
    };
    json!([
        rule.unit,
        rule.interval,
        rule.hour,
        rule.minute,
        sorted(&rule.weekdays),
        sorted(&rule.month_days),
        sorted(&rule.months),
        rule.monthly_mode,
    ])
    .to_string()
}

/// A one-shot automation on a fixed day whose target has just passed and cannot be made up safely.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StaleOneShotAutomationScheduleError {
    /// The target as `YYYY-MM-DD HH:MM:SS` in the zone that was handed in.
    pub target: String,
}

impl StaleOneShotAutomationScheduleError {
    fn new(target_at: i64, tz: &Tz) -> Self {
        let at = tz.civil_at(target_at);
        StaleOneShotAutomationScheduleError {
            target: format!(
                "{:04}-{:02}-{:02} {:02}:{:02}:{:02}",
                at.year, at.month, at.day, at.hour, at.minute, at.second
            ),
        }
    }
}

impl fmt::Display for StaleOneShotAutomationScheduleError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // Line 33: "The target time of the one-shot timed task (...) has passed; use delayMinutes for a
        // relative time, and for an absolute one make sure it lies in the future and try again".
        write!(
            f,
            "\u{4e00}\u{6b21}\u{6027}\u{5b9a}\u{65f6}\u{4efb}\u{52a1}\u{7684}\u{76ee}\u{6807}\
             \u{65f6}\u{95f4}\u{ff08}{}\u{ff09}\u{5df2}\u{8fc7}\u{53bb}\u{ff1b}\u{76f8}\u{5bf9}\
             \u{65f6}\u{95f4}\u{8bf7}\u{4f7f}\u{7528} delayMinutes\u{ff0c}\u{7edd}\u{5bf9}\u{65f6}\
             \u{95f4}\u{8bf7}\u{786e}\u{8ba4}\u{672a}\u{6765}\u{65f6}\u{523b}\u{540e}\u{91cd}\
             \u{8bd5}",
            self.target
        )
    }
}

impl Error for StaleOneShotAutomationScheduleError {}

/// Why an automation has no next run to answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AutomationCronError {
    /// The cron text does not parse.
    Cron(CronError),
    /// The target of a one-shot automation has just passed.
    Stale(StaleOneShotAutomationScheduleError),
    /// The named member of a rule cannot hold what the cron text gives for it.
    Field(&'static str),
    /// The time lies outside the range of dates.
    OutOfRange,
}

impl fmt::Display for AutomationCronError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            AutomationCronError::Cron(error) => error.fmt(f),
            AutomationCronError::Stale(error) => error.fmt(f),
            AutomationCronError::Field(name) => {
                write!(f, "the cron text gives no valid value for {name}")
            }
            AutomationCronError::OutOfRange => {
                f.write_str("the time lies outside the range of dates")
            }
        }
    }
}

impl Error for AutomationCronError {}

impl From<CronError> for AutomationCronError {
    fn from(error: CronError) -> Self {
        AutomationCronError::Cron(error)
    }
}

/// Whether an automation does not repeat and runs once at most. A relative delay means one instant and
/// no repeat rule: once its window is missed the automation ends, and no new run may be derived from
/// the rule that `delayMinutes` left for compatibility.
pub fn is_one_shot_automation(recurring: bool, max_runs: Option<u64>) -> bool {
    !recurring && max_runs.unwrap_or(1) <= 1
}

/// The first instant after `from_ms` that a cron text names in the zone `tz`; `None` when there is
/// none.
pub fn compute_next_run_at(
    cron_expr: &str,
    from_ms: i64,
    tz: &Tz,
) -> Result<Option<i64>, AutomationCronError> {
    Ok(Cron::parse(cron_expr)?.next_after(from_ms, tz))
}

/// What "in N minutes" becomes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RelativeDelaySchedule {
    /// The target's minute as a cron text, for compatible display alone.
    pub cron_expr: String,
    /// The rule that decides, anchored to the second.
    pub schedule_rule: ZCodeAutomationScheduleRule,
}

fn in_range(time_ms: i64) -> Option<i64> {
    (-MAX_DATE_MS..=MAX_DATE_MS)
        .contains(&time_ms)
        .then_some(time_ms)
}

/// Turns "in N minutes" into a rule anchored at `from_ms`. The next run comes from the rule, because a
/// cron text of five fields would be early or late by up to a minute.
pub fn build_relative_delay_schedule(
    delay_minutes: u64,
    from_ms: i64,
    tz: &Tz,
) -> Result<RelativeDelaySchedule, AutomationCronError> {
    let target = whole(delay_minutes)
        .checked_mul(MINUTE_MS)
        .and_then(|delay| from_ms.checked_add(delay))
        .and_then(in_range)
        .map(|target| tz.civil_at(target))
        .ok_or(AutomationCronError::OutOfRange)?;
    Ok(RelativeDelaySchedule {
        cron_expr: format!(
            "{} {} {} {} *",
            target.minute, target.hour, target.day, target.month
        ),
        schedule_rule: minute_rule(delay_minutes, from_ms, &target),
    })
}

/// A rule of every `interval` minutes, whose hour and minute are for display alone.
fn minute_rule(interval: u64, anchor_at: i64, shown: &Civil) -> ZCodeAutomationScheduleRule {
    ZCodeAutomationScheduleRule {
        unit: ZCodeAutomationIntervalUnit::Minute,
        interval,
        hour: shown.hour.into(),
        minute: shown.minute.into(),
        anchor_at,
        weekdays: None,
        month_days: None,
        months: None,
        monthly_mode: None,
    }
}

/// The first run of a new automation. A one-shot cron text on a fixed day that has just missed its
/// minute would roll to the next year: less than one minute late it runs at once, later within the
/// window it is refused and has to be calculated anew.
pub fn compute_initial_automation_next_run_at(
    cron_expr: &str,
    recurring: bool,
    schedule_rule: Option<&ZCodeAutomationScheduleRule>,
    from_ms: i64,
    tz: &Tz,
) -> Result<Option<i64>, AutomationCronError> {
    let next = compute_automation_next_run_at(cron_expr, schedule_rule, from_ms, tz)?;
    if recurring || schedule_rule.is_some() || !is_fixed_calendar_cron(cron_expr) {
        return Ok(next);
    }
    let age = Cron::parse(cron_expr)?
        .previous_before(from_ms, tz)
        .map(|previous| from_ms - previous)
        .filter(|age| (0..=ONE_SHOT_STALE_TARGET_WINDOW_MS).contains(age));
    let rolled = next.is_none_or(|next| next - from_ms > ONE_SHOT_STALE_TARGET_WINDOW_MS);
    match age {
        Some(age) if rolled && age < ONE_SHOT_MISSED_RUN_GRACE_MS => Ok(Some(from_ms)),
        Some(age) if rolled => Err(AutomationCronError::Stale(
            StaleOneShotAutomationScheduleError::new(from_ms - age, tz),
        )),
        _ => Ok(next),
    }
}

/// The fields of a cron text.
fn fields_of(cron_expr: &str) -> Vec<&str> {
    cron_expr
        .split(is_js_whitespace)
        .filter(|field| !field.is_empty())
        .collect()
}

/// `FIXED_CALENDAR_CRON`: a minute, an hour, a day and a month as numbers, on any weekday.
fn is_fixed_calendar_cron(cron_expr: &str) -> bool {
    match fields_of(cron_expr)[..] {
        [ref numbers @ .., "*"] if numbers.len() == 4 => numbers
            .iter()
            .all(|field| field.bytes().all(|byte| byte.is_ascii_digit())),
        _ => false,
    }
}

/// A number of a rule for the arithmetic of dates. One that is too large stays too large there: every
/// step below is checked and ends outside the range of dates.
fn whole(value: u64) -> i64 {
    i64::try_from(value).unwrap_or(i64::MAX)
}

/// `new Date(year, month, day, hour, minute)`: the month counts from 0, and every part may lie outside
/// its range and carries over. `None` is an invalid date.
fn local(tz: &Tz, year: i64, month: i64, day: i64, hour: i64, minute: i64) -> Option<i64> {
    // The years 0 to 99 mean 1900 to 1999 there.
    let year = if (0..100).contains(&year) {
        year + 1_900
    } else {
        year
    };
    let months = year.checked_mul(12)?.checked_add(month)?;
    let year = months.div_euclid(12);
    if year.abs() > 300_000 {
        return None;
    }
    let month = u32::try_from(months.rem_euclid(12) + 1).ok()?;
    let days = days_from_civil(year, month, 1).checked_add(day.checked_sub(1)?)?;
    let wall = days
        .checked_mul(DAY_MS)?
        .checked_add(hour.checked_mul(HOUR_MS)?)?
        .checked_add(minute.checked_mul(MINUTE_MS)?)?;
    if !(-MAX_DATE_MS - DAY_MS..=MAX_DATE_MS + DAY_MS).contains(&wall) {
        return None;
    }
    in_range(
        tz.local_to_utc(&Civil::from_wall_ms(wall))
            .resolve_like_js(),
    )
}

/// The calendar day that `new Date(year, month, day)` falls on.
fn day_of(tz: &Tz, year: i64, month: i64, day: i64) -> Option<Civil> {
    local(tz, year, month, day, 0, 0).map(|time| tz.civil_at(time))
}

/// The rule's hour and minute on a day.
fn at_time(tz: &Tz, day: &Civil, rule: &ZCodeAutomationScheduleRule) -> Option<i64> {
    let (hour, minute) = (whole(rule.hour), whole(rule.minute));
    local(tz, day.year, month_of(day), day.day.into(), hour, minute)
}

/// The month of a day, counted from 0.
fn month_of(day: &Civil) -> i64 {
    i64::from(day.month) - 1
}

/// The first of `base + n * step` after `from_ms` whose `n` is at least `least`.
fn next_step(base: i64, step_ms: i64, interval: i64, least: i128, from_ms: i64) -> Option<i64> {
    let step = i128::from(interval) * i128::from(step_ms);
    let steps = (i128::from(from_ms) - i128::from(base)).div_euclid(step) + 1;
    let next = i128::from(base) + steps.max(least) * step;
    i64::try_from(next).ok().and_then(in_range)
}

/// The next run of a repeat rule after `from_ms`, by the calendar of the zone `tz`.
pub fn compute_schedule_rule_next_run_at(
    rule: &ZCodeAutomationScheduleRule,
    from_ms: i64,
    tz: &Tz,
) -> Option<i64> {
    let every = rule.interval.max(1);
    let interval = whole(every);
    let anchor = tz.civil_at(rule.anchor_at);
    let (year, month, day) = (anchor.year, month_of(&anchor), i64::from(anchor.day));
    let after = |time: &i64| *time > from_ms;
    match rule.unit {
        // Counted from the anchor and never from the marks of the clock as `*/N` would be, so that a
        // run that was dispatched late shifts none behind it.
        ZCodeAutomationIntervalUnit::Minute => {
            next_step(rule.anchor_at, MINUTE_MS, interval, 1, from_ms)
        }
        ZCodeAutomationIntervalUnit::Hourly => {
            let hour = i64::from(anchor.hour);
            let base = local(tz, year, month, day, hour, whole(rule.minute))?;
            next_step(base, HOUR_MS, interval, 0, from_ms)
        }
        ZCodeAutomationIntervalUnit::Daily => {
            for round in 0..DAILY_ROUNDS {
                let date = day_of(
                    tz,
                    year,
                    month,
                    day.checked_add(round.checked_mul(interval)?)?,
                )?;
                let candidate = at_time(tz, &date, rule)?;
                if after(&candidate) {
                    return Some(candidate);
                }
            }
            None
        }
        ZCodeAutomationIntervalUnit::Weekly => {
            let into_week = i64::from((weekday(anchor.year, anchor.month, anchor.day) + 6) % 7);
            let monday = day_of(tz, year, month, day - into_week)?;
            // Monday is 0 and Sunday 6: in this order the first day after `from_ms` is the earliest.
            // The original sorts by the number of the day (see the header).
            let mut days: Vec<i64> = match rule.weekdays.as_deref() {
                None | Some([]) => vec![0],
                Some(weekdays) => weekdays
                    .iter()
                    .map(|weekday| whole((weekday % 7 + 6) % 7))
                    .collect(),
            };
            days.sort_unstable();
            for week in rounds(0..WEEKLY_BOUND, every) {
                for offset in &days {
                    let day = i64::from(monday.day) + week * 7 + offset;
                    let date = day_of(tz, monday.year, month_of(&monday), day)?;
                    let candidate = at_time(tz, &date, rule)?;
                    if after(&candidate) {
                        return Some(candidate);
                    }
                }
            }
            None
        }
        ZCodeAutomationIntervalUnit::Monthly => {
            for offset in rounds(0..MONTHLY_BOUND + 1, every) {
                let first = day_of(tz, year, month + offset, 1)?;
                for day in days_of_month(rule, &first) {
                    let date = day_of(tz, first.year, month_of(&first), day);
                    let Some(date) = date.filter(|date| date.month == first.month) else {
                        continue;
                    };
                    let candidate = at_time(tz, &date, rule)?;
                    if after(&candidate) {
                        return Some(candidate);
                    }
                }
            }
            None
        }
        ZCodeAutomationIntervalUnit::Yearly => {
            // An old rule without months keeps the month of its anchor.
            let target_month = match rule.months.as_deref() {
                Some([first, ..]) => whole((first % 12 + 11) % 12),
                _ => month,
            };
            let target_day = match rule.month_days.as_deref() {
                Some([first, ..]) => whole(*first),
                _ => day,
            };
            for offset in rounds(0..YEARLY_BOUND, every) {
                // A day that the month does not have, as 29 February in most years, rolls into another
                // month: that year is passed over.
                let date = day_of(tz, year + offset, target_month, target_day)?;
                if month_of(&date) != target_month {
                    continue;
                }
                let candidate = at_time(tz, &date, rule)?;
                if after(&candidate) {
                    return Some(candidate);
                }
            }
            None
        }
    }
}

/// Every `interval`th number of a range that begins at 0.
fn rounds(range: std::ops::Range<u64>, interval: u64) -> impl Iterator<Item = i64> {
    std::iter::successors(Some(range.start), move |at| at.checked_add(interval))
        .take_while(move |at| *at < range.end)
        .map(whole)
}

/// The days of the month that begins at `first` on which a monthly rule runs, in their order; some may
/// lie outside the month.
fn days_of_month(rule: &ZCodeAutomationScheduleRule, first: &Civil) -> Vec<i64> {
    if rule.monthly_mode == Some(ZCodeAutomationMonthlyMode::Weekday) {
        let wanted = match rule.weekdays.as_deref() {
            Some([wanted, ..]) => whole(wanted % 7),
            _ => 1,
        };
        let begins = i64::from(weekday(first.year, first.month, first.day));
        return vec![1 + (wanted - begins + 7) % 7];
    }
    let mut days: Vec<i64> = match rule.month_days.as_deref() {
        None | Some([]) => vec![1],
        Some(days) => days.iter().copied().map(whole).collect(),
    };
    days.sort_unstable();
    days
}

/// Reads the cron text of "every N minutes" as a rule anchored at the instant of its creation.
pub fn infer_minute_interval_schedule_rule(
    cron_expr: &str,
    anchor_at: i64,
    tz: &Tz,
) -> Option<ZCodeAutomationScheduleRule> {
    let fields = fields_of(cron_expr);
    let [first, "*", "*", "*", "*"] = fields[..] else {
        return None;
    };
    let digits = first.strip_prefix("*/")?;
    if digits.starts_with('0') || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let interval = held(parse_js_number(digits)).filter(|interval| *interval > 0)?;
    Some(minute_rule(interval, anchor_at, &tz.civil_at(anchor_at)))
}

/// The number as the rule's type holds it.
fn held(value: f64) -> Option<u64> {
    // 2 to the power of 64 is the first whole number that does not fit.
    let fits = value.fract() == 0.0 && (0.0..18_446_744_073_709_551_616.0).contains(&value);
    fits.then_some(value as u64)
}

/// The five fields of a cron text as numbers. A field that is `*`, `?`, a range or a step has none, and
/// neither has any field of a text with fewer than five.
struct CronFields<'a>(Vec<&'a str>);

impl CronFields<'_> {
    fn new(cron_expr: &str) -> CronFields<'_> {
        let fields = fields_of(cron_expr);
        CronFields(if fields.len() < 5 { Vec::new() } else { fields })
    }

    /// The whole numbers of a field; entries that are none are passed over.
    fn numbers(&self, field: usize, commas: bool) -> Vec<f64> {
        let entries: Vec<&str> = match self.0.get(field) {
            None | Some(&"*" | &"?") => Vec::new(),
            Some(field) if commas => field.split(',').collect(),
            Some(field) => vec![field],
        };
        entries
            .into_iter()
            .map(parse_js_number)
            .filter(|value| value.is_finite() && value.fract() == 0.0)
            .collect()
    }

    fn single(
        &self,
        field: usize,
        name: &'static str,
        or: u32,
    ) -> Result<u64, AutomationCronError> {
        match self.numbers(field, false)[..] {
            [value, ..] => held(value).ok_or(AutomationCronError::Field(name)),
            [] => Ok(or.into()),
        }
    }

    fn list(
        &self,
        field: usize,
        name: &'static str,
        or: u32,
    ) -> Result<Option<Vec<u64>>, AutomationCronError> {
        let numbers = self.numbers(field, true);
        if numbers.is_empty() {
            return Ok(Some(vec![or.into()]));
        }
        let all: Option<Vec<u64>> = numbers.into_iter().map(held).collect();
        all.map(Some).ok_or(AutomationCronError::Field(name))
    }
}

/// Makes the rule of "every N units" that a session hands in as a unit and an interval. A cron text
/// cannot say "every 50 hours", "every 40 days" or "every 13 months", so the text that comes with them is
/// for compatible display and gives the hour, the minute, the days and the months alone. What it does
/// not give is taken from the anchor, the weekday is Monday then: the rule can always be scheduled.
pub fn build_interval_schedule_rule(
    interval_unit: ZCodeAutomationIntervalUnit,
    interval: u64,
    cron_expr: &str,
    anchor_at: i64,
    tz: &Tz,
) -> Result<ZCodeAutomationScheduleRule, AutomationCronError> {
    let fields = CronFields::new(cron_expr);
    let anchor = tz.civil_at(anchor_at);
    let minute = || fields.single(0, "minute", anchor.minute);
    let hour = || fields.single(1, "hour", anchor.hour);
    let month_days = || fields.list(2, "monthDays", anchor.day);
    // Every rule starts from the minutes' and takes the members of its unit; a field that its unit does
    // not use is not looked at.
    let plain = ZCodeAutomationScheduleRule {
        unit: interval_unit,
        ..minute_rule(interval, anchor_at, &anchor)
    };
    Ok(match interval_unit {
        ZCodeAutomationIntervalUnit::Minute => plain,
        ZCodeAutomationIntervalUnit::Hourly => ZCodeAutomationScheduleRule {
            hour: 0,
            minute: minute()?,
            ..plain
        },
        ZCodeAutomationIntervalUnit::Daily => ZCodeAutomationScheduleRule {
            hour: hour()?,
            minute: minute()?,
            ..plain
        },
        ZCodeAutomationIntervalUnit::Weekly => ZCodeAutomationScheduleRule {
            hour: hour()?,
            minute: minute()?,
            weekdays: fields.list(4, "weekdays", 1)?,
            ..plain
        },
        ZCodeAutomationIntervalUnit::Monthly => ZCodeAutomationScheduleRule {
            hour: hour()?,
            minute: minute()?,
            month_days: month_days()?,
            monthly_mode: Some(ZCodeAutomationMonthlyMode::Date),
            ..plain
        },
        ZCodeAutomationIntervalUnit::Yearly => ZCodeAutomationScheduleRule {
            hour: hour()?,
            minute: minute()?,
            months: fields.list(3, "months", anchor.month)?,
            month_days: month_days()?,
            ..plain
        },
    })
}

/// The next run of an automation: by its rule where it has one, else by its cron text.
pub fn compute_automation_next_run_at(
    cron_expr: &str,
    schedule_rule: Option<&ZCodeAutomationScheduleRule>,
    from_ms: i64,
    tz: &Tz,
) -> Result<Option<i64>, AutomationCronError> {
    match schedule_rule {
        Some(rule) => Ok(compute_schedule_rule_next_run_at(rule, from_ms, tz)),
        None => compute_next_run_at(cron_expr, from_ms, tz),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    const RECORD: &str = include_str!("../../../../lanes/t26/automation_cron_probe.out");

    fn zone() -> Tz {
        Tz::named("Europe/Berlin").expect("the record's zone")
    }

    fn rows(kind: &str, count: usize) -> Vec<Value> {
        let rows: Vec<Value> = RECORD
            .lines()
            .map(|line| serde_json::from_str(line).expect("a row is JSON"))
            .filter(|row: &Value| row["kind"] == kind)
            .collect();
        assert_eq!(rows.len(), count, "rows of {kind}");
        rows
    }

    /// The rows, by their number within their kind, that a check does not hold for.
    fn failing(rows: &[Value], holds: impl Fn(&Value) -> bool) -> Vec<usize> {
        (0..rows.len()).filter(|&at| !holds(&rows[at])).collect()
    }

    fn rule_of(value: &Value) -> Option<ZCodeAutomationScheduleRule> {
        serde_json::from_value(value.clone()).ok()
    }

    fn time(row: &Value, name: &str) -> i64 {
        row[name].as_i64().expect("a time")
    }

    fn text<'a>(row: &'a Value, name: &str) -> &'a str {
        row[name].as_str().expect("a text")
    }

    /// Up to `count` answers, each of them the `from` of the next.
    fn chain(from: i64, count: usize, next: impl Fn(i64) -> Option<i64>) -> Vec<Option<i64>> {
        let mut answers = Vec::new();
        let mut now = Some(from);
        while let (Some(from), true) = (now, answers.len() < count) {
            now = next(from);
            answers.push(now);
        }
        answers
    }

    /// The port's chain for a row that holds a rule.
    fn rule_chain(row: &Value, count: usize) -> Vec<Option<i64>> {
        let rule = rule_of(&row["rule"]).expect("a rule");
        chain(time(row, "from"), count, |from| {
            compute_schedule_rule_next_run_at(&rule, from, &zone())
        })
    }

    fn recorded(row: &Value) -> Vec<Option<i64>> {
        let chain = row["chain"].as_array().expect("a chain");
        chain.iter().map(Value::as_i64).collect()
    }

    fn weekdays(row: &Value) -> Vec<u64> {
        rule_of(&row["rule"])
            .and_then(|rule| rule.weekdays)
            .unwrap_or_default()
    }

    /// A weekly rule whose days the original takes in another order than that of the week.
    fn passes_days_over(row: &Value) -> bool {
        let days = weekdays(row);
        let sunday_and_others = days.contains(&0) && days.iter().any(|&day| day != 0);
        row["rule"]["unit"] == "weekly" && (sunday_and_others || days.iter().any(|&day| day > 6))
    }

    /// An answer of the port as the record writes one.
    fn answers(row: &Value, answer: &Result<Option<i64>, AutomationCronError>) -> bool {
        match answer {
            Ok(time) => row.get("error").is_none() && row["answer"] == json!(time),
            Err(AutomationCronError::Stale(_)) => {
                row["error"] == "StaleOneShotAutomationScheduleError"
            }
            Err(error) => {
                row["error"] != "StaleOneShotAutomationScheduleError"
                    && row["message"] == error.to_string()
            }
        }
    }

    #[test]
    fn one_shot_is_what_runs_once_at_most_and_does_not_repeat() {
        let failed = failing(&rows("one-shot", 8), |row| {
            row["answer"]
                == is_one_shot_automation(row["recurring"] == true, row["maxRuns"].as_u64())
        });
        assert!(failed.is_empty(), "rows {failed:?}");
    }

    #[test]
    fn a_definition_leaves_the_anchor_out_and_sorts_the_lists() {
        let failed = failing(&rows("definition", 45), |row| {
            row["answer"] == schedule_rule_definition(&rule_of(&row["rule"]).expect("a rule"))
        });
        assert!(failed.is_empty(), "rows {failed:?}");
    }

    #[test]
    fn a_rule_runs_next_when_the_original_says() {
        let rows = rows("rule", 214);
        let same: Vec<Value> = rows
            .into_iter()
            .filter(|row| !passes_days_over(row))
            .collect();
        assert_eq!(same.len(), 194);
        let failed = failing(&same, |row| {
            rule_chain(row, recorded(row).len()) == recorded(row)
        });
        assert!(failed.is_empty(), "rows {failed:?}");
    }

    #[test]
    fn a_weekly_rule_without_sunday_or_with_sunday_alone_answers_as_the_original() {
        let weekly: Vec<Value> = rows("rule", 214)
            .into_iter()
            .filter(|row| row["rule"]["unit"] == "weekly")
            .collect();
        let differing: Vec<&Value> = weekly
            .iter()
            .filter(|row| rule_chain(row, recorded(row).len()) != recorded(row))
            .collect();
        assert!(
            differing.iter().all(|row| passes_days_over(row)),
            "a list without Sunday, or Sunday alone, has another answer"
        );
        assert_eq!((weekly.len(), differing.len()), (46, 20));
    }

    #[test]
    fn a_weekly_rule_with_sunday_and_other_days_runs_on_each_of_them() {
        let zone = zone();
        let rows = rows("rule", 214);
        // From Saturday 31 January 2026 at 10:17, the port's days as month and day.
        let cases = [
            (
                vec![0, 1],
                vec![(2, 1), (2, 2), (2, 8), (2, 9), (2, 15), (2, 16), (2, 22)],
            ),
            (
                vec![1, 0],
                vec![(2, 1), (2, 2), (2, 8), (2, 9), (2, 15), (2, 16), (2, 22)],
            ),
            (
                vec![0, 1, 2, 3, 4, 5, 6],
                vec![(2, 1), (2, 2), (2, 3), (2, 4), (2, 5), (2, 6), (2, 7)],
            ),
            (
                vec![6, 0],
                vec![(2, 1), (2, 14), (2, 15), (2, 28), (3, 1), (3, 14), (3, 15)],
            ),
        ];
        for (days, expected) in cases {
            let row = rows
                .iter()
                .find(|row| {
                    row["rule"]["unit"] == "weekly"
                        && weekdays(row) == days
                        && row["from"] == row["rule"]["anchorAt"]
                })
                .expect("a row");
            let day_of = |time: &Option<i64>| {
                let civil = zone.civil_at(time.expect("a time"));
                assert_eq!((civil.hour, civil.minute), (9, 49), "days {days:?}");
                (civil.month, civil.day)
            };
            let answered: Vec<(u32, u32)> = rule_chain(row, 7).iter().map(day_of).collect();
            assert_eq!(answered, expected, "days {days:?}");
            // The original's side: Sundays alone.
            let sundays = recorded(row).iter().all(|time| {
                let civil = zone.civil_at(time.expect("a time"));
                zc_libs::tz::weekday(civil.year, civil.month, civil.day) == 0
            });
            assert!(sundays, "the original's side of the days {days:?}");
        }
    }

    #[test]
    fn a_time_that_is_no_date_is_no_answer() {
        let rows = rows("far", 6);
        let numbers = rows.iter().filter(|row| recorded(row)[0].is_some()).count();
        assert_eq!(numbers, 2, "the original's side");
        let failed = failing(&rows, |row| rule_chain(row, 1) == [None]);
        assert!(failed.is_empty(), "rows {failed:?}");
    }

    #[test]
    fn a_cron_text_runs_next_when_the_original_says() {
        let failed = failing(&rows("next", 44), |row| {
            let next = |from| {
                compute_next_run_at(text(row, "cronExpr"), from, &zone()).expect("a cron text")
            };
            chain(time(row, "from"), recorded(row).len(), next) == recorded(row)
        });
        assert!(failed.is_empty(), "rows {failed:?}");
        let failed = failing(&rows("next-error", 7), |row| {
            let cron = text(row, "cronExpr");
            row["valid"] == is_valid_cron_expr(cron)
                && answers(row, &compute_next_run_at(cron, 0, &zone()))
        });
        assert!(failed.is_empty(), "rows that are refused {failed:?}");
    }

    #[test]
    fn a_one_shot_day_that_never_comes_has_no_first_run() {
        let never: Vec<Value> = rows("initial", 53)
            .into_iter()
            .filter(|row| row["automation"]["cronExpr"] == NEVER)
            .collect();
        assert_eq!(never.len(), 2);
        let failed = failing(&never, |row| {
            row["error"] == "TypeError"
                && compute_initial_automation_next_run_at(
                    NEVER,
                    false,
                    None,
                    time(row, "from"),
                    &zone(),
                ) == Ok(None)
        });
        assert!(failed.is_empty(), "rows {failed:?}");
    }

    /// 30 February, on which the original's library ends in an error of its own.
    const NEVER: &str = "0 9 30 2 *";

    #[test]
    fn a_first_run_that_was_just_missed_is_made_up_and_a_stale_one_refused() {
        let mut rows = rows("initial", 53);
        rows.retain(|row| row["automation"]["cronExpr"] != NEVER);
        assert_eq!(rows.len(), 51);
        let failed = failing(&rows, |row| {
            let automation = &row["automation"];
            let answer = compute_initial_automation_next_run_at(
                text(automation, "cronExpr"),
                automation["recurring"] == true,
                rule_of(&automation["scheduleRule"]).as_ref(),
                time(row, "from"),
                &zone(),
            );
            answers(row, &answer)
        });
        assert!(failed.is_empty(), "rows {failed:?}");
    }

    /// `6/15/2026, 9:00:00 AM` as `2026-06-15 09:00:00`.
    fn year_first(en_us: &str) -> String {
        let parts: Vec<&str> = en_us.split([' ', ',', '/', ':']).collect();
        let number = |at: usize| parts[at].parse::<u32>().expect("a number");
        let hour = number(4) % 12 + if parts[7] == "PM" { 12 } else { 0 };
        format!(
            "{}-{:02}-{:02} {hour:02}:{:02}:{:02}",
            parts[2],
            number(0),
            number(1),
            number(5),
            number(6)
        )
    }

    #[test]
    fn a_stale_target_is_named_with_the_year_first() {
        let stale: Vec<Value> = rows("initial", 53)
            .into_iter()
            .filter(|row| row["error"] == "StaleOneShotAutomationScheduleError")
            .collect();
        assert!(stale.len() > 10, "rows with a stale target");
        let failed = failing(&stale, |row| {
            let automation = &row["automation"];
            let answer = compute_initial_automation_next_run_at(
                text(automation, "cronExpr"),
                false,
                None,
                time(row, "from"),
                &zone(),
            );
            let message = text(row, "message");
            let (before, rest) = message.split_once('\u{ff08}').expect("a date");
            let (date, after) = rest.split_once('\u{ff09}').expect("its end");
            let expected = format!("{before}\u{ff08}{}\u{ff09}{after}", year_first(date));
            answer.is_err_and(|error| error.to_string() == expected)
        });
        assert!(failed.is_empty(), "rows {failed:?}");
    }

    #[test]
    fn a_relative_delay_keeps_the_second_of_its_anchor() {
        let failed = failing(&rows("relative", 42), |row| {
            let delay = row["delay"].as_u64().expect("minutes");
            build_relative_delay_schedule(delay, time(row, "from"), &zone()).is_ok_and(|it| {
                row["answer"]["cronExpr"] == it.cron_expr
                    && rule_of(&row["answer"]["scheduleRule"]) == Some(it.schedule_rule)
            })
        });
        assert!(failed.is_empty(), "rows {failed:?}");
        let far = &rows("relative-far", 1)[0];
        assert_eq!(far["answer"]["cronExpr"], "NaN NaN NaN NaN *");
        let delay = far["delay"].as_u64().expect("minutes");
        assert_eq!(
            build_relative_delay_schedule(delay, time(far, "from"), &zone()),
            Err(AutomationCronError::OutOfRange)
        );
    }

    #[test]
    fn a_cron_text_of_every_n_minutes_is_a_rule() {
        let failed = failing(&rows("infer", 15), |row| {
            let anchor = time(row, "anchorAt");
            infer_minute_interval_schedule_rule(text(row, "cronExpr"), anchor, &zone())
                == rule_of(&row["answer"])
        });
        assert!(failed.is_empty(), "rows {failed:?}");
    }

    /// The first member of a recorded rule that the rule's type cannot hold.
    fn unheld(answer: &Value) -> Option<&str> {
        let held = |value: &Value| value.is_u64();
        answer.as_object()?.iter().find_map(|(name, value)| {
            let fits = match value {
                Value::Array(entries) => entries.iter().all(held),
                Value::Number(_) => held(value),
                _ => true,
            };
            (!fits).then_some(name.as_str())
        })
    }

    #[test]
    fn an_interval_takes_its_fields_from_the_cron_text() {
        let rows = rows("interval", 132);
        let refused = rows
            .iter()
            .filter(|row| unheld(&row["answer"]).is_some())
            .count();
        assert_eq!(refused, 20, "rows that the type cannot hold");
        let failed = failing(&rows, |row| {
            let unit = serde_json::from_value(row["unit"].clone()).expect("a unit");
            let interval = row["interval"].as_u64().expect("a number");
            let anchor = time(row, "anchorAt");
            let cron = text(row, "cronExpr");
            match build_interval_schedule_rule(unit, interval, cron, anchor, &zone()) {
                Ok(rule) => rule_of(&row["answer"]) == Some(rule),
                Err(AutomationCronError::Field(name)) => unheld(&row["answer"]) == Some(name),
                Err(_) => false,
            }
        });
        assert!(failed.is_empty(), "rows {failed:?}");
    }

    #[test]
    fn a_rule_stands_before_the_cron_text() {
        let failed = failing(&rows("automation", 4), |row| {
            let automation = &row["automation"];
            let answer = compute_automation_next_run_at(
                text(automation, "cronExpr"),
                rule_of(&automation["scheduleRule"]).as_ref(),
                time(row, "from"),
                &zone(),
            );
            answers(row, &answer)
        });
        assert!(failed.is_empty(), "rows {failed:?}");
    }
}
