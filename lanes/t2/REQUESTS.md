# Lane t2 requests (files lane t2 does not own)

## R1 crates/polybius/src/chat_tools.rs, `ChatTools::execute`: Escape during a handler
ZCodium's executor races the handler with the abort signal (core/src/tool/executor/timeout.ts,
`executeWithTimeout`, `abortHandler`): when the call's signal fires while the handler runs, the
call fails at once with `CoreErrorType.ToolCancelled` and the entry's
`cancellation.userVisibleMessage` (Bash: `Bash was cancelled and the child process was asked to
stop`), is_error true. Here a blocking handler returns `Ok(output)` after the cancel, and
`execute` formats that output. Request: in the `Ok(output)` arm, when `cancel.is_cancelled()`,
return `failure(user_visible_message, user_visible_message)` as the `Err` arm already does.
(tests/bash_tool.rs accepts both texts until then.)

## R2 crates/polybius/src/chat_tools.rs, `is_error_output`: the Bash branch
ZCodium's `isErrorForToolResult` (core/src/runtime/helpers/tool-result.ts): after the explicit
`isError` / `is_error` flag, `if (result.toolName === "Bash" && typeof output.interrupted ===
"boolean") return isBashOutputProviderError(output) || output.interrupted`. Request: add that
branch using `zc_core::tool::handlers::bash_model_content::is_bash_output_provider_error`.
Effect: `Exit code 2` results, timeouts and cancels reach the model as error results.

## R3 crates/polybius/src/chat_agent.rs, `progress_sink`: `outputPreview` is an object
Bash's `tool_call_progress` payload carries `outputPreview` as the adapter's
`ExecutionOutputPreview` object (`{text, fullText, totalLines, totalBytes, linesEstimated}`),
not a string; `progress_sink` reads it with `as_str` and therefore always falls back to
`stdoutTail` (the last 4 KiB). Request: read `outputPreview.text` (the last 5 lines) or
`fullText` (last 100 lines), whichever the row wants, before the tail fallback.

## R4 (stage 2, for the coordinator) zc-adapters cannot implement zc-core's lifecycle trait
`BashBackgroundLifecycleExecutionPort` lives in zc-core; zc-adapters does not depend on
zc-core. For stage 2 the adapter's background lifecycle must be bridged in polybius
(chat_tools_exec.rs, mine) or the trait moved to zc-contracts. No action needed now.
