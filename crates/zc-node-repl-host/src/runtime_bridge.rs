//! Port of `apps/zcode-cli/packages/node-repl-host/src/runtime-bridge.ts`: the browser's bridge as the
//! client of the model's code finds it.
//!
//! STAYS JAVASCRIPT, in the child: the look under `Symbol.for(NODE_REPL_BROWSER_BRIDGE_SYMBOL)` in the
//! model's `globalThis`, because that is a live object. What the child finds there is a question that it
//! asks the host, and [`read_node_repl_browser_runtime_bridge`] is the Rust side of that question. Its
//! caller is the client's `index` (step 5 of the coordinator's order); it is public until that stands.
//! The error text and the values that it stands for are rows of `lanes/t18/node_repl_contract_probe.out`.

use std::sync::Arc;

use zc_core::browser_client::facade::BrowserClientTransport;
use zc_core::browser_client::result::BrowserClientError;

/// The key of the symbol (`Symbol.for`) under which the bridge lies in the globals.
pub const NODE_REPL_BROWSER_BRIDGE_SYMBOL: &str = "zcode.node-repl.browser-control-bridge";

pub trait NodeReplBrowserRuntimeBridge: BrowserClientTransport {
    fn documentation_root(&self) -> &str;

    /// Fails when the bridge belongs to a kernel that was reset.
    fn assert_available(&self) -> Result<(), BrowserClientError>;
}

/// `found` is what lies under the symbol: `None` when nothing does, or something that is no object to
/// `typeof` (null, a number, a text, also a function).
pub fn read_node_repl_browser_runtime_bridge(
    found: Option<Arc<dyn NodeReplBrowserRuntimeBridge>>,
) -> Result<Arc<dyn NodeReplBrowserRuntimeBridge>, BrowserClientError> {
    found.ok_or_else(|| {
        BrowserClientError::new(
            "Browser runtime bridge is unavailable. Use Browser from a ZCode desktop or shared-host session.",
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;
    use zc_contracts::interfaces::browser_control_port::BrowserCommandResult;
    use zc_core::browser_client::facade::BrowserInfo;
    use zc_core::browser_client::playwright::JsValue;

    struct Scripted;

    impl BrowserClientTransport for Scripted {
        fn list(&self) -> Result<Vec<BrowserInfo>, BrowserClientError> {
            Ok(Vec::new())
        }

        fn execute(
            &self,
            _: &str,
            _: i64,
            _: &JsValue,
        ) -> Result<BrowserCommandResult, BrowserClientError> {
            Err(BrowserClientError::new("not asked for"))
        }
    }

    impl NodeReplBrowserRuntimeBridge for Scripted {
        fn documentation_root(&self) -> &str {
            "docs"
        }

        fn assert_available(&self) -> Result<(), BrowserClientError> {
            Ok(())
        }
    }

    fn rows(kind: &str) -> Vec<Value> {
        include_str!("../../../lanes/t18/node_repl_contract_probe.out")
            .lines()
            .map(|line| serde_json::from_str(line).expect("a row is JSON"))
            .filter(|row: &Value| row["kind"] == kind)
            .collect()
    }

    #[test]
    fn the_symbol_has_the_originals_key() {
        assert_eq!(rows("symbol")[0]["key"], NODE_REPL_BROWSER_BRIDGE_SYMBOL);
    }

    /// The rows say on which side a value falls: whatever is an object is handed on unchecked, also an
    /// empty one; a function is none.
    #[test]
    fn what_is_no_object_is_refused_with_the_originals_text() {
        let mut refused = Vec::new();
        for row in rows("read") {
            let bridge: Arc<dyn NodeReplBrowserRuntimeBridge> = Arc::new(Scripted);
            if row["answer"]["gives_the_same_value"] == true {
                let read = read_node_repl_browser_runtime_bridge(Some(bridge.clone()));
                assert!(read.is_ok_and(|read| Arc::ptr_eq(&read, &bridge)));
            } else {
                let error = read_node_repl_browser_runtime_bridge(None).err();
                let error = error.expect("nothing under the symbol is refused");
                assert_eq!(row["answer"]["throws"]["name"], error.name());
                assert_eq!(row["answer"]["throws"]["message"], error.message());
                refused.push(row["found"].as_str().unwrap_or_default().to_string());
            }
        }
        assert_eq!(
            refused,
            ["nothing", "null", "false", "number", "text", "function"]
        );
    }
}
