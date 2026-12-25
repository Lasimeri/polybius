//! Port of `apps/zcode-cli/packages/core/src/session-context/read-session-context.ts`: the
//! material of a saved session (its cleaned transcript, the transcript's chunks, the selections
//! for a query), what ReadSessionContext returns when a session is not found, the model content
//! of its outputs, and its budgets; the re-exports of the reference helpers.
//!
//! Lengths, cuts and search terms are UTF-16 units, as the original's. The rows of
//! [`build_session_context_material`] are lanes/t23/session_context_material_probe.out, recorded
//! under node 26.15.0; 24.14.0 is not measured.
//!
//! Differences: where the original throws for a creation time outside a `Date`'s range, the port
//! answers `Err` with the same text; a surrogate that a cut leaves alone is U+FFFD here.
//!
//! Still open: nothing calls [`build_session_context_material`]. Its caller in the original is the
//! handler of ReadSessionContext, whose port (`tool::handlers::read_session_context`) stops, by
//! its own header, at a session the store has.

use zc_contracts::interfaces::session_store_port::{MessageWithParts, SessionInfo};
use zc_contracts::tools::read_session_context::{
    ReadSessionContextOutput, ReadSessionContextReference, ReadSessionContextSource,
    ReadSessionContextStatus, ReadSessionContextStrategy,
};

pub use super::references::{
    build_referenced_session_context_reminder_body, extract_session_references,
};

const DEFAULT_OUTPUT_CHAR_BUDGET: i64 = 24_000;
const MAX_OUTPUT_CHAR_BUDGET: i64 = 48_000;
const MAX_LITE_INPUT_CHARS: usize = 80_000;
const MAX_LITE_CHUNKS: usize = 5;

/// What a saved session gives for a query (`SessionContextMaterial`).
#[derive(Debug, Clone, PartialEq)]
pub struct SessionContextMaterial {
    /// The whole cleaned transcript.
    pub all_content: String,
    /// Its length in UTF-16 units.
    pub all_content_chars: usize,
    /// The transcript in chunks.
    pub chunks: Vec<TranscriptChunk>,
    /// The selected messages' transcript, within the budget.
    pub local_content: String,
    /// The active messages.
    pub message_count: usize,
    /// The messages with readable content.
    pub readable_message_count: usize,
    /// The selected messages.
    pub references: Vec<ReadSessionContextReference>,
    /// The chunks for the lite model.
    pub selected_chunks: Vec<TranscriptChunk>,
    /// How many messages were selected.
    pub selected_message_count: usize,
    /// Whether the local content leaves something out.
    pub truncated: bool,
}

/// A run of messages of the transcript (`TranscriptChunk`).
#[derive(Debug, Clone, PartialEq)]
pub struct TranscriptChunk {
    /// The chunk's place.
    pub index: usize,
    /// The place of its first message.
    pub start_message_index: usize,
    /// The place of its last message.
    pub end_message_index: usize,
    /// How many messages it holds.
    pub message_count: usize,
    /// The text.
    pub content: String,
    /// The text the query is searched in.
    pub search_text: String,
    /// The sum of its messages' scores.
    pub score: f64,
    /// Its messages.
    pub references: Vec<ReadSessionContextReference>,
}

/// The input of [`build_session_context_material`].
#[derive(Debug, Clone, Copy)]
pub struct SessionContextMaterialInput<'a> {
    /// The session's stored messages.
    pub messages: &'a [MessageWithParts],
    /// The query.
    pub query: &'a str,
    /// The session.
    pub session: &'a SessionInfo,
    /// The strategy.
    pub strategy: ReadSessionContextStrategy,
    /// The budget of the local content in UTF-16 units; it may be a fraction or not finite.
    pub output_char_budget: Option<f64>,
}

mod material {
    //! The steps of [`build_session_context_material`](super::build_session_context_material).

    use std::collections::BTreeMap;
    use std::sync::OnceLock;

