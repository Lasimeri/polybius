//! Port of `packages/model-option-map/src/compiler.ts`: compiles restricted CEL source into
//! immutable programs, with process-wide caches.
//!
//! Differences from the TypeScript: the three module-level `Map` caches are `Mutex`-guarded
//! maps (the lock is held only to look up or insert, never while parsing or evaluating), and a
//! program is shared as an `Arc`, so a cache hit returns the same allocation
//! (`Arc::ptr_eq`), as the TypeScript returns the same object. When two threads compile the same
//! source at once, the first inserted program wins and both get it.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

use serde_json::Value;

use crate::evaluator::evaluate_restricted_cel;
use crate::parser::{RestrictedCelExpression, parse_restricted_cel};
use crate::tokenizer::{is_js_whitespace, tokenize_restricted_cel};
use crate::types::{
    ModelOptionMapProgram, ModelOptionName, RestrictedCelError, RestrictedCelProgram,
};

type Cache<T> = Mutex<HashMap<String, T>>;

static PROGRAM_CACHE: OnceLock<Cache<Arc<RestrictedCelProgram>>> = OnceLock::new();
static OPTION_MAP_CACHE: OnceLock<Cache<Arc<ModelOptionMapProgram>>> = OnceLock::new();
static EXPRESSION_CACHE: OnceLock<Cache<Arc<RestrictedCelExpression>>> = OnceLock::new();

fn cache_get<T: Clone>(cache: &'static OnceLock<Cache<T>>, key: &str) -> Option<T> {
    let map = cache
        .get_or_init(Default::default)
        .lock()
        .unwrap_or_else(|p| p.into_inner());
    map.get(key).cloned()
}

/// Stores `value` unless the key is taken already, and returns the value that is stored.
fn cache_put<T: Clone>(cache: &'static OnceLock<Cache<T>>, key: String, value: T) -> T {
    let mut map = cache
        .get_or_init(Default::default)
        .lock()
        .unwrap_or_else(|p| p.into_inner());
    map.entry(key).or_insert(value).clone()
}

/// Compiles `source` into a program whose result may be any JSON value. `variable_name` is the
/// one identifier the source may use for the option value. Equal sources (after trimming) for
/// the same variable give the same program.
pub fn compile_restricted_cel(
    source: &str,
    variable_name: ModelOptionName,
) -> Result<Arc<RestrictedCelProgram>, RestrictedCelError> {
    let normalized_source = normalize_source(source)?;
    let cache_key = create_cache_key(normalized_source, variable_name);
    if let Some(cached) = cache_get(&PROGRAM_CACHE, &cache_key) {
        return Ok(cached);
    }

    let expression = parse_expression(normalized_source, variable_name)?;
    let program = Arc::new(RestrictedCelProgram::new(
        normalized_source.to_owned(),
        move |input| evaluate_restricted_cel(&expression, input),
    ));
    Ok(cache_put(&PROGRAM_CACHE, cache_key, program))
}

/// Compiles `source` into a model option map: a program that must produce a JSON object (every
/// branch of a conditional must be an object literal).
pub fn compile_model_option_map(
    source: &str,
    variable_name: ModelOptionName,
) -> Result<Arc<ModelOptionMapProgram>, RestrictedCelError> {
    let normalized_source = normalize_source(source)?;
    let cache_key = create_cache_key(normalized_source, variable_name);
    if let Some(cached) = cache_get(&OPTION_MAP_CACHE, &cache_key) {
        return Ok(cached);
    }
    let expression = parse_expression(normalized_source, variable_name)?;
    assert_object_result_expression(&expression)?;
    let program = Arc::new(ModelOptionMapProgram::new(
        normalized_source.to_owned(),
        move |input| match evaluate_restricted_cel(&expression, input)? {
            Value::Object(result) => Ok(result),
            _ => Err(RestrictedCelError::new(
                "model option map must return a JSON object",
                0,
            )),
        },
    ));
    Ok(cache_put(&OPTION_MAP_CACHE, cache_key, program))
}

