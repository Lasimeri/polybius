//! Port of `packages/services/src/bots/config.ts` (94 lines): the names of the bots' files, the
//! defaults of a bot, and the reading of options that older versions wrote.
//!
//! The two functions that read what an old file holds take the raw JSON value; `None` is the
//! original's absent argument. For `null` the original throws a TypeError, so they answer an error
//! (its text is read, not probed).
//!
//! RECORDED DEVIATION: a command is held as `value !== false`. The original hands a value that is
//! no boolean on unchanged, and so writes it back as it was (row `status: 0`, `model: "yes"`,
//! `mode: ""`); this port hands on `true`. No reader can tell: bots/providers/telegramProvider.ts
//! line 322 and bots/botsService.ts line 6699 ask `!== false`, bots/botsService.ts line 6714 asks
//! `=== false`. Read, not probed: the original's strict schema refuses such a value when it reads
//! the file.
//!
//! A `mode`, a `sandboxMode` or an `approvalPolicy` that is no text is KEPT, as in the original,
//! and so [`normalize_bot_current_options`] answers JSON: storageMigration.ts line 62 hands it the
//! raw options of an old file, and repo.ts line 44 puts the answer through the strict schema, which
//! refuses such a value. Dropped here, the value would let an import pass that the original
//! refuses. The draft options stay typed: the one caller that holds raw ones, storageMigration.ts
//! line 83, hands on a mode only when it is a text (read, not probed).
//!
//! Proven by the `bots-*` rows and the row `constants` of lanes/t26/group_two_probe.out (node
//! 26.15.0; 24.14.0, which the original pins, is not measured), and by the 44 `current` rows of
//! lanes/t26/bots_options_probe.out (the original's TypeScript under bun).

use serde_json::{Map, Value};
use zc_schema::typed;
use zc_shared::bots::{
    BotCommandPolicy, BotDraftOptions, BotProvider, BotReplyGranularity, BotsConfigFile,
    DEFAULT_BOT_COMMANDS, DEFAULT_BOT_REPLY_GRANULARITY,
};
use zc_shared::errors::SharedError;
use zc_shared::model_selection::{ModelSelection, model_selection_schema};

pub use zc_shared::bots::BOT_BIND_CODE_TTL_MS;

// For a way back to an older version: the old program reads the options strictly, so its files stay
// as they were before the upgrade and are never written again.
pub const BOTS_CONFIG_FILE: &str = "bot-config.v3.json";
pub const BOTS_LEGACY_CONFIG_FILE: &str = "bot-config.json";
pub const BOTS_LEGACY_STATE_FILE: &str = "bot-state.json";
pub const BOTS_V2_STATE_FILE: &str = "bot-state.v2.json";
pub const BOTS_STATE_FILE: &str = "bot-state.v3.json";
pub const BOTS_LEGACY_MODEL_CACHE_FILE: &str = "bots-model-cache.json";
pub const BOTS_MODEL_CACHE_FILE: &str = "bots-model-cache.v2.json";
const BOT_CREDENTIAL_PREFIX: &str = "bot";

/// The configuration without a bot.
pub fn create_default_bots_config() -> BotsConfigFile {
    BotsConfigFile {
        version: 3,
        bots: Vec::new(),
    }
}

/// The commands a new bot allows.
pub fn create_default_bot_commands() -> BotCommandPolicy {
    DEFAULT_BOT_COMMANDS
}

/// The error of reading `field` from `null`.
fn refuse_null(options: Option<&Value>, field: &str) -> Result<(), SharedError> {
    if options.is_some_and(Value::is_null) {
        return Err(SharedError::Error {
            name: "TypeError".to_string(),
            message: format!("Cannot read properties of null (reading '{field}')"),
        });
    }
    Ok(())
}

/// The commands as stored, the absent ones by default. The command /cli is gone; what an old file
/// still says about it is not saved again.
pub fn normalize_bot_command_policy(
    commands: Option<&Value>,
) -> Result<BotCommandPolicy, SharedError> {
    refuse_null(commands, "status")?;
    let command = |name: &str| {
        let value = commands?.get(name).filter(|value| !value.is_null())?;
        Some(*value != Value::Bool(false))
    };
    let default = DEFAULT_BOT_COMMANDS;
    Ok(BotCommandPolicy {
        status: command("status").unwrap_or(default.status),
        new: command("new").unwrap_or(default.new),
        workspace: command("workspace").unwrap_or(default.workspace),
        model: command("model").unwrap_or(default.model),
        mode: command("mode").or(default.mode),
        thought_level: command("thoughtLevel").unwrap_or(default.thought_level),
        sandbox_mode: command("sandboxMode").or(default.sandbox_mode),
        approval_policy: command("approvalPolicy").or(default.approval_policy),
        cli: default.cli,
        reply: command("reply").unwrap_or(default.reply),
    })
}

