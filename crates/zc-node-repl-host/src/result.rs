//! Port of `apps/zcode-cli/packages/node-repl-host/src/result.ts`: from the result of a run to the result
//! of `tools/call`.
//!
//! The answer is the JSON object that goes to the client, its members in the original's order: `content`,
//! `isError`, `structuredContent`, `_meta`. Pinned by `lanes/t18/node_repl_result_probe.out`. What JSON
//! cannot carry (a BigInt, a circle; its rows of kind `not_json`) cannot be in a run here: in the
//! original writing the answer fails, in the port the child of the session would have to say it (step 4).

use std::collections::HashSet;

use serde_json::{Map, Value, json};
use zc_contracts::interfaces::mcp_port::{
    ZCODE_MCP_BROWSER_SCREENSHOT_CONTENT_INDICES_META_KEY, ZCODE_MCP_NODE_REPL_CUA_APP_META_KEY,
};
use zc_core::repl::node_repl_session::{NodeReplImage, NodeReplRunResult};
use zc_cua::frame_contract::is_official_cua_image_ref_text;
use zc_cua::host_display_contract::CUA_APP_ASSOCIATIONS_META_KEY;
use zc_json::js_parse::js_json_parse;
use zc_json::stringify::js_ordered;

type Block = Map<String, Value>;

/// The `_meta` key that says that the answer holds an image of the REPL.
const EMITTED_IMAGE_META_KEY: &str = "zcode/nodeReplEmittedImage";

struct EmbeddedMcpResult {
    content: Vec<Block>,
    is_error: bool,
    structured_content: Option<Value>,
    meta: Option<Value>,
}

fn has_type(block: &Block, type_: &str) -> bool {
    block.get("type").and_then(Value::as_str) == Some(type_)
}

/// `text.trim()`.
fn js_trim(text: &str) -> &str {
    text.trim_matches(|it: char| (it.is_whitespace() && it != '\u{85}') || it == '\u{feff}')
}

/// A result text that itself reads as a result of MCP, also behind the arrow of the REPL.
fn parse_embedded_mcp_result(value: &str) -> Option<EmbeddedMcpResult> {
    let trimmed = js_trim(value);
    let json = trimmed.strip_prefix("=>").map_or(trimmed, js_trim);
    if !json.starts_with('{') {
        return None;
    }
    let Ok(Value::Object(mut candidate)) = js_json_parse(json) else {
        return None;
    };
    let Some(Value::Array(blocks)) = candidate.remove("content") else {
        return None;
    };
    let content = blocks
        .into_iter()
        .map(|block| match block {
            Value::Object(block) if block.get("type").is_some_and(Value::is_string) => Some(block),
            _ => None,
        })
        .collect::<Option<Vec<Block>>>()?;
    // Whatever is an object to `typeof`: also a list.
    let mut object = |key: &str| {
        candidate
            .remove(key)
            .filter(|value| value.is_object() || value.is_array())
    };
    let structured_content = object("structuredContent");
    let meta = object("_meta");
    Some(EmbeddedMcpResult {
        content,
        is_error: candidate.get("isError") == Some(&Value::Bool(true)),
        structured_content,
        meta,
    })
}

/// Of the observations with a screenshot in one cell only THE LAST raster goes to the model.
///
/// With two of them the result held two images, and the gate that allows one final raster for each result
/// refused the whole frame: the model got none. That the last one wins is what the producer means anyway:
/// coordinates are valid for the newest raster alone. So the last pair of image and authority stays and
/// the earlier ones go; two different rasters that are valid at once are still not allowed.
///
/// Only the pair of an image and the authority right behind it counts; an image without one (a screenshot
/// of Browser Use) is left alone. In this build no text is such an authority (`zc_cua::frame_contract`).
fn keep_latest_cua_frame(blocks: Vec<Block>, is_authority: fn(&str) -> bool) -> Vec<Block> {
    let pair_starts: Vec<usize> = blocks
        .windows(2)
        .enumerate()
        .filter(|(_, pair)| {
            has_type(&pair[0], "image")
                && has_type(&pair[1], "text")
                && pair[1]
                    .get("text")
                    .and_then(Value::as_str)
                    .is_some_and(is_authority)
        })
        .map(|(start, _)| start)
        .collect();
    let Some((_, earlier)) = pair_starts.split_last() else {
        return blocks;
    };
    let dropped: HashSet<usize> = earlier
        .iter()
        .flat_map(|start| [*start, start + 1])
        .collect();
    blocks
        .into_iter()
        .enumerate()
        .filter(|(index, _)| !dropped.contains(index))
        .map(|(_, block)| block)
        .collect()
}