/// `source` without leading and trailing JavaScript whitespace; empty sources are errors.
fn normalize_source(source: &str) -> Result<&str, RestrictedCelError> {
    let normalized_source = source.trim_matches(|c: char| is_js_whitespace(u32::from(c)));
    if normalized_source.is_empty() {
        return Err(RestrictedCelError::new("expression must not be empty", 0));
    }
    Ok(normalized_source)
}

fn parse_expression(
    source: &str,
    variable_name: ModelOptionName,
) -> Result<Arc<RestrictedCelExpression>, RestrictedCelError> {
    let cache_key = create_cache_key(source, variable_name);
    if let Some(cached) = cache_get(&EXPRESSION_CACHE, &cache_key) {
        return Ok(cached);
    }
    let expression = Arc::new(parse_restricted_cel(
        &tokenize_restricted_cel(source)?,
        variable_name,
    )?);
    Ok(cache_put(&EXPRESSION_CACHE, cache_key, expression))
}

fn create_cache_key(source: &str, variable_name: ModelOptionName) -> String {
    format!("{}\0{source}", variable_name.as_str())
}

fn assert_object_result_expression(
    expression: &RestrictedCelExpression,
) -> Result<(), RestrictedCelError> {
    match expression {
        RestrictedCelExpression::Object { .. } => Ok(()),
        RestrictedCelExpression::Conditional {
            when_true,
            when_false,
            ..
        } => {
            assert_object_result_expression(when_true)?;
            assert_object_result_expression(when_false)
        }
        other => Err(RestrictedCelError::new(
            "model option map must return a JSON object",
            other.offset(),
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::{JsonValue, RestrictedCelValue};
    use serde_json::json;

    use ModelOptionName::{MaxOutputTokens, ReasoningLevel};

    fn compile(source: &str, variable: ModelOptionName) -> Arc<RestrictedCelProgram> {
        compile_restricted_cel(source, variable)
            .unwrap_or_else(|e| panic!("compile {source:?} failed: {e}"))
    }

    fn compile_error(source: &str, variable: ModelOptionName) -> RestrictedCelError {
        match compile_restricted_cel(source, variable) {
            Ok(program) => panic!("compile {source:?} succeeded: {program:?}"),
            Err(error) => error,
        }
    }

    fn evaluate(program: &RestrictedCelProgram, input: impl Into<RestrictedCelValue>) -> JsonValue {
        program
            .evaluate(&input.into())
            .unwrap_or_else(|e| panic!("evaluate failed: {e}"))
    }

    #[test]
    fn evaluates_nested_objects_arrays_arithmetic_and_ternaries() {
        let program = compile(
            "reasoningLevel == 'low' ? {'thinking': {'budget_tokens': 1024, 'enabled': true}, 'tags': [reasoningLevel, 2 + 3 * 4]} : {'thinking': null}",
            ReasoningLevel,
        );
        assert_eq!(
            evaluate(&program, "low"),
            json!({"tags": ["low", 14], "thinking": {"budget_tokens": 1024, "enabled": true}})
        );
        assert_eq!(evaluate(&program, "off"), json!({"thinking": null}));
    }

    #[test]
    fn implements_cel_precedence_short_circuiting_and_string_concatenation() {
        assert_eq!(
            evaluate(&compile("false && (1 / 0 > 0)", ReasoningLevel), 0.0),
            json!(false)
        );
        assert_eq!(
            evaluate(&compile("true || (1 / 0 > 0)", ReasoningLevel), 0.0),
            json!(true)
        );
        assert_eq!(
            evaluate(
                &compile("!(1 + 2 * 3 == 7) ? 'bad' : 'o' + 'k'", ReasoningLevel),
                0.0
            ),
            json!("ok")
        );
    }

    #[test]
    fn caches_immutable_programs_without_sharing_execution_state() {
        let first = compile("{'selected': reasoningLevel}", ReasoningLevel);
        let second = compile("{'selected': reasoningLevel}", ReasoningLevel);

        assert!(Arc::ptr_eq(&first, &second));
        assert_eq!(evaluate(&first, "first"), json!({"selected": "first"}));
        assert_eq!(evaluate(&second, "second"), json!({"selected": "second"}));
    }

    #[test]
    fn sources_are_trimmed_before_they_are_cached() {
        let plain = compile("{'trim': reasoningLevel}", ReasoningLevel);
        let padded = compile("  \u{a0}{'trim': reasoningLevel}\u{feff}\n", ReasoningLevel);
        assert!(Arc::ptr_eq(&plain, &padded));
        assert_eq!(plain.source, "{'trim': reasoningLevel}");
    }

    #[test]
    fn empty_and_blank_sources_are_rejected_at_offset_zero() {
        for source in ["", "   ", "\t\n\u{2003}\u{feff}"] {
            let error = compile_error(source, ReasoningLevel);
            assert_eq!(error.message, "expression must not be empty at offset 0");
            assert_eq!(error.offset, 0);
        }
        assert_eq!(
            compile_error("\u{85}1", ReasoningLevel).message,
            "unsupported token \"\u{85}\" at offset 0"
        );
    }

    #[test]
    fn does_not_reuse_a_program_compiled_for_another_option_variable() {
        let source = "{'selected': reasoningLevel}";

        let program = compile_model_option_map(source, ReasoningLevel);
        assert_eq!(
            program
                .map(|p| p.evaluate(&"high".into()))
                .ok()
                .and_then(Result::ok),
            json!({"selected": "high"}).as_object().cloned()
        );
        let other = compile_model_option_map(source, MaxOutputTokens);
        assert_eq!(
            other.map(|_| ()).map_err(|e| e.message),
            Err("unknown identifier \"reasoningLevel\" at offset 13".to_string())
        );
        assert_eq!(
            compile_error("reasoningLevel", MaxOutputTokens).message,
            "unknown identifier \"reasoningLevel\" at offset 0"
        );
    }

    #[test]
    fn rejects_unsupported_expressions() {
        let cases = [
            ("unknown", "unknown identifier"),
            ("reasoningLevel.field", "member access"),
            ("fn(value)", "function calls"),
            ("reasoningLevel.map(x, x)", "member access"),
            ("[x for x in value]", "unknown identifier"),
            ("reasoningLevel trailing", "unexpected token"),
        ];
        for (source, reason) in cases {
            let error = compile_error(source, ReasoningLevel);
            assert!(
                error.message.contains(reason),
                "{source}: {}",
                error.message
            );
        }
    }

    #[test]
    fn rejects_non_json_safe_numbers() {
        for source in ["9007199254740992", "1 / 0", "0 / 0", "1e309"] {
            let failed = compile_restricted_cel(source, ReasoningLevel)
                .map_err(|e| e.message)
                .and_then(|program| program.evaluate(&0.0.into()).map_err(|e| e.message));
            assert!(
                failed.is_err_and(|m| m.contains("JSON-safe")),
                "source {source}"
            );
        }
    }

    #[test]
    fn rejects_non_json_safe_runtime_input_and_duplicate_object_keys() {
        let identity = compile("reasoningLevel", ReasoningLevel);
        let nan = identity.evaluate(&f64::NAN.into()).map_err(|e| e.message);
        assert_eq!(
            nan,
            Err("numeric result is not JSON-safe at offset 0".to_string())
        );
        assert!(
            compile_error("{'a': 1, 'a': 2}", ReasoningLevel)
                .message
                .contains("duplicate object key")
        );
    }

    #[test]
    fn requires_model_option_maps_to_return_a_json_object_patch() {
        let program = compile_model_option_map("{'max_tokens': maxOutputTokens}", MaxOutputTokens)
            .unwrap_or_else(|e| panic!("compile failed: {e}"));
        assert_eq!(
            program.evaluate(&1024.0.into()).map(JsonValue::Object),
            Ok(json!({"max_tokens": 1024}))
        );

        let must_be_object = |source: &str| {
            compile_model_option_map(source, MaxOutputTokens)
                .map(|_| ())
                .map_err(|e| e.message)
        };
        let message = "must return a JSON object";
        for source in [
            "maxOutputTokens",
            "[maxOutputTokens]",
            "maxOutputTokens == 1 ? {'ok': true} : null",
        ] {
            assert!(
                must_be_object(source).is_err_and(|m| m.contains(message)),
                "source {source}"
            );
        }
        assert_eq!(
            must_be_object(
                "maxOutputTokens == 1 ? {'selected': maxOutputTokens} : {'fallback': true}"
            ),
            Ok(())
        );
        assert_eq!(
            must_be_object("{'max_tokens': value}"),
            Err("unknown identifier \"value\" at offset 15".to_string())
        );
    }

    #[test]
    fn model_option_map_errors_match_the_reference_offsets() {
        let cases = [
            (
                "reasoningLevel",
                "model option map must return a JSON object at offset 0",
            ),
            (
                "[reasoningLevel]",
                "model option map must return a JSON object at offset 0",
            ),
            (
                "null",
                "model option map must return a JSON object at offset 0",
            ),
            (
                "1",
                "model option map must return a JSON object at offset 0",
            ),
            (
                "true ? {'a': 1} : null",
                "model option map must return a JSON object at offset 18",
            ),
            (
                "true ? null : {'b': 2}",
                "model option map must return a JSON object at offset 7",
            ),
            (
                "true ? {'a': 1} : false ? {'b': 2} : 3",
                "model option map must return a JSON object at offset 37",
            ),
            (
                "({'a': 1}) == {'a': 1}",
                "model option map must return a JSON object at offset 11",
            ),
            (
                "{'a': 1} == {'a': 1}",
                "model option map must return a JSON object at offset 9",
            ),
            ("{'x': reasoningLevel / 0}", "OK-compile"),
            ("{'x': reasoningLevel}", "OK-compile"),
        ];
        for (source, expected) in cases {
            let result = compile_model_option_map(source, ReasoningLevel).map(|_| ());
            match expected {
                "OK-compile" => assert!(result.is_ok(), "source {source}"),
                message => assert_eq!(
                    result.map_err(|e| e.message),
                    Err(message.to_string()),
                    "source {source}"
                ),
            }
        }
        let divide = compile_model_option_map("{'x': reasoningLevel / 0}", ReasoningLevel);
        assert_eq!(
            divide
                .map(|p| p.evaluate(&1.0.into()))
                .ok()
                .map(|r| r.map_err(|e| e.message)),
            Some(Err(
                "numeric result is not JSON-safe at offset 21".to_string()
            ))
        );
    }

    #[test]
    fn model_option_map_programs_follow_the_branch_taken() {
        let source = "reasoningLevel == 'high' ? {'effort': 'hi'} : {'effort': reasoningLevel}";
        let program = compile_model_option_map(source, ReasoningLevel)
            .unwrap_or_else(|e| panic!("compile failed: {e}"));
        assert_eq!(
            program.evaluate(&"high".into()).ok(),
            json!({"effort": "hi"}).as_object().cloned()
        );
        assert_eq!(
            program.evaluate(&"low".into()).ok(),
            json!({"effort": "low"}).as_object().cloned()
        );
        assert_eq!(program.source, source);
        let again = compile_model_option_map(&format!("  {source}  "), ReasoningLevel)
            .unwrap_or_else(|e| panic!("compile failed: {e}"));
        assert!(Arc::ptr_eq(&program, &again));
    }

    #[test]
    fn reports_a_stable_source_offset() {
        let error = compile_error("reasoningLevel ? {'ok': true} :", ReasoningLevel);
        assert_eq!(error.offset, 31);
        assert!(error.message.contains("offset 31"));
        assert_eq!(error.message, "unexpected token \"\" at offset 31");
    }

    #[test]
    fn failed_compiles_are_not_cached_and_fail_the_same_way_twice() {
        let first = compile_error("1 +", ReasoningLevel);
        let second = compile_error("1 +", ReasoningLevel);
        assert_eq!(first, second);
    }

    #[test]
    fn concurrent_compiles_of_one_source_share_one_program() {
        let source = "{'threads': [reasoningLevel, 1, 2, 3]}";
        let programs: Vec<Arc<RestrictedCelProgram>> = std::thread::scope(|scope| {
            let handles: Vec<_> = (0..8)
                .map(|_| scope.spawn(|| compile(source, ReasoningLevel)))
                .collect();
            handles.into_iter().filter_map(|h| h.join().ok()).collect()
        });
        assert_eq!(programs.len(), 8);
        assert!(programs.iter().all(|p| Arc::ptr_eq(p, &programs[0])));
    }
}
