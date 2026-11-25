//! Port of `packages/model-option-map/src/evaluator.ts`: the evaluator of the restricted CEL
//! language.
//!
//! Differences from the TypeScript:
//! - JavaScript has one number type; the evaluator keeps every number as a float (a
//!   `serde_json::Number` built from an `f64`) while it runs, so `Object.is` semantics hold
//!   (`-0 == 0` is false, as in the reference), and `freeze_json` then gives integer-valued
//!   numbers their integer representation (`14`, not `14.0`; `-0` becomes `0`, as
//!   `JSON.stringify` prints it). The TypeScript `freezeJson` makes the result immutable; Rust
//!   values are immutable by ownership, so the function does the number pass instead.
//! - Strings compare by UTF-16 code units, as JavaScript's `<` does (a Rust `str` compares by
//!   UTF-8 bytes, which orders U+FFFF and astral characters differently).
//! - Objects come out in JavaScript key order (integer-like keys first), see `types::js_ordered`.
//! - The runtime check `input value must be a string or number` is only reachable through
//!   `evaluate_restricted_cel_json`, because `RestrictedCelValue` cannot hold anything else.

use std::cmp::Ordering;

use serde_json::{Number, Value};

use crate::parser::{
    BinaryOperator, RestrictedCelExpression, RestrictedCelObjectEntry, UnaryOperator,
    is_json_safe_number,
};
use crate::types::{
    JsonObject, JsonPrimitive, JsonValue, RestrictedCelError, RestrictedCelValue, js_ordered,
};

/// The largest integer a JavaScript number holds exactly, 2^53 - 1.
const MAX_SAFE_INTEGER: f64 = 9_007_199_254_740_991.0;

/// Evaluates `expression` with `input` bound to the option variable.
pub fn evaluate_restricted_cel(
    expression: &RestrictedCelExpression,
    input: &RestrictedCelValue,
) -> Result<JsonValue, RestrictedCelError> {
    let input = assert_restricted_cel_value(input, expression.offset())?;
    Ok(freeze_json(evaluate(expression, &input)?))
}

/// Like `evaluate_restricted_cel`, for an input that arrives as untyped JSON: anything but a
/// string or a number is rejected with `input value must be a string or number`.
pub fn evaluate_restricted_cel_json(
    expression: &RestrictedCelExpression,
    input: &JsonValue,
) -> Result<JsonValue, RestrictedCelError> {
    let typed = match input {
        Value::String(text) => RestrictedCelValue::String(text.clone()),
        Value::Number(number) => RestrictedCelValue::Number(number.as_f64().unwrap_or(f64::NAN)),
        _ => {
            return Err(RestrictedCelError::new(
                "input value must be a string or number",
                expression.offset(),
            ));
        }
    };
    evaluate_restricted_cel(expression, &typed)
}

fn evaluate(
    expression: &RestrictedCelExpression,
    input: &JsonValue,
) -> Result<JsonValue, RestrictedCelError> {
    // The recursion of the evaluator runs through this function and the `evaluate_*` helpers
    // below. They keep few locals and leave the work after each recursive call to non-recursive
    // helpers: unoptimised frames are large, and the parser's limits (see `parser`) are sized
    // for the depth that this recursion reaches.
    match expression {
        RestrictedCelExpression::Literal { value, offset } => evaluate_literal(value, *offset),
        RestrictedCelExpression::Input { .. } => Ok(input.clone()),
        RestrictedCelExpression::Array { elements, .. } => evaluate_array(elements, input),
        RestrictedCelExpression::Object { entries, .. } => evaluate_object(entries, input),
        RestrictedCelExpression::Unary {
            operator,
            operand,
            offset,
        } => evaluate_unary(*operator, operand, *offset, input),
        RestrictedCelExpression::Binary {
            operator,
            left,
            right,
            offset,
        } => evaluate_binary(*operator, left, right, *offset, input),
        RestrictedCelExpression::Conditional {
            condition,
            when_true,
            when_false,
            ..
        } => evaluate_conditional(condition, when_true, when_false, input),
    }
}