/// The model selection that its schema accepts, in the form the schema gives it.
fn valid_model_selection(value: &Value) -> Option<ModelSelection> {
    let parsed = model_selection_schema().parse(value).ok()?;
    typed::from_value(parsed).ok()
}

/// Whether JavaScript takes the value for true.
fn is_true(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(value) => *value,
        Value::Number(number) => number.as_f64() != Some(0.0),
        Value::String(text) => !text.is_empty(),
        Value::Array(_) | Value::Object(_) => true,
    }
}

/// The current options as stored, in the JSON form of `BotCurrentOptions`; a value that is no text
/// stays, for the file's schema to refuse. The old `model` and `thoughtLevel` are read by the
/// repository's single import alone, and the old `cli` is not saved again.
pub fn normalize_bot_current_options(options: Option<&Value>) -> Result<Value, SharedError> {
    refuse_null(options, "modelSelection")?;
    let field = |name: &str| options?.get(name);
    let mut kept = Map::new();
    let selection = field("modelSelection")
        .and_then(|selection| model_selection_schema().parse(selection).ok());
    if let Some(selection) = selection {
        kept.insert("modelSelection".to_string(), selection);
    }
    for name in ["mode", "sandboxMode", "approvalPolicy"] {
        if let Some(value) = field(name).filter(|value| is_true(value)) {
            kept.insert(name.to_string(), value.clone());
        }
    }
    Ok(Value::Object(kept))
}

/// The draft options without a model selection that its schema refuses and without an empty mode.
pub fn normalize_bot_draft_options(options: &BotDraftOptions) -> BotDraftOptions {
    let model_selection = options
        .model_selection
        .as_ref()
        .and_then(|selection| serde_json::to_value(selection).ok())
        .and_then(|selection| valid_model_selection(&selection));
    BotDraftOptions {
        provider: options.provider,
        model_selection,
        mode: options.mode.clone().filter(|mode| !mode.is_empty()),
    }
}

/// How much of an answer a bot of this provider sends when nothing is set.
pub fn get_default_bot_reply_granularity(provider: Option<BotProvider>) -> BotReplyGranularity {
    provider.map_or(DEFAULT_BOT_REPLY_GRANULARITY, |provider| {
        zc_shared::bots::normalize_bot_reply_granularity(provider, None)
    })
}

/// The key of a bot's credential in the credential service.
pub fn build_bot_credential_key(bot_id: &str) -> String {
    format!("{BOT_CREDENTIAL_PREFIX}:{bot_id}:credential")
}