    use zc_contracts::interfaces::session_store_port::{
        MessageInfo, MessageVisibility, MessageWithParts, SessionInfo,
    };
    use zc_contracts::tools::read_session_context::{
        ReadSessionContextReference, ReadSessionContextRole, ReadSessionContextStrategy,
    };
    use zc_regex::JsRegex;

    use super::super::parts::{dedupe_parts, format_part_for_context};
    use super::super::utils::truncate_text;
    use super::{MAX_LITE_CHUNKS, TranscriptChunk};

    const MAX_CHUNK_CHARS: usize = 28_000;
    const SEPARATOR: &str = "\n\n---\n\n";

    /// `MessageSnippet`: what a message contributes, with its length in UTF-16 units.
    #[derive(Clone)]
    pub(super) struct MessageSnippet {
        index: usize,
        content: String,
        content_units: usize,
        search_text: String,
        score: f64,
        pub(super) reference: ReadSessionContextReference,
    }

    fn js_trim(text: &str) -> &str {
        text.trim_matches(zc_json::number::is_js_whitespace)
    }

    fn units(text: &str) -> Vec<u16> {
        text.encode_utf16().collect()
    }

    /// `text.length`.
    pub(super) fn js_len(text: &str) -> usize {
        text.encode_utf16().count()
    }

    /// `text.indexOf(term, from)` over UTF-16 units; `term` is not empty.
    fn index_of(text: &[u16], term: &[u16], from: usize) -> Option<usize> {
        text[from..]
            .windows(term.len())
            .position(|window| window == term)
            .map(|at| from + at)
    }

    /// `formatMessageSnippet(message, index)`; the error is the original's `RangeError`.
    pub(super) fn format_message_snippet(
        message: MessageWithParts,
        index: usize,
    ) -> Result<Option<MessageSnippet>, String> {
        let role = match &message.info {
            MessageInfo::User(info) if info.visibility == Some(MessageVisibility::ModelOnly) => {
                return Ok(None);
            }
            MessageInfo::User(_) => ReadSessionContextRole::User,
            MessageInfo::Assistant(_) => ReadSessionContextRole::Assistant,
        };
        let part_texts: Vec<String> = dedupe_parts(message.parts)
            .iter()
            .filter_map(format_part_for_context)
            .filter(|text| !js_trim(text).is_empty())
            .collect();
        if part_texts.is_empty() {
            return Ok(None);
        }
        let (id, role_name) = (message.info.id(), message.info.role());
        let body = part_texts.join("\n\n");
        let created = zc_json::date::to_iso_checked(message.info.created())
            .ok_or_else(|| "Invalid time value".to_string())?;
        let content = format!(
            "[{}] {role_name} {id}\ncreated: {created}\n{body}",
            index + 1
        );
        Ok(Some(MessageSnippet {
            index,
            content_units: js_len(&content),
            content,
            search_text: format!("{role_name}\n{body}").to_lowercase(),
            score: 0.0,
            reference: ReadSessionContextReference {
                message_id: id.to_string(),
                part_id: None,
                index: Some(index as i64),
                role: Some(role),
                reason: None,
            },
        }))
    }

    /// `scoreSnippets(snippets, query)`.
    pub(super) fn score_snippets(snippets: &mut [MessageSnippet], query: &str) {
        let terms = tokenize_query(query);
        let normalized_query = units(&js_trim(query).to_lowercase());
        for snippet in snippets {
            let search_text = units(&snippet.search_text);
            snippet.score = f64::from(score_search_text(&search_text, &normalized_query, &terms))
                + snippet.index as f64 / 10_000.0;
        }
    }

    /// `tokenizeQuery(query)`: the terms as UTF-16 units, because the pairs of a Han run may cut
    /// a character above U+FFFF into its halves.
    fn tokenize_query(query: &str) -> Vec<Vec<u16>> {
        static PATTERN: OnceLock<JsRegex> = OnceLock::new();
        let pattern = PATTERN.get_or_init(|| {
            JsRegex::new(r"[a-z0-9_./-]+|[\p{Script=Han}]+", "u")
                .expect("the original's pattern is a valid regular expression")
        });
        let mut terms: Vec<Vec<u16>> = Vec::new();
        let mut add = |term: &[u16]| {
            if !terms.iter().any(|known| known == term) {
                terms.push(term.to_vec());
            }
        };
        for found in pattern.find_iter(&query.to_lowercase()) {
            let run = units(found.as_str());
            if run.len() < 2 {
                continue;
            }
            add(&run);
            // A match is either all ASCII or all Han script.
            if !found.as_str().is_ascii() && run.len() > 2 {
                run.windows(2).for_each(&mut add);
            }
        }
        terms
    }

