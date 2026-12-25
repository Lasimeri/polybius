//! Port of `apps/zcode-cli/packages/core/src/runtime/methods/browser-turn-screenshot.ts` (209
//! lines): at the end of a turn that used the browser, a screenshot of the active tab is
//! appended as a completed `mcp__node_repl__js` tool part plus the scheduled / started / result
//! events. A display enhancement only: a failure is logged and never fails the turn.
//!
//! Differences from the TypeScript:
//! - `try { ... } catch (error)` is an inner function returning `Result`; its `Err` is the
//!   logged branch.
//! - `Buffer.byteLength(base64, "utf8")` is the string's byte length (base64 is ASCII);
//!   `Buffer.from(.., "base64")` / `.toString("base64")` use the port's base64 codec.
//! - `startedAt: new Date(timestamp)` serialises as the ISO string, as JSON.stringify does.

pub use screenshot::*;

mod screenshot {
    use zc_contracts::events::session_events::SessionEventType;
    use zc_contracts::interfaces::shared::{MessageId, create_part_id, create_tool_call_id};
    use zc_json::value::{Map, Value, json};
    use zc_rt::{Clock, SystemClock};

    use zc_contracts::interfaces::browser_control_port::{
        BrowserCommand, BrowserControlExecuteInput, BrowserImageMimeType,
    };
    use zc_contracts::interfaces::image_processor_port::ImagePrepareForModelRequest;
    use zc_contracts::logging::logger::LogContext;
    use zc_libs::codec::{base64_decode_lenient, base64_encode};

    use crate::repl::browser_turn_state::consume_browser_turn_state;
    use crate::runtime::agent_runtime::AgentRuntime;
    use crate::runtime::methods::events::{append_event, create_event};
    use crate::runtime::methods::message_persistence::persist_part;
    use crate::runtime::methods::turn_loop_state::RegularTurnLoopState;
    use crate::runtime::types::RuntimeError;
    use crate::tool::executor::result_display::on_executor::{
        CreateToolResultDisplayOptions, MAX_NODE_REPL_DISPLAY_IMAGE_BASE64_BYTES,
        create_tool_result_display_with,
    };

    /// `HOST_NODE_REPL_IMAGE_MAX_DIMENSION` of `mcp/image-normalization.ts` (2048): lane t2 left
    /// the constant out of `crate::mcp::image_normalization` (its header: "not ported"), so the
    /// original's value stands here, beside its only runtime use.
    const HOST_NODE_REPL_IMAGE_MAX_DIMENSION: i64 = 2048;

    /// `BROWSER_TURN_SCREENSHOT_TOOL_NAME`.
    const BROWSER_TURN_SCREENSHOT_TOOL_NAME: &str = "mcp__node_repl__js";
    /// `BROWSER_TURN_SCREENSHOT_MAX_RAW_BYTES`: `floor(MAX * 3 / 4)`.
    const BROWSER_TURN_SCREENSHOT_MAX_RAW_BYTES: usize =
        (MAX_NODE_REPL_DISPLAY_IMAGE_BASE64_BYTES * 3) / 4;

    /// `createBrowserTurnScreenshotDisplay(image)`: the node REPL image display with
    /// `source: "browser_turn_end"`, or `None` when the display is not `node_repl_images`.
    fn create_browser_turn_screenshot_display(base64: &str, mime_type: &str) -> Option<Value> {
        let display = create_tool_result_display_with(
            BROWSER_TURN_SCREENSHOT_TOOL_NAME,
            &json!({ "images": [{ "base64": base64, "mimeType": mime_type }] }),
            CreateToolResultDisplayOptions::default(),
        )?;
        let mut display = serde_json::to_value(display).ok()?;
        if display.get("kind").and_then(Value::as_str) != Some("node_repl_images") {
            return None;
        }
        display
            .as_object_mut()?
            .insert("source".into(), json!("browser_turn_end"));
        Some(display)
    }

    /// `appendScreenshotEvent(runtime, state, type, payload)`.
    fn append_screenshot_event(
        runtime: &AgentRuntime,
        state: &mut RegularTurnLoopState,
        type_: SessionEventType,
        payload: Value,
    ) -> Result<(), RuntimeError> {
        let event = create_event(runtime, type_, payload, &state.turn_trace_context);
        append_event(runtime, event.clone(), &state.turn_trace_context)?;
        state.events.push(event);
        Ok(())
    }

    fn log_context(event: &str, turn_id: &str) -> Map<String, Value> {
        let mut context = Map::new();
        context.insert("event".into(), json!(event));
        context.insert("module".into(), json!("core.runtime"));
        context.insert("turnId".into(), json!(turn_id));
        context
    }

    /// The logger's context object from the original's field literal.
    fn to_log(context: Map<String, Value>) -> LogContext {
        serde_json::from_value(Value::Object(context)).unwrap_or_default()
    }

