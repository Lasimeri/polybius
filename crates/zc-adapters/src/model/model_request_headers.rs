//! Port of `apps/zcode-cli/packages/adapters/src/model/model-request-headers.ts` (40 lines).
//!
//! A header record is `Vec<(name, value)>` in insertion order (`Record<string, string>`).

/// A header record in insertion order.
pub type HeaderRecord = Vec<(String, String)>;

const MODEL_AUTH_HEADER_NAMES: [&str; 2] = ["authorization", "x-api-key"];

/// `MODEL_QUERY_SOURCE_HEADER`.
pub const MODEL_QUERY_SOURCE_HEADER: &str = "x-zcode-query-source";

/// The purpose of a request belongs to the calling context and is never inherited from the
/// provider's static configuration or SDK default headers (`withoutModelQuerySourceHeader`).
pub fn without_model_query_source_header(headers: Option<&HeaderRecord>) -> HeaderRecord {
    headers
        .into_iter()
        .flatten()
        .filter(|(name, _)| name.to_lowercase() != MODEL_QUERY_SOURCE_HEADER)
        .cloned()
        .collect()
}

/// Account authentication is decided by the request-time owner; static defaults and personal
/// configuration cannot override new credentials (`withoutModelAuthHeaders`).
pub fn without_model_auth_headers(headers: Option<&HeaderRecord>) -> HeaderRecord {
    headers
        .into_iter()
        .flatten()
        .filter(|(name, _)| !MODEL_AUTH_HEADER_NAMES.contains(&name.to_lowercase().as_str()))
        .cloned()
        .collect()
}

/// Header names are case-insensitive; a later value replaces the earlier one so the SDK never
/// joins differently cased duplicates (`mergeModelRequestHeaders`).
pub fn merge_model_request_headers(sources: &[Option<&HeaderRecord>]) -> HeaderRecord {
    let mut headers: HeaderRecord = Vec::new();
    for source in sources.iter().flatten() {
        for (name, value) in source.iter() {
            let lower = name.to_lowercase();
            headers.retain(|(existing, _)| existing.to_lowercase() != lower);
            headers.push((name.clone(), value.clone()));
        }
    }
    headers
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(pairs: &[(&str, &str)]) -> HeaderRecord {
        pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect()
    }

    #[test]
    fn merges_case_insensitively_and_strips_auth_and_source() {
        let a = record(&[
            ("Authorization", "a"),
            ("X-Zcode-Query-Source", "s"),
            ("k", "1"),
        ]);
        let b = record(&[("authorization", "b")]);
        assert_eq!(
            merge_model_request_headers(&[Some(&a), None, Some(&b)]),
            record(&[
                ("X-Zcode-Query-Source", "s"),
                ("k", "1"),
                ("authorization", "b")
            ])
        );
        assert_eq!(
            without_model_auth_headers(Some(&a)),
            record(&[("X-Zcode-Query-Source", "s"), ("k", "1")])
        );
        assert_eq!(
            without_model_query_source_header(Some(&a)),
            record(&[("Authorization", "a"), ("k", "1")])
        );
    }
}