/// `Object.assign(target, source)`: a list gives its indices as keys, a text its UTF-16 units, any other
/// value that is no object gives nothing.
fn assign(target: &mut Map<String, Value>, source: &Value) {
    match source {
        Value::Object(members) => target.extend(js_ordered(members.clone())),
        Value::Array(values) => {
            let members = values.iter().enumerate();
            target.extend(members.map(|(index, value)| (index.to_string(), value.clone())));
        }
        Value::String(text) => {
            let units = text.encode_utf16().enumerate();
            target.extend(units.map(|(index, unit)| {
                (
                    index.to_string(),
                    Value::from(String::from_utf16_lossy(&[unit])),
                )
            }));
        }
        Value::Null | Value::Bool(_) | Value::Number(_) => {}
    }
}

fn image_block(image: &NodeReplImage) -> Value {
    json!({ "type": "image", "data": image.base64, "mimeType": image.mime_type })
}

pub fn to_mcp_run_result(run: &NodeReplRunResult) -> Value {
    // What the SDK wrote through its own sink is not read a second time from the result or the logs: the
    // `JSON.stringify` of the model would turn the image's base64 into plain text and tear the image from
    // its reference.
    let structured_results = run.structured_results.as_deref().unwrap_or_default();
    let images = run.images.as_deref().unwrap_or_default();
    let embedded = match &run.result {
        Some(result) if structured_results.is_empty() && run.error.is_none() => {
            parse_embedded_mcp_result(result)
        }
        _ => None,
    };

    let mut response_meta = run.response_meta.clone().unwrap_or_default();
    for meta in structured_results.iter().filter_map(|it| it.meta.as_ref()) {
        assign(&mut response_meta, meta);
    }
    if let Some(meta) = embedded.as_ref().and_then(|it| it.meta.as_ref()) {
        assign(&mut response_meta, meta);
    }
    // THE THREE KEYS THAT A CELL CANNOT FORGE. The indices decide whether the core writes the raw image to
    // disk: only those that the session derived from a real screenshot count. The app decides which name
    // and icon the tool's card shows; the producer's associations arrive through `emitStructuredResult`,
    // which lies on the globals of the sandbox, so that a cell could claim to have worked on another app.
    // Only `run.cua_app` counts, which the bridge for computer use took from the broker's answer.
    for key in [
        ZCODE_MCP_BROWSER_SCREENSHOT_CONTENT_INDICES_META_KEY,
        CUA_APP_ASSOCIATIONS_META_KEY,
        ZCODE_MCP_NODE_REPL_CUA_APP_META_KEY,
    ] {
        response_meta.shift_remove(key);
    }
    if let Some(app) = &run.cua_app {
        let mut identity = json!({ "appKey": app.app_key });
        if let Some(name) = &app.display_name {
            identity["displayName"] = json!(name);
        }
        response_meta.insert(ZCODE_MCP_NODE_REPL_CUA_APP_META_KEY.to_string(), identity);
    }

    let structured_blocks = keep_latest_cua_frame(
        structured_results
            .iter()
            .flat_map(|it| it.content.iter().cloned())
            .collect(),
        is_official_cua_image_ref_text,
    );
    let has_image = !images.is_empty() || structured_blocks.iter().any(|it| has_type(it, "image"));
    let is_error = run.error.is_some()
        || embedded.as_ref().is_some_and(|it| it.is_error)
        || structured_results
            .iter()
            .any(|it| it.is_error == Some(Value::Bool(true)));
    let structured_content = structured_results
        .iter()
        .rev()
        .find(|it| it.structured_content.is_specified())
        .map(|it| {
            it.structured_content
                .value_ref()
                .cloned()
                .unwrap_or_default()
        });

    // The images come first: gateways that speak Anthropic's protocol read only the image blocks at the
    // start of a tool result and drop those behind the first text. So the index of an image is also its
    // index in the content.
    let mut content: Vec<Value> = Vec::new();
    if structured_results.is_empty() {
        if run.error.is_none() {
            content.extend(images.iter().map(image_block));
        }
    } else {
        // The structured observation has its screenshot already; the same image emitted once more by the
        // model is dropped. The same means byte by byte: the raw pixels and their frame stay together, and
        // different images are left for the check of the frames to refuse.
        let new_images: Vec<Value> = images
            .iter()
            .filter(|image| {
                !structured_blocks.iter().any(|block| {
                    has_type(block, "image")
                        && block.get("data").and_then(Value::as_str) == Some(&image.base64)
                })
            })
            .map(image_block)
            .collect();
        if run.error.is_none() {
            content.extend(structured_blocks.into_iter().map(Value::Object));
        }
        content.extend(new_images);
    }

    let mut texts: Vec<String> = Vec::new();
    if let Some(error) = &run.error {
        // The message alone, without the error's kind, its stack or the logs before it; the general bridge
        // marks the failure by `isError`.
        texts.push(error.message.clone());
    } else {
        if !run.logs.is_empty() {
            texts.push(run.logs.clone());
        }
        if let (true, None, Some(result)) = (structured_results.is_empty(), &embedded, &run.result)
        {
            texts.push(format!("=> {result}"));
        }
    }
    let mut embedded_structured_content = None;
    if let Some(embedded) = embedded {
        content.extend(embedded.content.into_iter().map(Value::Object));
        embedded_structured_content = embedded.structured_content;
    }
    if !texts.is_empty() {
        content.push(json!({ "type": "text", "text": texts.join("\n") }));
    }
    if content.is_empty() {
        content.push(json!({ "type": "text", "text": "(no output)" }));
    }

    let mut answer = Map::new();
    answer.insert("content".to_string(), Value::Array(content));
    if is_error {
        answer.insert("isError".to_string(), Value::Bool(true));
    }
    if let Some(structured_content) = structured_content.or(embedded_structured_content) {
        answer.insert("structuredContent".to_string(), structured_content);
    }
    if !response_meta.is_empty() || has_image {
        if has_image {
            response_meta.insert(EMITTED_IMAGE_META_KEY.to_string(), Value::Bool(true));
        }
        if let Some(indices) = &run.browser_screenshot_image_indices
            && !indices.is_empty()
        {
            response_meta.insert(
                ZCODE_MCP_BROWSER_SCREENSHOT_CONTENT_INDICES_META_KEY.to_string(),
                json!(indices),
            );
        }
        answer.insert("_meta".to_string(), Value::Object(response_meta));
    }
    Value::Object(answer)
}

