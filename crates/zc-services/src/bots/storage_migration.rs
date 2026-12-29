//! Port of `packages/services/src/bots/storageMigration.ts` (89 lines): the one import of the bots'
//! old files, called only while the file of version 3 does not exist. It is no reader of today's
//! options.
//!
//! IT READS NO FILE AND WRITES NONE: a parsed value goes in, a parsed value comes out. What
//! bots/repo.ts does with the files binds whoever ports it: the old files are never written there,
//! and the new one is written by the atomic write (fs/atomic_file_utils.rs) alone.
//!
//! RECORDED DEVIATION: THE LIST. The original leaves things out in silence; the port answers the
//! original's value and beside it an entry for each thing that was there and is not kept: a model
//! choice that is refused, and every member that the new options do not hold. An entry names the
//! place and the reason, NEVER THE VALUE: [`LeftOut`] is `Copy`, so no text of a user fits into it.
//! A bot is named by its place in the file's order and not by its id, and a member with a name that
//! is not known is [`BotOptionMember::Other`]. A null and a blank text hold nothing and are not
//! listed, except a `modelSelection` of null: it is refused by its schema and closes the old `model`
//! beside it.
//!
//! What is listed of a CONFIGURATION: a `modelSelection` that its schema refuses or whose built-in
//! provider is unknown; an old `model` for the same two reasons or because it names no provider or
//! no model; a `model` and a `thoughtLevel` beside a `modelSelection` (`Superseded`); and as
//! `NotKept` a `thoughtLevel` without a model or that is no text, `cli`, `provider`, an unknown
//! member, a `mode`, `sandboxMode` or `approvalPolicy` that JavaScript takes for false, and options
//! that are no object. Of a STATE's draft the same, and also every `sandboxMode`, every
//! `approvalPolicy`, a `mode` that is no text and a `provider` other than the agent's own, which is
//! always written; a draft that is no object stays as it is.
//!
//! [`ImportedBotFile`] has no Debug: it holds a user's bots with their tokens. No error names a
//! value.
//!
//! The ids of vendors that an old file can hold are plain data for the functions of zc-shared that
//! rename them; no host stands here and no account logic.
//!
//! The values are proven by the 156 `config` and the 156 `state` rows of
//! lanes/t26/bots_import_probe.out (the original's TypeScript under bun), which hold the cases of
//! botsStorageMigration.test.ts among them. The list is the port's own and has tests of its own.

use serde::Serialize;
use serde_json::{Map, Value};
use zc_json::number::is_js_whitespace;
use zc_json::stringify::js_entries;
use zc_schema::typed;
use zc_shared::bots::BotDraftOptions;
use zc_shared::custom_model_value::decode_custom_model_value;
use zc_shared::errors::SharedError;
use zc_shared::legacy_model_provider_identity::{
    migrate_legacy_model_provider_id, migrate_legacy_official_glm_model_id,
};
use zc_shared::model_selection::{ModelSelection, ModelSelectionOptions, model_selection_schema};
use zc_shared::zcode_agent_policy::ZCODE_AGENT_PROVIDER;

use super::config::{normalize_bot_current_options, normalize_bot_draft_options};

/// What an import answers.
pub struct ImportedBotFile {
    /// The file's value in the form of version 3; one that is no file of bots, as it was.
    pub value: Value,
    /// What the old file held and `value` does not.
    pub left_out: Vec<LeftOut>,
}

/// One thing that an import did not keep: its place and the reason, never its value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LeftOut {
    /// The bot's place in the old file, from 0, in the order in which JavaScript reads its bots.
    pub bot: usize,
    /// The member of the bot's options.
    pub member: BotOptionMember,
    /// Why it was not kept.
    pub reason: LeftOutReason,
}

/// A member of a bot's current or draft options.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BotOptionMember {
    /// The options themselves, which were no object.
    Options,
    /// `modelSelection`
    ModelSelection,
    /// `model`, the old form of the model choice.
    Model,
    /// `thoughtLevel`, the old form of the reasoning level.
    ThoughtLevel,
    /// `mode`
    Mode,
    /// `sandboxMode`
    SandboxMode,
    /// `approvalPolicy`
    ApprovalPolicy,
    /// `provider`
    Provider,
    /// `cli`
    Cli,
    /// A member whose name this program does not know.
    Other,
}