    /// `scoreSearchText(searchText, normalizedQuery, terms)`.
    fn score_search_text(text: &[u16], normalized_query: &[u16], terms: &[Vec<u16>]) -> u32 {
        let mut score = 0;
        if !normalized_query.is_empty() && index_of(text, normalized_query, 0).is_some() {
            score += 20;
        }
        for term in terms {
            let count = count_occurrences(text, term);
            if count > 0 {
                score += 3 + count.min(5);
            }
        }
        score
    }

    /// `countOccurrences(text, term)`: occurrences that do not overlap.
    fn count_occurrences(text: &[u16], term: &[u16]) -> u32 {
        let mut count = 0;
        let mut offset = 0;
        while let Some(found) = index_of(text, term, offset) {
            count += 1;
            offset = found + term.len();
        }
        count
    }

    /// `selectSnippets(snippets, strategy, budgetChars)`.
    pub(super) fn select_snippets(
        snippets: &[MessageSnippet],
        strategy: ReadSessionContextStrategy,
        budget_chars: usize,
    ) -> Vec<MessageSnippet> {
        if strategy == ReadSessionContextStrategy::Handoff {
            return select_tail_within_budget(snippets, budget_chars);
        }
        let mut ranked: Vec<&MessageSnippet> =
            snippets.iter().filter(|one| one.score >= 3.0).collect();
        if ranked.is_empty() {
            ranked = snippets[snippets.len().saturating_sub(12)..]
                .iter()
                .collect();
        }
        ranked.sort_by(|a, b| b.score.total_cmp(&a.score).then(b.index.cmp(&a.index)));
        let mut selected = Vec::new();
        let mut used_chars = 0;
        for snippet in ranked {
            // Looked at after the message that passes the budget was taken, as in the original.
            if used_chars > budget_chars {
                break;
            }
            used_chars += snippet.content_units;
            selected.push(snippet.clone());
        }
        selected.sort_by_key(|one| one.index);
        selected
    }

    /// `selectTailWithinBudget(snippets, budgetChars)`: the last message always.
    fn select_tail_within_budget(
        snippets: &[MessageSnippet],
        budget_chars: usize,
    ) -> Vec<MessageSnippet> {
        let mut selected: Vec<MessageSnippet> = Vec::new();
        let mut used_chars = 0;
        for snippet in snippets.iter().rev() {
            if !selected.is_empty() && used_chars + snippet.content_units > budget_chars {
                break;
            }
            used_chars += snippet.content_units;
            selected.push(snippet.clone());
        }
        selected.reverse();
        selected
    }

    /// `buildTranscriptChunks(snippets)`; the separators do not count.
    pub(super) fn build_transcript_chunks(snippets: &[MessageSnippet]) -> Vec<TranscriptChunk> {
        let mut chunks = Vec::new();
        let mut start = 0;
        let mut current_chars = 0;
        for (at, snippet) in snippets.iter().enumerate() {
            if at > start && current_chars + snippet.content_units > MAX_CHUNK_CHARS {
                chunks.push(create_chunk(chunks.len(), &snippets[start..at]));
                start = at;
                current_chars = 0;
            }
            current_chars += snippet.content_units;
        }
        if start < snippets.len() {
            chunks.push(create_chunk(chunks.len(), &snippets[start..]));
        }
        chunks
    }