fn evaluate_literal(value: &JsonPrimitive, offset: usize) -> Result<JsonValue, RestrictedCelError> {
    match value {
        JsonPrimitive::String(text) => Ok(Value::String(text.clone())),
        JsonPrimitive::Number(number) => number_value(*number, offset),
        JsonPrimitive::Bool(flag) => Ok(Value::Bool(*flag)),
        JsonPrimitive::Null => Ok(Value::Null),
    }
}

fn evaluate_array(
    elements: &[RestrictedCelExpression],
    input: &JsonValue,
) -> Result<JsonValue, RestrictedCelError> {
    let mut values = Vec::with_capacity(elements.len());
    for element in elements {
        values.push(evaluate(element, input)?);
    }
    Ok(Value::Array(values))
}

fn evaluate_object(
    entries: &[RestrictedCelObjectEntry],
    input: &JsonValue,
) -> Result<JsonValue, RestrictedCelError> {
    let mut result = JsonObject::new();
    for entry in entries {
        result.insert(entry.key.clone(), evaluate(&entry.value, input)?);
    }
    Ok(Value::Object(js_ordered(result)))
}

fn evaluate_unary(
    operator: UnaryOperator,
    operand: &RestrictedCelExpression,
    offset: usize,
    input: &JsonValue,
) -> Result<JsonValue, RestrictedCelError> {
    let operand = evaluate(operand, input)?;
    apply_unary(operator, &operand, offset)
}

fn evaluate_conditional(
    condition: &RestrictedCelExpression,
    when_true: &RestrictedCelExpression,
    when_false: &RestrictedCelExpression,
    input: &JsonValue,
) -> Result<JsonValue, RestrictedCelError> {
    let chosen = evaluate(condition, input)?;
    if require_boolean(&chosen, condition.offset())? {
        evaluate(when_true, input)
    } else {
        evaluate(when_false, input)
    }
}

fn apply_unary(
    operator: UnaryOperator,
    operand: &JsonValue,
    offset: usize,
) -> Result<JsonValue, RestrictedCelError> {
    if operator == UnaryOperator::Not {
        return Ok(Value::Bool(!require_boolean(operand, offset)?));
    }
    let number = require_number(operand, offset)?;
    number_value(
        if operator == UnaryOperator::Negate {
            -number
        } else {
            number
        },
        offset,
    )
}

fn evaluate_binary(
    operator: BinaryOperator,
    left_expression: &RestrictedCelExpression,
    right_expression: &RestrictedCelExpression,
    offset: usize,
    input: &JsonValue,
) -> Result<JsonValue, RestrictedCelError> {
    let left = evaluate(left_expression, input)?;
    if matches!(operator, BinaryOperator::And | BinaryOperator::Or) {
        return evaluate_logical(operator, &left, left_expression, right_expression, input);
    }
    let right = evaluate(right_expression, input)?;
    let offsets = (left_expression.offset(), right_expression.offset(), offset);
    apply_binary(operator, &left, &right, offsets)
}

/// `&&` and `||`: the right operand is evaluated only when the left one does not decide.
fn evaluate_logical(
    operator: BinaryOperator,
    left: &JsonValue,
    left_expression: &RestrictedCelExpression,
    right_expression: &RestrictedCelExpression,
    input: &JsonValue,
) -> Result<JsonValue, RestrictedCelError> {
    let decides_with = operator == BinaryOperator::Or;
    if require_boolean(left, left_expression.offset())? == decides_with {
        return Ok(Value::Bool(decides_with));
    }
    let right = evaluate(right_expression, input)?;
    Ok(Value::Bool(require_boolean(
        &right,
        right_expression.offset(),
    )?))
}