impl BotOptionMember {
    fn of(name: &str) -> Self {
        match name {
            "modelSelection" => Self::ModelSelection,
            "model" => Self::Model,
            "thoughtLevel" => Self::ThoughtLevel,
            "mode" => Self::Mode,
            "sandboxMode" => Self::SandboxMode,
            "approvalPolicy" => Self::ApprovalPolicy,
            "provider" => Self::Provider,
            "cli" => Self::Cli,
            _ => Self::Other,
        }
    }
}

/// Why a member was not kept.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LeftOutReason {
    /// The schema of a model selection refuses the choice.
    RefusedBySchema,
    /// The provider has a built-in id that no version of the program is known to have used.
    UnknownBuiltinProvider,
    /// The old `model` does not name both a provider and a model.
    NoProviderOrModel,
    /// A `modelSelection` stands beside it, so the old member is not read.
    Superseded,
    /// The new options hold no such member, or not this kind of value.
    NotKept,
}

/// The model choice of old options in its new form. A `modelSelection` that is there, whatever it
/// holds, forbids reading the old fields: an old `thoughtLevel` once replaced the level that was
/// saved after it. Only a named identity is taken over. No provider is guessed from a model's name,
/// and whether the choice can be used today is not asked: the import carries the intent alone.
fn migrate_selection(options: &Map<String, Value>) -> Result<ModelSelection, LeftOutReason> {
    if let Some(stored) = options.get("modelSelection") {
        let selection = model_selection_schema()
            .parse(stored)
            .ok()
            .and_then(|parsed| typed::from_value::<ModelSelection>(parsed).ok())
            .ok_or(LeftOutReason::RefusedBySchema)?;
        if !selection.provider_id.starts_with("builtin:") {
            return Ok(selection);
        }
        return Ok(ModelSelection {
            provider_id: migrate_legacy_model_provider_id(&selection.provider_id)
                .ok_or(LeftOutReason::UnknownBuiltinProvider)?,
            model_id: migrate_legacy_official_glm_model_id(
                &selection.provider_id,
                &selection.model_id,
            ),
            options: selection.options,
        });
    }
    let text = |name: &str| {
        let text = options.get(name).and_then(Value::as_str);
        text.unwrap_or_default().trim_matches(is_js_whitespace)
    };
    let value = text("model");
    let (custom_provider, custom_model) = match decode_custom_model_value(value) {
        Some(custom) => (Some(custom.provider_id), custom.model_name),
        None => (None, None),
    };
    // A custom value without a model takes the model behind a slash, as the original does.
    let split = value
        .split_once('/')
        .filter(|(provider, _)| !provider.is_empty());
    let old_provider = custom_provider.or_else(|| split.map(|(provider, _)| provider.to_string()));
    let model = custom_model.or_else(|| split.map(|(_, model)| model.to_string()));
    let (Some(old_provider), Some(model)) = (
        old_provider.filter(|provider| !provider.is_empty()),
        model.filter(|model| !model.is_empty()),
    ) else {
        return Err(LeftOutReason::NoProviderOrModel);
    };
    let level = text("thoughtLevel");
    Ok(ModelSelection {
        provider_id: migrate_legacy_model_provider_id(&old_provider)
            .ok_or(LeftOutReason::UnknownBuiltinProvider)?,
        model_id: migrate_legacy_official_glm_model_id(&old_provider, &model),
        options: (!level.is_empty()).then(|| ModelSelectionOptions {
            reasoning_level: Some(level.to_string()),
        }),
    })
}

/// The JSON of a value of this file; its error names no value.
fn to_json(value: &impl Serialize) -> Result<Value, SharedError> {
    serde_json::to_value(value).map_err(|_| SharedError::Error {
        name: "Error".to_string(),
        message: "The imported options of a bot could not be written as JSON".to_string(),
    })
}

/// Null or a blank text.
fn holds_nothing(value: &Value) -> bool {
    match value {
        Value::Null => true,
        Value::String(text) => text.trim_matches(is_js_whitespace).is_empty(),
        _ => false,
    }
}