    /// `createChunk(index, snippets)`; `snippets` is not empty.
    fn create_chunk(index: usize, snippets: &[MessageSnippet]) -> TranscriptChunk {
        fn joined<'a>(texts: impl Iterator<Item = &'a str>, separator: &str) -> String {
            texts.collect::<Vec<_>>().join(separator)
        }
        TranscriptChunk {
            index,
            start_message_index: snippets[0].index,
            end_message_index: snippets[snippets.len() - 1].index,
            message_count: snippets.len(),
            content: joined(snippets.iter().map(|one| one.content.as_str()), SEPARATOR),
            search_text: joined(snippets.iter().map(|one| one.search_text.as_str()), "\n"),
            score: snippets.iter().fold(0.0, |sum, one| sum + one.score),
            references: snippets.iter().map(|one| one.reference.clone()).collect(),
        }
    }

    /// `selectChunks(chunks, strategy)`: the four best and always the last one.
    pub(super) fn select_chunks(
        chunks: &[TranscriptChunk],
        strategy: ReadSessionContextStrategy,
    ) -> Vec<TranscriptChunk> {
        if chunks.len() <= MAX_LITE_CHUNKS {
            return chunks.to_vec();
        }
        if strategy == ReadSessionContextStrategy::Handoff {
            return chunks[chunks.len() - MAX_LITE_CHUNKS..].to_vec();
        }
        let mut by_score: Vec<&TranscriptChunk> = chunks.iter().collect();
        by_score.sort_by(|a, b| b.score.total_cmp(&a.score).then(b.index.cmp(&a.index)));
        let selected: BTreeMap<usize, &TranscriptChunk> = by_score
            .into_iter()
            .take(MAX_LITE_CHUNKS - 1)
            .chain(chunks.last())
            .map(|chunk| (chunk.index, chunk))
            .collect();
        selected.into_values().cloned().collect()
    }

    /// `formatSessionTranscript(session, snippets, options)`; no budget is the original's
    /// `Number.POSITIVE_INFINITY`.
    pub(super) fn format_session_transcript(
        session: &SessionInfo,
        snippets: &[MessageSnippet],
        budget_chars: Option<usize>,
        heading: &str,
        query: &str,
        strategy: ReadSessionContextStrategy,
    ) -> String {
        let path = session
            .path
            .as_ref()
            .filter(|path| !path.is_empty())
            .map(|path| format!("Path: {path}\n"))
            .unwrap_or_default();
        let strategy = match strategy {
            ReadSessionContextStrategy::Relevant => "relevant",
            ReadSessionContextStrategy::Handoff => "handoff",
            ReadSessionContextStrategy::Topic => "topic",
        };
        let mut transcript = format!(
            "# {heading}\nSession: {} ({})\nDirectory: {}\n{path}Strategy: {strategy}\nQuery: {query}\n",
            session.title, session.id, session.directory
        );
        if snippets.is_empty() {
            transcript.push_str("No readable transcript content was found in the target session.");
            return transcript;
        }
        let mut remaining = budget_chars.map(|budget| budget.saturating_sub(js_len(&transcript)));
        for (at, snippet) in snippets.iter().enumerate() {
            let separator = if at > 0 { SEPARATOR } else { "" };
            let next = format!("{separator}{}", snippet.content);
            if let Some(left) = &mut remaining {
                let next_chars = js_len(&next);
                if next_chars > *left {
                    if *left > 200 {
                        transcript.push_str(&truncate_text(&next, *left));
                    }
                    break;
                }
                *left -= next_chars;
            }
            transcript.push_str(&next);
        }
        transcript
    }

    /// `localHeading(strategy)`.
    pub(super) fn local_heading(strategy: ReadSessionContextStrategy) -> &'static str {
        match strategy {
            ReadSessionContextStrategy::Handoff => "Recent session handoff context",
            _ => "Relevant session context",
        }
    }
}

