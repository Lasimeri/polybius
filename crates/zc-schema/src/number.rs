//! Number checks: the port of zod 4.6.5's number methods (`classic/schemas.js` `ZodNumber`,
//! `core/checks.js` `$ZodCheckLessThan`, `$ZodCheckGreaterThan`, `$ZodCheckMultipleOf`,
//! `$ZodCheckNumberFormat`).
//!
//! The builders live in `impl Schema`; [`run_number_check`] is the run side. `.finite()` is a
//! no-op exactly as in zod 4 (a JSON number is always finite; zod's `z.number()` rejects
//! `NaN` and infinities itself). Deviation: `NaN` and the infinities cannot be JSON values.

use serde_json::Value;

use crate::issue::{Issue, IssueCode, as_number, default_message, js_number};
use crate::parse::{CheckEnv, Payload};
use crate::schema::{Check, CheckKind, Kind, NumberFormat, Schema};
use crate::string::Bound;

const MAX_SAFE_INTEGER: f64 = 9_007_199_254_740_991.0;

impl NumberFormat {
    /// The `format` key of zod's issues.
    pub fn name(self) -> &'static str {
        match self {
            NumberFormat::SafeInt => "safeint",
            NumberFormat::Int32 => "int32",
            NumberFormat::Uint32 => "uint32",
            NumberFormat::Float32 => "float32",
            NumberFormat::Float64 => "float64",
        }
    }

    /// True for the integer formats.
    pub fn is_int(self) -> bool {
        matches!(
            self,
            NumberFormat::SafeInt | NumberFormat::Int32 | NumberFormat::Uint32
        )
    }

    /// The inclusive range of the format (`util.NUMBER_FORMAT_RANGES`).
    pub fn range(self) -> (f64, f64) {
        match self {
            NumberFormat::SafeInt => (-MAX_SAFE_INTEGER, MAX_SAFE_INTEGER),
            NumberFormat::Int32 => (-2_147_483_648.0, 2_147_483_647.0),
            NumberFormat::Uint32 => (0.0, 4_294_967_295.0),
            NumberFormat::Float32 => (-3.402_823_466_385_288_6e38, 3.402_823_466_385_288_6e38),
            NumberFormat::Float64 => (-f64::MAX, f64::MAX),
        }
    }
}

impl Schema {
    fn number_check(&self, method: &str, kind: CheckKind) -> Schema {
        assert!(
            matches!(self.kind(), Kind::Number),
            "zc_schema: {method}() is only defined on number schemas"
        );
        self.with_check(Check::new(kind))
    }

    /// `.gt(n)`: greater than `n`.
    pub fn gt(&self, n: impl Bound) -> Schema {
        self.number_check(
            "gt",
            CheckKind::Greater {
                value: n.to_f64(),
                inclusive: false,
            },
        )
    }

    /// `.gte(n)` / `.min(n)`: at least `n`.
    pub fn gte(&self, n: impl Bound) -> Schema {
        self.number_check(
            "gte",
            CheckKind::Greater {
                value: n.to_f64(),
                inclusive: true,
            },
        )
    }

    /// `.lt(n)`: less than `n`.
    pub fn lt(&self, n: impl Bound) -> Schema {
        self.number_check(
            "lt",
            CheckKind::Less {
                value: n.to_f64(),
                inclusive: false,
            },
        )
    }

    /// `.lte(n)` / `.max(n)`: at most `n`.
    pub fn lte(&self, n: impl Bound) -> Schema {
        self.number_check(
            "lte",
            CheckKind::Less {
                value: n.to_f64(),
                inclusive: true,
            },
        )
    }

    /// `.int()`: an integer within the safe range.
    pub fn int(&self) -> Schema {
        self.number_check("int", CheckKind::NumberFormat(NumberFormat::SafeInt))
    }

    /// `.safe()`: same as `.int()` in zod 4.
    pub fn safe(&self) -> Schema {
        self.int()
    }

