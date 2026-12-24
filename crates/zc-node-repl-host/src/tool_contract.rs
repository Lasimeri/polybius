//! Port of `apps/zcode-cli/packages/node-repl-host/src/tool-contract.ts`: the default limit of a call, the
//! version that the server gives itself, its instructions and the description of its one tool.
//!
//! The limit has the type of the field that carries a limit in the port's contract, `timeout_ms` of
//! `zc_contracts::tools::node_repl`. The texts are pinned whole by `lanes/t18/node_repl_contract_probe.out`.

/// The default limit in milliseconds. The code that runs a call and the texts that the model reads share
/// this one number, so that the limit and the description in `tools/list` cannot drift apart.
///
/// The old default was the 30 seconds that models like to wait for a page: a side effect had happened and
/// the call was ended before its result was read.
macro_rules! default_timeout_ms {
    () => {
        60_000
    };
}

pub const NODE_REPL_DEFAULT_TIMEOUT_MS: i64 = default_timeout_ms!();

/// The version of the host itself, in the server's `serverInfo`; not that of the browser-use plugin. It
/// moves with the contract of the host (the members of the bridges, the tools), apart from the versions of
/// the two plugins, and is kept equal to the original's package.json.
///
/// 0.5.0: node_repl became a unit of its own. 0.6.0: `js` is the only tool; `js_reset` and
/// `js_add_node_module_dir` are gone. 0.6.1: the browser bridge no longer refuses a subagent.
pub const NODE_REPL_SERVER_VERSION: &str = "0.6.1";

/// What node_repl can do is JavaScript in general; without a word on its limits the model chose this strong
/// tool for work that has nothing to do with a browser. Browser Use and Computer Use are its two rightful
/// entries, so the server's text and the tool's text both say so.
pub const NODE_REPL_SERVER_INSTRUCTIONS: &str = concat!(
    "Browser Use and Computer Use only. Use `js` to run JavaScript in a fresh Node-backed kernel only when ",
    "the corresponding official skill instructs you to control a browser or computer. Do not use this server for unrelated tasks, ",
    "including general-purpose JavaScript, filesystem, shell, package inspection, or data processing. ",
    "Calls default to a ",
    default_timeout_ms!(),
    " ms timeout. ",
    "Always provide `title` as a short user-facing description in the user's language. ",
    "Every `js` call starts fresh; reconstruct browser wrappers and recover persistent tabs from current BrowserControl facts.",
);

pub const JS_TOOL_DESCRIPTION: &str = concat!(
    "Browser Use and Computer Use only. Run JavaScript in a fresh Node-backed kernel with top-level await only as ",
    "instructed by the corresponding official skill to control a browser or computer. Do not use it as a general-purpose JavaScript runtime ",
    "or for filesystem, shell, package inspection, data processing, or other non-browser work. ",
    "Always provide the required `title` as a short ",
    "user-facing description in the user's language without implementation terms. If `timeout_ms` is omitted, execution times out ",
    "after ",
    default_timeout_ms!(),
    " ms. If the code may take more than 30000 ms including all awaited operations, you MUST set `timeout_ms` to at least the estimated total runtime plus 15000 ms; split the work into multiple calls if that exceeds the 120000 ms maximum. Use `nodeRepl.cwd`, `nodeRepl.homeDir`, `nodeRepl.tmpDir`, ",
    "`nodeRepl.requestMeta`, `nodeRepl.setResponseMeta(meta)`, `nodeRepl.write(value)`, and ",
    "`await nodeRepl.emitImage(imageLike)`. Global bindings and module cache do not persist across calls. ",
    "For Computer Use SDK results, do not console.log/JSON.stringify the complete result or call ",
    "nodeRepl.emitImage yourself; the SDK submits the structured image/state result and you should ",
    "use nodeRepl.write for short text-only status. `get_app_state` is an explicit observation: ",
    "assign it to `const state`, always call `nodeRepl.write(state.text)`, and use ",
    "`state.state_id` plus `state.elements[*].index` for element targets; do not leave ",
    "get_app_state as the final expression or regex state_id from its text. ",
    "Metadata methods such as list_apps and list_windows may not return ",
    "action_sent; a missing field is not a failure, so inspect text or structuredContent. ",
    "Never use screenshot_display.bounds or app/window bounds as raster pixel coordinates; ",
    "x/y must be integer pixels inside the width/height of the returned raster. ",
    "Every Computer Use JavaScript call must start with the complete SDK bootstrap in the same cell ",
    "before agent.computerUse; never split bootstrap and action across calls. Never rely on agent, ",
    "runtime, browser, or imported bindings from an earlier call. ",
    "Import only `node:*` builtins and absolute `file://` URLs built from the official skill root, ",
    "for example `await import(pathToFileURL(join(root, \"scripts\", \"client.mjs\")).href)`; ",
    "bare package specifiers do not resolve. Bootstrap the requested official capability in every call.",
);

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    #[test]
    fn the_four_constants_are_the_originals() {
        let rows: Vec<Value> = include_str!("../../../lanes/t18/node_repl_contract_probe.out")
            .lines()
            .map(|line| serde_json::from_str(line).expect("a row is JSON"))
            .filter(|row: &Value| row["kind"] == "contract")
            .collect();
        assert_eq!(rows.len(), 4);
        for row in rows {
            let ours = match row["name"].as_str() {
                Some("NODE_REPL_DEFAULT_TIMEOUT_MS") => {
                    assert_eq!(row["value"], NODE_REPL_DEFAULT_TIMEOUT_MS);
                    continue;
                }
                Some("NODE_REPL_SERVER_VERSION") => NODE_REPL_SERVER_VERSION,
                Some("NODE_REPL_SERVER_INSTRUCTIONS") => NODE_REPL_SERVER_INSTRUCTIONS,
                Some("JS_TOOL_DESCRIPTION") => JS_TOOL_DESCRIPTION,
                other => panic!("a constant that the port does not have: {other:?}"),
            };
            assert_eq!(row["value"], ours, "{}", row["name"]);
            assert_eq!(row["utf16_units"], ours.encode_utf16().count());
        }
    }
}