/// Lists what `options` held and `kept` does not. `refusal` is the reason why there is no model
/// choice, where the import itself found one.
fn list_left_out(
    bot: usize,
    options: &Map<String, Value>,
    kept: &Value,
    refusal: Option<LeftOutReason>,
    left_out: &mut Vec<LeftOut>,
) {
    let selection = kept.get("modelSelection");
    // A choice that the import made and the last reading dropped was refused by the schema there.
    let refusal = refusal.unwrap_or(LeftOutReason::RefusedBySchema);
    let superseded = options.contains_key("modelSelection");
    for (name, value) in js_entries(options) {
        let member = BotOptionMember::of(name);
        let reason = match member {
            BotOptionMember::ModelSelection => selection.is_none().then_some(refusal),
            _ if holds_nothing(value) => None,
            BotOptionMember::Model | BotOptionMember::ThoughtLevel if superseded => {
                Some(LeftOutReason::Superseded)
            }
            BotOptionMember::Model => selection.is_none().then_some(refusal),
            BotOptionMember::ThoughtLevel => selection
                .and_then(|selection| selection.get("options"))
                .is_none()
                .then_some(LeftOutReason::NotKept),
            _ => (kept.get(name) != Some(value)).then_some(LeftOutReason::NotKept),
        };
        if let Some(reason) = reason {
            left_out.push(LeftOut {
                bot,
                member,
                reason,
            });
        }
    }
}

/// The file with its bots replaced, as version 3.
fn version_three(file: &Map<String, Value>, bots: Value) -> Value {
    let mut file = file.clone();
    file.insert("version".to_string(), Value::from(3));
    file.insert("bots".to_string(), bots);
    Value::Object(file)
}

/// Imports the value of an old configuration file.
pub fn import_legacy_bot_config(value: &Value) -> Result<ImportedBotFile, SharedError> {
    let mut left_out = Vec::new();
    let Some((file, Some(Value::Array(bots)))) =
        value.as_object().map(|file| (file, file.get("bots")))
    else {
        return Ok(ImportedBotFile {
            value: value.clone(),
            left_out,
        });
    };
    let mut imported = bots.clone();
    for (place, bot) in imported.iter_mut().enumerate() {
        let Value::Object(bot) = bot else { continue };
        let options = match bot.get("currentOptions") {
            Some(Value::Object(options)) => options.clone(),
            Some(other) if !holds_nothing(other) => {
                left_out.push(LeftOut {
                    bot: place,
                    member: BotOptionMember::Options,
                    reason: LeftOutReason::NotKept,
                });
                Map::new()
            }
            _ => Map::new(),
        };
        let choice = migrate_selection(&options);
        let mut handed = options.clone();
        handed.remove("modelSelection");
        if let Ok(selection) = &choice {
            handed.insert("modelSelection".to_string(), to_json(selection)?);
        }
        let kept = normalize_bot_current_options(Some(&Value::Object(handed)))?;
        list_left_out(place, &options, &kept, choice.err(), &mut left_out);
        bot.insert("currentOptions".to_string(), kept);
    }
    Ok(ImportedBotFile {
        value: version_three(file, Value::Array(imported)),
        left_out,
    })
}

