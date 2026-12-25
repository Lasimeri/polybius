//! Port of `packages/shared/src/workspaceFileSearch.ts` (272 lines): finds the files of a workspace
//! whose name or path fits a query, the best first.
//!
//! A score is a distance, 0 for the same text. Lengths and places are counted in UTF-16 units, as
//! JavaScript counts them, for they decide the order. The limit is a floating number: a fraction, a
//! negative one and one that is not finite have answers of their own in the original, and callers
//! hand one on unchecked.
//!
//! Differences:
//! - [`filter_workspace_file_search_candidates`] takes and answers references, so that a search in
//!   batches copies no candidate.
//! - `localeCompare` (line 193) is not ported. The original asks it when the score and the index of
//!   two candidates are the same, and an index comes from the enumeration of one pass (line 239), so
//!   that no two are.
//!
//! Proven by the rows `constant`, `has-query`, `map`, `score`, `candidate-score` and `filter` of
//! lanes/t26/file_search_probe.out (node 26.15.0; 24.14.0, which the original pins, is not
//! measured).

use serde::{Deserialize, Serialize};
use zc_json::number::is_js_whitespace;

use crate::protocol::{FileEntryType, WorkspaceFileEntry};

/// How many files are shown at most when a caller names no limit.
pub const WORKSPACE_FILE_SEARCH_DISPLAY_CAP: usize = 1000;

/// A file with its texts made ready for a search.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceFileSearchCandidate {
    pub id: String,
    pub name: String,
    pub path: String,
    pub relative_path: String,
    #[serde(rename = "type")]
    pub type_: FileEntryType,
    /// Trimmed and in lower case, as the two below: made once and not at every key.
    pub lowercase_name: String,
    pub lowercase_relative_path: String,
    pub lowercase_path: String,
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct FilterWorkspaceFileSearchCandidatesOptions {
    pub limit: Option<f64>,
    /// Whether an empty query finds nothing; it finds everything otherwise.
    pub require_query: bool,
}

fn normalized(text: &str) -> String {
    text.trim_matches(is_js_whitespace).to_lowercase()
}

/// The length of a text in JavaScript.
fn units(text: &str) -> i64 {
    let units = if text.is_ascii() {
        text.len()
    } else {
        text.encode_utf16().count()
    };
    i64::try_from(units).unwrap_or(i64::MAX)
}

pub fn has_workspace_file_search_query(query: &str) -> bool {
    !query.trim_matches(is_js_whitespace).is_empty()
}

pub fn map_workspace_file_entries_to_search_candidates(
    entries: &[WorkspaceFileEntry],
) -> Vec<WorkspaceFileSearchCandidate> {
    entries
        .iter()
        .map(|entry| WorkspaceFileSearchCandidate {
            id: entry.relative_path.clone(),
            name: entry.name.clone(),
            path: entry.path.clone(),
            relative_path: entry.relative_path.clone(),
            type_: entry.type_,
            lowercase_name: normalized(&entry.name),
            lowercase_relative_path: normalized(&entry.relative_path),
            lowercase_path: normalized(&entry.path),
        })
        .collect()
}

pub fn score_workspace_file_fuzzy_match(text: &str, query: &str) -> Option<i64> {
    let text = normalized(text);
    let query = normalized(query);
    if !text.is_empty() && query.is_empty() {
        return Some(0);
    }
    score_normalized_fuzzy_match(&text, &query)
}

/// A beginning is best, then a part, then the query's characters in their order with gaps.
fn score_normalized_fuzzy_match(text: &str, query: &str) -> Option<i64> {
    if text.is_empty() {
        return None;
    }
    if text.starts_with(query) {
        return Some(units(text) - units(query));
    }
    if let Some(at) = text.find(query) {
        return Some(100 + units(&text[..at]));
    }
    let mut score = 200;
    let mut rest = text;
    // The original goes on one unit behind a place it found; the other half of a pair is a gap.
    let mut half = 0;
    for character in query.chars() {
        let at = rest.find(character)?;
        score += half + units(&rest[..at]);
        half = i64::from(character.len_utf16() == 2);
        rest = &rest[at + character.len_utf8()..];
    }
    Some(score + units(text) - units(query))
}

pub fn get_workspace_file_search_candidate_score(
    candidate: &WorkspaceFileSearchCandidate,
    query: &str,
) -> Option<i64> {
    score_candidate(candidate, &normalized(query))
}

fn score_candidate(candidate: &WorkspaceFileSearchCandidate, query: &str) -> Option<i64> {
    if query.is_empty() {
        return Some(0);
    }
    let score = |text: &str, distance: i64| {
        score_normalized_fuzzy_match(text, query).map(|score| score + distance)
    };
    // The original also counts the relative path with 300 more, which its 25 always beats.
    [
        score(&candidate.lowercase_name, 0),
        score(&candidate.lowercase_relative_path, 25),
        score(&candidate.lowercase_path, 300),
    ]
    .into_iter()
    .flatten()
    .min()
}

/// Files before directories, each in their order.
fn default_candidates<'a>(
    candidates: impl IntoIterator<Item = &'a WorkspaceFileSearchCandidate>,
    limit: f64,
) -> Vec<&'a WorkspaceFileSearchCandidate> {
    let mut sorted: Vec<_> = candidates.into_iter().collect();
    sorted.sort_by_key(|candidate| candidate.type_ == FileEntryType::Directory);
    if limit.is_finite() {
        // The cast drops the fraction and makes a negative limit 0.
        #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        sorted.truncate(limit as usize);
    }
    sorted
}

