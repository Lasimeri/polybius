//! Port of `apps/zcode-cli/packages/adapters/src/storage/session-store/migrations/0020-provider-model-selection.ts`:
//! the SQL of migration `0020_provider_model_selection`.
//!
//! A frozen data migration only generates SQL; the checksum covers the final SQL, and it never
//! calls the mutable account registry. Old objects are neither deleted nor overwritten:
//! historical message sources only change structure, and only the current session selection
//! uses the existing identity mapping. The generator functions are the TypeScript template
//! functions, character for character, so the produced text (and its checksum) is identical.

use std::sync::LazyLock;

fn value(path: &str) -> String {
    format!("json_extract(data, '$.{path}')")
}

fn text(expression: &str) -> String {
    format!("(typeof({expression}) = 'text' and length(trim({expression})) > 0)")
}

fn selection(provider: &str, model: &str, level: &str, label: Option<&str>) -> String {
    let label = label.unwrap_or("NULL");
    let provider_text = text(provider);
    let model_text = text(model);
    let level_text = text(level);
    format!(
        r#"case when {provider_text} and {model_text} then
    json_patch(
      json_patch(json_object('providerId', {provider}, 'modelId', {model}),
        case when {level_text} then json_object('options', json_object('reasoningLevel', {level})) else '{{}}' end),
      case when typeof({label}) = 'text' then json_object('label', {label}) else '{{}}' end)
    else NULL end"#
    )
}

fn migrated_provider(input: &str) -> String {
    let provider = format!("trim({input})");
    // Checked against the settled migrateLegacyModelProviderId; must not be rewritten for the
    // current connection.
    format!(
        r#"case {provider}
    when 'builtin:bigmodel' then 'bigmodel-api'
    when 'builtin:zai' then 'zai-api'
    when 'builtin:bigmodel-start-plan' then 'account:bigmodel-start-plan'
    when 'builtin:zai-start-plan' then 'account:zai-start-plan'
    when 'builtin:bigmodel-coding-plan' then 'account:bigmodel-individual-coding-plan'
    when 'builtin:zai-coding-plan' then 'account:zai-individual-coding-plan'
    else case when substr({provider}, 1, 8) = 'builtin:' then NULL else {provider} end end"#
    )
}

fn legacy_user_selection() -> String {
    selection(
        &value("model.providerID"),
        &value("model.modelID"),
        &value("model.variant"),
        None,
    )
}

fn legacy_assistant_selection() -> String {
    selection(
        &value("providerID"),
        &value("modelID"),
        &value("variant"),
        None,
    )
}

fn entry_selection() -> String {
    selection(
        &migrated_provider(&value("providerId")),
        &format!("trim({})", value("modelId")),
        &format!("trim({})", value("thoughtLevel")),
        None,
    )
}

fn message_candidate() -> String {
    let role = value("role");
    let model_selection_provider = value("modelSelection.providerId");
    let model_selection = selection(
        &value("modelSelection.providerId"),
        &value("modelSelection.modelId"),
        &value("modelSelection.options.reasoningLevel"),
        None,
    );
    let legacy_user = legacy_user_selection();
    let provider_id = value("providerId");
    let current = selection(
        &value("providerId"),
        &value("modelId"),
        &value("reasoningLevel"),
        None,
    );
    let legacy_assistant = legacy_assistant_selection();
    format!(
        r#"case
  when {role} = 'user' then
    case when json_type(data, '$.modelSelection') is not null
      then case when substr({model_selection_provider}, 1, 8) = 'builtin:'
        then {model_selection}
        else NULL end
      else {legacy_user} end
  else case when json_type(data, '$.providerId') is not null or json_type(data, '$.modelId') is not null or json_type(data, '$.reasoningLevel') is not null
    then case when substr({provider_id}, 1, 8) = 'builtin:'
      then {current} else NULL end
    else {legacy_assistant} end end"#
    )
}

fn migrate_part_member(source: &str, target: &str) -> String {
    let converted = selection(
        &value(&format!("{source}.providerID")),
        &value(&format!("{source}.modelID")),
        &value(&format!("{source}.variant")),
        Some(&value(&format!("{source}.label"))),
    );
    let type_ = value("type");
    let timeline_type = value("timelineType");
    format!(
        r#"update part set data = json_set(data, '$.{target}', json({converted}))
    where json_valid(data) and json_type(data) = 'object'
      and (({type_} = 'timeline' and {timeline_type} = 'model_change' and '{source}' in ('fromModel','toModel'))
        or ({type_} = 'subtask' and '{source}' = 'model'))
      and json_type(data, '$.{source}') = 'object'
      and (json_type(data, '$.{source}.providerID') is not null or json_type(data, '$.{source}.modelID') is not null);"#
    )
}