    /// A sized integer or float format (`z.int32()`, `z.uint32()`, ...).
    pub fn number_format(&self, format: NumberFormat) -> Schema {
        self.number_check("number_format", CheckKind::NumberFormat(format))
    }

    /// `.positive()`: `> 0`.
    pub fn positive(&self) -> Schema {
        self.gt(0)
    }

    /// `.nonnegative()`: `>= 0`.
    pub fn nonnegative(&self) -> Schema {
        self.gte(0)
    }

    /// `.negative()`: `< 0`.
    pub fn negative(&self) -> Schema {
        self.lt(0)
    }

    /// `.nonpositive()`: `<= 0`.
    pub fn nonpositive(&self) -> Schema {
        self.lte(0)
    }

    /// `.finite()`: a no-op in zod 4, kept so ported call chains read the same.
    pub fn finite(&self) -> Schema {
        self.clone()
    }

    /// `.multipleOf(n)` / `.step(n)`.
    pub fn multiple_of(&self, n: impl Bound) -> Schema {
        self.number_check("multiple_of", CheckKind::MultipleOf(n.to_f64()))
    }
}

/// zod's `util.floatSafeRemainder(...) === 0`.
fn is_multiple(value: f64, step: f64) -> bool {
    let ratio = value / step;
    let rounded = (ratio + 0.5).floor();
    let tolerance = 4.0 * f64::EPSILON * ratio.abs().max(1.0);
    (ratio - rounded).abs() < tolerance
}

fn with_message(mut issue: Issue) -> Issue {
    issue.message = default_message(issue.code, &issue.extra, "");
    issue
}

fn bound_issue(code: IssueCode, key: &str, limit: f64, inclusive: bool, origin: &str) -> Issue {
    with_message(
        Issue::new(code, "")
            .with("origin", origin)
            .with(key, js_number(limit))
            .with("inclusive", inclusive)
            .code_at(1),
    )
}

fn format_issues(format: NumberFormat, input: f64) -> Vec<(Issue, Option<bool>)> {
    let int = format.is_int();
    let origin = if int { "int" } else { "number" };
    let (minimum, maximum) = format.range();
    if int {
        if input.fract() != 0.0 {
            let mut extra = serde_json::Map::new();
            extra.insert("expected".to_string(), Value::from(origin));
            let message = default_message(IssueCode::InvalidType, &extra, "number");
            let issue = Issue::new(IssueCode::InvalidType, message)
                .with("expected", origin)
                .with("format", format.name())
                .code_at(2);
            return vec![(issue, Some(false))];
        }
        if input.abs() > MAX_SAFE_INTEGER {
            let (code, key, limit) = if input > 0.0 {
                (IssueCode::TooBig, "maximum", MAX_SAFE_INTEGER)
            } else {
                (IssueCode::TooSmall, "minimum", -MAX_SAFE_INTEGER)
            };
            let issue = with_message(
                Issue::new(code, "")
                    .with(key, js_number(limit))
                    .with("note", "Integers must be within the safe integer range.")
                    .with("origin", origin)
                    .with("inclusive", true),
            );
            return vec![(issue, None)];
        }
    }
    let mut issues = Vec::new();
    if input < minimum {
        issues.push((
            bound_issue(IssueCode::TooSmall, "minimum", minimum, true, "number"),
            None,
        ));
    }
    if input > maximum {
        issues.push((
            bound_issue(IssueCode::TooBig, "maximum", maximum, true, "number"),
            None,
        ));
    }
    issues
}