/// The candidates that fit, the best first; the earlier one first where two are as good.
pub fn filter_workspace_file_search_candidates<'a>(
    candidates: impl IntoIterator<Item = &'a WorkspaceFileSearchCandidate>,
    query: &str,
    options: &FilterWorkspaceFileSearchCandidatesOptions,
) -> Vec<&'a WorkspaceFileSearchCandidate> {
    #[expect(clippy::cast_precision_loss)]
    let limit = options
        .limit
        .unwrap_or(WORKSPACE_FILE_SEARCH_DISPLAY_CAP as f64);
    let query = normalized(query);
    if query.is_empty() {
        return if options.require_query {
            Vec::new()
        } else {
            default_candidates(candidates, limit)
        };
    }

    // A candidate goes behind the ones that are as good, for they stand earlier in the pass.
    let mut best: Vec<(i64, &WorkspaceFileSearchCandidate)> = Vec::new();
    #[expect(clippy::cast_precision_loss)]
    let count = |best: &Vec<_>| best.len() as f64;
    for candidate in candidates {
        let Some(score) = score_candidate(candidate, &query) else {
            continue;
        };
        let at = best.partition_point(|(other, _)| *other <= score);
        if at == best.len() {
            if count(&best) < limit {
                best.push((score, candidate));
            }
            continue;
        }
        best.insert(at, (score, candidate));
        if count(&best) > limit {
            best.pop();
        }
    }
    best.into_iter().map(|(_, candidate)| candidate).collect()
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    const RECORD: &str = include_str!("../../../lanes/t26/file_search_probe.out");

    fn rows(kind: &str, count: usize) -> Vec<Value> {
        let rows: Vec<Value> = RECORD
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).expect("a row is JSON"))
            .filter(|row| row["kind"] == kind)
            .collect();
        assert_eq!(rows.len(), count);
        rows
    }

    /// The candidates of the row `map`, as the original made them.
    fn candidates() -> Vec<WorkspaceFileSearchCandidate> {
        let answer = rows("map", 1).remove(0)["answer"].take();
        serde_json::from_value(answer).expect("a list of candidates")
    }

    #[test]
    fn a_query_of_spaces_is_none() {
        for row in rows("has-query", 7) {
            let query = row["query"].as_str().expect("a query");
            let answer = has_workspace_file_search_query(query);
            assert_eq!(row["answer"], answer, "{query:?}");
        }
    }

    #[test]
    fn entries_become_candidates_as_in_the_original() {
        let row = &rows("map", 1)[0];
        let entries: Vec<WorkspaceFileEntry> =
            serde_json::from_value(row["entries"].clone()).expect("a list of entries");
        let answer = map_workspace_file_entries_to_search_candidates(&entries);
        assert!(json!(answer) == row["answer"], "other candidates");
    }

    /// The place of a candidate in the pass tells it apart, never what it holds: the same one given
    /// twice stands twice, and the earlier of two equals comes first.
    #[test]
    fn a_place_stands_once_in_a_pass() {
        let candidates = candidates();
        let (first, equal) = (&candidates[0], &candidates[10]);
        assert!(first == equal);
        let options = FilterWorkspaceFileSearchCandidatesOptions::default();
        let pass = [equal, first, first, first];
        let found = filter_workspace_file_search_candidates(pass, "index", &options);
        assert_eq!(found.len(), 4);
        assert!(pass.iter().zip(&found).all(|(a, b)| std::ptr::eq(*a, *b)));
    }

    #[test]
    fn a_text_is_scored_as_in_the_original() {
        for row in rows("score", 22) {
            let text = row["text"].as_str().expect("a text");
            let queries = row["queries"].as_array().expect("queries");
            assert_eq!(queries.len(), 21);
            for (at, query) in queries.iter().enumerate() {
                let query = query.as_str().expect("a query");
                let score = score_workspace_file_fuzzy_match(text, query);
                assert_eq!(json!(score), row["answers"][at], "{text:?} {query:?}");
            }
        }
    }

    #[test]
    fn a_candidate_is_scored_as_in_the_original() {
        let candidates = candidates();
        for row in rows("candidate-score", 16) {
            let query = row["query"].as_str().expect("a query");
            let score = |it| get_workspace_file_search_candidate_score(it, query);
            let scores: Vec<Option<i64>> = candidates.iter().map(score).collect();
            assert_eq!(json!(scores), row["answers"], "{query:?}");
        }
    }

    #[test]
    fn the_best_are_found_as_in_the_original() {
        let candidates = candidates();
        for row in rows("filter", 65) {
            let limit = match &row["limit"] {
                Value::String(text) => Some(zc_json::number::parse_js_number(text)),
                other => other.as_f64(),
            };
            let options = FilterWorkspaceFileSearchCandidatesOptions {
                limit,
                require_query: row["requireQuery"] == true,
            };
            let query = row["query"].as_str().expect("a query");
            let found = filter_workspace_file_search_candidates(&candidates, query, &options);
            let places: Vec<_> = found
                .into_iter()
                .map(|it| candidates.iter().position(|other| std::ptr::eq(other, it)))
                .collect();
            assert_eq!(json!(places), row["answer"], "{query:?} {limit:?}");
        }
        assert_eq!(
            rows("constant", 1)[0]["cap"],
            WORKSPACE_FILE_SEARCH_DISPLAY_CAP
        );
    }
}