#[cfg(test)]
mod tests {
    use super::*;
    use zc_json::stringify::to_string;

    /// No row can show this: in this build of the original no text is an authority either.
    #[test]
    fn read_not_probed_only_the_last_pair_of_image_and_authority_stays() {
        let blocks: Vec<Block> = [
            json!({ "type": "image", "data": "1" }),
            json!({ "type": "text", "text": "ref 1" }),
            json!({ "type": "image", "data": "free" }),
            json!({ "type": "text", "text": "words" }),
            json!({ "type": "image", "data": "2" }),
            json!({ "type": "text", "text": "ref 2" }),
        ]
        .into_iter()
        .filter_map(|block| block.as_object().cloned())
        .collect();
        let is_ref = |text: &str| text.starts_with("ref");
        assert_eq!(keep_latest_cua_frame(blocks.clone(), is_ref), blocks[2..]);
        assert_eq!(
            keep_latest_cua_frame(blocks[..4].to_vec(), is_ref),
            blocks[..4]
        );
    }

    /// Every row: the run goes through the types of the session and back unchanged, and the answer is the
    /// original's as text, so the order of its keys counts.
    #[test]
    fn every_recorded_run_gives_the_originals_answer() {
        let mut wrong = Vec::new();
        let mut runs = 0;
        for line in include_str!("../../../lanes/t18/node_repl_result_probe.out").lines() {
            let row: Value = serde_json::from_str(line).expect("a row is JSON");
            if row["kind"] != "run" {
                continue;
            }
            runs += 1;
            let run: NodeReplRunResult =
                serde_json::from_value(row["run"].clone()).expect("a run fits the types");
            let back = serde_json::to_value(&run).expect("a run is JSON");
            // `null` for these two is the same as none, as the rows with a null show.
            if !row["name"].as_str().is_some_and(|it| it.ends_with("_null")) {
                assert_eq!(back, row["run"], "{}", row["name"]);
            }
            if to_string(&to_mcp_run_result(&run)) != row["answer"].as_str().unwrap_or_default() {
                wrong.push(row["name"].to_string());
            }
        }
        assert_eq!(runs, 59);
        assert!(wrong.is_empty(), "{} rows differ: {wrong:?}", wrong.len());
    }
}