/// `buildSessionContextMaterial(input)`. `Err` where the original throws: a message with readable
/// content whose creation time is outside a `Date`'s range.
pub fn build_session_context_material(
    input: &SessionContextMaterialInput<'_>,
) -> Result<SessionContextMaterial, String> {
    let output_char_budget = clamp_output_char_budget(input.output_char_budget) as usize;
    let active_messages = crate::agent::session_history_hydrator::active_session_messages(
        input.messages,
        &Default::default(),
    );
    let message_count = active_messages.len();
    let mut snippets = Vec::new();
    for (index, message) in active_messages.into_iter().enumerate() {
        snippets.extend(material::format_message_snippet(message, index)?);
    }
    material::score_snippets(&mut snippets, input.query);
    let transcript = |snippets: &[material::MessageSnippet], budget, heading| {
        material::format_session_transcript(
            input.session,
            snippets,
            budget,
            heading,
            input.query,
            input.strategy,
        )
    };
    let all_content = transcript(&snippets, None, "Cleaned transcript");
    let all_content_chars = material::js_len(&all_content);
    let chunks = material::build_transcript_chunks(&snippets);
    let selected_chunks = material::select_chunks(&chunks, input.strategy);
    let selected = material::select_snippets(&snippets, input.strategy, output_char_budget);
    let local_content = transcript(
        &selected,
        Some(output_char_budget),
        material::local_heading(input.strategy),
    );
    Ok(SessionContextMaterial {
        truncated: selected.len() < snippets.len()
            || all_content_chars > material::js_len(&local_content)
            || all_content_chars > output_char_budget,
        all_content,
        all_content_chars,
        chunks,
        local_content,
        message_count,
        readable_message_count: snippets.len(),
        selected_message_count: selected.len(),
        references: selected.into_iter().map(|one| one.reference).collect(),
        selected_chunks,
    })
}

/// `clampOutputCharBudget(value)`: 24000 without a finite value, else its whole part within
/// 4000..48000.
fn clamp_output_char_budget(value: Option<f64>) -> i64 {
    match value {
        Some(value) if value.is_finite() => {
            value.floor().clamp(4000.0, MAX_OUTPUT_CHAR_BUDGET as f64) as i64
        }
        _ => DEFAULT_OUTPUT_CHAR_BUDGET,
    }
}

/// What the model reads of an output: the not-found sentence, the failure with its error and
/// content, or the source line with the title, the truncation and paging notes, then the
/// content (empty lines dropped, as `filter(Boolean)` drops them).
pub fn format_read_session_context_model_content(output: &ReadSessionContextOutput) -> String {
    match output.status {
        ReadSessionContextStatus::NotFound => {
            format!("Session {} was not found.", output.session_id)
        }
        ReadSessionContextStatus::Failed => [
            Some(format!(
                "ReadSessionContext failed for {}.",
                output.session_id
            )),
            output
                .error
                .as_ref()
                .filter(|error| !error.is_empty())
                .map(|error| format!("Error: {error}")),
            Some(output.content.clone()),
        ]
        .into_iter()
        .flatten()
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join("\n"),
        ReadSessionContextStatus::Success => [
            Some(format!(
                "ReadSessionContext returned {} context for {}.",
                source_name(output.source),
                output.session_id
            )),
            output
                .title
                .as_ref()
                .filter(|title| !title.is_empty())
                .map(|title| format!("Title: {title}")),
            output
                .truncated
                .then(|| "The returned context is truncated.".to_string()),
            output
                .next_cursor
                .map(|cursor| format!("More matches: call again with cursor={cursor}.")),
            Some(output.content.clone()),
        ]
        .into_iter()
        .flatten()
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join("\n"),
    }
}

fn source_name(source: ReadSessionContextSource) -> &'static str {
    match source {
        ReadSessionContextSource::Lite => "lite",
        ReadSessionContextSource::Local => "local",
        ReadSessionContextSource::Fallback => "fallback",
        ReadSessionContextSource::None => "none",
    }
}

/// The output for a session that is not saved.
pub fn format_local_session_not_found(
    query: &str,
    session_id: &str,
    strategy: ReadSessionContextStrategy,
) -> ReadSessionContextOutput {
    ReadSessionContextOutput {
        status: ReadSessionContextStatus::NotFound,
        session_id: session_id.to_string(),
        title: None,
        directory: None,
        path: None,
        strategy,
        query: query.to_string(),
        source: ReadSessionContextSource::None,
        content: format!("No persisted session was found for {session_id}."),
        message_count: 0,
        selected_message_count: Some(0),
        truncated: false,
        error: None,
        next_cursor: None,
        references: None,
    }
}