/// The SQL of migration `0020_provider_model_selection`.
pub static PROVIDER_MODEL_SELECTION_MIGRATION_SQL: LazyLock<String> = LazyLock::new(|| {
    let role = value("role");
    let message_candidate = message_candidate();
    let normalized = selection(
        &migrated_provider("json_extract(candidate, '$.providerId')"),
        "trim(json_extract(candidate, '$.modelId'))",
        "trim(json_extract(candidate, '$.options.reasoningLevel'))",
        None,
    );
    let entry_selection = entry_selection();
    let provider_id_text = text(&value("providerId"));
    let model_id_text = text(&value("modelId"));
    let legacy_user = legacy_user_selection();
    let provider_upper = value("providerID");
    let model_upper = value("modelID");
    let variant_text = text(&value("variant"));
    let variant = value("variant");
    let provider_upper_text = text(&value("providerID"));
    let model_upper_text = text(&value("modelID"));
    let from_model = migrate_part_member("fromModel", "fromModelSelection");
    let to_model = migrate_part_member("toModel", "toModelSelection");
    let model = migrate_part_member("model", "modelSelection");
    format!(
        r#"
  -- 无 entry 时沿用既有最后一个明确消息来源规则；不能越过损坏/明确空选择找更早的值。
  with ranked as (
    select message.*, row_number() over (
      partition by session_id order by sequence desc, time_created desc, rowid desc
    ) as rank
    from message
    where json_valid(data) and json_type(data) = 'object'
      and (({role} = 'user' and (json_type(data, '$.model') is not null or json_type(data, '$.modelSelection') is not null))
        or ({role} = 'assistant' and (json_type(data, '$.providerID') is not null or json_type(data, '$.modelID') is not null
          or json_type(data, '$.providerId') is not null or json_type(data, '$.modelId') is not null or json_type(data, '$.reasoningLevel') is not null)))
      and not exists (select 1 from session_entry e where e.session_id = message.session_id and e.type = 'runtime/model_selection')
  ), candidates as (
    select *, {message_candidate} as candidate from ranked where rank = 1
  ), migrated as (
    select *, {normalized} as normalized from candidates
  )
  insert into session_entry(id, session_id, type, time_created, time_updated, data)
    select session_id || ':runtime-model-selection', session_id, 'runtime/model_selection', time_created, time_updated,
      json_object('modelSelection', json(normalized))
    from migrated where normalized is not null
    on conflict(id) do nothing;

  update session_entry set data = json_set(data, '$.modelSelection', json({entry_selection}))
    where type = 'runtime/model_selection' and json_valid(data) and json_type(data) = 'object'
      and {provider_id_text} and {model_id_text} and {entry_selection} is not null;

  -- 已发布 User 消息也可能含 modelSelection；它本身不是可覆盖的未发布新目标字段。
  update message set data = json_set(data, '$.modelSelection', json({legacy_user}))
    where json_valid(data) and json_type(data) = 'object' and {role} = 'user'
      and json_type(data, '$.modelSelection') is null and json_type(data, '$.model') = 'object';

  update message set data = json_patch(data, json_patch(
      json_object('providerId', {provider_upper}, 'modelId', {model_upper}),
      case when {variant_text} then json_object('reasoningLevel', {variant}) else '{{}}' end))
    where json_valid(data) and json_type(data) = 'object' and {role} = 'assistant'
      and {provider_upper_text} and {model_upper_text};

  {from_model}
  {to_model}
  {model}
"#
    )
});

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checksum_matches_the_reference_database() {
        // `select checksum from schema_migration where id = '0020_provider_model_selection'` of
        // the database the TypeScript program created.
        let digest = ring::digest::digest(
            &ring::digest::SHA256,
            PROVIDER_MODEL_SELECTION_MIGRATION_SQL.trim().as_bytes(),
        );
        assert_eq!(
            zc_libs::codec::hex_encode(digest.as_ref()),
            "681180b4fcb497e13289b6970021678f24c975efdf3538777541105c5b2b444e"
        );
    }
}