/// The key of a bot's webhook secret in the credential service.
pub fn build_bot_webhook_secret_key(bot_id: &str) -> String {
    format!("{BOT_CREDENTIAL_PREFIX}:{bot_id}:webhook-secret")
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use zc_shared::bots::bot_current_options_schema;

    use super::*;

    const RECORD: &str = include_str!("../../../../lanes/t26/group_two_probe.out");

    fn rows(kind: &str) -> Vec<Value> {
        let rows: Vec<Value> = RECORD
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).expect("a row is JSON"))
            .filter(|row| row["kind"] == kind)
            .collect();
        assert!(!rows.is_empty(), "no row of kind {kind}");
        rows
    }

    /// The argument of a row: `None` where the original was called without one.
    fn argument(row: &Value) -> Option<&Value> {
        (row["absent"] == false).then(|| &row["input"])
    }

    /// The answer in the form of a row: its value, or the name of its error.
    fn answer<T: serde::Serialize>(result: Result<T, SharedError>) -> Value {
        match result {
            Ok(value) => json!({ "value": value }),
            Err(SharedError::Error { name, .. }) => json!({ "throws": name }),
            Err(error) => panic!("{error:?}"),
        }
    }

    fn expected(row: &Value) -> Value {
        match row.get("throws") {
            Some(name) => json!({ "throws": name }),
            None => json!({ "value": row["value"] }),
        }
    }

    #[test]
    fn names_and_defaults_are_those_of_the_original() {
        let constants = rows("constants");
        let row = constants.iter().find(|row| row["file"] == "bots/config.ts");
        assert_eq!(
            row.expect("the row of this file")["values"],
            json!({
                "BOTS_CONFIG_FILE": BOTS_CONFIG_FILE,
                "BOTS_LEGACY_CONFIG_FILE": BOTS_LEGACY_CONFIG_FILE,
                "BOTS_LEGACY_STATE_FILE": BOTS_LEGACY_STATE_FILE,
                "BOTS_V2_STATE_FILE": BOTS_V2_STATE_FILE,
                "BOTS_STATE_FILE": BOTS_STATE_FILE,
                "BOTS_LEGACY_MODEL_CACHE_FILE": BOTS_LEGACY_MODEL_CACHE_FILE,
                "BOTS_MODEL_CACHE_FILE": BOTS_MODEL_CACHE_FILE,
                "BOT_BIND_CODE_TTL_MS": BOT_BIND_CODE_TTL_MS,
            })
        );
        for row in rows("bots-default") {
            let value = match row["name"].as_str() {
                Some("config") => json!(create_default_bots_config()),
                Some("commands") => json!(create_default_bot_commands()),
                other => panic!("{other:?}"),
            };
            assert_eq!(value, row["value"]);
        }
    }

    #[test]
    fn credential_keys_are_those_of_the_original() {
        for row in rows("bots-key") {
            let id = row["id"].as_str().expect("an id");
            assert_eq!(build_bot_credential_key(id), row["credential"]);
            assert_eq!(build_bot_webhook_secret_key(id), row["webhook"]);
        }
    }

    #[test]
    fn reply_granularities_are_those_of_the_original() {
        for row in rows("bots-reply") {
            let provider: Option<BotProvider> =
                serde_json::from_value(row["provider"].clone()).expect("a provider");
            assert_eq!(
                json!(get_default_bot_reply_granularity(provider)),
                row["value"],
                "{provider:?}"
            );
        }
    }

    #[test]
    fn commands_are_read_as_by_the_original_and_held_as_its_readers_see_them() {
        // What the original keeps of the one input whose values are no booleans.
        let kept = json!({ "status": 0, "model": "yes", "mode": "" });
        let mut deviating = 0;
        for row in rows("bots-commands") {
            let mut expected = expected(&row);
            if row["input"] == kept {
                deviating += 1;
                for (name, value) in kept.as_object().expect("an object") {
                    assert_eq!(&row["value"][name], value, "the original keeps the value");
                    // The recorded deviation: `value !== false`.
                    expected["value"][name] = json!(true);
                }
            }
            assert_eq!(
                answer(normalize_bot_command_policy(argument(&row))),
                expected,
                "{row}"
            );
        }
        assert_eq!(deviating, 1);
    }

    #[test]
    fn current_options_are_read_as_by_the_original() {
        for row in rows("bots-current") {
            assert_eq!(
                answer(normalize_bot_current_options(argument(&row))),
                expected(&row),
                "{row}"
            );
        }
    }

    #[test]
    fn an_option_that_is_no_text_is_kept_for_the_schema_to_refuse() {
        let record = include_str!("../../../../lanes/t26/bots_options_probe.out");
        let mut refused = 0;
        for line in record.lines().skip(1) {
            let row: Value = serde_json::from_str(line).expect("a row is JSON");
            let kept = normalize_bot_current_options(Some(&row["input"])).expect("options");
            let kept = json!(kept);
            assert_eq!(kept, row["value"], "{line}");
            let keys: Vec<&String> = kept.as_object().expect("an object").keys().collect();
            assert_eq!(json!(keys), row["keys"], "{line}");
            let accepted = bot_current_options_schema().parse(&kept).is_ok();
            assert_eq!(accepted, row["schema_accepts"], "{line}");
            refused += usize::from(!accepted);
        }
        assert_eq!(refused, 23);
    }

    #[test]
    fn draft_options_are_read_as_by_the_original() {
        for row in rows("bots-draft") {
            let options: BotDraftOptions =
                serde_json::from_value(row["input"].clone()).expect("draft options");
            assert_eq!(json!(normalize_bot_draft_options(&options)), row["value"]);
        }
    }
}