/// The operators that need both operands; `offsets` are those of the left operand, the right
/// operand and the operator node.
fn apply_binary(
    operator: BinaryOperator,
    left: &JsonValue,
    right: &JsonValue,
    offsets: (usize, usize, usize),
) -> Result<JsonValue, RestrictedCelError> {
    let (left_offset, right_offset, offset) = offsets;
    match operator {
        BinaryOperator::Equal => Ok(Value::Bool(json_equals(left, right))),
        BinaryOperator::NotEqual => Ok(Value::Bool(!json_equals(left, right))),
        BinaryOperator::Add => {
            if let (Value::String(a), Value::String(b)) = (left, right) {
                return Ok(Value::String(format!("{a}{b}")));
            }
            let sum = require_number(left, left_offset)? + require_number(right, right_offset)?;
            number_value(sum, offset)
        }
        BinaryOperator::Subtract => numeric_binary(left, right, offsets, |a, b| a - b),
        BinaryOperator::Multiply => numeric_binary(left, right, offsets, |a, b| a * b),
        BinaryOperator::Divide => numeric_binary(left, right, offsets, |a, b| a / b),
        BinaryOperator::Remainder => numeric_binary(left, right, offsets, |a, b| a % b),
        BinaryOperator::Less
        | BinaryOperator::LessEqual
        | BinaryOperator::Greater
        | BinaryOperator::GreaterEqual => compare(left, right, operator, offset),
        BinaryOperator::And | BinaryOperator::Or => Err(RestrictedCelError::new(
            format!("unsupported operator {}", operator.as_str()),
            offset,
        )),
    }
}

/// A numeric binary operation; `offsets` are the offsets of the left operand, the right operand
/// and the operator node, which is where each kind of error is reported.
fn numeric_binary(
    left: &JsonValue,
    right: &JsonValue,
    offsets: (usize, usize, usize),
    operation: fn(f64, f64) -> f64,
) -> Result<JsonValue, RestrictedCelError> {
    let (left_offset, right_offset, offset) = offsets;
    let result = operation(
        require_number(left, left_offset)?,
        require_number(right, right_offset)?,
    );
    number_value(result, offset)
}

/// `<`, `<=`, `>` and `>=` on two numbers or two strings (the only callers pass those four).
fn compare(
    left: &JsonValue,
    right: &JsonValue,
    operator: BinaryOperator,
    offset: usize,
) -> Result<JsonValue, RestrictedCelError> {
    let ordering = match (left, right) {
        (Value::Number(a), Value::Number(b)) => {
            let (a, b) = (
                a.as_f64().unwrap_or(f64::NAN),
                b.as_f64().unwrap_or(f64::NAN),
            );
            if a < b {
                Ordering::Less
            } else if a > b {
                Ordering::Greater
            } else {
                Ordering::Equal
            }
        }
        (Value::String(a), Value::String(b)) => a.encode_utf16().cmp(b.encode_utf16()),
        _ => {
            return Err(RestrictedCelError::new(
                "comparison operands must have the same numeric or string type",
                offset,
            ));
        }
    };
    Ok(Value::Bool(match operator {
        BinaryOperator::Less => ordering == Ordering::Less,
        BinaryOperator::LessEqual => ordering != Ordering::Greater,
        BinaryOperator::Greater => ordering == Ordering::Greater,
        _ => ordering != Ordering::Less,
    }))
}

fn require_boolean(value: &JsonValue, offset: usize) -> Result<bool, RestrictedCelError> {
    match value {
        Value::Bool(flag) => Ok(*flag),
        _ => Err(RestrictedCelError::new("boolean operand required", offset)),
    }
}

fn require_number(value: &JsonValue, offset: usize) -> Result<f64, RestrictedCelError> {
    match value {
        Value::Number(number) => number
            .as_f64()
            .ok_or_else(|| RestrictedCelError::new("numeric operand required", offset)),
        _ => Err(RestrictedCelError::new("numeric operand required", offset)),
    }
}

/// `value` when it is JSON-safe (finite, and a safe integer if it is an integer).
fn assert_number(value: f64, offset: usize) -> Result<f64, RestrictedCelError> {
    if is_json_safe_number(value) {
        Ok(value)
    } else {
        Err(RestrictedCelError::new(
            "numeric result is not JSON-safe",
            offset,
        ))
    }
}