/// Imports the value of an old state file.
pub fn import_legacy_bot_state(value: &Value) -> Result<ImportedBotFile, SharedError> {
    let mut left_out = Vec::new();
    let Some((file, Some(Value::Object(bots)))) =
        value.as_object().map(|file| (file, file.get("bots")))
    else {
        return Ok(ImportedBotFile {
            value: value.clone(),
            left_out,
        });
    };
    let mut imported = Map::new();
    for (place, (id, state)) in js_entries(bots).into_iter().enumerate() {
        let mut state = state.clone();
        if let Some(Value::Object(options)) = state.get("draftOptions").cloned() {
            let choice = migrate_selection(&options);
            let kept = to_json(&normalize_bot_draft_options(&BotDraftOptions {
                provider: ZCODE_AGENT_PROVIDER,
                model_selection: choice.as_ref().ok().cloned(),
                mode: options
                    .get("mode")
                    .and_then(Value::as_str)
                    .map(str::to_string),
            }))?;
            list_left_out(place, &options, &kept, choice.err(), &mut left_out);
            state["draftOptions"] = kept;
        }
        imported.insert(id.clone(), state);
    }
    Ok(ImportedBotFile {
        value: version_three(file, Value::Object(imported)),
        left_out,
    })
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use zc_json::stringify::to_string;

    use super::*;

    const RECORD: &str = include_str!("../../../../lanes/t26/bots_import_probe.out");

    type Import = fn(&Value) -> Result<ImportedBotFile, SharedError>;

    /// Compares every row of `kind`, its key order too, and names the rows that differ.
    fn check_rows(kind: &str, import: Import) {
        let mut seen = 0;
        let mut wrong = Vec::new();
        for (line, text) in RECORD.lines().enumerate() {
            let row: Value = serde_json::from_str(text).expect("a row is JSON");
            if row["kind"] != kind {
                continue;
            }
            seen += 1;
            let same = |input: &Value, expected: &Value| {
                import(input).is_ok_and(|got| to_string(&got.value) == to_string(expected))
            };
            if !same(&row["input"], &row["output"]) || !same(&row["output"], &row["again"]) {
                wrong.push(line + 1);
            }
        }
        assert_eq!(seen, 156, "rows of {kind}");
        assert!(wrong.is_empty(), "{kind}: lines {wrong:?} of the record");
    }

    #[test]
    fn an_old_configuration_becomes_the_originals_value() {
        check_rows("config", import_legacy_bot_config);
    }

    #[test]
    fn an_old_state_becomes_the_originals_value() {
        check_rows("state", import_legacy_bot_state);
    }

    fn config_list(options: Value) -> Vec<(BotOptionMember, LeftOutReason)> {
        let file = json!({ "bots": [{ "currentOptions": options }] });
        list(import_legacy_bot_config(&file))
    }

    fn state_list(options: Value) -> Vec<(BotOptionMember, LeftOutReason)> {
        let file = json!({ "bots": { "b": { "draftOptions": options } } });
        list(import_legacy_bot_state(&file))
    }

    fn list(
        imported: Result<ImportedBotFile, SharedError>,
    ) -> Vec<(BotOptionMember, LeftOutReason)> {
        let left_out = imported.expect("the import answers").left_out;
        assert!(left_out.iter().all(|entry| entry.bot == 0));
        left_out
            .iter()
            .map(|entry| (entry.member, entry.reason))
            .collect()
    }

    #[test]
    fn a_model_choice_that_is_lost_is_listed_with_its_reason() {
        use BotOptionMember::{Model, ModelSelection, ThoughtLevel};
        use LeftOutReason::{
            NoProviderOrModel, NotKept, RefusedBySchema, Superseded, UnknownBuiltinProvider,
        };
        let cases = [
            (
                "a refused selection",
                json!({ "modelSelection": { "providerId": "p" } }),
                vec![(ModelSelection, RefusedBySchema)],
            ),
            (
                "a selection of null closes the old members",
                json!({ "modelSelection": null, "model": "a/b", "thoughtLevel": "high" }),
                vec![
                    (ModelSelection, RefusedBySchema),
                    (Model, Superseded),
                    (ThoughtLevel, Superseded),
                ],
            ),
            (
                "a selection with an unknown built-in provider",
                json!({ "modelSelection": { "providerId": "builtin:unknown", "modelId": "m" } }),
                vec![(ModelSelection, UnknownBuiltinProvider)],
            ),
            (
                "an old model with an unknown built-in provider",
                json!({ "model": "builtin:unknown/m" }),
                vec![(Model, UnknownBuiltinProvider)],
            ),
            (
                "a bare model name takes its level with it",
                json!({ "model": "m", "thoughtLevel": "high" }),
                vec![(Model, NoProviderOrModel), (ThoughtLevel, NotKept)],
            ),
            (
                "an old model that is no text",
                json!({ "model": 5 }),
                vec![(Model, NoProviderOrModel)],
            ),
            (
                "an old model with a blank provider, which the schema refuses at the end",
                json!({ "model": "custom:%20:m" }),
                vec![(Model, RefusedBySchema)],
            ),
            (
                "a level that is no text",
                json!({ "model": "a/b", "thoughtLevel": 3 }),
                vec![(ThoughtLevel, NotKept)],
            ),
            (
                "a choice that is kept whole",
                json!({ "model": "a/b", "thoughtLevel": "high" }),
                vec![],
            ),
            (
                "members that hold nothing",
                json!({ "model": " ", "thoughtLevel": null }),
                vec![],
            ),
        ];
        for (name, options, expected) in cases {
            assert_eq!(config_list(options.clone()), expected, "config: {name}");
            assert_eq!(state_list(options), expected, "state: {name}");
        }
    }

    #[test]
    fn every_other_member_that_is_not_kept_is_listed() {
        use BotOptionMember::{ApprovalPolicy, Cli, Mode, Options, Other, Provider, SandboxMode};
        use LeftOutReason::NotKept;
        let all = json!({
            "provider": "claude", "mode": "plan", "sandboxMode": "s", "approvalPolicy": "a",
            "cli": "x", "unknown": 4,
        });
        assert_eq!(
            config_list(all.clone()),
            [(Provider, NotKept), (Cli, NotKept), (Other, NotKept)]
        );
        assert_eq!(
            state_list(all),
            [
                (Provider, NotKept),
                (SandboxMode, NotKept),
                (ApprovalPolicy, NotKept),
                (Cli, NotKept),
                (Other, NotKept),
            ]
        );
        // The agent's own provider is written again; a mode is kept where the original keeps it.
        assert_eq!(state_list(json!({ "provider": "glm" })), []);
        assert_eq!(config_list(json!({ "mode": 5 })), []);
        assert_eq!(state_list(json!({ "mode": 5 })), [(Mode, NotKept)]);
        assert_eq!(config_list(json!({ "mode": false })), [(Mode, NotKept)]);
        // Options that are no object: replaced in a configuration, untouched in a state.
        assert_eq!(config_list(json!("text")), [(Options, NotKept)]);
        assert_eq!(config_list(Value::Null), []);
        assert_eq!(state_list(json!("text")), []);
    }

    #[test]
    fn an_entry_names_its_bot_by_the_place_in_javascripts_order() {
        let places = |imported: Result<ImportedBotFile, SharedError>| {
            let left_out = imported.expect("the import answers").left_out;
            left_out.iter().map(|entry| entry.bot).collect::<Vec<_>>()
        };
        let config = json!({ "bots": [5, {}, { "currentOptions": { "cli": "x" } }] });
        assert_eq!(places(import_legacy_bot_config(&config)), [2]);
        // "7" is read before "z", so the bot "z" is the second one.
        let state = json!({ "bots": { "z": { "draftOptions": { "cli": "x" } }, "7": {} } });
        assert_eq!(places(import_legacy_bot_state(&state)), [1]);
    }

    #[test]
    fn no_text_of_an_old_file_reaches_an_entry() {
        const MARK: &str = "marked-text";
        let options = json!({
            "modelSelection": { "providerId": "", "modelId": MARK, "key": MARK },
            "model": MARK, "thoughtLevel": MARK, "mode": MARK, "sandboxMode": MARK,
            "approvalPolicy": MARK, "provider": MARK, "cli": MARK, MARK: MARK,
        });
        let config = json!({ "bots": [
            { "id": MARK, "token": MARK, "currentOptions": options.clone() },
            { "token": MARK, "currentOptions": MARK },
        ] });
        let state = json!({ "bots": { MARK: { "botId": MARK, "draftOptions": options } } });
        for (name, imported, count) in [
            ("config", import_legacy_bot_config(&config), 7),
            ("state", import_legacy_bot_state(&state), 8),
        ] {
            // An error would be one of zc-shared; that it says no value is asked for as well.
            match imported {
                Ok(imported) => {
                    assert_eq!(imported.left_out.len(), count, "{name}: entries");
                    let texts = format!("{:?}", imported.left_out);
                    assert!(!texts.contains(MARK), "{name}: an entry holds a text");
                }
                Err(error) => {
                    let said = error.to_string().contains(MARK);
                    assert!(!said, "{name}: the error holds a text");
                    panic!("{name}: the import failed");
                }
            }
        }
    }
}