/// The character budget of an answer of `max_tokens` (four characters a token), clamped to
/// 4000..48000; 24000 without a limit.
pub fn output_char_budget_from_max_tokens(max_tokens: Option<i64>) -> i64 {
    clamp_output_char_budget(max_tokens.map(|tokens| tokens as f64 * 4.0))
}

/// The most characters the lite model gets.
pub fn lite_input_char_budget() -> usize {
    MAX_LITE_INPUT_CHARS
}

/// The most transcript chunks the lite model reads.
pub fn max_lite_chunks() -> usize {
    MAX_LITE_CHUNKS
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    /// The record's form of a string: whole up to 900 UTF-16 units, else its length and FNV-1a
    /// with one step for each unit.
    fn shown(text: &str) -> Value {
        let units: Vec<u16> = text.encode_utf16().collect();
        if units.len() <= 900 {
            return json!(text);
        }
        let hash = units.iter().fold(0x811c_9dc5_u32, |hash, unit| {
            (hash ^ u32::from(*unit)).wrapping_mul(0x0100_0193)
        });
        json!({ "length": units.len(), "hash": hash })
    }

    fn shown_references(references: &[ReadSessionContextReference]) -> Value {
        references
            .iter()
            .map(|one| json!([one.message_id, one.index, one.role]))
            .collect()
    }

    fn shown_chunk(chunk: &TranscriptChunk) -> Value {
        json!({
            "index": chunk.index, "start": chunk.start_message_index, "end": chunk.end_message_index,
            "count": chunk.message_count, "content": shown(&chunk.content),
            "searchText": shown(&chunk.search_text), "score": chunk.score.to_string(),
            "references": shown_references(&chunk.references),
        })
    }

    /// A message of a case, built as the probe builds it.
    fn message(spec: &Value, place: i64) -> MessageWithParts {
        let id = format!("m{place}");
        let mut texts = Vec::new();
        for part in spec["p"].as_array().unwrap() {
            let text = part[0]
                .as_str()
                .unwrap()
                .repeat(part[1].as_u64().unwrap() as usize);
            match part.get(2).and_then(Value::as_u64) {
                None => texts.push(text),
                Some(copies) => texts.extend((0..copies).map(|copy| format!("{copy} {text}"))),
            }
        }
        let parts: Vec<Value> = texts
            .into_iter()
            .enumerate()
            .map(|(at, text)| {
                json!({ "id": format!("{id}-p{at}"), "sessionID": "sess_a", "messageID": id, "type": "text", "text": text })
            })
            .collect();
        let time =
            json!({ "created": spec["t"].as_i64().unwrap_or(1_700_000_000_000 + place * 1001) });
        let info = if spec["r"] == "user" {
            let mut info = json!({ "id": id, "sessionID": "sess_a", "role": "user", "time": time, "agent": "build" });
            if let Some(visibility) = spec.get("v") {
                info["visibility"] = visibility.clone();
            }
            info
        } else {
            json!({
                "id": id, "sessionID": "sess_a", "role": "assistant", "time": time, "parentID": "m0",
                "mode": "build", "agent": "build", "path": { "cwd": "/w", "root": "/w" }, "cost": 0,
                "tokens": { "input": 0, "output": 0, "reasoning": 0, "cache": { "read": 0, "write": 0 } },
            })
        };
        serde_json::from_value(json!({ "info": info, "parts": parts })).unwrap()
    }

    /// Every row of lanes/t23/session_context_material_probe.out.
    #[test]
    fn session_context_material_is_the_originals() {
        let record = include_str!("../../../../lanes/t23/session_context_material_probe.out");
        let mut count = 0;
        let mut different = Vec::new();
        for line in record.lines() {
            let row: Value = serde_json::from_str(line).unwrap();
            let messages: Vec<MessageWithParts> = row["messages"]
                .as_array()
                .unwrap()
                .iter()
                .zip(0..)
                .map(|(spec, place)| message(spec, place))
                .collect();
            let mut session = json!({
                "id": "sess_a", "title": "Fix the build", "directory": "/w", "projectID": "p",
                "taskType": "interactive", "slug": "s", "version": "1",
                "time": { "created": 1, "updated": 1 },
            });
            if let Some(path) = row["session"].get("path") {
                session["path"] = path.clone();
            }
            let session: SessionInfo = serde_json::from_value(session).unwrap();
            let got = build_session_context_material(&SessionContextMaterialInput {
                messages: &messages,
                query: row["query"].as_str().unwrap(),
                session: &session,
                strategy: serde_json::from_value(row["strategy"].clone()).unwrap(),
                output_char_budget: row.get("budget").map(|budget| match budget.as_str() {
                    Some("NaN") => f64::NAN,
                    Some("Infinity") => f64::INFINITY,
                    Some("-Infinity") => f64::NEG_INFINITY,
                    _ => budget.as_f64().unwrap(),
                }),
            });
            let shown = match got {
                Err(error) => json!({ "error": error }),
                Ok(got) => json!({
                    "allContent": shown(&got.all_content), "allContentChars": got.all_content_chars,
                    "chunks": got.chunks.iter().map(shown_chunk).collect::<Vec<_>>(),
                    "localContent": shown(&got.local_content), "messageCount": got.message_count,
                    "readableMessageCount": got.readable_message_count,
                    "references": shown_references(&got.references),
                    "selectedChunks": got.selected_chunks.iter().map(|one| one.index).collect::<Vec<_>>(),
                    "selectedMessageCount": got.selected_message_count, "truncated": got.truncated,
                }),
            };
            count += 1;
            if shown != row["out"] {
                different.push(row["name"].as_str().unwrap().to_string());
            }
        }
        assert_eq!((count, different), (51, Vec::new()));
    }

    fn output(status: ReadSessionContextStatus) -> ReadSessionContextOutput {
        ReadSessionContextOutput {
            status,
            session_id: "sess_a".to_string(),
            title: None,
            directory: None,
            path: None,
            strategy: ReadSessionContextStrategy::Relevant,
            query: "q".to_string(),
            source: ReadSessionContextSource::Lite,
            content: "BODY".to_string(),
            message_count: 3,
            selected_message_count: Some(2),
            truncated: false,
            error: None,
            next_cursor: None,
            references: None,
        }
    }

    /// lanes/t3/read_session_context_probe.ts, `content` and `budgets` lines.
    #[test]
    fn model_content_and_budgets_are_the_originals() {
        let mut success = output(ReadSessionContextStatus::Success);
        success.title = Some("Fix the build".to_string());
        success.source = ReadSessionContextSource::Local;
        success.truncated = true;
        success.next_cursor = Some(20);
        assert_eq!(
            format_read_session_context_model_content(&success),
            "ReadSessionContext returned local context for sess_a.\nTitle: Fix the build\nThe returned context is truncated.\nMore matches: call again with cursor=20.\nBODY"
        );
        assert_eq!(
            format_read_session_context_model_content(&output(ReadSessionContextStatus::Success)),
            "ReadSessionContext returned lite context for sess_a.\nBODY"
        );
        let mut failed = output(ReadSessionContextStatus::Failed);
        failed.content = "Failed.".to_string();
        assert_eq!(
            format_read_session_context_model_content(&failed),
            "ReadSessionContext failed for sess_a.\nFailed."
        );
        assert_eq!(
            format_read_session_context_model_content(&format_local_session_not_found(
                "q",
                "sess_abc",
                ReadSessionContextStrategy::Relevant
            )),
            "Session sess_abc was not found."
        );
        assert_eq!(
            [
                output_char_budget_from_max_tokens(None),
                output_char_budget_from_max_tokens(Some(500)),
                output_char_budget_from_max_tokens(Some(3000)),
                output_char_budget_from_max_tokens(Some(20000)),
            ],
            [24000, 4000, 12000, 48000]
        );
        assert_eq!((lite_input_char_budget(), max_lite_chunks()), (80_000, 5));
    }
}