/// A JSON number value (in float form) for `value`, which must be JSON-safe.
fn number_value(value: f64, offset: usize) -> Result<JsonValue, RestrictedCelError> {
    let value = assert_number(value, offset)?;
    Number::from_f64(value)
        .map(Value::Number)
        .ok_or_else(|| RestrictedCelError::new("numeric result is not JSON-safe", offset))
}

/// The option value as an evaluator value: a string, or a JSON-safe number.
fn assert_restricted_cel_value(
    value: &RestrictedCelValue,
    offset: usize,
) -> Result<JsonValue, RestrictedCelError> {
    match value {
        RestrictedCelValue::String(text) => Ok(Value::String(text.clone())),
        RestrictedCelValue::Number(number) => number_value(*number, offset),
    }
}

/// Structural equality as the reference defines it: `Object.is` for scalars (so `-0` differs
/// from `0`), element-wise for arrays, key-set and value equality for objects (key order is
/// irrelevant), and never equal across kinds.
fn json_equals(left: &JsonValue, right: &JsonValue) -> bool {
    match (left, right) {
        (Value::Null, Value::Null) => true,
        (Value::Bool(a), Value::Bool(b)) => a == b,
        (Value::String(a), Value::String(b)) => a == b,
        (Value::Number(a), Value::Number(b)) => match (a.as_f64(), b.as_f64()) {
            (Some(a), Some(b)) => a.to_bits() == b.to_bits(),
            _ => false,
        },
        (Value::Array(a), Value::Array(b)) => {
            a.len() == b.len() && a.iter().zip(b).all(|(x, y)| json_equals(x, y))
        }
        (Value::Object(a), Value::Object(b)) => {
            a.len() == b.len()
                && a.iter()
                    .all(|(key, x)| b.get(key).is_some_and(|y| json_equals(x, y)))
        }
        _ => false,
    }
}