    /// `image.mimeType` as its string literal.
    fn mime_type_text(mime_type: &BrowserImageMimeType) -> String {
        serde_json::to_value(mime_type)
            .ok()
            .and_then(|value| value.as_str().map(str::to_owned))
            .unwrap_or_default()
    }

    /// `appendBrowserTurnScreenshot(runtime, state, assistantMessageId)`.
    pub fn append_browser_turn_screenshot(
        runtime: &AgentRuntime,
        state: &mut RegularTurnLoopState,
        assistant_message_id: &MessageId,
    ) {
        let session_id = runtime.lock().session_id.clone();
        let Some(turn_state) = consume_browser_turn_state(&session_id, &state.turn_id) else {
            return;
        };
        let Some(candidate) = turn_state.candidate else {
            return;
        };
        // An explicit emitImage only says the tool produced an image; it does not replace the
        // final state of the active tab at turn end.
        let (port, logger) = {
            let internal = runtime.lock();
            (
                internal.browser_control_port.clone(),
                internal.logger.clone(),
            )
        };
        let Some(port) = port else {
            return;
        };
        let turn_id = state.turn_id.to_string();
        let mut attempt = || -> Result<(), RuntimeError> {
            let listed = port.execute(
                &BrowserControlExecuteInput {
                    browser_id: candidate.browser_id.clone(),
                    browser_generation: candidate.browser_generation,
                    session_id: session_id.clone(),
                    turn_id: Some(turn_id.clone()),
                    command: BrowserCommand::List,
                    trace_context: Some(state.turn_trace_context.clone()),
                },
                &state.turn_abort_signal,
            )?;
            let active_tab = if listed.ok {
                listed
                    .tabs
                    .as_ref()
                    .and_then(|tabs| tabs.iter().find(|tab| tab.active == Some(true)).cloned())
            } else {
                None
            };
            let Some(active_tab) = active_tab else {
                if let Some(logger) = logger.as_ref() {
                    logger.debug(
                        "Browser turn screenshot skipped because no active tab is available",
                        Some(&to_log(log_context(
                            "browser.turn_screenshot.skipped_no_active_tab",
                            &turn_id,
                        ))),
                    );
                }
                return Ok(());
            };

            let captured = port.execute(
                &BrowserControlExecuteInput {
                    browser_id: candidate.browser_id.clone(),
                    browser_generation: candidate.browser_generation,
                    session_id: session_id.clone(),
                    turn_id: Some(turn_id.clone()),
                    command: BrowserCommand::Screenshot {
                        ref_: None,
                        full_page: None,
                        clip: None,
                        tab_id: Some(active_tab.tab_id.clone()),
                    },
                    trace_context: Some(state.turn_trace_context.clone()),
                },
                &state.turn_abort_signal,
            )?;
            let mut display_image = captured
                .image
                .clone()
                .map(|image| (image.base64, mime_type_text(&image.mime_type)));
            let image_processor = runtime.lock().image_processor_port.clone();
            if captured.ok
                && let Some((base64, mime_type)) = display_image.as_ref()
                && base64.len() > MAX_NODE_REPL_DISPLAY_IMAGE_BASE64_BYTES
                && let Some(processor) = image_processor
            {
                // A complex page's raw PNG often exceeds the node REPL display budget of 200
                // KiB and was dropped silently; the shared image processor compresses it,
                // without widening the persistence budget or feeding the model.
                let prepared = processor
                    .prepare_for_model(
                        &ImagePrepareForModelRequest {
                            data: base64_decode_lenient(base64),
                            media_type: mime_type.clone(),
                            max_dimension: HOST_NODE_REPL_IMAGE_MAX_DIMENSION,
                            trace: Some(state.turn_trace_context.clone()),
                            max_base64_bytes: MAX_NODE_REPL_DISPLAY_IMAGE_BASE64_BYTES as i64,
                            max_raw_bytes: BROWSER_TURN_SCREENSHOT_MAX_RAW_BYTES as i64,
                            max_tokens: None,
                            token_to_base64_char_ratio: None,
                        },
                        &state.turn_abort_signal,
                    )
                    .map_err(|failure| RuntimeError::new(format!("{failure:?}")))?;
                let media_type = if prepared.media_type.is_empty() {
                    mime_type.clone()
                } else {
                    prepared.media_type.clone()
                };
                display_image = Some((base64_encode(&prepared.data), media_type));
            }
            let display = match (captured.ok, display_image.as_ref()) {
                (true, Some((base64, mime_type))) => {
                    create_browser_turn_screenshot_display(base64, mime_type)
                }
                _ => None,
            };
            let Some(display) = display else {
                if let Some(logger) = logger.as_ref() {
                    let mut context =
                        log_context("browser.turn_screenshot.capture_failed", &turn_id);
                    context.insert(
                        "errorCode".into(),
                        captured
                            .error
                            .as_ref()
                            .map_or(Value::Null, |error| json!(error.code)),
                    );
                    logger.warn(
                        "Browser turn screenshot capture returned no displayable image",
                        Some(&to_log(context)),
                    );
                }
                return Ok(());
            };

            let tool_call_id = create_tool_call_id(None);
            let part_id = create_part_id(None);
            let timestamp = SystemClock::new().wall_ms();
            let input = json!({ "source": "browser_turn_end" });
            let part = serde_json::from_value(json!({
                "id": part_id,
                "sessionID": session_id,
                "messageID": assistant_message_id,
                "type": "tool",
                "callID": tool_call_id,
                "tool": BROWSER_TURN_SCREENSHOT_TOOL_NAME,
                "state": {
                    "status": "completed",
                    "input": input,
                    "output": "",
                    "title": BROWSER_TURN_SCREENSHOT_TOOL_NAME,
                    "metadata": { "schemaVersion": 1, "display": display },
                    "time": { "start": timestamp, "end": timestamp },
                },
            }))
            .map_err(|error| RuntimeError::new(error.to_string()))?;
            persist_part(runtime, &part, &state.turn_trace_context, None)?;

            append_screenshot_event(
                runtime,
                state,
                SessionEventType::ToolCallScheduled,
                json!({
                    "toolCallId": tool_call_id,
                    "assistantMessageId": assistant_message_id,
                    "toolName": BROWSER_TURN_SCREENSHOT_TOOL_NAME,
                    "input": input,
                    "dependencies": [],
                    "canRunParallel": false,
                    "schedule": {
                        "parallelGroups": [[tool_call_id]],
                        "executionOrder": [tool_call_id],
                    },
                }),
            )?;
            append_screenshot_event(
                runtime,
                state,
                SessionEventType::ToolCallStarted,
                json!({
                    "toolCallId": tool_call_id,
                    "toolName": BROWSER_TURN_SCREENSHOT_TOOL_NAME,
                    "startedAt": zc_json::date::to_iso(timestamp),
                }),
            )?;
            append_screenshot_event(
                runtime,
                state,
                SessionEventType::ToolCallResult,
                json!({
                    "toolCallId": tool_call_id,
                    "result": { "success": true, "content": "", "display": display },
                    "duration": 0,
                }),
            )?;
            if let Some(logger) = logger.as_ref() {
                logger.debug(
                    "Browser turn screenshot appended",
                    Some(&to_log(log_context(
                        "browser.turn_screenshot.appended",
                        &turn_id,
                    ))),
                );
            }
            Ok(())
        };
        if let Err(error) = attempt() {
            // The automatic screenshot is a display enhancement; its failure never overrides a
            // model round that already completed.
            if let Some(logger) = logger.as_ref() {
                let mut context = log_context("browser.turn_screenshot.failed", &turn_id);
                context.insert("error".into(), json!(error.to_string()));
                logger.warn("Browser turn screenshot failed", Some(&to_log(context)));
            }
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        /// lanes/t23/browser_turn_screenshot_probe.out: the display the original persists for 7
        /// images (node 26.15.0; 24.14.0, which the original pins, is not measured). A text of
        /// more than 100 units stands there as its first unit, a star and its length.
        #[test]
        fn the_display_of_the_turn_end_screenshot_is_that_of_the_original() {
            let record = include_str!("../../../../../lanes/t23/browser_turn_screenshot_probe.out");
            let long = |text: &str| -> Option<String> {
                let (unit, length) = text.split_once('*')?;
                Some(unit.repeat(length.parse().ok()?))
            };
            let mut played = 0;
            let mut wrong = Vec::new();
            for line in record.lines() {
                let row: Value = serde_json::from_str(line).expect("a row is JSON");
                if row["type"] != "screenshot" {
                    continue;
                }
                played += 1;
                let given = row["image"]["base64"].as_str().expect("a text");
                let base64 = long(given).unwrap_or_else(|| given.to_string());
                let mime_type = row["image"]["mimeType"].as_str().expect("a text");
                let mut expected = row["display"].clone();
                if let Some(shown) = expected.pointer_mut("/images/0/base64")
                    && let Some(text) = shown.as_str().and_then(long)
                {
                    *shown = json!(text);
                }
                let display = create_browser_turn_screenshot_display(&base64, mime_type)
                    .unwrap_or(Value::Null);
                // The texts, not the values: the order of the keys counts.
                let text = zc_json::stringify::to_string;
                if text(&display) != text(&expected) {
                    wrong.push(row["name"].clone());
                }
            }
            assert_eq!(played, 7);
            assert!(wrong.is_empty(), "{} of 7 differ: {wrong:?}", wrong.len());
        }
    }
}