/// Runs a number check on the current value.
pub(crate) fn run_number_check(env: &CheckEnv<'_>, payload: &mut Payload) {
    let Some(input) = payload.value.as_ref().and_then(as_number) else {
        return;
    };
    let issues: Vec<(Issue, Option<bool>)> = match &env.check.kind {
        CheckKind::Greater { value, inclusive } => {
            let holds = if *inclusive {
                input >= *value
            } else {
                input > *value
            };
            if holds {
                return;
            }
            vec![(
                bound_issue(IssueCode::TooSmall, "minimum", *value, *inclusive, "number"),
                None,
            )]
        }
        CheckKind::Less { value, inclusive } => {
            let holds = if *inclusive {
                input <= *value
            } else {
                input < *value
            };
            if holds {
                return;
            }
            vec![(
                bound_issue(IssueCode::TooBig, "maximum", *value, *inclusive, "number"),
                None,
            )]
        }
        CheckKind::MultipleOf(divisor) => {
            if is_multiple(input, *divisor) {
                return;
            }
            let issue = with_message(
                Issue::new(IssueCode::NotMultipleOf, "")
                    .with("origin", "number")
                    .with("divisor", js_number(*divisor))
                    .code_at(1),
            );
            vec![(issue, None)]
        }
        CheckKind::NumberFormat(format) => format_issues(*format, input),
        _ => return,
    };
    for (issue, forced) in issues {
        let mut raw = env.raw(issue);
        if forced == Some(false) {
            raw.cont = Some(false);
        }
        payload.issues.push(raw);
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::schema::number;

    fn outcome(schema: &Schema, input: Value) -> String {
        match schema.parse(&input) {
            Ok(value) => format!("ok:{value}"),
            Err(error) => format!("err:{}", error.issues_json()),
        }
    }

    #[test]
    fn bounds_report_origin_limit_and_inclusive() {
        assert_eq!(
            outcome(&number().positive(), json!(0)),
            r#"err:[{"origin":"number","code":"too_small","minimum":0,"inclusive":false,"path":[],"message":"Too small: expected number to be >0"}]"#
        );
        assert_eq!(
            outcome(&number().nonnegative(), json!(-1)),
            r#"err:[{"origin":"number","code":"too_small","minimum":0,"inclusive":true,"path":[],"message":"Too small: expected number to be >=0"}]"#
        );
        assert_eq!(
            outcome(&number().max(0.5), json!(1)),
            r#"err:[{"origin":"number","code":"too_big","maximum":0.5,"inclusive":true,"path":[],"message":"Too big: expected number to be <=0.5"}]"#
        );
        assert_eq!(outcome(&number().finite(), json!(5)), "ok:5");
    }

    #[test]
    fn int_distinguishes_fractions_from_unsafe_integers() {
        assert_eq!(
            outcome(&number().int(), json!(1.5)),
            r#"err:[{"expected":"int","format":"safeint","code":"invalid_type","path":[],"message":"Invalid input: expected int, received number"}]"#
        );
        assert_eq!(
            outcome(&number().int(), json!(1e20)),
            r#"err:[{"code":"too_big","maximum":9007199254740991,"note":"Integers must be within the safe integer range.","origin":"int","inclusive":true,"path":[],"message":"Too big: expected int to be <=9007199254740991"}]"#
        );
        assert_eq!(outcome(&number().int(), json!(-3)), "ok:-3");
    }

    #[test]
    fn multiple_of_tolerates_decimal_steps() {
        assert_eq!(
            outcome(&number().multiple_of(0.1), json!(0.25)),
            r#"err:[{"origin":"number","code":"not_multiple_of","divisor":0.1,"path":[],"message":"Invalid number: must be a multiple of 0.1"}]"#
        );
        assert_eq!(outcome(&number().multiple_of(0.1), json!(0.3)), "ok:0.3");
        assert_eq!(outcome(&number().multiple_of(5), json!(15)), "ok:15");
    }

    #[test]
    fn an_int_issue_aborts_the_checks_after_it() {
        let schema = number().int().gt(10);
        let error = schema
            .parse(&json!(1.5))
            .expect_err("1.5 is not an integer");
        assert_eq!(
            error.issues.len(),
            1,
            "gt is skipped after the int issue aborts"
        );
    }
}