/// Gives every number of `value` its final representation: an integer-valued number within the
/// safe integer range becomes an integer (`-0` becomes `0`), any other number stays a float.
/// (The TypeScript freezes the value here; Rust values are immutable by ownership.)
fn freeze_json(value: JsonValue) -> JsonValue {
    match value {
        Value::Number(number) => match number.as_f64() {
            Some(float) if float.fract() == 0.0 && float.abs() <= MAX_SAFE_INTEGER => {
                Value::Number(Number::from(float as i64))
            }
            _ => Value::Number(number),
        },
        Value::Array(elements) => Value::Array(elements.into_iter().map(freeze_json).collect()),
        Value::Object(entries) => Value::Object(
            entries
                .into_iter()
                .map(|(key, entry)| (key, freeze_json(entry)))
                .collect(),
        ),
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parser::parse_restricted_cel;
    use crate::tokenizer::tokenize_restricted_cel;
    use crate::types::ModelOptionName;
    use serde_json::json;

    fn run(source: &str, input: &RestrictedCelValue) -> Result<JsonValue, String> {
        let tokens = tokenize_restricted_cel(source).map_err(|e| e.message)?;
        let expression = parse_restricted_cel(&tokens, ModelOptionName::ReasoningLevel)
            .map_err(|e| e.message)?;
        evaluate_restricted_cel(&expression, input).map_err(|e| e.message)
    }

    fn zero() -> RestrictedCelValue {
        RestrictedCelValue::Number(0.0)
    }

    /// `expected` is `OK <json>` or `ERR <message>`, as printed by `lanes/f12/probe-cel.ts` on
    /// the reference implementation.
    fn check(source: &str, input: &RestrictedCelValue, expected: &str) {
        let actual = run(source, input);
        match (expected.strip_prefix("OK "), expected.strip_prefix("ERR ")) {
            (Some(json_text), _) => {
                let want: JsonValue = serde_json::from_str(json_text)
                    .unwrap_or_else(|e| panic!("bad expectation {json_text:?}: {e}"));
                assert_eq!(actual, Ok(want), "source {source:?}");
            }
            (_, Some(message)) => assert_eq!(actual, Err(message.to_string()), "source {source:?}"),
            _ => panic!("bad expectation {expected:?}"),
        }
    }

    #[test]
    fn arithmetic_matches_the_reference() {
        let cases = [
            ("1", "OK 1"),
            ("1.5", "OK 1.5"),
            ("1e3", "OK 1000"),
            ("1E+3", "OK 1000"),
            ("2.5e-1", "OK 0.25"),
            ("0.1 + 0.2", "OK 0.30000000000000004"),
            ("9007199254740991", "OK 9007199254740991"),
            ("1 + 2 * 3", "OK 7"),
            ("(1 + 2) * 3", "OK 9"),
            ("10 - 4 - 3", "OK 3"),
            ("100 / 10 / 5", "OK 2"),
            ("7 % 3", "OK 1"),
            ("-7 % 3", "OK -1"),
            ("7 % -3", "OK 1"),
            ("-1 % 1", "OK 0"),
            ("5.5 % 2", "OK 1.5"),
            ("1 % 0", "ERR numeric result is not JSON-safe at offset 2"),
            ("1 / 0", "ERR numeric result is not JSON-safe at offset 2"),
            ("0 / 0", "ERR numeric result is not JSON-safe at offset 2"),
            ("1 / 3", "OK 0.3333333333333333"),
            ("2 / 4", "OK 0.5"),
            ("4 / 2", "OK 2"),
            ("0.5 + 0.5", "OK 1"),
            (
                "9007199254740991 + 1",
                "ERR numeric result is not JSON-safe at offset 17",
            ),
            (
                "9007199254740991 * 2",
                "ERR numeric result is not JSON-safe at offset 17",
            ),
            (
                "-9007199254740991 - 1",
                "ERR numeric result is not JSON-safe at offset 18",
            ),
            ("1e-7", "OK 1e-7"),
            ("-0", "OK 0"),
            ("0 * -1", "OK 0"),
            ("[-0, 0 * -1]", "OK [0,0]"),
            ("- - 1", "OK 1"),
            ("-+-1", "OK 1"),
            ("+1", "OK 1"),
            ("+'a'", "ERR numeric operand required at offset 0"),
            ("-'a'", "ERR numeric operand required at offset 0"),
            ("-true", "ERR numeric operand required at offset 0"),
            ("1 + 'a'", "ERR numeric operand required at offset 4"),
            ("'a' + 1", "ERR numeric operand required at offset 0"),
        ];
        for (source, expected) in cases {
            check(source, &zero(), expected);
        }
    }

    #[test]
    fn operand_type_errors_are_reported_at_the_operand() {
        let cases = [
            ("'a' + 'b'", "OK \"ab\""),
            ("'a' - 'b'", "ERR numeric operand required at offset 0"),
            ("true + true", "ERR numeric operand required at offset 0"),
            ("null + 1", "ERR numeric operand required at offset 0"),
            ("[1] + [2]", "ERR numeric operand required at offset 0"),
            ("'a' * 2", "ERR numeric operand required at offset 0"),
            (
                "{'a': 1} + {'b': 2}",
                "ERR numeric operand required at offset 0",
            ),
            ("(1 + 2) * 'a'", "ERR numeric operand required at offset 10"),
        ];
        for (source, expected) in cases {
            check(source, &zero(), expected);
        }
    }

    #[test]
    fn comparisons_order_numbers_and_strings_by_utf16_units() {
        let cases = [
            ("1 < 2", "OK true"),
            ("2 <= 2", "OK true"),
            ("3 > 2", "OK true"),
            ("2 >= 3", "OK false"),
            ("'a' < 'b'", "OK true"),
            ("'B' < 'a'", "OK true"),
            ("'abc' < 'abd'", "OK true"),
            ("'ab' < 'abc'", "OK true"),
            ("'\\uFFFF' < '\\uD83D\\uDE00'", "OK false"),
            ("'\u{1F600}' < '\u{FFFF}'", "OK true"),
            ("'\u{FF5E}' > '\u{1F600}'", "OK true"),
            ("-0 < 0", "OK false"),
            ("-0 >= 0", "OK true"),
            (
                "1 < 'a'",
                "ERR comparison operands must have the same numeric or string type at offset 2",
            ),
            (
                "'a' < 1",
                "ERR comparison operands must have the same numeric or string type at offset 4",
            ),
            (
                "true < false",
                "ERR comparison operands must have the same numeric or string type at offset 5",
            ),
            (
                "null < null",
                "ERR comparison operands must have the same numeric or string type at offset 5",
            ),
            (
                "[1] < [2]",
                "ERR comparison operands must have the same numeric or string type at offset 4",
            ),
            (
                "1 < 2 < 3",
                "ERR comparison operands must have the same numeric or string type at offset 6",
            ),
            ("1 < 2 == true", "OK true"),
            ("1 == 1 == true", "OK true"),
            ("1 == 1.0", "OK true"),
            ("1 == '1'", "OK false"),
            ("'a' != 'a'", "OK false"),
        ];
        for (source, expected) in cases {
            check(source, &zero(), expected);
        }
    }

    #[test]
    fn equality_is_structural_and_distinguishes_negative_zero() {
        let cases = [
            ("-0 == 0", "OK false"),
            ("0 == -0", "OK false"),
            ("-0 == -0", "OK true"),
            ("null == null", "OK true"),
            ("null == false", "OK false"),
            ("null == 0", "OK false"),
            ("true == true", "OK true"),
            ("true != false", "OK true"),
            ("[1, 2] == [1, 2]", "OK true"),
            ("[1, 2] == [2, 1]", "OK false"),
            ("[1, 2] == [1, 2, 3]", "OK false"),
            ("[] == []", "OK true"),
            ("[] == {}", "OK false"),
            ("{} == {}", "OK true"),
            ("{'a': 1, 'b': 2} == {'b': 2, 'a': 1}", "OK true"),
            ("{'a': 1} == {'a': 2}", "OK false"),
            ("{'a': 1} == {'b': 1}", "OK false"),
            (
                "{'a': {'b': [1, {'c': null}]}} == {'a': {'b': [1, {'c': null}]}}",
                "OK true",
            ),
            ("{'a': 1} != {'a': 1}", "OK false"),
            ("[[1]] == [[1]]", "OK true"),
            ("[null] == [null]", "OK true"),
            ("[null] == [false]", "OK false"),
        ];
        for (source, expected) in cases {
            check(source, &zero(), expected);
        }
    }

    #[test]
    fn logic_short_circuits_and_requires_booleans() {
        let cases = [
            ("true && true", "OK true"),
            ("true && false", "OK false"),
            ("false && 1", "OK false"),
            ("true && 1", "ERR boolean operand required at offset 8"),
            ("1 && true", "ERR boolean operand required at offset 0"),
            ("true || 1", "OK true"),
            ("false || 1", "ERR boolean operand required at offset 9"),
            ("false || true", "OK true"),
            ("1 || true", "ERR boolean operand required at offset 0"),
            ("false && 1 / 0 > 0 || true", "OK true"),
            ("true || false && false", "OK true"),
            ("(true || false) && false", "OK false"),
            ("!true || true", "OK true"),
            ("false && (1 / 0 > 0)", "OK false"),
            ("true || (1 / 0 > 0)", "OK true"),
            ("!1", "ERR boolean operand required at offset 0"),
            ("!'a'", "ERR boolean operand required at offset 0"),
            ("!!true", "OK true"),
            ("!null", "ERR boolean operand required at offset 0"),
            ("!true", "OK false"),
            ("true ? 1 : 2", "OK 1"),
            ("false ? 1 : 2", "OK 2"),
            ("1 ? 1 : 2", "ERR boolean operand required at offset 0"),
            ("null ? 1 : 2", "ERR boolean operand required at offset 0"),
            ("true ? false ? 1 : 2 : 3", "OK 2"),
            ("false ? 1 : false ? 2 : 3", "OK 3"),
            ("true ? 1 : 1 / 0", "OK 1"),
        ];
        for (source, expected) in cases {
            check(source, &zero(), expected);
        }
        check("false ? 1 / 0 : 2", &zero(), "OK 2");
        check("(true ? 1 : 2) + 1", &zero(), "OK 2");
        check("true ? 1 : 2 ? 3 : 4", &zero(), "OK 1");
    }

    #[test]
    fn arrays_and_objects_evaluate_in_order() {
        check("[]", &zero(), "OK []");
        check("[1, 2, 3]", &zero(), "OK [1,2,3]");
        check("[[], [[]]]", &zero(), "OK [[],[[]]]");
        check(
            "[1, 'a', true, null, [2], {'k': 3}]",
            &zero(),
            "OK [1,\"a\",true,null,[2],{\"k\":3}]",
        );
        check("{}", &zero(), "OK {}");
        check(
            "{'a': {'a': 1}, 'b': {'a': 2}}",
            &zero(),
            "OK {\"a\":{\"a\":1},\"b\":{\"a\":2}}",
        );
        check("{'': 1}", &zero(), "OK {\"\":1}");
        check(
            "{'__proto__': 1, 'constructor': 2, 'toString': 3}",
            &zero(),
            "OK {\"__proto__\":1,\"constructor\":2,\"toString\":3}",
        );
        check(
            "{'a': [1, 2 * 3, reasoningLevel]}",
            &"x".into(),
            "OK {\"a\":[1,6,\"x\"]}",
        );
    }

    #[test]
    fn object_keys_come_out_in_javascript_order() {
        let print = |source: &str| match run(source, &zero()) {
            Ok(value) => serde_json::to_string(&value).unwrap_or_default(),
            Err(message) => message,
        };
        assert_eq!(
            print("{'b': 1, '2': 2, '1': 3, 'a': 4, '0': 5}"),
            "{\"0\":5,\"1\":3,\"2\":2,\"b\":1,\"a\":4}"
        );
        assert_eq!(
            print("{'10': 1, '9': 2, 'x': 3, '01': 4, '-1': 5, '1.5': 6}"),
            "{\"9\":2,\"10\":1,\"x\":3,\"01\":4,\"-1\":5,\"1.5\":6}"
        );
        assert_eq!(
            print("{'a': 3, '4294967295': 2, '4294967294': 1}"),
            "{\"4294967294\":1,\"a\":3,\"4294967295\":2}"
        );
        assert_eq!(
            print("{'a': 3, '4294967296': 2, '4294967295': 1, '4294967294': 0, '99': 7}"),
            "{\"99\":7,\"4294967294\":0,\"a\":3,\"4294967296\":2,\"4294967295\":1}"
        );
        assert_eq!(
            print("{'a': 1, '1': 2, 'a ': 3}"),
            "{\"1\":2,\"a\":1,\"a \":3}"
        );
    }

    #[test]
    fn the_option_variable_takes_the_bound_value() {
        check("reasoningLevel", &"high".into(), "OK \"high\"");
        check("reasoningLevel", &5.0.into(), "OK 5");
        check("reasoningLevel", &(-0.0).into(), "OK 0");
        check("-reasoningLevel", &zero(), "OK 0");
        check("-reasoningLevel == 0", &zero(), "OK false");
        check("reasoningLevel == 0", &zero(), "OK true");
        check("reasoningLevel * 2", &21.0.into(), "OK 42");
        check("reasoningLevel + 'x'", &"a".into(), "OK \"ax\"");
        check(
            "reasoningLevel + 'x'",
            &1.0.into(),
            "ERR numeric operand required at offset 17",
        );
        check(
            "reasoningLevel * 2",
            &"a".into(),
            "ERR numeric operand required at offset 0",
        );
        check(
            "reasoningLevel",
            &f64::NAN.into(),
            "ERR numeric result is not JSON-safe at offset 0",
        );
        check(
            "reasoningLevel",
            &f64::INFINITY.into(),
            "ERR numeric result is not JSON-safe at offset 0",
        );
        check(
            "reasoningLevel",
            &9_007_199_254_740_992.0.into(),
            "ERR numeric result is not JSON-safe at offset 0",
        );
        check(
            "reasoningLevel",
            &9_007_199_254_740_991.0.into(),
            "OK 9007199254740991",
        );
        check("reasoningLevel", &1.5.into(), "OK 1.5");
        check("reasoningLevel < 'm'", &"low".into(), "OK true");
        check(
            "reasoningLevel < 5",
            &"low".into(),
            "ERR comparison operands must have the same numeric or string type at offset 15",
        );
        check("reasoningLevel >= 5", &5.0.into(), "OK true");
        check(
            "reasoningLevel == 'low' ? 1 : reasoningLevel == 'high' ? 2 : 3",
            &"high".into(),
            "OK 2",
        );
        check(
            "reasoningLevel == 'low' ? 1 : reasoningLevel == 'high' ? 2 : 3",
            &"zzz".into(),
            "OK 3",
        );
        check(
            "reasoningLevel ? 1 : 2",
            &"high".into(),
            "ERR boolean operand required at offset 0",
        );
    }

    #[test]
    fn untyped_input_must_be_a_string_or_a_number() {
        let tokens = tokenize_restricted_cel("reasoningLevel").unwrap_or_default();
        let expression = parse_restricted_cel(&tokens, ModelOptionName::ReasoningLevel)
            .unwrap_or(RestrictedCelExpression::Input { offset: 99 });
        let run_json = |input: JsonValue| {
            evaluate_restricted_cel_json(&expression, &input).map_err(|e| e.message)
        };
        assert_eq!(run_json(json!("high")), Ok(json!("high")));
        assert_eq!(run_json(json!(32000)), Ok(json!(32000)));
        assert_eq!(run_json(json!(1.5)), Ok(json!(1.5)));
        for bad in [json!(true), json!(null), json!([1]), json!({"a": 1})] {
            assert_eq!(
                run_json(bad),
                Err("input value must be a string or number at offset 0".to_string())
            );
        }
    }

    #[test]
    fn results_use_integer_representation_for_integer_values() {
        let value =
            run("[2 + 3 * 4, 1 / 2, 6 / 3, 0.5 + 0.5, 1e3]", &zero()).unwrap_or(Value::Null);
        assert_eq!(value, json!([14, 0.5, 2, 1, 1000]));
        assert_eq!(
            serde_json::to_string(&value).unwrap_or_default(),
            "[14,0.5,2,1,1000]"
        );
    }

    #[test]
    fn deepest_accepted_tree_evaluates_on_a_small_stack() {
        // The parser admits at most MAX_TOKENS tokens, which bounds the depth of a left-leaning
        // chain; an unoptimised build must evaluate and drop it on a 1 MiB thread stack (about
        // 1 KiB per level measured, the default thread stack is 2 MiB).
        let terms = (crate::parser::MAX_TOKENS - 1) / 2;
        let source = vec!["1"; terms].join("+");
        let handle = std::thread::Builder::new()
            .stack_size(1024 * 1024)
            .spawn(move || {
                let tokens = tokenize_restricted_cel(&source).map_err(|e| e.message)?;
                let expression = parse_restricted_cel(&tokens, ModelOptionName::ReasoningLevel)
                    .map_err(|e| e.message)?;
                let result = evaluate_restricted_cel(&expression, &RestrictedCelValue::Number(0.0))
                    .map_err(|e| e.message)?;
                drop(expression);
                Ok::<_, String>(result)
            });
        let joined = handle.map(|handle| handle.join());
        assert_eq!(joined.ok().and_then(Result::ok), Some(Ok(json!(terms))));
    }
}
